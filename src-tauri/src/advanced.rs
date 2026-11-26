use crate::{
    analysis,
    error::{AppError, AppResult},
    export::{verify_render, RenderArtifact},
    media::{hidden_command, media_binary, probe},
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::Manager;
use uuid::Uuid;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCapabilities {
    pub filters: Vec<String>,
    pub hardware_encoders: Vec<String>,
    pub semantic_background_model_installed: bool,
    pub transcription_model_installed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionPoint {
    pub time_us: i64,
    pub x: f32,
    pub y: f32,
    pub confidence: f32,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyResult {
    pub path: String,
    pub source_fingerprint: String,
    pub resolution: u32,
    pub quality: String,
}

#[tauri::command]
pub async fn detect_media_capabilities(app: tauri::AppHandle) -> AppResult<MediaCapabilities> {
    let ffmpeg = media_binary(&app, "ffmpeg");
    tauri::async_runtime::spawn_blocking(move || detect_capabilities(&ffmpeg))
        .await
        .map_err(|error| AppError::Media(error.to_string()))?
}

#[tauri::command]
pub async fn generate_proxy(
    path: String,
    resolution: u32,
    quality: String,
    app: tauri::AppHandle,
) -> AppResult<ProxyResult> {
    if !matches!(resolution, 540 | 720 | 960) {
        return Err(AppError::InvalidInput(
            "Proxy resolution must be 540, 720, or 960".into(),
        ));
    }
    if !matches!(quality.as_str(), "small" | "balanced" | "high") {
        return Err(AppError::InvalidInput(
            "Unknown proxy quality preset".into(),
        ));
    }
    let source = PathBuf::from(path);
    crate::media::require_selected_media(&app, &source)?;
    let ffmpeg = media_binary(&app, "ffmpeg");
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::Io(std::io::Error::other(error)))?
        .join("proxies-v1");
    let parameters = format!("resolution={resolution};quality={quality}");
    let (key, fingerprint) = analysis::cache_key(&source, "video-proxy", "1", &parameters)?;
    let target = directory.join(format!("{key}.mp4"));
    let ffprobe = media_binary(&app, "ffprobe");
    let target_for_worker = target.clone();
    let quality_for_worker = quality.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        generate_proxy_file(
            &source,
            &ffmpeg,
            &ffprobe,
            &target_for_worker,
            resolution,
            &quality_for_worker,
        )
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    app.asset_protocol_scope()
        .allow_file(&target)
        .map_err(|error| AppError::Media(format!("Could not authorize proxy preview: {error}")))?;
    Ok(ProxyResult {
        path,
        source_fingerprint: fingerprint,
        resolution,
        quality,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToneSample {
    luma: f64,
    contrast_span: f64,
    saturation: f64,
}

#[tauri::command]
pub async fn sample_clip_tone(
    path: String,
    start_us: i64,
    duration_us: i64,
    app: tauri::AppHandle,
) -> AppResult<ToneSample> {
    let source = PathBuf::from(path);
    crate::media::require_selected_media(&app, &source)?;
    let ffmpeg = media_binary(&app, "ffmpeg");
    tauri::async_runtime::spawn_blocking(move || {
        sample_tone(&source, start_us, duration_us, &ffmpeg)
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))?
}

fn sample_tone(
    source: &Path,
    start_us: i64,
    duration_us: i64,
    ffmpeg: &Path,
) -> AppResult<ToneSample> {
    let start = format!("{:.6}", start_us.max(0) as f64 / 1_000_000.0);
    let duration = format!(
        "{:.6}",
        duration_us.clamp(250_000, 12_000_000) as f64 / 1_000_000.0
    );
    let output = hidden_command(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,crypto,data",
            "-ss",
            &start,
            "-i",
        ])
        .arg(source)
        .args([
            "-map",
            "0:V:0",
            "-t",
            &duration,
            "-vf",
            "fps=4,scale=128:-2,format=yuv420p,signalstats,metadata=mode=print:file=-",
            "-frames:v",
            "48",
            "-an",
            "-f",
            "null",
            "-",
        ])
        .output()?;
    if !output.status.success() {
        check(output)?;
        unreachable!();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let median = |name: &str| {
        let prefix = format!("lavfi.signalstats.{name}=");
        let mut values = text
            .lines()
            .filter_map(|line| line.trim().strip_prefix(&prefix)?.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .collect::<Vec<_>>();
        values.sort_by(f64::total_cmp);
        values
            .get(values.len() / 2)
            .copied()
            .ok_or_else(|| AppError::Media("No video frames were available to sample".into()))
    };
    Ok(ToneSample {
        luma: median("YAVG")?,
        contrast_span: (median("YHIGH")? - median("YLOW")?).max(1.0),
        saturation: median("SATAVG")?,
    })
}

#[tauri::command]
pub async fn detect_scenes(path: String, app: tauri::AppHandle) -> AppResult<Vec<i64>> {
    let source = PathBuf::from(path);
    crate::media::require_selected_media(&app, &source)?;
    let ffmpeg = media_binary(&app, "ffmpeg");
    tauri::async_runtime::spawn_blocking(move || find_scene_cuts(&source, &ffmpeg))
        .await
        .map_err(|error| AppError::Media(error.to_string()))?
}

fn find_scene_cuts(source: &Path, ffmpeg: &Path) -> AppResult<Vec<i64>> {
    let output = hidden_command(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "info",
            "-nostats",
            "-protocol_whitelist",
            "file,crypto,data",
            "-i",
        ])
        .arg(source)
        .args([
            "-map",
            "0:V:0",
            "-vf",
            r"scale=320:-2,select=gt(scene\,0.36),showinfo",
            "-frames:v",
            "500",
            "-t",
            "7200",
            "-an",
            "-f",
            "null",
            "-",
        ])
        .output()?;
    if !output.status.success() {
        return Err(AppError::Media(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let mut cuts = Vec::new();
    for line in String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| line.contains("showinfo"))
    {
        if let Some(seconds) = line
            .split_once("pts_time:")
            .and_then(|(_, tail)| tail.split_whitespace().next())
            .and_then(|value| value.parse::<f64>().ok())
        {
            let timestamp = (seconds * 1_000_000.0).round() as i64;
            if seconds.is_finite()
                && seconds > 0.0
                && cuts
                    .last()
                    .is_none_or(|previous| timestamp - previous >= 250_000)
            {
                cuts.push(timestamp);
            }
        }
    }
    Ok(cuts)
}

#[tauri::command]
pub async fn analyze_motion(path: String, app: tauri::AppHandle) -> AppResult<Vec<MotionPoint>> {
    let source = PathBuf::from(path);
    crate::media::require_selected_media(&app, &source)?;
    let ffmpeg = media_binary(&app, "ffmpeg");
    let ffprobe = media_binary(&app, "ffprobe");
    tauri::async_runtime::spawn_blocking(move || analyze_motion_file(&source, &ffmpeg, &ffprobe))
        .await
        .map_err(|error| AppError::Media(error.to_string()))?
}
#[tauri::command]
pub async fn transcribe_local(
    path: String,
    model_path: String,
    language: Option<String>,
    translate: Option<bool>,
    word_timing: Option<bool>,
    app: tauri::AppHandle,
) -> AppResult<String> {
    let source = PathBuf::from(path);
    crate::media::require_selected_media(&app, &source)?;
    let model = PathBuf::from(model_path);
    let ffmpeg = media_binary(&app, "ffmpeg");
    let whisper = crate::models::runtime_path(&app)?;
    let language = language.unwrap_or_else(|| "auto".into());
    if language != "auto"
        && !(language.len() == 2 && language.bytes().all(|byte| byte.is_ascii_lowercase()))
    {
        return Err(AppError::InvalidInput(
            "Choose Auto or a two-letter caption language".into(),
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        transcribe_local_file(
            &source,
            &model,
            &ffmpeg,
            &whisper,
            &language,
            translate.unwrap_or(false),
            word_timing.unwrap_or(false),
        )
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))?
}

struct TranscriptionScratch<'a>(&'a Path);

impl Drop for TranscriptionScratch<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0);
    }
}

fn transcribe_local_file(
    source: &Path,
    model: &Path,
    ffmpeg: &Path,
    whisper: &Path,
    language: &str,
    translate: bool,
    word_timing: bool,
) -> AppResult<String> {
    if !source.is_file() {
        return Err(AppError::InvalidInput(
            "The source media file does not exist".into(),
        ));
    }
    if !model.is_file() {
        return Err(AppError::InvalidInput(
            "The transcription model file does not exist".into(),
        ));
    }
    if !whisper.is_file() {
        return Err(AppError::InvalidInput(
            "Install the local Whisper runtime in Models first".into(),
        ));
    }
    let directory = std::env::temp_dir().join(format!("openframe-transcribe-{}", Uuid::new_v4()));
    fs::create_dir_all(&directory)?;
    let _cleanup = TranscriptionScratch(&directory);
    let wav = directory.join("speech.wav");
    let output_base = directory.join("captions");
    let extract = hidden_command(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostats",
            "-y",
            "-protocol_whitelist",
            "file,crypto,data",
            "-i",
        ])
        .arg(source)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(&wav)
        .output()
        .map_err(|error| AppError::Media(format!("Could not start FFmpeg: {error}")))?;
    check(extract)?;
    let mut command = hidden_command(whisper);
    command.args(["-l", language]);
    if translate {
        command.arg("-tr");
    }
    if word_timing {
        command.args(["-ml", "1", "-sow"]);
    }
    let output = command
        .arg("-m")
        .arg(model)
        .arg("-f")
        .arg(&wav)
        .args(["-osrt", "-of"])
        .arg(&output_base)
        .output()
        .map_err(|error| {
            AppError::Media(format!("Could not launch local transcription: {error}"))
        })?;
    let result = check(output).and_then(|_| {
        fs::read_to_string(output_base.with_extension("srt")).map_err(|error| {
            AppError::Media(format!(
                "Local transcription produced no SRT output: {error}"
            ))
        })
    });
    result
}
fn detect_capabilities(ffmpeg: &Path) -> AppResult<MediaCapabilities> {
    let filters_output = hidden_command(ffmpeg)
        .args(["-hide_banner", "-filters"])
        .output()
        .map_err(|error| AppError::Media(format!("Could not start FFmpeg: {error}")))?;
    let encoders_output = hidden_command(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .map_err(|error| AppError::Media(format!("Could not start FFmpeg: {error}")))?;
    let filters_text = String::from_utf8_lossy(&filters_output.stdout);
    let encoders_text = String::from_utf8_lossy(&encoders_output.stdout);
    let filters = [
        "chromakey",
        "despill",
        "drawtext",
        "subtitles",
        "lut3d",
        "deshake",
        "vidstabdetect",
        "vibrance",
        "exposure",
    ]
    .into_iter()
    .filter(|name| filters_text.contains(name))
    .map(str::to_owned)
    .collect();
    let hardware_encoders = ["h264_nvenc", "h264_qsv", "h264_amf"]
        .into_iter()
        .filter(|name| encoders_text.contains(name))
        .map(str::to_owned)
        .collect();
    Ok(MediaCapabilities {
        filters,
        hardware_encoders,
        semantic_background_model_installed: false,
        transcription_model_installed: false,
    })
}

fn generate_proxy_file(
    source: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    target: &Path,
    resolution: u32,
    quality: &str,
) -> AppResult<String> {
    if !source.is_file() {
        return Err(AppError::InvalidInput(
            "The source media file does not exist".into(),
        ));
    }
    if target.is_file() && verify_render(target, ffprobe).is_ok() {
        return Ok(target.to_string_lossy().into_owned());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let crf = match quality {
        "small" => "32",
        "high" => "23",
        _ => "28",
    };
    let scale = format!("scale=w='min({resolution},iw)':h=-2");
    let partial = RenderArtifact(target.with_extension(format!("{}.tmp.mp4", Uuid::new_v4())));
    let output = hidden_command(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostats",
            "-y",
            "-protocol_whitelist",
            "file,crypto,data",
            "-i",
        ])
        .arg(source)
        .args([
            "-vf",
            &scale,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            crf,
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
            "-movflags",
            "+faststart",
        ])
        .arg(&partial.0)
        .output()
        .map_err(|error| AppError::Media(format!("Could not start FFmpeg: {error}")))?;
    check(output)?;
    verify_render(&partial.0, ffprobe)?;
    fs::rename(&partial.0, target)?;
    Ok(target.to_string_lossy().into_owned())
}

fn analyze_motion_file(
    source: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
) -> AppResult<Vec<MotionPoint>> {
    if probe(source, ffprobe)?.kind != "video" {
        return Err(AppError::InvalidInput(
            "Choose a video for motion tracking".into(),
        ));
    }
    const WIDTH: usize = 120;
    const HEIGHT: usize = 68;
    const RADIUS: usize = 6;
    const FPS: i64 = 5;
    let output = hidden_command(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostats",
            "-protocol_whitelist",
            "file,crypto,data",
            "-i",
        ])
        .arg(source)
        .args([
            "-map",
            "0:V:0",
            "-vf",
            "fps=5,scale=120:68,format=gray",
            "-frames:v",
            "1500",
            "-an",
            "-c:v",
            "rawvideo",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(|error| AppError::Media(format!("Could not start FFmpeg: {error}")))?;
    if !output.status.success() {
        check(output)?;
        unreachable!();
    }
    let mut frames = output.stdout.chunks_exact(WIDTH * HEIGHT);
    let first = frames
        .next()
        .ok_or_else(|| AppError::Media("No frames were available for tracking".into()))?;
    let patch = |frame: &[u8], x: usize, y: usize| {
        (y - RADIUS..=y + RADIUS)
            .flat_map(|row| {
                frame[row * WIDTH + x - RADIUS..=row * WIDTH + x + RADIUS]
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>()
    };
    let mut x = WIDTH / 2;
    let mut y = HEIGHT / 2;
    let mut texture = 0.0f32;
    for cy in (HEIGHT / 4..HEIGHT * 3 / 4).step_by(4) {
        for cx in (WIDTH / 4..WIDTH * 3 / 4).step_by(4) {
            let values = patch(first, cx, cy);
            let mean = values.iter().map(|value| *value as f32).sum::<f32>() / values.len() as f32;
            let variance = values
                .iter()
                .map(|value| (*value as f32 - mean).powi(2))
                .sum::<f32>()
                / values.len() as f32;
            if variance > texture {
                texture = variance;
                (x, y) = (cx, cy);
            }
        }
    }
    let template = patch(first, x, y);
    let texture_score = (texture.sqrt() / 20.0).clamp(0.0, 1.0);
    let point = |index: i64, x: usize, y: usize, confidence: f32| MotionPoint {
        time_us: index * 1_000_000 / FPS,
        x: x as f32 / WIDTH as f32,
        y: y as f32 / HEIGHT as f32,
        confidence,
    };
    let mut points = vec![point(0, x, y, texture_score)];
    for (index, frame) in frames.enumerate() {
        let mut best = (u32::MAX, x, y);
        for cy in y.saturating_sub(9).max(RADIUS)..=(y + 9).min(HEIGHT - RADIUS - 1) {
            for cx in x.saturating_sub(12).max(RADIUS)..=(x + 12).min(WIDTH - RADIUS - 1) {
                let mut error = 0u32;
                for (offset, value) in template.iter().enumerate() {
                    let row = cy - RADIUS + offset / (2 * RADIUS + 1);
                    let column = cx - RADIUS + offset % (2 * RADIUS + 1);
                    error += u32::from(value.abs_diff(frame[row * WIDTH + column]));
                }
                if error < best.0
                    || (error == best.0
                        && cx.abs_diff(x) + cy.abs_diff(y)
                            < best.1.abs_diff(x) + best.2.abs_diff(y))
                {
                    best = (error, cx, cy);
                }
            }
        }
        let similarity = 1.0 - best.0 as f32 / (template.len() as f32 * 255.0);
        let confidence = similarity.powi(4) * texture_score;
        if confidence >= 0.2 {
            (x, y) = (best.1, best.2);
        }
        points.push(point(index as i64 + 1, x, y, confidence));
    }
    Ok(points)
}

fn check(output: std::process::Output) -> AppResult<()> {
    if output.status.success() {
        Ok(())
    } else {
        Err(AppError::Media(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Stdio};
    use uuid::Uuid;
    fn vendor(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("vendor")
            .join("ffmpeg")
            .join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }
    #[test]
    fn finds_a_hard_cut_in_generated_video() {
        let ffmpeg = vendor("ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let video = RenderArtifact(
            std::env::temp_dir().join(format!("openframe-scenes-{}.mp4", Uuid::new_v4())),
        );
        let output = hidden_command(&ffmpeg)
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=96x64:r=20:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=white:s=96x64:r=20:d=1",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0",
                "-c:v",
                "libx264",
            ])
            .arg(&video.0)
            .output()
            .unwrap();
        assert!(output.status.success());
        let tone = sample_tone(&video.0, 1_000_000, 1_000_000, &ffmpeg).unwrap();
        assert!(tone.luma > 220.0);
        let cuts = find_scene_cuts(&video.0, &ffmpeg).unwrap();
        assert!(
            cuts.iter().any(|time| (950_000..=1_050_000).contains(time)),
            "{cuts:?}"
        );
    }

    #[test]
    fn detects_bundled_advanced_capabilities() {
        let capabilities = detect_capabilities(&vendor("ffmpeg")).unwrap();
        assert!(capabilities.filters.contains(&"chromakey".into()));
        assert!(capabilities.filters.contains(&"lut3d".into()));
        assert!(capabilities
            .hardware_encoders
            .contains(&"h264_nvenc".into()));
    }
    #[test]
    fn generates_proxy_and_motion_points_without_touching_source() {
        let directory =
            std::env::temp_dir().join(format!("openframe-advanced-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("moving.mp4");
        let status = hidden_command(vendor("ffmpeg"))
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=640x360:r=30:d=1",
                "-vf",
                "drawbox=x=50+200*t:y=100:w=80:h=80:color=white:t=fill",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let original = fs::metadata(&source).unwrap().len();
        let target = directory.join("proxy.mp4");
        let proxy = generate_proxy_file(
            &source,
            &vendor("ffmpeg"),
            &vendor("ffprobe"),
            &target,
            540,
            "balanced",
        )
        .unwrap();
        assert!(Path::new(&proxy).is_file());
        assert_eq!(fs::metadata(&source).unwrap().len(), original);
        let points = analyze_motion_file(&source, &vendor("ffmpeg"), &vendor("ffprobe")).unwrap();
        assert!(!points.is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
}
