use crate::error::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const DEFAULT_PREVIEW_MAX_BYTES: usize = 256 * 1024;
const MAX_ALLOWED_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub path: String,
    pub content: String,
    pub truncated: bool,
    pub is_binary: bool,
    pub byte_len: u64,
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
    file.by_ref()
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
}
