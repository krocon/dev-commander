//! Cross-platform OS-level sandbox isolation for autonomous AI agent commands (`run_command`).
//!
//! Enforces:
//! - Writable filesystem confinement strictly to the canonical workspace / worktree root
//!   (plus safe device nodes like `/dev/null` on Unix).
//! - Outbound/inbound network disabled by default (`allow_network = false`).
//! - Strict platform separation via `#[cfg(target_os = "...")]`:
//!   - **macOS**: `/usr/bin/sandbox-exec` Seatbelt SBPL profile (full write + network isolation).
//!   - **Linux**: `bwrap` (bubblewrap) with `--ro-bind / / --bind <ws> <ws> --unshare-net`,
//!     falling back to Landlock LSM (`landlock_create_ruleset` / `landlock_restrict_self`).
//!   - **Windows**: Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, UI limits, process cap)
//!     + Restricted Token (`CreateRestrictedToken(DISABLE_MAX_PRIVILEGE)` via `CreateProcessAsUserW`).
//!
//! Note on Windows: Because Job Object + Restricted Token alone cannot restrict arbitrary
//! user-writable paths or outbound sockets without AppContainer ACLs, [`detect_sandbox_status`]
//! honestly reports `available = false` so `auto` / `allowlist` policies automatically downgrade
//! to `ask`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// Active OS sandbox backend detected for AI agent shell command execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SandboxBackendKind {
    MacOsSeatbelt,
    LinuxBubblewrap,
    LinuxLandlock,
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
    command: String,
    running: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    sandboxed: bool,
    backend: SandboxBackendKind,
    truncated: bool,
    killed: bool,
}

impl BgJobState {
    fn append_stdout(&mut self, chunk: &str) {
        append_bounded(&mut self.stdout, chunk, &mut self.truncated);
    }

    fn append_stderr(&mut self, chunk: &str) {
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

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn kill_unix_process_group(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        // SAFETY: sending `SIGKILL` to the dedicated process group `-pid` created via
        // `Command::process_group(0)` terminates both the sandbox wrapper and all grandchildren
        // (e.g. `sh -c "sleep 30"`) so no orphaned child holds stdout/stderr pipes open.
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(clippy::too_many_arguments)]
async fn spawn_tokio_sandbox_child(
    mut cmd: tokio::process::Command,
    timeout: Duration,
    backend: SandboxBackendKind,
    sandboxed: bool,
    display_cmd: String,
    cancel_flag: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    done_notify: Arc<Notify>,
) -> Result<Arc<Mutex<BgJobState>>, String> {
    use tokio::io::AsyncReadExt;

    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("Failed to spawn background sandboxed command: {err}"))?;
    let child_pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let state = Arc::new(Mutex::new(BgJobState {
        command: display_cmd,
        running: true,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        sandboxed,
        backend,
        truncated: false,
        killed: false,
    }));

    let out_handle = stdout_pipe.map(|mut pipe| {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Ok(mut g) = st.lock() {
                    g.append_stdout(&text);
                }
            }
        })
    });

    let err_handle = stderr_pipe.map(|mut pipe| {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Ok(mut g) = st.lock() {
                    g.append_stderr(&text);
                }
            }
        })
    });

    let waiter_state = Arc::clone(&state);
    tokio::spawn(async move {
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        let (exit_code, killed) = loop {
            if cancel_flag.load(Ordering::SeqCst) {
                if let Some(pid) = child_pid {
                    kill_unix_process_group(pid);
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                break (Some(-1), true);
            }
            tokio::select! {
                biased;
                _ = cancel_notify.notified() => {
                    if cancel_flag.load(Ordering::SeqCst) {
                        if let Some(pid) = child_pid {
                            kill_unix_process_group(pid);
                        }
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        break (Some(-1), true);
                    }
                }
                _ = &mut deadline => {
                    if let Some(pid) = child_pid {
                        kill_unix_process_group(pid);
                    }
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    if let Ok(mut g) = waiter_state.lock() {
                        g.append_stderr(&format!("\n[background command timed out after {}s]", timeout.as_secs()));
                    }
                    break (Some(-1), true);
                }
                status = child.wait() => {
                    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
                    break (Some(code), false);
                }
            }
        };

        let drain_timeout = Duration::from_secs(1);
        if let Some(h) = out_handle {
            let abort_h = h.abort_handle();
            if tokio::time::timeout(drain_timeout, h).await.is_err() {
                abort_h.abort();
            }
        }
        if let Some(h) = err_handle {
            let abort_h = h.abort_handle();
            if tokio::time::timeout(drain_timeout, h).await.is_err() {
                abort_h.abort();
            }
        }
        if let Ok(mut g) = waiter_state.lock() {
            g.running = false;
            g.exit_code = exit_code;
            g.killed = killed;
        }
        done_notify.notify_waiters();
    });

    Ok(state)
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

// ---------------------------------------------------------------------------
// macOS Seatbelt (`sandbox-exec`) Implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::process::Stdio;
    use tokio::process::Command;

    const SANDBOX_EXEC_BIN: &str = "/usr/bin/sandbox-exec";

    pub fn detect_sandbox_status() -> SandboxStatus {
        if Path::new(SANDBOX_EXEC_BIN).is_file() {
            SandboxStatus {
                available: true,
                backend: SandboxBackendKind::MacOsSeatbelt,
                label: "macOS Seatbelt (sandbox-exec)".to_string(),
                isolates_filesystem: true,
                isolates_network: true,
                detail: "Writes confined strictly to the active workspace root; network access disabled by default.".to_string(),
            }
        } else {
            SandboxStatus::unavailable(
                "/usr/bin/sandbox-exec was not found; auto-approval is downgraded to ask.",
            )
        }
    }

    pub async fn execute_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        if !Path::new(SANDBOX_EXEC_BIN).is_file() {
            return Err("macOS sandbox-exec is unavailable on this host".to_string());
        }
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let profile = build_macos_seatbelt_profile(&canonical_root, policy.allow_network)?;

        let mut cmd = Command::new(SANDBOX_EXEC_BIN);
        cmd.arg("-p")
            .arg(&profile)
            .arg("--")
            .arg(program)
            .args(args)
            .current_dir(&canonical_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = tokio::time::timeout(policy.timeout, cmd.output())
            .await
            .map_err(|_| {
                format!(
                    "Sandboxed command '{program}' timed out after {}s",
                    policy.timeout.as_secs()
                )
            })?
            .map_err(|err| format!("Failed to spawn sandboxed command '{program}': {err}"))?;

        Ok(SandboxExecutionOutput {
            exit_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            sandboxed: true,
            backend: SandboxBackendKind::MacOsSeatbelt,
        })
    }

    pub async fn spawn_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
        display_cmd: String,
        cancel_flag: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
        done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        if !Path::new(SANDBOX_EXEC_BIN).is_file() {
            return Err("macOS sandbox-exec is unavailable on this host".to_string());
        }
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let profile = build_macos_seatbelt_profile(&canonical_root, policy.allow_network)?;

        let mut cmd = Command::new(SANDBOX_EXEC_BIN);
        cmd.arg("-p")
            .arg(&profile)
            .arg("--")
            .arg(program)
            .args(args)
            .current_dir(&canonical_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        spawn_tokio_sandbox_child(
            cmd,
            policy.timeout,
            SandboxBackendKind::MacOsSeatbelt,
            true,
            display_cmd,
            cancel_flag,
            cancel_notify,
            done_notify,
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// Linux Bubblewrap (`bwrap`) + Landlock LSM Implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::process::Stdio;
    use std::sync::OnceLock;
    use tokio::process::Command;

    const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1 << 0;
    const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

    // Landlock FS access rights (ABI v1)
    const LANDLOCK_ACCESS_FS_EXECUTE: u64 = 1 << 0;
    const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
    const LANDLOCK_ACCESS_FS_READ_FILE: u64 = 1 << 2;
    const LANDLOCK_ACCESS_FS_READ_DIR: u64 = 1 << 3;
    const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
    const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
    const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
    const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
    const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
    const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
    const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
    const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
    const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
    // Landlock FS access right (ABI v3): prevents truncating existing files outside workspace.
    const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14;

    // Landlock network access rights (ABI v4)
    const LANDLOCK_ACCESS_NET_BIND_TCP: u64 = 1 << 0;
    const LANDLOCK_ACCESS_NET_CONNECT_TCP: u64 = 1 << 1;

    const LANDLOCK_FS_READ_ONLY: u64 =
        LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR;
    const LANDLOCK_FS_ALL_V1: u64 = LANDLOCK_ACCESS_FS_EXECUTE
        | LANDLOCK_ACCESS_FS_WRITE_FILE
        | LANDLOCK_ACCESS_FS_READ_FILE
        | LANDLOCK_ACCESS_FS_READ_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_FILE
        | LANDLOCK_ACCESS_FS_MAKE_CHAR
        | LANDLOCK_ACCESS_FS_MAKE_DIR
        | LANDLOCK_ACCESS_FS_MAKE_REG
        | LANDLOCK_ACCESS_FS_MAKE_SOCK
        | LANDLOCK_ACCESS_FS_MAKE_FIFO
        | LANDLOCK_ACCESS_FS_MAKE_BLOCK
        | LANDLOCK_ACCESS_FS_MAKE_SYM;

    #[repr(C)]
    struct LandlockRulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
    }

    #[repr(C, packed)]
    struct LandlockPathBeneathAttr {
        allowed_access: u64,
        parent_fd: i32,
    }

    static VERIFIED_BWRAP: OnceLock<Option<PathBuf>> = OnceLock::new();

    fn find_bwrap_candidate() -> Option<PathBuf> {
        for candidate in ["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("bwrap");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn probe_bwrap_executable(candidate: &Path) -> bool {
        let true_bin = ["/bin/true", "/usr/bin/true"]
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .unwrap_or("true");
        let Ok(mut child) = std::process::Command::new(candidate)
            .args([
                "--ro-bind",
                "/",
                "/",
                "--unshare-net",
                "--die-with-parent",
                "--new-session",
                "--",
                true_bin,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    }

    fn find_verified_bwrap_binary() -> Option<PathBuf> {
        VERIFIED_BWRAP
            .get_or_init(|| {
                let candidate = find_bwrap_candidate()?;
                if probe_bwrap_executable(&candidate) {
                    Some(candidate)
                } else {
                    None
                }
            })
            .clone()
    }

    fn detect_landlock_abi_version() -> Option<i64> {
        // SAFETY: `landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)` is the
        // documented read-only kernel ABI probe; passing NULL + size 0 performs no memory deref.
        let abi = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<libc::c_void>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        };
        if abi >= 1 { Some(abi) } else { None }
    }

    pub fn detect_sandbox_status() -> SandboxStatus {
        if let Some(bwrap) = find_verified_bwrap_binary() {
            return SandboxStatus {
                available: true,
                backend: SandboxBackendKind::LinuxBubblewrap,
                label: "Linux Bubblewrap (bwrap)".to_string(),
                isolates_filesystem: true,
                isolates_network: true,
                detail: format!(
                    "Using {} with read-only root, writable workspace bind mount, and --unshare-net.",
                    bwrap.display()
                ),
            };
        }
        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            return SandboxStatus {
                available: isolates_network,
                backend: SandboxBackendKind::LinuxLandlock,
                label: format!("Linux Landlock LSM (ABI v{abi})"),
                isolates_filesystem: true,
                isolates_network,
                detail: if isolates_network {
                    "Landlock ABI v4+ enforces workspace write confinement and TCP network denial."
                        .to_string()
                } else {
                    format!(
                        "Landlock ABI v{abi} enforces filesystem write confinement but lacks network isolation; install bubblewrap (bwrap) with user namespaces enabled for full isolation. Auto-approval is downgraded to ask."
                    )
                },
            };
        }
        SandboxStatus::unavailable(
            "Neither usable bubblewrap (bwrap) nor Linux Landlock LSM is available; auto-approval is automatically downgraded to ask.",
        )
    }

    /// Pre-allocated Landlock plan built in the parent process BEFORE `fork()`, so the
    /// `pre_exec` child hook performs zero heap allocations and remains async-signal-safe.
    struct PreparedLandlockPlan {
        attr: LandlockRulesetAttr,
        attr_size: usize,
        rules: Vec<(CString, u64, bool)>,
    }

    fn prepare_landlock_plan(
        canonical_root: &Path,
        allow_network: bool,
        abi: i64,
    ) -> Result<PreparedLandlockPlan, String> {
        let handled_fs = if abi >= 3 {
            LANDLOCK_FS_ALL_V1 | LANDLOCK_ACCESS_FS_TRUNCATE
        } else {
            LANDLOCK_FS_ALL_V1
        };
        let attr = LandlockRulesetAttr {
            handled_access_fs: handled_fs,
            handled_access_net: if !allow_network && abi >= 4 {
                LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP
            } else {
                0
            },
        };
        let attr_size = if abi >= 4 {
            std::mem::size_of::<LandlockRulesetAttr>()
        } else {
            std::mem::size_of::<u64>()
        };

        let root_c = CString::new("/")
            .map_err(|_| "Landlock root path contains interior NUL".to_string())?;
        let ws_c = CString::new(canonical_root.as_os_str().as_bytes())
            .map_err(|_| "Landlock workspace path contains interior NUL".to_string())?;
        let mut rules = vec![
            (root_c, LANDLOCK_FS_READ_ONLY, true),
            (ws_c, handled_fs, true),
        ];

        if Path::new("/dev/null").exists() {
            let dev_null_access = LANDLOCK_ACCESS_FS_READ_FILE
                | LANDLOCK_ACCESS_FS_WRITE_FILE
                | if abi >= 3 {
                    LANDLOCK_ACCESS_FS_TRUNCATE
                } else {
                    0
                };
            if let Ok(dev_null_c) = CString::new("/dev/null") {
                rules.push((dev_null_c, dev_null_access, false));
            }
        }

        Ok(PreparedLandlockPlan {
            attr,
            attr_size,
            rules,
        })
    }

    /// Async-signal-safe Landlock application invoked inside `CommandExt::pre_exec`.
    /// Performs zero heap allocations and calls only direct syscalls (`open`, `close`,
    /// `prctl`, `landlock_*`) on pre-allocated `CString` paths.
    fn apply_landlock_plan_in_child(plan: &PreparedLandlockPlan) -> std::io::Result<()> {
        // SAFETY: `plan.attr` is initialized and valid for `plan.attr_size` bytes.
        let raw_fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                (&plan.attr as *const LandlockRulesetAttr).cast::<libc::c_void>(),
                plan.attr_size,
                0u32,
            )
        };
        if raw_fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let ruleset_fd = raw_fd as i32;

        let result = (|| -> std::io::Result<()> {
            for (c_path, allowed_access, required) in &plan.rules {
                // SAFETY: `c_path` was pre-allocated before `fork()` and is NUL-terminated.
                let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
                if fd < 0 {
                    if *required {
                        return Err(std::io::Error::last_os_error());
                    }
                    continue;
                }
                let rule = LandlockPathBeneathAttr {
                    allowed_access: *allowed_access,
                    parent_fd: fd,
                };
                // SAFETY: `ruleset_fd` and `rule.parent_fd` are open FDs; `rule` is valid.
                let rc = unsafe {
                    libc::syscall(
                        libc::SYS_landlock_add_rule,
                        ruleset_fd,
                        LANDLOCK_RULE_PATH_BENEATH,
                        (&rule as *const LandlockPathBeneathAttr).cast::<libc::c_void>(),
                        0u32,
                    )
                };
                // SAFETY: `fd` was opened above and is owned exclusively by this loop iteration.
                unsafe {
                    libc::close(fd);
                }
                if rc < 0 && *required {
                    return Err(std::io::Error::last_os_error());
                }
            }
            // SAFETY: PR_SET_NO_NEW_PRIVS is required prior to `landlock_restrict_self`.
            if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: `ruleset_fd` is a valid Landlock ruleset descriptor.
            if unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset_fd, 0u32) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        })();

        // SAFETY: `ruleset_fd` was returned by `landlock_create_ruleset` and is closed once.
        unsafe {
            libc::close(ruleset_fd);
        }
        result
    }

    pub async fn execute_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;

        if let Some(bwrap) = find_verified_bwrap_binary() {
            let mut cmd = Command::new(&bwrap);
            cmd.arg("--ro-bind")
                .arg("/")
                .arg("/")
                .arg("--dev")
                .arg("/dev")
                .arg("--proc")
                .arg("/proc")
                .arg("--bind")
                .arg(&canonical_root)
                .arg(&canonical_root)
                .arg("--chdir")
                .arg(&canonical_root)
                .arg("--die-with-parent")
                .arg("--new-session");
            if !policy.allow_network {
                cmd.arg("--unshare-net");
            }
            cmd.arg("--")
                .arg(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let output = tokio::time::timeout(policy.timeout, cmd.output())
                .await
                .map_err(|_| {
                    format!(
                        "Sandboxed command '{program}' timed out after {}s",
                        policy.timeout.as_secs()
                    )
                })?
                .map_err(|err| format!("Failed to spawn bwrap sandbox for '{program}': {err}"))?;

            return Ok(SandboxExecutionOutput {
                exit_code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                sandboxed: true,
                backend: SandboxBackendKind::LinuxBubblewrap,
            });
        }

        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            if !policy.allow_network && !isolates_network {
                return Err(format!(
                    "Linux Landlock ABI v{abi} lacks TCP network isolation (requires ABI v4+ or bubblewrap); refusing to claim full sandbox isolation"
                ));
            }
            let landlock_plan = prepare_landlock_plan(&canonical_root, policy.allow_network, abi)?;
            let mut std_cmd = std::process::Command::new(program);
            std_cmd
                .args(args)
                .current_dir(&canonical_root)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            use std::os::unix::process::CommandExt;
            // SAFETY: `landlock_plan` pre-allocates all `CString` paths in the parent before
            // `fork()`; `apply_landlock_plan_in_child` performs zero heap allocations and calls
            // only async-signal-safe syscalls (`open`, `close`, `prctl`, `landlock_*`).
            unsafe {
                std_cmd.pre_exec(move || apply_landlock_plan_in_child(&landlock_plan));
            }

            let mut cmd = Command::from(std_cmd);
            cmd.kill_on_drop(true);
            let output = tokio::time::timeout(policy.timeout, cmd.output())
                .await
                .map_err(|_| {
                    format!(
                        "Landlock-sandboxed command '{program}' timed out after {}s",
                        policy.timeout.as_secs()
                    )
                })?
                .map_err(|err| {
                    format!("Failed to spawn Landlock-sandboxed command '{program}': {err}")
                })?;

            return Ok(SandboxExecutionOutput {
                exit_code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                sandboxed: true,
                backend: SandboxBackendKind::LinuxLandlock,
            });
        }

        Err("No Linux OS sandbox (bwrap or Landlock) is available on this host".to_string())
    }

    pub async fn spawn_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
        display_cmd: String,
        cancel_flag: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
        done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;

        if let Some(bwrap) = find_verified_bwrap_binary() {
            let mut cmd = Command::new(&bwrap);
            cmd.arg("--ro-bind")
                .arg("/")
                .arg("/")
                .arg("--dev")
                .arg("/dev")
                .arg("--proc")
                .arg("/proc")
                .arg("--bind")
                .arg(&canonical_root)
                .arg(&canonical_root)
                .arg("--chdir")
                .arg(&canonical_root)
                .arg("--die-with-parent")
                .arg("--new-session");
            if !policy.allow_network {
                cmd.arg("--unshare-net");
            }
            cmd.arg("--")
                .arg(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            return spawn_tokio_sandbox_child(
                cmd,
                policy.timeout,
                SandboxBackendKind::LinuxBubblewrap,
                true,
                display_cmd,
                cancel_flag,
                cancel_notify,
                done_notify,
            )
            .await;
        }

        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            if !policy.allow_network && !isolates_network {
                return Err(format!(
                    "Linux Landlock ABI v{abi} lacks TCP network isolation (requires ABI v4+ or bubblewrap); refusing to claim full sandbox isolation"
                ));
            }
            let landlock_plan = prepare_landlock_plan(&canonical_root, policy.allow_network, abi)?;
            let mut std_cmd = std::process::Command::new(program);
            std_cmd
                .args(args)
                .current_dir(&canonical_root)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            use std::os::unix::process::CommandExt;
            // SAFETY: `landlock_plan` pre-allocates all `CString` paths in the parent before
            // `fork()`; `apply_landlock_plan_in_child` performs zero heap allocations and calls
            // only async-signal-safe syscalls (`open`, `close`, `prctl`, `landlock_*`).
            unsafe {
                std_cmd.pre_exec(move || apply_landlock_plan_in_child(&landlock_plan));
            }
            let mut cmd = Command::from(std_cmd);
            cmd.kill_on_drop(true);

            return spawn_tokio_sandbox_child(
                cmd,
                policy.timeout,
                SandboxBackendKind::LinuxLandlock,
                true,
                display_cmd,
                cancel_flag,
                cancel_notify,
                done_notify,
            )
            .await;
        }

        Err("No Linux OS sandbox (bwrap or Landlock) is available on this host".to_string())
    }
}

// ---------------------------------------------------------------------------
// Windows Job Object + Restricted Token Implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::OsStr;
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::{
        CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, SECURITY_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY,
        TOKEN_DUPLICATE, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_UI_RESTRICTIONS,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::SystemServices::JOB_OBJECT_UILIMIT_ALL;
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessAsUserW, GetCurrentProcess,
        GetExitCodeProcess, OpenProcessToken, PROCESS_INFORMATION, ResumeThread,
        STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
    };

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an exclusively owned valid Win32 handle.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide_null(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn quote_windows_arg(arg: &str) -> String {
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

    pub fn detect_sandbox_status() -> SandboxStatus {
        SandboxStatus {
            available: false,
            backend: SandboxBackendKind::WindowsRestrictedJob,
            label: "Windows Job Object + Restricted Token".to_string(),
            isolates_filesystem: false,
            isolates_network: false,
            detail: "Process runs under a Windows Job Object (kill-on-close, UI limits) and Restricted Token (DISABLE_MAX_PRIVILEGE), but full filesystem/network confinement requires AppContainer; auto-approval is automatically downgraded to ask.".to_string(),
        }
    }

    fn run_in_restricted_job_blocking(
        canonical_root: &Path,
        program: &str,
        args: &[String],
        timeout: Duration,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<SandboxExecutionOutput, String> {
        // 1. Open current process token and derive a restricted token dropping all privileges.
        let mut proc_token: HANDLE = std::ptr::null_mut();
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `proc_token` receives the opened handle.
        let opened = unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY,
                &mut proc_token,
            )
        };
        if opened == 0 {
            return Err(format!(
                "OpenProcessToken failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let proc_token = OwnedHandle(proc_token);

        let mut restricted_token: HANDLE = std::ptr::null_mut();
        // SAFETY: `proc_token.0` is valid and all optional SID/privilege slices are null with 0 count.
        let restricted = unsafe {
            CreateRestrictedToken(
                proc_token.0,
                DISABLE_MAX_PRIVILEGE,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                &mut restricted_token,
            )
        };
        if restricted == 0 {
            return Err(format!(
                "CreateRestrictedToken failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let restricted_token = OwnedHandle(restricted_token);

        // 2. Create Job Object with kill-on-close, active-process cap, and UI restrictions.
        // SAFETY: Passing NULL creates an anonymous Job Object owned by this process.
        let job_raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job_raw.is_null() {
            return Err(format!(
                "CreateJobObjectW failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let job = OwnedHandle(job_raw);

        // SAFETY: Zeroing a C POD struct is valid in Win32.
        let mut ext_limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        ext_limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        ext_limits.BasicLimitInformation.ActiveProcessLimit = 32;
        // SAFETY: `job.0` is valid and `ext_limits` matches `JobObjectExtendedLimitInformation`.
        if unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&ext_limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err(format!(
                "SetInformationJobObject(ExtendedLimit) failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let ui_limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_ALL,
        };
        // SAFETY: `job.0` is valid and `ui_limits` matches `JobObjectBasicUIRestrictions`.
        let _ = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectBasicUIRestrictions,
                (&ui_limits as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
            )
        };

        // 3. Create inheritable stdout / stderr pipes.
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        let mut stdout_read: HANDLE = std::ptr::null_mut();
        let mut stdout_write: HANDLE = std::ptr::null_mut();
        let mut stderr_read: HANDLE = std::ptr::null_mut();
        let mut stderr_write: HANDLE = std::ptr::null_mut();

        // SAFETY: Valid pointers for pipe creation.
        if unsafe { CreatePipe(&mut stdout_read, &mut stdout_write, &sa, 0) } == 0 {
            return Err(format!(
                "CreatePipe(stdout) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let stdout_read = OwnedHandle(stdout_read);
        let stdout_write = OwnedHandle(stdout_write);

        // SAFETY: Valid pointers for pipe creation.
        if unsafe { CreatePipe(&mut stderr_read, &mut stderr_write, &sa, 0) } == 0 {
            return Err(format!(
                "CreatePipe(stderr) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let stderr_read = OwnedHandle(stderr_read);
        let stderr_write = OwnedHandle(stderr_write);

        // Ensure read ends are not inherited by the child.
        // SAFETY: Valid pipe handles.
        unsafe {
            SetHandleInformation(stdout_read.0, HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(stderr_read.0, HANDLE_FLAG_INHERIT, 0);
        }

        // 4. Spawn suspended process under the restricted token.
        let mut cmdline_str = quote_windows_arg(program);
        for arg in args {
            cmdline_str.push(' ');
            cmdline_str.push_str(&quote_windows_arg(arg));
        }
        let mut cmdline_wide = to_wide_null(OsStr::new(&cmdline_str));
        let cwd_wide = to_wide_null(canonical_root.as_os_str());

        // SAFETY: Zeroing C POD `STARTUPINFOW` and `PROCESS_INFORMATION` is valid in Win32.
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        startup.dwFlags = STARTF_USESTDHANDLES;
        startup.hStdInput = INVALID_HANDLE_VALUE;
        startup.hStdOutput = stdout_write.0;
        startup.hStdError = stderr_write.0;

        let mut proc_info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

        // SAFETY: All wide strings and handles are valid for the duration of the call.
        let created = unsafe {
            CreateProcessAsUserW(
                restricted_token.0,
                std::ptr::null(),
                cmdline_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_SUSPENDED | CREATE_NO_WINDOW,
                std::ptr::null(),
                cwd_wide.as_ptr(),
                &startup,
                &mut proc_info,
            )
        };
        // Close parent's write ends immediately so EOF is observed on the read pipes.
        drop(stdout_write);
        drop(stderr_write);

        if created == 0 {
            return Err(format!(
                "CreateProcessAsUserW failed for '{program}': {}",
                std::io::Error::last_os_error()
            ));
        }
        let child_proc = OwnedHandle(proc_info.hProcess);
        let child_thread = OwnedHandle(proc_info.hThread);

        // 5. Assign suspended process to Job Object before resuming its primary thread.
        // SAFETY: Both `job.0` and `child_proc.0` are valid handles.
        if unsafe { AssignProcessToJobObject(job.0, child_proc.0) } == 0 {
            // SAFETY: Terminate process if job assignment fails.
            unsafe {
                TerminateJobObject(job.0, 1);
            }
            return Err(format!(
                "AssignProcessToJobObject failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        // SAFETY: `child_thread.0` is suspended and ready to resume after job assignment.
        unsafe {
            ResumeThread(child_thread.0);
        }

        // Drain stdout & stderr concurrently in helper threads so pipes cannot deadlock.
        let stdout_handle = stdout_read.0;
        std::mem::forget(stdout_read);
        let stderr_handle = stderr_read.0;
        std::mem::forget(stderr_read);

        // SAFETY: Ownership of both pipe read handles transfers exclusively into `std::fs::File`
        // (which is `Send` and closes the underlying handle on drop).
        let mut stdout_file = unsafe { std::fs::File::from_raw_handle(stdout_handle.cast()) };
        let mut stderr_file = unsafe { std::fs::File::from_raw_handle(stderr_handle.cast()) };

        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout_file.read_to_end(&mut buf);
            buf
        });
        let err_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr_file.read_to_end(&mut buf);
            buf
        });

        let deadline = std::time::Instant::now() + timeout;
        loop {
            if cancel_flag.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                // SAFETY: Terminate entire job tree on explicit cancellation.
                unsafe {
                    TerminateJobObject(job.0, 1);
                }
                return Err(format!(
                    "Windows restricted-job command '{program}' cancelled"
                ));
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                // SAFETY: Terminate entire job tree on timeout.
                unsafe {
                    TerminateJobObject(job.0, 1);
                }
                return Err(format!(
                    "Windows restricted-job command '{program}' timed out after {}s",
                    timeout.as_secs()
                ));
            }
            let slice_ms = u32::try_from((deadline - now).as_millis().min(100)).unwrap_or(100);
            // SAFETY: `child_proc.0` is valid.
            let wait_rc = unsafe { WaitForSingleObject(child_proc.0, slice_ms) };
            if wait_rc == WAIT_OBJECT_0 {
                break;
            }
        }

        let mut exit_code: u32 = 1;
        // SAFETY: `child_proc.0` has exited.
        unsafe {
            GetExitCodeProcess(child_proc.0, &mut exit_code);
        }

        let stdout_bytes = out_thread.join().unwrap_or_default();
        let stderr_bytes = err_thread.join().unwrap_or_default();

        // Windows Job Object + Restricted Token without AppContainer ACLs does not isolate
        // filesystem writes or network access; honestly report `sandboxed: false` to stay
        // consistent with `detect_sandbox_status()` (`available: false`).
        Ok(SandboxExecutionOutput {
            exit_code: exit_code as i32,
            stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
            sandboxed: false,
            backend: SandboxBackendKind::WindowsRestrictedJob,
        })
    }

    pub async fn execute_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let prog = program.to_string();
        let owned_args = args.to_vec();
        let timeout = policy.timeout;
        tokio::task::spawn_blocking(move || {
            run_in_restricted_job_blocking(&canonical_root, &prog, &owned_args, timeout, None)
        })
        .await
        .map_err(|err| format!("Windows sandbox worker join error: {err}"))?
    }

    pub async fn spawn_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
        display_cmd: String,
        cancel_flag: Arc<AtomicBool>,
        _cancel_notify: Arc<Notify>,
        done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        let canonical_root = std::fs::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let state = Arc::new(Mutex::new(BgJobState {
            command: display_cmd,
            running: true,
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            sandboxed: false,
            backend: SandboxBackendKind::WindowsRestrictedJob,
            truncated: false,
            killed: false,
        }));
        let state_bg = Arc::clone(&state);
        let prog = program.to_string();
        let owned_args = args.to_vec();
        let timeout = policy.timeout;

        tokio::task::spawn_blocking(move || {
            let outcome = run_in_restricted_job_blocking(
                &canonical_root,
                &prog,
                &owned_args,
                timeout,
                Some(&cancel_flag),
            );
            if let Ok(mut g) = state_bg.lock() {
                match outcome {
                    Ok(out) => {
                        g.append_stdout(&out.stdout);
                        g.append_stderr(&out.stderr);
                        g.exit_code = Some(out.exit_code);
                        g.killed = cancel_flag.load(Ordering::SeqCst);
                    }
                    Err(err_msg) => {
                        g.append_stderr(&err_msg);
                        g.exit_code = Some(-1);
                        g.killed = true;
                    }
                }
                g.running = false;
            }
            done_notify.notify_waiters();
        });

        Ok(state)
    }
}

// ---------------------------------------------------------------------------
// Fallback for other targets
// ---------------------------------------------------------------------------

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
mod tests {
    use super::*;

    #[test]
    fn sbpl_escaping_rejects_control_characters_and_escapes_quotes() {
        assert!(escape_sbpl_string("").is_err());
        assert!(escape_sbpl_string("/tmp/bad\n(allow default)").is_err());
        assert!(escape_sbpl_string("/tmp/bad\rpath").is_err());
        assert!(escape_sbpl_string("/tmp/bad\0path").is_err());

        let escaped = escape_sbpl_string(r#"/tmp/dir "quoted"\sub"#).expect("valid escape");
        assert_eq!(escaped, r#"/tmp/dir \"quoted\"\\sub"#);
    }

    #[test]
    fn sbpl_profile_denies_network_by_default_and_confines_writes() {
        let profile =
            build_macos_seatbelt_profile(Path::new("/tmp/workspace"), false).expect("sbpl");
        assert!(profile.contains("(deny default)"));
        assert!(profile.contains("(subpath \"/tmp/workspace\")"));
        assert!(profile.contains("(deny network*)"));
        assert!(!profile.contains("(allow network*)"));
        assert!(!profile.contains("(allow mach-lookup)\n"));
        assert!(profile.contains("com.apple.system.logger"));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_seatbelt_allows_workspace_write_and_blocks_outside_write_and_network() {
        let status = detect_sandbox_status();
        assert!(status.available, "macOS sandbox-exec must be available");
        assert_eq!(status.backend, SandboxBackendKind::MacOsSeatbelt);
        assert!(status.isolates_filesystem);
        assert!(status.isolates_network);

        let ws = tempfile::TempDir::new().expect("workspace tempdir");
        let outside = tempfile::TempDir::new().expect("outside tempdir");
        let inside_file = ws.path().join("inside.txt");
        let outside_file = outside.path().join("escape.txt");

        let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(10));

        // 1. Writing inside the canonical workspace root MUST succeed.
        let inside_res = execute_in_sandbox(
            &policy,
            "/bin/sh",
            &[
                "-c".to_string(),
                format!("echo ok > '{}'", inside_file.display()),
            ],
        )
        .await
        .expect("inside write invocation");
        assert_eq!(
            inside_res.exit_code, 0,
            "inside write failed: stderr={}",
            inside_res.stderr
        );
        assert!(inside_res.sandboxed);
        assert_eq!(
            std::fs::read_to_string(&inside_file)
                .expect("read inside")
                .trim(),
            "ok"
        );

        // 2. Writing outside the workspace root MUST be blocked by macOS Seatbelt.
        let outside_res = execute_in_sandbox(
            &policy,
            "/bin/sh",
            &[
                "-c".to_string(),
                format!("echo pwned > '{}'", outside_file.display()),
            ],
        )
        .await
        .expect("outside write invocation");
        assert_ne!(
            outside_res.exit_code, 0,
            "write outside workspace must fail under Seatbelt"
        );
        assert!(
            !outside_file.exists(),
            "outside file must not be created under Seatbelt"
        );

        // 3. Outbound TCP network connection MUST be blocked when allow_network == false.
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
        let port = listener.local_addr().expect("listener addr").port();
        let net_res = execute_in_sandbox(
            &policy,
            "/usr/bin/python3",
            &[
                "-c".to_string(),
                format!("import socket; s = socket.create_connection(('127.0.0.1', {port}), 2)"),
            ],
        )
        .await
        .expect("network test invocation");
        assert_ne!(
            net_res.exit_code, 0,
            "network connect must be blocked by Seatbelt (stdout={}, stderr={})",
            net_res.stdout, net_res.stderr
        );
        drop(listener);

        // 4. Tightened mach-lookup still runs core dev tools cleanly while blocking clipboard/Keychain IPC.
        let git_res = execute_in_sandbox(&policy, "/usr/bin/git", &["--version".to_string()])
            .await
            .expect("git version inside seatbelt");
        assert_eq!(
            git_res.exit_code, 0,
            "git --version stderr={}",
            git_res.stderr
        );

        let pb_res = execute_in_sandbox(&policy, "/usr/bin/pbcopy", &[])
            .await
            .expect("pbcopy probe inside seatbelt");
        assert_ne!(
            pb_res.exit_code, 0,
            "pbcopy mach-lookup must be blocked by narrowed Seatbelt profile"
        );
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn linux_sandbox_enforces_workspace_confinement_or_downgrades_to_ask() {
        let status = detect_sandbox_status();
        let ws = tempfile::TempDir::new().expect("workspace tempdir");
        let outside = tempfile::TempDir::new().expect("outside tempdir");
        let inside_file = ws.path().join("inside.txt");
        let outside_file = outside.path().join("escape.txt");
        let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(10));

        if !status.available {
            // Honest reporting: without bwrap or Landlock ABI v4+, auto policy MUST downgrade to ask.
            assert!(!status.isolates_network || !status.isolates_filesystem);
            return;
        }

        let inside_res = execute_in_sandbox(
            &policy,
            "/bin/sh",
            &[
                "-c".to_string(),
                format!("echo ok > '{}'", inside_file.display()),
            ],
        )
        .await
        .expect("inside write under linux sandbox");
        assert_eq!(inside_res.exit_code, 0, "stderr={}", inside_res.stderr);
        assert!(inside_res.sandboxed);
        assert_eq!(
            std::fs::read_to_string(&inside_file)
                .expect("read inside")
                .trim(),
            "ok"
        );

        let outside_res = execute_in_sandbox(
            &policy,
            "/bin/sh",
            &[
                "-c".to_string(),
                format!("echo pwn > '{}'", outside_file.display()),
            ],
        )
        .await
        .expect("outside write under linux sandbox");
        assert_ne!(outside_res.exit_code, 0);
        assert!(!outside_file.exists());
    }

    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn windows_sandbox_executes_under_job_and_restricted_token_and_reports_honest_downgrade()
    {
        let status = detect_sandbox_status();
        assert_eq!(status.backend, SandboxBackendKind::WindowsRestrictedJob);
        assert!(
            !status.available,
            "Windows Job Object + Restricted Token without AppContainer ACLs must report available=false so auto downgrades to ask"
        );

        let ws = tempfile::TempDir::new().expect("workspace tempdir");
        let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(10));
        let res = execute_in_sandbox(
            &policy,
            "cmd.exe",
            &["/C".to_string(), "echo".to_string(), "ok".to_string()],
        )
        .await
        .expect("windows restricted token execution");
        assert_eq!(res.exit_code, 0, "stderr={}", res.stderr);
        assert!(res.stdout.contains("ok"));
        assert!(!res.sandboxed);
    }
}
