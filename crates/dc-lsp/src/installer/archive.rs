use super::*;

/// Writes a portable wrapper script in `<staging_dir>/bin/<primary_bin>` that invokes the
/// Python interpreter at its FINAL post-swap location (`<final_dir>/venv/bin/python`), preventing
/// broken `#!<staging_dir>/...` shebangs after the atomic staging -> final directory rename.
pub fn write_isolated_python_wrapper(
    staging_dir: &Path,
    final_dir: &Path,
    primary_bin: &str,
) -> DcResult<PathBuf> {
    let bin_dir = staging_dir.join("bin");
    fs::create_dir_all(&bin_dir).map_err(|err| DcError::from_io(err, &bin_dir))?;

    #[cfg(windows)]
    {
        let rel = PathBuf::from("bin").join(format!("{primary_bin}.cmd"));
        let wrapper_path = staging_dir.join(&rel);
        let final_target = final_dir
            .join("venv")
            .join("Scripts")
            .join(format!("{primary_bin}.exe"));
        let script = format!(
            "@echo off\r\nset \"VIRTUAL_ENV={}\"\r\n\"{}\" %*\r\n",
            final_dir.join("venv").display(),
            final_target.display()
        );
        fs::write(&wrapper_path, script).map_err(|err| DcError::from_io(err, &wrapper_path))?;
        Ok(rel)
    }

    #[cfg(not(windows))]
    {
        let rel = PathBuf::from("bin").join(primary_bin);
        let wrapper_path = staging_dir.join(&rel);
        let final_venv = final_dir.join("venv");
        let final_python = final_venv.join("bin").join("python");
        let final_script = final_venv.join("bin").join(primary_bin);
        // Check if the installed entrypoint is a native binary (e.g. `ruff`) or a Python script:
        // ELF / Mach-O binaries are exec'd directly, whereas `#!` Python console scripts are
        // invoked via `<final_venv>/bin/python` so the staging-dir shebang is bypassed!
        let staged_target = staging_dir.join("venv").join("bin").join(primary_bin);
        let is_python_script = fs::read(&staged_target)
            .map(|bytes| bytes.starts_with(b"#!"))
            .unwrap_or(true);
        let venv_escaped = shell_single_quote(&final_venv.to_string_lossy());
        let target_escaped = shell_single_quote(&final_script.to_string_lossy());
        let script = if is_python_script {
            let py_escaped = shell_single_quote(&final_python.to_string_lossy());
            format!(
                "#!/bin/sh\nexport VIRTUAL_ENV={venv_escaped}\nexec {py_escaped} {target_escaped} \"$@\"\n"
            )
        } else {
            format!("#!/bin/sh\nexport VIRTUAL_ENV={venv_escaped}\nexec {target_escaped} \"$@\"\n")
        };
        fs::write(&wrapper_path, script).map_err(|err| DcError::from_io(err, &wrapper_path))?;
        ensure_executable(&wrapper_path)?;
        Ok(rel)
    }
}

#[cfg(not(windows))]
pub(super) fn shell_single_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\"'\"'"))
}

#[cfg(windows)]
pub(super) fn platform_tool_name(name: &str) -> String {
    format!("{name}.cmd")
}

#[cfg(not(windows))]
pub(super) fn platform_tool_name(name: &str) -> String {
    name.to_owned()
}

pub(super) fn validate_safe_server_id(id: &str) -> DcResult<()> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed != id
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid LSP server id '{id}'"),
        ));
    }
    Ok(())
}

pub(super) fn validate_relative_path(raw: &str) -> DcResult<PathBuf> {
    let path = Path::new(raw);
    if raw.trim().is_empty() || path.is_absolute() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("invalid relative archive path '{raw}'"),
        ));
    }
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("path traversal rejected in archive path '{raw}'"),
                ));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(path.to_path_buf())
}

pub(super) fn extract_zip_safely(zip_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(zip_path).map_err(|err| DcError::from_io(err, zip_path))?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to open zip archive: {err}"),
        )
    })?;
    if archive.len() > MAX_LSP_ARCHIVE_ENTRIES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("zip archive exceeds {MAX_LSP_ARCHIVE_ENTRIES} entries"),
        ));
    }

    fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;
    let mut total_written = 0_u64;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("corrupt zip entry {idx}: {err}"),
            )
        })?;
        let entry_name = entry
            .name()
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| format!("entry#{idx}"));
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("symlink rejected inside LSP zip archive: '{entry_name}'"),
            ));
        }
        let Some(rel_path) = entry.enclosed_name() else {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("zip-slip path rejected in LSP archive: '{entry_name}'"),
            ));
        };
        let out_path = dest_dir.join(&rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }
        let mut out_file =
            File::create(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
        let mut buf = [0_u8; 32 * 1024];
        loop {
            let n = entry.read(&mut buf).map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed reading zip entry '{entry_name}': {err}"),
                )
            })?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > MAX_LSP_EXTRACTED_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("extracted archive size exceeds {MAX_LSP_EXTRACTED_BYTES} bytes"),
                ));
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|err| DcError::from_io(err, &out_path))?;
        }
    }
    Ok(())
}

pub(super) fn extract_tar_gz_safely(tar_gz_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(tar_gz_path).map_err(|err| DcError::from_io(err, tar_gz_path))?;
    let gz = GzDecoder::new(file);
    extract_tar_reader_safely(gz, dest_dir)
}

pub(super) fn extract_tar_xz_safely(tar_xz_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(tar_xz_path).map_err(|err| DcError::from_io(err, tar_xz_path))?;
    let xz = lzma_rust2::XzReader::new(file, false);
    extract_tar_reader_safely(xz, dest_dir)
}

pub(super) fn extract_tar_reader_safely<R: Read>(reader: R, dest_dir: &Path) -> DcResult<()> {
    let mut archive = Archive::new(reader);
    fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;

    let mut entry_count = 0_usize;
    let mut total_written = 0_u64;

    let entries = archive.entries().map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed reading tar entries: {err}"),
        )
    })?;
    for entry_res in entries {
        entry_count += 1;
        if entry_count > MAX_LSP_ARCHIVE_ENTRIES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("tar.gz archive exceeds {MAX_LSP_ARCHIVE_ENTRIES} entries"),
            ));
        }
        let mut entry = entry_res.map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("corrupt tar.gz entry: {err}"),
            )
        })?;
        let etype = entry.header().entry_type();
        if etype.is_symlink() || etype.is_hard_link() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "symlinks and hardlinks are rejected inside LSP tar.gz archives",
            ));
        }
        let rel = entry.path().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid tar.gz entry path: {err}"),
            )
        })?;
        let rel_buf = validate_relative_path(&rel.to_string_lossy())?;
        let out_path = dest_dir.join(&rel_buf);
        if etype.is_dir() {
            fs::create_dir_all(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
            continue;
        }
        if !etype.is_file() {
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }
        let mut out_file =
            File::create(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
        let mut buf = [0_u8; 32 * 1024];
        loop {
            let n = entry.read(&mut buf).map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed reading tar.gz entry '{}': {err}", rel_buf.display()),
                )
            })?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > MAX_LSP_EXTRACTED_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("extracted tar.gz size exceeds {MAX_LSP_EXTRACTED_BYTES} bytes"),
                ));
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|err| DcError::from_io(err, &out_path))?;
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn ensure_executable(path: &Path) -> DcResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)
        .map_err(|err| DcError::from_io(err, path))?
        .permissions();
    perms.set_mode(perms.mode() | 0o755);
    fs::set_permissions(path, perms).map_err(|err| DcError::from_io(err, path))
}

#[cfg(not(unix))]
pub(super) fn ensure_executable(_path: &Path) -> DcResult<()> {
    Ok(())
}

pub(super) fn hex_encode_sha256(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
