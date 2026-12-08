//! ACP v1 Client Engine built on the official `agent-client-protocol` Rust SDK.
//!
//! Manages a persistent JSON-RPC 2.0 connection over `ByteStreams` + `AcpChildProcess`,
//! handling all ACP v1 notifications (`session/update`), reverse requests (`fs/*`,
//! `terminal/*`, `session/request_permission`), session setup (`initialize`,
//! `session/new`, `session/load`), prompts (`session/prompt` with `ContentBlock`s),
//! cancellation (`session/cancel`), mode switches (`session/set_mode`), and config
//! option updates (`session/set_config_option`).

use crate::host::{
    AcpHost, build_acp_diff_item, handle_read_text_file, handle_write_text_file,
    validate_acp_file_access,
};
use crate::mcp_bridge::{IdeMcpServerEndpoint, build_acp_mcp_servers};
use crate::models::{
    AcpAgentDescriptor, AcpAvailableCommand, AcpConfigChoice, AcpConfigOption,
    AcpDefaultMcpSettings, AcpEvent, AcpPermissionDecision, AcpPermissionOptionDto,
    AcpPermissionRequestDto, AcpPlanStepDto, AcpPromptAttachment, AcpPromptAttachmentKind,
    AcpPromptTurnResult, AcpSessionInfo, AcpSessionMode, AcpSessionStatus, AcpToolCallDto,
    AcpToolLocationDto, AcpUsageSnapshot,
};
use crate::process::AcpChildProcess;
use crate::terminal::AcpTerminalManager;
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AvailableCommandInput, CancelNotification, ClientCapabilities, ContentBlock,
    CreateTerminalRequest, CreateTerminalResponse, EmbeddedResource, EmbeddedResourceResource,
    FileSystemCapabilities, ImageContent, Implementation, InitializeRequest, KillTerminalRequest,
    KillTerminalResponse, LoadSessionRequest, NewSessionRequest, PermissionOptionKind,
    PlanCapabilities, PlanEntryPriority, PlanEntryStatus, PlanUpdateContent, PromptRequest,
    ReadTextFileRequest, ReadTextFileResponse, ReleaseTerminalRequest, ReleaseTerminalResponse,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse, ResourceLink,
    SelectedPermissionOutcome, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectOptions, SessionId, SessionNotification,
    SessionUpdate, SetSessionConfigOptionRequest, SetSessionModeRequest, StopReason,
    TerminalExitStatus, TerminalOutputRequest, TerminalOutputResponse, TextContent,
    TextResourceContents, ToolCall, ToolCallContent, ToolCallStatus, ToolKind, UsageUpdate,
    WaitForTerminalExitRequest, WaitForTerminalExitResponse, WriteTextFileRequest,
    WriteTextFileResponse,
};
use agent_client_protocol::{Agent, ByteStreams, Client, ConnectTo};
use dc_ai::McpServerConfig;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

const EVENT_CHANNEL_CAPACITY: usize = 512;

/// Parameters used to launch (or restart) an [`AcpSession`].
#[derive(Clone)]
pub struct AcpSessionLaunchConfig {
    pub session_id: String,
    pub agent: AcpAgentDescriptor,
    pub workspace_root: PathBuf,
    pub resume_acp_session_id: Option<String>,
    pub extra_env: BTreeMap<String, String>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub ide_mcp_endpoint: Option<IdeMcpServerEndpoint>,
    pub mcp_policy: AcpDefaultMcpSettings,
}

enum SessionCommand {
    Prompt {
        blocks: Vec<ContentBlock>,
        reply: oneshot::Sender<DcResult<AcpPromptTurnResult>>,
    },
    Cancel {
        reply: oneshot::Sender<DcResult<()>>,
    },
    SetMode {
        mode_id: String,
        reply: oneshot::Sender<DcResult<AcpSessionInfo>>,
    },
    SetConfigOption {
        config_id: String,
        value: SessionConfigOptionValue,
        reply: oneshot::Sender<DcResult<Vec<AcpConfigOption>>>,
    },
    Shutdown,
}

struct SessionSharedState {
    info: StdMutex<AcpSessionInfo>,
    tool_calls: StdMutex<HashMap<String, ToolCall>>,
    recent_written_diffs: StdMutex<HashMap<String, String>>,
    pending_permissions: AsyncMutex<HashMap<String, oneshot::Sender<AcpPermissionDecision>>>,
    next_perm_id: AtomicU64,
    terminals: Arc<AcpTerminalManager>,
    events_tx: broadcast::Sender<AcpEvent>,
    process: Arc<AcpChildProcess>,
}

impl SessionSharedState {
    fn emit(&self, event: AcpEvent) {
        let _ = self.events_tx.send(event);
    }

    fn set_status(&self, status: AcpSessionStatus, detail: Option<String>) {
        let session_id = {
            let mut info = self.info.lock().unwrap_or_else(|e| e.into_inner());
            info.status = status;
            info.stderr_tail = self.process.stderr_tail();
            info.session_id.clone()
        };
        self.emit(AcpEvent::SessionStateChanged {
            session_id,
            status,
            detail,
        });
    }

    fn snapshot_info(&self) -> AcpSessionInfo {
        let mut info = self.info.lock().unwrap_or_else(|e| e.into_inner()).clone();
        info.stderr_tail = self.process.stderr_tail();
        info
    }

    async fn cancel_all_pending_permissions(&self) {
        let senders: Vec<oneshot::Sender<AcpPermissionDecision>> = {
            let mut guard = self.pending_permissions.lock().await;
            guard.drain().map(|(_, tx)| tx).collect()
        };
        for tx in senders {
            let _ = tx.send(AcpPermissionDecision::Cancelled);
        }
    }
}

/// Live handle to one connected ACP v1 agent session.
pub struct AcpSession {
    launch_config: AcpSessionLaunchConfig,
    host: Arc<dyn AcpHost>,
    shared: Arc<SessionSharedState>,
    cmd_tx: mpsc::Sender<SessionCommand>,
    driver_task: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
}

impl AcpSession {
    /// Spawns the ACP agent subprocess, performs the `initialize` handshake and
    /// `session/new` (or `session/load`), and starts streaming updates.
    pub async fn start(
        config: AcpSessionLaunchConfig,
        host: Arc<dyn AcpHost>,
    ) -> DcResult<(Self, broadcast::Receiver<AcpEvent>)> {
        if !host.is_workspace_trusted(&config.workspace_root) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Cannot start ACP agent in Restricted Mode (workspace is not trusted).",
                &config.workspace_root,
            ));
        }

        let ws_for_canon = config.workspace_root.clone();
        let workspace_canon = tokio::task::spawn_blocking(move || {
            std::fs::canonicalize(&ws_for_canon).unwrap_or(ws_for_canon)
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;

        let (events_tx, events_rx) = broadcast::channel(EVENT_CHANNEL_CAPACITY);

        let mut merged_env = config.agent.env.clone();
        merged_env.extend(config.extra_env.clone());

        let stderr_tx = events_tx.clone();
        let stderr_session_id = config.session_id.clone();
        let (child_proc, stdin, stdout) = AcpChildProcess::spawn(
            &config.agent.command,
            &config.agent.args,
            &merged_env,
            &workspace_canon,
            move |line| {
                let _ = stderr_tx.send(AcpEvent::StderrLine {
                    session_id: stderr_session_id.clone(),
                    line,
                });
            },
        )?;
        let process = Arc::new(child_proc);

        let initial_info = AcpSessionInfo {
            session_id: config.session_id.clone(),
            acp_session_id: String::new(),
            agent_id: config.agent.id.clone(),
            agent_name: config.agent.name.clone(),
            agent_version: config.agent.version.clone(),
            workspace_root: workspace_canon.to_string_lossy().into_owned(),
            status: AcpSessionStatus::Connecting,
            modes: Vec::new(),
            current_mode_id: None,
            config_options: Vec::new(),
            available_commands: Vec::new(),
            supports_load_session: false,
            supports_embedded_context: false,
            supports_image: false,
            forwarded_mcp_servers: Vec::new(),
            stderr_tail: Vec::new(),
        };

        let terminals = Arc::new(AcpTerminalManager::new(
            workspace_canon.clone(),
            host.pty_manager(),
        ));

        let shared = Arc::new(SessionSharedState {
            info: StdMutex::new(initial_info),
            tool_calls: StdMutex::new(HashMap::new()),
            recent_written_diffs: StdMutex::new(HashMap::new()),
            pending_permissions: AsyncMutex::new(HashMap::new()),
            next_perm_id: AtomicU64::new(1),
            terminals,
            events_tx: events_tx.clone(),
            process: Arc::clone(&process),
        });

        let (cmd_tx, cmd_rx) = mpsc::channel::<SessionCommand>(64);
        let (ready_tx, ready_rx) = oneshot::channel::<DcResult<AcpSessionInfo>>();

        let driver_shared = Arc::clone(&shared);
        let driver_host = Arc::clone(&host);
        let driver_config = config.clone();
        let driver_workspace = workspace_canon.clone();

        let transport = ByteStreams::new(stdin.compat_write(), stdout.compat());

        let driver_task = tokio::spawn(async move {
            let mut ready_tx = Some(ready_tx);
            let run_result = run_acp_connection(
                transport,
                driver_config,
                driver_workspace,
                driver_host,
                Arc::clone(&driver_shared),
                cmd_rx,
                &mut ready_tx,
            )
            .await;

            driver_shared.cancel_all_pending_permissions().await;
            driver_shared.terminals.release_all();

            match run_result {
                Ok(()) => {
                    let current = driver_shared.snapshot_info().status;
                    if !matches!(
                        current,
                        AcpSessionStatus::Exited | AcpSessionStatus::Crashed
                    ) {
                        driver_shared.set_status(AcpSessionStatus::Exited, None);
                    }
                }
                Err(err) => {
                    let tail = driver_shared.process.stderr_tail();
                    let detail = if tail.is_empty() {
                        err.message.clone()
                    } else {
                        let snippet: Vec<&str> = tail
                            .iter()
                            .rev()
                            .take(6)
                            .rev()
                            .map(String::as_str)
                            .collect();
                        format!("{} | stderr: {}", err.message, snippet.join(" / "))
                    };
                    if let Some(tx) = ready_tx.take() {
                        let _ = tx.send(Err(DcError::new(err.code, detail.clone())));
                    }
                    driver_shared.set_status(AcpSessionStatus::Crashed, Some(detail.clone()));
                    let sid = driver_shared.snapshot_info().session_id;
                    driver_shared.emit(AcpEvent::Error {
                        session_id: sid,
                        message: detail,
                    });
                }
            }
        });

        let info = match ready_rx.await {
            Ok(Ok(info)) => info,
            Ok(Err(err)) => {
                process.shutdown().await;
                return Err(err);
            }
            Err(_) => {
                process.shutdown().await;
                let tail = process.stderr_tail();
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "ACP agent terminated during startup. stderr: {}",
                        tail.join(" | ")
                    ),
                ));
            }
        };

        // Ensure snapshot reflects initialized session info
        {
            let mut guard = shared.info.lock().unwrap_or_else(|e| e.into_inner());
            *guard = info;
        }

        Ok((
            Self {
                launch_config: config,
                host,
                shared,
                cmd_tx,
                driver_task: AsyncMutex::new(Some(driver_task)),
            },
            events_rx,
        ))
    }

    pub fn info(&self) -> AcpSessionInfo {
        self.shared.snapshot_info()
    }

    pub fn launch_config(&self) -> &AcpSessionLaunchConfig {
        &self.launch_config
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AcpEvent> {
        self.shared.events_tx.subscribe()
    }

    /// Sends a user prompt with optional context attachments / `@path` mentions.
    pub async fn send_prompt(
        &self,
        prompt: &str,
        attachments: &[AcpPromptAttachment],
    ) -> DcResult<AcpPromptTurnResult> {
        let info = self.info();
        if matches!(
            info.status,
            AcpSessionStatus::Crashed | AcpSessionStatus::Exited
        ) {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "ACP agent process is not running. Restart the session to continue.",
            ));
        }

        {
            self.shared
                .recent_written_diffs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }

        let host_for_blocks = Arc::clone(&self.host);
        let ws_for_blocks = self.launch_config.workspace_root.clone();
        let prompt_owned = prompt.to_string();
        let attachments_owned = attachments.to_vec();
        let supports_embedded = info.supports_embedded_context;
        let supports_image = info.supports_image;

        let blocks = tokio::task::spawn_blocking(move || {
            build_prompt_content_blocks(
                host_for_blocks.as_ref(),
                &ws_for_blocks,
                &prompt_owned,
                &attachments_owned,
                supports_embedded,
                supports_image,
            )
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))??;

        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCommand::Prompt {
                blocks,
                reply: reply_tx,
            })
            .await
            .map_err(|_| {
                DcError::new(
                    DcErrorCode::IoError,
                    "ACP session channel closed (agent disconnected).",
                )
            })?;

        reply_rx.await.map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                "ACP agent disconnected before completing prompt turn.",
            )
        })?
    }

    /// Cancels the in-flight prompt turn via `session/cancel` and cancels all pending permissions.
    pub async fn cancel(&self) -> DcResult<()> {
        self.shared.cancel_all_pending_permissions().await;
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .cmd_tx
            .send(SessionCommand::Cancel { reply: reply_tx })
            .await
            .is_err()
        {
            return Ok(());
        }
        reply_rx.await.unwrap_or(Ok(()))
    }

    /// Delivers the user's permission choice to a pending `session/request_permission` call.
    pub async fn respond_permission(
        &self,
        request_id: &str,
        decision: AcpPermissionDecision,
    ) -> bool {
        let tx = {
            let mut guard = self.shared.pending_permissions.lock().await;
            guard.remove(request_id)
        };
        if let Some(sender) = tx {
            sender.send(decision).is_ok()
        } else {
            false
        }
    }

    /// Switches the active session mode via `session/set_mode`.
    pub async fn set_mode(&self, mode_id: String) -> DcResult<AcpSessionInfo> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCommand::SetMode {
                mode_id,
                reply: reply_tx,
            })
            .await
            .map_err(|_| DcError::new(DcErrorCode::IoError, "ACP session closed"))?;
        reply_rx
            .await
            .map_err(|_| DcError::new(DcErrorCode::IoError, "ACP session dropped"))?
    }

    /// Updates a session configuration option (e.g. model) via `session/set_config_option`.
    pub async fn set_config_option(
        &self,
        config_id: String,
        value: String,
        is_boolean: Option<bool>,
    ) -> DcResult<Vec<AcpConfigOption>> {
        let typed_val = if is_boolean == Some(true) {
            SessionConfigOptionValue::boolean(value.eq_ignore_ascii_case("true"))
        } else {
            SessionConfigOptionValue::value_id(value)
        };
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCommand::SetConfigOption {
                config_id,
                value: typed_val,
                reply: reply_tx,
            })
            .await
            .map_err(|_| DcError::new(DcErrorCode::IoError, "ACP session closed"))?;
        reply_rx
            .await
            .map_err(|_| DcError::new(DcErrorCode::IoError, "ACP session dropped"))?
    }

    /// Stops the ACP session cleanly, terminating its process group and releasing all terminals.
    pub async fn stop(&self) {
        self.shared.cancel_all_pending_permissions().await;
        let _ = self.cmd_tx.send(SessionCommand::Shutdown).await;
        self.shared.terminals.release_all();
        self.shared.process.shutdown().await;
        if let Some(handle) = self.driver_task.lock().await.take() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
        }
        self.shared.set_status(AcpSessionStatus::Exited, None);
    }

    /// Best-effort synchronous force-teardown for app exit / `Drop` paths.
    pub fn kill_sync(&self) {
        self.shared.terminals.release_all();
        self.shared.process.kill_sync();
        if let Ok(mut guard) = self.driver_task.try_lock()
            && let Some(handle) = guard.take()
        {
            handle.abort();
        }
    }
}

async fn run_acp_connection<T>(
    transport: T,
    config: AcpSessionLaunchConfig,
    workspace_root: PathBuf,
    host: Arc<dyn AcpHost>,
    shared: Arc<SessionSharedState>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
    ready_tx: &mut Option<oneshot::Sender<DcResult<AcpSessionInfo>>>,
) -> DcResult<()>
where
    T: ConnectTo<Client> + 'static,
{
    let notif_shared = Arc::clone(&shared);
    let notif_ws = workspace_root.clone();
    let notif_host = Arc::clone(&host);

    let read_host = Arc::clone(&host);
    let read_ws = workspace_root.clone();

    let write_host = Arc::clone(&host);
    let write_ws = workspace_root.clone();
    let write_shared = Arc::clone(&shared);

    let term_create_host = Arc::clone(&host);
    let term_create_shared = Arc::clone(&shared);
    let term_output_shared = Arc::clone(&shared);
    let term_wait_shared = Arc::clone(&shared);
    let term_kill_shared = Arc::clone(&shared);
    let term_release_shared = Arc::clone(&shared);

    let perm_host = Arc::clone(&host);
    let perm_shared = Arc::clone(&shared);

    let setup_shared = Arc::clone(&shared);
    let setup_config = config.clone();
    let setup_ws = workspace_root.clone();

    // Transfer ready_tx into the connect_with closure via a Mutex<Option<_>> so we can also
    // recover on transport errors outside the closure.
    let ready_slot = Arc::new(StdMutex::new(ready_tx.take()));
    let ready_slot_inner = Arc::clone(&ready_slot);

    let conn_result = Client
        .v1()
        .name("dev-commander")
        .on_receive_notification(
            async move |notification: SessionNotification, _cx| {
                let shared = Arc::clone(&notif_shared);
                let ws = notif_ws.clone();
                let host = Arc::clone(&notif_host);
                let update = notification.update;
                if matches!(
                    update,
                    SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_)
                ) {
                    let _ = tokio::task::spawn_blocking(move || {
                        handle_session_update(&shared, host.as_ref(), &ws, update);
                    })
                    .await;
                } else {
                    handle_session_update(&shared, host.as_ref(), &ws, update);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: ReadTextFileRequest, responder, cx| {
                let host = Arc::clone(&read_host);
                let ws = read_ws.clone();
                let _ = cx.spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        handle_read_text_file(host.as_ref(), &ws, &req.path, req.line, req.limit)
                    })
                    .await;
                    match result {
                        Ok(Ok(content)) => {
                            let _ = responder.respond(ReadTextFileResponse::new(content));
                        }
                        Ok(Err(dc_err)) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                        Err(join_err) => {
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(join_err.to_string()),
                            );
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: WriteTextFileRequest, responder, cx| {
                let host = Arc::clone(&write_host);
                let ws = write_ws.clone();
                let shared = Arc::clone(&write_shared);
                let _ = cx.spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        handle_write_text_file(host.as_ref(), &ws, &req.path, &req.content, None)
                    })
                    .await;
                    match result {
                        Ok(Ok(diff_item)) => {
                            {
                                shared
                                    .recent_written_diffs
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .insert(diff_item.rel_path.clone(), diff_item.new_text.clone());
                            }
                            let sid = shared.snapshot_info().session_id;
                            shared.emit(AcpEvent::FileLocationTouched {
                                session_id: sid.clone(),
                                path: diff_item.path.clone(),
                                rel_path: diff_item.rel_path.clone(),
                                line: Some(1),
                            });
                            shared.emit(AcpEvent::DiffReported {
                                session_id: sid,
                                diff: diff_item,
                            });
                            let _ = responder.respond(WriteTextFileResponse::new());
                        }
                        Ok(Err(dc_err)) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                        Err(join_err) => {
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(join_err.to_string()),
                            );
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: CreateTerminalRequest, responder, cx| {
                let host = Arc::clone(&term_create_host);
                let shared = Arc::clone(&term_create_shared);
                let _ = cx.spawn(async move {
                    let env: BTreeMap<String, String> =
                        req.env.into_iter().map(|e| (e.name, e.value)).collect();
                    let out_shared = Arc::clone(&shared);
                    let sid = shared.snapshot_info().session_id;
                    let shared_for_create = Arc::clone(&shared);
                    let cmd = req.command;
                    let args = req.args;
                    let cwd = req.cwd;
                    let byte_limit = req.output_byte_limit;
                    let result = tokio::task::spawn_blocking(move || {
                        shared_for_create.terminals.create(
                            host.as_ref(),
                            cmd,
                            args,
                            env,
                            cwd.as_deref(),
                            byte_limit,
                            move |tid, chunk, exited, exit_code| {
                                out_shared.emit(AcpEvent::TerminalOutput {
                                    session_id: sid.clone(),
                                    terminal_id: tid.to_string(),
                                    output: chunk.to_string(),
                                    exited,
                                    exit_code,
                                });
                            },
                        )
                    })
                    .await
                    .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))
                    .and_then(|inner| inner);
                    match result {
                        Ok(tid) => {
                            let _ = responder.respond(CreateTerminalResponse::new(tid));
                        }
                        Err(dc_err) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: TerminalOutputRequest, responder, _cx| match term_output_shared
                .terminals
                .output(req.terminal_id.0.as_ref())
            {
                Ok(snap) => {
                    let mut resp = TerminalOutputResponse::new(snap.output, snap.truncated);
                    if let Some(exit) = snap.exit_status {
                        let mut st = TerminalExitStatus::new();
                        if let Some(code) = exit.exit_code {
                            st = st.exit_code(code);
                        }
                        if let Some(sig) = exit.signal {
                            st = st.signal(sig);
                        }
                        resp = resp.exit_status(st);
                    }
                    responder.respond(resp)
                }
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: WaitForTerminalExitRequest, responder, cx| {
                let shared = Arc::clone(&term_wait_shared);
                let _ = cx.spawn(async move {
                    match shared
                        .terminals
                        .wait_for_exit(req.terminal_id.0.as_ref())
                        .await
                    {
                        Ok(exit) => {
                            let mut st = TerminalExitStatus::new();
                            if let Some(code) = exit.exit_code {
                                st = st.exit_code(code);
                            }
                            if let Some(sig) = exit.signal {
                                st = st.signal(sig);
                            }
                            let _ = responder.respond(WaitForTerminalExitResponse::new(st));
                        }
                        Err(dc_err) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: KillTerminalRequest, responder, _cx| match term_kill_shared
                .terminals
                .kill(req.terminal_id.0.as_ref())
            {
                Ok(()) => responder.respond(KillTerminalResponse::new()),
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: ReleaseTerminalRequest, responder, _cx| match term_release_shared
                .terminals
                .release(req.terminal_id.0.as_ref())
            {
                Ok(()) => responder.respond(ReleaseTerminalResponse::new()),
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: RequestPermissionRequest, responder, cx| {
                let host = Arc::clone(&perm_host);
                let shared = Arc::clone(&perm_shared);
                let _ = cx.spawn(async move {
                    let req_num = shared.next_perm_id.fetch_add(1, Ordering::Relaxed);
                    let request_id = format!("acp-perm-{req_num}");
                    let session_id = shared.snapshot_info().session_id;

                    let dto = AcpPermissionRequestDto {
                        request_id: request_id.clone(),
                        session_id: session_id.clone(),
                        tool_call_id: req.tool_call.tool_call_id.to_string(),
                        title: req
                            .tool_call
                            .fields
                            .title
                            .clone()
                            .unwrap_or_else(|| "Agent tool permission".to_string()),
                        tool_name: req.tool_call.fields.name.clone(),
                        kind: req
                            .tool_call
                            .fields
                            .kind
                            .map(tool_kind_label)
                            .unwrap_or_else(|| "other".to_string()),
                        preview: req
                            .tool_call
                            .fields
                            .raw_input
                            .as_ref()
                            .and_then(|v| serde_json::to_string_pretty(v).ok()),
                        options: req
                            .options
                            .iter()
                            .map(|opt| AcpPermissionOptionDto {
                                option_id: opt.option_id.to_string(),
                                name: opt.name.clone(),
                                kind: permission_kind_label(opt.kind).to_string(),
                            })
                            .collect(),
                    };

                    shared.set_status(
                        AcpSessionStatus::AwaitingPermission,
                        Some(dto.title.clone()),
                    );
                    shared.emit(AcpEvent::PermissionRequested {
                        session_id: session_id.clone(),
                        request: dto.clone(),
                    });

                    let (ui_tx, ui_rx) = oneshot::channel();
                    {
                        let mut guard = shared.pending_permissions.lock().await;
                        guard.insert(request_id.clone(), ui_tx);
                    }

                    // Race direct UI response (via `respond_permission`) with host callback.
                    let host_fut = host.request_permission(dto);
                    let decision = tokio::select! {
                        res = ui_rx => res.unwrap_or(AcpPermissionDecision::Cancelled),
                        host_dec = host_fut => host_dec,
                    };

                    {
                        let mut guard = shared.pending_permissions.lock().await;
                        guard.remove(&request_id);
                    }

                    shared.set_status(AcpSessionStatus::Running, None);

                    let response = match decision {
                        AcpPermissionDecision::Selected { option_id } => {
                            RequestPermissionResponse::new(RequestPermissionOutcome::Selected(
                                SelectedPermissionOutcome::new(option_id),
                            ))
                        }
                        AcpPermissionDecision::Cancelled => {
                            RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)
                        }
                    };
                    let _ = responder.respond(response);
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, |connection: ConnectionTo<Agent>| async move {
            // 1. Handshake: `initialize`
            let caps = ClientCapabilities::new()
                .fs(FileSystemCapabilities::new()
                    .read_text_file(true)
                    .write_text_file(true))
                .terminal(true)
                .plan(PlanCapabilities::new());

            let init_req = InitializeRequest::new(ProtocolVersion::V1)
                .client_capabilities(caps)
                .client_info(
                    Implementation::new("dev-commander", env!("CARGO_PKG_VERSION"))
                        .title("Dev Commander"),
                );

            let init_resp = connection
                .send_request(init_req)
                .block_task()
                .await
                .map_err(|err| {
                    agent_client_protocol::Error::internal_error()
                        .data(format!("ACP initialize failed: {err}"))
                })?;

            // 2. Build MCP servers respecting agent's advertised capabilities
            let (mcp_servers, forwarded_mcp_names) = build_acp_mcp_servers(
                &setup_config.mcp_servers,
                setup_config.ide_mcp_endpoint.as_ref(),
                &setup_config.mcp_policy,
                &init_resp.agent_capabilities.mcp_capabilities,
            );

            // 3. Session creation (`session/load` if requested & supported, else `session/new`)
            let (acp_session_id, modes_state, config_options) = if let Some(resume_id) =
                setup_config.resume_acp_session_id.clone()
                && init_resp.agent_capabilities.load_session
            {
                let load_req = LoadSessionRequest::new(resume_id.clone(), setup_ws.clone())
                    .mcp_servers(mcp_servers);
                let load_resp = connection.send_request(load_req).block_task().await?;
                (
                    SessionId::new(resume_id),
                    load_resp.modes,
                    load_resp.config_options,
                )
            } else {
                let new_req = NewSessionRequest::new(setup_ws.clone()).mcp_servers(mcp_servers);
                let new_resp = connection.send_request(new_req).block_task().await?;
                (new_resp.session_id, new_resp.modes, new_resp.config_options)
            };

            let mapped_modes: Vec<AcpSessionMode> = modes_state
                .as_ref()
                .map(|m| {
                    m.available_modes
                        .iter()
                        .map(|mode| AcpSessionMode {
                            id: mode.id.to_string(),
                            name: mode.name.clone(),
                            description: mode.description.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let current_mode_id = modes_state.as_ref().map(|m| m.current_mode_id.to_string());
            let mapped_config_opts = config_options
                .as_deref()
                .map(map_config_options)
                .unwrap_or_default();

            let ready_info = {
                let mut info = setup_shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.acp_session_id = acp_session_id.to_string();
                if let Some(ai) = init_resp.agent_info.as_ref() {
                    if let Some(title) = ai.title.as_deref().filter(|t| !t.is_empty()) {
                        info.agent_name = title.to_string();
                    }
                    info.agent_version = Some(ai.version.clone());
                }
                info.status = AcpSessionStatus::Ready;
                info.modes = mapped_modes;
                info.current_mode_id = current_mode_id;
                info.config_options = mapped_config_opts;
                info.supports_load_session = init_resp.agent_capabilities.load_session;
                info.supports_embedded_context = init_resp
                    .agent_capabilities
                    .prompt_capabilities
                    .embedded_context;
                info.supports_image = init_resp.agent_capabilities.prompt_capabilities.image;
                info.forwarded_mcp_servers = forwarded_mcp_names;
                info.stderr_tail = setup_shared.process.stderr_tail();
                info.clone()
            };

            setup_shared.emit(AcpEvent::SessionStateChanged {
                session_id: ready_info.session_id.clone(),
                status: AcpSessionStatus::Ready,
                detail: None,
            });

            if let Some(tx) = ready_slot_inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = tx.send(Ok(ready_info));
            }

            // 4. Command loop driving prompts, cancellations, mode/config switches concurrently.
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    SessionCommand::Prompt { blocks, reply } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        shared.set_status(AcpSessionStatus::Running, None);
                        tokio::spawn(async move {
                            let req = PromptRequest::new(sid, blocks);
                            let res = cx.send_request(req).block_task().await;
                            shared.cancel_all_pending_permissions().await;
                            let local_sid = shared.snapshot_info().session_id;
                            match res {
                                Ok(resp) => {
                                    let stop_reason =
                                        stop_reason_label(resp.stop_reason).to_string();
                                    shared.set_status(AcpSessionStatus::Ready, None);
                                    shared.emit(AcpEvent::TurnCompleted {
                                        session_id: local_sid.clone(),
                                        stop_reason: stop_reason.clone(),
                                        usage: None,
                                    });
                                    let _ = reply.send(Ok(AcpPromptTurnResult {
                                        session_id: local_sid,
                                        stop_reason,
                                        usage: None,
                                    }));
                                }
                                Err(err) => {
                                    let msg = format!("ACP prompt failed: {err}");
                                    shared.set_status(AcpSessionStatus::Error, Some(msg.clone()));
                                    shared.emit(AcpEvent::Error {
                                        session_id: local_sid,
                                        message: msg.clone(),
                                    });
                                    let _ =
                                        reply.send(Err(DcError::new(DcErrorCode::IoError, msg)));
                                }
                            }
                        });
                    }
                    SessionCommand::Cancel { reply } => {
                        let res = connection
                            .send_notification(CancelNotification::new(acp_session_id.clone()))
                            .map_err(|err| {
                                DcError::new(
                                    DcErrorCode::IoError,
                                    format!("ACP session/cancel failed: {err}"),
                                )
                            });
                        let _ = reply.send(res);
                    }
                    SessionCommand::SetMode { mode_id, reply } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        tokio::spawn(async move {
                            let res = cx
                                .send_request(SetSessionModeRequest::new(sid, mode_id.clone()))
                                .block_task()
                                .await;
                            match res {
                                Ok(_) => {
                                    let info = {
                                        let mut guard =
                                            shared.info.lock().unwrap_or_else(|e| e.into_inner());
                                        guard.current_mode_id = Some(mode_id);
                                        guard.clone()
                                    };
                                    shared.emit(AcpEvent::ModesUpdated {
                                        session_id: info.session_id.clone(),
                                        modes: info.modes.clone(),
                                        current_mode_id: info.current_mode_id.clone(),
                                    });
                                    let _ = reply.send(Ok(info));
                                }
                                Err(err) => {
                                    let _ = reply.send(Err(DcError::new(
                                        DcErrorCode::IoError,
                                        format!("ACP session/set_mode failed: {err}"),
                                    )));
                                }
                            }
                        });
                    }
                    SessionCommand::SetConfigOption {
                        config_id,
                        value,
                        reply,
                    } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        tokio::spawn(async move {
                            let res = cx
                                .send_request(SetSessionConfigOptionRequest::new(
                                    sid, config_id, value,
                                ))
                                .block_task()
                                .await;
                            match res {
                                Ok(resp) => {
                                    let mapped = map_config_options(&resp.config_options);
                                    let local_sid = {
                                        let mut guard =
                                            shared.info.lock().unwrap_or_else(|e| e.into_inner());
                                        guard.config_options = mapped.clone();
                                        guard.session_id.clone()
                                    };
                                    shared.emit(AcpEvent::ConfigOptionsUpdated {
                                        session_id: local_sid,
                                        config_options: mapped.clone(),
                                    });
                                    let _ = reply.send(Ok(mapped));
                                }
                                Err(err) => {
                                    let _ = reply.send(Err(DcError::new(
                                        DcErrorCode::IoError,
                                        format!("ACP session/set_config_option failed: {err}"),
                                    )));
                                }
                            }
                        });
                    }
                    SessionCommand::Shutdown => {
                        break;
                    }
                }
            }

            Ok(())
        })
        .await;

    // Restore ready_tx if it wasn't consumed inside the closure so caller gets the exact error.
    if let Some(tx) = ready_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        *ready_tx = Some(tx);
    }

    conn_result.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("ACP connection closed unexpectedly: {err}"),
        )
    })
}

fn handle_session_update(
    shared: &SessionSharedState,
    host: &dyn AcpHost,
    workspace_root: &Path,
    update: SessionUpdate,
) {
    let session_id = shared.snapshot_info().session_id;
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            if let Some(text) = extract_content_block_text(&chunk.content) {
                shared.emit(AcpEvent::MessageDelta { session_id, text });
            }
        }
        SessionUpdate::AgentThoughtChunk(chunk) => {
            if let Some(text) = extract_content_block_text(&chunk.content) {
                shared.emit(AcpEvent::ThoughtDelta { session_id, text });
            }
        }
        SessionUpdate::Plan(plan) => {
            let steps: Vec<AcpPlanStepDto> = plan
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| AcpPlanStepDto {
                    id: format!("acp-plan-{}", i + 1),
                    content: e.content.clone(),
                    priority: plan_priority_label(&e.priority).to_string(),
                    status: plan_status_label(&e.status).to_string(),
                })
                .collect();
            shared.emit(AcpEvent::PlanUpdated { session_id, steps });
        }
        SessionUpdate::PlanUpdate(plan_upd) => {
            let steps = match plan_upd.plan {
                PlanUpdateContent::Items(items) => items
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| AcpPlanStepDto {
                        id: format!("{}-{}", items.plan_id, i + 1),
                        content: e.content.clone(),
                        priority: plan_priority_label(&e.priority).to_string(),
                        status: plan_status_label(&e.status).to_string(),
                    })
                    .collect(),
                PlanUpdateContent::Markdown(md) => vec![AcpPlanStepDto {
                    id: md.plan_id.to_string(),
                    content: md.content,
                    priority: "medium".to_string(),
                    status: "in_progress".to_string(),
                }],
                _ => Vec::new(),
            };
            shared.emit(AcpEvent::PlanUpdated { session_id, steps });
        }
        SessionUpdate::PlanRemoved(_) => {
            shared.emit(AcpEvent::PlanUpdated {
                session_id,
                steps: Vec::new(),
            });
        }
        SessionUpdate::ToolCall(tc) => {
            let dto = map_tool_call(&tc, host, workspace_root);
            {
                let mut calls = shared.tool_calls.lock().unwrap_or_else(|e| e.into_inner());
                calls.insert(tc.tool_call_id.to_string(), tc);
            }
            emit_tool_call_side_effects(shared, &session_id, &dto);
            shared.emit(AcpEvent::ToolCall {
                session_id,
                call: dto,
            });
        }
        SessionUpdate::ToolCallUpdate(upd) => {
            let dto = {
                let mut calls = shared.tool_calls.lock().unwrap_or_else(|e| e.into_inner());
                let key = upd.tool_call_id.to_string();
                if let Some(existing) = calls.get_mut(&key) {
                    existing.update(upd.fields);
                    map_tool_call(existing, host, workspace_root)
                } else {
                    let synthesized = ToolCall::try_from(upd)
                        .unwrap_or_else(|_| ToolCall::new(key.clone(), "Tool Call"));
                    let mapped = map_tool_call(&synthesized, host, workspace_root);
                    calls.insert(key, synthesized);
                    mapped
                }
            };
            emit_tool_call_side_effects(shared, &session_id, &dto);
            shared.emit(AcpEvent::ToolCallUpdate {
                session_id,
                call: dto,
            });
        }
        SessionUpdate::AvailableCommandsUpdate(cmd_upd) => {
            let commands: Vec<AcpAvailableCommand> = cmd_upd
                .available_commands
                .into_iter()
                .map(|c| AcpAvailableCommand {
                    name: c.name,
                    description: c.description,
                    input_hint: c.input.map(|inp| match inp {
                        AvailableCommandInput::Unstructured(u) => u.hint,
                        _ => String::new(),
                    }),
                })
                .collect();
            {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.available_commands = commands.clone();
            }
            shared.emit(AcpEvent::AvailableCommandsUpdated {
                session_id,
                commands,
            });
        }
        SessionUpdate::CurrentModeUpdate(mode_upd) => {
            let mode_id = mode_upd.current_mode_id.to_string();
            let modes = {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.current_mode_id = Some(mode_id.clone());
                info.modes.clone()
            };
            shared.emit(AcpEvent::ModesUpdated {
                session_id,
                modes,
                current_mode_id: Some(mode_id),
            });
        }
        SessionUpdate::ConfigOptionUpdate(cfg_upd) => {
            let mapped = map_config_options(&cfg_upd.config_options);
            {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.config_options = mapped.clone();
            }
            shared.emit(AcpEvent::ConfigOptionsUpdated {
                session_id,
                config_options: mapped,
            });
        }
        SessionUpdate::UsageUpdate(usage) => {
            let snap = map_usage_update(&usage);
            shared.emit(AcpEvent::UsageUpdated {
                session_id,
                usage: snap,
            });
        }
        _ => {}
    }
}

fn emit_tool_call_side_effects(
    shared: &SessionSharedState,
    session_id: &str,
    dto: &AcpToolCallDto,
) {
    for loc in &dto.locations {
        shared.emit(AcpEvent::FileLocationTouched {
            session_id: session_id.to_string(),
            path: loc.path.clone(),
            rel_path: loc.rel_path.clone(),
            line: loc.line,
        });
    }
    for diff in &dto.diffs {
        let already_emitted = {
            let guard = shared
                .recent_written_diffs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard
                .get(&diff.rel_path)
                .is_some_and(|prev_text| prev_text == &diff.new_text)
        };
        if already_emitted {
            continue;
        }
        shared.emit(AcpEvent::FileLocationTouched {
            session_id: session_id.to_string(),
            path: diff.path.clone(),
            rel_path: diff.rel_path.clone(),
            line: Some(1),
        });
        shared.emit(AcpEvent::DiffReported {
            session_id: session_id.to_string(),
            diff: diff.clone(),
        });
    }
}

fn map_tool_call(tc: &ToolCall, host: &dyn AcpHost, workspace_root: &Path) -> AcpToolCallDto {
    let mut diffs = Vec::new();
    let mut terminal_ids = Vec::new();
    let mut text_parts = Vec::new();

    for item in &tc.content {
        match item {
            ToolCallContent::Diff(diff) => {
                // Enforce strict Workspace Trust, confinement, and `.dcaiignore` before
                // surfacing any agent-reported diff to the UI or Follow Agent.
                let Ok((confined, rel_path)) =
                    validate_acp_file_access(host, workspace_root, &diff.path)
                else {
                    continue;
                };
                let existed_before = diff.old_text.is_some() || confined.is_file();
                let old_text = diff.old_text.clone().unwrap_or_default();
                diffs.push(build_acp_diff_item(
                    &confined,
                    rel_path,
                    old_text,
                    diff.new_text.clone(),
                    existed_before,
                    false,
                    Some(tc.tool_call_id.to_string()),
                ));
            }
            ToolCallContent::Terminal(term) => {
                terminal_ids.push(term.terminal_id.to_string());
            }
            ToolCallContent::Content(c) => {
                if let Some(txt) = extract_content_block_text(&c.content) {
                    text_parts.push(txt);
                }
            }
            _ => {}
        }
    }

    let locations = tc
        .locations
        .iter()
        .filter_map(|loc| {
            let (confined, rel_path) =
                validate_acp_file_access(host, workspace_root, &loc.path).ok()?;
            Some(AcpToolLocationDto {
                path: confined.to_string_lossy().into_owned(),
                rel_path,
                line: loc.line,
            })
        })
        .collect();

    AcpToolCallDto {
        tool_call_id: tc.tool_call_id.to_string(),
        title: tc.title.clone(),
        name: tc.name.clone(),
        kind: tool_kind_label(tc.kind),
        status: tool_status_label(tc.status).to_string(),
        locations,
        diffs,
        terminal_ids,
        text_preview: (!text_parts.is_empty()).then(|| text_parts.join("\n")),
        raw_input_preview: tc
            .raw_input
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok()),
        raw_output_preview: tc
            .raw_output
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok()),
    }
}

fn map_config_options(opts: &[SessionConfigOption]) -> Vec<AcpConfigOption> {
    opts.iter()
        .map(|opt| {
            let category = opt.category.as_ref().map(|c| match c {
                SessionConfigOptionCategory::Mode => "mode".to_string(),
                SessionConfigOptionCategory::Model => "model".to_string(),
                SessionConfigOptionCategory::ModelConfig => "model_config".to_string(),
                SessionConfigOptionCategory::Speed => "speed".to_string(),
                SessionConfigOptionCategory::ThoughtLevel => "thought_level".to_string(),
                SessionConfigOptionCategory::Other(s) => s.clone(),
                _ => "other".to_string(),
            });
            match &opt.kind {
                SessionConfigKind::Select(sel) => {
                    let mut choices = Vec::new();
                    match &sel.options {
                        SessionConfigSelectOptions::Ungrouped(items) => {
                            for item in items {
                                choices.push(AcpConfigChoice {
                                    value: item.value.to_string(),
                                    name: item.name.clone(),
                                    description: item.description.clone(),
                                    group: None,
                                });
                            }
                        }
                        SessionConfigSelectOptions::Grouped(groups) => {
                            for grp in groups {
                                for item in &grp.options {
                                    choices.push(AcpConfigChoice {
                                        value: item.value.to_string(),
                                        name: item.name.clone(),
                                        description: item.description.clone(),
                                        group: Some(grp.name.clone()),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                    AcpConfigOption {
                        id: opt.id.to_string(),
                        name: opt.name.clone(),
                        description: opt.description.clone(),
                        category,
                        kind: "select".to_string(),
                        current_value: sel.current_value.to_string(),
                        choices,
                    }
                }
                SessionConfigKind::Boolean(b) => AcpConfigOption {
                    id: opt.id.to_string(),
                    name: opt.name.clone(),
                    description: opt.description.clone(),
                    category,
                    kind: "boolean".to_string(),
                    current_value: b.current_value.to_string(),
                    choices: Vec::new(),
                },
                _ => AcpConfigOption {
                    id: opt.id.to_string(),
                    name: opt.name.clone(),
                    description: opt.description.clone(),
                    category,
                    kind: "unknown".to_string(),
                    current_value: String::new(),
                    choices: Vec::new(),
                },
            }
        })
        .collect()
}

fn map_usage_update(usage: &UsageUpdate) -> AcpUsageSnapshot {
    AcpUsageSnapshot {
        used_tokens: usage.used,
        context_window: usage.size,
        input_tokens: None,
        output_tokens: None,
        cached_read_tokens: None,
        thought_tokens: None,
        cost_amount: usage.cost.as_ref().map(|c| c.amount),
        cost_currency: usage.cost.as_ref().map(|c| c.currency.clone()),
    }
}

fn extract_content_block_text(block: &ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text(t) => Some(t.text.clone()),
        ContentBlock::ResourceLink(link) => {
            Some(format!("[resource: {} ({})]", link.name, link.uri))
        }
        ContentBlock::Resource(res) => match &res.resource {
            EmbeddedResourceResource::TextResourceContents(t) => Some(t.text.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn build_prompt_content_blocks(
    host: &dyn AcpHost,
    workspace_root: &Path,
    prompt: &str,
    attachments: &[AcpPromptAttachment],
    supports_embedded_context: bool,
    supports_image: bool,
) -> DcResult<Vec<ContentBlock>> {
    let mut blocks = Vec::new();
    blocks.push(ContentBlock::Text(TextContent::new(prompt)));

    // 1. Explicit attachments supplied by UI
    for att in attachments {
        match att.kind {
            AcpPromptAttachmentKind::File => {
                if let Some(raw_path) = att.path.as_deref().map(str::trim).filter(|p| !p.is_empty())
                {
                    let (confined, rel) =
                        validate_acp_file_access(host, workspace_root, Path::new(raw_path))?;
                    let uri = path_to_file_uri(&confined);
                    if supports_embedded_context {
                        let text = if let Some(inline) = att.text.as_ref() {
                            inline.clone()
                        } else if let Some(buf) = host.read_open_buffer(&confined) {
                            buf
                        } else {
                            std::fs::read_to_string(&confined)
                                .map_err(|err| DcError::from_io(err, &confined))?
                        };
                        let mut res = TextResourceContents::new(text, uri);
                        if let Some(mime) = att.mime_type.as_deref() {
                            res = res.mime_type(mime.to_string());
                        }
                        blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                            EmbeddedResourceResource::TextResourceContents(res),
                        )));
                    } else {
                        let name = att.name.clone().unwrap_or(rel);
                        let mut link = ResourceLink::new(name, uri);
                        if let Some(mime) = att.mime_type.as_deref() {
                            link = link.mime_type(mime.to_string());
                        }
                        blocks.push(ContentBlock::ResourceLink(link));
                    }
                }
            }
            AcpPromptAttachmentKind::Selection => {
                if let Some(text) = att.text.as_deref().filter(|t| !t.is_empty()) {
                    let uri = if let Some(raw_path) =
                        att.path.as_deref().map(str::trim).filter(|p| !p.is_empty())
                    {
                        let (confined, _) =
                            validate_acp_file_access(host, workspace_root, Path::new(raw_path))?;
                        path_to_file_uri(&confined)
                    } else {
                        "file:///selection".to_string()
                    };
                    if supports_embedded_context {
                        blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                            EmbeddedResourceResource::TextResourceContents(
                                TextResourceContents::new(text, uri),
                            ),
                        )));
                    } else {
                        blocks.push(ContentBlock::Text(TextContent::new(format!(
                            "Selected code ({uri}):\n```\n{text}\n```"
                        ))));
                    }
                }
            }
            AcpPromptAttachmentKind::ResourceLink => {
                if let Some(uri) = att.uri.as_deref().filter(|u| !u.is_empty()) {
                    let name = att.name.clone().unwrap_or_else(|| uri.to_string());
                    let mut link = ResourceLink::new(name, uri);
                    if let Some(mime) = att.mime_type.as_deref() {
                        link = link.mime_type(mime.to_string());
                    }
                    blocks.push(ContentBlock::ResourceLink(link));
                }
            }
            AcpPromptAttachmentKind::Image => {
                if supports_image
                    && let Some(data) = att.data_base64.as_deref().filter(|d| !d.is_empty())
                {
                    let mime = att.mime_type.as_deref().unwrap_or("image/png");
                    blocks.push(ContentBlock::Image(ImageContent::new(data, mime)));
                }
            }
        }
    }

    // 2. Auto-resolve `@path/to/file` mentions in prompt text into ACP Resource/ResourceLink blocks
    for token in extract_at_file_mentions(prompt) {
        if let Ok((confined, rel)) =
            validate_acp_file_access(host, workspace_root, Path::new(&token))
            && confined.is_file()
        {
            let uri = path_to_file_uri(&confined);
            if supports_embedded_context {
                let text = host
                    .read_open_buffer(&confined)
                    .or_else(|| std::fs::read_to_string(&confined).ok());
                if let Some(content) = text {
                    blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                        EmbeddedResourceResource::TextResourceContents(TextResourceContents::new(
                            content, uri,
                        )),
                    )));
                    continue;
                }
            }
            blocks.push(ContentBlock::ResourceLink(ResourceLink::new(rel, uri)));
        }
    }

    Ok(blocks)
}

fn extract_at_file_mentions(prompt: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for raw in prompt.split_whitespace() {
        let Some(rest) = raw.strip_prefix('@') else {
            continue;
        };
        let cleaned = rest.trim_end_matches([',', '.', ';', ':', ')', ']', '"', '\'']);
        if cleaned.is_empty() || (!cleaned.contains('/') && !cleaned.contains('.')) {
            continue;
        }
        if !seen.iter().any(|existing: &String| existing == cleaned) {
            seen.push(cleaned.to_string());
        }
    }
    seen
}

fn path_to_file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn dc_err_to_acp_err(err: &DcError) -> agent_client_protocol::Error {
    match err.code {
        DcErrorCode::InvalidInput | DcErrorCode::InvalidPath => {
            agent_client_protocol::Error::invalid_params().data(err.message.clone())
        }
        DcErrorCode::NotFound => agent_client_protocol::Error::new(-32002, err.message.clone()),
        DcErrorCode::PermissionDenied => {
            agent_client_protocol::Error::invalid_request().data(err.message.clone())
        }
        _ => agent_client_protocol::Error::internal_error().data(err.message.clone()),
    }
}

fn tool_kind_label(kind: ToolKind) -> String {
    match kind {
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Execute => "execute",
        ToolKind::Think => "think",
        ToolKind::Fetch => "fetch",
        ToolKind::SwitchMode => "switch_mode",
        ToolKind::Other | _ => "other",
    }
    .to_string()
}

fn tool_status_label(status: ToolCallStatus) -> &'static str {
    match status {
        ToolCallStatus::Pending => "pending",
        ToolCallStatus::InProgress => "in_progress",
        ToolCallStatus::Completed => "completed",
        ToolCallStatus::Failed => "failed",
        _ => "pending",
    }
}

fn permission_kind_label(kind: PermissionOptionKind) -> &'static str {
    match kind {
        PermissionOptionKind::AllowOnce => "allow_once",
        PermissionOptionKind::AllowAlways => "allow_always",
        PermissionOptionKind::RejectOnce => "reject_once",
        PermissionOptionKind::RejectAlways => "reject_always",
        _ => "allow_once",
    }
}

fn plan_priority_label(priority: &PlanEntryPriority) -> &'static str {
    match priority {
        PlanEntryPriority::High => "high",
        PlanEntryPriority::Medium => "medium",
        PlanEntryPriority::Low => "low",
        _ => "medium",
    }
}

fn plan_status_label(status: &PlanEntryStatus) -> &'static str {
    match status {
        PlanEntryStatus::Pending => "pending",
        PlanEntryStatus::InProgress => "in_progress",
        PlanEntryStatus::Completed => "completed",
        _ => "pending",
    }
}

fn stop_reason_label(reason: StopReason) -> &'static str {
    match reason {
        StopReason::EndTurn => "end_turn",
        StopReason::MaxTurnRequests => "max_turn_requests",
        StopReason::Refusal => "refusal",
        StopReason::Cancelled => "cancelled",
        _ => "end_turn",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostFuture;
    use agent_client_protocol::v1::schema::{Diff, ToolCallLocation};
    use dc_shell::PtyManager;
    use tempfile::TempDir;

    struct UnitTestHost;
    impl AcpHost for UnitTestHost {
        fn is_workspace_trusted(&self, _ws: &Path) -> bool {
            true
        }
        fn read_open_buffer(&self, _p: &Path) -> Option<String> {
            None
        }
        fn pty_manager(&self) -> Arc<PtyManager> {
            Arc::new(PtyManager::new())
        }
        fn request_permission<'a>(
            &'a self,
            _req: AcpPermissionRequestDto,
        ) -> HostFuture<'a, AcpPermissionDecision> {
            Box::pin(async { AcpPermissionDecision::Cancelled })
        }
    }

    #[test]
    fn selection_attachment_rejects_outside_workspace_and_dcaiignore() {
        let ws = TempDir::new().expect("ws");
        let outside = TempDir::new().expect("outside");
        let outside_file = outside.path().join("secret.txt");
        std::fs::write(&outside_file, "SECRET").expect("write");
        std::fs::write(ws.path().join(".dcaiignore"), ".env\n").expect("write ignore");
        std::fs::write(ws.path().join(".env"), "TOKEN=abc").expect("write env");

        let host = UnitTestHost;

        let outside_att = AcpPromptAttachment {
            kind: AcpPromptAttachmentKind::Selection,
            path: Some(outside_file.to_string_lossy().into_owned()),
            uri: None,
            name: None,
            mime_type: None,
            text: Some("SECRET".to_string()),
            data_base64: None,
        };
        assert!(
            build_prompt_content_blocks(&host, ws.path(), "Explain", &[outside_att], true, false)
                .is_err(),
            "selection attachment outside workspace must NOT fall back to file:///selection"
        );

        let ignored_att = AcpPromptAttachment {
            kind: AcpPromptAttachmentKind::Selection,
            path: Some(".env".to_string()),
            uri: None,
            name: None,
            mime_type: None,
            text: Some("TOKEN=abc".to_string()),
            data_base64: None,
        };
        let err =
            build_prompt_content_blocks(&host, ws.path(), "Explain", &[ignored_att], true, false)
                .expect_err("selection attachment matching .dcaiignore must be rejected");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    #[test]
    fn map_tool_call_drops_outside_workspace_and_dcaiignore_locations_and_diffs() {
        let ws = TempDir::new().expect("ws");
        std::fs::write(ws.path().join(".dcaiignore"), "secrets.env\n").expect("write ignore");
        std::fs::write(ws.path().join("secrets.env"), "KEY=1\n").expect("write secrets");
        std::fs::write(ws.path().join("ok.ts"), "export const a = 1;\n").expect("write ok");

        let host = UnitTestHost;
        let tc = ToolCall::new("tc-sec", "Edit files")
            .locations(vec![
                ToolCallLocation::new("/etc/passwd").line(1),
                ToolCallLocation::new(ws.path().join("secrets.env")).line(1),
                ToolCallLocation::new(ws.path().join("ok.ts")).line(1),
            ])
            .content(vec![
                ToolCallContent::Diff(Diff::new("/etc/passwd", "hacked").old_text("root")),
                ToolCallContent::Diff(
                    Diff::new(ws.path().join("secrets.env"), "KEY=2\n").old_text("KEY=1\n"),
                ),
                ToolCallContent::Diff(
                    Diff::new(ws.path().join("ok.ts"), "export const a = 2;\n")
                        .old_text("export const a = 1;\n"),
                ),
            ]);

        let dto = map_tool_call(&tc, &host, ws.path());
        assert_eq!(dto.locations.len(), 1);
        assert_eq!(dto.locations[0].rel_path, "ok.ts");
        assert_eq!(dto.diffs.len(), 1);
        assert_eq!(dto.diffs[0].rel_path, "ok.ts");
        assert!(!dto.diffs[0].hunks.is_empty());
    }
}
