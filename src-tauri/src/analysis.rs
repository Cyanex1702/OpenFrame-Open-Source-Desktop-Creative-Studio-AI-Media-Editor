use crate::error::{AppError, AppResult};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tauri::Manager;

const CACHE_FOLDER: &str = "analysis-v1";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisCacheStatus {
    pub entries: usize,
    pub size_bytes: u64,
    pub directory: String,
}

pub fn cache_directory(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::Io(std::io::Error::other(error)))?
        .join(CACHE_FOLDER);
    fs::create_dir_all(&directory)?;
    Ok(directory)
}

pub fn source_fingerprint(path: &Path) -> AppResult<String> {
    let canonical = path.canonicalize()?;
    let metadata = fs::metadata(&canonical)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let mut digest = Sha256::new();
    digest.update(canonical.to_string_lossy().as_bytes());
    digest.update(metadata.len().to_le_bytes());
    digest.update(modified.to_le_bytes());
    Ok(format!("{:x}", digest.finalize()))
}

pub fn cache_key(
    path: &Path,
    processor_id: &str,
    processor_version: &str,
    parameters: &str,
) -> AppResult<(String, String)> {
    let fingerprint = source_fingerprint(path)?;
    let mut digest = Sha256::new();
    digest.update(fingerprint.as_bytes());
    digest.update([0]);
    digest.update(processor_id.as_bytes());
    digest.update([0]);
    digest.update(processor_version.as_bytes());
    digest.update([0]);
    digest.update(parameters.as_bytes());
    Ok((format!("{:x}", digest.finalize()), fingerprint))
}

pub fn load_json<T: DeserializeOwned>(directory: &Path, key: &str) -> AppResult<Option<T>> {
    if key.len() != 64 || !key.bytes().all(|value| value.is_ascii_hexdigit()) {
        return Err(AppError::InvalidInput("Invalid analysis cache key".into()));
    }
    let path = directory.join(format!("{key}.json"));
    if !path.is_file() {
        return Ok(None);
    }
    match fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    {
        Some(value) => Ok(Some(value)),
        None => {
            let _ = fs::remove_file(path);
            Ok(None)
        }
    }
}

pub fn store_json<T: Serialize>(directory: &Path, key: &str, value: &T) -> AppResult<()> {
    if key.len() != 64 || !key.bytes().all(|value| value.is_ascii_hexdigit()) {
        return Err(AppError::InvalidInput("Invalid analysis cache key".into()));
    }
    fs::create_dir_all(directory)?;
    let target = directory.join(format!("{key}.json"));
    let temporary = directory.join(format!("{key}.tmp"));
    fs::write(&temporary, serde_json::to_vec(value)?)?;
    fs::rename(temporary, target)?;
    Ok(())
}

fn status(directory: &Path) -> AppResult<AnalysisCacheStatus> {
    let mut entries = 0usize;
    let mut size_bytes = 0u64;
    if directory.is_dir() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.path().extension().and_then(|value| value.to_str()) == Some("json") {
                entries += 1;
                size_bytes = size_bytes.saturating_add(entry.metadata()?.len());
            }
        }
    }
    Ok(AnalysisCacheStatus {
        entries,
        size_bytes,
        directory: directory.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
pub fn analysis_cache_status(app: tauri::AppHandle) -> AppResult<AnalysisCacheStatus> {
    status(&cache_directory(&app)?)
}

#[tauri::command]
pub fn clear_analysis_cache(app: tauri::AppHandle) -> AppResult<AnalysisCacheStatus> {
    let directory = cache_directory(&app)?;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file()
            && matches!(
                path.extension().and_then(|value| value.to_str()),
                Some("json" | "tmp")
            )
        {
            fs::remove_file(path)?;
        }
    }
    let proxies = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::Io(std::io::Error::other(error)))?
        .join("proxies-v1");
    if proxies.is_dir() {
        for entry in fs::read_dir(proxies)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext == "mp4" || ext == "png")
                && !path.to_string_lossy().ends_with(".tmp.mp4")
                && !path.to_string_lossy().ends_with(".tmp.png")
            {
                fs::remove_file(path)?;
            }
        }
    }
    status(&directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_changes_with_parameters_and_source_metadata() {
        let directory =
            std::env::temp_dir().join(format!("openframe-cache-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("source.wav");
        fs::write(&source, b"one").unwrap();
        let (first, fingerprint) = cache_key(&source, "audio", "1", "buckets=64").unwrap();
        let (second, _) = cache_key(&source, "audio", "1", "buckets=128").unwrap();
        assert_ne!(first, second);
        assert_eq!(fingerprint.len(), 64);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn cache_round_trip_rejects_untrusted_keys() {
        let directory =
            std::env::temp_dir().join(format!("openframe-cache-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&directory).unwrap();
        let key = "a".repeat(64);
        store_json(&directory, &key, &vec![1, 2, 3]).unwrap();
        assert_eq!(
            load_json::<Vec<i32>>(&directory, &key).unwrap(),
            Some(vec![1, 2, 3])
        );
        assert!(load_json::<Vec<i32>>(&directory, "../escape").is_err());
        fs::remove_dir_all(directory).unwrap();
    }
}
