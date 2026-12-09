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

    async fn install_via_package_manager<F>(
        &self,
        entry: &LspRegistryEntry,
        workspace_root: &Path,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        validate_safe_server_id(&entry.id)?;
        let pkg = entry.package_spec.as_deref().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("registry entry '{}' missing packageSpec", entry.id),
            )
        })?;
        let primary_bin = entry.binary_names.first().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("registry entry '{}' missing binaryNames", entry.id),
            )
        })?;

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
        let staging_dir = tmp_dir.join(format!("{}-{}-{nonce}.staging", entry.id, entry.version));
        tokio::fs::create_dir_all(&staging_dir)
            .await
            .map_err(|err| DcError::from_io(err, &staging_dir))?;

        let final_dir = self.lsp_servers_dir.join(&entry.id).join(&entry.version);

        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Installing,
            bytes_downloaded: 0,
            total_bytes: None,
            message: format!(
                "Installing {} v{} into isolated IDE directory via {:?}...",
                entry.display_name, entry.version, entry.install_strategy
            ),
        });

        let exec_result = self
            .run_isolated_package_manager(entry, pkg, primary_bin, &staging_dir, &final_dir)
            .await;

        let rel_entrypoint = match exec_result {
            Ok(rel) => rel,
            Err(err) => {
                let _ = tokio::fs::remove_dir_all(&staging_dir).await;
                on_progress(LspInstallProgress {
                    server_id: entry.id.clone(),
                    stage: LspInstallStage::Failed,
                    bytes_downloaded: 0,
                    total_bytes: None,
                    message: err.message.clone(),
                });
                return Err(err);
            }
        };

        let staged_bin = staging_dir.join(&rel_entrypoint);
        let bin_sha = tokio::fs::read(&staged_bin)
            .await
            .map(|b| hex_encode_sha256(Sha256::digest(&b).as_slice()))
            .unwrap_or_default();

        let commit = self
            .commit_staged_install(
                entry,
                &staging_dir,
                &rel_entrypoint,
                bin_sha,
                workspace_root,
                0,
                on_progress,
            )
            .await;
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        commit
    }

    async fn run_isolated_package_manager(
        &self,
        entry: &LspRegistryEntry,
        pkg: &str,
        primary_bin: &str,
        staging_dir: &Path,
        final_dir: &Path,
    ) -> DcResult<PathBuf> {
        let mut cmd = match entry.install_strategy {
            LspInstallStrategy::Npm => {
                let mut c = Command::new(platform_tool_name("npm"));
                c.arg("install")
                    .arg("--prefix")
                    .arg(staging_dir)
                    .arg("--no-save")
                    .arg("--no-audit")
                    .arg("--no-fund")
                    .arg("--ignore-scripts")
                    .arg(format!("{pkg}@{}", entry.version));
                if entry.id == "typescript-language-server" {
                    c.arg("typescript");
                }
                c
            }
            LspInstallStrategy::GoInstall => {
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = Command::new("go");
                c.env("GOBIN", &bin_dir)
                    .arg("install")
                    .arg(format!("{pkg}@v{}", entry.version));
                c
            }
            LspInstallStrategy::Cargo => {
                let mut c = Command::new("cargo");
                c.arg("install")
                    .arg("--root")
                    .arg(staging_dir)
                    .arg("--locked")
                    .arg("--version")
                    .arg(&entry.version)
                    .arg(pkg);
                if entry.id == "taplo" {
                    c.args(["--features", "lsp"]);
                }
                c
            }
            LspInstallStrategy::Pip | LspInstallStrategy::Uv => {
                let venv_dir = staging_dir.join("venv");
                let use_uv = entry.install_strategy == LspInstallStrategy::Uv
                    && crate::discovery::find_executable_in_path("uv").is_some();
                if use_uv {
                    let venv_status = Command::new("uv")
                        .arg("venv")
                        .arg(&venv_dir)
                        .output()
                        .await
                        .map_err(|err| {
                            DcError::new(
                                DcErrorCode::IoError,
                                format!("failed to create isolated Python venv via uv: {err}"),
                            )
                        })?;
                    if !venv_status.status.success() {
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!(
                                "uv venv failed: {}",
                                String::from_utf8_lossy(&venv_status.stderr)
                            ),
                        ));
                    }
                    #[cfg(windows)]
                    let venv_python = venv_dir.join("Scripts").join("python.exe");
                    #[cfg(not(windows))]
                    let venv_python = venv_dir.join("bin").join("python");

                    let mut c = Command::new("uv");
                    c.args(["pip", "install", "--python"])
                        .arg(&venv_python)
                        .arg(format!("{pkg}=={}", entry.version));
                    c
                } else {
                    let python = if crate::discovery::find_executable_in_path("python3").is_some() {
                        "python3"
                    } else {
                        "python"
                    };
                    let venv_status = Command::new(python)
                        .args(["-m", "venv"])
                        .arg(&venv_dir)
                        .output()
                        .await
                        .map_err(|err| {
                            DcError::new(
                                DcErrorCode::IoError,
                                format!("failed to create isolated Python venv: {err}"),
                            )
                        })?;
                    if !venv_status.status.success() {
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!(
                                "python -m venv failed: {}",
                                String::from_utf8_lossy(&venv_status.stderr)
                            ),
                        ));
                    }
                    #[cfg(windows)]
                    let pip_path = venv_dir.join("Scripts").join("pip.exe");
                    #[cfg(not(windows))]
                    let pip_path = venv_dir.join("bin").join("pip");

                    let mut c = Command::new(pip_path);
                    c.args(["install", "--disable-pip-version-check"])
                        .arg(format!("{pkg}=={}", entry.version));
                    c
                }
            }
            LspInstallStrategy::DotnetTool => {
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = Command::new("dotnet");
                c.args(["tool", "install", "--tool-path"])
                    .arg(&bin_dir)
                    .arg("--version")
                    .arg(&entry.version)
                    .arg(pkg);
                c
            }
            LspInstallStrategy::Gem => {
                let gem_dir = staging_dir.join("gem");
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = Command::new("gem");
                c.args(["install", "--no-document", "--install-dir"])
                    .arg(&gem_dir)
                    .arg("--bindir")
                    .arg(&bin_dir)
                    .args(["-v", &entry.version, pkg]);
                c
            }
            LspInstallStrategy::GithubRelease | LspInstallStrategy::System => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "unexpected install strategy for package-manager runner",
                ));
            }
        };

        let output = cmd.output().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to invoke installer tool for '{}': {err}. Hint: {}",
                    entry.id, entry.install_hint
                ),
            )
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "isolated install of '{}' failed (exit {:?}): {}",
                    entry.id,
                    output.status.code(),
                    stderr.trim()
                ),
            ));
        }

        if matches!(
            entry.install_strategy,
            LspInstallStrategy::Pip | LspInstallStrategy::Uv
        ) {
            #[cfg(windows)]
            let venv_script = staging_dir
                .join("venv")
                .join("Scripts")
                .join(format!("{primary_bin}.exe"));
            #[cfg(not(windows))]
            let venv_script = staging_dir.join("venv").join("bin").join(primary_bin);

            if tokio::fs::metadata(&venv_script).await.is_err() {
                return Err(DcError::with_path(
                    DcErrorCode::NotFound,
                    format!(
                        "expected Python LSP binary '{}' not found after isolated install",
                        venv_script.display()
                    ),
                    &venv_script,
                ));
            }
            let staging_owned = staging_dir.to_path_buf();
            let final_owned = final_dir.to_path_buf();
            let bin_owned = primary_bin.to_owned();
            return tokio::task::spawn_blocking(move || {
                write_isolated_python_wrapper(&staging_owned, &final_owned, &bin_owned)
            })
            .await
            .map_err(|err| {
                DcError::new(DcErrorCode::Internal, format!("wrapper task join: {err}"))
            })?;
        }

        let rel = match entry.install_strategy {
            LspInstallStrategy::Npm => {
                #[cfg(windows)]
                {
                    PathBuf::from("node_modules")
                        .join(".bin")
                        .join(format!("{primary_bin}.cmd"))
                }
                #[cfg(not(windows))]
                {
                    PathBuf::from("node_modules").join(".bin").join(primary_bin)
                }
            }
            _ => {
                #[cfg(windows)]
                {
                    PathBuf::from("bin").join(format!("{primary_bin}.exe"))
                }
                #[cfg(not(windows))]
                {
                    PathBuf::from("bin").join(primary_bin)
                }
            }
        };
        let full = staging_dir.join(&rel);
        if tokio::fs::metadata(&full).await.is_err() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!(
                    "expected LSP binary '{}' not found after isolated install",
                    rel.display()
                ),
                &full,
            ));
        }
        Ok(rel)
    }

    #[allow(clippy::too_many_arguments)]
    async fn commit_staged_install<F>(
        &self,
        entry: &LspRegistryEntry,
        staging_dir: &Path,
        rel_entrypoint: &Path,
        sha256: String,
        workspace_root: &Path,
        bytes_downloaded: u64,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        let lsp_servers_dir = self.lsp_servers_dir.clone();
        let entry_id = entry.id.clone();
        let entry_display_name = entry.display_name.clone();
        let entry_version = entry.version.clone();
        let staging_dir_owned = staging_dir.to_path_buf();
        let rel_entrypoint_owned = rel_entrypoint.to_path_buf();
        let workspace_root_owned = workspace_root.to_path_buf();

        let install_res = tokio::task::spawn_blocking(move || -> DcResult<LspInstallResult> {
            let server_root = lsp_servers_dir.join(&entry_id);
            fs::create_dir_all(&server_root).map_err(|err| DcError::from_io(err, &server_root))?;
            let final_dir = server_root.join(&entry_version);
            if final_dir.exists() {
                fs::remove_dir_all(&final_dir).map_err(|err| DcError::from_io(err, &final_dir))?;
            }
            fs::rename(&staging_dir_owned, &final_dir)
                .map_err(|err| DcError::from_io(err, &final_dir))?;

            let final_entrypoint = final_dir.join(&rel_entrypoint_owned);
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);

            let mut lock = load_installed_servers_lock(&lsp_servers_dir)?;
            lock.schema_version = 1;
            lock.servers.insert(
                entry_id.clone(),
                InstalledLspServerLock {
                    server_id: entry_id.clone(),
                    version: entry_version.clone(),
                    sha256: sha256.clone(),
                    installed_at_epoch_secs: now_secs,
                    install_dir: final_dir.clone(),
                    entrypoint: final_entrypoint.clone(),
                },
            );
            save_installed_servers_lock(&lsp_servers_dir, &lock)?;

            let statuses =
                list_lsp_registry_statuses(&lsp_servers_dir, &workspace_root_owned, true, None)?;
            let status = statuses
                .into_iter()
                .find(|s| s.id == entry_id)
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("installed LSP server '{entry_id}' missing from status list"),
                    )
                })?;

            Ok(LspInstallResult {
                server_id: entry_id,
                version: entry_version,
                sha256,
                install_dir: final_dir.to_string_lossy().into_owned(),
                entrypoint: final_entrypoint.to_string_lossy().into_owned(),
                status,
            })
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("commit task join: {err}")))??;

        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Completed,
            bytes_downloaded,
            total_bytes: Some(bytes_downloaded),
            message: format!("Installed {} v{}.", entry_display_name, entry.version),
        });

        Ok(install_res)
    }
}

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
fn shell_single_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\"'\"'"))
}

#[cfg(windows)]
fn platform_tool_name(name: &str) -> String {
    format!("{name}.cmd")
}

#[cfg(not(windows))]
fn platform_tool_name(name: &str) -> String {
    name.to_owned()
}

fn validate_safe_server_id(id: &str) -> DcResult<()> {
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

fn validate_relative_path(raw: &str) -> DcResult<PathBuf> {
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

fn extract_zip_safely(zip_path: &Path, dest_dir: &Path) -> DcResult<()> {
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

fn extract_tar_gz_safely(tar_gz_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(tar_gz_path).map_err(|err| DcError::from_io(err, tar_gz_path))?;
    let gz = GzDecoder::new(file);
    extract_tar_reader_safely(gz, dest_dir)
}

fn extract_tar_xz_safely(tar_xz_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(tar_xz_path).map_err(|err| DcError::from_io(err, tar_xz_path))?;
    let xz = lzma_rust2::XzReader::new(file, false);
    extract_tar_reader_safely(xz, dest_dir)
}

fn extract_tar_reader_safely<R: Read>(reader: R, dest_dir: &Path) -> DcResult<()> {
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
fn ensure_executable(path: &Path) -> DcResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)
        .map_err(|err| DcError::from_io(err, path))?
        .permissions();
    perms.set_mode(perms.mode() | 0o755);
    fs::set_permissions(path, perms).map_err(|err| DcError::from_io(err, path))
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) -> DcResult<()> {
    Ok(())
}

fn hex_encode_sha256(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::LspServerKind;
    use serde_json::json;
    use std::io::Cursor;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use zip::write::SimpleFileOptions;

    fn build_zip_bytes(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            for &(name, data, unix_mode) in entries {
                let mut opts = SimpleFileOptions::default();
                if let Some(m) = unix_mode {
                    opts = opts.unix_permissions(m);
                }
                zw.start_file(name, opts).expect("start zip file");
                zw.write_all(data).expect("write zip entry");
            }
            zw.finish().expect("finish zip");
        }
        cursor.into_inner()
    }

    async fn spawn_one_shot_http_server(
        status_line: String,
        headers: String,
        body: Vec<u8>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut req_buf = [0_u8; 2048];
                let _ = socket.read(&mut req_buf).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.shutdown().await;
            }
        });
        format!("http://{addr}/archive.zip")
    }

    fn fake_entry(id: &str, version: &str) -> LspRegistryEntry {
        LspRegistryEntry {
            id: id.to_owned(),
            display_name: "Fake LSP".to_owned(),
            server_kind: LspServerKind::Go,
            languages: vec!["go".to_owned()],
            file_extensions: vec!["go".to_owned()],
            root_markers: vec!["go.mod".to_owned()],
            binary_names: vec!["fake-lsp".to_owned()],
            args: vec!["serve".to_owned()],
            initialization_options: json!({}),
            version: version.to_owned(),
            license: "MIT".to_owned(),
            homepage: "https://example.invalid".to_owned(),
            description: "Fake LSP for loopback test".to_owned(),
            install_strategy: LspInstallStrategy::GithubRelease,
            package_spec: None,
            requires_runtime: None,
            supports_auto_install: true,
            install_hint: "fake".to_owned(),
            artifacts: std::collections::BTreeMap::new(),
        }
    }

    #[tokio::test]
    async fn valid_sha256_installs_atomically_and_wrong_sha256_leaves_no_broken_install() {
        let servers_dir = TempDir::new().expect("servers dir");
        let workspace = TempDir::new().expect("workspace");
        let zip_bytes = build_zip_bytes(&[("bin/gopls", b"#!/bin/sh\necho ok\n", Some(0o755))]);
        let good_sha = hex_encode_sha256(Sha256::digest(&zip_bytes).as_slice());

        // 1. Unconfirmed install must fail immediately.
        let installer =
            LspServerInstaller::new(servers_dir.path()).with_loopback_http_allowed(true);
        let entry = fake_entry("gopls", "0.18.1");
        let bad_artifact = LspRegistryArtifact {
            url: "http://127.0.0.1:1/never-called".to_owned(),
            sha256: good_sha.clone(),
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let unconfirmed = installer
            .install_artifact(&entry, &bad_artifact, workspace.path(), false, &mut |_| {})
            .await
            .expect_err("unconfirmed must fail");
        assert_eq!(unconfirmed.code, DcErrorCode::PermissionDenied);

        // 2. Wrong SHA-256 -> aborts cleanly and leaves zero broken install directory.
        let wrong_url =
            spawn_one_shot_http_server("200 OK".to_owned(), String::new(), zip_bytes.clone()).await;
        let wrong_artifact = LspRegistryArtifact {
            url: wrong_url,
            sha256: "f".repeat(64),
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let err = installer
            .install_artifact(&entry, &wrong_artifact, workspace.path(), true, &mut |_| {})
            .await
            .expect_err("wrong sha256 must abort");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(
            !servers_dir.path().join("gopls").exists(),
            "failed SHA-256 must not leave partial install dir"
        );

        // 3. Valid SHA-256 -> installs atomically and writes lockfile.
        let ok_url =
            spawn_one_shot_http_server("200 OK".to_owned(), String::new(), zip_bytes).await;
        let ok_artifact = LspRegistryArtifact {
            url: ok_url,
            sha256: good_sha.clone(),
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let mut stages = Vec::new();
        let installed = installer
            .install_artifact(&entry, &ok_artifact, workspace.path(), true, &mut |p| {
                stages.push(p.stage);
            })
            .await
            .expect("valid sha256 should install");

        assert_eq!(installed.server_id, "gopls");
        assert_eq!(installed.sha256, good_sha);
        assert!(Path::new(&installed.entrypoint).is_file());
        assert!(stages.contains(&LspInstallStage::Verifying));
        assert!(stages.contains(&LspInstallStage::Completed));

        // Lockfile records installed version; uninstall cleans up.
        let lock = load_installed_servers_lock(servers_dir.path()).expect("load lock");
        assert_eq!(lock.servers["gopls"].version, "0.18.1");

        installer.uninstall_server("gopls").expect("uninstall");
        assert!(!servers_dir.path().join("gopls").exists());
    }

    #[tokio::test]
    async fn blocks_http_redirect_downgrade_oversized_response_and_zip_slip() {
        let servers_dir = TempDir::new().expect("servers dir");
        let workspace = TempDir::new().expect("workspace");
        let entry = fake_entry("gopls", "0.18.1");

        // 1. Redirect to non-loopback HTTP -> blocked!
        let redirect_url = spawn_one_shot_http_server(
            "302 Found".to_owned(),
            "Location: http://evil.example.com/payload.zip\r\n".to_owned(),
            Vec::new(),
        )
        .await;
        let installer =
            LspServerInstaller::new(servers_dir.path()).with_loopback_http_allowed(true);
        let redir_artifact = LspRegistryArtifact {
            url: redirect_url,
            sha256: "0".repeat(64),
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let err = installer
            .install_artifact(&entry, &redir_artifact, workspace.path(), true, &mut |_| {})
            .await
            .expect_err("HTTP redirect to non-HTTPS must be blocked");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // 2. Oversized download -> blocked before finishing!
        let big_body = vec![b'A'; 4096];
        let big_url =
            spawn_one_shot_http_server("200 OK".to_owned(), String::new(), big_body.clone()).await;
        let capped_installer = LspServerInstaller::new(servers_dir.path())
            .with_loopback_http_allowed(true)
            .with_max_download_bytes(512);
        let big_artifact = LspRegistryArtifact {
            url: big_url,
            sha256: hex_encode_sha256(Sha256::digest(&big_body).as_slice()),
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let err = capped_installer
            .install_artifact(&entry, &big_artifact, workspace.path(), true, &mut |_| {})
            .await
            .expect_err("oversized download must be blocked");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        // 3. Zip-Slip (`../escape.txt`) -> blocked!
        let slip_zip = build_zip_bytes(&[("../escape.txt", b"pwned", Some(0o644))]);
        let slip_sha = hex_encode_sha256(Sha256::digest(&slip_zip).as_slice());
        let slip_url =
            spawn_one_shot_http_server("200 OK".to_owned(), String::new(), slip_zip).await;
        let slip_artifact = LspRegistryArtifact {
            url: slip_url,
            sha256: slip_sha,
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let err = installer
            .install_artifact(&entry, &slip_artifact, workspace.path(), true, &mut |_| {})
            .await
            .expect_err("zip-slip must be blocked");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // 4. Symlink inside zip -> blocked!
        let sym_zip = {
            let mut cursor = Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut cursor);
                zw.add_symlink("bin/link", "/etc/passwd", SimpleFileOptions::default())
                    .expect("add symlink entry");
                zw.finish().expect("finish sym zip");
            }
            cursor.into_inner()
        };
        let sym_sha = hex_encode_sha256(Sha256::digest(&sym_zip).as_slice());
        let sym_url = spawn_one_shot_http_server("200 OK".to_owned(), String::new(), sym_zip).await;
        let sym_artifact = LspRegistryArtifact {
            url: sym_url,
            sha256: sym_sha,
            archive_kind: LspArchiveKind::Zip,
            entrypoint_rel_path: "bin/gopls".to_owned(),
        };
        let err = installer
            .install_artifact(&entry, &sym_artifact, workspace.path(), true, &mut |_| {})
            .await
            .expect_err("symlink inside zip must be blocked");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    #[test]
    fn python_wrapper_references_final_dir_without_staging_path_leak() {
        let tmp = TempDir::new().expect("tempdir");
        let staging = tmp.path().join(".tmp").join("basedpyright-1.28.2.staging");
        let final_dir = tmp.path().join("basedpyright").join("1.28.2");
        let staged_script = staging
            .join("venv")
            .join("bin")
            .join("basedpyright-langserver");
        fs::create_dir_all(staged_script.parent().expect("parent")).expect("mkdir");
        fs::write(
            &staged_script,
            format!("#!{}/venv/bin/python\nprint('ok')\n", staging.display()),
        )
        .expect("write script");

        let rel = write_isolated_python_wrapper(&staging, &final_dir, "basedpyright-langserver")
            .expect("write wrapper");
        let wrapper_text = fs::read_to_string(staging.join(&rel)).expect("read wrapper");
        assert!(
            !wrapper_text.contains(&staging.to_string_lossy().into_owned())
                && !wrapper_text.contains(".staging"),
            "wrapper must never leak staging path: {wrapper_text}"
        );
        assert!(
            wrapper_text.contains(&final_dir.to_string_lossy().into_owned()),
            "wrapper must reference final install dir: {wrapper_text}"
        );
    }

    #[test]
    fn extracts_tar_xz_archive_safely() {
        let tmp = TempDir::new().expect("tempdir");
        let tar_xz_path = tmp.path().join("zls.tar.xz");
        let dest = tmp.path().join("out");

        // Build a real in-memory tar archive and XZ-compress it using lzma-rust2
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let data = b"#!/bin/sh\necho zls\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "zls", &data[..])
                .expect("append zls");
            builder.finish().expect("finish tar");
        }
        {
            let file = File::create(&tar_xz_path).expect("create tar.xz");
            let mut xz_writer =
                lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(1))
                    .expect("xz writer");
            xz_writer.write_all(&tar_bytes).expect("write xz");
            xz_writer.finish().expect("finish xz");
        }

        extract_tar_xz_safely(&tar_xz_path, &dest).expect("extract tar.xz");
        let extracted = fs::read_to_string(dest.join("zls")).expect("read extracted zls");
        assert!(extracted.contains("echo zls"));
    }
}
