mod media;
#[cfg(test)]
mod tests;

pub use media::{
    MAX_IMAGE_VIEWER_BYTES, MAX_PREVIEW_IMAGE_BYTES, PreviewImage, RASTER_IMAGE_EXTENSIONS,
    UNSUPPORTED_BINARY_EXTENSIONS, format_byte_size, is_raster_image_path,
    is_unsupported_binary_path, read_image_file, read_preview_image, sniff_is_binary_bytes,
    sniff_is_binary_file,
};

use crate::error::{DcError, DcErrorCode, DcResult};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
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

fn has_windows_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Resolves `candidate` within `root`, rejecting `..`, null bytes, Windows drive prefixes on
/// relative paths, broken symlinks, and symlink escapes (even when intermediate directories
/// do not yet exist).
pub fn resolve_confined_path(root: &Path, candidate: &Path) -> DcResult<PathBuf> {
    if !root.exists() || !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Confinement root must be an existing directory",
            root,
        ));
    }
    let canon_root = crate::canonicalize(root).map_err(|err| DcError::from_io(err, root))?;

    let raw = candidate.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.contains('\0') {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path must not be empty or contain NUL bytes",
            candidate,
        ));
    }

    if raw.split(['/', '\\']).any(|seg| seg == "..")
        || candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Path traversal ('..') is not allowed outside workspace root",
            candidate,
        ));
    }

    let joined = if candidate.is_absolute() {
        #[cfg(not(windows))]
        if has_windows_drive_prefix(trimmed) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Windows drive-letter paths are not allowed here",
                candidate,
            ));
        }
        candidate.to_path_buf()
    } else {
        if trimmed.starts_with('/')
            || trimmed.starts_with('\\')
            || has_windows_drive_prefix(trimmed)
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Relative path must not start with a root or drive prefix",
                candidate,
            ));
        }
        let normalized = trimmed.replace('\\', "/");
        let mut rel = PathBuf::new();
        for segment in normalized.split('/') {
            if segment.is_empty() || segment == "." {
                continue;
            }
            if segment == ".." || has_windows_drive_prefix(segment) {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Path segment escapes confinement root",
                    candidate,
                ));
            }
            rel.push(segment);
        }
        canon_root.join(rel)
    };

    // Walk upwards until the nearest existing ancestor (checked via symlink_metadata so
    // dangling symlinks are detected rather than skipped).
    let mut current = joined.as_path();
    let mut tail: Vec<OsString> = Vec::new();
    let canon_ancestor = loop {
        match std::fs::symlink_metadata(current) {
            Ok(_) => {
                let canonical = crate::canonicalize(current).map_err(|_| {
                    DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Unable to verify symlink or ancestor target inside root",
                        candidate,
                    )
                })?;
                break canonical;
            }
            Err(_) => {
                let Some(file_name) = current.file_name() else {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Path has no verifiable ancestor inside root",
                        candidate,
                    ));
                };
                tail.push(file_name.to_os_string());
                let Some(parent) = current.parent() else {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Path has no verifiable ancestor inside root",
                        candidate,
                    ));
                };
                if parent.as_os_str().is_empty() {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Path has no verifiable ancestor inside root",
                        candidate,
                    ));
                }
                current = parent;
            }
        }
    };

    if !canon_ancestor.starts_with(&canon_root) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Resolved path escapes workspace root",
            candidate,
        ));
    }

    let mut resolved = canon_ancestor;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    Ok(resolved)
}

/// Strictly resolves a non-empty relative path inside `root`, forbidding absolute paths,
/// leading slashes, Windows drive prefixes, `..`, null bytes, and symlink escapes.
pub fn resolve_confined_relative_path(root: &Path, candidate: &Path) -> DcResult<PathBuf> {
    let raw = candidate.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || raw.contains('\0')
        || candidate.is_absolute()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_windows_drive_prefix(trimmed)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Expected a relative path inside root",
            candidate,
        ));
    }
    for comp in candidate.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Path traversal or root prefix is not allowed",
                candidate,
            ));
        }
    }
    let resolved = resolve_confined_path(root, candidate)?;
    let canon_root = crate::canonicalize(root).map_err(|err| DcError::from_io(err, root))?;
    if resolved == canon_root {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Relative path must name an entry inside root",
            candidate,
        ));
    }
    Ok(resolved)
}

/// Atomically writes `bytes` to `path` by writing to a sibling temp file, preserving Unix
/// permissions and symlinks, syncing file + parent directory, and renaming.
/// Atomically writes `bytes` to `path` via a same-directory temp file, fsync, and rename.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> DcResult<()> {
    atomic_write_with(path, |writer| writer.write_all(bytes))
}

/// Atomically writes streamed output from `write_fn` into `path` via a same-directory temp file,
/// buffered 128 KiB writer, fsync, and rename without materializing large files in memory.
pub fn atomic_write_with<F>(path: &Path, write_fn: F) -> DcResult<()>
where
    F: FnOnce(&mut std::io::BufWriter<File>) -> std::io::Result<()>,
{
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty",
        ));
    }

    let effective_path = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => crate::canonicalize(path).map_err(|_| {
            DcError::with_path(
                DcErrorCode::InvalidPath,
                "Refusing to overwrite through a dangling symlink",
                path,
            )
        })?,
        _ => path.to_path_buf(),
    };

    let parent = match effective_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if parent != Path::new(".") {
        std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }

    #[cfg(unix)]
    let existing_perms = std::fs::metadata(&effective_path)
        .ok()
        .map(|meta| meta.permissions());

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = effective_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmpfile");
    let tmp_path = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> DcResult<()> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|err| DcError::from_io(err, &tmp_path))?;
        #[cfg(unix)]
        if let Some(perms) = existing_perms {
            file.set_permissions(perms)
                .map_err(|err| DcError::from_io(err, &tmp_path))?;
        }
        let mut writer = std::io::BufWriter::with_capacity(128 * 1024, file);
        write_fn(&mut writer).map_err(|err| DcError::from_io(err, &tmp_path))?;
        writer
            .flush()
            .map_err(|err| DcError::from_io(err, &tmp_path))?;
        let file = writer
            .into_inner()
            .map_err(|err| DcError::from_io(err.into_error(), &tmp_path))?;
        file.sync_all()
            .map_err(|err| DcError::from_io(err, &tmp_path))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, &effective_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(DcError::from_io(err, &effective_path));
    }

    #[cfg(unix)]
    {
        if let Ok(dir_file) = File::open(parent) {
            let _ = dir_file.sync_all();
        }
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
        let slice = if truncated {
            trim_incomplete_utf8_tail(&buf)
        } else {
            &buf
        };
        String::from_utf8_lossy(slice).into_owned()
    };

    Ok(FilePreview {
        path: path.to_string_lossy().into_owned(),
        content,
        truncated,
        is_binary,
        byte_len,
    })
}

pub(super) fn trim_incomplete_utf8_tail(bytes: &[u8]) -> &[u8] {
    if bytes.is_empty() {
        return bytes;
    }
    // Inspect at most the last 3 bytes for an incomplete multi-byte UTF-8 sequence.
    let mut lead_idx = bytes.len() - 1;
    let floor = bytes.len().saturating_sub(4);
    while lead_idx > floor && (bytes[lead_idx] & 0xC0) == 0x80 {
        lead_idx -= 1;
    }
    let lead = bytes[lead_idx];
    let expected_len = if lead < 0x80 {
        1
    } else if (0xC2..=0xDF).contains(&lead) {
        2
    } else if (0xE0..=0xEF).contains(&lead) {
        3
    } else if (0xF0..=0xF4).contains(&lead) {
        4
    } else {
        return bytes;
    };
    let actual_len = bytes.len() - lead_idx;
    if actual_len < expected_len {
        &bytes[..lead_idx]
    } else {
        bytes
    }
}
