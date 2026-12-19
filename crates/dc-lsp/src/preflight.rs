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
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME").filter(|v| !v.is_empty())
        && PathBuf::from(cargo_home).join("bin") == parent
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

    PreFlightOutcome::Unavailable(PreFlightFailure {
        kind: PreFlightFailureKind::NonZeroExit,
        binary: binary.to_path_buf(),
        exit_code,
        detail: first_diagnostic_line(stderr, stdout)
            .unwrap_or_else(|| "binary exited with non-zero status".to_owned()),
        install_hint: hint,
    })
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

fn spawn_bounded_reader<R: Read + Send + 'static>(
    mut stream: R,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stream
            .by_ref()
            .take(MAX_PROBE_OUTPUT_BYTES)
            .read_to_end(&mut buf);
        // Drain any remaining bytes up to EOF only briefly if child is still writing?
        // Stopping at MAX_PROBE_OUTPUT_BYTES keeps memory bounded.
        buf
    })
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

    let mut cmd = Command::new(binary);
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

    let stdout_handle = child.stdout.take().map(spawn_bounded_reader);
    let stderr_handle = child.stderr.take().map(spawn_bounded_reader);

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
                let _ = child.kill();
                let _ = child.wait();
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
        // Bound wall time strictly: kill and reap the child process so no zombie/orphan remains.
        // Reader threads are intentionally not joined unconditionally on timeout in case a
        // grandchild inherited a pipe descriptor.
        let _ = child.kill();
        let _ = child.wait();
        return PreFlightOutcome::Unavailable(PreFlightFailure {
            kind: PreFlightFailureKind::TimedOut,
            binary: binary.to_path_buf(),
            exit_code: None,
            detail: format!("probe timed out after {}ms", timeout.as_millis()),
            install_hint: hint,
        });
    };

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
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

fn paths_refer_to_same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::LspClient;
    use crate::discovery::{ServerDiscoverySource, detect_language_servers_with_env};
    use tempfile::TempDir;

    #[cfg(unix)]
    fn write_test_script(dir: &Path, name: &str, unix_body: &str, _windows_body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        std::fs::create_dir_all(dir).expect("create bin dir");
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{unix_body}\n")).expect("write unix script");
        let mut perms = std::fs::metadata(&path).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x");
        path
    }

    #[cfg(windows)]
    fn write_test_script(dir: &Path, name: &str, _unix_body: &str, windows_body: &str) -> PathBuf {
        std::fs::create_dir_all(dir).expect("create bin dir");
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n{windows_body}\r\n"))
            .expect("write windows cmd script");
        path
    }

    #[test]
    fn genuine_rust_analyzer_version_passes_preflight() {
        let tmp = TempDir::new().expect("tempdir");
        let bin = write_test_script(
            tmp.path(),
            "rust-analyzer",
            "echo 'rust-analyzer 1.85.0 (4d91de4e48 2025-02-17)'\nexit 0",
            "echo rust-analyzer 1.85.0 (4d91de4e48 2025-02-17)\r\nexit /b 0",
        );

        let outcome = probe_server_binary(
            LspServerKind::RustAnalyzer,
            &bin,
            Some(tmp.path()),
            &BTreeMap::new(),
        );
        assert!(
            outcome.is_available(),
            "expected available, got {outcome:?}"
        );
        match outcome {
            PreFlightOutcome::Available { version } => {
                assert!(
                    version
                        .as_deref()
                        .is_some_and(|v| v.contains("rust-analyzer 1.85.0")),
                    "unexpected version: {version:?}"
                );
            }
            PreFlightOutcome::Unavailable(err) => panic!("unexpected failure: {err:?}"),
        }
    }

    #[test]
    fn rustup_unknown_binary_shim_fails_with_actionable_hint() {
        let tmp = TempDir::new().expect("tempdir");
        let cargo_bin = tmp.path().join(".cargo").join("bin");
        let shim = write_test_script(
            &cargo_bin,
            "rust-analyzer",
            "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable-aarch64-apple-darwin'.\" >&2\nexit 1",
            "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable-x86_64-pc-windows-msvc'. 1>&2\r\nexit /b 1",
        );

        assert!(is_likely_rustup_shim_path(&shim));
        let outcome = probe_server_binary(
            LspServerKind::RustAnalyzer,
            &shim,
            Some(tmp.path()),
            &BTreeMap::new(),
        );
        let failure = outcome.failure().expect("shim must fail pre-flight");
        assert_eq!(failure.kind, PreFlightFailureKind::MissingRustupComponent);
        assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
        assert_eq!(failure.exit_code, Some(1));
        assert!(failure.detail.contains("Unknown binary"));

        let err = failure.to_dc_error(LspServerKind::RustAnalyzer);
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert!(
            err.message.contains("rustup component add rust-analyzer"),
            "missing install hint in error: {}",
            err.message
        );
    }

    #[test]
    fn rustup_not_installed_and_generic_nonzero_fail_with_actionable_hint() {
        let tmp = TempDir::new().expect("tempdir");
        let not_installed = write_test_script(
            &tmp.path().join("shim1"),
            "rust-analyzer",
            "echo \"error: 'rust-analyzer' is not installed for the toolchain 'stable'.\" >&2\nexit 1",
            "echo error: 'rust-analyzer' is not installed for the toolchain 'stable'. 1>&2\r\nexit /b 1",
        );
        let outcome1 = probe_server_binary(
            LspServerKind::RustAnalyzer,
            &not_installed,
            Some(tmp.path()),
            &BTreeMap::new(),
        );
        let failure1 = outcome1.failure().expect("not-installed shim must fail");
        assert_eq!(failure1.kind, PreFlightFailureKind::MissingRustupComponent);
        assert_eq!(failure1.install_hint, RUST_ANALYZER_INSTALL_HINT);

        let generic_fail = write_test_script(
            &tmp.path().join("shim2"),
            "rust-analyzer",
            "echo 'fatal: broken wrapper' >&2\nexit 127",
            "echo fatal: broken wrapper 1>&2\r\nexit /b 127",
        );
        let outcome2 = probe_server_binary(
            LspServerKind::RustAnalyzer,
            &generic_fail,
            Some(tmp.path()),
            &BTreeMap::new(),
        );
        let failure2 = outcome2.failure().expect("non-zero binary must fail");
        assert_eq!(failure2.kind, PreFlightFailureKind::NonZeroExit);
        assert_eq!(failure2.exit_code, Some(127));
        assert_eq!(failure2.install_hint, RUST_ANALYZER_INSTALL_HINT);
        assert!(
            failure2
                .to_dc_error(LspServerKind::RustAnalyzer)
                .message
                .contains("rustup component add rust-analyzer")
        );
    }

    #[test]
    fn slow_hanging_binary_times_out_and_is_killed_cleanly() {
        let tmp = TempDir::new().expect("tempdir");
        let slow = write_test_script(
            tmp.path(),
            "rust-analyzer",
            "exec sleep 30",
            "ping -n 30 127.0.0.1 >nul",
        );

        let started = Instant::now();
        let outcome = probe_server_binary_with_timeout(
            LspServerKind::RustAnalyzer,
            &slow,
            Some(tmp.path()),
            &BTreeMap::new(),
            Duration::from_millis(150),
        );
        let elapsed = started.elapsed();

        let failure = outcome.failure().expect("hanging binary must time out");
        assert_eq!(failure.kind, PreFlightFailureKind::TimedOut);
        assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
        assert!(
            elapsed < Duration::from_secs(5),
            "probe must return promptly after killing timed-out child, took {elapsed:?}"
        );
    }

    #[test]
    fn nonexistent_binary_fails_cleanly_as_spawn_error() {
        let tmp = TempDir::new().expect("tempdir");
        let missing = tmp.path().join("does-not-exist").join("rust-analyzer");

        let outcome = probe_server_binary(
            LspServerKind::RustAnalyzer,
            &missing,
            Some(tmp.path()),
            &BTreeMap::new(),
        );
        let failure = outcome.failure().expect("missing binary must fail");
        assert_eq!(failure.kind, PreFlightFailureKind::SpawnError);
        assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
        assert!(
            failure
                .to_dc_error(LspServerKind::RustAnalyzer)
                .message
                .contains("rustup component add rust-analyzer")
        );
    }

    #[test]
    fn classify_probe_output_handles_rustup_variants_without_false_positives() {
        let bin = Path::new("/Users/dev/.cargo/bin/rust-analyzer");

        let ok = classify_probe_output(
            LspServerKind::RustAnalyzer,
            bin,
            Some(0),
            true,
            "rust-analyzer 0.3.2345-standalone (abc1234 2025-03-03)\n",
            "",
        );
        assert!(ok.is_available());

        for sample in [
            "error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.",
            "error: 'rust-analyzer' is not installed for the toolchain 'stable'.",
            "To install, run `rustup component add rust-analyzer`",
            "error: the 'rust-analyzer' binary is not applicable to the toolchain",
            "error: no default toolchain is configured",
        ] {
            let res =
                classify_probe_output(LspServerKind::RustAnalyzer, bin, Some(1), false, "", sample);
            let failure = res.failure().expect("rustup error must fail");
            assert_eq!(
                failure.kind,
                PreFlightFailureKind::MissingRustupComponent,
                "failed to classify: {sample}"
            );
            assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
        }
    }

    #[test]
    fn discovery_skips_broken_rustup_shim_and_falls_back_to_working_binary() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("rust-project");
        std::fs::create_dir_all(&workspace).expect("create workspace");

        let cargo_home = tmp.path().join("cargo-home");
        let cargo_bin = cargo_home.join("bin");
        let _broken_shim = write_test_script(
            &cargo_bin,
            "rust-analyzer",
            "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.\" >&2\nexit 1",
            "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable'. 1>&2\r\nexit /b 1",
        );

        // Case 1: Only broken rustup shim exists in PATH and CARGO_HOME/bin -> NOT detected!
        let only_shim_path = std::env::join_paths([cargo_bin.as_path()]).expect("join paths");
        let detected_none = detect_language_servers_with_env(
            &workspace,
            Some(only_shim_path.as_os_str()),
            Some(&cargo_home),
        );
        assert!(
            detected_none
                .iter()
                .all(|s| s.kind != LspServerKind::RustAnalyzer),
            "broken rustup shim in PATH must not be reported as available: {detected_none:?}"
        );

        // Case 1b: Broken rustup shim exists ONLY in CARGO_HOME/bin (empty PATH) -> NOT detected!
        let detected_cargo_only =
            detect_language_servers_with_env(&workspace, None, Some(&cargo_home));
        assert!(
            detected_cargo_only
                .iter()
                .all(|s| s.kind != LspServerKind::RustAnalyzer),
            "broken rustup shim in CARGO_HOME/bin must not be reported as available: {detected_cargo_only:?}"
        );

        // Case 2: Broken rustup shim precedes a genuine binary in PATH -> genuine binary wins!
        let homebrew_bin = tmp.path().join("homebrew-bin");
        let working_ra = write_test_script(
            &homebrew_bin,
            "rust-analyzer",
            "echo 'rust-analyzer 1.85.0'\nexit 0",
            "echo rust-analyzer 1.85.0\r\nexit /b 0",
        );
        let combined_path =
            std::env::join_paths([cargo_bin.as_path(), homebrew_bin.as_path()]).expect("join");
        let detected_fallback = detect_language_servers_with_env(
            &workspace,
            Some(combined_path.as_os_str()),
            Some(&cargo_home),
        );
        let ra = detected_fallback
            .iter()
            .find(|s| s.kind == LspServerKind::RustAnalyzer)
            .expect("working rust-analyzer after broken shim must be detected");
        assert_eq!(ra.command, working_ra);
        assert_eq!(ra.source, ServerDiscoverySource::SystemPath);
    }

    #[test]
    fn lsp_client_spawn_fails_fast_on_broken_rustup_shim() {
        let tmp = TempDir::new().expect("tempdir");
        let cargo_bin = tmp.path().join(".cargo").join("bin");
        let shim = write_test_script(
            &cargo_bin,
            "rust-analyzer",
            "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.\" >&2\nexit 1",
            "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable'. 1>&2\r\nexit /b 1",
        );

        let server = DetectedServer {
            kind: LspServerKind::RustAnalyzer,
            server_id: Some("rust-analyzer".to_owned()),
            name: "rust-analyzer".to_owned(),
            command: shim,
            args: Vec::new(),
            source: ServerDiscoverySource::Rustup,
            initialization_options: None,
            env: BTreeMap::new(),
        };

        let err = match LspClient::spawn(&server, tmp.path(), 0) {
            Ok(_) => panic!("broken rustup shim must fail fast before spawning LSP transport"),
            Err(err) => err,
        };
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert!(
            err.message.contains("rustup component add rust-analyzer"),
            "error must contain actionable rustup install command, got: {}",
            err.message
        );
    }
}
