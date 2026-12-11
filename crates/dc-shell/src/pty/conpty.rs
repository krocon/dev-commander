//! Windows ConPTY specifics of the PTY session lifecycle.
//!
//! ConPTY keeps the output pipe open after the client process exits: a blocking read on it only
//! reports end-of-file once the pseudo console itself is closed. Unix PTYs report EOF/EIO as soon
//! as the slave side closes, which is what the reader thread in the parent module relies on to
//! emit the final `exited` chunk. On Windows that never happened for a process ending on its own
//! (`exit` in an interactive shell, a finished one-shot command): the terminal was never marked
//! as exited and every caller waiting for the exit blocked forever.
//!
//! The exit watcher closes that gap. Its logic is platform-neutral and unit-tested on Unix; it is
//! only spawned on Windows.
//!
//! The second ConPTY specific is the startup cursor query. `portable-pty` always creates the
//! pseudo console with `PSEUDOCONSOLE_INHERIT_CURSOR`, which makes ConPTY emit `ESC [ 6 n` on the
//! output pipe and wait - without a timeout - for the terminal's cursor position report before it
//! finishes initializing. Until then no client output arrives, and later requests such as
//! closing the pseudo console block as well. A terminal emulator in the UI answers that query,
//! but headless sessions (ACP agent terminals, task runners, tests) have nobody to do it, so
//! [`StartupCursorQuery`] answers it in the PTY layer and removes it from the output stream.

use super::PtySession;
#[cfg(windows)]
use dc_core::{DcError, DcErrorCode, DcResult};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

/// Poll interval of the child-exit watcher.
const CHILD_EXIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Device Status Report request ConPTY sends once at startup (`PSEUDOCONSOLE_INHERIT_CURSOR`).
const CURSOR_QUERY: &str = "\x1b[6n";
/// Cursor position report for a fresh pseudo console: row 1, column 1.
#[cfg(windows)]
const CURSOR_HOME_REPORT: &[u8] = b"\x1b[1;1R";
/// The query is part of ConPTY's first bytes; stop looking once this much output has passed.
const CURSOR_QUERY_SEARCH_LIMIT: usize = 16 * 1024;

/// Answers ConPTY's startup cursor query on behalf of the terminal and hides it from consumers.
///
/// Only the first query is handled: it is the one ConPTY blocks on, and stripping it keeps a
/// terminal emulator in the UI from answering a second time (the surplus report would reach
/// the shell as keyboard input). Later queries, if an application sends any, pass through.
#[derive(Default)]
pub(super) struct StartupCursorQuery {
    done: bool,
    scanned: usize,
    /// Trailing bytes of the previous chunk that may be the beginning of the query.
    carry: String,
}

impl StartupCursorQuery {
    /// Returns the chunk without the startup query and whether the query was found in it.
    fn extract(&mut self, raw: String) -> (String, bool) {
        if self.done {
            return (raw, false);
        }
        let mut text = std::mem::take(&mut self.carry);
        text.push_str(&raw);
        if let Some(at) = text.find(CURSOR_QUERY) {
            text.replace_range(at..at + CURSOR_QUERY.len(), "");
            self.done = true;
            return (text, true);
        }
        self.scanned += raw.len();
        if self.scanned >= CURSOR_QUERY_SEARCH_LIMIT {
            self.done = true;
            return (text, false);
        }
        // Hold back a tail that could still grow into the query with the next chunk.
        let held = (1..CURSOR_QUERY.len())
            .rev()
            .find(|len| text.ends_with(&CURSOR_QUERY[..*len]))
            .unwrap_or(0);
        self.carry = text.split_off(text.len() - held);
        (text, false)
    }

    /// Filters one decoded output chunk; replies to ConPTY the moment the query shows up.
    #[cfg(windows)]
    pub(super) fn filter(&mut self, session: &PtySession, raw: String) -> String {
        let (text, found) = self.extract(raw);
        if found {
            let mut writer_guard = session.writer.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(writer) = writer_guard.as_mut() {
                use std::io::Write;
                let _ = writer.write_all(CURSOR_HOME_REPORT);
                let _ = writer.flush();
            }
        }
        text
    }
}

impl PtySession {
    /// Non-blocking check whether the child process has ended on its own. Records the exit
    /// code and releases the child handle when it has; returns `true` once nothing is left to
    /// wait for (exited, or already reaped by `shutdown`).
    fn record_exit_if_finished(&self) -> bool {
        let mut child_guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let Some(child) = child_guard.as_mut() else {
            return true;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut exit_guard = self.exit_code.lock().unwrap_or_else(|e| e.into_inner());
                if exit_guard.is_none() {
                    *exit_guard = Some(status.exit_code() as i32);
                }
                drop(exit_guard);
                *child_guard = None;
                true
            }
            // Still running, or a transient query failure: keep watching.
            Ok(None) | Err(_) => false,
        }
    }
}

/// Closes the pseudo console once the child process has ended on its own.
///
/// Dropping the master closes the pseudo console; ConPTY then flushes the output it still holds
/// and breaks the pipe, so the reader thread drains the rest and finishes normally. `shutdown`
/// stays the owner of every explicit teardown: the watcher only acts while the session is open.
fn watch_child_exit(session: Arc<PtySession>) {
    loop {
        if session.closed.load(Ordering::SeqCst) {
            return;
        }
        if session.record_exit_if_finished() {
            break;
        }
        thread::sleep(CHILD_EXIT_POLL_INTERVAL);
    }
    let master = {
        let mut master_guard = session.master.lock().unwrap_or_else(|e| e.into_inner());
        master_guard.take()
    };
    drop(master);
}

/// Starts the exit watcher thread for a freshly spawned session. Shuts the session down again
/// if the thread cannot be created, so no half-monitored session is left behind.
#[cfg(windows)]
pub(super) fn spawn_exit_watcher(session: &Arc<PtySession>) -> DcResult<()> {
    let watched = Arc::clone(session);
    thread::Builder::new()
        .name(format!("dc-pty-exit-{}", session.info.session_id))
        .spawn(move || watch_child_exit(watched))
        .map(|_| ())
        .map_err(|err| {
            session.shutdown();
            DcError::new(
                DcErrorCode::Internal,
                format!("failed to spawn PTY exit watcher thread: {err}"),
            )
        })
}

#[cfg(windows)]
pub(super) fn terminate_session_process(session: &PtySession) -> DcResult<()> {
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

#[cfg(test)]
mod tests {
    use super::super::{PtyManager, SpawnShellRequest};
    use super::*;
    use std::sync::mpsc;

    /// Spawns a one-shot command in a real PTY and returns the manager plus its session handle.
    #[cfg(unix)]
    fn spawn_sh(script: &str) -> (PtyManager, Arc<PtySession>) {
        let manager = PtyManager::new();
        let info = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec!["-c".to_string(), script.to_string()],
                    ..SpawnShellRequest::default()
                },
                |_| {},
            )
            .expect("spawn /bin/sh in PTY");
        let session = manager
            .get_session(&info.session_id)
            .expect("session is tracked");
        (manager, session)
    }

    #[cfg(unix)]
    #[test]
    fn exit_watcher_records_exit_code_and_closes_the_master_when_the_child_ends_on_its_own() {
        let (manager, session) = spawn_sh("exit 7");

        // Runs on this thread: returns only once the child has ended.
        watch_child_exit(Arc::clone(&session));

        assert_eq!(
            *session.exit_code.lock().unwrap_or_else(|e| e.into_inner()),
            Some(7)
        );
        assert!(
            session
                .master
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none(),
            "watcher must close the pseudo terminal so the reader sees end-of-file"
        );
        assert!(
            session
                .child
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none(),
            "child handle must be released once its exit is recorded"
        );
        assert!(session.record_exit_if_finished());

        let closed_code = manager
            .close_session(&session.info.session_id)
            .expect("close session");
        assert_eq!(closed_code, Some(7));
    }

    #[cfg(unix)]
    #[test]
    fn exit_watcher_stands_down_when_the_session_is_closed_first() {
        let (manager, session) = spawn_sh("sleep 30");
        assert!(!session.record_exit_if_finished());

        let (done_tx, done_rx) = mpsc::channel::<()>();
        let watched = Arc::clone(&session);
        let watcher = thread::spawn(move || {
            watch_child_exit(watched);
            let _ = done_tx.send(());
        });

        manager
            .close_session(&session.info.session_id)
            .expect("close session");

        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("watcher must return promptly after close_session");
        watcher.join().expect("watcher thread");
        assert!(session.closed.load(Ordering::SeqCst));
    }

    #[test]
    fn startup_cursor_query_is_removed_once_and_reported_as_found() {
        let mut query = StartupCursorQuery::default();
        let (text, found) = query.extract("\x1b[?9001h\x1b[?1004h\x1b[6nhello".to_string());
        assert!(found);
        assert_eq!(text, "\x1b[?9001h\x1b[?1004hhello");

        // A later query belongs to an application and is left alone.
        let (text, found) = query.extract("a\x1b[6nb".to_string());
        assert!(!found);
        assert_eq!(text, "a\x1b[6nb");
    }

    #[test]
    fn startup_cursor_query_split_across_chunks_is_still_found() {
        let mut query = StartupCursorQuery::default();
        let (first, found) = query.extract("init\x1b[".to_string());
        assert!(!found);
        assert_eq!(first, "init", "possible start of the query is held back");
        let (second, found) = query.extract("6nrest".to_string());
        assert!(found);
        assert_eq!(second, "rest");

        // A held-back tail that turns out to be another sequence is released unchanged.
        let mut query = StartupCursorQuery::default();
        let (first, _) = query.extract("x\x1b".to_string());
        let (second, found) = query.extract("[2Jy".to_string());
        assert!(!found);
        assert_eq!(format!("{first}{second}"), "x\x1b[2Jy");
    }

    #[test]
    fn startup_cursor_query_search_gives_up_after_the_first_output() {
        let mut query = StartupCursorQuery::default();
        let (text, found) = query.extract("x".repeat(CURSOR_QUERY_SEARCH_LIMIT));
        assert!(!found);
        assert_eq!(text.len(), CURSOR_QUERY_SEARCH_LIMIT);
        let (text, found) = query.extract("late\x1b[6n".to_string());
        assert!(!found, "a query after the startup phase is not ConPTY's");
        assert_eq!(text, "late\x1b[6n");
    }

    /// Regression for the ConPTY end-of-file gap: a process that ends by itself must still
    /// produce the final `exited` chunk (this blocked forever before the exit watcher existed).
    #[cfg(windows)]
    #[test]
    fn conpty_session_emits_exit_chunk_when_the_process_ends_on_its_own() {
        use super::super::ShellOutputChunk;
        use std::time::Instant;
        use tempfile::TempDir;

        let temp = TempDir::new().expect("temp dir");
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

        let info = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("cmd".to_string()),
                    args: vec!["/C".to_string(), "echo DC_CONPTY_MARKER_OK".to_string()],
                    cwd: Some(temp.path().to_string_lossy().into_owned()),
                    ..SpawnShellRequest::default()
                },
                move |chunk| {
                    let _ = tx.send(chunk);
                },
            )
            .expect("spawn cmd in ConPTY");

        let mut combined_output = String::new();
        let mut exit_code = None;
        let mut saw_exit = false;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(chunk) => {
                    combined_output.push_str(&chunk.raw);
                    if chunk.exited {
                        saw_exit = true;
                        exit_code = chunk.exit_code;
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        assert!(
            saw_exit,
            "ConPTY session must emit its exit chunk without close_session, got: {combined_output}"
        );
        assert_eq!(exit_code, Some(0));
        assert!(
            combined_output.contains("DC_CONPTY_MARKER_OK"),
            "expected marker in output, got: {combined_output}"
        );

        let closed_code = manager
            .close_session(&info.session_id)
            .expect("close session");
        assert_eq!(closed_code, Some(0));
    }
}
