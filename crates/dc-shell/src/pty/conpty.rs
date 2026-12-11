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

use super::PtySession;
#[cfg(windows)]
use dc_core::{DcError, DcErrorCode, DcResult};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

/// Poll interval of the child-exit watcher.
const CHILD_EXIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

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
