//! Safe archive extraction for SHA-256-verified extension binaries (`.zip`, `.tar.gz`, `.tgz`).
//!
//! Security guarantees:
//! - Rejects path traversal (`..`), absolute paths, Windows prefixes, null bytes, and backslash paths.
//! - Rejects symlinks, hardlinks, FIFOs, and device nodes inside archives.
//! - Enforces strict ceilings on entry count and total decompressed bytes (anti-zip-bomb).
//! - Verifies every extracted file stays strictly confined within `dest_dir`.

use crate::manifest_ext::EXTENSION_TOML_MANIFEST_FILE_NAME;
use crate::manifest_io::{load_unified_extension_from_dir, validate_unified_manifest};
use crate::models::{
    EXTENSION_MANIFEST_FILE_NAME, ExtensionManifest, ExtensionSource, InstalledExtension,
};
use crate::registry::is_validation_passing;
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use flate2::read::GzDecoder;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

const MAX_ARCHIVE_ENTRIES: usize = 4_096;
const MAX_ARCHIVE_DECOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
const ZIP_LOCAL_FILE_MAGIC: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
const GZIP_MAGIC: [u8; 2] = [0x1F, 0x8B];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryArchiveKind {
    None,
    Zip,
    TarGz,
}

/// Detects whether a downloaded binary payload is a `.zip` or `.tar.gz`/`.tgz` archive based on
/// magic bytes and URL path extension.
pub fn detect_binary_archive_kind(url: &str, bytes: &[u8]) -> BinaryArchiveKind {
    let url_path = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();

    if bytes.starts_with(&ZIP_LOCAL_FILE_MAGIC) || url_path.ends_with(".zip") {
        return BinaryArchiveKind::Zip;
    }
    if bytes.starts_with(&GZIP_MAGIC)
        && (url_path.ends_with(".tar.gz") || url_path.ends_with(".tgz"))
    {
        return BinaryArchiveKind::TarGz;
    }
    BinaryArchiveKind::None
}

/// Persists a verified binary payload into `dest_dir`: safely extracts `.zip`/`.tar.gz` archives
/// into an isolated staging directory first and atomically swaps into `dest_dir` only after full
/// validation + `locate_extracted_binary`, or atomically writes standalone executables.
/// Sets `0o755` on Unix.
pub fn materialize_verified_binary(
    url: &str,
    bytes: &[u8],
    dest_dir: &Path,
    binary_name: &str,
) -> DcResult<PathBuf> {
    let kind = detect_binary_archive_kind(url, bytes);
    if kind == BinaryArchiveKind::None {
        fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;
        let direct = dest_dir.join(binary_name);
        atomic_write_bytes(&direct, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&direct, fs::Permissions::from_mode(0o755))
                .map_err(|err| DcError::from_io(err, &direct))?;
        }
        return Ok(direct);
    }

    let parent = dest_dir.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging_dir = parent.join(format!(".staging-bin-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&staging_dir).map_err(|err| DcError::from_io(err, &staging_dir))?;

    let staged_res = (|| -> DcResult<PathBuf> {
        let extracted = match kind {
            BinaryArchiveKind::Zip => extract_zip_safely_for_binary(bytes, &staging_dir)?,
            BinaryArchiveKind::TarGz => extract_tar_gz_safely_for_binary(bytes, &staging_dir)?,
            BinaryArchiveKind::None => unreachable!(),
        };
        let staged_target = locate_extracted_binary(&staging_dir, &extracted, binary_name)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staged_target, fs::Permissions::from_mode(0o755))
                .map_err(|err| DcError::from_io(err, &staged_target))?;
        }
        let rel_target = staged_target
            .strip_prefix(&staging_dir)
            .map(Path::to_path_buf)
            .map_err(|_| {
                DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Extracted binary resolved outside staging directory",
                    &staged_target,
                )
            })?;
        Ok(rel_target)
    })();

    let rel_target = match staged_res {
        Ok(rel) => rel,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let backup_dir = if dest_dir.exists() {
        let backup = parent.join(format!(".backup-bin-{}-{nonce}", std::process::id()));
        fs::rename(dest_dir, &backup).map_err(|err| {
            let _ = fs::remove_dir_all(&staging_dir);
            DcError::from_io(err, dest_dir)
        })?;
        Some(backup)
    } else {
        None
    };

    if let Err(err) = fs::rename(&staging_dir, dest_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        if let Some(backup) = backup_dir {
            let _ = fs::rename(&backup, dest_dir);
        }
        return Err(DcError::from_io(err, dest_dir));
    }
    if let Some(backup) = backup_dir {
        let _ = fs::remove_dir_all(&backup);
    }

    Ok(dest_dir.join(rel_target))
}

fn validate_safe_archive_rel_path(raw: &str) -> DcResult<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Unsafe archive entry path '{raw}'"),
        ));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Absolute archive entry path '{raw}' is forbidden"),
        ));
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Archive path traversal detected in '{raw}'"),
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Empty normalized archive entry path '{raw}'"),
        ));
    }
    Ok(clean)
}

fn extract_zip_safely_for_binary(bytes: &[u8], dest_dir: &Path) -> DcResult<Vec<PathBuf>> {
    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid .zip binary archive: {err}"),
        )
    })?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Binary archive contains {} entries (limit {MAX_ARCHIVE_ENTRIES})",
                archive.len()
            ),
        ));
    }

    let mut total_bytes: u64 = 0;
    let mut extracted_files = Vec::new();

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed reading zip entry #{idx}: {err}"),
            )
        })?;
        let raw_name = entry
            .name()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid zip entry name at #{idx}: {err}"),
                )
            })?
            .into_owned();
        if raw_name.ends_with('/') {
            continue;
        }
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Symlink entry '{raw_name}' is forbidden in binary archive"),
            ));
        }

        let rel = validate_safe_archive_rel_path(&raw_name)?;
        let out_path = dest_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let remaining = MAX_ARCHIVE_DECOMPRESSED_BYTES.saturating_sub(total_bytes);
        let mut buf = Vec::new();
        let read_len = (&mut entry)
            .take(remaining.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed decompressing zip entry '{raw_name}': {err}"),
                )
            })? as u64;
        total_bytes = total_bytes.saturating_add(read_len);
        if total_bytes > MAX_ARCHIVE_DECOMPRESSED_BYTES {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Binary archive decompressed size exceeds limit ({MAX_ARCHIVE_DECOMPRESSED_BYTES} bytes)"
                ),
            ));
        }

        atomic_write_bytes(&out_path, &buf)?;
        extracted_files.push(out_path);
    }

    Ok(extracted_files)
}

fn extract_tar_gz_safely_for_binary(bytes: &[u8], dest_dir: &Path) -> DcResult<Vec<PathBuf>> {
    let gz = GzDecoder::new(Cursor::new(bytes));
    let mut archive = tar::Archive::new(gz);
    let entries = archive.entries().map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid .tar.gz binary archive: {err}"),
        )
    })?;

    let mut total_bytes: u64 = 0;
    let mut count: usize = 0;
    let mut extracted_files = Vec::new();

    for entry_res in entries {
        count += 1;
        if count > MAX_ARCHIVE_ENTRIES {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Binary .tar.gz archive exceeds entry limit ({MAX_ARCHIVE_ENTRIES})"),
            ));
        }
        let mut entry = entry_res.map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed reading .tar.gz entry: {err}"),
            )
        })?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Symlink/hardlink entries are forbidden in binary .tar.gz archive",
            ));
        }
        if entry_type.is_dir() {
            continue;
        }
        if !entry_type.is_file() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Non-regular file entry is forbidden in binary .tar.gz archive",
            ));
        }

        let raw_path = entry
            .path()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid entry path in .tar.gz archive: {err}"),
                )
            })?
            .to_string_lossy()
            .into_owned();
        let rel = validate_safe_archive_rel_path(&raw_path)?;
        let out_path = dest_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let remaining = MAX_ARCHIVE_DECOMPRESSED_BYTES.saturating_sub(total_bytes);
        let mut buf = Vec::new();
        let read_len = (&mut entry)
            .take(remaining.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed decompressing .tar.gz entry '{raw_path}': {err}"),
                )
            })? as u64;
        total_bytes = total_bytes.saturating_add(read_len);
        if total_bytes > MAX_ARCHIVE_DECOMPRESSED_BYTES {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Binary .tar.gz decompressed size exceeds limit ({MAX_ARCHIVE_DECOMPRESSED_BYTES} bytes)"
                ),
            ));
        }

        atomic_write_bytes(&out_path, &buf)?;
        extracted_files.push(out_path);
    }

    Ok(extracted_files)
}

fn locate_extracted_binary(
    dest_dir: &Path,
    extracted_files: &[PathBuf],
    binary_name: &str,
) -> DcResult<PathBuf> {
    let mut candidates: Vec<&PathBuf> = extracted_files
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| {
                    if cfg!(windows) {
                        name.eq_ignore_ascii_case(binary_name)
                    } else {
                        name == binary_name
                    }
                })
        })
        .collect();
    candidates.sort_by_key(|p| {
        (
            p.components().count(),
            p.to_string_lossy().len(),
            p.to_string_lossy().into_owned(),
        )
    });

    candidates.first().map(|p| (*p).clone()).ok_or_else(|| {
        DcError::with_path(
            DcErrorCode::NotFound,
            format!("Extracted archive does not contain expected executable '{binary_name}'"),
            dest_dir,
        )
    })
}

/// Safely previews a local extension directory OR a `.dc-ext` / `.zip` archive without
/// executing any WASM or writing to disk, returning full manifest metadata, declared permissions,
/// and validation issues for the installation approval dialog.
pub fn preview_unified_extension_source(source_path: &Path) -> DcResult<InstalledExtension> {
    if !source_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Extension source path does not exist",
            source_path,
        ));
    }
    if source_path.is_dir() {
        return Ok(load_unified_extension_from_dir(
            source_path,
            ExtensionSource::Global,
            false,
        ));
    }

    let file = fs::File::open(source_path).map_err(|err| DcError::from_io(err, source_path))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Source file is not a valid .dc-ext/.zip extension archive: {err}"),
            source_path,
        )
    })?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Extension archive contains {} entries (limit {MAX_ARCHIVE_ENTRIES})",
                archive.len()
            ),
        ));
    }

    let mut manifest_entry: Option<(bool, String)> = None;
    let mut readme_entry: Option<String> = None;
    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed inspecting archive entry #{idx}: {err}"),
            )
        })?;
        let name = entry
            .name()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid archive entry name at #{idx}: {err}"),
                )
            })?
            .replace('\\', "/");
        if name.contains("..") || name.starts_with('/') {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Unsafe path '{name}' inside extension archive"),
            ));
        }
        let depth = name.trim_end_matches('/').split('/').count();
        if depth > 2 {
            continue;
        }
        let base = name.rsplit('/').next().unwrap_or("");
        if base == EXTENSION_TOML_MANIFEST_FILE_NAME {
            manifest_entry = Some((true, name));
        } else if base == EXTENSION_MANIFEST_FILE_NAME && manifest_entry.is_none() {
            manifest_entry = Some((false, name));
        } else if base.eq_ignore_ascii_case("README.md") && readme_entry.is_none() {
            readme_entry = Some(name);
        }
    }

    let Some((is_toml, manifest_name)) = manifest_entry else {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!(
                "Archive is missing {EXTENSION_TOML_MANIFEST_FILE_NAME} or {EXTENSION_MANIFEST_FILE_NAME}"
            ),
            source_path,
        ));
    };

    let read_capped =
        |archive: &mut zip::ZipArchive<fs::File>, entry_name: &str| -> DcResult<String> {
            let entry = archive.by_name(entry_name).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Failed reading '{entry_name}' from archive: {err}"),
                )
            })?;
            let mut buf = String::new();
            entry
                .take(1024 * 1024)
                .read_to_string(&mut buf)
                .map_err(|err| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Failed decoding '{entry_name}' as UTF-8: {err}"),
                    )
                })?;
            Ok(buf)
        };

    let raw_manifest = read_capped(&mut archive, &manifest_name)?;
    let manifest: ExtensionManifest = if is_toml {
        toml::from_str(&raw_manifest).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid {EXTENSION_TOML_MANIFEST_FILE_NAME} in archive: {err}"),
                source_path,
            )
        })?
    } else {
        serde_json::from_str(&raw_manifest).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid {EXTENSION_MANIFEST_FILE_NAME} in archive: {err}"),
                source_path,
            )
        })?
    };

    let issues = validate_unified_manifest(&manifest);
    let valid = is_validation_passing(&issues);
    let readme_markdown = readme_entry.and_then(|name| read_capped(&mut archive, &name).ok());

    Ok(InstalledExtension {
        manifest,
        source: ExtensionSource::Global,
        enabled: false,
        install_dir: Some(source_path.to_string_lossy().into_owned()),
        readme_markdown,
        issues,
        valid,
    })
}
