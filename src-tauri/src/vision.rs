use crate::{
    error::{AppError, AppResult},
    export::RenderArtifact,
    media::{hidden_command, media_binary, probe, require_selected_media},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::Manager;
use uuid::Uuid;

const WORKER: &str = include_str!("../../scripts/openframe_vision.py");
const MATTE_SHA256: &str = "88d4531297118f595bf2fd60f6f566aec2e559393802d1f436c380f0cbbd2828";

#[tauri::command]
pub async fn vision_analyze(
    path: String,
    mode: String,
    start_us: i64,
    duration_us: i64,
    region: Option<[f64; 4]>,
    app: tauri::AppHandle,
) -> AppResult<Value> {
    let source = PathBuf::from(path);
    require_selected_media(&app, &source)?;
    if !matches!(
        mode.as_str(),
        "face"
            | "privacy"
            | "matte"
            | "track"
            | "esrgan"
            | "rife"
            | "deepfilter"
            | "cotracker"
            | "dereverb"
    ) || start_us < 0
        || duration_us <= 0
        || duration_us > 120_000_000
    {
        return Err(AppError::InvalidInput(
            "Choose a video segment of up to two minutes for this local tool".into(),
        ));
    }
    if matches!(mode.as_str(), "esrgan" | "rife") && duration_us > 8_000_000 {
        return Err(AppError::InvalidInput(
            "Select up to eight seconds for GPU video enhancement".into(),
        ));
    }
    if mode == "cotracker" && duration_us > 6_000_000 {
        return Err(AppError::InvalidInput(
            "Select up to six seconds for CoTracker3".into(),
        ));
    }
    if mode == "dereverb" && !(500_000..=30_000_000).contains(&duration_us) {
        return Err(AppError::InvalidInput(
            "Select between half a second and 30 seconds for echo reduction".into(),
        ));
    }
    let region = region.unwrap_or([0.25, 0.25, 0.5, 0.5]);
    let [x, y, width, height] = region;
    if region
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
        || width < 0.04
        || height < 0.04
        || x + width > 1.0
        || y + height > 1.0
    {
        return Err(AppError::InvalidInput(
            "Keep the tracking box inside the source frame".into(),
        ));
    }
    let ffmpeg = media_binary(&app, "ffmpeg");
    let ffprobe = media_binary(&app, "ffprobe");
    let runtime = app
        .path()
        .app_local_data_dir()
        .map_err(|error| AppError::Media(error.to_string()))?
        .join("vision-runtime");
    let recordings = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::Media(error.to_string()))?
        .join("recordings");
    let result = tauri::async_runtime::spawn_blocking(move || {
        process(
            &source,
            &mode,
            start_us,
            duration_us,
            region,
            &runtime,
            &recordings,
            &ffmpeg,
            &ffprobe,
        )
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    if let Some(path) = result["path"].as_str() {
        app.asset_protocol_scope()
            .allow_file(path)
            .map_err(|error| AppError::Media(error.to_string()))?;
    }
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn process(
    source: &Path,
    mode: &str,
    start_us: i64,
    duration_us: i64,
    region: [f64; 4],
    runtime: &Path,
    recordings: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
) -> AppResult<Value> {
    let tracking = mode == "cotracker";
    let python_home = if tracking {
        runtime.with_file_name("stems-runtime")
    } else {
        runtime.to_path_buf()
    };
    let python = python_home.join("Scripts/python.exe");
    if !python.is_file() {
        return Err(AppError::InvalidInput(
            if tracking {
                "Run Setup-OpenFrame-Tracking.bat before using CoTracker3"
            } else {
                "Run Setup-OpenFrame-Vision.bat before using local vision tools"
            }
            .into(),
        ));
    }
    let model = if tracking {
        runtime
            .with_file_name("cotracker-runtime")
            .join("scaled_offline.pth")
    } else {
        runtime.join("rvm_mobilenetv3_fp32.onnx")
    };
    if tracking && !model.is_file() {
        return Err(AppError::InvalidInput(
            "Run Setup-OpenFrame-Tracking.bat before using CoTracker3".into(),
        ));
    }
    if matches!(mode, "matte" | "face") {
        if !model.is_file()
            || fs::metadata(&model)?.len() > 16 * 1024 * 1024
            || format!("{:x}", Sha256::digest(fs::read(&model)?)) != MATTE_SHA256
        {
            return Err(AppError::InvalidInput(
                "The approved matting model is missing or changed. Run vision setup again.".into(),
            ));
        }
    }
    let info = probe(source, ffprobe)?;
    let enhancement = matches!(mode, "esrgan" | "rife" | "deepfilter" | "dereverb");
    let audio_only = matches!(mode, "deepfilter" | "dereverb");
    let install = runtime.with_file_name("enhancement-runtime");
    if enhancement
        && mode != "dereverb"
        && !install
            .join(mode)
            .join(match mode {
                "esrgan" => "realesrgan-ncnn-vulkan.exe",
                "rife" => "rife-ncnn-vulkan.exe",
                _ => "deep-filter.exe",
            })
            .is_file()
    {
        return Err(AppError::InvalidInput(
            "Run Setup-OpenFrame-Enhancement.bat to install this tool".into(),
        ));
    }
    if audio_only && !info.has_audio {
        return Err(AppError::InvalidInput(
            "Select a clip with an audio stream".into(),
        ));
    }
    let (Some(width), Some(height)) = (
        info.width.or(audio_only.then_some(2)),
        info.height.or(audio_only.then_some(2)),
    ) else {
        return Err(AppError::InvalidInput(
            "Cannot read video dimensions".into(),
        ));
    };
    if (!audio_only && info.kind != "video")
        || width == 0
        || height == 0
        || start_us >= info.duration_us
    {
        return Err(AppError::InvalidInput(
            "Select a valid segment of a local video".into(),
        ));
    }
    let mode_limit = if tracking {
        320.0
    } else if matches!(mode, "face" | "track" | "esrgan") {
        480.0
    } else {
        640.0
    };
    let scale = (mode_limit / width.max(height) as f64).min(1.0);
    let width = ((width as f64 * scale).round() as u32)
        .max(2)
        .next_multiple_of(2);
    let height = ((height as f64 * scale).round() as u32)
        .max(2)
        .next_multiple_of(2);
    fs::create_dir_all(recordings)?;
    let (extension, kind) = match mode {
        "matte" => ("webm", "video"),
        "deepfilter" | "dereverb" => ("wav", "audio"),
        _ => ("mp4", "video"),
    };
    let target = recordings.join(format!("vision-{mode}-{}.{extension}", Uuid::new_v4()));
    let temporary = RenderArtifact(target.with_extension(format!("partial.{extension}")));
    let mut command = hidden_command(python);
    let worker = if tracking {
        include_str!("../../scripts/openframe_cotracker.py")
    } else if enhancement {
        include_str!("../../scripts/openframe_enhance.py")
    } else {
        WORKER
    };
    command
        .args(["-I", "-c", worker, "--mode", mode, "--ffmpeg"])
        .arg(ffmpeg)
        .arg("--input")
        .arg(source)
        .arg("--output")
        .arg(&temporary.0);
    if enhancement {
        command.arg("--install").arg(install);
        if info.has_audio {
            command.arg("--audio");
        }
    } else {
        command.arg("--model").arg(model).arg("--region").arg(
            region
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    let output = command
        .args([
            "--width",
            &width.to_string(),
            "--height",
            &height.to_string(),
            "--rate",
            if mode == "face" {
                "5"
            } else if tracking {
                "8"
            } else if matches!(mode, "track" | "esrgan") {
                "12"
            } else {
                "24"
            },
            "--start",
            &format!("{:.6}", start_us as f64 / 1_000_000.0),
            "--duration",
            &format!(
                "{:.6}",
                duration_us.min(info.duration_us - start_us) as f64 / 1_000_000.0
            ),
        ])
        .output()
        .map_err(|error| AppError::Media(format!("Could not launch the vision worker: {error}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Media(format!(
            "Local vision failed: {}",
            detail.chars().take(2800).collect::<String>()
        )));
    }
    let evidence: Value = serde_json::from_slice(&output.stdout)?;
    if matches!(mode, "face" | "track" | "cotracker") {
        return Ok(evidence);
    }
    let metadata = probe(&temporary.0, ffprobe)?;
    if metadata.kind != kind || metadata.duration_us <= 0 {
        return Err(AppError::Media(
            "Local processing did not produce playable media".into(),
        ));
    }
    fs::rename(&temporary.0, &target)?;
    Ok(
        json!({"path": target, "metadata": metadata, "frames": evidence["frames"], "faceFrames": evidence["faceFrames"]}),
    )
}

#[tauri::command]
pub async fn separate_stems(
    path: String,
    start_us: i64,
    duration_us: i64,
    app: tauri::AppHandle,
) -> AppResult<Vec<Value>> {
    let source = PathBuf::from(path);
    require_selected_media(&app, &source)?;
    if start_us < 0 || !(1..=120_000_000).contains(&duration_us) {
        return Err(AppError::InvalidInput(
            "Choose an audio segment of up to two minutes".into(),
        ));
    }
    let runtime = app
        .path()
        .app_local_data_dir()
        .map_err(|error| AppError::Media(error.to_string()))?
        .join("stems-runtime");
    let recordings = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::Media(error.to_string()))?
        .join("recordings");
    let ffmpeg = media_binary(&app, "ffmpeg");
    let ffprobe = media_binary(&app, "ffprobe");
    let results = tauri::async_runtime::spawn_blocking(move || {
        let python = runtime.join("Scripts/python.exe");
        let model = runtime.join("models");
        if !python.is_file() || !model.join("955717e8-8726e21a.th").is_file() {
            return Err(AppError::InvalidInput(
                "Run Setup-OpenFrame-Stems.bat before separating stems".into(),
            ));
        }
        fs::create_dir_all(&recordings)?;
        let vocals = recordings.join(format!("demucs-vocals-{}.wav", Uuid::new_v4()));
        let music = recordings.join(format!("demucs-music-{}.wav", Uuid::new_v4()));
        let vocals_temp = RenderArtifact(vocals.with_extension("partial.wav"));
        let music_temp = RenderArtifact(music.with_extension("partial.wav"));
        let output = hidden_command(python)
            .args([
                "-I",
                "-c",
                include_str!("../../scripts/openframe_stems.py"),
                "--ffmpeg",
            ])
            .arg(ffmpeg)
            .arg("--input")
            .arg(&source)
            .arg("--vocals")
            .arg(&vocals_temp.0)
            .arg("--music")
            .arg(&music_temp.0)
            .arg("--model-dir")
            .arg(model)
            .args([
                "--start",
                &format!("{:.6}", start_us as f64 / 1_000_000.0),
                "--duration",
                &format!("{:.6}", duration_us as f64 / 1_000_000.0),
            ])
            .output()?;
        if !output.status.success() {
            return Err(AppError::Media(format!(
                "Demucs did not separate the source: {}",
                String::from_utf8_lossy(&output.stderr)
                    .chars()
                    .take(2600)
                    .collect::<String>()
            )));
        }
        let speech = probe(&vocals_temp.0, &ffprobe)?;
        let backing = probe(&music_temp.0, &ffprobe)?;
        if !matches!(speech.kind.as_str(), "audio")
            || !matches!(backing.kind.as_str(), "audio")
            || speech.duration_us <= 0
            || backing.duration_us <= 0
        {
            return Err(AppError::Media("Stem output failed validation".into()));
        }
        fs::rename(&vocals_temp.0, &vocals)?;
        if let Err(error) = fs::rename(&music_temp.0, &music) {
            let _ = fs::remove_file(&vocals);
            return Err(error.into());
        }
        Ok(vec![
            json!({"path":vocals,"metadata":speech,"name":"Demucs vocals.wav"}),
            json!({"path":music,"metadata":backing,"name":"Demucs backing.wav"}),
        ])
    })
    .await
    .map_err(|error| AppError::Media(error.to_string()))??;
    for result in &results {
        if let Some(path) = result["path"].as_str() {
            app.asset_protocol_scope()
                .allow_file(path)
                .map_err(|error| AppError::Media(error.to_string()))?;
        }
    }
    Ok(results)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn installed_workers_make_playable_media_and_follow_motion() {
        let Some(root) = std::env::var_os("OPENFRAME_LOCAL_TOOLS_QA_ROOT").map(PathBuf::from)
        else {
            return;
        };
        let bins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor/ffmpeg/bin");
        let ffmpeg = bins.join("ffmpeg.exe");
        let ffprobe = bins.join("ffprobe.exe");
        let runtime = root.join("vision-runtime");
        let recordings = root.join(format!("qa-recordings-{}", Uuid::new_v4()));
        let portrait = root.join("portrait-qa.mp4");
        let moving = root.join("motion-qa.mp4");
        let speech = root.join("speech-room-qa.wav");
        for (mode, source, duration, expected_kind) in [
            ("face", &portrait, 1_000_000, None),
            ("track", &moving, 2_000_000, None),
            ("cotracker", &moving, 2_000_000, None),
            ("matte", &portrait, 500_000, Some("video")),
            ("privacy", &portrait, 500_000, Some("video")),
            ("deepfilter", &speech, 700_000, Some("audio")),
            ("dereverb", &speech, 700_000, Some("audio")),
            ("esrgan", &portrait, 170_000, Some("video")),
            ("rife", &moving, 500_000, Some("video")),
        ] {
            let result = process(
                source,
                mode,
                0,
                duration,
                [0.08, 0.09, 0.44, 0.61],
                &runtime,
                &recordings,
                &ffmpeg,
                &ffprobe,
            )
            .unwrap_or_else(|error| panic!("{mode}: {error}"));
            if let Some(kind) = expected_kind {
                assert_eq!(result["metadata"]["kind"], kind, "{mode}");
                assert!(
                    Path::new(result["path"].as_str().unwrap()).is_file(),
                    "{mode}"
                );
                if mode == "rife" {
                    assert_eq!(result["metadata"]["durationUs"], 1_000_000);
                }
                if mode == "esrgan" {
                    assert_eq!(result["metadata"]["width"], 1920);
                }
            } else {
                let points = result["points"].as_array().unwrap();
                assert!(points.len() >= 4, "{mode}");
                if mode != "face" {
                    assert!(
                        points.last().unwrap()["x"].as_f64().unwrap()
                            - points[0]["x"].as_f64().unwrap()
                            > 0.1,
                        "{mode}"
                    );
                }
            }
        }
        fs::remove_dir_all(recordings).unwrap();
    }
}
