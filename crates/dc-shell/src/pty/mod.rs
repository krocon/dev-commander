//! Cross-platform PTY session lifecycle manager (`crates/dc-shell`).
//!
//! Uses `portable-pty` with strict `#[cfg(unix)]` / `#[cfg(windows)]` separation,
//! safe UTF-8 boundary handling, bounded output chunking, and zombie-free process
//! cleanup enforced in both `close_session()` and `Drop`.

#[cfg(any(windows, test))]
mod conpty;
mod io;
#[cfg(test)]
mod tests;

use crate::ansi::{AnsiSpan, DetectedLink};
use crate::profiles::resolve_spawn_command;
#[cfg(windows)]
use conpty::terminate_session_process;
use dc_core::{DcError, DcErrorCode, DcResult};
#[cfg(unix)]
use io::terminate_session_process;
use io::{
    cleanup_untracked_child, normalize_dimension, resolve_working_directory, run_pty_reader_loop,
    signal_process_group_force_kill,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const DEFAULT_COLS: u16 = 120;
const DEFAULT_ROWS: u16 = 32;
const MAX_DIMENSION: u16 = 500;
const READ_CHUNK_BYTES: usize = 4096;

fn default_cols() -> u16 {
    DEFAULT_COLS
}

fn default_rows() -> u16 {
    DEFAULT_ROWS
}

/// Control signal sent to a running shell session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShellSignal {
    Interrupt,
    Terminate,
}

/// Request payload for spawning a new PTY shell or AI CLI session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SpawnShellRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cwd: Option<String>,
    #[serde(default = "default_cols")]
    pub cols: u16,
    #[serde(default = "default_rows")]
    pub rows: u16,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub env_remove: Option<Vec<String>>,
}

impl Default for SpawnShellRequest {
    fn default() -> Self {
        Self {
            profile_id: None,
            command: None,
            args: Vec::new(),
            cwd: None,
            cols: DEFAULT_COLS,
            rows: DEFAULT_ROWS,
            env: BTreeMap::new(),
            env_remove: None,
        }
    }
}

/// Metadata for an active PTY session returned by `spawn_session`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ShellSessionInfo {
    pub session_id: String,
    pub profile_id: String,
    pub command: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pid: Option<u32>,
}

/// Bounded, parsed output chunk emitted by a PTY reader thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ShellOutputChunk {
    pub session_id: String,
    pub seq: u64,
    pub raw: String,
    pub spans: Vec<AnsiSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detected_cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detected_title: Option<String>,
    #[serde(default)]
    pub links: Vec<DetectedLink>,
    pub exited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub exit_code: Option<i32>,
}

struct PtySession {
    info: ShellSessionInfo,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    child_pid: Option<u32>,
    exit_code: Mutex<Option<i32>>,
    closed: AtomicBool,
    reader_thread: Mutex<Option<JoinHandle<()>>>,
}

impl PtySession {
    fn reap_child_exit_code(&self, force_kill: bool) -> Option<i32> {
        let mut child_guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut child) = child_guard.take() else {
            return *self.exit_code.lock().unwrap_or_else(|e| e.into_inner());
        };
        drop(child_guard);

        let status = match child.try_wait() {
            Ok(Some(done)) => Some(done),
            Ok(None) => {
                if force_kill {
                    if let Some(pid) = self.child_pid {
                        signal_process_group_force_kill(pid);
                    }
                    let _ = child.kill();
                }
                child.wait().ok()
            }
            Err(_) => {
                if force_kill {
                    if let Some(pid) = self.child_pid {
                        signal_process_group_force_kill(pid);
                    }
                    let _ = child.kill();
                }
                child.wait().ok()
            }
        };

        let code = status.map(|s| s.exit_code() as i32);
        let mut exit_guard = self.exit_code.lock().unwrap_or_else(|e| e.into_inner());
        if exit_guard.is_none() {
            *exit_guard = code;
        }
        *exit_guard
    }

    fn shutdown(&self) -> Option<i32> {
        self.closed.store(true, Ordering::SeqCst);

        // Drop writer first so no further writes race with teardown.
        {
            let mut writer_guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writer_guard.take();
        }

        // Kill and reap child BEFORE joining reader_thread so slave FD closes and
        // unblocks any pending read() on the master PTY immediately.
        let code = self.reap_child_exit_code(true);

        {
            let mut master_guard = self.master.lock().unwrap_or_else(|e| e.into_inner());
            let _ = master_guard.take();
        }

        let handle = {
            let mut thread_guard = self.reader_thread.lock().unwrap_or_else(|e| e.into_inner());
            thread_guard.take()
        };
        if let Some(join_handle) = handle
            && join_handle.thread().id() != thread::current().id()
        {
            let _ = join_handle.join();
        }

        code
    }
}

/// Manages active cross-platform PTY sessions with deterministic cleanup on close and drop.
pub struct PtyManager {
    sessions: Mutex<HashMap<String, Arc<PtySession>>>,
    next_id: AtomicU64,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    /// Creates an empty `PtyManager`.
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    /// Spawns a new PTY shell or AI CLI process and starts a background reader thread
    /// emitting parsed `ShellOutputChunk` frames via `on_chunk`.
    pub fn spawn_session<F>(
        &self,
        request: SpawnShellRequest,
        on_chunk: F,
    ) -> DcResult<ShellSessionInfo>
    where
        F: Fn(ShellOutputChunk) + Send + Sync + 'static,
    {
        let cols = normalize_dimension(request.cols, DEFAULT_COLS);
        let rows = normalize_dimension(request.rows, DEFAULT_ROWS);
        let cwd = resolve_working_directory(request.cwd.as_deref())?;
        let (profile_id, command, args) = resolve_spawn_command(
            request.profile_id.as_deref(),
            request.command.as_deref(),
            &request.args,
        );

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed to open pseudo-terminal: {err}"),
                )
            })?;

        let mut cmd = CommandBuilder::new(&command);
        cmd.args(&args);
        cmd.cwd(&cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (key, value) in &request.env {
            cmd.env(key, value);
        }
        if let Some(ref to_remove) = request.env_remove {
            for key in to_remove {
                cmd.env_remove(key);
            }
        }

        let mut child = pair.slave.spawn_command(cmd).map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("failed to spawn shell command '{command}': {err}"),
                &cwd,
            )
        })?;

        // Drop the slave handle immediately in the parent process so EOF propagates
        // cleanly when the child process exits.
        drop(pair.slave);

        let child_pid = child.process_id();
        let reader = match pair.master.try_clone_reader() {
            Ok(r) => r,
            Err(err) => {
                cleanup_untracked_child(&mut child, child_pid);
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("failed to clone PTY reader: {err}"),
                ));
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(w) => w,
            Err(err) => {
                cleanup_untracked_child(&mut child, child_pid);
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("failed to obtain PTY writer: {err}"),
                ));
            }
        };

        let seq_num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("pty-{seq_num}");
        let info = ShellSessionInfo {
            session_id: session_id.clone(),
            profile_id,
            command,
            cwd: cwd.to_string_lossy().into_owned(),
            cols,
            rows,
            pid: child_pid,
        };

        let session = Arc::new(PtySession {
            info: info.clone(),
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            child: Mutex::new(Some(child)),
            child_pid,
            exit_code: Mutex::new(None),
            closed: AtomicBool::new(false),
            reader_thread: Mutex::new(None),
        });

        let session_for_reader = Arc::clone(&session);
        let callback = Arc::new(on_chunk);
        let thread_name = format!("dc-pty-{session_id}");
        let join_handle = thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                run_pty_reader_loop(session_for_reader, reader, callback);
            })
            .map_err(|err| {
                session.shutdown();
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to spawn PTY reader thread: {err}"),
                )
            })?;

        {
            let mut thread_guard = session
                .reader_thread
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *thread_guard = Some(join_handle);
        }

        #[cfg(windows)]
        conpty::spawn_exit_watcher(&session)?;

        {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(session_id, session);
        }

        Ok(info)
    }

    /// Writes UTF-8 or raw keystroke bytes into an active PTY session.
    pub fn write_input(&self, session_id: &str, data: &[u8]) -> DcResult<()> {
        let session = self.get_session(session_id)?;
        let mut writer_guard = session.writer.lock().unwrap_or_else(|e| e.into_inner());
        let Some(writer) = writer_guard.as_mut() else {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("shell session '{session_id}' is closed"),
            ));
        };
        writer.write_all(data).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to write to shell session '{session_id}': {err}"),
            )
        })?;
        writer.flush().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to flush shell session '{session_id}': {err}"),
            )
        })
    }

    /// Resizes an active PTY session's terminal grid dimensions (`cols x rows`).
    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> DcResult<()> {
        if cols == 0 || rows == 0 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "terminal dimensions cols and rows must be greater than 0",
            ));
        }
        let clamped_cols = cols.min(MAX_DIMENSION);
        let clamped_rows = rows.min(MAX_DIMENSION);

        let session = self.get_session(session_id)?;
        let master_guard = session.master.lock().unwrap_or_else(|e| e.into_inner());
        let Some(master) = master_guard.as_ref() else {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("shell session '{session_id}' is closed"),
            ));
        };
        master
            .resize(PtySize {
                rows: clamped_rows,
                cols: clamped_cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed to resize shell session '{session_id}': {err}"),
                )
            })
    }

    /// Sends an `Interrupt` (`SIGINT` / Ctrl+C) or `Terminate` (`SIGTERM` / kill) signal.
    pub fn send_signal(&self, session_id: &str, signal: ShellSignal) -> DcResult<()> {
        let session = self.get_session(session_id)?;
        match signal {
            ShellSignal::Interrupt => {
                // ETX (0x03) works cross-platform across Unix PTY line disciplines and Windows ConPTY.
                self.write_input(session_id, b"\x03")
            }
            ShellSignal::Terminate => terminate_session_process(&session),
        }
    }

    /// Closes a session, kills and reaps its child process, and joins its reader thread.
    pub fn close_session(&self, session_id: &str) -> DcResult<Option<i32>> {
        let removed = {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(session_id)
        };
        let Some(session) = removed else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("shell session '{session_id}' not found"),
            ));
        };
        Ok(session.shutdown())
    }

    /// Returns metadata for an active session if present.
    pub fn session_info(&self, session_id: &str) -> Option<ShellSessionInfo> {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.get(session_id).map(|s| s.info.clone())
    }

    /// Returns the IDs of all currently tracked sessions.
    pub fn active_session_ids(&self) -> Vec<String> {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.keys().cloned().collect()
    }

    /// Returns the count of tracked sessions.
    pub fn session_count(&self) -> usize {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.len()
    }

    fn get_session(&self, session_id: &str) -> DcResult<Arc<PtySession>> {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.get(session_id).cloned().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("shell session '{session_id}' not found"),
            )
        })
    }
}

impl Drop for PtyManager {
    fn drop(&mut self) {
        let drained: Vec<Arc<PtySession>> = {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.drain().map(|(_, session)| session).collect()
        };
        for session in drained {
            let _ = session.shutdown();
        }
    }
}
