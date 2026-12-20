#[cfg(windows)]
use super::conpty;
use super::{MAX_DIMENSION, PtySession, READ_CHUNK_BYTES, ShellOutputChunk};
use crate::ansi::AnsiParser;
use dc_core::{DcError, DcErrorCode, DcResult};
use portable_pty::Child;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(super) fn cleanup_untracked_child(child: &mut Box<dyn Child + Send + Sync>, pid: Option<u32>) {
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
pub(super) fn signal_process_group_force_kill(pid: u32) {
    let _ = signal_unix_process_group(pid, libc::SIGKILL);
}

#[cfg(not(unix))]
pub(super) fn signal_process_group_force_kill(_pid: u32) {}

#[cfg(unix)]
pub(super) fn terminate_session_process(session: &PtySession) -> DcResult<()> {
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

pub(super) fn run_pty_reader_loop<F>(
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
    #[cfg(windows)]
    let mut cursor_query = conpty::StartupCursorQuery::default();

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                utf8_pending.extend_from_slice(&buf[..n]);
                let raw = drain_valid_utf8(&mut utf8_pending);
                #[cfg(windows)]
                let raw = cursor_query.filter(&session, raw);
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

pub(super) fn drain_valid_utf8(pending: &mut Vec<u8>) -> String {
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

pub(super) fn normalize_dimension(value: u16, fallback: u16) -> u16 {
    if value == 0 {
        fallback
    } else {
        value.min(MAX_DIMENSION)
    }
}

pub(super) fn resolve_working_directory(cwd: Option<&str>) -> DcResult<PathBuf> {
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
