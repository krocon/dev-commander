//! Cross-platform ACP agent subprocess management with process-group teardown
//! and bounded stderr ring-buffer logging.

use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const MAX_STDERR_LINES: usize = 200;
const MAX_STDERR_LINE_BYTES: usize = 4096;
const TERMINATE_GRACE_PERIOD: Duration = Duration::from_millis(1200);

/// Bounded ring-buffer capturing agent `stderr` lines for diagnostics and crash reports.
#[derive(Debug, Default)]
pub struct StderrRingBuffer {
    lines: Mutex<VecDeque<String>>,
}

impl StderrRingBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, raw_line: String) -> String {
        let truncated = truncate_utf8_bytes(&raw_line, MAX_STDERR_LINE_BYTES);
        let mut guard = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_STDERR_LINES {
            guard.pop_front();
        }
        guard.push_back(truncated.clone());
        truncated
    }

    pub fn snapshot(&self) -> Vec<String> {
        let guard = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().cloned().collect()
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}... [truncated]", &s[..end])
}

/// Handle to a spawned ACP subprocess whose process group is guaranteed to be
/// terminated cleanly on [`shutdown`](Self::shutdown) or [`Drop`].
pub struct AcpChildProcess {
    child: Mutex<Option<Child>>,
    pid: Option<u32>,
    stderr_buffer: Arc<StderrRingBuffer>,
    stderr_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl AcpChildProcess {
    /// Spawns an ACP agent executable with piped stdio, explicit working directory,
    /// isolated Unix process group (`process_group(0)`), and Windows `CREATE_NO_WINDOW`.
    pub fn spawn<F>(
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: &Path,
        on_stderr: F,
    ) -> DcResult<(Self, ChildStdin, ChildStdout)>
    where
        F: Fn(String) + Send + Sync + 'static,
    {
        if command.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "ACP agent command must not be empty",
            ));
        }

        let mut cmd = Command::new(command);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for (k, v) in env {
            cmd.env(k, v);
        }

        configure_platform_command(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to launch ACP agent `{command}`: {err}"),
            )
        })?;

        let pid = child.id();
        let stdin = child.stdin.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "ACP agent stdin pipe unavailable")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "ACP agent stdout pipe unavailable")
        })?;
        let stderr = child.stderr.take();

        let stderr_buffer = Arc::new(StderrRingBuffer::new());
        let stderr_task = stderr.map(|pipe| {
            let buf = Arc::clone(&stderr_buffer);
            tokio::spawn(async move {
                let mut reader = BufReader::new(pipe);
                let mut raw = Vec::new();
                loop {
                    raw.clear();
                    match reader.read_until(b'\n', &mut raw).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            while matches!(raw.last(), Some(b'\n' | b'\r')) {
                                raw.pop();
                            }
                            let line = String::from_utf8_lossy(&raw).into_owned();
                            let stored = buf.push(line);
                            on_stderr(stored);
                        }
                    }
                }
            })
        });

        Ok((
            Self {
                child: Mutex::new(Some(child)),
                pid,
                stderr_buffer,
                stderr_task: Mutex::new(stderr_task),
            },
            stdin,
            stdout,
        ))
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_buffer.snapshot()
    }

    /// Non-blocking check whether the child has already exited, returning its exit code if known.
    pub fn try_exit_code(&self) -> Option<Option<i32>> {
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let child = guard.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            _ => None,
        }
    }

    /// Gracefully terminates the child process and its entire process group/tree.
    pub async fn shutdown(&self) {
        let child_opt = {
            let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };

        if let Some(mut child) = child_opt {
            if let Ok(Some(_)) = child.try_wait() {
                // Already exited cleanly.
            } else {
                if let Some(pid) = self.pid {
                    signal_process_group_graceful(pid);
                }
                let exited = tokio::time::timeout(TERMINATE_GRACE_PERIOD, child.wait()).await;
                if exited.is_err() {
                    if let Some(pid) = self.pid {
                        signal_process_group_force_kill(pid);
                    }
                    let _ = child.kill().await;
                    let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
                }
            }
        } else if let Some(pid) = self.pid {
            signal_process_group_force_kill(pid);
        }

        let handle = {
            let mut guard = self.stderr_task.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(h) = handle {
            let _ = tokio::time::timeout(Duration::from_millis(300), h).await;
        }
    }

    /// Synchronously force-terminates the child process group and aborts stderr collection.
    pub fn kill_sync(&self) {
        let child_opt = {
            let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(mut child) = child_opt {
            let already_exited = matches!(child.try_wait(), Ok(Some(_)));
            if !already_exited {
                if let Some(pid) = self.pid {
                    signal_process_group_force_kill(pid);
                }
                let _ = child.start_kill();
            }
        }
        if let Some(handle) = self
            .stderr_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
    }
}

impl Drop for AcpChildProcess {
    fn drop(&mut self) {
        self.kill_sync();
    }
}

#[cfg(unix)]
fn configure_platform_command(cmd: &mut Command) {
    // Isolate the spawned agent (and any npx/uvx wrapper descendants) in its own
    // process group so `killpg` terminates the entire tree without leaking orphans.
    cmd.process_group(0);
}

#[cfg(windows)]
fn configure_platform_command(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(unix)]
fn signal_process_group_graceful(pid: u32) {
    if pid == 0 {
        return;
    }
    let pgid = -(pid as libc::pid_t);
    // SAFETY: `pid` is the OS PID of the child process created with `process_group(0)`,
    // making it the leader of its own isolated process group. Sending SIGTERM to `-pid`
    // targets only that group.
    unsafe {
        let _ = libc::kill(pgid, libc::SIGTERM);
    }
}

#[cfg(unix)]
fn signal_process_group_force_kill(pid: u32) {
    if pid == 0 {
        return;
    }
    let pgid = -(pid as libc::pid_t);
    // SAFETY: Same isolated process group invariant as `signal_process_group_graceful`.
    unsafe {
        let _ = libc::kill(pgid, libc::SIGKILL);
    }
}

#[cfg(windows)]
fn signal_process_group_graceful(pid: u32) {
    signal_process_group_force_kill(pid);
}

#[cfg(windows)]
fn signal_process_group_force_kill(pid: u32) {
    if pid == 0 {
        return;
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
