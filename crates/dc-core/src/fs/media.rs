use super::trim_incomplete_utf8_tail;
use crate::error::{DcError, DcErrorCode, DcResult};
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Largest image file that may cross IPC for an inline preview (Markdown / HTML previews).
pub const MAX_PREVIEW_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Largest image file that may cross IPC when opened directly in the editor image viewer.
pub const MAX_IMAGE_VIEWER_BYTES: u64 = 32 * 1024 * 1024;

/// File extensions treated as binary raster images (rendered in the visual image viewer
/// rather than decoded as text characters). `.svg` is intentionally excluded because SVG
/// files are editable XML with a dedicated split/source/preview studio.
pub const RASTER_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "apng", "webp", "jpg", "jpeg", "jpe", "jfif", "pjpeg", "pjp", "gif", "bmp", "dib",
    "ico", "cur", "avif", "tif", "tiff", "heic", "heif", "jxl",
];

/// File extensions for non-displayable binary files (video, audio, archives, executables,
/// binary documents, fonts, 3D/design assets, databases, ML weights) that must never be
/// loaded or displayed as text in the code editor.
///
/// Intentionally excludes raster images (handled by the dedicated image viewer), `.svg`
/// (editable XML with preview studio), and TypeScript extensions (`.ts`, `.mts`, `.cts`).
pub const UNSUPPORTED_BINARY_EXTENSIONS: &[&str] = &[
    // Video (explicitly excluding .ts/.mts/.cts which are TypeScript source files)
    "mp4",
    "m4v",
    "webm",
    "mkv",
    "mov",
    "avi",
    "wmv",
    "flv",
    "f4v",
    "ogv",
    "mpeg",
    "mpg",
    "mpe",
    "3gp",
    "3g2",
    "vob",
    "m2ts",
    "mxf",
    "rm",
    "rmvb",
    "asf",
    "divx",
    "hevc",
    "h264",
    "h265",
    // Audio
    "mp3",
    "wav",
    "flac",
    "ogg",
    "oga",
    "aac",
    "m4a",
    "opus",
    "wma",
    "aiff",
    "aif",
    "aifc",
    "mid",
    "midi",
    "amr",
    "ac3",
    "dts",
    "caf",
    "alac",
    "ape",
    "wv",
    "mka",
    // Archives & disk images
    "zip",
    "tar",
    "gz",
    "gzip",
    "tgz",
    "bz2",
    "tbz2",
    "xz",
    "txz",
    "7z",
    "rar",
    "zst",
    "zstd",
    "lz4",
    "lzma",
    "br",
    "cab",
    "jar",
    "war",
    "ear",
    "asar",
    "dmg",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "vmdk",
    "qcow2",
    "deb",
    "rpm",
    "apk",
    "aab",
    "ipa",
    "pkg",
    "msi",
    "msp",
    "crx",
    "xpi",
    "vsix",
    "nupkg",
    "whl",
    "egg",
    "gem",
    // Executables, native libraries, object files & bytecode
    "exe",
    "dll",
    "so",
    "dylib",
    "o",
    "obj",
    "a",
    "lib",
    "bin",
    "dat",
    "wasm",
    "class",
    "pyc",
    "pyo",
    "pyd",
    "rlib",
    "rmeta",
    "pdb",
    "node",
    "appimage",
    "elf",
    "com",
    "sys",
    "drv",
    "ko",
    "dex",
    "odex",
    "vdex",
    "beam",
    "luac",
    "elc",
    "bc",
    "pch",
    "gch",
    "suo",
    "icns",
    // Binary documents, fonts, 3D/design files, databases & ML model weights
    "pdf",
    "doc",
    "docx",
    "xls",
    "xlsx",
    "xlsb",
    "ppt",
    "pptx",
    "odt",
    "ods",
    "odp",
    "pages",
    "numbers",
    "key",
    "epub",
    "mobi",
    "ttf",
    "otf",
    "woff",
    "woff2",
    "eot",
    "glb",
    "fbx",
    "blend",
    "stl",
    "3ds",
    "dae",
    "usd",
    "usdz",
    "psd",
    "psb",
    "ai",
    "eps",
    "sketch",
    "fig",
    "xd",
    "xcf",
    "indd",
    "sqlite",
    "sqlite3",
    "db",
    "db-wal",
    "db-shm",
    "mdb",
    "accdb",
    "ldb",
    "sst",
    "parquet",
    "arrow",
    "feather",
    "orc",
    "avro",
    "h5",
    "hdf5",
    "npy",
    "npz",
    "onnx",
    "pt",
    "pth",
    "safetensors",
    "gguf",
    "ggml",
    "ckpt",
    "pkl",
    "pickle",
    "pb",
    "tflite",
    "coreml",
    "mlmodel",
];

const BINARY_SNIFF_BYTES: u64 = 8_192;

/// Returns `true` when `path` has a recognized raster/binary image file extension.
#[must_use]
pub fn is_raster_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            RASTER_IMAGE_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Returns `true` when `path` has a recognized non-displayable binary file extension
/// (such as `.webm`, `.mp4`, `.zip`, `.pdf`, `.wasm`, `.sqlite`).
/// Raster images return `false` because they open in the dedicated image viewer.
#[must_use]
pub fn is_unsupported_binary_path(path: &Path) -> bool {
    if is_raster_image_path(path) {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            UNSUPPORTED_BINARY_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Inspects a leading byte slice and returns `true` when it looks like binary data
/// rather than text. Preserves UTF-16/UTF-32 BOM text and legacy 8-bit text encodings.
#[must_use]
pub fn sniff_is_binary_bytes(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    // Preserve UTF-16 LE/BE (and UTF-32 LE/BE) text files that start with an explicit BOM.
    if sample.starts_with(&[0xFF, 0xFE])
        || sample.starts_with(&[0xFE, 0xFF])
        || sample.starts_with(&[0x00, 0x00, 0xFE, 0xFF])
    {
        return false;
    }
    if sample.contains(&0x00) {
        return true;
    }
    if sample.len() >= 16 {
        let suspicious = sample
            .iter()
            .filter(|&&b| b < 0x09 || ((0x0E..=0x1F).contains(&b) && b != 0x1B))
            .count();
        if suspicious * 10 > sample.len() * 3 {
            return true;
        }
    }
    false
}

/// Returns `true` when `path` is a non-displayable binary file that must not be opened
/// as text in the editor.
///
/// Known binary extensions (`.webm`, `.mp4`, `.zip`, etc.) are detected in O(1) via
/// `metadata` without reading file contents; unknown or extensionless files inspect at
/// most the first 8 KiB. Raster images return `Ok(false)` because they open in the image viewer.
pub fn sniff_is_binary_file(path: &Path) -> DcResult<bool> {
    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a regular file",
            path,
        ));
    }
    if is_raster_image_path(path) {
        return Ok(false);
    }
    if is_unsupported_binary_path(path) {
        return Ok(true);
    }
    if meta.len() == 0 {
        return Ok(false);
    }
    let mut sample = Vec::with_capacity((meta.len().min(BINARY_SNIFF_BYTES)) as usize);
    File::open(path)
        .map_err(|err| DcError::from_io(err, path))?
        .take(BINARY_SNIFF_BYTES)
        .read_to_end(&mut sample)
        .map_err(|err| DcError::from_io(err, path))?;
    Ok(sniff_is_binary_bytes(&sample))
}

/// Formats a byte count as a compact human-readable size (e.g. `512 B`, `14.2 KB`, `42.8 MB`).
#[must_use]
pub fn format_byte_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// A local image file prepared for display in a sandboxed preview (`data:` URL payload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImage {
    pub mime: String,
    pub data_base64: String,
    pub byte_len: u64,
}

pub(super) fn sniff_isobmff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let major = &bytes[8..12];
    if major == b"avif" || major == b"avis" {
        return Some("image/avif");
    }
    if matches!(major, b"heic" | b"heix" | b"hevc" | b"hevx") {
        return Some("image/heic");
    }
    if matches!(major, b"heif" | b"heis" | b"hevm" | b"hevs") {
        return Some("image/heif");
    }
    if major == b"mif1" || major == b"msf1" {
        let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let scan_end = if box_size >= 16 {
            box_size.min(bytes.len()).min(128)
        } else {
            bytes.len().min(128)
        };
        let mut saw_heic = false;
        let mut offset = 16;
        while offset + 4 <= scan_end {
            let brand = &bytes[offset..offset + 4];
            if brand == b"avif" || brand == b"avis" {
                return Some("image/avif");
            }
            if matches!(brand, b"heic" | b"heix" | b"hevc" | b"hevx") {
                saw_heic = true;
            }
            offset += 4;
        }
        return Some(if saw_heic { "image/heic" } else { "image/heif" });
    }
    None
}

/// Detects the image MIME type from magic bytes (and `<svg` markup for SVG documents).
pub(super) fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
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
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00])
    {
        return Some("image/x-icon");
    }
    if bytes.starts_with(&[0x49, 0x49, 0x2A, 0x00]) || bytes.starts_with(&[0x4D, 0x4D, 0x00, 0x2A])
    {
        return Some("image/tiff");
    }
    if bytes.starts_with(&[
        0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
    ]) || (bytes.len() >= 4 && bytes.starts_with(&[0xFF, 0x0A]))
    {
        return Some("image/jxl");
    }
    if let Some(mime) = sniff_isobmff_image_mime(bytes) {
        return Some(mime);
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
pub(super) fn encode_base64(bytes: &[u8]) -> String {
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

pub(super) fn read_image_with_limit(path: &Path, max_bytes: u64) -> DcResult<PreviewImage> {
    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a regular file",
            path,
        ));
    }
    if meta.len() > max_bytes {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!(
                "Image size ({} bytes) exceeds the {} byte preview limit",
                meta.len(),
                max_bytes
            ),
            path,
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(|err| DcError::from_io(err, path))?
        .take(max_bytes)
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

/// Reads a local image for an inline preview. Only regular files up to
/// [`MAX_PREVIEW_IMAGE_BYTES`] whose content is a recognized image format are returned, so a
/// preview of untrusted Markdown can never pull arbitrary file contents across IPC.
pub fn read_preview_image(path: &Path) -> DcResult<PreviewImage> {
    read_image_with_limit(path, MAX_PREVIEW_IMAGE_BYTES)
}

/// Reads a local image file for the dedicated editor image viewer (up to
/// [`MAX_IMAGE_VIEWER_BYTES`]), verifying magic bytes before encoding.
pub fn read_image_file(path: &Path) -> DcResult<PreviewImage> {
    read_image_with_limit(path, MAX_IMAGE_VIEWER_BYTES)
}
