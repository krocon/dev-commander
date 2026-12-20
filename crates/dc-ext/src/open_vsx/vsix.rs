use super::{MAX_VSIX_EXTRACT_BYTES, MAX_VSIX_EXTRACT_FILES, OpenVsxLockfileDoc, split_package_id};
use crate::marketplace::{InstalledPackageLock, MARKETPLACE_LOCK_FILE_NAME};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

/// Safely extracts a `.vsix` (ZIP) payload into `dest_dir` with zip-slip and zip-bomb guards.
pub fn extract_vsix_safely(vsix_bytes: &[u8], dest_dir: &Path) -> DcResult<Vec<String>> {
    let cursor = Cursor::new(vsix_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Downloaded payload is not a valid VSIX/ZIP archive: {err}"),
        )
    })?;

    if archive.len() > MAX_VSIX_EXTRACT_FILES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "VSIX archive contains {} entries exceeding maximum {}",
                archive.len(),
                MAX_VSIX_EXTRACT_FILES
            ),
        ));
    }

    fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;
    let mut extracted = Vec::new();
    let mut total_uncompressed = 0u64;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to read VSIX archive entry #{idx}: {err}"),
            )
        })?;
        let raw_name = entry
            .name()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid UTF-8 entry name in VSIX archive #{idx}: {err}"),
                )
            })?
            .into_owned();
        let rel_path = sanitize_zip_entry_path(&raw_name)?;
        let out_path = dest_dir.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let mut buf = Vec::new();
        let mut limited =
            (&mut entry).take(MAX_VSIX_EXTRACT_BYTES.saturating_sub(total_uncompressed) + 1);
        limited.read_to_end(&mut buf).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to decompress VSIX entry '{raw_name}': {err}"),
            )
        })?;

        total_uncompressed = total_uncompressed.saturating_add(buf.len() as u64);
        if total_uncompressed > MAX_VSIX_EXTRACT_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "VSIX uncompressed size exceeds security limit ({MAX_VSIX_EXTRACT_BYTES} bytes)"
                ),
            ));
        }

        fs::write(&out_path, &buf).map_err(|err| DcError::from_io(err, &out_path))?;
        extracted.push(rel_path.to_string_lossy().replace('\\', "/"));
    }

    Ok(extracted)
}

/// Reads all installed marketplace package locks from `storage_dir/marketplace-lock.json`.
pub fn list_installed_marketplace_locks(storage_dir: &Path) -> DcResult<Vec<InstalledPackageLock>> {
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    Ok(doc.packages.into_values().collect())
}

/// Pins or unpins an installed marketplace package in `storage_dir/marketplace-lock.json`.
pub fn pin_installed_marketplace_package(
    storage_dir: &Path,
    package_id: &str,
    pinned: bool,
) -> DcResult<InstalledPackageLock> {
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let mut doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    let lock = doc.packages.get_mut(package_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Installed marketplace package not found: {package_id}"),
        )
    })?;
    lock.pinned = pinned;
    let cloned = lock.clone();
    atomic_write_json(&lock_path, &doc)?;
    Ok(cloned)
}

/// Uninstalls an installed marketplace package from disk and removes it from `marketplace-lock.json`.
pub fn uninstall_marketplace_package(
    storage_dir: &Path,
    package_id: &str,
) -> DcResult<InstalledPackageLock> {
    let (ns, name) = split_package_id(package_id)?;
    let safe_id = format!("{ns}.{name}");
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let mut doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    let removed = doc.packages.remove(&safe_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Installed marketplace package not found: {package_id}"),
        )
    })?;
    let pkg_dir = storage_dir.join("packages").join(&safe_id);
    if pkg_dir.exists() {
        fs::remove_dir_all(&pkg_dir).map_err(|err| DcError::from_io(err, &pkg_dir))?;
    }
    atomic_write_json(&lock_path, &doc)?;
    Ok(removed)
}

fn sanitize_zip_entry_path(raw_name: &str) -> DcResult<PathBuf> {
    if raw_name.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VSIX archive entry contains null byte",
        ));
    }
    let normalized = raw_name.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("VSIX zip-slip rejected absolute entry path: {raw_name}"),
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
                    format!("VSIX zip-slip rejected traversal entry path: {raw_name}"),
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("VSIX entry resolved to empty path: {raw_name}"),
        ));
    }
    Ok(clean)
}
