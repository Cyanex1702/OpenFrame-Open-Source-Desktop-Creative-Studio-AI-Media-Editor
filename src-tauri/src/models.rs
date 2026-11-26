use crate::error::{AppError, AppResult};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};
use tauri::Manager;

#[derive(Clone, Copy)]
struct CatalogModel {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    version: &'static str,
    size_bytes: u64,
    license: &'static str,
    url: &'static str,
    file_name: &'static str,
    sha1: &'static str,
    language: &'static str,
    quality: &'static str,
}

const MODELS: &[CatalogModel] = &[
    CatalogModel {
        id: "whisper-tiny-en",
        name: "Whisper Tiny English",
        purpose: "Fast automatic captions on modest CPUs",
        version: "ggml current",
        size_bytes: 77_691_713,
        license: "MIT model card",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en.bin",
        file_name: "ggml-tiny.en.bin",
        sha1: "c78c86eb1a8faa21b369bcd33207cc90d64ae9df",
        language: "English",
        quality: "Fast",
    },
    CatalogModel {
        id: "whisper-base-en",
        name: "Whisper Base English",
        purpose: "More accurate English automatic captions",
        version: "ggml current",
        size_bytes: 147_964_211,
        license: "MIT model card",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin",
        file_name: "ggml-base.en.bin",
        sha1: "137c40403d78fd54d454da0f9bd998f78703390c",
        language: "English",
        quality: "Balanced",
    },
    CatalogModel {
        id: "whisper-tiny",
        name: "Whisper Tiny Multilingual",
        purpose: "Fast captions and translation across languages",
        version: "ggml current",
        size_bytes: 77_691_713,
        license: "MIT model card",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        file_name: "ggml-tiny.bin",
        sha1: "bd577a113a864445d4c299885e0cb97d4ba92b5f",
        language: "Multilingual",
        quality: "Fast",
    },
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    id: String,
    name: String,
    purpose: String,
    version: String,
    size_bytes: u64,
    license: String,
    source_url: String,
    sha1: String,
    language: String,
    quality: String,
    installed: bool,
    installed_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyStatus {
    ffmpeg_bundled: bool,
    whisper_runtime_installed: bool,
    whisper_runtime_path: Option<String>,
    whisper_release_page: String,
    models_page: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCenterStatus {
    models: Vec<ModelInfo>,
    dependencies: DependencyStatus,
}

#[tauri::command]
pub fn model_center_status(app: tauri::AppHandle) -> AppResult<ModelCenterStatus> {
    let directory = model_directory(&app)?;
    let models = MODELS
        .iter()
        .map(|model| {
            let path = directory.join(model.file_name);
            ModelInfo {
                id: model.id.into(),
                name: model.name.into(),
                purpose: model.purpose.into(),
                version: model.version.into(),
                size_bytes: model.size_bytes,
                license: model.license.into(),
                source_url: model.url.into(),
                sha1: model.sha1.into(),
                language: model.language.into(),
                quality: model.quality.into(),
                installed: path.is_file(),
                installed_path: path.is_file().then(|| path.to_string_lossy().into_owned()),
            }
        })
        .collect();
    let runtime = runtime_path(&app)?;
    Ok(ModelCenterStatus {
        models,
        dependencies: DependencyStatus {
            ffmpeg_bundled: crate::media::media_binary(&app, "ffmpeg").is_file(),
            whisper_runtime_installed: runtime.is_file(),
            whisper_runtime_path: runtime
                .is_file()
                .then(|| runtime.to_string_lossy().into_owned()),
            whisper_release_page: "https://github.com/ggml-org/whisper.cpp/releases/tag/v1.8.3"
                .into(),
            models_page: "https://huggingface.co/ggerganov/whisper.cpp".into(),
        },
    })
}

#[tauri::command]
pub async fn download_model(model_id: String, app: tauri::AppHandle) -> AppResult<String> {
    let model = MODELS
        .iter()
        .find(|model| model.id == model_id)
        .copied()
        .ok_or_else(|| AppError::InvalidInput("Unknown model".into()))?;
    tauri::async_runtime::spawn_blocking(move || download_catalog_model(model, &app))
        .await
        .map_err(|error| AppError::Media(error.to_string()))?
}

#[tauri::command]
pub fn remove_model(model_id: String, app: tauri::AppHandle) -> AppResult<()> {
    let model = MODELS
        .iter()
        .find(|model| model.id == model_id)
        .ok_or_else(|| AppError::InvalidInput("Unknown model".into()))?;
    let path = model_directory(&app)?.join(model.file_name);
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

const WHISPER_ZIP_SHA256: &str = "d824b1e37599f882b396e73f1ee0bfd5d0529f700314c48311dcbd00b803321d";
const WHISPER_FILES: &[(&str, &str)] = &[
    (
        "ggml-base.dll",
        "61c9c57f49f380896ed54ed3f71735e10a2d986f482c2b0a55e72b47f731b193",
    ),
    (
        "ggml-cpu.dll",
        "eb2f1d023e51c40b27463b5ab165600eb48cb60323740f400b1b62e1c8706c56",
    ),
    (
        "ggml.dll",
        "bcfeaf6e5b59c315fc36e290715aa7a84b22461e968543c13dfcf57df7b1b81d",
    ),
    (
        "SDL2.dll",
        "de23db1694a3c7a4a735e7ecd3d214b2023cc2267922c6c35d30c7fc7370d677",
    ),
    (
        "whisper-cli.exe",
        "0ff971e410240a0b97117432d771245698f376e06105c011959d2bfc4bb23311",
    ),
    (
        "whisper.dll",
        "4037a6567fbb08fc7efda18e4d128a95df9c31ba171af20439d1a93b785d007e",
    ),
];

struct RuntimeScratch(PathBuf);
impl Drop for RuntimeScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tauri::command]
pub async fn install_whisper_runtime(path: String, app: tauri::AppHandle) -> AppResult<String> {
    let source = PathBuf::from(path);
    if !app.asset_protocol_scope().is_allowed(&source) {
        return Err(AppError::InvalidInput(
            "Select the runtime using the file picker".into(),
        ));
    }
    let target = runtime_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || install_runtime(&source, &target))
        .await
        .map_err(|error| AppError::Media(error.to_string()))?
}

fn verified_runtime_file(path: &std::path::Path, expected: &str) -> AppResult<Vec<u8>> {
    if !path.is_file() || fs::metadata(path)?.len() > 16 * 1024 * 1024 {
        return Err(AppError::InvalidInput(format!(
            "Missing or oversized runtime file: {}",
            path.display()
        )));
    }
    let bytes = fs::read(path)?;
    if format!("{:x}", sha2::Sha256::digest(&bytes)) != expected {
        return Err(AppError::InvalidInput(format!(
            "SHA-256 did not match Whisper v1.8.3 x64: {}",
            path.display()
        )));
    }
    Ok(bytes)
}

fn install_runtime(source: &std::path::Path, target: &std::path::Path) -> AppResult<String> {
    if !cfg!(windows) {
        return Err(AppError::InvalidInput(
            "This runtime installer supports Windows x64".into(),
        ));
    }
    let runtime_dir = target.parent().expect("runtime directory");
    let model_dir = runtime_dir.parent().expect("model directory");
    fs::create_dir_all(model_dir)?;
    let scratch =
        RuntimeScratch(model_dir.join(format!("runtime-install-{}", uuid::Uuid::new_v4())));
    fs::create_dir(&scratch.0)?;
    let staged = scratch.0.join("verified");
    fs::create_dir(&staged)?;
    let source_dir = if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        let archive = scratch.0.join("release.zip");
        fs::write(&archive, verified_runtime_file(source, WHISPER_ZIP_SHA256)?)?;
        let system_root = std::env::var_os("SystemRoot")
            .ok_or_else(|| AppError::Media("Windows system tools are unavailable".into()))?;
        let tar = PathBuf::from(system_root).join("System32").join("tar.exe");
        let unpack = crate::media::hidden_command(tar)
            .args(["-xf"])
            .arg(archive)
            .current_dir(&scratch.0)
            .output()?;
        if !unpack.status.success() {
            return Err(AppError::Media(
                String::from_utf8_lossy(&unpack.stderr).into_owned(),
            ));
        }
        scratch.0.join("Release")
    } else if source.is_dir() {
        if source.join("whisper-cli.exe").is_file() {
            source.to_owned()
        } else {
            source.join("Release")
        }
    } else {
        source
            .parent()
            .ok_or_else(|| {
                AppError::InvalidInput("Choose the extracted release or the official ZIP".into())
            })?
            .to_owned()
    };
    for (name, hash) in WHISPER_FILES {
        fs::write(
            staged.join(name),
            verified_runtime_file(&source_dir.join(name), hash)?,
        )?;
    }
    let result = crate::media::hidden_command(staged.join("whisper-cli.exe"))
        .arg("--help")
        .current_dir(&staged)
        .output()?;
    let help = String::from_utf8_lossy(&result.stderr);
    let stdout = String::from_utf8_lossy(&result.stdout);
    if !result.status.success() || !(help.contains("usage:") || stdout.contains("usage:")) {
        return Err(AppError::Media(format!("Whisper self-test failed: {help}")));
    }
    if runtime_dir.exists() {
        let backup = scratch.0.join("previous");
        fs::rename(runtime_dir, &backup)?;
        if let Err(error) = fs::rename(staged, runtime_dir) {
            fs::rename(backup, runtime_dir)?;
            return Err(error.into());
        }
    } else {
        fs::rename(staged, runtime_dir)?;
    }
    Ok(target.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn open_external_url(url: String) -> AppResult<()> {
    let allowed = [
        "https://github.com/ggml-org/whisper.cpp",
        "https://huggingface.co/ggerganov/whisper.cpp",
    ];
    if !allowed.iter().any(|prefix| url.starts_with(prefix)) {
        return Err(AppError::InvalidInput(
            "This external URL is not in OpenFrame's dependency allow-list".into(),
        ));
    }
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|error| AppError::Media(format!("Could not open the default browser: {error}")))?;
    Ok(())
}

fn download_catalog_model(model: CatalogModel, app: &tauri::AppHandle) -> AppResult<String> {
    let directory = model_directory(app)?;
    fs::create_dir_all(&directory)?;
    let target = directory.join(model.file_name);
    let temporary = target.with_extension("download");
    let mut response = reqwest::blocking::Client::builder()
        .user_agent(concat!("OpenFrame/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| AppError::Media(error.to_string()))?
        .get(model.url)
        .send()
        .map_err(|error| AppError::Media(format!("Model download failed: {error}")))?;
    if !response.status().is_success() {
        return Err(AppError::Media(format!(
            "Model download returned HTTP {}",
            response.status()
        )));
    }
    let mut file = fs::File::create(&temporary)?;
    let mut hasher = Sha1::new();
    let mut buffer = [0_u8; 128 * 1024];
    loop {
        let count = response
            .read(&mut buffer)
            .map_err(|error| AppError::Media(error.to_string()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
    }
    file.sync_all()?;
    let hash = format!("{:x}", hasher.finalize());
    if hash != model.sha1 {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::Media(format!(
            "Downloaded model checksum mismatch. Expected {}, received {hash}",
            model.sha1
        )));
    }
    fs::rename(&temporary, &target)?;
    Ok(target.to_string_lossy().into_owned())
}

fn model_directory(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::Media(error.to_string()))?
        .join("models")
        .join("whisper"))
}
pub(crate) fn runtime_path(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(model_directory(app)?
        .join("runtime-v1.8.3")
        .join(format!("whisper-cli{}", std::env::consts::EXE_SUFFIX)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installs_verified_release_when_fixture_is_supplied() {
        let Some(archive) = std::env::var_os("OPENFRAME_WHISPER_TEST_ZIP") else {
            return;
        };
        let root = RuntimeScratch(
            std::env::temp_dir().join(format!("openframe-whisper-test-{}", uuid::Uuid::new_v4())),
        );
        let target = root.0.join("runtime").join("whisper-cli.exe");
        install_runtime(&PathBuf::from(archive), &target).unwrap();
        assert!(target.is_file());
        assert!(target.with_file_name("ggml-cpu.dll").is_file());
        let tampered = root.0.join("tampered.zip");
        fs::write(&tampered, b"invalid archive").unwrap();
        assert!(install_runtime(&tampered, &target).is_err());
        assert!(target.is_file());
    }

    #[test]
    fn catalog_has_unique_ids_and_pinned_checksums() {
        for (index, model) in MODELS.iter().enumerate() {
            assert_eq!(model.sha1.len(), 40);
            assert!(model
                .url
                .starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/"));
            assert!(!MODELS
                .iter()
                .skip(index + 1)
                .any(|other| other.id == model.id));
        }
    }
}
