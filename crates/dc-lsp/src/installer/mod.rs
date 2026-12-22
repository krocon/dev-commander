//! Verified, isolated LSP Server Auto-Installer (`crates/dc-lsp`).
//!
//! Installs version-pinned language servers strictly into the IDE-owned directory
//! `<lsp_servers_dir>/<server_id>/<version>/` (never globally) only after explicit
//! user confirmation (`confirmed: true`):
//! - For HTTPS release binaries: enforces HTTPS-only, `redirect::Policy::none()` with
//!   HTTPS-verified manual redirects, streamed download byte limit, SHA-256 digest
//!   verification BEFORE extraction, zip-slip/tar-slip/symlink/hardlink/size/entry-count
//!   protections, and atomic staging -> rename.
//! - For package-manager strategies (`npm`, `goInstall`, `cargo`, `pip`, `uv`, `dotnetTool`,
//!   `gem`): installs strictly into an isolated staging directory inside `<lsp_servers_dir>`
//!   with pinned versions and never mutates global tool directories.

use crate::registry::{
    InstalledLspServerLock, LspArchiveKind, LspInstallProgress, LspInstallResult, LspInstallStage,
    LspInstallStrategy, LspRegistryArtifact, LspRegistryEntry, current_target_platform,
    find_registry_entry, list_lsp_registry_statuses, load_installed_servers_lock,
    save_installed_servers_lock,
};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tar::Archive;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use zip::ZipArchive;

mod archive;
mod package_managers;
#[cfg(test)]
mod tests;

pub use archive::write_isolated_python_wrapper;

use archive::*;

/// Maximum compressed download size allowed per LSP server archive (256 MiB).
pub const MAX_LSP_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum total uncompressed size allowed during extraction (512 MiB).
pub const MAX_LSP_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum number of entries allowed inside a single archive.
pub const MAX_LSP_ARCHIVE_ENTRIES: usize = 16_384;
/// Maximum HTTP redirect hops permitted while verifying every target URL.
const MAX_REDIRECT_HOPS: usize = 5;

/// Secure, isolated LSP server installer targeting `<lsp_servers_dir>`.
#[derive(Debug, Clone)]
pub struct LspServerInstaller {
    lsp_servers_dir: PathBuf,
    allow_loopback_http: bool,
    max_download_bytes: u64,
    connect_timeout: Duration,
    request_timeout: Duration,
    tool_search_dirs_override: Option<Vec<PathBuf>>,
}

impl LspServerInstaller {
    /// Creates an installer targeting `lsp_servers_dir` (strictly HTTPS downloads only).
    pub fn new(lsp_servers_dir: impl Into<PathBuf>) -> Self {
        Self {
            lsp_servers_dir: lsp_servers_dir.into(),
            allow_loopback_http: false,
            max_download_bytes: MAX_LSP_DOWNLOAD_BYTES,
            connect_timeout: Duration::from_secs(15),
            request_timeout: Duration::from_secs(240),
            tool_search_dirs_override: None,
        }
    }

    /// Permits `http://127.0.0.1` / `http://[::1]` URLs strictly for local integration tests.
    #[doc(hidden)]
    pub fn with_loopback_http_allowed(mut self, allowed: bool) -> Self {
        self.allow_loopback_http = allowed;
        self
    }

    /// Overrides the maximum download size (used by deterministic oversized-response tests).
    #[doc(hidden)]
    pub fn with_max_download_bytes(mut self, max_bytes: u64) -> Self {
        self.max_download_bytes = max_bytes;
        self
    }

    /// Overrides the executable search directories used by package-manager installs
    /// (used by deterministic tests without mutating process `PATH`).
    #[doc(hidden)]
    pub fn with_tool_search_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.tool_search_dirs_override = Some(dirs);
        self
    }

    /// Installs a registry LSP server by ID after verifying explicit user confirmation.
    pub async fn install_from_registry<F>(
        &self,
        server_id: &str,
        workspace_root: &Path,
        confirmed: bool,
        mut on_progress: F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        if !confirmed {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Installing LSP server '{server_id}' requires explicit user confirmation (confirmed: true)."
                ),
            ));
        }

        let entry = find_registry_entry(server_id)?;
        if !entry.supports_auto_install {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "LSP server '{}' is system-managed and cannot be auto-installed. {}",
                    entry.id, entry.install_hint
                ),
            ));
        }

        match entry.install_strategy {
            LspInstallStrategy::GithubRelease => {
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
                self.install_artifact(entry, artifact, workspace_root, confirmed, &mut on_progress)
                    .await
            }
            LspInstallStrategy::Npm
            | LspInstallStrategy::GoInstall
            | LspInstallStrategy::Cargo
            | LspInstallStrategy::Pip
            | LspInstallStrategy::Uv
            | LspInstallStrategy::DotnetTool
            | LspInstallStrategy::Gem => {
                self.install_via_package_manager(entry, workspace_root, &mut on_progress)
                    .await
            }
            LspInstallStrategy::System => Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "LSP server '{}' is system-managed. {}",
                    entry.id, entry.install_hint
                ),
            )),
        }
    }

    /// Downloads, SHA-256 verifies, and extracts a pinned release artifact atomically.
    pub async fn install_artifact<F>(
        &self,
        entry: &LspRegistryEntry,
        artifact: &LspRegistryArtifact,
        workspace_root: &Path,
        confirmed: bool,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        if !confirmed {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Installing LSP server '{}' requires explicit user confirmation.",
                    entry.id
                ),
            ));
        }
        validate_safe_server_id(&entry.id)?;
        self.validate_download_url(&artifact.url)?;

        tokio::fs::create_dir_all(&self.lsp_servers_dir)
            .await
            .map_err(|err| DcError::from_io(err, &self.lsp_servers_dir))?;
        let tmp_dir = self.lsp_servers_dir.join(".tmp");
        tokio::fs::create_dir_all(&tmp_dir)
            .await
            .map_err(|err| DcError::from_io(err, &tmp_dir))?;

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

        let _ = tokio::fs::remove_file(&archive_path).await;
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;

        if let Err(ref err) = result {
            on_progress(LspInstallProgress {
                server_id: entry.id.clone(),
                stage: LspInstallStage::Failed,
                bytes_downloaded: 0,
                total_bytes: None,
                message: err.message.clone(),
            });
        }
        result
    }

    /// Removes an IDE-managed LSP server installation from `<lsp_servers_dir>/<server_id>`.
    pub fn uninstall_server(&self, server_id: &str) -> DcResult<()> {
        validate_safe_server_id(server_id)?;
        let target_dir = self.lsp_servers_dir.join(server_id);
        if target_dir.exists() {
            let confined = resolve_confined_path(&self.lsp_servers_dir, &target_dir)?;
            fs::remove_dir_all(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        }
        let mut lock = load_installed_servers_lock(&self.lsp_servers_dir)?;
        lock.servers.remove(server_id);
        save_installed_servers_lock(&self.lsp_servers_dir, &lock)?;
        Ok(())
    }

    fn build_http_client(&self) -> DcResult<reqwest::Client> {
        reqwest::Client::builder()
            .user_agent("dev-commander-lsp-installer/1.0")
            .redirect(reqwest::redirect::Policy::none())
            .https_only(!self.allow_loopback_http)
            .connect_timeout(self.connect_timeout)
            .timeout(self.request_timeout)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to build LSP installer HTTP client: {err}"),
                )
            })
    }

    fn validate_download_url(&self, raw_url: &str) -> DcResult<reqwest::Url> {
        let parsed = reqwest::Url::parse(raw_url).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid LSP download URL '{raw_url}': {err}"),
            )
        })?;
        match parsed.scheme() {
            "https" => Ok(parsed),
            "http" if self.allow_loopback_http => {
                let host = parsed.host_str().unwrap_or_default();
                if host == "127.0.0.1" || host == "localhost" || host == "[::1]" || host == "::1" {
                    Ok(parsed)
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        format!("non-HTTPS LSP download URL blocked: '{raw_url}'"),
                    ))
                }
            }
            _ => Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("non-HTTPS LSP download URL blocked: '{raw_url}'"),
            )),
        }
    }

    async fn fetch_with_verified_redirects(
        &self,
        client: &reqwest::Client,
        initial_url: &str,
    ) -> DcResult<reqwest::Response> {
        let mut current = self.validate_download_url(initial_url)?;
        for _ in 0..=MAX_REDIRECT_HOPS {
            let response = client.get(current.clone()).send().await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed to download '{current}': {err}"),
                )
            })?;
            if response.status().is_redirection() {
                let Some(loc) = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("redirect response from '{current}' missing Location header"),
                    ));
                };
                let next = current.join(loc).map_err(|err| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("invalid redirect Location '{loc}': {err}"),
                    )
                })?;
                current = self.validate_download_url(next.as_str())?;
                continue;
            }
            if !response.status().is_success() {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "LSP server download from '{current}' failed with HTTP {}",
                        response.status()
                    ),
                ));
            }
            return Ok(response);
        }
        Err(DcError::new(
            DcErrorCode::IoError,
            format!("LSP download exceeded maximum {MAX_REDIRECT_HOPS} redirects"),
        ))
    }

    async fn download_verify_and_extract<F>(
        &self,
        entry: &LspRegistryEntry,
        artifact: &LspRegistryArtifact,
        archive_path: &Path,
        staging_dir: &Path,
        workspace_root: &Path,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Downloading,
            bytes_downloaded: 0,
            total_bytes: None,
            message: format!("Downloading {} v{}...", entry.display_name, entry.version),
        });

        let client = self.build_http_client()?;
        let response = self
            .fetch_with_verified_redirects(&client, &artifact.url)
            .await?;

        let total_bytes = response.content_length();
        if let Some(len) = total_bytes
            && len > self.max_download_bytes
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "LSP download size {len} exceeds maximum allowed {} bytes",
                    self.max_download_bytes
                ),
            ));
        }

        let mut out_file = tokio::fs::File::create(archive_path)
            .await
            .map_err(|err| DcError::from_io(err, archive_path))?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0_u64;
        let mut stream = response.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("error reading LSP download stream: {err}"),
                )
            })?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > self.max_download_bytes {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "LSP download exceeded streamed limit of {} bytes",
                        self.max_download_bytes
                    ),
                ));
            }
            hasher.update(&chunk);
            out_file
                .write_all(&chunk)
                .await
                .map_err(|err| DcError::from_io(err, archive_path))?;
            on_progress(LspInstallProgress {
                server_id: entry.id.clone(),
                stage: LspInstallStage::Downloading,
                bytes_downloaded: downloaded,
                total_bytes,
                message: format!("Downloaded {downloaded} bytes..."),
            });
        }
        out_file
            .flush()
            .await
            .map_err(|err| DcError::from_io(err, archive_path))?;
        drop(out_file);

        // Verify SHA-256 BEFORE unpacking anything!
        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Verifying,
            bytes_downloaded: downloaded,
            total_bytes: Some(downloaded),
            message: format!("Verifying SHA-256 for {} v{}...", entry.id, entry.version),
        });

        let actual_sha = hex_encode_sha256(hasher.finalize().as_slice());
        if !actual_sha.eq_ignore_ascii_case(artifact.sha256.trim()) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "SHA-256 verification failed for '{}': expected {}, got {}",
                    entry.id, artifact.sha256, actual_sha
                ),
            ));
        }

        // Extract safely into staging_dir
        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Extracting,
            bytes_downloaded: downloaded,
            total_bytes: Some(downloaded),
            message: format!("Extracting {} v{}...", entry.id, entry.version),
        });

        let archive_path_owned = archive_path.to_path_buf();
        let staging_dir_owned = staging_dir.to_path_buf();
        let archive_kind = artifact.archive_kind;
        let entrypoint_rel = artifact.entrypoint_rel_path.clone();

        let rel_entry = validate_relative_path(&artifact.entrypoint_rel_path)?;
        let rel_entry_for_extract = rel_entry.clone();
        tokio::task::spawn_blocking(move || -> DcResult<()> {
            match archive_kind {
                LspArchiveKind::Zip => extract_zip_safely(&archive_path_owned, &staging_dir_owned)?,
                LspArchiveKind::TarGz => {
                    extract_tar_gz_safely(&archive_path_owned, &staging_dir_owned)?
                }
                LspArchiveKind::TarXz => {
                    extract_tar_xz_safely(&archive_path_owned, &staging_dir_owned)?
                }
                LspArchiveKind::Binary => {
                    let rel = validate_relative_path(&entrypoint_rel)?;
                    let dst = staging_dir_owned.join(rel);
                    if let Some(parent) = dst.parent() {
                        fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                    }
                    fs::copy(&archive_path_owned, &dst)
                        .map_err(|err| DcError::from_io(err, &dst))?;
                }
            }
            let staged_entrypoint = staging_dir_owned.join(&rel_entry_for_extract);
            if !staged_entrypoint.is_file() {
                return Err(DcError::with_path(
                    DcErrorCode::NotFound,
                    format!(
                        "expected LSP entrypoint '{}' missing after extraction",
                        rel_entry_for_extract.display()
                    ),
                    &staged_entrypoint,
                ));
            }
            ensure_executable(&staged_entrypoint)?;
            Ok(())
        })
        .await
        .map_err(|err| {
            DcError::new(DcErrorCode::Internal, format!("extract task join: {err}"))
        })??;

        self.commit_staged_install(
            entry,
            staging_dir,
            &rel_entry,
            actual_sha,
            workspace_root,
            downloaded,
            on_progress,
        )
        .await
    }
}
