//! Managed Jupyter kernel process lifecycle, connection files, and streaming cell execution.

use crate::kernels::discover_kernels;
use crate::models::{
    NotebookExecutionResult, NotebookExecutionState, NotebookKernelSpec, NotebookOutput,
    NotebookSessionInfo, NotebookStreamEvent,
};
use crate::protocol::{
    IopubEvent, JupyterConnectionFile, JupyterMessage, decode_iopub_message, generate_hmac_key_hex,
};
use crate::zmtp::{ZmtpConnection, ZmtpSocketType, ZmtpWriter};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::json;
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

struct ExecTransport {
    shell_tx: ZmtpWriter,
    shell_rx: mpsc::UnboundedReceiver<DcResult<Vec<Vec<u8>>>>,
    _iopub_tx: ZmtpWriter,
    iopub_rx: mpsc::UnboundedReceiver<DcResult<Vec<Vec<u8>>>>,
}

struct ChildGuard {
    child: Child,
    connection_file: PathBuf,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        let _ = std::fs::remove_file(&self.connection_file);
    }
}

struct RunningKernelSession {
    info: Mutex<NotebookSessionInfo>,
    spec: NotebookKernelSpec,
    hmac_key: String,
    child_pid: AtomicU32,
    control: Mutex<ZmtpConnection>,
    exec: Mutex<ExecTransport>,
    process: Mutex<ChildGuard>,
}

/// Manages active Jupyter kernel sessions keyed by `session_id`.
#[derive(Default)]
pub struct NotebookKernelManager {
    sessions: Mutex<HashMap<String, Arc<RunningKernelSession>>>,
}

impl NotebookKernelManager {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a Jupyter kernel identified by `kernel_id` (looked up via `discover_kernels`).
    pub async fn start_kernel_by_id(
        &self,
        workspace_root: &Path,
        kernel_id: &str,
        notebook_path: &Path,
        workspace_trusted: bool,
    ) -> DcResult<NotebookSessionInfo> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refusing to start Jupyter kernel in Restricted Mode",
            ));
        }
        let ws_owned = workspace_root.to_path_buf();
        let specs = tokio::task::spawn_blocking(move || discover_kernels(Some(&ws_owned), true))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Kernel discovery join error: {err}"),
                )
            })?;
        let spec = specs
            .into_iter()
            .find(|s| s.id == kernel_id || s.name == kernel_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Jupyter kernel '{kernel_id}' not found"),
                )
            })?;
        self.start_kernel_spec(workspace_root, spec, notebook_path)
            .await
    }

    /// Spawns a kernel process for `spec`, writes a `0o600` loopback connection file, and
    /// connects `shell`, `control`, and `iopub` ZMTP 3.0 channels.
    pub async fn start_kernel_spec(
        &self,
        workspace_root: &Path,
        spec: NotebookKernelSpec,
        notebook_path: &Path,
    ) -> DcResult<NotebookSessionInfo> {
        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("nb-sess-{seq}");
        let started =
            spawn_and_connect_kernel(&session_id, workspace_root, spec, notebook_path).await?;
        let info = started.info.lock().await.clone();
        self.sessions
            .lock()
            .await
            .insert(session_id, Arc::new(started));
        Ok(info)
    }

    /// Executes `code` for `cell_id` in `session_id`, streaming every `iopub` event to `emit`.
    pub async fn execute_cell<F>(
        &self,
        session_id: &str,
        cell_id: &str,
        code: &str,
        mut emit: F,
    ) -> DcResult<NotebookExecutionResult>
    where
        F: FnMut(NotebookStreamEvent) + Send,
    {
        let sess = self
            .sessions
            .lock()
            .await
            .get(session_id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Notebook kernel session '{session_id}' not found"),
                )
            })?;

        let mut transport = sess.exec.lock().await;
        let ExecTransport {
            shell_tx,
            shell_rx,
            iopub_rx,
            ..
        } = &mut *transport;
        let started = Instant::now();
        {
            sess.info.lock().await.state = NotebookExecutionState::Busy;
        }
        emit(NotebookStreamEvent::StatusChanged {
            session_id: session_id.to_owned(),
            cell_id: cell_id.to_owned(),
            state: NotebookExecutionState::Busy,
        });

        let (req_msg_id, req) = JupyterMessage::new_request(
            session_id,
            "execute_request",
            json!({
                "code": code,
                "silent": false,
                "store_history": true,
                "user_expressions": {},
                "allow_stdin": false,
                "stop_on_error": true,
            }),
        );
        let frames = req.encode_frames(&sess.hmac_key)?;
        if let Err(err) = shell_tx.send_multipart(&frames).await {
            sess.info.lock().await.state = NotebookExecutionState::Error;
            emit(NotebookStreamEvent::KernelError {
                session_id: session_id.to_owned(),
                cell_id: cell_id.to_owned(),
                message: err.message.clone(),
            });
            return Err(err);
        }

        let mut outputs: Vec<NotebookOutput> = Vec::new();
        let mut reply_status = String::from("ok");
        let mut reply_exec_count: Option<u32> = None;
        let mut got_shell_reply = false;
        let mut got_iopub_idle = false;
        let mut pending_clear = false;

        let exec_timeout = Duration::from_secs(120);
        let deadline = tokio::time::Instant::now() + exec_timeout;

        while !(got_shell_reply && got_iopub_idle) {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                sess.info.lock().await.state = NotebookExecutionState::Error;
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Notebook cell execution timed out after 120s",
                ));
            }
            let remaining = deadline - now;

            tokio::select! {
                shell_res = tokio::time::timeout(remaining, shell_rx.recv()), if !got_shell_reply => {
                    let raw_frames = shell_res
                        .map_err(|_| DcError::new(DcErrorCode::IoError, "Timed out waiting for execute_reply"))?
                        .ok_or_else(|| DcError::new(DcErrorCode::IoError, "Jupyter shell channel closed unexpectedly"))??;
                    let msg = JupyterMessage::decode_frames(&raw_frames, &sess.hmac_key)?;
                    if msg.msg_type() == "execute_reply" && msg.parent_msg_id() == Some(req_msg_id.as_str()) {
                        reply_status = msg.content.get("status").and_then(|v| v.as_str()).unwrap_or("ok").to_owned();
                        reply_exec_count = msg.content.get("execution_count").and_then(|v| v.as_u64()).map(|n| n as u32);
                        if let Some(cnt) = reply_exec_count {
                            sess.info.lock().await.execution_count = cnt;
                        }
                        got_shell_reply = true;
                    }
                }
                iopub_res = tokio::time::timeout(remaining, iopub_rx.recv()), if !got_iopub_idle => {
                    let raw_frames = iopub_res
                        .map_err(|_| DcError::new(DcErrorCode::IoError, "Timed out waiting for iopub idle"))?
                        .ok_or_else(|| DcError::new(DcErrorCode::IoError, "Jupyter iopub channel closed unexpectedly"))??;
                    let msg = JupyterMessage::decode_frames(&raw_frames, &sess.hmac_key)?;
                    if msg.parent_msg_id() != Some(req_msg_id.as_str()) {
                        continue;
                    }
                    match decode_iopub_message(&msg) {
                        IopubEvent::Status(state) => {
                            sess.info.lock().await.state = state;
                            emit(NotebookStreamEvent::StatusChanged {
                                session_id: session_id.to_owned(),
                                cell_id: cell_id.to_owned(),
                                state,
                            });
                            if state == NotebookExecutionState::Idle {
                                got_iopub_idle = true;
                            }
                        }
                        IopubEvent::ClearOutput { wait } => {
                            if wait {
                                pending_clear = true;
                            } else {
                                outputs.clear();
                            }
                            emit(NotebookStreamEvent::ClearOutput {
                                session_id: session_id.to_owned(),
                                cell_id: cell_id.to_owned(),
                                wait,
                            });
                        }
                        IopubEvent::Output(output) => {
                            if pending_clear {
                                outputs.clear();
                                pending_clear = false;
                            }
                            outputs.push(output.clone());
                            emit(NotebookStreamEvent::OutputAppended {
                                session_id: session_id.to_owned(),
                                cell_id: cell_id.to_owned(),
                                output,
                            });
                        }
                        IopubEvent::Ignored => {}
                    }
                }
            }
        }

        sess.info.lock().await.state = NotebookExecutionState::Idle;
        let duration_ms = started.elapsed().as_millis() as u64;
        emit(NotebookStreamEvent::ExecutionFinished {
            session_id: session_id.to_owned(),
            cell_id: cell_id.to_owned(),
            status: reply_status.clone(),
            execution_count: reply_exec_count,
            duration_ms,
        });

        Ok(NotebookExecutionResult {
            session_id: session_id.to_owned(),
            cell_id: cell_id.to_owned(),
            status: reply_status,
            execution_count: reply_exec_count,
            outputs,
            duration_ms,
        })
    }

    /// Requests interruption immediately without waiting for `execute_cell` to finish.
    pub async fn interrupt_kernel(&self, session_id: &str) -> DcResult<bool> {
        let Some(sess) = self.sessions.lock().await.get(session_id).cloned() else {
            return Ok(false);
        };
        let (_id, req) = JupyterMessage::new_request(session_id, "interrupt_request", json!({}));
        if let Ok(frames) = req.encode_frames(&sess.hmac_key) {
            let mut ctrl = sess.control.lock().await;
            let _ =
                tokio::time::timeout(Duration::from_secs(2), ctrl.send_multipart(&frames)).await;
        }
        send_sigint_to_pid(sess.child_pid.load(Ordering::Acquire));
        Ok(true)
    }

    /// Restarts an active kernel session cleanly with a fresh kernel process.
    pub async fn restart_kernel(&self, session_id: &str) -> DcResult<NotebookSessionInfo> {
        let existing = self
            .sessions
            .lock()
            .await
            .remove(session_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Notebook kernel session '{session_id}' not found"),
                )
            })?;

        let (workspace_root, spec, notebook_path) = {
            let info = existing.info.lock().await.clone();
            let _ = shutdown_session_inner(&existing).await;
            (
                PathBuf::from(&info.workspace_root),
                existing.spec.clone(),
                PathBuf::from(&info.notebook_path),
            )
        };

        let restarted =
            spawn_and_connect_kernel(session_id, &workspace_root, spec, &notebook_path).await?;
        let info = restarted.info.lock().await.clone();
        self.sessions
            .lock()
            .await
            .insert(session_id.to_owned(), Arc::new(restarted));
        Ok(info)
    }

    /// Shuts down and removes an active kernel session.
    pub async fn shutdown_kernel(&self, session_id: &str) -> DcResult<bool> {
        let Some(existing) = self.sessions.lock().await.remove(session_id) else {
            return Ok(false);
        };
        let _ = shutdown_session_inner(&existing).await;
        Ok(true)
    }

    /// Best-effort synchronous cleanup invoked during desktop app exit (`RunEvent::Exit`).
    pub fn shutdown_all_sync(&self) {
        if let Ok(mut map) = self.sessions.try_lock() {
            for (_, sess) in map.drain() {
                send_sigint_to_pid(sess.child_pid.load(Ordering::Acquire));
                if let Ok(mut proc) = sess.process.try_lock() {
                    let _ = proc.child.start_kill();
                    let _ = std::fs::remove_file(&proc.connection_file);
                }
            }
        }
    }

    /// Returns the latest status of `session_id`, even while a cell is actively executing.
    pub async fn session_status(&self, session_id: &str) -> Option<NotebookSessionInfo> {
        let sess = self.sessions.lock().await.get(session_id).cloned()?;
        Some(sess.info.lock().await.clone())
    }
}

async fn shutdown_session_inner(sess: &RunningKernelSession) -> DcResult<()> {
    let sid = sess.info.lock().await.session_id.clone();
    let (_id, req) =
        JupyterMessage::new_request(&sid, "shutdown_request", json!({ "restart": false }));
    if let Ok(frames) = req.encode_frames(&sess.hmac_key) {
        let mut ctrl = sess.control.lock().await;
        let _ =
            tokio::time::timeout(Duration::from_millis(500), ctrl.send_multipart(&frames)).await;
    }
    let mut proc = sess.process.lock().await;
    let _ = tokio::time::timeout(Duration::from_secs(2), proc.child.wait()).await;
    let _ = proc.child.kill().await;
    let _ = proc.child.wait().await;
    let _ = std::fs::remove_file(&proc.connection_file);
    sess.info.lock().await.state = NotebookExecutionState::Disconnected;
    Ok(())
}

async fn spawn_and_connect_kernel(
    session_id: &str,
    workspace_root: &Path,
    spec: NotebookKernelSpec,
    notebook_path: &Path,
) -> DcResult<RunningKernelSession> {
    if spec.argv.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Kernel spec argv is empty",
        ));
    }

    let shell_port = allocate_free_loopback_port()?;
    let iopub_port = allocate_free_loopback_port()?;
    let stdin_port = allocate_free_loopback_port()?;
    let control_port = allocate_free_loopback_port()?;
    let hb_port = allocate_free_loopback_port()?;
    let hmac_key = generate_hmac_key_hex()?;

    let conn_cfg = JupyterConnectionFile {
        ip: "127.0.0.1".to_owned(),
        transport: "tcp".to_owned(),
        shell_port,
        iopub_port,
        stdin_port,
        control_port,
        hb_port,
        key: hmac_key.clone(),
        signature_scheme: "hmac-sha256".to_owned(),
    };

    let conn_dir = std::env::temp_dir().join("dev-commander-jupyter");
    std::fs::create_dir_all(&conn_dir).map_err(|err| DcError::from_io(err, &conn_dir))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&conn_dir, std::fs::Permissions::from_mode(0o700));
    }
    let conn_file = conn_dir.join(format!("kernel-{session_id}.json"));
    write_restricted_connection_file(&conn_file, &conn_cfg)?;

    let conn_file_str = conn_file.to_string_lossy().into_owned();
    let program = &spec.argv[0];
    let args: Vec<String> = spec.argv[1..]
        .iter()
        .map(|arg| arg.replace("{connection_file}", &conn_file_str))
        .collect();

    let mut cmd = Command::new(program);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let cwd = notebook_path
        .parent()
        .filter(|p| p.is_dir())
        .unwrap_or(workspace_root);
    if cwd.is_dir() {
        cmd.current_dir(cwd);
    }
    if !spec.env.is_empty() {
        cmd.envs(&spec.env);
    }
    configure_async_hidden_command(&mut cmd);

    let child = cmd.spawn().map_err(|err| {
        let _ = std::fs::remove_file(&conn_file);
        DcError::new(
            DcErrorCode::IoError,
            format!(
                "Failed to spawn Jupyter kernel '{}': {err}",
                spec.display_name
            ),
        )
    })?;
    let pid = child.id().unwrap_or(0);
    // Construct ChildGuard immediately so ANY subsequent error kills the child and deletes conn_file.
    let mut guard = ChildGuard {
        child,
        connection_file: conn_file,
    };

    let connect_deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    let shell_addr = format!("127.0.0.1:{shell_port}");
    let control_addr = format!("127.0.0.1:{control_port}");
    let iopub_addr = format!("127.0.0.1:{iopub_port}");

    let mut shell = connect_with_retry(
        &shell_addr,
        ZmtpSocketType::Dealer,
        &mut guard.child,
        connect_deadline,
    )
    .await?;
    let control = connect_with_retry(
        &control_addr,
        ZmtpSocketType::Dealer,
        &mut guard.child,
        connect_deadline,
    )
    .await?;
    let iopub = connect_with_retry(
        &iopub_addr,
        ZmtpSocketType::Sub,
        &mut guard.child,
        connect_deadline,
    )
    .await?;

    // Brief yield so PUB socket processes the SUB subscription before the first execute_request.
    tokio::time::sleep(Duration::from_millis(40)).await;

    // Verify responsiveness with a `kernel_info_request` handshake.
    let (info_id, info_req) =
        JupyterMessage::new_request(session_id, "kernel_info_request", json!({}));
    let info_frames = info_req.encode_frames(&hmac_key)?;
    shell.send_multipart(&info_frames).await?;
    let reply_frames = tokio::time::timeout(Duration::from_secs(10), shell.recv_multipart())
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                "Timed out waiting for kernel_info_reply from Jupyter kernel",
            )
        })??;
    let reply = JupyterMessage::decode_frames(&reply_frames, &hmac_key)?;
    if reply.msg_type() != "kernel_info_reply" || reply.parent_msg_id() != Some(info_id.as_str()) {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Unexpected kernel handshake reply: {}", reply.msg_type()),
        ));
    }

    let info = NotebookSessionInfo {
        session_id: session_id.to_owned(),
        kernel_id: spec.id.clone(),
        kernel_name: spec.name.clone(),
        display_name: spec.display_name.clone(),
        language: spec.language.clone(),
        notebook_path: notebook_path.to_string_lossy().into_owned(),
        workspace_root: workspace_root.to_string_lossy().into_owned(),
        state: NotebookExecutionState::Idle,
        execution_count: 0,
    };

    let (shell_tx, shell_rx) = shell.into_channel();
    let (_iopub_tx, iopub_rx) = iopub.into_channel();

    Ok(RunningKernelSession {
        info: Mutex::new(info),
        spec,
        hmac_key,
        child_pid: AtomicU32::new(pid),
        control: Mutex::new(control),
        exec: Mutex::new(ExecTransport {
            shell_tx,
            shell_rx,
            _iopub_tx,
            iopub_rx,
        }),
        process: Mutex::new(guard),
    })
}

async fn connect_with_retry(
    addr: &str,
    socket_type: ZmtpSocketType,
    child: &mut Child,
    deadline: tokio::time::Instant,
) -> DcResult<ZmtpConnection> {
    let mut last_err = None;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Jupyter kernel exited prematurely before connecting (status: {status})"),
            ));
        }
        match ZmtpConnection::connect(addr, socket_type).await {
            Ok(conn) => return Ok(conn),
            Err(err) => {
                last_err = Some(err);
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Timed out connecting to Jupyter kernel at {addr}"),
        )
    }))
}

fn allocate_free_loopback_port() -> DcResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to allocate free loopback port for Jupyter kernel: {err}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("local_addr failed: {err}")))?
        .port();
    drop(listener);
    Ok(port)
}

fn write_restricted_connection_file(path: &Path, cfg: &JupyterConnectionFile) -> DcResult<()> {
    let bytes = serde_json::to_vec_pretty(cfg).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize Jupyter connection file: {err}"),
        )
    })?;
    std::fs::write(path, &bytes).map_err(|err| DcError::from_io(err, path))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
    Ok(())
}

#[cfg(unix)]
fn send_sigint_to_pid(pid: u32) {
    if pid > 0
        && let Ok(pid_i32) = i32::try_from(pid)
    {
        // SAFETY: `pid_i32` is a live child process PID owned by this process; sending SIGINT
        // matches Jupyter's standard interrupt_mode="signal".
        unsafe {
            libc::kill(pid_i32, libc::SIGINT);
        }
    }
}

#[cfg(not(unix))]
fn send_sigint_to_pid(_pid: u32) {}

#[cfg(windows)]
fn configure_async_hidden_command(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_async_hidden_command(_cmd: &mut Command) {}
