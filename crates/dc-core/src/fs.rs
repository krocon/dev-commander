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
    let canon_root = std::fs::canonicalize(root).map_err(|err| DcError::from_io(err, root))?;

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
                let canonical = std::fs::canonicalize(current).map_err(|_| {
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
    let canon_root = std::fs::canonicalize(root).map_err(|err| DcError::from_io(err, root))?;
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
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> DcResult<()> {
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty",
        ));
    }

    let effective_path = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path).map_err(|_| {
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
        let mut file = File::create(&tmp_path).map_err(|err| DcError::from_io(err, &tmp_path))?;
        #[cfg(unix)]
        if let Some(perms) = existing_perms {
            file.set_permissions(perms)
                .map_err(|err| DcError::from_io(err, &tmp_path))?;
        }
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

fn trim_incomplete_utf8_tail(bytes: &[u8]) -> &[u8] {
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

/// Largest image file that may cross IPC for an inline preview (Markdown / HTML previews).
pub const MAX_PREVIEW_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// A local image file prepared for display in a sandboxed preview (`data:` URL payload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImage {
    pub mime: String,
    pub data_base64: String,
    pub byte_len: u64,
}

/// Detects the image MIME type from magic bytes (and `<svg` markup for SVG documents).
fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        return Some("image/bmp");
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some("image/x-icon");
    }
    if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
    {
        return Some("image/avif");
    }
    let head_len = bytes.len().min(4096);
    if let Ok(head) = std::str::from_utf8(trim_incomplete_utf8_tail(&bytes[..head_len])) {
        let head = head.trim_start_matches('\u{feff}').trim_start();
        if (head.starts_with("<?xml")
            || head.starts_with("<!--")
            || head.starts_with("<!DOCTYPE")
            || head.starts_with("<svg"))
            && head.contains("<svg")
        {
            return Some("image/svg+xml");
        }
    }
    None
}

/// Standard padded Base64 (RFC 4648) without pulling in an extra dependency.
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Reads a local image for an inline preview. Only regular files up to
/// [`MAX_PREVIEW_IMAGE_BYTES`] whose content is a recognized image format are returned, so a
/// preview of untrusted Markdown can never pull arbitrary file contents across IPC.
pub fn read_preview_image(path: &Path) -> DcResult<PreviewImage> {
    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a regular file",
            path,
        ));
    }
    if meta.len() > MAX_PREVIEW_IMAGE_BYTES {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!(
                "Image size ({} bytes) exceeds the {} byte preview limit",
                meta.len(),
                MAX_PREVIEW_IMAGE_BYTES
            ),
            path,
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(|err| DcError::from_io(err, path))?
        .take(MAX_PREVIEW_IMAGE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| DcError::from_io(err, path))?;
    let mime = sniff_image_mime(&bytes).ok_or_else(|| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            "File is not a supported image format",
            path,
        )
    })?;
    Ok(PreviewImage {
        mime: mime.to_string(),
        data_base64: encode_base64(&bytes),
        byte_len: bytes.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn encodes_base64_with_padding() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    #[test]
    fn reads_preview_images_and_rejects_everything_else() {
        let dir = TempDir::new().expect("create temp dir");
        let png = dir.path().join("shot.png");
        let png_bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        fs::write(&png, png_bytes).expect("write png");
        let image = read_preview_image(&png).expect("read png");
        assert_eq!(image.mime, "image/png");
        assert_eq!(image.byte_len, png_bytes.len() as u64);
        assert_eq!(image.data_base64, encode_base64(png_bytes));

        let svg = dir.path().join("logo.svg");
        fs::write(
            &svg,
            "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .expect("write svg");
        assert_eq!(
            read_preview_image(&svg).expect("read svg").mime,
            "image/svg+xml"
        );

        // A secret renamed to .png is not an image and must never be returned.
        let fake = dir.path().join("id_rsa.png");
        fs::write(&fake, "-----BEGIN OPENSSH PRIVATE KEY-----").expect("write fake");
        let err = read_preview_image(&fake).expect_err("reject non-image");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        let err = read_preview_image(dir.path()).expect_err("reject directory");
        assert_eq!(err.code, DcErrorCode::InvalidPath);

        let err = read_preview_image(&dir.path().join("missing.png")).expect_err("missing");
        assert_eq!(err.code, DcErrorCode::NotFound);

        let big = dir.path().join("big.png");
        let file = fs::File::create(&big).expect("create big");
        file.set_len(MAX_PREVIEW_IMAGE_BYTES + 1).expect("grow big");
        let err = read_preview_image(&big).expect_err("reject oversized");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }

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

    #[test]
    fn read_text_preview_trims_incomplete_utf8_multibyte_tail() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("utf8.txt");
        // "a€b" -> 'a' (1 byte), '€' (3 bytes: E2 82 AC), 'b' (1 byte)
        fs::write(&path, "a\u{20AC}b").expect("write utf8");

        let preview = read_text_preview(&path, Some(2)).expect("preview at 2 bytes");
        assert!(preview.truncated);
        assert_eq!(preview.content, "a");
        assert!(!preview.content.contains('\u{FFFD}'));

        let preview3 = read_text_preview(&path, Some(3)).expect("preview at 3 bytes");
        assert!(preview3.truncated);
        assert_eq!(preview3.content, "a");

        let preview4 = read_text_preview(&path, Some(4)).expect("preview at 4 bytes");
        assert!(preview4.truncated);
        assert_eq!(preview4.content, "a\u{20AC}");
    }

    #[test]
    fn resolve_confined_path_rejects_traversal_drive_prefix_null_and_symlink_escape() {
        let root_dir = TempDir::new().expect("root dir");
        let outside_dir = TempDir::new().expect("outside dir");
        fs::write(outside_dir.path().join("secret.txt"), "top-secret").expect("write outside");

        assert!(resolve_confined_relative_path(root_dir.path(), Path::new("src/main.rs")).is_ok());
        assert!(resolve_confined_path(root_dir.path(), Path::new("../outside.txt")).is_err());
        assert!(resolve_confined_path(root_dir.path(), Path::new("a\0b.txt")).is_err());
        assert!(
            resolve_confined_relative_path(root_dir.path(), Path::new("C:\\Windows\\win.ini"))
                .is_err()
        );
        assert!(resolve_confined_relative_path(root_dir.path(), Path::new("/etc/passwd")).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let escape_link = root_dir.path().join("escape");
            symlink(outside_dir.path(), &escape_link).expect("create symlink");
            // Multi-level non-existent path through symlink must be rejected.
            let err = resolve_confined_relative_path(
                root_dir.path(),
                Path::new("escape/new_dir/deep/evil.txt"),
            )
            .expect_err("must block symlink escape with missing parent dirs");
            assert_eq!(err.code, DcErrorCode::PermissionDenied);

            // Dangling symlink must also be rejected.
            let dangling = root_dir.path().join("dangling");
            symlink(outside_dir.path().join("does-not-exist"), &dangling)
                .expect("create dangling symlink");
            assert!(
                resolve_confined_relative_path(root_dir.path(), Path::new("dangling")).is_err()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_unix_permissions_and_symlink_target() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = TempDir::new().expect("temp dir");
        let script = dir.path().join("run.sh");
        fs::write(&script, "#!/bin/sh\necho old\n").expect("write script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod 755");

        atomic_write_bytes(&script, b"#!/bin/sh\necho new\n").expect("atomic save");
        let mode = fs::metadata(&script).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);

        let link = dir.path().join("run-link.sh");
        symlink(&script, &link).expect("create symlink");
        atomic_write_bytes(&link, b"#!/bin/sh\necho via-link\n").expect("atomic save symlink");
        assert!(
            fs::symlink_metadata(&link)
                .expect("lstat link")
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(&script).expect("read target"),
            "#!/bin/sh\necho via-link\n"
        );
    }
}
