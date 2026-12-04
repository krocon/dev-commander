use crate::error::{DcError, DcErrorCode, DcResult};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const DEFAULT_PREVIEW_MAX_BYTES: usize = 256 * 1024;
const MAX_ALLOWED_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub path: String,
    pub content: String,
    pub truncated: bool,
    pub is_binary: bool,
    pub byte_len: u64,
}

/// Returns the default cross-platform configuration directory for Dev Commander.
pub fn default_config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("dev-commander");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("dev-commander");
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("dev-commander");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join("dev-commander");
        }
    }
    std::env::temp_dir().join("dev-commander-config")
}

/// Atomically writes `bytes` to `path` by writing to a sibling temp file, syncing, and renaming.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> DcResult<()> {
    let parent = path.parent().ok_or_else(|| {
        DcError::with_path(
            DcErrorCode::InvalidPath,
            "Target path has no parent directory",
            path,
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmpfile");
    let tmp_path = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> DcResult<()> {
        let mut file = File::create(&tmp_path).map_err(|err| DcError::from_io(err, &tmp_path))?;
        file.write_all(bytes)
            .map_err(|err| DcError::from_io(err, &tmp_path))?;
        file.sync_all()
            .map_err(|err| DcError::from_io(err, &tmp_path))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(DcError::from_io(err, path));
    }
    Ok(())
}

/// Atomically serializes `value` as pretty JSON to `path`.
pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> DcResult<()> {
    let json = serde_json::to_vec_pretty(value).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize JSON: {err}"),
        )
    })?;
    atomic_write_bytes(path, &json)
}

/// Reads and deserializes JSON from `path`, returning `Ok(None)` if the file does not exist.
pub fn read_json_optional<T: DeserializeOwned>(path: &Path) -> DcResult<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read(path).map_err(|err| DcError::from_io(err, path))?;
    let value = serde_json::from_slice(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid JSON in file: {err}"),
            path,
        )
    })?;
    Ok(Some(value))
}

/// Lists direct children of `path`, sorted directories-first then case-insensitively by name.
pub fn read_directory(path: &Path) -> DcResult<Vec<DirEntry>> {
    if !path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Directory does not exist",
            path,
        ));
    }
    if !path.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a directory",
            path,
        ));
    }

    let mut entries = Vec::new();
    let iter = std::fs::read_dir(path).map_err(|err| DcError::from_io(err, path))?;
    for item in iter {
        let entry = item.map_err(|err| DcError::from_io(err, path))?;
        let entry_path = entry.path();
        let meta = std::fs::symlink_metadata(&entry_path)
            .map_err(|err| DcError::from_io(err, &entry_path))?;
        let file_type = meta.file_type();
        let is_symlink = file_type.is_symlink();
        let is_dir = if is_symlink {
            std::fs::metadata(&entry_path)
                .map(|m| m.is_dir())
                .unwrap_or(false)
        } else {
            file_type.is_dir()
        };

        entries.push(DirEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: entry_path.to_string_lossy().into_owned(),
            is_dir,
            is_symlink,
            size: if is_dir { 0 } else { meta.len() },
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(entries)
}

/// Reads a bounded UTF-8 text preview from `path` so huge files never cross IPC in full.
pub fn read_text_preview(path: &Path, max_bytes: Option<usize>) -> DcResult<FilePreview> {
    let limit = max_bytes
        .unwrap_or(DEFAULT_PREVIEW_MAX_BYTES)
        .clamp(1, MAX_ALLOWED_PREVIEW_BYTES);

    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a regular file",
            path,
        ));
    }

    let byte_len = meta.len();
    let mut file = File::open(path).map_err(|err| DcError::from_io(err, path))?;
    let mut buf = Vec::with_capacity(limit.min(byte_len as usize));
    Read::by_ref(&mut file)
        .take(limit as u64)
        .read_to_end(&mut buf)
        .map_err(|err| DcError::from_io(err, path))?;

    let is_binary = buf.iter().take(8192).any(|&b| b == 0);
    let truncated = byte_len > buf.len() as u64;
    let content = if is_binary {
        String::new()
    } else {
        String::from_utf8_lossy(&buf).into_owned()
    };

    Ok(FilePreview {
        path: path.to_string_lossy().into_owned(),
        content,
        truncated,
        is_binary,
        byte_len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn lists_directories_before_files_sorted_alphabetically() {
        let dir = TempDir::new().expect("create temp dir");
        fs::create_dir(dir.path().join("zeta")).expect("create zeta");
        fs::create_dir(dir.path().join("alpha")).expect("create alpha");
        fs::write(dir.path().join("b.txt"), "hello").expect("write b.txt");
        fs::write(dir.path().join("A.txt"), "world").expect("write A.txt");

        let entries = read_directory(dir.path()).expect("read directory");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "zeta", "A.txt", "b.txt"]);
        assert!(entries[0].is_dir);
        assert!(!entries[2].is_dir);
    }

    #[test]
    fn truncates_large_preview_and_detects_binary() {
        let dir = TempDir::new().expect("create temp dir");
        let text_path = dir.path().join("sample.txt");
        fs::write(&text_path, "abcdefghij").expect("write text");

        let preview = read_text_preview(&text_path, Some(4)).expect("read preview");
        assert_eq!(preview.content, "abcd");
        assert!(preview.truncated);
        assert!(!preview.is_binary);
        assert_eq!(preview.byte_len, 10);

        let bin_path = dir.path().join("sample.bin");
        fs::write(&bin_path, [0_u8, 1, 2, 3]).expect("write bin");
        let bin_preview = read_text_preview(&bin_path, None).expect("read bin");
        assert!(bin_preview.is_binary);
        assert!(bin_preview.content.is_empty());
    }

    #[test]
    fn atomic_json_write_and_read_roundtrip() {
        let dir = TempDir::new().expect("create temp dir");
        let target = dir.path().join("nested").join("config.json");
        let payload = serde_json::json!({ "zoom": 110, "compact": true });

        atomic_write_json(&target, &payload).expect("write json");
        let read_back: Option<serde_json::Value> = read_json_optional(&target).expect("read json");
        assert_eq!(read_back, Some(payload));

        let missing = dir.path().join("missing.json");
        let none_val: Option<serde_json::Value> =
            read_json_optional(&missing).expect("read missing");
        assert!(none_val.is_none());
    }
}
