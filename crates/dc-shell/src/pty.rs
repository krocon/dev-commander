//! Cross-platform PTY session lifecycle manager (`crates/dc-shell`).
//!
//! Uses `portable-pty` with strict `#[cfg(unix)]` / `#[cfg(windows)]` separation,
//! safe UTF-8 boundary handling, bounded output chunking, and zombie-free process
//! cleanup enforced in both `close_session()` and `Drop`.

use crate::ansi::{AnsiParser, AnsiSpan, DetectedLink};
use crate::profiles::resolve_spawn_command;
use dc_core::{DcError, DcErrorCode, DcResult};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::PathBuf;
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

fn cleanup_untracked_child(child: &mut Box<dyn Child + Send + Sync>, pid: Option<u32>) {
    if let Some(p) = pid {
        signal_process_group_force_kill(p);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal_unix_process_group(pid: u32, sig: libc::c_int) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let raw_pid = pid as libc::pid_t;
    // PTY child is session leader & process group leader (pgid == pid): signal the whole group.
    // SAFETY: `raw_pid` is strictly positive and fits in `libc::pid_t`; `-raw_pid` targets the
    // child's process group directly without spawning an external `kill` process.
    let pg_rc = unsafe { libc::kill(-raw_pid, sig) };
    if pg_rc == 0 {
        return true;
    }
    // Fallback to direct PID if process group already dissolved.
    // SAFETY: `raw_pid` is a validated positive PID.
    unsafe { libc::kill(raw_pid, sig) == 0 }
}

#[cfg(unix)]
fn signal_process_group_force_kill(pid: u32) {
    let _ = signal_unix_process_group(pid, libc::SIGKILL);
}

#[cfg(not(unix))]
fn signal_process_group_force_kill(_pid: u32) {}

#[cfg(unix)]
fn terminate_session_process(session: &PtySession) -> DcResult<()> {
    if let Some(pid) = session.child_pid
        && signal_unix_process_group(pid, libc::SIGTERM)
    {
        return Ok(());
    }

    let mut child_guard = session.child.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(child) = child_guard.as_mut() {
        child.kill().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to terminate shell process: {err}"),
            )
        })?;
    }
    Ok(())
}

#[cfg(windows)]
fn terminate_session_process(session: &PtySession) -> DcResult<()> {
    let mut child_guard = session.child.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(child) = child_guard.as_mut() {
        child.kill().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to terminate shell process: {err}"),
            )
        })?;
    }
    Ok(())
}

fn run_pty_reader_loop<F>(
    session: Arc<PtySession>,
    mut reader: Box<dyn Read + Send>,
    on_chunk: Arc<F>,
) where
    F: Fn(ShellOutputChunk) + Send + Sync + 'static,
{
    let mut parser = AnsiParser::new();
    let mut buf = [0u8; READ_CHUNK_BYTES];
    let mut utf8_pending = Vec::new();
    let mut seq = 0u64;

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                utf8_pending.extend_from_slice(&buf[..n]);
                let raw = drain_valid_utf8(&mut utf8_pending);
                if raw.is_empty() {
                    continue;
                }
                let parsed = parser.parse_chunk(&raw);
                seq += 1;
                on_chunk(ShellOutputChunk {
                    session_id: session.info.session_id.clone(),
                    seq,
                    raw,
                    spans: parsed.spans,
                    detected_cwd: parsed.detected_cwd,
                    detected_title: parsed.detected_title,
                    links: parsed.links,
                    exited: false,
                    exit_code: None,
                });
            }
            Err(_) => {
                // On macOS/Linux, EIO is expected when the slave side closes after child exit.
                break;
            }
        }
    }

    // Flush any remaining trailing incomplete UTF-8 bytes at EOF.
    if !utf8_pending.is_empty() {
        let raw = String::from_utf8_lossy(&utf8_pending).into_owned();
        utf8_pending.clear();
        let parsed = parser.parse_chunk(&raw);
        seq += 1;
        on_chunk(ShellOutputChunk {
            session_id: session.info.session_id.clone(),
            seq,
            raw,
            spans: parsed.spans,
            detected_cwd: parsed.detected_cwd,
            detected_title: parsed.detected_title,
            links: parsed.links,
            exited: false,
            exit_code: None,
        });
    }

    // Ensure child process is cleanly reaped when exiting naturally.
    let exit_code = if session.closed.load(Ordering::SeqCst) {
        *session.exit_code.lock().unwrap_or_else(|e| e.into_inner())
    } else {
        session.reap_child_exit_code(false)
    };

    seq += 1;
    on_chunk(ShellOutputChunk {
        session_id: session.info.session_id.clone(),
        seq,
        raw: String::new(),
        spans: Vec::new(),
        detected_cwd: None,
        detected_title: None,
        links: Vec::new(),
        exited: true,
        exit_code,
    });
}

fn drain_valid_utf8(pending: &mut Vec<u8>) -> String {
    let mut out = String::new();
    let mut offset = 0usize;

    while offset < pending.len() {
        match std::str::from_utf8(&pending[offset..]) {
            Ok(valid) => {
                out.push_str(valid);
                offset = pending.len();
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0
                    && let Ok(valid) = std::str::from_utf8(&pending[offset..offset + valid_len])
                {
                    out.push_str(valid);
                }
                offset += valid_len;
                match err.error_len() {
                    Some(invalid_len) => {
                        out.push('\u{FFFD}');
                        offset += invalid_len;
                    }
                    None => {
                        // Incomplete multi-byte UTF-8 sequence at end of buffer; keep for next read.
                        break;
                    }
                }
            }
        }
    }

    if offset > 0 {
        pending.drain(..offset);
    }
    out
}

fn normalize_dimension(value: u16, fallback: u16) -> u16 {
    if value == 0 {
        fallback
    } else {
        value.min(MAX_DIMENSION)
    }
}

fn resolve_working_directory(cwd: Option<&str>) -> DcResult<PathBuf> {
    if let Some(raw) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(raw);
        if !path.exists() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "working directory does not exist",
                &path,
            ));
        }
        if !path.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "working directory path is not a directory",
                &path,
            ));
        }
        return Ok(path);
    }

    std::env::current_dir().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed to determine current working directory: {err}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::sync::mpsc;
    #[cfg(unix)]
    use std::time::{Duration, Instant};
    #[cfg(unix)]
    use tempfile::TempDir;

    #[test]
    fn handles_split_multibyte_utf8_without_corruption() {
        let mut buf = Vec::new();
        // Euro sign '€' is 3 bytes: [0xE2, 0x82, 0xAC]
        buf.extend_from_slice(&[b'o', b'k', 0xE2, 0x82]);
        let part1 = drain_valid_utf8(&mut buf);
        assert_eq!(part1, "ok");
        assert_eq!(buf, vec![0xE2, 0x82]);

        buf.extend_from_slice(&[0xAC, b'!']);
        let part2 = drain_valid_utf8(&mut buf);
        assert_eq!(part2, "€!");
        assert!(buf.is_empty());
    }

    #[test]
    fn rejects_nonexistent_cwd_and_zero_resize() {
        let manager = PtyManager::new();
        let req = SpawnShellRequest {
            cwd: Some("/nonexistent-dev-commander-dir-99999".to_string()),
            ..SpawnShellRequest::default()
        };
        let err = manager
            .spawn_session(req, |_| {})
            .expect_err("nonexistent cwd should fail");
        assert_eq!(err.code, DcErrorCode::NotFound);

        let resize_err = manager
            .resize("pty-missing", 0, 24)
            .expect_err("zero cols should fail");
        assert_eq!(resize_err.code, DcErrorCode::InvalidInput);
    }

    #[cfg(unix)]
    #[test]
    fn real_pty_echo_pwd_resize_exit_and_zero_zombies() {
        let temp = TempDir::new().expect("temp dir");
        let canonical_temp = std::fs::canonicalize(temp.path()).expect("canonicalize temp");
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

        let req = SpawnShellRequest {
            profile_id: Some("sh".to_string()),
            command: Some("/bin/sh".to_string()),
            args: Vec::new(),
            cwd: Some(canonical_temp.to_string_lossy().into_owned()),
            cols: 100,
            rows: 30,
            env: BTreeMap::new(),
            env_remove: None,
        };

        let info = manager
            .spawn_session(req, move |chunk| {
                let _ = tx.send(chunk);
            })
            .expect("spawn /bin/sh in PTY");

        assert_eq!(info.command, "/bin/sh");
        assert_eq!(manager.session_count(), 1);

        manager
            .resize(&info.session_id, 132, 40)
            .expect("resize PTY");
        manager
            .write_input(
                &info.session_id,
                b"echo DC_PTY_MARKER_OK && pwd && exit 0\n",
            )
            .expect("write commands");

        let mut combined_output = String::new();
        let mut saw_exit = false;
        let mut exit_code = None;
        let deadline = Instant::now() + Duration::from_secs(10);

        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(chunk) => {
                    for span in &chunk.spans {
                        combined_output.push_str(&span.text);
                    }
                    if chunk.exited {
                        saw_exit = true;
                        exit_code = chunk.exit_code;
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        assert!(saw_exit, "PTY session should emit exit chunk");
        assert_eq!(exit_code, Some(0));
        assert!(
            combined_output.contains("DC_PTY_MARKER_OK"),
            "expected marker in output, got: {combined_output}"
        );
        let dir_name = canonical_temp
            .file_name()
            .and_then(|s| s.to_str())
            .expect("temp dir name");
        assert!(
            combined_output.contains(dir_name),
            "expected pwd '{dir_name}' in output, got: {combined_output}"
        );

        let closed_code = manager
            .close_session(&info.session_id)
            .expect("close session");
        assert_eq!(closed_code, Some(0));
        assert_eq!(manager.session_count(), 0);

        if let Some(pid) = info.pid {
            assert_unix_process_reaped(pid);
        }
    }

    #[cfg(unix)]
    #[test]
    fn closing_running_pty_and_drop_reaps_child_with_zero_zombies() {
        let mut pids = Vec::new();
        {
            let manager = PtyManager::new();

            // Session 1: explicitly closed via close_session()
            let info1 = manager
                .spawn_session(
                    SpawnShellRequest {
                        command: Some("/bin/sh".to_string()),
                        args: vec!["-c".to_string(), "sleep 30".to_string()],
                        ..SpawnShellRequest::default()
                    },
                    |_| {},
                )
                .expect("spawn session 1");
            if let Some(pid) = info1.pid {
                pids.push(pid);
            }

            // Session 2: cleaned up automatically by Drop for PtyManager
            let info2 = manager
                .spawn_session(
                    SpawnShellRequest {
                        command: Some("/bin/sh".to_string()),
                        args: vec!["-c".to_string(), "sleep 30".to_string()],
                        ..SpawnShellRequest::default()
                    },
                    |_| {},
                )
                .expect("spawn session 2");
            if let Some(pid) = info2.pid {
                pids.push(pid);
            }

            assert_eq!(manager.session_count(), 2);
            manager
                .close_session(&info1.session_id)
                .expect("close session 1");
            assert_eq!(manager.session_count(), 1);
            // manager drops here and must cleanly reap session 2
        }

        for pid in pids {
            assert_unix_process_reaped(pid);
        }
    }

    #[cfg(unix)]
    #[test]
    fn real_pty_streams_ansi_colors_osc7_cwd_and_signals() {
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

        let info = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec![
                        "-c".to_string(),
                        "printf '\\033]7;file://localhost/tmp/dc-test\\007\\033[32mOK\\033[0m crates/dc-shell/src/lib.rs:12:4\\n'; sleep 10"
                            .to_string(),
                    ],
                    ..SpawnShellRequest::default()
                },
                move |chunk| {
                    let _ = tx.send(chunk);
                },
            )
            .expect("spawn ansi test shell");

        let mut saw_cwd = None;
        let mut saw_green_span = false;
        let mut saw_file_link = false;
        let deadline = Instant::now() + Duration::from_secs(5);

        while Instant::now() < deadline && !(saw_cwd.is_some() && saw_green_span && saw_file_link) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining.min(Duration::from_millis(500))) {
                Ok(chunk) => {
                    if chunk.detected_cwd.is_some() {
                        saw_cwd = chunk.detected_cwd;
                    }
                    if chunk.spans.iter().any(|s| {
                        s.text.contains("OK")
                            && s.fg == Some(crate::ansi::AnsiColor::Palette { index: 2 })
                    }) {
                        saw_green_span = true;
                    }
                    if chunk
                        .links
                        .iter()
                        .any(|l| l.target == "crates/dc-shell/src/lib.rs" && l.line == Some(12))
                    {
                        saw_file_link = true;
                    }
                }
                Err(_) => break,
            }
        }

        assert_eq!(saw_cwd.as_deref(), Some("/tmp/dc-test"));
        assert!(saw_green_span, "expected green ANSI span from live PTY");
        assert!(saw_file_link, "expected clickable file link from live PTY");

        manager
            .send_signal(&info.session_id, ShellSignal::Terminate)
            .expect("send terminate signal");
        let _ = manager
            .close_session(&info.session_id)
            .expect("close terminated session");

        if let Some(pid) = info.pid {
            assert_unix_process_reaped(pid);
        }
    }

    #[cfg(unix)]
    #[test]
    fn closing_pty_kills_entire_unix_process_group_without_orphans() {
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

        let info = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec![
                        "-c".to_string(),
                        "sleep 60 & echo CHILD_PID=$!; wait".to_string(),
                    ],
                    ..SpawnShellRequest::default()
                },
                move |chunk| {
                    let _ = tx.send(chunk);
                },
            )
            .expect("spawn shell with background child");

        let mut output = String::new();
        let mut grandchild_pid: Option<u32> = None;
        let deadline = Instant::now() + Duration::from_secs(5);

        while Instant::now() < deadline && grandchild_pid.is_none() {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(250)) {
                output.push_str(&chunk.raw);
                for line in output.lines() {
                    if let Some(rest) = line.trim().strip_prefix("CHILD_PID=")
                        && let Ok(parsed) = rest.trim().parse::<u32>()
                    {
                        grandchild_pid = Some(parsed);
                        break;
                    }
                }
            }
        }

        let child_pid = grandchild_pid.expect("should observe spawned grandchild PID");
        let _ = manager
            .close_session(&info.session_id)
            .expect("close session");

        if let Some(pid) = info.pid {
            assert_unix_process_reaped(pid);
        }
        assert_unix_process_reaped(child_pid);
    }

    #[cfg(unix)]
    fn assert_unix_process_reaped(pid: u32) {
        // Give the OS kernel a brief moment to clear the reaped PID table entry.
        for _ in 0..20 {
            let output = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .expect("run ps");
            let stat = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if stat.is_empty() {
                return;
            }
            assert!(
                !stat.starts_with('Z'),
                "process {pid} became a zombie (stat={stat})"
            );
            thread::sleep(Duration::from_millis(25));
        }

        let output = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .expect("run ps final");
        let stat = String::from_utf8_lossy(&output.stdout).trim().to_string();
        assert!(
            stat.is_empty(),
            "process {pid} is still alive or zombie (stat={stat})"
        );
    }

    #[cfg(unix)]
    #[test]
    fn env_remove_unsets_inherited_environment_variable() {
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel::<ShellOutputChunk>();
        // `HOME` is always present in Unix test environments; verify `env_remove` unsets it
        // while keeping explicitly provided `env` variables.
        let mut env = BTreeMap::new();
        env.insert("DC_KEEP_ME".to_string(), "kept".to_string());
        let info = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec![
                        "-c".to_string(),
                        "printf 'HOME=<%s>|KEEP=<%s>\\n' \"${HOME:-UNSET}\" \"${DC_KEEP_ME:-UNSET}\""
                            .to_string(),
                    ],
                    env,
                    env_remove: Some(vec!["HOME".to_string()]),
                    ..SpawnShellRequest::default()
                },
                move |chunk| {
                    let _ = tx.send(chunk);
                },
            )
            .expect("spawn env_remove check");

        let mut out = String::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !out.contains("KEEP=<kept>") {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(200)) {
                out.push_str(&chunk.raw);
            } else {
                break;
            }
        }
        let _ = manager.close_session(&info.session_id);
        assert!(
            out.contains("HOME=<UNSET>") && out.contains("KEEP=<kept>"),
            "expected HOME unset and DC_KEEP_ME kept, got: {out:?}"
        );
    }
}
