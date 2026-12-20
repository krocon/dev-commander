//! Cross-platform OS-level sandbox isolation for autonomous AI agent commands (`run_command`).
//!
//! Enforces:
//! - Writable filesystem confinement strictly to the canonical workspace / worktree root
//!   (plus safe device nodes like `/dev/null` on Unix, or the ephemeral AppContainer temp folder
//!   on Windows).
//! - Outbound/inbound network disabled by default (`allow_network = false`).
//! - Strict platform separation via `#[cfg(target_os = "...")]`:
//!   - **macOS**: `/usr/bin/sandbox-exec` Seatbelt SBPL profile (full write + network isolation).
//!   - **Linux**: `bwrap` (bubblewrap) with `--ro-bind / / --bind <ws> <ws> --unshare-net`,
//!     falling back to Landlock LSM (`landlock_create_ruleset` / `landlock_restrict_self`).
//!   - **Windows**: Windows AppContainer (`CreateAppContainerProfile` + `SECURITY_CAPABILITIES`
//!     via `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES` + targeted workspace NTFS ACL + Win32
//!     Job Object), with fail-closed downgrade to `WindowsRestrictedJob` (`available = false`)
//!     when AppContainer cannot be initialized on a host.

use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "windows", test))]
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use unix as platform;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
mod windows_appcontainer;
#[cfg(target_os = "windows")]
mod windows_appcontainer_guards;
#[cfg(target_os = "windows")]
use windows as platform;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    pub fn detect_sandbox_status() -> SandboxStatus {
        SandboxStatus::unavailable(
            "OS command sandbox is not implemented on this target platform; auto-approval is downgraded to ask.",
        )
    }

    pub async fn execute_in_sandbox(
        _policy: &SandboxPolicy,
        _program: &str,
        _args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        Err("OS command sandbox is unavailable on this platform".to_string())
    }

    pub async fn spawn_in_sandbox(
        _policy: &SandboxPolicy,
        _program: &str,
        _args: &[String],
        _display_cmd: String,
        _cancel_flag: Arc<AtomicBool>,
        _cancel_notify: Arc<Notify>,
        _done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        Err("OS command sandbox is unavailable on this platform".to_string())
    }
}

#[cfg(test)]
mod tests;

/// Active OS sandbox backend detected for AI agent shell command execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SandboxBackendKind {
    MacOsSeatbelt,
    LinuxBubblewrap,
    LinuxLandlock,
    WindowsAppContainer,
    WindowsRestrictedJob,
    Unavailable,
}

/// Capabilities and availability of the host OS command sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStatus {
    /// `true` ONLY when full filesystem write confinement AND network isolation are enforced by
    /// the OS sandbox. When `false`, the agent MUST downgrade `auto` / `allowlist` shell policies
    /// to `ask` and clearly inform the user.
    pub available: bool,
    pub backend: SandboxBackendKind,
    pub label: String,
    pub isolates_filesystem: bool,
    pub isolates_network: bool,
    pub detail: String,
}

impl SandboxStatus {
    /// Helper for tests or unavailable hosts.
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self {
            available: false,
            backend: SandboxBackendKind::Unavailable,
            label: "Unavailable".to_string(),
            isolates_filesystem: false,
            isolates_network: false,
            detail: detail.into(),
        }
    }
}

/// Sandbox policy applied to a single agent command invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    pub writable_root: PathBuf,
    pub allow_network: bool,
    pub timeout: Duration,
}

impl SandboxPolicy {
    pub fn new(writable_root: impl Into<PathBuf>, timeout: Duration) -> Self {
        Self {
            writable_root: writable_root.into(),
            allow_network: false,
            timeout,
        }
    }
}

/// Captured output of a sandboxed command execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxExecutionOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub sandboxed: bool,
    pub backend: SandboxBackendKind,
}

const MAX_BACKGROUND_OUTPUT_BYTES: usize = 256 * 1024;
static NEXT_BG_JOB_ID: AtomicU64 = AtomicU64::new(1);

/// Live snapshot of a background command executing inside the OS sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundJobSnapshot {
    pub job_id: String,
    pub command: String,
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub sandboxed: bool,
    pub backend: SandboxBackendKind,
    pub truncated: bool,
    pub killed: bool,
}

pub(crate) struct BgJobState {
    pub(crate) command: String,
    pub(crate) running: bool,
    pub(crate) exit_code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) sandboxed: bool,
    pub(crate) backend: SandboxBackendKind,
    pub(crate) truncated: bool,
    pub(crate) killed: bool,
}

impl BgJobState {
    pub(crate) fn append_stdout(&mut self, chunk: &str) {
        append_bounded(&mut self.stdout, chunk, &mut self.truncated);
    }

    pub(crate) fn append_stderr(&mut self, chunk: &str) {
        append_bounded(&mut self.stderr, chunk, &mut self.truncated);
    }
}

fn append_bounded(target: &mut String, chunk: &str, truncated: &mut bool) {
    if chunk.is_empty() {
        return;
    }
    if target.len().saturating_add(chunk.len()) <= MAX_BACKGROUND_OUTPUT_BYTES {
        target.push_str(chunk);
        return;
    }
    *truncated = true;
    let remaining = MAX_BACKGROUND_OUTPUT_BYTES.saturating_sub(target.len());
    if remaining > 0 {
        let mut end = remaining.min(chunk.len());
        while end > 0 && !chunk.is_char_boundary(end) {
            end -= 1;
        }
        target.push_str(&chunk[..end]);
    }
}

struct ManagedBgJob {
    state: Arc<Mutex<BgJobState>>,
    cancel_flag: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    done_notify: Arc<Notify>,
}

/// Manages long-running background commands launched strictly inside the OS sandbox.
///
/// Automatically kills all running child processes on `kill_all()` or `Drop`.
#[derive(Default)]
pub struct BackgroundJobManager {
    jobs: Mutex<HashMap<String, ManagedBgJob>>,
}

impl Drop for BackgroundJobManager {
    fn drop(&mut self) {
        self.kill_all();
    }
}

impl BackgroundJobManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawns `program` with `args` inside the OS sandbox as a background job and returns its `job_id`.
    pub async fn spawn(
        &self,
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<BackgroundJobSnapshot, String> {
        if program.trim().is_empty() || program.contains('\0') {
            return Err("Command program must not be empty or contain NUL bytes".to_string());
        }
        if args.iter().any(|a| a.contains('\0')) {
            return Err("Command arguments must not contain NUL bytes".to_string());
        }

        let job_id = format!("bg-{}", NEXT_BG_JOB_ID.fetch_add(1, Ordering::Relaxed));
        let display_cmd = if args.is_empty() {
            program.to_string()
        } else {
            format!("{program} {}", args.join(" "))
        };
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_notify = Arc::new(Notify::new());
        let done_notify = Arc::new(Notify::new());

        let state = platform::spawn_in_sandbox(
            policy,
            program,
            args,
            display_cmd,
            Arc::clone(&cancel_flag),
            Arc::clone(&cancel_notify),
            Arc::clone(&done_notify),
        )
        .await?;

        let snapshot = snapshot_from_state(&job_id, &state);
        if let Ok(mut guard) = self.jobs.lock() {
            guard.insert(
                job_id,
                ManagedBgJob {
                    state,
                    cancel_flag,
                    cancel_notify,
                    done_notify,
                },
            );
        }
        Ok(snapshot)
    }

    /// Returns the current output and lifecycle state of `job_id`, optionally waiting up to `wait_ms`
    /// for completion or new output.
    pub async fn get_output(
        &self,
        job_id: &str,
        wait_ms: u64,
    ) -> Result<BackgroundJobSnapshot, String> {
        let (state, done_notify) = {
            let guard = self
                .jobs
                .lock()
                .map_err(|_| "Background job registry lock poisoned".to_string())?;
            let job = guard
                .get(job_id)
                .ok_or_else(|| format!("Background command job not found: {job_id}"))?;
            (Arc::clone(&job.state), Arc::clone(&job.done_notify))
        };

        let clamped_wait = wait_ms.min(10_000);
        if clamped_wait > 0 {
            let is_running = state.lock().map(|g| g.running).unwrap_or(false);
            if is_running {
                let notified = done_notify.notified();
                let still_running = state.lock().map(|g| g.running).unwrap_or(false);
                if still_running {
                    let _ =
                        tokio::time::timeout(Duration::from_millis(clamped_wait), notified).await;
                }
            }
        }

        Ok(snapshot_from_state(job_id, &state))
    }

    /// Terminates a single background job and returns its final snapshot.
    pub async fn kill(&self, job_id: &str) -> Result<BackgroundJobSnapshot, String> {
        let (state, cancel_flag, cancel_notify, done_notify) = {
            let guard = self
                .jobs
                .lock()
                .map_err(|_| "Background job registry lock poisoned".to_string())?;
            let job = guard
                .get(job_id)
                .ok_or_else(|| format!("Background command job not found: {job_id}"))?;
            (
                Arc::clone(&job.state),
                Arc::clone(&job.cancel_flag),
                Arc::clone(&job.cancel_notify),
                Arc::clone(&job.done_notify),
            )
        };

        cancel_flag.store(true, Ordering::SeqCst);
        cancel_notify.notify_waiters();
        let is_running = state.lock().map(|g| g.running).unwrap_or(false);
        if is_running {
            let notified = done_notify.notified();
            if state.lock().map(|g| g.running).unwrap_or(false) {
                let _ = tokio::time::timeout(Duration::from_secs(2), notified).await;
            }
        }
        Ok(snapshot_from_state(job_id, &state))
    }

    /// Signals every managed background job to terminate immediately.
    pub fn kill_all(&self) {
        if let Ok(guard) = self.jobs.lock() {
            for job in guard.values() {
                job.cancel_flag.store(true, Ordering::SeqCst);
                job.cancel_notify.notify_waiters();
            }
        }
    }
}

fn snapshot_from_state(job_id: &str, state: &Arc<Mutex<BgJobState>>) -> BackgroundJobSnapshot {
    match state.lock() {
        Ok(g) => BackgroundJobSnapshot {
            job_id: job_id.to_string(),
            command: g.command.clone(),
            running: g.running,
            exit_code: g.exit_code,
            stdout: g.stdout.clone(),
            stderr: g.stderr.clone(),
            sandboxed: g.sandboxed,
            backend: g.backend,
            truncated: g.truncated,
            killed: g.killed,
        },
        Err(_) => BackgroundJobSnapshot {
            job_id: job_id.to_string(),
            command: String::new(),
            running: false,
            exit_code: Some(-1),
            stdout: String::new(),
            stderr: "Background job state unavailable".to_string(),
            sandboxed: false,
            backend: SandboxBackendKind::Unavailable,
            truncated: false,
            killed: true,
        },
    }
}

/// Escapes a path string for embedding inside a macOS Seatbelt (SBPL) string literal.
/// Rejects NUL and newline characters to prevent SBPL injection.
pub fn escape_sbpl_string(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("Sandbox writable root must not be empty".to_string());
    }
    if raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
        return Err(
            "Sandbox writable root contains forbidden control characters (NUL/CR/LF)".to_string(),
        );
    }
    let mut escaped = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            other => escaped.push(other),
        }
    }
    Ok(escaped)
}

/// Builds a macOS Seatbelt SBPL profile confining writes to `canonical_root` (plus standard
/// harmless device nodes) and denying all network access unless `allow_network` is `true`.
pub fn build_macos_seatbelt_profile(
    canonical_root: &Path,
    allow_network: bool,
) -> Result<String, String> {
    let root_str = canonical_root
        .to_str()
        .ok_or_else(|| "Workspace root path is not valid UTF-8 for SBPL sandbox".to_string())?;
    let escaped_root = escape_sbpl_string(root_str)?;
    let network_rule = if allow_network {
        "(allow network*)"
    } else {
        "(deny network*)"
    };
    Ok(format!(
        "(version 1)\n\
         (deny default)\n\
         (allow process-exec)\n\
         (allow process-fork)\n\
         (allow signal (target same-sandbox))\n\
         (allow sysctl-read)\n\
         (allow mach-lookup\n\
           (global-name \"com.apple.system.logger\")\n\
           (global-name \"com.apple.system.opendirectoryd.libinfo\")\n\
           (global-name \"com.apple.bsd.dirhelper\")\n\
           (global-name \"com.apple.CoreServices.coreservicesd\"))\n\
         (allow file-read*)\n\
         (allow file-write*\n\
           (subpath \"{escaped_root}\")\n\
           (literal \"/dev/null\")\n\
           (literal \"/dev/zero\")\n\
           (literal \"/dev/tty\"))\n\
         {network_rule}\n"
    ))
}

// ---------------------------------------------------------------------------
// Cross-platform Windows AppContainer planning & formatting helpers
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "windows", test))]
pub(crate) const APPCONTAINER_MAX_NAME_LEN: usize = 64;

#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowsCapabilityKind {
    InternetClient,
    PrivateNetworkClientServer,
}

/// Selects the Windows AppContainer capability SIDs required by `allow_network`.
///
/// When `allow_network == false`, zero capabilities are attached so the Windows kernel blocks
/// outbound and inbound TCP/UDP sockets (including loopback).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn plan_windows_capabilities(allow_network: bool) -> Vec<WindowsCapabilityKind> {
    if allow_network {
        vec![
            WindowsCapabilityKind::InternetClient,
            WindowsCapabilityKind::PrivateNetworkClientServer,
        ]
    } else {
        Vec::new()
    }
}

/// Formats a sanitized, bounded (`<= 64` characters) Windows AppContainer profile name.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn format_appcontainer_profile_name(
    prefix: &str,
    pid: u32,
    seq: u64,
    canonical_root: Option<&Path>,
) -> Result<String, String> {
    let trimmed = prefix.trim();
    if trimmed.is_empty() {
        return Err("AppContainer profile prefix must not be empty".to_string());
    }
    if !trimmed.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err("AppContainer profile prefix must start with an ASCII letter".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("AppContainer profile prefix contains forbidden characters".to_string());
    }

    let name = match canonical_root {
        Some(root) => {
            let normalized = root.to_string_lossy().to_ascii_lowercase();
            let digest = Sha256::digest(normalized.as_bytes());
            let hash8 = format!(
                "{:02x}{:02x}{:02x}{:02x}",
                digest[0], digest[1], digest[2], digest[3]
            );
            format!("{trimmed}.{pid}.{seq:x}.{hash8}")
        }
        None => format!("{trimmed}.{pid}.{seq:x}"),
    };

    if name.len() > APPCONTAINER_MAX_NAME_LEN {
        return Err(format!(
            "AppContainer profile name '{name}' exceeds Windows {APPCONTAINER_MAX_NAME_LEN}-character limit ({} chars)",
            name.len()
        ));
    }
    Ok(name)
}

/// Validates that `raw_path` is a safe, non-root filesystem path suitable for targeted Windows
/// AppContainer ACL modification (refuses drive roots like `C:\` and UNC share roots).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn validate_windows_acl_target(raw_path: &str) -> Result<String, String> {
    if raw_path.is_empty() {
        return Err("Windows AppContainer writable root must not be empty".to_string());
    }
    if raw_path.contains('\0') || raw_path.contains('\n') || raw_path.contains('\r') {
        return Err(
            "Windows AppContainer writable root contains forbidden control characters".to_string(),
        );
    }

    let normalized = raw_path.replace('/', "\\");
    let stripped = normalized
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| normalized.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| normalized.clone());

    let trimmed = stripped.trim_end_matches('\\');
    if trimmed.is_empty() {
        return Err("Refusing to grant AppContainer ACL on filesystem root".to_string());
    }

    // Reject bare drive root (`C:` or `C:\` or `C:\.`).
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!(
            "Refusing to grant AppContainer ACL on drive root '{raw_path}'"
        ));
    }
    if bytes.len() == 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && bytes[3] == b'.'
    {
        return Err(format!(
            "Refusing to grant AppContainer ACL on drive root '{raw_path}'"
        ));
    }

    // Reject UNC server or share root (`\\server` or `\\server\share`).
    if let Some(unc_rest) = trimmed.strip_prefix(r"\\") {
        let non_empty_parts = unc_rest
            .split('\\')
            .filter(|part| !part.is_empty() && *part != ".")
            .count();
        if non_empty_parts < 3 {
            return Err(format!(
                "Refusing to grant AppContainer ACL on UNC server/share root '{raw_path}'"
            ));
        }
    }

    Ok(raw_path.to_string())
}

/// Returns `true` if `program` refers to the Windows `cmd.exe` shell (case-insensitive).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn is_windows_cmd_exe(program: &str) -> bool {
    let trimmed = program.trim().trim_matches('"');
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    base.eq_ignore_ascii_case("cmd.exe") || base.eq_ignore_ascii_case("cmd")
}

/// Quotes a single Windows command-line argument using standard Win32 `CommandLineToArgvW` rules.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"'))
    {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            other => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(other);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Builds a Win32 `CreateProcessW` command line string.
///
/// For `cmd.exe /C <single-command-string>`, uses `/S /C "<command>"` without CRT backslash-quote
/// escaping because `cmd.exe` strips only the outer quote pair under `/S` and does not unescape
/// `\"` sequences (essential for commands like `node -e "process.exit(0)"`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn build_windows_command_line_str(program: &str, args: &[String]) -> String {
    if is_windows_cmd_exe(program) && args.len() == 2 && args[0].eq_ignore_ascii_case("/C") {
        return format!("{} /S /C \"{}\"", quote_windows_arg(program), args[1]);
    }
    let mut cmdline = quote_windows_arg(program);
    for arg in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(arg));
    }
    cmdline
}

/// Extracts candidate toolchain executable names invoked by a sandboxed Windows command so the
/// AppContainer runner can grant temporary read-only execute (`RX`) access to non-system toolchain
/// directories on `PATH` (e.g. `C:\hostedtoolcache\windows\node\...` or `\.cargo\bin`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn extract_windows_command_executables(program: &str, args: &[String]) -> Vec<String> {
    const CMD_BUILTINS: &[&str] = &[
        "call", "cd", "chdir", "cls", "copy", "date", "del", "dir", "echo", "endlocal", "erase",
        "exit", "for", "goto", "if", "md", "mkdir", "mklink", "move", "path", "pause", "popd",
        "prompt", "pushd", "rd", "rem", "ren", "rename", "rmdir", "set", "setlocal", "shift",
        "start", "time", "title", "type", "ver", "verify", "vol",
    ];
    const NODE_WRAPPERS: &[&str] = &["npm", "npx", "pnpm", "pnpx", "yarn", "corepack", "tsx"];

    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |name: &str| {
        let cleaned = name.trim().trim_matches('"');
        if cleaned.is_empty() {
            return;
        }
        if !out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(cleaned))
        {
            out.push(cleaned.to_string());
        }
    };

    let primary =
        if is_windows_cmd_exe(program) && args.len() >= 2 && args[0].eq_ignore_ascii_case("/C") {
            let raw = args[1].trim_start();
            if let Some(rest) = raw.strip_prefix('"') {
                rest.split('"').next().unwrap_or("")
            } else {
                raw.split(|c: char| c.is_whitespace() || matches!(c, '&' | '|' | '>' | '<'))
                    .next()
                    .unwrap_or("")
            }
        } else {
            program
        };

    let primary_stem = primary
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(primary)
        .split('.')
        .next()
        .unwrap_or("");

    if !primary.is_empty()
        && !CMD_BUILTINS
            .iter()
            .any(|b| b.eq_ignore_ascii_case(primary_stem))
    {
        push_unique(primary);
        if NODE_WRAPPERS
            .iter()
            .any(|w| w.eq_ignore_ascii_case(primary_stem))
        {
            push_unique("node");
        }
    }

    out
}

/// Returns `true` only when `dir` is a safe, non-system toolchain directory eligible for temporary
/// read-only (`FILE_GENERIC_READ | FILE_GENERIC_EXECUTE`) AppContainer access.
///
/// Explicitly skips Windows system directories (`C:\Windows`, `C:\Program Files*`, which already
/// grant `ALL APPLICATION PACKAGES` RX), drive/UNC roots, user profile roots, and `%TEMP%`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn is_safe_windows_readonly_toolchain_dir(
    dir: &str,
    user_profile: Option<&str>,
    host_temp: Option<&str>,
) -> bool {
    if validate_windows_acl_target(dir).is_err() {
        return false;
    }
    let norm = |s: &str| -> String {
        let stripped = s.trim().strip_prefix(r"\\?\").unwrap_or(s.trim());
        stripped
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let d = norm(dir);
    let has_prefix = |path: &str, prefix: &str| -> bool {
        path == prefix || path.starts_with(&format!("{prefix}\\"))
    };

    // Skip OS directories that already carry `ALL APPLICATION PACKAGES:(RX)` by default.
    if d.len() >= 3 && d.as_bytes()[1] == b':' {
        let after_drive = &d[2..];
        if has_prefix(after_drive, r"\windows")
            || has_prefix(after_drive, r"\program files")
            || has_prefix(after_drive, r"\program files (x86)")
        {
            return false;
        }
    }

    // Never grant ACLs on `%USERPROFILE%` root itself, its parents, or `%APPDATA%`/`%LOCALAPPDATA%` roots.
    if let Some(up) = user_profile.filter(|s| !s.trim().is_empty()) {
        let u = norm(up);
        if d == u
            || has_prefix(&u, &d)
            || d == format!(r"{u}\appdata")
            || d == format!(r"{u}\appdata\local")
            || d == format!(r"{u}\appdata\roaming")
        {
            return false;
        }
    }

    // Never grant read-only ACLs inside the host `%TEMP%` tree (protects sibling test/app temp dirs).
    if let Some(tmp) = host_temp.filter(|s| !s.trim().is_empty()) {
        let t = norm(tmp);
        if has_prefix(&d, &t) || has_prefix(&t, &d) {
            return false;
        }
    }

    true
}

/// Builds a case-insensitively sorted Windows environment entry list with `TEMP`, `TMP`, `HOME`,
/// `USERPROFILE`, `APPDATA`, and `npm_config_cache` redirected strictly into isolated
/// subdirectories under `temp_dir`, plus `npm_config_update_notifier=false`,
/// `NODE_PRESERVE_SYMLINKS=1`, and `NODE_PRESERVE_SYMLINKS_MAIN=1`.
///
/// Notes:
/// - `LOCALAPPDATA` is intentionally preserved untouched because Windows AppContainer automatically
///   synthesizes child `%TEMP%`/`%TMP%` from `%LOCALAPPDATA%\Packages\<AppContainerName>\AC\Temp`;
///   overriding `LOCALAPPDATA` causes Windows to double-nest `\Packages\<name>\AC\Temp` under the
///   overridden path.
/// - `NODE_PRESERVE_SYMLINKS=1` and `NODE_PRESERVE_SYMLINKS_MAIN=1` prevent Node.js module loading
///   (`Module._findPath` / `resolveMainPath`) from calling `fs.realpathSync` -> `lstat('C:\')`,
///   which AppContainer denies with `EPERM`, without weakening any root drive ACL.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn build_windows_environment_entries<I>(
    vars: I,
    temp_dir: &str,
) -> Result<Vec<(String, String)>, String>
where
    I: IntoIterator<Item = (String, String)>,
{
    if temp_dir.is_empty()
        || temp_dir.contains('\0')
        || temp_dir.contains('\n')
        || temp_dir.contains('\r')
    {
        return Err("Isolated AppContainer temp directory path is invalid".to_string());
    }

    let base = temp_dir.trim_end_matches(['\\', '/']);
    let home_dir = format!(r"{base}\home");
    let roaming_appdata = format!(r"{base}\appdata-roaming");
    let npm_cache = format!(r"{base}\npm-cache");

    const OVERRIDDEN_KEYS: &[&str] = &[
        "TEMP",
        "TMP",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "NPM_CONFIG_CACHE",
        "NPM_CONFIG_UPDATE_NOTIFIER",
        "NODE_PRESERVE_SYMLINKS",
        "NODE_PRESERVE_SYMLINKS_MAIN",
    ];

    let mut entries: Vec<(String, String)> = vars
        .into_iter()
        .filter(|(k, v)| {
            !k.is_empty()
                && !k.contains('=')
                && !k.contains('\0')
                && !v.contains('\0')
                && !OVERRIDDEN_KEYS.iter().any(|ov| k.eq_ignore_ascii_case(ov))
        })
        .collect();

    entries.push(("APPDATA".to_string(), roaming_appdata));
    entries.push(("HOME".to_string(), home_dir.clone()));
    entries.push(("NODE_PRESERVE_SYMLINKS".to_string(), "1".to_string()));
    entries.push(("NODE_PRESERVE_SYMLINKS_MAIN".to_string(), "1".to_string()));
    entries.push(("npm_config_cache".to_string(), npm_cache));
    entries.push((
        "npm_config_update_notifier".to_string(),
        "false".to_string(),
    ));
    entries.push(("TEMP".to_string(), temp_dir.to_string()));
    entries.push(("TMP".to_string(), temp_dir.to_string()));
    entries.push(("USERPROFILE".to_string(), home_dir));

    entries.sort_by(|a, b| {
        a.0.to_ascii_uppercase()
            .cmp(&b.0.to_ascii_uppercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    Ok(entries)
}

/// Encodes sorted Windows environment entries into a double-NUL-terminated UTF-16 block
/// suitable for `CreateProcessW(..., CREATE_UNICODE_ENVIRONMENT, ...)`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn encode_windows_env_block(entries: &[(String, String)]) -> Vec<u16> {
    if entries.is_empty() {
        return vec![0, 0];
    }
    let mut out = Vec::new();
    for (k, v) in entries {
        out.extend(k.encode_utf16());
        out.push(b'=' as u16);
        out.extend(v.encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

/// Builds the active `SandboxStatus` reported when Windows AppContainer is verified available.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_appcontainer_status() -> SandboxStatus {
    SandboxStatus {
        available: true,
        backend: SandboxBackendKind::WindowsAppContainer,
        label: "Windows AppContainer".to_string(),
        isolates_filesystem: true,
        isolates_network: true,
        detail: "Commands run inside an ephemeral Windows AppContainer SID with targeted workspace ACL confinement, Win32 Job Object limits, and zero network capabilities by default.".to_string(),
    }
}

/// Builds the fail-closed downgraded `SandboxStatus` when AppContainer cannot be initialized on
/// a Windows host, ensuring `auto` / `allowlist` policies automatically downgrade to `ask`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_restricted_job_status(reason: &str) -> SandboxStatus {
    let suffix = if reason.trim().is_empty() {
        String::new()
    } else {
        format!(" AppContainer probe detail: {}.", reason.trim())
    };
    SandboxStatus {
        available: false,
        backend: SandboxBackendKind::WindowsRestrictedJob,
        label: "Windows Job Object + Restricted Token".to_string(),
        isolates_filesystem: false,
        isolates_network: false,
        detail: format!(
            "Windows AppContainer is unavailable on this host; falling back to Job Object + Restricted Token (no filesystem/network isolation), so auto-approval is automatically downgraded to ask.{suffix}"
        ),
    }
}

/// Detects the active OS command sandbox status for the current host platform.
pub fn detect_sandbox_status() -> SandboxStatus {
    platform::detect_sandbox_status()
}

/// Executes `program` with `args` inside the platform's OS-level sandbox according to `policy`.
///
/// Never silently falls back to an unsandboxed command if the sandbox setup or spawn fails.
pub async fn execute_in_sandbox(
    policy: &SandboxPolicy,
    program: &str,
    args: &[String],
) -> Result<SandboxExecutionOutput, String> {
    if program.trim().is_empty() || program.contains('\0') {
        return Err("Command program must not be empty or contain NUL bytes".to_string());
    }
    if args.iter().any(|a| a.contains('\0')) {
        return Err("Command arguments must not contain NUL bytes".to_string());
    }
    platform::execute_in_sandbox(policy, program, args).await
}
