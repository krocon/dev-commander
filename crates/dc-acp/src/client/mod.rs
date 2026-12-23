//! ACP v1 Client Engine built on the official `agent-client-protocol` Rust SDK.
//!
//! Manages a persistent JSON-RPC 2.0 connection over `ByteStreams` + `AcpChildProcess`,
//! handling all ACP v1 notifications (`session/update`), reverse requests (`fs/*`,
//! `terminal/*`, `session/request_permission`), session setup (`initialize`,
//! `session/new`, `session/load`), prompts (`session/prompt` with `ContentBlock`s),
//! cancellation (`session/cancel`), mode switches (`session/set_mode`), and config
//! option updates (`session/set_config_option`).

mod connection;
mod mapping;
mod prompt;
#[cfg(test)]
mod tests;
mod updates;

use crate::host::AcpHost;
use crate::mcp_bridge::IdeMcpServerEndpoint;
use crate::models::{
    AcpAgentDescriptor, AcpConfigOption, AcpDefaultMcpSettings, AcpEvent, AcpPermissionDecision,
    AcpPromptAttachment, AcpPromptTurnResult, AcpSessionInfo, AcpSessionStatus,
};
use crate::process::AcpChildProcess;
use crate::terminal::AcpTerminalManager;
use agent_client_protocol::ByteStreams;
use agent_client_protocol::v1::schema::{ContentBlock, SessionConfigOptionValue, ToolCall};
use connection::run_acp_connection;
use dc_ai::McpServerConfig;
use dc_core::{DcError, DcErrorCode, DcResult};
use prompt::build_prompt_content_blocks;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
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

pub(super) enum SessionCommand {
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

pub(super) struct SessionSharedState {
    pub(super) info: StdMutex<AcpSessionInfo>,
    pub(super) tool_calls: StdMutex<HashMap<String, ToolCall>>,
    pub(super) recent_written_diffs: StdMutex<HashMap<String, String>>,
    pub(super) pending_permissions:
        AsyncMutex<HashMap<String, oneshot::Sender<AcpPermissionDecision>>>,
    pub(super) next_perm_id: AtomicU64,
    pub(super) terminals: Arc<AcpTerminalManager>,
    pub(super) events_tx: broadcast::Sender<AcpEvent>,
    pub(super) process: Arc<AcpChildProcess>,
}

impl SessionSharedState {
    pub(super) fn emit(&self, event: AcpEvent) {
        let _ = self.events_tx.send(event);
    }

    pub(super) fn set_status(&self, status: AcpSessionStatus, detail: Option<String>) {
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

    pub(super) fn snapshot_info(&self) -> AcpSessionInfo {
        let mut info = self.info.lock().unwrap_or_else(|e| e.into_inner()).clone();
        info.stderr_tail = self.process.stderr_tail();
        info
    }

    pub(super) async fn cancel_all_pending_permissions(&self) {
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
            dc_core::canonicalize(&ws_for_canon).unwrap_or(ws_for_canon)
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
