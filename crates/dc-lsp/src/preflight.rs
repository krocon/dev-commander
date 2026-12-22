//! Fast pre-flight executable probing for LSP servers (Follow-up 032 / D6).
//!
//! Specifically guards against `rustup` proxy shims (such as `~/.cargo/bin/rust-analyzer` or
//! `rust-analyzer.exe`) that exist as executable files on `PATH` / `CARGO_HOME/bin` even when
//! the `rust-analyzer` component has not been installed for the active toolchain. Without a
//! pre-flight `--version` probe, discovery reports `rust-analyzer` as installed and spawning
//! fails late with `"LSP server exited unexpectedly"`.

use crate::discovery::{DetectedServer, resolve_executable_in_dir};
use crate::protocol::LspServerKind;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Bounded wall-clock timeout for `--version` pre-flight probes.
pub const DEFAULT_PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(3);

/// Actionable installation command for a missing `rustup` `rust-analyzer` component.
pub const RUST_ANALYZER_INSTALL_HINT: &str = "rustup component add rust-analyzer";

/// Maximum bytes read from each of stdout and stderr during a pre-flight probe.
const MAX_PROBE_OUTPUT_BYTES: u64 = 16 * 1024;

/// Classification of a failed LSP server pre-flight probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreFlightFailureKind {
    /// Executable is a `rustup` proxy shim whose target component is not installed for the
    /// active toolchain (or no default toolchain is configured).
    MissingRustupComponent,
    /// Binary executed but exited with a non-zero status code.
    NonZeroExit,
    /// Binary could not be spawned (missing file, permission error, invalid executable).
    SpawnError,
    /// Probe exceeded the bounded timeout and the child process was killed.
    TimedOut,
}

/// Structured diagnostics for a failed LSP server pre-flight probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreFlightFailure {
    pub kind: PreFlightFailureKind,
    pub binary: PathBuf,
    pub exit_code: Option<i32>,
    pub detail: String,
    pub install_hint: String,
}

impl PreFlightFailure {
    /// Converts this pre-flight failure into a user-facing [`DcError`] carrying the install hint.
    #[must_use]
    pub fn to_dc_error(&self, server_kind: LspServerKind) -> DcError {
        let name = server_kind.display_name();
        match self.kind {
            PreFlightFailureKind::MissingRustupComponent => DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{name} at '{}' is a rustup proxy shim, but the component is not installed for the active toolchain ({}). Install it with: {}",
                    self.binary.display(),
                    self.detail,
                    self.install_hint,
                ),
            ),
            PreFlightFailureKind::NonZeroExit => {
                let code_desc = self
                    .exit_code
                    .map_or_else(|| "signal".to_owned(), |c| c.to_string());
                DcError::new(
                    DcErrorCode::NotFound,
                    format!(
                        "{name} pre-flight check failed for '{}' (exit {code_desc}): {} (install: {})",
                        self.binary.display(),
                        self.detail,
                        self.install_hint,
                    ),
                )
            }
            PreFlightFailureKind::SpawnError => DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{name} binary '{}' could not be executed: {} (install: {})",
                    self.binary.display(),
                    self.detail,
                    self.install_hint,
                ),
            ),
            PreFlightFailureKind::TimedOut => DcError::new(
                DcErrorCode::IoError,
                format!(
                    "{name} pre-flight check timed out for '{}': {} (install: {})",
                    self.binary.display(),
                    self.detail,
                    self.install_hint,
                ),
            ),
        }
    }
}

/// Result of running a fast pre-flight `--version` probe against a candidate LSP binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreFlightOutcome {
    /// Binary exited cleanly with status 0 and no missing-component markers.
    Available { version: Option<String> },
    /// Binary failed pre-flight and must not be treated as a ready server.
    Unavailable(PreFlightFailure),
}

impl PreFlightOutcome {
    /// Returns `true` when the probed binary is usable.
    #[must_use]
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    /// Returns the structured failure details when unavailable.
    #[must_use]
    pub fn failure(&self) -> Option<&PreFlightFailure> {
        match self {
            Self::Available { .. } => None,
            Self::Unavailable(failure) => Some(failure),
        }
    }
}

/// Returns `true` when `binary` has the stem of a `rustup`-proxied Rust language server
/// (`rust-analyzer` or legacy `rls`).
#[must_use]
pub fn is_rustup_proxied_lsp_binary(binary: &Path) -> bool {
    binary
        .file_stem()
        .and_then(OsStr::to_str)
        .is_some_and(|stem| {
            stem.eq_ignore_ascii_case("rust-analyzer") || stem.eq_ignore_ascii_case("rls")
        })
}

/// Returns `true` when `binary` resides inside a standard Cargo/rustup bin directory
/// (such as `~/.cargo/bin/rust-analyzer` or `$CARGO_HOME/bin/rust-analyzer.exe`).
#[must_use]
pub fn is_likely_rustup_shim_path(binary: &Path) -> bool {
    let cargo_home = std::env::var_os("CARGO_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    is_likely_rustup_shim_path_with_cargo_home(binary, cargo_home.as_deref())
}

fn is_likely_rustup_shim_path_with_cargo_home(binary: &Path, cargo_home: Option<&Path>) -> bool {
    if !is_rustup_proxied_lsp_binary(binary) {
        return false;
    }
    let Some(parent) = binary.parent() else {
        return false;
    };
    let parent_is_bin = parent
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("bin"));
    if !parent_is_bin {
        return false;
    }
    if let Some(cargo_home) = cargo_home
        && paths_refer_to_same_dir(&cargo_home.join("bin"), parent)
    {
        return true;
    }
    parent
        .parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.eq_ignore_ascii_case(".cargo"))
}

/// Returns `true` when a server candidate requires a fast `--version` pre-flight probe.
#[must_use]
pub fn requires_preflight_probe(kind: LspServerKind, binary: &Path) -> bool {
    kind == LspServerKind::RustAnalyzer || is_rustup_proxied_lsp_binary(binary)
}

fn install_hint_for(kind: LspServerKind, binary: &Path) -> String {
    if kind == LspServerKind::RustAnalyzer || is_rustup_proxied_lsp_binary(binary) {
        RUST_ANALYZER_INSTALL_HINT.to_owned()
    } else {
        kind.install_hint().to_owned()
    }
}

/// Pure output classifier for `--version` probe results (shared by production and tests).
#[must_use]
pub fn classify_probe_output(
    kind: LspServerKind,
    binary: &Path,
    exit_code: Option<i32>,
    success: bool,
    stdout: &str,
    stderr: &str,
) -> PreFlightOutcome {
    let hint = install_hint_for(kind, binary);
    let combined = format!("{stdout}\n{stderr}");
    let lower = combined.to_ascii_lowercase();

    let missing_component = is_rustup_missing_component_message(&lower);
    if missing_component {
        return PreFlightOutcome::Unavailable(PreFlightFailure {
            kind: PreFlightFailureKind::MissingRustupComponent,
            binary: binary.to_path_buf(),
            exit_code,
            detail: first_diagnostic_line(stderr, stdout)
                .unwrap_or_else(|| "rustup component is not installed".to_owned()),
            install_hint: hint,
        });
    }

    if success {
        let version = stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned);
        return PreFlightOutcome::Available { version };
    }

    if !is_rustup_proxied_lsp_binary(binary) && is_node_lsp_missing_transport_message(&lower) {
        return PreFlightOutcome::Available { version: None };
    }

    PreFlightOutcome::Unavailable(PreFlightFailure {
        kind: PreFlightFailureKind::NonZeroExit,
        binary: binary.to_path_buf(),
        exit_code,
        detail: first_diagnostic_line(stderr, stdout)
            .unwrap_or_else(|| "binary exited with non-zero status".to_owned()),
        install_hint: hint,
    })
}

fn is_node_lsp_missing_transport_message(lower: &str) -> bool {
    lower.contains("connection input stream is not set")
        && (lower.contains("--stdio") || lower.contains("--node-ipc"))
}

fn sibling_version_cli(binary: &Path) -> Option<PathBuf> {
    let stem = binary.file_stem()?.to_str()?;
    let sibling_name = if stem.eq_ignore_ascii_case("basedpyright-langserver") {
        "basedpyright"
    } else if stem.eq_ignore_ascii_case("pyright-langserver") {
        "pyright"
    } else {
        return None;
    };
    let parent = binary.parent()?;
    resolve_executable_in_dir(parent, sibling_name)
}

fn is_rustup_missing_component_message(lower: &str) -> bool {
    lower.contains("unknown binary")
        || lower.contains("not installed for the toolchain")
        || lower.contains("rustup component add")
        || lower.contains("not applicable to the")
        || lower.contains("no default toolchain")
        || lower.contains("no default configured")
        || (lower.contains("is not installed")
            && (lower.contains("rust-analyzer")
                || lower.contains("rustup")
                || lower.contains("toolchain")
                || lower.contains("component")))
}

fn first_diagnostic_line(stderr: &str, stdout: &str) -> Option<String> {
    stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            let max_chars = 240;
            if line.chars().count() > max_chars {
                let truncated: String = line.chars().take(max_chars).collect();
                format!("{truncated}...")
            } else {
                line.to_owned()
            }
        })
}

#[cfg(windows)]
fn configure_command_platform(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_command_platform(_cmd: &mut Command) {}

struct BoundedPipeReader {
    buf: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    done_rx: std::sync::mpsc::Receiver<()>,
}

impl BoundedPipeReader {
    fn spawn<R: Read + Send + 'static>(mut stream: R) -> Self {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let buf_clone = std::sync::Arc::clone(&buf);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            let mut total = 0usize;
            let max = MAX_PROBE_OUTPUT_BYTES as usize;
            while total < max {
                let limit = (max - total).min(chunk.len());
                match stream.read(&mut chunk[..limit]) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut guard = match buf_clone.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        guard.extend_from_slice(&chunk[..n]);
                        total += n;
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = done_tx.send(());
        });
        Self { buf, done_rx }
    }

    fn collect_bounded(self, wait_limit: Duration) -> Vec<u8> {
        let _ = self.done_rx.recv_timeout(wait_limit);
        match self.buf.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

fn terminate_probe_child(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let mut kill_tree = Command::new("taskkill");
        kill_tree
            .args(["/F", "/T", "/PID", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_command_platform(&mut kill_tree);
        let _ = kill_tree.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs a fast `--version` pre-flight probe on `binary` with [`DEFAULT_PREFLIGHT_TIMEOUT`].
#[must_use]
pub fn probe_server_binary(
    kind: LspServerKind,
    binary: &Path,
    workspace_root: Option<&Path>,
    env: &BTreeMap<String, String>,
) -> PreFlightOutcome {
    probe_server_binary_with_timeout(kind, binary, workspace_root, env, DEFAULT_PREFLIGHT_TIMEOUT)
}

/// Runs a `--version` pre-flight probe on `binary`, killing and reaping the child if `timeout`
/// elapses before exit.
#[must_use]
pub fn probe_server_binary_with_timeout(
    kind: LspServerKind,
    binary: &Path,
    workspace_root: Option<&Path>,
    env: &BTreeMap<String, String>,
    timeout: Duration,
) -> PreFlightOutcome {
    let hint = install_hint_for(kind, binary);
    let probe_target = sibling_version_cli(binary).unwrap_or_else(|| binary.to_path_buf());

    let mut cmd = Command::new(&probe_target);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_command_platform(&mut cmd);

    if let Some(dir) = workspace_root
        && dir.is_dir()
    {
        cmd.current_dir(dir);
    }
    if !env.is_empty() {
        cmd.envs(env);
    }
    if !crate::discovery::env_has_path_key(env) {
        let base_path = std::env::var_os("PATH");
        let home = crate::discovery::user_home_dir();
        let child_path = crate::discovery::build_child_path_env(
            base_path.as_deref(),
            probe_target.parent(),
            home.as_deref(),
        );
        cmd.env("PATH", child_path);
    }

    let mut child = match spawn_with_etxtbsy_retry(&mut cmd) {
        Ok(child) => child,
        Err(err) => {
            return PreFlightOutcome::Unavailable(PreFlightFailure {
                kind: PreFlightFailureKind::SpawnError,
                binary: binary.to_path_buf(),
                exit_code: None,
                detail: err.to_string(),
                install_hint: hint,
            });
        }
    };

    let stdout_reader = child.stdout.take().map(BoundedPipeReader::spawn);
    let stderr_reader = child.stderr.take().map(BoundedPipeReader::spawn);

    let deadline = Instant::now() + timeout;
    let mut poll_delay = Duration::from_millis(2);

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    break None;
                }
                let remaining = deadline.saturating_duration_since(now);
                std::thread::sleep(poll_delay.min(remaining));
                poll_delay = (poll_delay * 2).min(Duration::from_millis(25));
            }
            Err(err) => {
                terminate_probe_child(&mut child);
                return PreFlightOutcome::Unavailable(PreFlightFailure {
                    kind: PreFlightFailureKind::SpawnError,
                    binary: binary.to_path_buf(),
                    exit_code: None,
                    detail: format!("failed while waiting for probe process: {err}"),
                    install_hint: hint,
                });
            }
        }
    };

    let Some(status) = status else {
        // Bound wall time strictly: kill the full process tree (Windows) and reap the child so no
        // zombie/grandchild remains holding TempDir or pipe handles open.
        terminate_probe_child(&mut child);
        return PreFlightOutcome::Unavailable(PreFlightFailure {
            kind: PreFlightFailureKind::TimedOut,
            binary: binary.to_path_buf(),
            exit_code: None,
            detail: format!("probe timed out after {}ms", timeout.as_millis()),
            install_hint: hint,
        });
    };

    // Never block indefinitely waiting for EOF in case a grandchild inherited stdout/stderr pipes.
    let pipe_grace = deadline
        .saturating_duration_since(Instant::now())
        .clamp(Duration::from_millis(25), Duration::from_millis(150));
    let stdout_bytes = stdout_reader
        .map(|r| r.collect_bounded(pipe_grace))
        .unwrap_or_default();
    let stderr_bytes = stderr_reader
        .map(|r| r.collect_bounded(pipe_grace))
        .unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout_bytes);
    let stderr = String::from_utf8_lossy(&stderr_bytes);

    classify_probe_output(
        kind,
        binary,
        status.code(),
        status.success(),
        &stdout,
        &stderr,
    )
}

fn spawn_with_etxtbsy_retry(cmd: &mut Command) -> std::io::Result<std::process::Child> {
    let mut attempts = 0u8;
    loop {
        match cmd.spawn() {
            Ok(child) => return Ok(child),
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 3 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10 * u64::from(attempts)));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Validates a [`DetectedServer`] before spawning its stdio LSP transport.
///
/// For servers that do not require pre-flight probing, this returns `Ok(())` immediately without
/// spawning any subprocess. For `rust-analyzer` (and rustup-proxied Rust LSP shims), runs a
/// bounded `--version` probe and returns a clear [`DcError`] containing
/// `"rustup component add rust-analyzer"` when the shim/component is unavailable.
pub fn verify_server_preflight(
    server: &DetectedServer,
    workspace_root: Option<&Path>,
) -> DcResult<()> {
    if !requires_preflight_probe(server.kind, &server.command) {
        return Ok(());
    }
    match probe_server_binary(server.kind, &server.command, workspace_root, &server.env) {
        PreFlightOutcome::Available { .. } => Ok(()),
        PreFlightOutcome::Unavailable(failure) => Err(failure.to_dc_error(server.kind)),
    }
}

/// Searches `path_env` for `binary`, skipping any candidate that fails pre-flight probing when
/// `kind` requires it (so a broken `~/.cargo/bin/rust-analyzer` shim earlier in `PATH` does
/// not shadow a working `rust-analyzer` later in `PATH`).
pub(crate) fn find_verified_executable_in_path(
    kind: LspServerKind,
    path_env: &OsStr,
    binary: &str,
    workspace_root: &Path,
) -> Option<PathBuf> {
    let empty_env = BTreeMap::new();
    for dir in std::env::split_paths(path_env) {
        if let Some(candidate) = resolve_executable_in_dir(&dir, binary)
            && (!requires_preflight_probe(kind, &candidate)
                || probe_server_binary(kind, &candidate, Some(workspace_root), &empty_env)
                    .is_available())
        {
            return Some(candidate);
        }
    }
    None
}

/// Resolves and pre-flight probes `<cargo_home>/bin/rust-analyzer`, skipping a duplicate probe
/// when `<cargo_home>/bin` was already scanned in `path_env`.
pub(crate) fn resolve_verified_rust_analyzer_in_cargo_home(
    cargo_home: &Path,
    path_env: Option<&OsStr>,
    workspace_root: &Path,
) -> Option<PathBuf> {
    let cargo_bin = cargo_home.join("bin");
    if let Some(paths) = path_env
        && std::env::split_paths(paths).any(|dir| paths_refer_to_same_dir(&dir, &cargo_bin))
    {
        return None;
    }
    let candidate = resolve_executable_in_dir(&cargo_bin, "rust-analyzer")?;
    let empty_env = BTreeMap::new();
    if probe_server_binary(
        LspServerKind::RustAnalyzer,
        &candidate,
        Some(workspace_root),
        &empty_env,
    )
    .is_available()
    {
        Some(candidate)
    } else {
        None
    }
}

/// Runs [`verify_server_preflight`] on Tokio's blocking pool when a probe is required, avoiding
/// blocking async worker threads.
pub(crate) async fn verify_server_preflight_async(
    server: DetectedServer,
    workspace_root: PathBuf,
) -> DcResult<()> {
    if !requires_preflight_probe(server.kind, &server.command) {
        return Ok(());
    }
    tokio::task::spawn_blocking(move || verify_server_preflight(&server, Some(&workspace_root)))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Discovers and verifies the target language server for `kind` off the Tokio async worker pool.
///
/// Only probes `kind` (never unrelated servers such as `rust-analyzer` when starting TypeScript),
/// and avoids double-probing `SystemPath`/`Rustup` binaries already verified during discovery.
pub(crate) async fn discover_and_verify_server_for_start(
    project_root: PathBuf,
    workspace_folders: Vec<PathBuf>,
    kind: LspServerKind,
    workspace_trusted: bool,
    lsp_servers_dir: Option<PathBuf>,
) -> DcResult<DetectedServer> {
    tokio::task::spawn_blocking(move || {
        let mut detected = crate::discovery::detect_server_for_kind_with_dir(
            &project_root,
            kind,
            workspace_trusted,
            lsp_servers_dir.as_deref(),
        );
        if detected.is_none() {
            for folder in workspace_folders {
                if folder != project_root {
                    detected = crate::discovery::detect_server_for_kind_with_dir(
                        &folder,
                        kind,
                        workspace_trusted,
                        lsp_servers_dir.as_deref(),
                    );
                    if detected.is_some() {
                        break;
                    }
                }
            }
        }
        let detected = detected.ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "language server '{}' not found (install: {})",
                    kind.display_name(),
                    kind.install_hint()
                ),
            )
        })?;
        if !workspace_trusted
            && matches!(
                detected.source,
                crate::discovery::ServerDiscoverySource::WorkspaceNodeModules
                    | crate::discovery::ServerDiscoverySource::WorkspaceVenv
            )
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to spawn workspace-local language server in Restricted Mode",
                &detected.command,
            ));
        }
        if !matches!(
            detected.source,
            crate::discovery::ServerDiscoverySource::SystemPath
                | crate::discovery::ServerDiscoverySource::Rustup
        ) {
            verify_server_preflight(&detected, Some(&project_root))?;
        }
        Ok(detected)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

fn paths_refer_to_same_dir(a: &Path, b: &Path) -> bool {
    if paths_equal_platform(a, b) {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => paths_equal_platform(&ca, &cb),
        _ => false,
    }
}

#[cfg(any(windows, test))]
fn windows_paths_equal_case_insensitive(a: &Path, b: &Path) -> bool {
    let normalize = |p: &Path| -> String {
        let replaced = p.to_string_lossy().replace('/', "\\");
        let trimmed = replaced.trim_end_matches('\\');
        if trimmed.ends_with(':') {
            format!("{trimmed}\\").to_ascii_lowercase()
        } else {
            trimmed.to_ascii_lowercase()
        }
    };
    normalize(a) == normalize(b)
}

#[cfg(windows)]
fn paths_equal_platform(a: &Path, b: &Path) -> bool {
    a == b || windows_paths_equal_case_insensitive(a, b)
}

#[cfg(not(windows))]
fn paths_equal_platform(a: &Path, b: &Path) -> bool {
    a == b
}

#[cfg(test)]
mod tests;
