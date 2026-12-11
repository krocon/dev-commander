//! ACP `terminal/*` manager backed by `dc_shell::PtyManager`.
//!
//! Enforces Workspace Trust, working-directory confinement inside the workspace,
//! UTF-8-char-boundary-safe rolling output truncation (`outputByteLimit`), and
//! deterministic cleanup on `terminal/release` or session drop.

use crate::host::AcpHost;
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use dc_shell::{PtyManager, ShellSignal, SpawnShellRequest};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

const DEFAULT_OUTPUT_BYTE_LIMIT: usize = 512 * 1024;
const MAX_OUTPUT_BYTE_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpTerminalExit {
    pub exit_code: Option<u32>,
    pub signal: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpTerminalOutputSnapshot {
    pub output: String,
    pub truncated: bool,
    pub exit_status: Option<AcpTerminalExit>,
}

struct ManagedTerminal {
    pty_session_id: String,
    buffer: Arc<Mutex<OutputRing>>,
    exit_tx: watch::Sender<Option<AcpTerminalExit>>,
    exit_rx: watch::Receiver<Option<AcpTerminalExit>>,
    killed_by_client: Arc<std::sync::atomic::AtomicBool>,
}

struct OutputRing {
    text: String,
    byte_limit: usize,
    truncated: bool,
}

impl OutputRing {
    fn new(byte_limit: usize) -> Self {
        Self {
            text: String::new(),
            byte_limit: byte_limit.clamp(256, MAX_OUTPUT_BYTE_LIMIT),
            truncated: false,
        }
    }

    fn push_str(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.text.push_str(chunk);
        if self.text.len() > self.byte_limit {
            self.truncated = true;
            let excess = self.text.len() - self.byte_limit;
            // Advance to a valid UTF-8 char boundary as mandated by ACP spec.
            let mut cut = excess;
            while cut < self.text.len() && !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
        }
    }
}

/// Manages all ACP-created terminals for a single ACP session.
pub struct AcpTerminalManager {
    workspace_root: PathBuf,
    pty: Arc<PtyManager>,
    terminals: Mutex<HashMap<String, Arc<ManagedTerminal>>>,
    next_id: AtomicU64,
}

impl AcpTerminalManager {
    pub fn new(workspace_root: PathBuf, pty: Arc<PtyManager>) -> Self {
        Self {
            workspace_root,
            pty,
            terminals: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create<F>(
        &self,
        host: &dyn AcpHost,
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        cwd: Option<&Path>,
        output_byte_limit: Option<u64>,
        on_output: F,
    ) -> DcResult<String>
    where
        F: Fn(&str, &str, bool, Option<i32>) + Send + Sync + 'static,
    {
        if !host.is_workspace_trusted(&self.workspace_root) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "ACP terminal execution is blocked in Restricted Mode.",
                &self.workspace_root,
            ));
        }

        if command.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "ACP terminal command must not be empty",
            ));
        }

        let effective_cwd = match cwd {
            Some(requested) => resolve_confined_path(&self.workspace_root, requested)?,
            None => dc_core::canonicalize(&self.workspace_root)
                .unwrap_or_else(|_| self.workspace_root.clone()),
        };

        let term_id = format!("acp-term-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let limit = output_byte_limit
            .map(|v| (v as usize).min(MAX_OUTPUT_BYTE_LIMIT))
            .unwrap_or(DEFAULT_OUTPUT_BYTE_LIMIT);
        let buffer = Arc::new(Mutex::new(OutputRing::new(limit)));
        let (exit_tx, exit_rx) = watch::channel(None);
        let killed_by_client = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let cb_buffer = Arc::clone(&buffer);
        let cb_exit_tx = exit_tx.clone();
        let cb_killed = Arc::clone(&killed_by_client);
        let cb_term_id = term_id.clone();

        let session_info = self.pty.spawn_session(
            SpawnShellRequest {
                profile_id: None,
                command: Some(command),
                args,
                cwd: Some(effective_cwd.to_string_lossy().into_owned()),
                cols: 120,
                rows: 32,
                env,
                env_remove: None,
            },
            move |chunk| {
                if !chunk.raw.is_empty() {
                    let mut guard = cb_buffer.lock().unwrap_or_else(|e| e.into_inner());
                    guard.push_str(&chunk.raw);
                }
                if chunk.exited {
                    let exit = if cb_killed.load(Ordering::SeqCst) && chunk.exit_code.is_none() {
                        AcpTerminalExit {
                            exit_code: None,
                            signal: Some("SIGKILL".to_string()),
                        }
                    } else {
                        AcpTerminalExit {
                            exit_code: chunk.exit_code.map(|c| c.max(0) as u32),
                            signal: None,
                        }
                    };
                    let _ = cb_exit_tx.send(Some(exit));
                }
                on_output(&cb_term_id, &chunk.raw, chunk.exited, chunk.exit_code);
            },
        )?;

        let managed = Arc::new(ManagedTerminal {
            pty_session_id: session_info.session_id,
            buffer,
            exit_tx,
            exit_rx,
            killed_by_client,
        });

        self.terminals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(term_id.clone(), managed);

        Ok(term_id)
    }

    pub fn output(&self, terminal_id: &str) -> DcResult<AcpTerminalOutputSnapshot> {
        let term = self.get(terminal_id)?;
        let (output, truncated) = {
            let guard = term.buffer.lock().unwrap_or_else(|e| e.into_inner());
            (guard.text.clone(), guard.truncated)
        };
        let exit_status = term.exit_rx.borrow().clone();
        Ok(AcpTerminalOutputSnapshot {
            output,
            truncated,
            exit_status,
        })
    }

    pub async fn wait_for_exit(&self, terminal_id: &str) -> DcResult<AcpTerminalExit> {
        let term = self.get(terminal_id)?;
        let mut rx = term.exit_rx.clone();
        if let Some(exit) = rx.borrow().clone() {
            return Ok(exit);
        }
        loop {
            if rx.changed().await.is_err() {
                return Ok(AcpTerminalExit {
                    exit_code: None,
                    signal: Some("SIGTERM".to_string()),
                });
            }
            if let Some(exit) = rx.borrow().clone() {
                return Ok(exit);
            }
        }
    }

    pub fn kill(&self, terminal_id: &str) -> DcResult<()> {
        let term = self.get(terminal_id)?;
        term.killed_by_client.store(true, Ordering::SeqCst);
        let _ = self
            .pty
            .send_signal(&term.pty_session_id, ShellSignal::Terminate);
        let code = self.pty.close_session(&term.pty_session_id).ok().flatten();
        let exit = AcpTerminalExit {
            exit_code: code.map(|c| c.max(0) as u32),
            signal: Some("SIGTERM".to_string()),
        };
        let _ = term.exit_tx.send(Some(exit));
        Ok(())
    }

    pub fn release(&self, terminal_id: &str) -> DcResult<()> {
        let removed = self
            .terminals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(terminal_id);
        let Some(term) = removed else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("ACP terminal `{terminal_id}` not found"),
            ));
        };
        let _ = self.pty.close_session(&term.pty_session_id);
        Ok(())
    }

    pub fn release_all(&self) {
        let all: Vec<Arc<ManagedTerminal>> = {
            let mut guard = self.terminals.lock().unwrap_or_else(|e| e.into_inner());
            guard.drain().map(|(_, v)| v).collect()
        };
        for term in all {
            let _ = self.pty.close_session(&term.pty_session_id);
        }
    }

    fn get(&self, terminal_id: &str) -> DcResult<Arc<ManagedTerminal>> {
        self.terminals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(terminal_id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("ACP terminal `{terminal_id}` not found"),
                )
            })
    }
}

impl Drop for AcpTerminalManager {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_ring_truncates_from_front_on_utf8_char_boundary() {
        let mut ring = OutputRing::new(256);
        let repeated = "a".repeat(250);
        ring.push_str(&repeated);
        // Push multibyte UTF-8 characters so truncation cuts inside multibyte sequence.
        ring.push_str("🎉🎉🎉🎉🎉");
        assert!(ring.truncated);
        assert!(ring.text.len() <= 256);
        assert!(ring.text.ends_with("🎉🎉🎉🎉🎉"));
    }
}
