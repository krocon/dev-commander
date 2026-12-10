//! Path validation, symlink-safe bounded file reading, and atomic non-symlink writes
//! for Settings Sync and onboarding editor imports (`crates/dc-core`).

use crate::error::{DcError, DcErrorCode, DcResult};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NO_SYMLINK_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn reject_sensitive_components(
    original_target: &Path,
    candidate: &Path,
    allow_git_segment: bool,
) -> DcResult<()> {
    for comp in candidate.components() {
        match comp {
            Component::ParentDir => {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing sync target path containing parent traversal ('..').",
                    original_target,
                ));
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy().to_ascii_lowercase();
                if matches!(s.as_str(), ".ssh" | ".gnupg" | ".aws" | ".kube")
                    || (!allow_git_segment && s == ".git")
                {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Refusing sync target inside sensitive directory.",
                        original_target,
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Validates a target export file, sync folder, or local Git sync repository path against `..`,
/// symlinks (including intermediate symlink traversal into sensitive directories), sensitive user
/// credential directories (`.ssh`, `.gnupg`, `.aws`, `.kube`, `.git`), `config_dir` self-overwrite,
/// and critical OS system directories.
pub fn validate_sync_target_path(
    target: &Path,
    config_dir: Option<&Path>,
    allow_git_segment: bool,
) -> DcResult<()> {
    if target.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target sync path must not be empty.",
        ));
    }
    let raw_str = target.to_string_lossy();
    if raw_str.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target sync path must not contain NUL bytes.",
        ));
    }

    reject_sensitive_components(target, target, allow_git_segment)?;

    // Reject if the target itself or its immediate parent is a symlink.
    if let Ok(meta) = std::fs::symlink_metadata(target)
        && meta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read or write through a symlink.",
            target,
        ));
    }
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(pmeta) = std::fs::symlink_metadata(parent)
        && pmeta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing sync target whose parent directory is a symlink.",
            parent,
        ));
    }

    // Resolve nearest existing ancestor so intermediate symlinks (e.g. `link -> <dir>/.git`
    // followed by `/hooks/out.json`) cannot bypass sensitive-segment or system-dir guards.
    let canonical_probe = canonicalize_nearest_existing(target);
    reject_sensitive_components(target, &canonical_probe, allow_git_segment)?;

    for candidate in [target.to_path_buf(), canonical_probe.clone()] {
        if is_critical_system_path(&candidate) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing sync target inside critical operating system directory.",
                target,
            ));
        }
    }

    if let Some(cfg_dir) = config_dir {
        let canon_cfg = std::fs::canonicalize(cfg_dir).unwrap_or_else(|_| cfg_dir.to_path_buf());
        if canonical_probe == canon_cfg || canonical_probe.starts_with(&canon_cfg) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing sync target inside Dev Commander's own application config directory.",
                target,
            ));
        }
    }

    Ok(())
}

fn canonicalize_nearest_existing(path: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(path) {
        return c;
    }
    let mut suffix = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        suffix.push(name.to_os_string());
        if let Some(parent) = cur.parent() {
            cur = parent;
            if let Ok(mut canon) = std::fs::canonicalize(cur) {
                for seg in suffix.into_iter().rev() {
                    canon.push(seg);
                }
                return canon;
            }
        } else {
            break;
        }
    }
    path.to_path_buf()
}

fn is_critical_system_path(path: &Path) -> bool {
    let lower = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let forbidden_prefixes = [
        "/etc",
        "/private/etc",
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/boot",
        "/proc",
        "/sys",
        "/dev",
        "c:/windows",
        "c:/program files",
    ];
    forbidden_prefixes
        .iter()
        .any(|prefix| lower == *prefix || lower.starts_with(&format!("{prefix}/")))
}

/// Reads a regular, non-symlink file with a hard byte limit enforced via metadata, Unix `(dev, ino)`
/// identity verification (TOCTOU symlink-swap defense), AND a bounded `.take(max_bytes + 1)` reader
/// so huge files can never cause OOM.
pub fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> DcResult<String> {
    let lstat_meta = std::fs::symlink_metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if lstat_meta.file_type().is_symlink() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read symlink file in Settings Sync.",
            path,
        ));
    }
    if !lstat_meta.file_type().is_file() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read non-regular file in Settings Sync.",
            path,
        ));
    }
    if lstat_meta.len() > max_bytes as u64 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("File exceeds maximum allowed size ({max_bytes} bytes)."),
        ));
    }
    let file = std::fs::File::open(path).map_err(|err| DcError::from_io(err, path))?;
    let opened_meta = file.metadata().map_err(|err| DcError::from_io(err, path))?;
    if !opened_meta.file_type().is_file() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read non-regular file after open.",
            path,
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened_meta.dev() != lstat_meta.dev() || opened_meta.ino() != lstat_meta.ino() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to read file that changed identity between stat and open (possible symlink swap).",
                path,
            ));
        }
    }
    if opened_meta.len() > max_bytes as u64 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("File exceeds maximum allowed size ({max_bytes} bytes)."),
        ));
    }
    let mut buf = Vec::with_capacity((opened_meta.len() as usize).min(64 * 1024));
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| DcError::from_io(err, path))?;
    if buf.len() > max_bytes {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("File exceeds maximum allowed size ({max_bytes} bytes)."),
        ));
    }
    String::from_utf8(buf).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Sync profile file is not valid UTF-8: {err}"),
        )
    })
}

/// Atomically writes `bytes` to `path` while STRICTLY refusing to follow symlinks at `path` or
/// its immediate parent directory.
pub fn atomic_write_no_symlink(path: &Path, bytes: &[u8]) -> DcResult<()> {
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty.",
        ));
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite symlink file.",
                path,
            ));
        }
        if !meta.file_type().is_file() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite non-regular file.",
                path,
            ));
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if parent != Path::new(".") {
        if let Ok(pmeta) = std::fs::symlink_metadata(parent) {
            if pmeta.file_type().is_symlink() {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing to write inside a symlink parent directory.",
                    parent,
                ));
            }
            if !pmeta.file_type().is_dir() {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing to write inside a non-directory parent path.",
                    parent,
                ));
            }
        }
        std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }

    let seq = NO_SYMLINK_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sync-profile");
    let tmp = parent.join(format!(".{fname}.{}.{seq}.tmp", std::process::id()));

    let res = (|| -> DcResult<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|err| DcError::from_io(err, &tmp))?;
        f.write_all(bytes)
            .map_err(|err| DcError::from_io(err, &tmp))?;
        f.sync_all().map_err(|err| DcError::from_io(err, &tmp))?;
        Ok(())
    })();

    if let Err(err) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    // Re-check target immediately before rename to close TOCTOU window as tightly as possible.
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            let _ = std::fs::remove_file(&tmp);
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite symlink file.",
                path,
            ));
        }
        if !meta.file_type().is_file() {
            let _ = std::fs::remove_file(&tmp);
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite non-regular file.",
                path,
            ));
        }
    }

    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(DcError::from_io(err, path));
    }
    Ok(())
}
