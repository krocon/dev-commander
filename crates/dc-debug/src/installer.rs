//! Verified Debug Adapter Installer (`crates/dc-debug`).
//!
//! Downloads version-pinned adapter archives over HTTPS, streams and verifies their SHA-256
//! digest BEFORE extraction, safely unpacks `.tar.gz`, `.zip`, `.vsix`, and `.whl` archives
//! with zip-slip/tar-slip and size/file-count protections, installs atomically into the
//! IDE-owned `<adapters_dir>/<adapter_id>/<version>/` directory, and updates
//! `installed-adapters.json`.

use crate::registry::{
    DebugAdapterArchiveKind, DebugAdapterInstallProgress, DebugAdapterInstallResult,
    DebugAdapterInstallStage, DebugAdapterManifestArtifact, DebugAdapterManifestEntry,
    InstalledDebugAdapterLock, current_target_platform, find_manifest_entry, list_adapter_registry,
    load_installed_adapters_lock, save_installed_adapters_lock,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tar::Archive;
use zip::ZipArchive;

/// Maximum compressed download size allowed per adapter archive (128 MiB).
pub const MAX_ADAPTER_DOWNLOAD_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum total uncompressed size allowed during extraction (256 MiB).
pub const MAX_ADAPTER_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum number of entries allowed inside a single adapter archive.
pub const MAX_ADAPTER_ARCHIVE_ENTRIES: usize = 8192;

/// Downloads, SHA-256-verifies, extracts, and registers debug adapters into an IDE-owned directory.
#[derive(Debug, Clone)]
pub struct DebugAdapterInstaller {
    adapters_dir: PathBuf,
    allow_loopback_http: bool,
    connect_timeout: Duration,
    request_timeout: Duration,
}

impl DebugAdapterInstaller {
    /// Creates an installer targeting `adapters_dir` (strictly HTTPS downloads only).
    pub fn new(adapters_dir: impl Into<PathBuf>) -> Self {
        Self {
            adapters_dir: adapters_dir.into(),
            allow_loopback_http: false,
            connect_timeout: Duration::from_secs(15),
            request_timeout: Duration::from_secs(180),
        }
    }

    /// Permits `http://127.0.0.1` / `http://[::1]` URLs strictly for local integration tests.
    #[doc(hidden)]
    pub fn with_loopback_http_allowed(mut self, allowed: bool) -> Self {
        self.allow_loopback_http = allowed;
        self
    }

    /// Installs a manifest adapter by ID into `<adapters_dir>/<id>/<version>/` after verifying
    /// its pinned SHA-256 digest.
    pub async fn install_from_manifest<F>(
        &self,
        adapter_id: &str,
        workspace_root: &Path,
        mut on_progress: F,
    ) -> DcResult<DebugAdapterInstallResult>
    where
        F: FnMut(DebugAdapterInstallProgress),
    {
        let entry = find_manifest_entry(adapter_id)?;
        if !entry.supports_auto_install {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Debug adapter '{}' is system-managed and cannot be auto-installed. {}",
                    entry.id, entry.install_hint
                ),
            ));
        }

        let platform = current_target_platform();
        let artifact = entry.artifact_for_platform(platform).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "No prebuilt artifact for '{}' on platform '{platform}'. {}",
                    entry.id, entry.install_hint
                ),
            )
        })?;

        self.install_artifact(entry, artifact, workspace_root, &mut on_progress)
            .await
    }

    /// Downloads, verifies, and extracts a specific manifest entry + artifact (also usable by tests).
    pub async fn install_artifact<F>(
        &self,
        entry: &DebugAdapterManifestEntry,
        artifact: &DebugAdapterManifestArtifact,
        workspace_root: &Path,
        on_progress: &mut F,
    ) -> DcResult<DebugAdapterInstallResult>
    where
        F: FnMut(DebugAdapterInstallProgress),
    {
        self.validate_download_url(&artifact.url)?;

        std::fs::create_dir_all(&self.adapters_dir)
            .map_err(|err| DcError::from_io(err, &self.adapters_dir))?;

        let tmp_dir = self.adapters_dir.join(".tmp");
        std::fs::create_dir_all(&tmp_dir).map_err(|err| DcError::from_io(err, &tmp_dir))?;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let archive_path = tmp_dir.join(format!("{}-{}-{nonce}.archive", entry.id, entry.version));
        let staging_dir = tmp_dir.join(format!("{}-{}-{nonce}.staging", entry.id, entry.version));

        let result = self
            .download_verify_and_extract(
                entry,
                artifact,
                &archive_path,
                &staging_dir,
                workspace_root,
                on_progress,
            )
            .await;

        let _ = std::fs::remove_file(&archive_path);
        let _ = std::fs::remove_dir_all(&staging_dir);

        if let Err(ref err) = result {
            on_progress(DebugAdapterInstallProgress {
                adapter_id: entry.id.clone(),
                stage: DebugAdapterInstallStage::Failed,
                bytes_downloaded: 0,
                total_bytes: None,
                message: err.message.clone(),
            });
        }

        result
    }

    fn build_http_client(&self) -> DcResult<reqwest::Client> {
        reqwest::Client::builder()
            .user_agent("dev-commander-debug-installer/0.1")
            .https_only(!self.allow_loopback_http)
            .connect_timeout(self.connect_timeout)
            .timeout(self.request_timeout)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to construct HTTP client: {err}"),
                )
            })
    }

    async fn download_verify_and_extract<F>(
        &self,
        entry: &DebugAdapterManifestEntry,
        artifact: &DebugAdapterManifestArtifact,
        archive_path: &Path,
        staging_dir: &Path,
        workspace_root: &Path,
        on_progress: &mut F,
    ) -> DcResult<DebugAdapterInstallResult>
    where
        F: FnMut(DebugAdapterInstallProgress),
    {
        on_progress(DebugAdapterInstallProgress {
            adapter_id: entry.id.clone(),
            stage: DebugAdapterInstallStage::Downloading,
            bytes_downloaded: 0,
            total_bytes: None,
            message: format!("Downloading {} v{}...", entry.display_name, entry.version),
        });

        let client = self.build_http_client()?;

        let response = client.get(&artifact.url).send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to download '{}': {err}", artifact.url),
            )
        })?;

        if !self.allow_loopback_http && response.url().scheme() != "https" {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "adapter download redirected to non-HTTPS URL '{}'",
                    response.url()
                ),
            ));
        }

        if !response.status().is_success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "adapter download failed with HTTP {} from '{}'",
                    response.status(),
                    artifact.url
                ),
            ));
        }

        let total_bytes = response.content_length();
        if let Some(len) = total_bytes
            && len > MAX_ADAPTER_DOWNLOAD_BYTES
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "adapter archive exceeds maximum allowed size ({len} > {MAX_ADAPTER_DOWNLOAD_BYTES} bytes)"
                ),
            ));
        }

        let mut file =
            File::create(archive_path).map_err(|err| DcError::from_io(err, archive_path))?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut last_reported: u64 = 0;
        let mut stream = response.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("error while downloading adapter archive: {err}"),
                )
            })?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_ADAPTER_DOWNLOAD_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "adapter archive stream exceeded maximum allowed size ({MAX_ADAPTER_DOWNLOAD_BYTES} bytes)"
                    ),
                ));
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .map_err(|err| DcError::from_io(err, archive_path))?;

            if downloaded.saturating_sub(last_reported) >= 262_144 {
                last_reported = downloaded;
                on_progress(DebugAdapterInstallProgress {
                    adapter_id: entry.id.clone(),
                    stage: DebugAdapterInstallStage::Downloading,
                    bytes_downloaded: downloaded,
                    total_bytes,
                    message: format!(
                        "Downloading {} ({:.1} MiB)...",
                        entry.id,
                        downloaded as f64 / (1024.0 * 1024.0)
                    ),
                });
            }
        }
        file.flush()
            .map_err(|err| DcError::from_io(err, archive_path))?;
        drop(file);

        on_progress(DebugAdapterInstallProgress {
            adapter_id: entry.id.clone(),
            stage: DebugAdapterInstallStage::Verifying,
            bytes_downloaded: downloaded,
            total_bytes,
            message: format!("Verifying SHA-256 checksum for {}...", entry.id),
        });

        let actual_sha256 = hex_lower(&hasher.finalize());
        let expected_sha256 = artifact.sha256.trim().to_ascii_lowercase();
        if actual_sha256 != expected_sha256 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "SHA-256 checksum mismatch for '{}' v{}: expected {}, got {}",
                    entry.id, entry.version, expected_sha256, actual_sha256
                ),
            ));
        }

        on_progress(DebugAdapterInstallProgress {
            adapter_id: entry.id.clone(),
            stage: DebugAdapterInstallStage::Extracting,
            bytes_downloaded: downloaded,
            total_bytes,
            message: format!("Extracting {} v{}...", entry.id, entry.version),
        });

        std::fs::create_dir_all(staging_dir).map_err(|err| DcError::from_io(err, staging_dir))?;
        match artifact.archive_kind {
            DebugAdapterArchiveKind::TarGz => extract_tar_gz_safe(archive_path, staging_dir)?,
            DebugAdapterArchiveKind::Zip
            | DebugAdapterArchiveKind::Vsix
            | DebugAdapterArchiveKind::Wheel => extract_zip_safe(archive_path, staging_dir)?,
        }

        let staged_entrypoint = safe_join_rel(staging_dir, &artifact.entrypoint_rel_path)?;
        if !staged_entrypoint.is_file() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Installed archive for '{}' did not contain expected entrypoint '{}'",
                    entry.id, artifact.entrypoint_rel_path
                ),
            ));
        }

        ensure_executable_permissions(staging_dir, &staged_entrypoint)?;

        let adapter_base = self.adapters_dir.join(&entry.id);
        std::fs::create_dir_all(&adapter_base)
            .map_err(|err| DcError::from_io(err, &adapter_base))?;
        let final_dir = adapter_base.join(&entry.version);
        if final_dir.exists() {
            std::fs::remove_dir_all(&final_dir).map_err(|err| DcError::from_io(err, &final_dir))?;
        }
        std::fs::rename(staging_dir, &final_dir)
            .map_err(|err| DcError::from_io(err, &final_dir))?;

        let final_entrypoint = safe_join_rel(&final_dir, &artifact.entrypoint_rel_path)?;
        let installed_at_epoch_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let mut lock = load_installed_adapters_lock(&self.adapters_dir)?;
        lock.schema_version = 1;
        lock.adapters.insert(
            entry.id.clone(),
            InstalledDebugAdapterLock {
                adapter_id: entry.id.clone(),
                version: entry.version.clone(),
                sha256: actual_sha256.clone(),
                installed_at_epoch_secs,
                install_dir: final_dir.clone(),
                entrypoint: final_entrypoint.clone(),
            },
        );
        save_installed_adapters_lock(&self.adapters_dir, &lock)?;

        let statuses = list_adapter_registry(workspace_root, Some(&self.adapters_dir))?;
        let status = statuses
            .into_iter()
            .find(|s| s.id == entry.id)
            .unwrap_or_else(|| crate::registry::DebugAdapterRegistryStatus {
                id: entry.id.clone(),
                display_name: entry.display_name.clone(),
                adapter_kinds: entry.adapter_kinds.clone(),
                languages: entry.languages.clone(),
                version: entry.version.clone(),
                installed_version: Some(entry.version.clone()),
                license: entry.license.clone(),
                homepage: entry.homepage.clone(),
                description: entry.description.clone(),
                transport: entry.transport,
                installed: true,
                managed_by_ide: true,
                supports_auto_install: entry.supports_auto_install,
                download_url: Some(artifact.url.clone()),
                download_sha256: Some(actual_sha256.clone()),
                requires_runtime: entry.requires_runtime.clone(),
                runtime_available: true,
                source: Some(crate::models::AdapterDiscoverySource::IdeManaged),
                resolved_command: Some(final_entrypoint.to_string_lossy().into_owned()),
                install_hint: entry.install_hint.clone(),
            });

        on_progress(DebugAdapterInstallProgress {
            adapter_id: entry.id.clone(),
            stage: DebugAdapterInstallStage::Completed,
            bytes_downloaded: downloaded,
            total_bytes,
            message: format!(
                "Installed {} v{} (SHA-256 verified)",
                entry.id, entry.version
            ),
        });

        Ok(DebugAdapterInstallResult {
            adapter_id: entry.id.clone(),
            version: entry.version.clone(),
            sha256: actual_sha256,
            install_dir: final_dir.to_string_lossy().into_owned(),
            entrypoint: final_entrypoint.to_string_lossy().into_owned(),
            status,
        })
    }

    /// Removes an IDE-managed adapter directory and updates `installed-adapters.json`.
    pub fn uninstall(&self, adapter_id: &str) -> DcResult<bool> {
        // Validate against the manifest so caller cannot inject path traversal into `adapter_id`.
        let entry = find_manifest_entry(adapter_id)?;
        let adapter_base = self.adapters_dir.join(&entry.id);
        let mut removed = false;
        if adapter_base.exists() {
            std::fs::remove_dir_all(&adapter_base)
                .map_err(|err| DcError::from_io(err, &adapter_base))?;
            removed = true;
        }
        let mut lock = load_installed_adapters_lock(&self.adapters_dir)?;
        if lock.adapters.remove(&entry.id).is_some() {
            removed = true;
            save_installed_adapters_lock(&self.adapters_dir, &lock)?;
        }
        Ok(removed)
    }

    fn validate_download_url(&self, url: &str) -> DcResult<()> {
        if url.starts_with("https://") {
            return Ok(());
        }
        if self.allow_loopback_http
            && (url.starts_with("http://127.0.0.1:")
                || url.starts_with("http://[::1]:")
                || url.starts_with("http://localhost:"))
        {
            return Ok(());
        }
        Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Refusing non-HTTPS debug adapter download URL: '{url}'"),
        ))
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn safe_join_rel(root: &Path, rel: impl AsRef<Path>) -> DcResult<PathBuf> {
    let mut out = root.to_path_buf();
    for component in rel.as_ref().components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Refusing unsafe archive path '{}' escaping extraction root",
                        rel.as_ref().display()
                    ),
                ));
            }
        }
    }
    Ok(out)
}

fn extract_tar_gz_safe(archive_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(archive_path).map_err(|err| DcError::from_io(err, archive_path))?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);

    let mut total_bytes: u64 = 0;
    let mut entry_count: usize = 0;

    let entries = archive.entries().map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to read tar.gz entries: {err}"),
        )
    })?;

    for entry_res in entries {
        entry_count += 1;
        if entry_count > MAX_ADAPTER_ARCHIVE_ENTRIES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "tar.gz archive exceeds maximum entry count ({MAX_ADAPTER_ARCHIVE_ENTRIES})"
                ),
            ));
        }

        let mut entry = entry_res.map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("corrupt tar.gz entry: {err}"),
            )
        })?;
        let rel_path = entry
            .path()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("invalid tar.gz entry path: {err}"),
                )
            })?
            .into_owned();

        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Refusing symlink/hardlink entry '{}' in debug adapter tar.gz archive",
                    rel_path.display()
                ),
            ));
        }

        let target_path = safe_join_rel(dest_dir, &rel_path)?;
        if entry_type.is_dir() {
            std::fs::create_dir_all(&target_path)
                .map_err(|err| DcError::from_io(err, &target_path))?;
            continue;
        }
        if !entry_type.is_file() {
            continue;
        }

        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let mut out_file =
            File::create(&target_path).map_err(|err| DcError::from_io(err, &target_path))?;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|err| DcError::from_io(err, archive_path))?;
            if n == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(n as u64);
            if total_bytes > MAX_ADAPTER_EXTRACTED_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "tar.gz archive exceeds maximum extracted size ({MAX_ADAPTER_EXTRACTED_BYTES} bytes)"
                    ),
                ));
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|err| DcError::from_io(err, &target_path))?;
        }
        out_file
            .flush()
            .map_err(|err| DcError::from_io(err, &target_path))?;

        #[cfg(unix)]
        if let Ok(mode) = entry.header().mode() {
            use std::os::unix::fs::PermissionsExt;
            let sanitized = mode & 0o755;
            if sanitized != 0 {
                let _ = std::fs::set_permissions(
                    &target_path,
                    std::fs::Permissions::from_mode(sanitized),
                );
            }
        }
    }

    Ok(())
}

fn extract_zip_safe(archive_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(archive_path).map_err(|err| DcError::from_io(err, archive_path))?;
    let mut zip = ZipArchive::new(file).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to open zip archive: {err}"),
        )
    })?;

    if zip.len() > MAX_ADAPTER_ARCHIVE_ENTRIES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("zip archive exceeds maximum entry count ({MAX_ADAPTER_ARCHIVE_ENTRIES})"),
        ));
    }

    let mut total_bytes: u64 = 0;

    for idx in 0..zip.len() {
        let mut entry = zip.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("corrupt zip entry #{idx}: {err}"),
            )
        })?;

        let raw_name = entry
            .name()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("invalid UTF-8 zip entry name #{idx}: {err}"),
                )
            })?
            .into_owned();
        if raw_name.contains('\0') {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refusing zip entry containing NUL byte",
            ));
        }

        // Reject Unix symlinks stored inside zip archives (`S_IFLNK = 0o120000`).
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Refusing symlink entry '{raw_name}' in debug adapter zip archive"),
            ));
        }

        let target_path = safe_join_rel(dest_dir, Path::new(&raw_name))?;
        if entry.is_dir() || raw_name.ends_with('/') {
            std::fs::create_dir_all(&target_path)
                .map_err(|err| DcError::from_io(err, &target_path))?;
            continue;
        }

        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let mut out_file =
            File::create(&target_path).map_err(|err| DcError::from_io(err, &target_path))?;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|err| DcError::from_io(err, archive_path))?;
            if n == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(n as u64);
            if total_bytes > MAX_ADAPTER_EXTRACTED_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "zip archive exceeds maximum extracted size ({MAX_ADAPTER_EXTRACTED_BYTES} bytes)"
                    ),
                ));
            }
            out_file
                .write_all(&buf[..n])
                .map_err(|err| DcError::from_io(err, &target_path))?;
        }
        out_file
            .flush()
            .map_err(|err| DcError::from_io(err, &target_path))?;

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let sanitized = mode & 0o755;
            if sanitized != 0 {
                let _ = std::fs::set_permissions(
                    &target_path,
                    std::fs::Permissions::from_mode(sanitized),
                );
            }
        }
    }

    Ok(())
}

#[cfg(unix)]
fn ensure_executable_permissions(staging_dir: &Path, entrypoint: &Path) -> DcResult<()> {
    use std::os::unix::fs::PermissionsExt;

    let ext = entrypoint
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    // Native binary entrypoints (`codelldb`, `dlv`, `lldb-dap`) have no script/jar extension.
    if ext.is_empty() || ext == "sh" {
        let mut perms = std::fs::metadata(entrypoint)
            .map_err(|err| DcError::from_io(err, entrypoint))?
            .permissions();
        perms.set_mode(perms.mode() | 0o755);
        std::fs::set_permissions(entrypoint, perms)
            .map_err(|err| DcError::from_io(err, entrypoint))?;
    }

    // Ensure helper binaries bundled alongside CodeLLDB (`lldb/bin/*`, `adapter/codelldb`) stay executable.
    let lldb_bin = staging_dir.join("extension").join("lldb").join("bin");
    if lldb_bin.is_dir()
        && let Ok(entries) = std::fs::read_dir(&lldb_bin)
    {
        for entry in entries.filter_map(Result::ok) {
            let p = entry.path();
            if p.is_file()
                && let Ok(meta) = std::fs::metadata(&p)
            {
                let mut perms = meta.permissions();
                perms.set_mode(perms.mode() | 0o755);
                let _ = std::fs::set_permissions(&p, perms);
            }
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn ensure_executable_permissions(_staging_dir: &Path, _entrypoint: &Path) -> DcResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AdapterTransportKind, DebugAdapterKind};
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::collections::BTreeMap;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn build_tar_gz_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let encoder = GzEncoder::new(Vec::new(), Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for (name, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, name, *data)
                .expect("append tar data");
        }
        let encoder = builder.into_inner().expect("finish tar");
        encoder.finish().expect("finish gzip")
    }

    async fn serve_bytes_once(payload: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = socket.read(&mut req_buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&payload).await;
                let _ = socket.shutdown().await;
            }
        });
        format!("http://{addr}/adapter.tar.gz")
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        hex_lower(&h.finalize())
    }

    #[tokio::test]
    async fn installs_verified_tar_gz_and_rejects_bad_checksum() {
        let temp = TempDir::new().expect("temp dir");
        let adapters_dir = temp.path().join("adapters");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");

        let archive =
            build_tar_gz_bytes(&[("js-debug/src/dapDebugServer.js", b"console.log('ok');\n")]);
        let good_sha = sha256_hex(&archive);

        let entry = DebugAdapterManifestEntry {
            id: "vscode-js-debug".to_owned(),
            display_name: "Test JS Debug".to_owned(),
            adapter_kinds: vec![DebugAdapterKind::Node],
            languages: vec!["javascript".to_owned()],
            version: "1.140.1".to_owned(),
            license: "MIT".to_owned(),
            homepage: "https://example.invalid".to_owned(),
            description: "test".to_owned(),
            transport: AdapterTransportKind::TcpServer,
            supports_auto_install: true,
            requires_runtime: Some("node".to_owned()),
            install_hint: "test".to_owned(),
            artifacts: BTreeMap::new(),
        };

        // 1. Bad checksum MUST fail and leave no installed files.
        let bad_url = serve_bytes_once(archive.clone()).await;
        let bad_artifact = DebugAdapterManifestArtifact {
            url: bad_url,
            sha256: "0".repeat(64),
            archive_kind: DebugAdapterArchiveKind::TarGz,
            entrypoint_rel_path: "js-debug/src/dapDebugServer.js".to_owned(),
        };
        let installer = DebugAdapterInstaller::new(&adapters_dir).with_loopback_http_allowed(true);
        let err = installer
            .install_artifact(&entry, &bad_artifact, &workspace, &mut |_| {})
            .await
            .expect_err("bad sha256 must fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(err.message.contains("SHA-256 checksum mismatch"));
        assert!(!adapters_dir.join("vscode-js-debug").exists());

        // 2. Valid checksum installs atomically and writes lockfile.
        let good_url = serve_bytes_once(archive).await;
        let good_artifact = DebugAdapterManifestArtifact {
            url: good_url,
            sha256: good_sha.clone(),
            archive_kind: DebugAdapterArchiveKind::TarGz,
            entrypoint_rel_path: "js-debug/src/dapDebugServer.js".to_owned(),
        };
        let mut stages = Vec::new();
        let res = installer
            .install_artifact(&entry, &good_artifact, &workspace, &mut |p| {
                stages.push(p.stage)
            })
            .await
            .expect("valid sha256 must succeed");
        assert_eq!(res.sha256, good_sha);
        assert!(Path::new(&res.entrypoint).is_file());
        assert!(stages.contains(&DebugAdapterInstallStage::Downloading));
        assert!(stages.contains(&DebugAdapterInstallStage::Verifying));
        assert!(stages.contains(&DebugAdapterInstallStage::Extracting));
        assert!(stages.contains(&DebugAdapterInstallStage::Completed));

        // 3. Uninstall removes directory and lockfile entry.
        assert!(installer.uninstall("vscode-js-debug").expect("uninstall"));
        assert!(!adapters_dir.join("vscode-js-debug").exists());
    }

    #[test]
    fn rejects_zip_slip_traversal_entries() {
        let temp = TempDir::new().expect("temp dir");
        let zip_path = temp.path().join("evil.zip");
        let dest = temp.path().join("out");
        std::fs::create_dir_all(&dest).expect("dest");

        {
            let file = File::create(&zip_path).expect("zip");
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file("../escape.txt", zip::write::SimpleFileOptions::default())
                .expect("start file");
            writer.write_all(b"evil").expect("write");
            writer.finish().expect("finish");
        }

        let err = extract_zip_safe(&zip_path, &dest).expect_err("zip slip must fail");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        assert!(!temp.path().join("escape.txt").exists());
    }

    #[tokio::test]
    async fn strict_https_installer_rejects_plain_http_urls() {
        let temp = TempDir::new().expect("temp dir");
        let adapters_dir = temp.path().join("adapters");
        let workspace = temp.path().join("ws");
        std::fs::create_dir_all(&workspace).expect("ws");

        let entry = crate::registry::find_manifest_entry("vscode-js-debug").expect("manifest");
        let artifact = DebugAdapterManifestArtifact {
            url: "http://127.0.0.1:9/evil.tar.gz".to_owned(),
            sha256: "a".repeat(64),
            archive_kind: DebugAdapterArchiveKind::TarGz,
            entrypoint_rel_path: "js-debug/src/dapDebugServer.js".to_owned(),
        };

        // Default `DebugAdapterInstaller::new` enforces HTTPS-only at both URL validation and reqwest redirect layer.
        let installer = DebugAdapterInstaller::new(adapters_dir);
        let err = installer
            .install_artifact(entry, &artifact, &workspace, &mut |_| {})
            .await
            .expect_err("strict HTTPS installer must reject plain HTTP");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Verify the underlying reqwest client itself has `https_only(true)` enabled so redirects
        // from HTTPS -> HTTP are rejected at the HTTP client layer as well.
        let strict_client = installer.build_http_client().expect("build strict client");
        let client_err = strict_client
            .get("http://127.0.0.1:9/redirect-target.tar.gz")
            .send()
            .await
            .expect_err("reqwest https_only client must block plain HTTP");
        assert!(
            client_err
                .to_string()
                .to_ascii_lowercase()
                .contains("https")
                || client_err.is_builder(),
            "unexpected strict https_only error: {client_err}"
        );
    }
}
