use crate::{
    error::{AppError, AppResult},
    media::{hidden_command, media_binary, probe},
    plugins::{resolve_exporter, ExporterContribution},
    project::{Caption, EffectInstance, Keyframe, MediaAsset, Project, TimelineItem},
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) struct RenderArtifact(pub PathBuf);

impl Drop for RenderArtifact {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct FilterWorkspace(PathBuf);

impl Drop for FilterWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Output, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
};

type JobList = Mutex<HashMap<Uuid, Arc<RenderJob>>>;
static RENDER_JOBS: OnceLock<JobList> = OnceLock::new();

struct RenderJob {
    child: Mutex<Option<Child>>,
    cancelled: AtomicBool,
    progress: Option<tauri::ipc::Channel<f64>>,
}

struct RegisteredRender {
    id: Uuid,
    job: Arc<RenderJob>,
}

impl RegisteredRender {
    fn start(id: Option<String>, progress: Option<tauri::ipc::Channel<f64>>) -> AppResult<Self> {
        let id = match id {
            Some(id) => Uuid::parse_str(&id)
                .map_err(|_| AppError::InvalidInput("Invalid export job ID".into()))?,
            None => Uuid::new_v4(),
        };
        let mut jobs = RENDER_JOBS.get_or_init(Default::default).lock().unwrap();
        if jobs.len() >= 2 || jobs.contains_key(&id) {
            return Err(AppError::Media(
                "Two exports are already active or this job is already running".into(),
            ));
        }
        let job = Arc::new(RenderJob {
            child: Mutex::new(None),
            cancelled: AtomicBool::new(false),
            progress,
        });
        jobs.insert(id, Arc::clone(&job));
        Ok(Self { id, job })
    }
}

impl Drop for RegisteredRender {
    fn drop(&mut self) {
        RENDER_JOBS.get().unwrap().lock().unwrap().remove(&self.id);
    }
}

#[tauri::command]
pub fn cancel_job(id: String) -> AppResult<bool> {
    let id =
        Uuid::parse_str(&id).map_err(|_| AppError::InvalidInput("Invalid export job ID".into()))?;
    let job = RENDER_JOBS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .get(&id)
        .cloned();
    let Some(job) = job else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Release);
    if let Some(child) = job.child.lock().unwrap().as_mut() {
        match child.kill() {
            Ok(()) => (),
            Err(_) if child.try_wait()?.is_some() => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(true)
}

fn check_cancelled(job: Option<&RenderJob>) -> AppResult<()> {
    if job.is_some_and(|job| job.cancelled.load(Ordering::Acquire)) {
        return Err(AppError::Media("Export cancelled".into()));
    }
    Ok(())
}

fn run_ffmpeg(
    mut command: Command,
    workspace: &Path,
    duration: f64,
    job: Option<&RenderJob>,
) -> AppResult<Output> {
    let spawn_error = |error| AppError::Media(format!("Could not start FFmpeg: {error}"));
    let Some(job) = job else {
        return command.output().map_err(spawn_error);
    };
    let log = workspace.join("ffmpeg.log");
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(fs::File::create(&log)?);
    let stdout = {
        let mut slot = job.child.lock().unwrap();
        check_cancelled(Some(job))?;
        let mut child = command.spawn().map_err(spawn_error)?;
        let stdout = child.stdout.take().expect("stdout was piped");
        *slot = Some(child);
        stdout
    };
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(micros) = line
            .strip_prefix("out_time_us=")
            .and_then(|value| value.parse::<f64>().ok())
        {
            if let Some(channel) = &job.progress {
                let _ = channel.send((micros / (duration * 1_000_000.0)).clamp(0.0, 0.99));
            }
        }
    }
    let status = job
        .child
        .lock()
        .unwrap()
        .take()
        .expect("job owns child")
        .wait()?;
    check_cancelled(Some(job))?;
    Ok(Output {
        status,
        stdout: Vec::new(),
        stderr: fs::read(log)?,
    })
}

#[tauri::command]
pub async fn export_project(
    project: Project,
    output_path: String,
    job_id: Option<String>,
    progress: tauri::ipc::Channel<f64>,
    app: tauri::AppHandle,
) -> AppResult<String> {
    project.validate()?;
    authorize_export(&project, &output_path, &app)?;
    let returned_path = output_path.clone();
    let ffmpeg = media_binary(&app, "ffmpeg");
    let ffprobe = media_binary(&app, "ffprobe");
    let job = RegisteredRender::start(job_id, Some(progress))?;
    tauri::async_runtime::spawn_blocking(move || {
        export(
            &project,
            Path::new(&output_path),
            &ffmpeg,
            &ffprobe,
            None,
            Some(&job.job),
        )
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    Ok(returned_path)
}

#[tauri::command]
pub async fn export_project_with_plugin(
    project: Project,
    output_path: String,
    job_id: Option<String>,
    progress: tauri::ipc::Channel<f64>,
    plugin_id: String,
    exporter_id: String,
    app: tauri::AppHandle,
) -> AppResult<String> {
    project.validate()?;
    authorize_export(&project, &output_path, &app)?;
    let preset = resolve_exporter(&app, &plugin_id, &exporter_id)?;
    let returned_path = output_path.clone();
    let ffmpeg = media_binary(&app, "ffmpeg");
    let ffprobe = media_binary(&app, "ffprobe");
    let job = RegisteredRender::start(job_id, Some(progress))?;
    tauri::async_runtime::spawn_blocking(move || {
        export(
            &project,
            Path::new(&output_path),
            &ffmpeg,
            &ffprobe,
            Some(&preset),
            Some(&job.job),
        )
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    Ok(returned_path)
}
fn authorize_export(project: &Project, output: &str, app: &tauri::AppHandle) -> AppResult<()> {
    use crate::media::require_selected_media;
    require_selected_media(app, Path::new(output))?;
    for item in project
        .sequence
        .tracks
        .iter()
        .flat_map(|track| &track.items)
    {
        if let Some(asset) = project
            .assets
            .iter()
            .find(|asset| asset.id == item.asset_id)
        {
            require_selected_media(app, Path::new(&asset.path))?;
        }
        if let Some(lut) = item
            .lut_path
            .as_deref()
            .filter(|_| item.lut_intensity > 0.0)
        {
            require_selected_media(app, Path::new(lut))?;
        }
    }
    Ok(())
}

struct Source<'a> {
    item: &'a TimelineItem,
    asset: &'a MediaAsset,
    input: usize,
    visual: bool,
    audio_enabled: bool,
    track_gain: f32,
    track_pan: f32,
}

struct RenderContext {
    width: u32,
    height: u32,
    fps: f64,
    duration: f64,
}

fn export(
    project: &Project,
    output: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    preset: Option<&ExporterContribution>,
    job: Option<&RenderJob>,
) -> AppResult<()> {
    check_cancelled(job)?;
    if output
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("mp4"))
        != Some(true)
    {
        return Err(AppError::InvalidInput(
            "OpenFrame exports must use the .mp4 extension".into(),
        ));
    }
    let fps = project.sequence.frame_rate.numerator as f64
        / project.sequence.frame_rate.denominator as f64;
    let duration_us = project
        .sequence
        .tracks
        .iter()
        .flat_map(|track| &track.items)
        .map(|item| item.start_us + item.duration_us)
        .max()
        .unwrap_or(0);
    if duration_us <= 0 {
        return Err(AppError::InvalidInput(
            "Add at least one timeline clip before exporting".into(),
        ));
    }
    let context = RenderContext {
        width: project.sequence.width.next_multiple_of(2),
        height: project.sequence.height.next_multiple_of(2),
        fps,
        duration: duration_us as f64 / 1_000_000.0,
    };
    let has_solo = project
        .sequence
        .tracks
        .iter()
        .any(|track| track.solo && !track.muted && track.kind != "graphic");
    let mut sources = Vec::new();
    let mut audio_cache = HashMap::new();
    for track in project
        .sequence
        .tracks
        .iter()
        .rev()
        .filter(|track| (track.kind == "video" || track.kind == "graphic") && track.visible)
    {
        for item in &track.items {
            if item.kind == "audio" {
                continue;
            }
            let asset = project
                .assets
                .iter()
                .find(|asset| asset.id == item.asset_id)
                .ok_or_else(|| {
                    AppError::InvalidInput(format!("Missing asset for {}", item.name))
                })?;
            let has_audio = cached_audio(asset, ffprobe, &mut audio_cache)?;
            sources.push(Source {
                item,
                asset,
                input: sources.len(),
                visual: true,
                audio_enabled: has_audio && !track.muted && (!has_solo || track.solo),
                track_gain: track.gain,
                track_pan: track.pan,
            });
        }
    }
    let visual_count = sources.len();
    if visual_count == 0 {
        return Err(AppError::InvalidInput(
            "Add at least one video or image clip before exporting".into(),
        ));
    }
    for track in project
        .sequence
        .tracks
        .iter()
        .filter(|track| track.kind == "audio" && !track.muted && (!has_solo || track.solo))
    {
        for item in &track.items {
            let asset = project
                .assets
                .iter()
                .find(|asset| asset.id == item.asset_id)
                .ok_or_else(|| {
                    AppError::InvalidInput(format!("Missing asset for {}", item.name))
                })?;
            let has_audio = cached_audio(asset, ffprobe, &mut audio_cache)?;
            sources.push(Source {
                item,
                asset,
                input: sources.len(),
                visual: false,
                audio_enabled: has_audio,
                track_gain: track.gain,
                track_pan: track.pan,
            });
        }
    }

    let workspace =
        FilterWorkspace(std::env::temp_dir().join(format!("openframe-render-{}", Uuid::new_v4())));
    fs::create_dir(&workspace.0)?;
    let mut unique_inputs = Vec::new();
    let mut input_indices = HashMap::new();
    for source in &mut sources {
        check_cancelled(job)?;
        let path = local_media_path(Path::new(&source.asset.path))?;
        source.input = *input_indices.entry(path.clone()).or_insert_with(|| {
            let index = unique_inputs.len();
            let alpha_vp9 = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("vision-matte-"))
                .and_then(|name| name.strip_suffix(".webm"))
                .is_some_and(|id| Uuid::parse_str(id).is_ok());
            unique_inputs.push((path, source.asset.kind.as_str(), alpha_vp9));
            index
        });
    }
    if cfg!(windows)
        && unique_inputs
            .iter()
            .map(|(path, _, _)| path.to_string_lossy().encode_utf16().count() + 80)
            .sum::<usize>()
            > 25_000
    {
        for (index, (path, _, _)) in unique_inputs.iter_mut().enumerate() {
            let suffix = path
                .extension()
                .and_then(|ext| ext.to_str())
                .filter(|ext| ext.len() <= 10 && ext.bytes().all(|ch| ch.is_ascii_alphanumeric()));
            let name = suffix.map_or_else(
                || format!("source-{index}"),
                |ext| format!("source-{index}.{ext}"),
            );
            let staged = workspace.0.join(&name);
            if fs::hard_link(&path, &staged).is_err() {
                fs::copy(&path, &staged)?;
            }
            *path = PathBuf::from(name);
        }
    }
    let mut lut_files = HashMap::new();
    for source in &sources {
        if let Some(path) = source
            .item
            .lut_path
            .as_deref()
            .filter(|_| source.item.lut_intensity > 0.0)
        {
            if !lut_files.contains_key(path) {
                let original = local_media_path(Path::new(path))?;
                let extension = original
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !matches!(extension.as_str(), "cube" | "3dl" | "dat" | "m3d" | "csp") {
                    return Err(AppError::InvalidInput(
                        "Unsupported LUT file extension".into(),
                    ));
                }
                let filename = format!("lut-{}.{extension}", lut_files.len());
                fs::copy(original, workspace.0.join(&filename))?;
                lut_files.insert(path, filename);
            }
        }
    }
    let mut caption_graph = Vec::new();
    for caption in &project.sequence.captions {
        if caption.style.display_mode == "word" && !caption.words.is_empty() {
            for word in &caption.words {
                let name = format!("caption-{}.txt", caption_graph.len());
                fs::write(workspace.0.join(&name), &word.text)?;
                caption_graph.push(caption_drawtext(
                    caption,
                    &name,
                    word.start_us,
                    word.end_us,
                    &caption.style.word_highlight_color,
                ));
            }
        } else {
            let name = format!("caption-{}.txt", caption_graph.len());
            fs::write(workspace.0.join(&name), &caption.text)?;
            caption_graph.push(caption_drawtext(
                caption,
                &name,
                caption.start_us,
                caption.end_us,
                &caption.style.color,
            ));
        }
    }
    fs::write(
        workspace.0.join("graph.txt"),
        compositor_filter(&sources, &context, caption_graph, &lut_files),
    )?;
    let output = std::path::absolute(output)?;
    let partial = RenderArtifact(output.with_extension(format!("{}.partial.mp4", Uuid::new_v4())));
    let ffmpeg = if ffmpeg.is_file() {
        fs::canonicalize(ffmpeg)?
    } else {
        ffmpeg.to_owned()
    };
    let crf = preset.map(|value| value.crf).unwrap_or(18);
    let audio_bitrate = preset.map(|value| value.audio_bitrate_kbps).unwrap_or(192);

    let run = |encoder: &str| {
        let mut command = hidden_command(&ffmpeg);
        command.current_dir(&workspace.0).args([
            "-y",
            "-hide_banner",
            "-v",
            "error",
            "-nostats",
            "-filter_complex_threads",
            "2",
        ]);
        for (path, kind, alpha_vp9) in &unique_inputs {
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
            {
                command.args(["-ignore_loop", "0"]);
            } else if *kind == "image" {
                command.args(["-framerate", &format!("{fps:.6}")]);
            }
            if *alpha_vp9 {
                command.args(["-c:v", "libvpx-vp9"]);
            }
            command
                .args(["-protocol_whitelist", "file,crypto,data", "-i"])
                .arg(path);
        }
        command.args([
            "-/filter_complex",
            "graph.txt",
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-t",
            &format!("{:.6}", context.duration),
            "-c:v",
            encoder,
        ]);
        if encoder == "libx264" {
            command.args(["-preset", "medium", "-crf", &crf.to_string()]);
        } else {
            command.args(["-preset", "medium", "-b:v", "0"]);
        }
        command
            .args([
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                &format!("{audio_bitrate}k"),
                "-ar",
                "48000",
                "-ac",
                "2",
                "-movflags",
                "+faststart",
            ])
            .arg(&partial.0);
        if job.is_some() {
            command.args(["-nostdin", "-progress", "pipe:1"]);
        }
        run_ffmpeg(command, &workspace.0, context.duration, job)
    };
    let requested = if project.settings.hardware_encoder == "software" {
        "libx264"
    } else {
        project.settings.hardware_encoder.as_str()
    };
    let first = run(requested)?;
    let finished = if !first.status.success() && requested != "libx264" {
        run("libx264")?
    } else {
        first
    };
    if !finished.status.success() {
        let log_path = output.with_extension(format!("{}.ffmpeg.log", Uuid::new_v4()));
        let log_result = fs::write(&log_path, &finished.stderr);
        let error = check_ffmpeg(finished).unwrap_err();
        return match log_result {
            Ok(()) => Err(AppError::Media(format!(
                "{error}\nFull FFmpeg log: {}",
                log_path.display()
            ))),
            Err(_) => Err(error),
        };
    }
    verify_render(&partial.0, ffprobe)?;
    check_cancelled(job)?;
    fs::rename(&partial.0, output)?;
    Ok(())
}

pub(crate) fn verify_render(path: &Path, ffprobe: &Path) -> AppResult<()> {
    let media = probe(path, ffprobe)?;
    if media.kind != "video" || media.duration_us <= 0 {
        return Err(AppError::Media(
            "The rendered file has no playable video".into(),
        ));
    }
    Ok(())
}

fn local_media_path(path: &Path) -> AppResult<PathBuf> {
    if !crate::media::local_path(path) || !path.is_file() {
        return Err(AppError::InvalidInput(format!(
            "Local file not found: {}",
            path.display()
        )));
    }
    Ok(std::path::absolute(path)?)
}

fn cached_audio<'a>(
    asset: &'a MediaAsset,
    ffprobe: &Path,
    cache: &mut HashMap<&'a str, bool>,
) -> AppResult<bool> {
    if asset.kind == "image" {
        return Ok(false);
    }
    if let Some(value) = cache.get(asset.path.as_str()) {
        return Ok(*value);
    }
    let audio = probe(&local_media_path(Path::new(&asset.path))?, ffprobe)?.has_audio;
    cache.insert(&asset.path, audio);
    Ok(audio)
}

fn stream_labels(
    sources: &[Source<'_>],
    parts: &mut Vec<String>,
    visual: bool,
) -> HashMap<usize, String> {
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    let stream = if visual { "V" } else { "a" };
    let filter = if visual { "split" } else { "asplit" };
    for (index, source) in sources.iter().enumerate() {
        if (visual && source.visual)
            || (!visual && source.audio_enabled && source.item.freeze_frame_us.is_none())
        {
            groups.entry(source.input).or_default().push(index);
        }
    }
    let mut labels = HashMap::new();
    for (input, indices) in groups {
        if indices.len() == 1 {
            labels.insert(indices[0], format!("{input}:{stream}:0"));
        } else {
            let mut outputs = String::new();
            for index in &indices {
                let label = format!("{stream}src{index}");
                outputs.push_str(&format!("[{label}]"));
                labels.insert(*index, label);
            }
            parts.push(format!(
                "[{input}:{stream}:0]{filter}={}{outputs}",
                indices.len()
            ));
        }
    }
    labels
}

fn compositor_filter(
    sources: &[Source<'_>],
    context: &RenderContext,
    caption_graph: Vec<String>,
    lut_files: &HashMap<&str, String>,
) -> String {
    let mut parts = vec![format!(
        "color=c=black:s={}x{}:r={:0.6}:d={:0.6},format=rgba[base]",
        context.width, context.height, context.fps, context.duration
    )];
    let visual_labels = stream_labels(sources, &mut parts, true);
    let audio_inputs = stream_labels(sources, &mut parts, false);
    let mut previous = "base".to_owned();
    for (visual_index, source) in sources
        .iter()
        .enumerate()
        .filter(|(_, source)| source.visual)
    {
        let foreground = format!("fg{visual_index}");
        parts.push(video_chain(
            source,
            context,
            &visual_labels[&visual_index],
            &foreground,
            lut_files,
        ));
        let composed = format!("comp{visual_index}");
        let x = overlay_x(source.item, context);
        let local_time = format!("(t-{:.6})", source.item.start_us as f64 / 1_000_000.0);
        let y = format!(
            "(H-h)/2+{}",
            animation_expression_at(
                source.item,
                Property::PositionY,
                source.item.position_y,
                &local_time
            ) + &tracking_expression(source.item, &local_time, false, context.height)
        );
        if source.item.blend_mode == "normal" {
            parts.push(format!("[{previous}][{foreground}]overlay=x='{x}':y='{y}':eof_action=pass:format=auto[{composed}]"));
        } else {
            let layer = format!("layer{visual_index}");
            let clear = format!("clear{visual_index}");
            parts.push(format!(
                "color=c=black@0:s={}x{}:r={:0.6}:d={:0.6},format=rgba[{clear}]",
                context.width, context.height, context.fps, context.duration
            ));
            parts.push(format!("[{clear}][{foreground}]overlay=x='{x}':y='{y}':eof_action=pass:format=auto[{layer}]"));
            let mode = if source.item.blend_mode == "addition" {
                "addition"
            } else {
                source.item.blend_mode.as_str()
            };
            parts.push(format!(
                "[{previous}][{layer}]blend=all_mode={mode}:all_opacity=1[{composed}]"
            ));
        }
        previous = composed;
    }
    let mut final_filters = vec![format!("fps={:.6}", context.fps)];
    final_filters.extend(caption_graph);
    final_filters.push("format=yuv420p".into());
    parts.push(format!("[{previous}]{}[v]", final_filters.join(",")));

    let mut audio_labels = Vec::new();
    let mut speech_labels = Vec::new();
    let mut music_labels = Vec::new();
    for (index, source) in sources
        .iter()
        .enumerate()
        .filter(|(_, source)| source.audio_enabled && source.item.freeze_frame_us.is_none())
    {
        let label = format!("aud{index}");
        parts.push(audio_chain(source, &audio_inputs[&index], &label));
        match source.item.duck_role.as_deref() {
            Some("speech") => speech_labels.push(label),
            Some("music") => music_labels.push(label),
            _ => audio_labels.push(label),
        }
    }
    if !speech_labels.is_empty() && !music_labels.is_empty() {
        for (group, output) in [(&speech_labels, "voice"), (&music_labels, "music")] {
            let inputs = group
                .iter()
                .map(|label| format!("[{label}]"))
                .collect::<String>();
            parts.push(format!(
                "{inputs}amix=inputs={}:normalize=0,apad,atrim=duration={:.6}[{output}]",
                group.len(),
                context.duration
            ));
        }
        parts.push("[voice]asplit=2[voice_output][voice_control]".into());
        parts.push("[music][voice_control]sidechaincompress=threshold=0.035:ratio=8:attack=15:release=350:link=maximum[damped]".into());
        audio_labels.extend(["voice_output".to_owned(), "damped".to_owned()]);
    } else {
        audio_labels.extend(speech_labels);
        audio_labels.extend(music_labels);
    }
    if audio_labels.is_empty() {
        parts.push(format!(
            "anullsrc=channel_layout=stereo:sample_rate=48000:d={:0.6}[a]",
            context.duration
        ));
    } else {
        let inputs = audio_labels
            .iter()
            .map(|label| format!("[{label}]"))
            .collect::<String>();
        parts.push(format!(
            "{inputs}amix=inputs={}:normalize=0:dropout_transition=0,atrim=duration={:0.6}[a]",
            audio_labels.len(),
            context.duration
        ));
    }
    parts.join(";")
}

fn video_chain(
    source: &Source<'_>,
    context: &RenderContext,
    input: &str,
    output: &str,
    lut_files: &HashMap<&str, String>,
) -> String {
    let item = source.item;
    let duration = item.duration_us as f64 / 1_000_000.0;
    let start = item.start_us as f64 / 1_000_000.0;
    let mut filters = Vec::new();
    if source.asset.kind == "image" {
        filters.push("format=rgba".into());
        if source.asset.width.unwrap_or(0) > 8192 || source.asset.height.unwrap_or(0) > 8192 {
            filters.push(format!(
                "scale={}:{}:force_original_aspect_ratio=decrease",
                context.width, context.height
            ));
        }
        if !Path::new(&source.asset.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
        {
            filters.push("loop=loop=-1:size=1:start=0".into());
        }
        filters.push(format!("trim=duration={duration:0.6}"));
        filters.push("setpts=PTS-STARTPTS".into());
    } else if let Some(freeze) = item.freeze_frame_us {
        let frame = 1.0 / context.fps;
        filters.push(format!(
            "trim=start={:0.6}:end={:0.6}",
            freeze as f64 / 1_000_000.0,
            freeze as f64 / 1_000_000.0 + frame
        ));
        filters.push("setpts=PTS-STARTPTS".into());
        filters.push(format!(
            "loop=loop=-1:size=1:start=0,trim=duration={duration:0.6}"
        ));
    } else {
        let source_span = item.duration_us as f64 * average_speed(item) as f64 / 1_000_000.0;
        let source_in = item.source_in_us as f64 / 1_000_000.0;
        let source_out = item.source_out_us as f64 / 1_000_000.0;
        let (trim_start, trim_end) = if item.reversed {
            ((source_out - source_span).max(source_in), source_out)
        } else {
            (source_in, (source_in + source_span).min(source_out))
        };
        filters.push(format!("trim=start={trim_start:0.6}:end={trim_end:0.6}"));
        if item.reversed {
            filters.push("reverse".into());
        }
        if item.speed_points.is_empty() {
            filters.push(format!("setpts=(PTS-STARTPTS)/{:0.6}", item.playback_rate));
        } else {
            filters.push(format!(
                "setpts='(PTS-STARTPTS)/({})'",
                speed_expression(item, "T")
            ));
        }
        filters.push(format!("trim=duration={duration:0.6}"));
    }
    let crop_x = item.crop.x.clamp(0.0, 0.99);
    let crop_y = item.crop.y.clamp(0.0, 0.99);
    let crop_width = item.crop.width.clamp(0.01, 1.0 - crop_x);
    let crop_height = item.crop.height.clamp(0.01, 1.0 - crop_y);
    if crop_x > 0.0 || crop_y > 0.0 || crop_width < 1.0 || crop_height < 1.0 {
        filters.push(format!("crop=w='iw*{crop_width:.6}':h='ih*{crop_height:.6}':x='iw*{crop_x:.6}':y='ih*{crop_y:.6}'"));
    }
    if item.flip_horizontal {
        filters.push("hflip".into());
    }
    if item.flip_vertical {
        filters.push("vflip".into());
    }
    let scale = animation_expression(item, Property::Scale, item.scale);
    let rotation = animation_expression(item, Property::Rotation, item.rotation);
    let brightness = animation_expression(item, Property::Brightness, item.brightness);
    let contrast = animation_expression(item, Property::Contrast, item.contrast);
    let saturation = animation_expression(item, Property::Saturation, item.saturation);
    if item.interpolate_motion
        && source.asset.kind == "video"
        && item.playback_rate < 1.0
        && item.freeze_frame_us.is_none()
    {
        filters.push(format!("tpad=stop_duration=0.15:stop_mode=clone,minterpolate=fps={:.6}:mi_mode=mci,trim=duration={duration:.6}", context.fps));
    }
    if item.restore_video && source.asset.kind == "video" {
        filters.push("hqdn3d=1.5:1.2:3:2.4".into());
    }
    let scaler = if item.restore_video {
        ":flags=lanczos"
    } else {
        ""
    };
    filters.push(format!(
        "scale={}:{}:force_original_aspect_ratio=decrease{scaler},setsar=1",
        context.width, context.height
    ));
    if item.scale != 1.0 || !item.keyframes.is_empty() {
        let eval = if !item.keyframes.is_empty() {
            "frame"
        } else {
            "init"
        };
        filters.push(format!("scale=w='iw*{scale}':h='ih*{scale}':eval={eval}"));
    }
    if item.rotation != 0.0 || !item.keyframes.is_empty() {
        filters.push(format!(
            "rotate='({rotation})*PI/180':c=none:ow=rotw(iw):oh=roth(ih)"
        ));
    }
    let dynamic_eq = !item.keyframes.is_empty();
    if dynamic_eq || item.brightness != 0.0 || item.contrast != 1.0 || item.saturation != 1.0 {
        let eval = if dynamic_eq { "frame" } else { "init" };
        filters.push(format!("eq=brightness='{brightness}':contrast='{contrast}':saturation='{saturation}':eval={eval}"));
    }
    for effect in &item.effects {
        if effect.enabled {
            filters.push(effect_filter(effect));
        }
    }
    let advanced = &item.advanced_color;
    if advanced.exposure != 0.0 {
        filters.push(format!("exposure=exposure={:.4}", advanced.exposure));
    }
    if advanced.vibrance != 0.0 {
        filters.push(format!("vibrance=intensity={:.4}", advanced.vibrance));
    }
    if advanced.temperature != 0.0 || advanced.tint != 0.0 {
        filters.push(format!(
            "colorbalance=rs={:.4}:bs={:.4}:gm={:.4}",
            advanced.temperature * 0.25,
            -advanced.temperature * 0.25,
            advanced.tint * 0.2
        ));
    }
    if advanced.highlights != 0.0 || advanced.shadows != 0.0 {
        filters.push(format!(
            "colorbalance=rh={0:.4}:gh={0:.4}:bh={0:.4}:rs={1:.4}:gs={1:.4}:bs={1:.4}",
            advanced.highlights * 0.2,
            advanced.shadows * 0.2
        ));
    }
    if advanced.fade != 0.0 {
        filters.push(format!(
            "curves=all='0/{:.4} 1/{:.4}'",
            advanced.fade.max(0.0) * 0.12,
            1.0 - advanced.fade.max(0.0) * 0.08
        ));
    }
    if advanced.whites != 0.0 || advanced.blacks != 0.0 {
        filters.push(format!(
            "eq=brightness={:.4}:gamma={:.4}",
            advanced.whites * 0.10 + advanced.blacks * 0.04,
            (1.0 - advanced.blacks * 0.15).clamp(0.5, 2.0)
        ));
    }
    if let Some(path) = item
        .lut_path
        .as_deref()
        .filter(|_| item.lut_intensity > 0.0)
    {
        if let Some(file) = lut_files.get(path) {
            if item.lut_intensity >= 1.0 {
                filters.push(format!("lut3d=file={file}"));
            } else {
                let raw = format!("{output}raw");
                let copy = format!("{output}copy");
                let graded = format!("{output}graded");
                filters.push(format!("format=gbrap,split=2[{raw}][{copy}];[{copy}]lut3d=file={file}[{graded}];[{raw}][{graded}]blend=all_opacity={:.4}", item.lut_intensity));
            }
        }
    }
    if item.stabilization.enabled {
        let radius = if item.stabilization.strength < 0.5 {
            16
        } else {
            32
        };
        filters.push(format!("deshake=rx={radius}:ry={radius}:edge=mirror"));
    }
    filters.push("format=rgba".into());
    if item.chroma_key.enabled {
        filters.push(format!(
            "colorkey=0x{}:{:.4}:{:.4}",
            &item.chroma_key.key_color[1..],
            item.chroma_key.tolerance,
            item.chroma_key.softness
        ));
        if item.chroma_key.spill > 0.0 {
            filters.push(format!(
                "despill=type=green:mix={:.4}",
                item.chroma_key.spill
            ));
        }
        if item.chroma_key.inverted {
            filters.push("negate=negate_alpha=1".into());
        }
    }
    if item.auto_background.enabled {
        filters.push(format!(
            "colorkey=0x{}:{:.4}:{:.4}",
            &item.auto_background.sampled_color[1..],
            0.12 + item.auto_background.refinement * 0.45,
            0.04 + item.auto_background.temporal_smoothing * 0.12
        ));
    }
    if item.mask.r#type != "none" {
        filters.push(mask_filter(item, output));
    }
    let opacity = animation_expression_at(item, Property::Opacity, item.opacity, "T");
    let chroma_opacity = if item.chroma_key.enabled {
        item.chroma_key.opacity
    } else {
        1.0
    };
    if !item.keyframes.is_empty() {
        filters.push(format!(
            "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*({opacity})*{chroma_opacity:.4}'"
        ));
    } else if item.opacity * chroma_opacity < 1.0 {
        filters.push(format!(
            "colorchannelmixer=aa={:.6}",
            item.opacity * chroma_opacity
        ));
    }
    if item.transition_in.duration_us > 0 {
        let transition = item.transition_in.duration_us as f64 / 1_000_000.0;
        filters.push(format!("fade=t=in:st=0:d={transition:0.6}:alpha=1"));
    }
    if item.transition_out.duration_us > 0 {
        let transition = item.transition_out.duration_us as f64 / 1_000_000.0;
        filters.push(format!(
            "fade=t=out:st={:0.6}:d={transition:0.6}:alpha=1",
            (duration - transition).max(0.0)
        ));
    }
    filters.push(format!("setpts=PTS+{start:0.6}/TB"));
    format!("[{input}]{}[{output}]", filters.join(","))
}

fn audio_chain(source: &Source<'_>, input: &str, output: &str) -> String {
    let item = source.item;
    let duration = item.duration_us as f64 / 1_000_000.0;
    let source_span = duration * average_speed(item) as f64;
    let source_in = item.source_in_us as f64 / 1_000_000.0;
    let source_out = item.source_out_us as f64 / 1_000_000.0;
    let (trim_start, trim_end) = if item.reversed {
        ((source_out - source_span).max(source_in), source_out)
    } else {
        (source_in, (source_in + source_span).min(source_out))
    };
    let mut filters = vec![format!("atrim=start={trim_start:0.6}:end={trim_end:0.6}")];
    if item.reversed {
        filters.push("areverse".into());
    }
    filters.push("asetpts=PTS-STARTPTS".into());
    filters.extend(atempo_filters(average_speed(item)));
    filters.push(format!("atrim=duration={duration:0.6}"));
    filters.push("aformat=sample_rates=48000:channel_layouts=stereo".into());
    if item.speech_cleanup {
        filters.push("highpass=f=85,afftdn=nr=12:nf=-38,dynaudnorm=f=150:g=5:p=0.8".into());
    }
    filters.push(format!("volume={:0.6}", item.volume * source.track_gain));
    filters.push(format!(
        "stereotools=balance_out={:.4}",
        source.track_pan.clamp(-1.0, 1.0)
    ));
    if item.fade_in_us > 0 {
        filters.push(format!(
            "afade=t=in:st=0:d={:0.6}",
            item.fade_in_us as f64 / 1_000_000.0
        ));
    }
    if item.fade_out_us > 0 {
        let fade = item.fade_out_us as f64 / 1_000_000.0;
        filters.push(format!(
            "afade=t=out:st={:0.6}:d={fade:0.6}",
            (duration - fade).max(0.0)
        ));
    }
    filters.push(format!(
        "adelay={}|{}",
        item.start_us / 1000,
        item.start_us / 1000
    ));
    format!("[{input}]{}[{output}]", filters.join(","))
}

fn atempo_filters(rate: f32) -> Vec<String> {
    let mut remaining = rate as f64;
    let mut filters = Vec::new();
    while remaining > 2.0 {
        filters.push("atempo=2".into());
        remaining /= 2.0;
    }
    while remaining < 0.5 {
        filters.push("atempo=0.5".into());
        remaining /= 0.5;
    }
    filters.push(format!("atempo={remaining:0.6}"));
    filters
}

#[derive(Clone, Copy)]
enum Property {
    PositionX,
    PositionY,
    Scale,
    Rotation,
    Brightness,
    Contrast,
    Saturation,
    Opacity,
}
fn property_value(frame: &Keyframe, property: Property) -> f32 {
    match property {
        Property::PositionX => frame.position_x,
        Property::PositionY => frame.position_y,
        Property::Scale => frame.scale,
        Property::Rotation => frame.rotation,
        Property::Brightness => frame.brightness,
        Property::Contrast => frame.contrast,
        Property::Saturation => frame.saturation,
        Property::Opacity => frame.opacity,
    }
}
fn animation_expression(item: &TimelineItem, property: Property, base: f32) -> String {
    animation_expression_at(item, property, base, "t")
}
fn animation_expression_at(
    item: &TimelineItem,
    property: Property,
    base: f32,
    time: &str,
) -> String {
    if item.keyframes.is_empty() {
        return format!("{base:0.6}");
    }
    let mut frames = item.keyframes.clone();
    frames.sort_by_key(|frame| frame.time_us);
    let mut expression = format!(
        "{:0.6}",
        property_value(frames.last().expect("non-empty"), property)
    );
    for index in (0..frames.len()).rev() {
        let next = &frames[index];
        let previous_time = if index == 0 {
            0.0
        } else {
            frames[index - 1].time_us as f64 / 1_000_000.0
        };
        let previous_value = if index == 0 {
            base
        } else {
            property_value(&frames[index - 1], property)
        };
        let next_time = next.time_us as f64 / 1_000_000.0;
        let span = (next_time - previous_time).max(0.000001);
        let progress = easing_expression(
            &next.easing,
            &format!("max(0,min(1,({time}-{previous_time:0.6})/{span:0.6}))"),
        );
        let value = format!(
            "{previous_value:0.6}+({:0.6}-{previous_value:0.6})*({progress})",
            property_value(next, property)
        );
        expression = format!("if(lt({time}\\,{next_time:0.6})\\,{value}\\,{expression})");
    }
    expression
}
fn easing_expression(easing: &str, progress: &str) -> String {
    match easing {
        "ease-in" => format!("pow({progress},2)"),
        "ease-out" => format!("1-pow(1-{progress},2)"),
        "ease-in-out" => format!(
            "if(lt({progress}\\,0.5)\\,2*pow({progress}\\,2)\\,1-pow(-2*{progress}+2\\,2)/2)"
        ),
        _ => progress.into(),
    }
}
fn overlay_x(item: &TimelineItem, context: &RenderContext) -> String {
    let start = item.start_us as f64 / 1_000_000.0;
    let end = (item.start_us + item.duration_us) as f64 / 1_000_000.0;
    let local_time = format!("(t-{start:.6})");
    let tracking = tracking_expression(item, &local_time, true, context.width);
    let mut base = format!(
        "(W-w)/2+{}",
        animation_expression_at(item, Property::PositionX, item.position_x, &local_time)
    ) + &tracking;
    if item.transition_in.r#type == "slide-left" && item.transition_in.duration_us > 0 {
        base = format!(
            "{base}-W*(1-min(1,max(0,(t-{start:.6})/{:.6})))",
            item.transition_in.duration_us as f64 / 1_000_000.0
        );
    }
    if item.transition_out.r#type == "slide-left" && item.transition_out.duration_us > 0 {
        base = format!(
            "{base}-W*(1-min(1,max(0,({end:.6}-t)/{:.6})))",
            item.transition_out.duration_us as f64 / 1_000_000.0
        );
    }
    base
}
fn effect_filter(effect: &EffectInstance) -> String {
    match effect.r#type.as_str() {
        "blur" => format!("gblur=sigma={:0.3}", effect.amount * 10.0),
        "sharpen" => format!("unsharp=5:5:{:0.3}", effect.amount * 2.0),
        "grayscale" => format!("hue=s={:0.3}", 1.0 - effect.amount),
        "vignette" => format!(
            "vignette=angle={:0.6}",
            std::f32::consts::FRAC_PI_4 * effect.amount
        ),
        _ => "null".into(),
    }
}
fn mask_filter(item: &TimelineItem, label: &str) -> String {
    let mask = &item.mask;
    let cx = format!("W*{:0.6}", 0.5 + mask.x * 0.5);
    let cy = format!("H*{:0.6}", 0.5 + mask.y * 0.5);
    let inside = if mask.r#type == "ellipse" {
        format!(
            "lte(pow((X-{cx})/(W*{:0.6}),2)+pow((Y-{cy})/(H*{:0.6}),2),1)",
            mask.width * 0.5,
            mask.height * 0.5
        )
    } else {
        format!(
            "between(X,{cx}-W*{:0.6},{cx}+W*{:0.6})*between(Y,{cy}-H*{:0.6},{cy}+H*{:0.6})",
            mask.width * 0.5,
            mask.width * 0.5,
            mask.height * 0.5,
            mask.height * 0.5
        )
    };
    let condition = if mask.inverted {
        format!("not({inside})")
    } else {
        inside
    };
    let blur = if mask.feather > 0.0 {
        format!(",gblur=sigma={:.3}", mask.feather * 20.0)
    } else {
        String::new()
    };
    format!("split=2[{label}rgb][{label}alpha];[{label}alpha]alphaextract,geq=lum='if({condition},lum(X,Y),0)'{blur}[{label}mask];[{label}rgb][{label}mask]alphamerge")
}
fn speed_expression(item: &TimelineItem, time: &str) -> String {
    if item.speed_points.is_empty() {
        return format!("{:.6}", item.playback_rate);
    }
    let mut points = item.speed_points.clone();
    points.sort_by_key(|point| point.time_us);
    let mut expression = format!(
        "{:.6}",
        points
            .last()
            .map(|point| point.rate)
            .unwrap_or(item.playback_rate)
    );
    for index in (0..points.len()).rev() {
        let next = &points[index];
        let previous_time = if index == 0 {
            0.0
        } else {
            points[index - 1].time_us as f64 / 1_000_000.0
        };
        let previous_rate = if index == 0 {
            item.playback_rate
        } else {
            points[index - 1].rate
        };
        let next_time = next.time_us as f64 / 1_000_000.0;
        let span = (next_time - previous_time).max(0.000001);
        let progress = easing_expression(
            &next.easing,
            &format!("max(0,min(1,({time}-{previous_time:.6})/{span:.6}))"),
        );
        let value = format!(
            "{previous_rate:.6}+({:.6}-{previous_rate:.6})*({progress})",
            next.rate
        );
        expression = format!("if(lt({time}\\,{next_time:.6})\\,{value}\\,{expression})");
    }
    expression
}
fn average_speed(item: &TimelineItem) -> f32 {
    if item.speed_points.is_empty() {
        item.playback_rate
    } else {
        let total = item
            .speed_points
            .iter()
            .map(|point| point.rate)
            .sum::<f32>()
            + item.playback_rate;
        total / (item.speed_points.len() as f32 + 1.0)
    }
}
fn tracking_expression(item: &TimelineItem, time: &str, horizontal: bool, size: u32) -> String {
    if !item.motion_tracking.analyzed {
        return String::new();
    }
    let mut points = item
        .motion_tracking
        .points
        .iter()
        .filter(|point| point.confidence >= 0.2)
        .collect::<Vec<_>>();
    points.sort_by_key(|point| point.time_us);
    if points.len() < 2 {
        return String::new();
    }
    let axis = |point: &crate::project::TrackingPoint| if horizontal { point.x } else { point.y };
    let base = axis(points[0]);
    let offset = |point: &crate::project::TrackingPoint| (axis(point) - base) * size as f32;
    let stride = (points.len() / 48).max(1);
    let sampled = points
        .iter()
        .step_by(stride)
        .copied()
        .chain(points.last().copied())
        .collect::<Vec<_>>();
    let mut expression = format!("{:.4}", offset(sampled[sampled.len() - 1]));
    for pair in sampled.windows(2).rev() {
        let from = pair[0].time_us as f64 / 1_000_000.0;
        let to = pair[1].time_us as f64 / 1_000_000.0;
        if to <= from {
            continue;
        }
        let old = offset(pair[0]);
        let delta = offset(pair[1]) - old;
        expression = format!(
            r"if(lt({time}\,{to:.6})\,{old:.4}+{delta:.4}*clip(({time}-{from:.6})/{:.6}\,0\,1)\,{expression})",
            to - from
        );
    }
    format!("+({expression})")
}
fn caption_drawtext(
    caption: &Caption,
    value: &str,
    start_us: i64,
    end_us: i64,
    color: &str,
) -> String {
    let style = &caption.style;
    let margin = style.safe_margin.clamp(0.0, 0.25);
    let x = match style.alignment.as_str() {
        "left" => format!("w*{margin:.4}"),
        "right" => format!("w-tw-w*{margin:.4}"),
        _ => "(w-tw)/2".into(),
    };
    let start = start_us as f64 / 1_000_000.0;
    let end = end_us as f64 / 1_000_000.0;
    let duration =
        (style.animation_duration_us.max(50_000) as f64 / 1_000_000.0).min((end - start).max(0.05));
    let y = if style.animation == "slide-up" {
        format!(
            r"h*{:.4}-th/2+if(lt(t\,{:.6})\,({:.6}-t)/{:.6}*h*0.04\,0)",
            style.position_y,
            start + duration,
            start + duration,
            duration
        )
    } else {
        format!(r"h*{:.4}-th/2", style.position_y)
    };
    let font_size = if style.animation == "pop" {
        format!(
            r"'{}*(0.82+0.18*min(1\,max(0\,(t-{start:.6})/{duration:.6})))'",
            style.font_size
        )
    } else {
        format!("{:.2}", style.font_size)
    };
    let alpha = if style.animation == "fade" {
        format!(r":alpha='min(1\,max(0\,(t-{start:.6})/{duration:.6}))'")
    } else {
        String::new()
    };
    format!("drawtext=font={}:textfile={}:expansion=none:fontsize={}:fontcolor={}:borderw={:.2}:bordercolor={}:box=1:boxcolor={}@{:.3}:shadowx={}:shadowy={}:x={}:y={}:enable='between(t,{start:.6},{end:.6})'{}", filter_option(&style.font_family), value, font_size, color, style.stroke_width, style.stroke_color, style.background_color, style.background_opacity, if style.shadow { 2 } else { 0 }, if style.shadow { 2 } else { 0 }, x, y, alpha)
}
fn filter_option(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'");
    format!("'{}'", escaped.replace('\'', "'\\''"))
}
fn check_ffmpeg(output: std::process::Output) -> AppResult<()> {
    if output.status.success() {
        return Ok(());
    }
    let details = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let lower = details.to_ascii_lowercase();
    let summary = if lower.contains("no space left") || lower.contains("disk full") {
        "Disk is full"
    } else if lower.contains("not divisible by 2") {
        "Size must be even"
    } else if lower.contains("no such file") {
        "File not found (see path below)"
    } else {
        "FFmpeg could not finish the export"
    };
    Err(AppError::Media(format!("{summary}\n{details}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{MaskSettings, Rational, Sequence, Track, TransitionSettings};
    use serde_json::Value;
    use std::{fs, path::PathBuf, process::Stdio};
    use uuid::Uuid;

    fn vendor_binary(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("vendor")
            .join("ffmpeg")
            .join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }
    fn sample_item(id: &str, asset_id: &str, track_id: &str, start_us: i64) -> TimelineItem {
        TimelineItem {
            id: id.into(),
            asset_id: asset_id.into(),
            track_id: track_id.into(),
            name: id.into(),
            kind: "video".into(),
            start_us,
            duration_us: 1_000_000,
            source_in_us: 0,
            source_out_us: 1_000_000,
            speech_cleanup: false,
            restore_video: false,
            interpolate_motion: false,
            duck_role: None,
            volume: 0.8,
            opacity: 0.8,
            position_x: 0.0,
            position_y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            crop: Default::default(),
            flip_horizontal: false,
            flip_vertical: false,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            fade_in_us: 100_000,
            fade_out_us: 100_000,
            playback_rate: 1.0,
            reversed: false,
            freeze_frame_us: None,
            blend_mode: "normal".into(),
            mask: MaskSettings::default(),
            keyframes: Vec::new(),
            effects: Vec::new(),
            transition_in: TransitionSettings::default(),
            transition_out: TransitionSettings::default(),
            speed_points: Vec::new(),
            chroma_key: Default::default(),
            auto_background: Default::default(),
            advanced_color: Default::default(),
            lut_path: None,
            lut_intensity: 1.0,
            stabilization: Default::default(),
            motion_tracking: Default::default(),
            linked_item_ids: Vec::new(),
            compound_sequence_id: None,
        }
    }

    #[test]
    fn builds_animation_compositing_and_retiming_filters() {
        let mut item = sample_item("clip", "asset", "track", 500_000);
        item.playback_rate = 2.0;
        item.reversed = true;
        item.blend_mode = "screen".into();
        item.crop.x = 0.1;
        item.crop.width = 0.8;
        item.flip_horizontal = true;
        item.mask = MaskSettings {
            r#type: "ellipse".into(),
            width: 0.8,
            height: 0.6,
            feather: 0.1,
            ..MaskSettings::default()
        };
        item.keyframes = vec![Keyframe {
            id: "k".into(),
            time_us: 500_000,
            easing: "ease-in-out".into(),
            position_x: 100.0,
            position_y: 0.0,
            scale: 1.5,
            rotation: 45.0,
            opacity: 0.5,
            brightness: 0.1,
            contrast: 1.2,
            saturation: 0.8,
        }];
        item.effects.push(EffectInstance {
            id: "fx".into(),
            r#type: "blur".into(),
            enabled: true,
            amount: 0.5,
        });
        item.transition_in = TransitionSettings {
            r#type: "slide-left".into(),
            duration_us: 250_000,
        };
        let asset = MediaAsset {
            id: "asset".into(),
            name: "clip".into(),
            path: "clip.mp4".into(),
            kind: "video".into(),
            duration_us: 1_000_000,
            width: None,
            height: None,
            codec: None,
            size_bytes: None,
            missing: None,
            proxy_path: None,
            proxy_enabled: false,
            proxy_status: "none".into(),
            proxy_resolution: None,
            proxy_quality: None,
            proxy_source_fingerprint: None,
            favorite: false,
            has_audio: Some(true),
        };
        let source = Source {
            item: &item,
            asset: &asset,
            input: 0,
            visual: true,
            audio_enabled: true,
            track_gain: 0.5,
            track_pan: 0.4,
        };
        let context = RenderContext {
            width: 1920,
            height: 1080,
            fps: 30.0,
            duration: 2.0,
        };
        let filter = compositor_filter(&[source], &context, vec![], &HashMap::new());
        assert!(filter.contains("reverse"));
        assert!(filter.contains("crop=w='iw*0.800000'"));
        assert!(filter.contains("hflip"));
        assert!(filter.contains("setpts=(PTS-STARTPTS)/2.000000"));
        assert!(filter.contains("gblur=sigma=5.000"));
        assert!(filter.contains("geq="));
        assert!(filter.contains("all_mode=screen"));
        assert!(filter.contains("pow("));
        assert!(filter.contains("adelay=500|500"));
        assert!(filter.contains("volume=0.400000"));
        assert!(filter.contains("stereotools=balance_out=0.4000"));
    }

    #[test]
    fn cancellation_stops_the_active_ffmpeg_child() {
        let ffmpeg = vendor_binary("ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let workspace = FilterWorkspace(
            std::env::temp_dir().join(format!("openframe-cancel-test-{}", Uuid::new_v4())),
        );
        fs::create_dir(&workspace.0).unwrap();
        let registration = RegisteredRender::start(None, None).unwrap();
        let active = Arc::clone(&registration.job);
        let path = workspace.0.clone();
        let worker = std::thread::spawn(move || {
            let mut command = hidden_command(&ffmpeg);
            command.args([
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-progress",
                "pipe:1",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "color=size=64x64:rate=30:duration=12",
                "-f",
                "null",
                "-",
            ]);
            run_ffmpeg(command, &path, 12.0, Some(&active))
        });
        let started = std::time::Instant::now();
        while registration.job.child.lock().unwrap().is_none() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(4),
                "child did not start"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(cancel_job(registration.id.to_string()).unwrap());
        let error = worker.join().unwrap().unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert!(started.elapsed().as_secs() < 10);
    }

    #[test]
    fn exports_overlapping_layers_to_playable_mp4() {
        let directory =
            std::env::temp_dir().join(format!("openframe-compositor-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let source_path = directory.join("source.mp4");
        let output = directory.join("output.mp4");
        let ffmpeg = vendor_binary("ffmpeg");
        let ffprobe = vendor_binary("ffprobe");
        let lut_path = directory.join("a client's grade.cube");
        fs::write(
            &lut_path,
            "TITLE \"OpenFrame identity\"\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
        )
        .unwrap();
        let status = hidden_command(&ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&source_path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let asset = MediaAsset {
            id: "asset".into(),
            name: "source.mp4".into(),
            path: source_path.to_string_lossy().into_owned(),
            kind: "video".into(),
            duration_us: 1_000_000,
            width: Some(320),
            height: Some(180),
            codec: Some("h264".into()),
            size_bytes: None,
            missing: Some(false),
            proxy_path: None,
            proxy_enabled: false,
            proxy_status: "none".into(),
            proxy_resolution: None,
            proxy_quality: None,
            proxy_source_fingerprint: None,
            favorite: false,
            has_audio: Some(true),
        };
        let mut top = sample_item("top", "asset", "top-track", 0);
        top.restore_video = true;
        top.speech_cleanup = true;
        top.duck_role = Some("speech".into());
        top.scale = 0.5;
        top.position_x = 100.0;
        top.blend_mode = "screen".into();
        top.reversed = true;
        top.mask = MaskSettings {
            r#type: "ellipse".into(),
            width: 0.8,
            height: 0.8,
            feather: 0.05,
            ..MaskSettings::default()
        };
        top.effects.push(EffectInstance {
            id: "gray".into(),
            r#type: "grayscale".into(),
            enabled: true,
            amount: 0.5,
        });
        top.transition_in = TransitionSettings {
            r#type: "fade".into(),
            duration_us: 200_000,
        };
        top.keyframes.push(Keyframe {
            id: "move".into(),
            time_us: 800_000,
            easing: "ease-in-out".into(),
            position_x: -100.0,
            position_y: 40.0,
            scale: 0.8,
            rotation: 12.0,
            opacity: 0.7,
            brightness: 0.1,
            contrast: 1.1,
            saturation: 0.9,
        });
        top.speed_points = vec![crate::project::SpeedPoint {
            id: "ramp".into(),
            time_us: 800_000,
            rate: 1.2,
            easing: "ease-in-out".into(),
        }];
        top.advanced_color.exposure = 0.1;
        top.advanced_color.vibrance = 0.15;
        top.advanced_color.temperature = 0.1;
        top.advanced_color.tint = -0.05;
        top.advanced_color.highlights = 0.1;
        top.advanced_color.shadows = -0.1;
        top.advanced_color.whites = 0.1;
        top.advanced_color.blacks = -0.1;
        top.advanced_color.fade = 0.05;
        top.lut_path = Some(lut_path.to_string_lossy().into_owned());
        top.lut_intensity = 0.8;
        top.stabilization.enabled = true;
        top.chroma_key.enabled = true;
        top.chroma_key.spill = 0.0;
        top.chroma_key.opacity = 0.85;
        top.motion_tracking.analyzed = true;
        top.motion_tracking.points = vec![
            crate::project::TrackingPoint {
                time_us: 0,
                x: 0.5,
                y: 0.5,
                confidence: 1.0,
            },
            crate::project::TrackingPoint {
                time_us: 800_000,
                x: 0.55,
                y: 0.52,
                confidence: 0.9,
            },
        ];
        let mut bottom = sample_item("bottom", "asset", "bottom-track", 0);
        bottom.playback_rate = 0.5;
        bottom.interpolate_motion = true;
        bottom.duck_role = Some("music".into());
        bottom.auto_background.enabled = true;
        bottom.auto_background.sampled_color = "#000000".into();
        let mut project = Project {
            schema_version: 1,
            id: "project".into(),
            name: "Compositor".into(),
            created_at: "2026-08-13T00:00:00Z".into(),
            modified_at: "2026-08-13T00:00:00Z".into(),
            project_path: None,
            workspace: "video".into(),
            assets: vec![asset],
            favorite_asset_ids: Vec::new(),
            design: None,
            sequence: Sequence {
                id: "sequence".into(),
                name: "Main".into(),
                width: 640,
                height: 360,
                frame_rate: Rational {
                    numerator: 30,
                    denominator: 1,
                },
                captions: vec![Caption {
                    id: "caption".into(),
                    start_us: 0,
                    end_us: 900_000,
                    text: r"Client's edit: C:\shots\clip — 100%".into(),
                    words: Vec::new(),
                    style: Default::default(),
                }],
                markers: Vec::new(),
                compound: false,
                parent_sequence_id: None,
                tracks: vec![
                    Track {
                        id: "top-track".into(),
                        name: "Video 1".into(),
                        kind: "video".into(),
                        locked: false,
                        muted: false,
                        visible: true,
                        gain: 1.0,
                        pan: 0.0,
                        solo: false,
                        items: vec![top],
                    },
                    Track {
                        id: "bottom-track".into(),
                        name: "Video 2".into(),
                        kind: "video".into(),
                        locked: false,
                        muted: false,
                        visible: true,
                        gain: 1.0,
                        pan: 0.0,
                        solo: false,
                        items: vec![bottom],
                    },
                ],
            },
            sequences: Vec::new(),
            active_sequence_id: String::new(),
            settings: Default::default(),
            analyses: Vec::new(),
            transcripts: Vec::new(),
            tracking_data: Vec::new(),
            image_guides: Vec::new(),
        };
        let job = RegisteredRender::start(None, None).unwrap();
        export(&project, &output, &ffmpeg, &ffprobe, None, Some(&job.job)).unwrap();
        let probe_output = hidden_command(&ffprobe)
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&output)
            .output()
            .unwrap();
        assert!(probe_output.status.success());
        let value: Value = serde_json::from_slice(&probe_output.stdout).unwrap();
        let streams = value["streams"].as_array().unwrap();
        assert!(streams.iter().any(|stream| stream["codec_type"] == "video"));
        assert!(streams.iter().any(|stream| stream["codec_type"] == "audio"));
        let saved_path = directory.join("backup-check.ofp");
        let saved = saved_path.to_string_lossy().into_owned();
        let base_name = project.name.clone();
        for revision in 0..5 {
            project.name = format!("Revision {revision}");
            crate::project::save_project(saved.clone(), project.clone()).unwrap();
        }
        for (slot, revision) in [(1, 3), (2, 2), (3, 1)] {
            let backup: Project = serde_json::from_slice(
                &fs::read(saved_path.with_extension(format!("backup-{slot}.ofp"))).unwrap(),
            )
            .unwrap();
            assert_eq!(backup.name, format!("Revision {revision}"));
        }
        project.name = base_name;
        let original = fs::read(&output).unwrap();
        let missing_encoder = directory.join("nonexistent-ffmpeg");
        assert!(export(&project, &output, &missing_encoder, &ffprobe, None, None).is_err());
        assert_eq!(fs::read(&output).unwrap(), original);
        fs::write(&lut_path, "invalid LUT contents").unwrap();
        assert!(export(&project, &output, &ffmpeg, &ffprobe, None, None).is_err());
        assert_eq!(fs::read(&output).unwrap(), original);
        assert!(fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|entry| entry.path().to_string_lossy().ends_with(".ffmpeg.log")));
        assert!(!fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|entry| entry.path().to_string_lossy().ends_with(".partial.mp4")));

        project.sequence.width = 64;
        project.sequence.height = 64;
        project.sequence.captions.clear();
        project.sequence.tracks.truncate(1);
        project.sequence.tracks[0].items = (0..300)
            .map(|index| {
                let mut item = sample_item(
                    &format!("clip-{index}"),
                    "asset",
                    "top-track",
                    index * 40_000,
                );
                item.duration_us = 40_000;
                item
            })
            .collect();
        export(&project, &output, &ffmpeg, &ffprobe, None, None).unwrap();
        assert!(probe(&output, &ffprobe).unwrap().duration_us >= 11_900_000);
        fs::remove_dir_all(directory).unwrap();
    }
}
