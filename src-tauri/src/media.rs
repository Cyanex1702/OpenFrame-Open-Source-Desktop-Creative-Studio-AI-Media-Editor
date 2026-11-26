use crate::{
    analysis,
    error::{AppError, AppResult},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::Manager;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub kind: String,
    pub duration_us: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub codec: Option<String>,
    pub size_bytes: u64,
    pub has_audio: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_path: Option<String>,
}

#[tauri::command]
pub async fn probe_media(path: String, app: tauri::AppHandle) -> AppResult<ProbeResult> {
    let source = PathBuf::from(path);
    require_selected_media(&app, &source)?;
    let ffprobe = media_binary(&app, "ffprobe");
    let path = source.clone();
    let ffmpeg = media_binary(&app, "ffmpeg");
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::Io(std::io::Error::other(error)))?
        .join("proxies-v1");
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut info = probe(&path, &ffprobe)?;
        if info.kind == "image" && info.width.unwrap_or(0).max(info.height.unwrap_or(0)) > 8192 {
            info.proxy_path = Some(cache_large_preview(&path, &ffmpeg, &ffprobe, &cache)?);
        }
        Ok::<_, AppError>(info)
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    app.asset_protocol_scope()
        .allow_file(&source)
        .map_err(|error| AppError::Media(format!("Could not authorize media preview: {error}")))?;
    if let Some(proxy) = &result.proxy_path {
        app.asset_protocol_scope()
            .allow_file(proxy)
            .map_err(|error| {
                AppError::Media(format!("Could not authorize image preview: {error}"))
            })?;
    }
    Ok(result)
}

fn cache_large_preview(
    source: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    cache: &Path,
) -> AppResult<String> {
    let (key, _) = analysis::cache_key(source, "large-image-preview", "1", "max=3840")?;
    fs::create_dir_all(cache)?;
    let target = cache.join(format!("{key}.png"));
    if !target.is_file() || !probe(&target, ffprobe).is_ok_and(|meta| meta.kind == "image") {
        let partial = crate::export::RenderArtifact(
            target.with_extension(format!("{}.tmp.png", uuid::Uuid::new_v4())),
        );
        let result = hidden_command(ffmpeg)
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
                "format=rgba,scale=3840:3840:force_original_aspect_ratio=decrease",
                "-frames:v",
                "1",
                "-update",
                "1",
            ])
            .arg(&partial.0)
            .output()?;
        if !result.status.success() {
            return Err(AppError::Media(format!(
                "Could not create a smaller image preview: {}",
                String::from_utf8_lossy(&result.stderr)
            )));
        }
        probe(&partial.0, ffprobe)?;
        fs::rename(&partial.0, &target)?;
    }
    Ok(target.to_string_lossy().into_owned())
}

pub(crate) fn require_selected_media(app: &tauri::AppHandle, path: &Path) -> AppResult<()> {
    if !local_path(path) || !app.asset_protocol_scope().is_allowed(path) {
        return Err(AppError::InvalidInput(format!(
            "Select this local file before use: {}",
            path.display()
        )));
    }
    Ok(())
}

pub fn probe(path: &Path, ffprobe: &Path) -> AppResult<ProbeResult> {
    if !local_path(path) || !path.is_file() {
        return Err(AppError::InvalidInput(
            "The selected media file does not exist".into(),
        ));
    }
    let output = hidden_command(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,crypto,data",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|_| AppError::MissingFfmpeg)?;
    if !output.status.success() {
        return Err(AppError::Media(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let value: Value = serde_json::from_slice(&output.stdout)?;
    let streams = value["streams"]
        .as_array()
        .ok_or_else(|| AppError::Media("FFprobe returned no streams".into()))?;
    let video = streams.iter().find(|stream| {
        stream["codec_type"] == "video" && stream["disposition"]["attached_pic"].as_u64() != Some(1)
    });
    let has_audio = streams.iter().any(|stream| stream["codec_type"] == "audio");
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let format_name = value["format"]["format_name"].as_str().unwrap_or_default();
    let frame_count = video
        .and_then(|stream| stream["nb_frames"].as_str())
        .and_then(|raw| raw.parse::<u64>().ok());
    let still_container = format_name
        .split(',')
        .any(|format| format == "image2" || format.ends_with("_pipe"));
    let is_image = video.is_some()
        && (format_name == "gif"
            || (frame_count.unwrap_or(1) <= 1
                && (still_container
                    || (extension == "avif"
                        && video.is_some_and(|stream| stream["codec_name"] == "av1")))));
    let kind = if is_image {
        "image"
    } else if video.is_some() {
        "video"
    } else if has_audio {
        "audio"
    } else {
        return Err(AppError::Media(
            "No supported media stream was found".into(),
        ));
    };
    let duration = value["format"]["duration"]
        .as_str()
        .and_then(|raw| raw.parse::<f64>().ok())
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .or_else(|| {
            streams
                .iter()
                .filter_map(|stream| stream["duration"].as_str()?.parse::<f64>().ok())
                .filter(|duration| duration.is_finite() && *duration > 0.0)
                .reduce(f64::max)
        })
        .or_else(|| {
            (!is_image)
                .then(|| packet_duration(path, ffprobe))
                .flatten()
        })
        .unwrap_or(if is_image { 5.0 } else { 0.0 });
    let stream = video.or_else(|| streams.iter().find(|item| item["codec_type"] == "audio"));
    let width = stream.and_then(|v| v["width"].as_u64()).map(|v| v as u32);
    let height = stream.and_then(|v| v["height"].as_u64()).map(|v| v as u32);
    let orientation = stream.and_then(|v| {
        v["side_data_list"]
            .as_array()
            .and_then(|items| items.iter().find_map(|item| item["rotation"].as_i64()))
            .or_else(|| v["tags"]["rotate"].as_str()?.parse().ok())
    });
    let (width, height) = if orientation.is_some_and(|angle| angle.rem_euclid(180) == 90) {
        (height, width)
    } else {
        (width, height)
    };
    Ok(ProbeResult {
        kind: kind.into(),
        duration_us: (duration * 1_000_000.0).round() as i64,
        width,
        height,
        codec: stream
            .and_then(|v| v["codec_name"].as_str())
            .map(str::to_owned),
        size_bytes: fs::metadata(path)?.len(),
        has_audio,
        proxy_path: None,
    })
}

fn packet_duration(path: &Path, ffprobe: &Path) -> Option<f64> {
    let output = hidden_command(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,crypto,data",
            "-read_intervals",
            "%+#10000",
            "-show_packets",
            "-show_entries",
            "packet=pts_time,dts_time,duration_time",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value: Value = serde_json::from_slice(&output.stdout).ok()?;
    let mut start = f64::INFINITY;
    let mut end = f64::NEG_INFINITY;
    for packet in value["packets"].as_array()? {
        let timestamp = packet["pts_time"]
            .as_str()
            .and_then(|value| value.parse::<f64>().ok())
            .or_else(|| packet["dts_time"].as_str()?.parse().ok());
        if let Some(timestamp) = timestamp.filter(|value| value.is_finite()) {
            let duration = packet["duration_time"]
                .as_str()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(0.0);
            start = start.min(timestamp);
            end = end.max(timestamp + duration);
        }
    }
    (end > start).then_some(end - start)
}

pub(crate) fn local_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    if !path.is_absolute() {
        return false;
    }
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        Some(Component::RootDir) => !path.to_string_lossy().starts_with("//"),
        _ => false,
    }
}

pub fn media_binary(app: &tauri::AppHandle, program: &str) -> PathBuf {
    let executable = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    if let Ok(resources) = app.path().resource_dir() {
        let bundled = resources.join("ffmpeg").join(&executable);
        if bundled.is_file() {
            return bundled;
        }
    }
    let development = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("vendor")
        .join("ffmpeg")
        .join("bin")
        .join(&executable);
    if development.is_file() {
        return development;
    }
    PathBuf::from(executable)
}

pub fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}
fn persist_voice_recording(data: &[u8], extension: &str, directory: &Path) -> AppResult<PathBuf> {
    if data.is_empty() || data.len() > 512 * 1024 * 1024 {
        return Err(AppError::InvalidInput(
            "Voice recording data is empty or too large".into(),
        ));
    }
    let extension = extension.trim_start_matches('.').to_ascii_lowercase();
    if !matches!(extension.as_str(), "webm" | "ogg" | "wav" | "m4a") {
        return Err(AppError::InvalidInput(
            "Unsupported voice recording format".into(),
        ));
    }
    fs::create_dir_all(directory)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| AppError::InvalidInput(error.to_string()))?
        .as_millis();
    let path = directory.join(format!(
        "voice-over-{stamp}-{}.{extension}",
        uuid::Uuid::new_v4()
    ));
    fs::write(&path, data)?;
    Ok(path)
}

#[tauri::command]
pub fn save_voice_recording(
    request: tauri::ipc::Request<'_>,
    app: tauri::AppHandle,
) -> AppResult<String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::Io(std::io::Error::other(error)))?
        .join("recordings");
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err(AppError::InvalidInput(
            "Expected raw recording bytes".into(),
        ));
    };
    let extension = request
        .headers()
        .get("x-openframe-extension")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| AppError::InvalidInput("Missing recording format".into()))?;
    let path = persist_voice_recording(data, extension, &directory)?;
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|error| {
            AppError::Media(format!("Could not authorize recording preview: {error}"))
        })?;
    Ok(path.to_string_lossy().into_owned())
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioAnalysis {
    pub peaks: Vec<f32>,
    pub beats_us: Vec<i64>,
    pub bpm: Option<f32>,
    #[serde(default)]
    pub cache_key: String,
    #[serde(default)]
    pub source_fingerprint: String,
    #[serde(default = "audio_processor_version")]
    pub processor_version: String,
}
fn audio_processor_version() -> String {
    "audio-analysis-v2".into()
}

#[tauri::command]
pub async fn analyze_audio(
    path: String,
    buckets: usize,
    app: tauri::AppHandle,
) -> AppResult<AudioAnalysis> {
    let source = PathBuf::from(path);
    let ffmpeg = media_binary(&app, "ffmpeg");
    let cache = analysis::cache_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let parameters = format!("buckets={}", buckets.clamp(32, 512));
        let (key, fingerprint) = analysis::cache_key(&source, "audio-analysis", "2", &parameters)?;
        if let Some(cached) = analysis::load_json::<AudioAnalysis>(&cache, &key)? {
            return Ok(cached);
        }
        let mut result = analyze_audio_file(&source, &ffmpeg, buckets)?;
        result.cache_key = key.clone();
        result.source_fingerprint = fingerprint;
        let _ = analysis::store_json(&cache, &key, &result);
        Ok(result)
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))?
}

pub fn analyze_audio_file(path: &Path, ffmpeg: &Path, buckets: usize) -> AppResult<AudioAnalysis> {
    if !path.is_file() {
        return Err(AppError::InvalidInput(
            "The selected media file does not exist".into(),
        ));
    }
    let samples = decode_audio_samples(path, ffmpeg)?;
    if samples.is_empty() {
        return Err(AppError::Media(
            "The media file has no decodable audio samples".into(),
        ));
    }
    let count = buckets.clamp(32, 512);
    let chunk = samples.len().div_ceil(count);
    let peaks = (0..count)
        .map(|index| {
            samples
                .iter()
                .skip(index * chunk)
                .take(chunk)
                .fold(0.0f32, |peak, value| peak.max(value.abs()))
        })
        .collect();
    let energy: Vec<f32> = samples
        .chunks(40)
        .map(|values| values.iter().map(|value| value.abs()).sum::<f32>() / values.len() as f32)
        .collect();
    let mut beats = Vec::new();
    let mut last = -500_000i64;
    for index in 1..energy.len().saturating_sub(1) {
        let from = index.saturating_sub(25);
        let to = (index + 26).min(energy.len());
        let mean = energy[from..to].iter().sum::<f32>() / (to - from).max(1) as f32;
        let time = index as i64 * 20_000;
        if energy[index] > 0.035
            && energy[index] > mean * 1.65
            && energy[index] >= energy[index - 1]
            && energy[index] >= energy[index + 1]
            && time - last >= 220_000
        {
            beats.push(time);
            last = time;
        }
    }
    let mut intervals: Vec<i64> = beats
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|value| *value >= 250_000 && *value <= 1_500_000)
        .collect();
    intervals.sort();
    let bpm = intervals
        .get(intervals.len() / 2)
        .map(|value| 60_000_000.0f32 / *value as f32);
    Ok(AudioAnalysis {
        peaks,
        beats_us: beats,
        bpm,
        cache_key: String::new(),
        source_fingerprint: String::new(),
        processor_version: audio_processor_version(),
    })
}

fn decode_audio_samples(path: &Path, ffmpeg: &Path) -> AppResult<Vec<f32>> {
    let output = hidden_command(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-map", "0:a:0", "-vn", "-ac", "1", "-ar", "2000", "-f", "s16le", "pipe:1",
        ])
        .output()
        .map_err(|_| AppError::MissingFfmpeg)?;
    if !output.status.success() {
        return Err(AppError::Media(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output
        .stdout
        .chunks_exact(2)
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / i16::MAX as f32)
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SilenceRange {
    pub start_us: i64,
    pub end_us: i64,
    pub peak_db: f32,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SilenceAnalysis {
    pub ranges: Vec<SilenceRange>,
    pub threshold_db: f32,
    pub min_duration_ms: u32,
    pub duration_us: i64,
    pub cache_key: String,
    pub source_fingerprint: String,
    pub processor_version: String,
}

#[tauri::command]
pub async fn detect_silences(
    path: String,
    threshold_db: f32,
    min_duration_ms: u32,
    app: tauri::AppHandle,
) -> AppResult<SilenceAnalysis> {
    if !threshold_db.is_finite() || !(-80.0..=-6.0).contains(&threshold_db) {
        return Err(AppError::InvalidInput(
            "Silence threshold must be between -80 dB and -6 dB".into(),
        ));
    }
    if !(100..=30_000).contains(&min_duration_ms) {
        return Err(AppError::InvalidInput(
            "Minimum silence duration must be between 100 ms and 30 seconds".into(),
        ));
    }
    let source = PathBuf::from(path);
    let ffmpeg = media_binary(&app, "ffmpeg");
    let cache = analysis::cache_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let parameters = format!("threshold={threshold_db:.2};minimum={min_duration_ms}");
        let (key, fingerprint) =
            analysis::cache_key(&source, "silence-detection", "1", &parameters)?;
        if let Some(cached) = analysis::load_json::<SilenceAnalysis>(&cache, &key)? {
            return Ok(cached);
        }
        let samples = decode_audio_samples(&source, &ffmpeg)?;
        if samples.is_empty() {
            return Err(AppError::Media(
                "The media file has no decodable audio samples".into(),
            ));
        }
        let window_samples = 40usize;
        let windows: Vec<f32> = samples
            .chunks(window_samples)
            .map(|values| {
                values
                    .iter()
                    .fold(0.0f32, |peak, value| peak.max(value.abs()))
            })
            .collect();
        let threshold = 10.0f32.powf(threshold_db / 20.0);
        let minimum_windows = (min_duration_ms as usize).div_ceil(20);
        let mut ranges = Vec::new();
        let mut start = None;
        for index in 0..=windows.len() {
            let silent = index < windows.len() && windows[index] <= threshold;
            if silent && start.is_none() {
                start = Some(index);
            }
            if !silent {
                if let Some(from) = start.take() {
                    if index.saturating_sub(from) >= minimum_windows {
                        let peak = windows[from..index].iter().copied().fold(0.0f32, f32::max);
                        ranges.push(SilenceRange {
                            start_us: from as i64 * 20_000,
                            end_us: (index as i64 * 20_000).min(samples.len() as i64 * 500),
                            peak_db: 20.0 * peak.max(0.000_001).log10(),
                        });
                    }
                }
            }
        }
        let result = SilenceAnalysis {
            ranges,
            threshold_db,
            min_duration_ms,
            duration_us: samples.len() as i64 * 500,
            cache_key: key.clone(),
            source_fingerprint: fingerprint,
            processor_version: "silence-detection-v1".into(),
        };
        let _ = analysis::store_json(&cache, &key, &result);
        Ok(result)
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))?
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    fn vendor_binary(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("vendor")
            .join("ffmpeg")
            .join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }

    #[test]
    fn persists_bounded_voice_recordings() {
        let directory =
            std::env::temp_dir().join(format!("openframe-recording-{}", uuid::Uuid::new_v4()));
        let path = persist_voice_recording(b"voice-data", "webm", &directory).unwrap();
        assert_eq!(
            path.extension().and_then(|value| value.to_str()),
            Some("webm")
        );
        assert_eq!(fs::read(&path).unwrap(), b"voice-data");
        assert!(persist_voice_recording(b"voice-data", "exe", &directory).is_err());
        assert!(persist_voice_recording(&[], "webm", &directory).is_err());
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn probes_generated_video_metadata() {
        let directory =
            std::env::temp_dir().join(format!("openframe-probe-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("probe.mp4");
        let status = hidden_command(vendor_binary("ffmpeg"))
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=0xB9F75A:s=320x180:r=30:d=1",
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
            .arg(&source)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());

        let result = probe(&source, &vendor_binary("ffprobe")).unwrap();
        assert_eq!(result.kind, "video");
        assert_eq!(result.width, Some(320));
        assert_eq!(result.height, Some(180));
        assert_eq!(result.codec.as_deref(), Some("h264"));
        assert!(result.has_audio);
        assert!((900_000..=1_100_000).contains(&result.duration_us));
        assert!(result.size_bytes > 0);

        let analysis = analyze_audio_file(&source, &vendor_binary("ffmpeg"), 64).unwrap();
        assert_eq!(analysis.peaks.len(), 64);
        assert!(analysis.peaks.iter().copied().fold(0.0f32, f32::max) > 0.1);
        fs::remove_dir_all(directory).unwrap();
    }
}
