//! Real local Streamable HTTP IDE MCP Server (`127.0.0.1:0`, Bearer token, Origin check,
//! `POST` + `GET` SSE + `DELETE`, `0600` discovery lockfile, live call log, approval gate).

mod catalog;
mod http_handler;
mod http_io;
mod rpc;

pub use catalog::{
    IdeMcpToolSpec, ide_mcp_tool_catalog, list_active_ide_tools, list_exposed_ide_tools,
};

use crate::models::{
    IdeMcpCallLogEntry, IdeMcpClientConfigSnippet, IdeMcpClientInfo, IdeMcpLockfile,
    IdeMcpServerConfig, IdeMcpServerEvent, IdeMcpServerStatus, MCP_LATEST_PROTOCOL_VERSION,
    McpClientSnippetKind,
};
use crate::security::{
    current_epoch_ms, generate_random_hex, ide_mcp_lockfile_path, remove_ide_mcp_lockfile_if_owned,
    write_ide_mcp_lockfile,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use http_handler::handle_http_connection;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::net::TcpListener;
use tokio::sync::{Mutex as AsyncMutex, broadcast, oneshot, watch};

const MAX_CALL_LOG_ENTRIES: usize = 200;

/// Boxed future type returned by [`IdeMcpHost`] methods.
pub type IdeMcpHostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Tauri-free host adapter trait bridging the IDE MCP Server to live IDE subsystems
/// (Super-Editor, LSP, Indexer, Test Runner, Git, Debugger, Workspace Trust).
pub trait IdeMcpHost: Send + Sync {
    /// Returns the currently active workspace root, if a project is open.
    fn active_workspace_root(&self) -> Option<PathBuf>;

    /// Returns `true` if `workspace_root` is trusted (false in Restricted Mode).
    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool;

    /// Executes a live IDE MCP tool and returns its structured JSON or text result.
    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: Value,
        event_tx: &'a broadcast::Sender<IdeMcpServerEvent>,
    ) -> IdeMcpHostFuture<'a, DcResult<Value>>;
}

struct RunningServerHandle {
    port: u16,
    url: String,
    token: String,
    lockfile_path: PathBuf,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: tokio::task::JoinHandle<()>,
}

struct SharedServerState {
    allow_write_tools: AtomicBool,
    total_calls: AtomicU64,
    next_call_id: AtomicU64,
    next_approval_id: AtomicU64,
    clients: AsyncMutex<HashMap<String, IdeMcpClientInfo>>,
    call_log: AsyncMutex<VecDeque<IdeMcpCallLogEntry>>,
    pending_approvals: AsyncMutex<HashMap<String, oneshot::Sender<bool>>>,
    sse_tx: broadcast::Sender<String>,
    ui_event_tx: broadcast::Sender<IdeMcpServerEvent>,
    shutdown_watch: watch::Sender<bool>,
}

impl SharedServerState {
    fn new() -> Self {
        let (sse_tx, _) = broadcast::channel(64);
        let (ui_event_tx, _) = broadcast::channel(128);
        let (shutdown_watch, _) = watch::channel(false);
        Self {
            allow_write_tools: AtomicBool::new(false),
            total_calls: AtomicU64::new(0),
            next_call_id: AtomicU64::new(1),
            next_approval_id: AtomicU64::new(1),
            clients: AsyncMutex::new(HashMap::new()),
            call_log: AsyncMutex::new(VecDeque::with_capacity(MAX_CALL_LOG_ENTRIES)),
            pending_approvals: AsyncMutex::new(HashMap::new()),
            sse_tx,
            ui_event_tx,
            shutdown_watch,
        }
    }
}

/// Manages the lifecycle of Dev Commander's local Streamable HTTP IDE MCP Server.
pub struct IdeMcpServerManager {
    shared: Arc<SharedServerState>,
    running: AsyncMutex<Option<RunningServerHandle>>,
    /// Sync snapshot of `(lockfile_path, token)` so `stop_sync` / `Drop` can clean up without async.
    cleanup_info: std::sync::Mutex<Option<(PathBuf, String)>>,
    /// Sync snapshot of `(url, token)` for non-blocking ACP hook lookups.
    endpoint_snapshot: std::sync::Mutex<Option<(String, String)>>,
}

impl Default for IdeMcpServerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl IdeMcpServerManager {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedServerState::new()),
            running: AsyncMutex::new(None),
            cleanup_info: std::sync::Mutex::new(None),
            endpoint_snapshot: std::sync::Mutex::new(None),
        }
    }

    /// Subscribes to live [`IdeMcpServerEvent`] notifications for Tauri IPC Channel streaming.
    pub fn subscribe_events(&self) -> broadcast::Receiver<IdeMcpServerEvent> {
        self.shared.ui_event_tx.subscribe()
    }

    /// Returns `(url, token)` of the currently running server for internal consumers (e.g. ACP hook).
    pub fn running_endpoint_and_token(&self) -> Option<(String, String)> {
        self.endpoint_snapshot
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Starts the local Streamable HTTP IDE MCP Server on `127.0.0.1:0` and writes the `0600` lockfile.
    ///
    /// If already running, updates `allow_write_tools` if requested and returns the current status.
    pub async fn start(
        &self,
        config_dir: &Path,
        config: IdeMcpServerConfig,
        host: Arc<dyn IdeMcpHost>,
    ) -> DcResult<IdeMcpServerStatus> {
        self.shared
            .allow_write_tools
            .store(config.allow_write_tools, Ordering::SeqCst);

        {
            let guard = self.running.lock().await;
            if guard.is_some() {
                drop(guard);
                let status = self.status().await;
                let _ = self
                    .shared
                    .ui_event_tx
                    .send(IdeMcpServerEvent::StatusChanged {
                        status: status.clone(),
                    });
                return Ok(status);
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind IDE MCP server on 127.0.0.1:0: {err}"),
            )
        })?;
        let local_addr: SocketAddr = listener
            .local_addr()
            .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
        let port = local_addr.port();
        let url = format!("http://127.0.0.1:{port}/mcp");
        let token = generate_random_hex(32)?;
        let lockfile_path = ide_mcp_lockfile_path(config_dir);

        let lockfile = IdeMcpLockfile {
            pid: std::process::id(),
            port,
            url: url.clone(),
            token: token.clone(),
            protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
            workspace_root: host
                .active_workspace_root()
                .map(|p| p.to_string_lossy().into_owned()),
            started_at_ms: current_epoch_ms(),
        };
        let lock_path_for_write = lockfile_path.clone();
        let lockfile_for_write = lockfile.clone();
        tokio::task::spawn_blocking(move || {
            write_ide_mcp_lockfile(&lock_path_for_write, &lockfile_for_write)
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

        let _ = self.shared.shutdown_watch.send_replace(false);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let shared_for_task = Arc::clone(&self.shared);
        let token_for_task = Arc::new(token.clone());
        let host_for_task = Arc::clone(&host);

        let server_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else {
                            break;
                        };
                        let shared = Arc::clone(&shared_for_task);
                        let tok = Arc::clone(&token_for_task);
                        let host_ref = Arc::clone(&host_for_task);
                        tokio::spawn(async move {
                            handle_http_connection(stream, shared, tok, host_ref).await;
                        });
                    }
                }
            }
        });

        if let Ok(mut info) = self.cleanup_info.lock() {
            *info = Some((lockfile_path.clone(), token.clone()));
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = Some((url.clone(), token.clone()));
        }

        {
            let mut guard = self.running.lock().await;
            *guard = Some(RunningServerHandle {
                port,
                url,
                token,
                lockfile_path,
                shutdown_tx: Some(shutdown_tx),
                server_task,
            });
        }

        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        Ok(status)
    }

    /// Stops the running IDE MCP Server cleanly and removes its discovery lockfile.
    pub async fn stop(&self) -> IdeMcpServerStatus {
        let _ = self.shared.shutdown_watch.send_replace(true);
        let handle = self.running.lock().await.take();
        if let Some(mut h) = handle {
            if let Some(tx) = h.shutdown_tx.take() {
                let _ = tx.send(());
            }
            h.server_task.abort();
            let lock_path = h.lockfile_path;
            let lock_token = h.token;
            let _ = tokio::task::spawn_blocking(move || {
                remove_ide_mcp_lockfile_if_owned(&lock_path, &lock_token);
            })
            .await;
        }
        if let Ok(mut info) = self.cleanup_info.lock() {
            *info = None;
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = None;
        }
        self.shared.clients.lock().await.clear();
        // Cancel any pending approvals so callers don't hang.
        let mut pending = self.shared.pending_approvals.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(false);
        }
        drop(pending);

        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        status
    }

    /// Synchronous cleanup invoked on Tauri `RunEvent::Exit` and `Drop`.
    pub fn stop_sync(&self) {
        let _ = self.shared.shutdown_watch.send_replace(true);
        if let Ok(mut info) = self.cleanup_info.lock()
            && let Some((path, token)) = info.take()
        {
            remove_ide_mcp_lockfile_if_owned(&path, &token);
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = None;
        }
    }

    /// Toggles whether write/execute IDE tools are advertised (always still gated by Trust + Approval)
    /// and notifies connected SSE clients via `notifications/tools/list_changed`.
    pub async fn set_allow_write_tools(&self, enabled: bool) -> IdeMcpServerStatus {
        let prev = self
            .shared
            .allow_write_tools
            .swap(enabled, Ordering::SeqCst);
        if prev != enabled {
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "notifications/tools/list_changed",
                "params": {}
            });
            let _ = self.shared.sse_tx.send(notif.to_string());
        }
        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        status
    }

    /// Resolves a pending interactive user approval prompt for a write/execute IDE MCP tool call.
    pub async fn respond_approval(&self, request_id: &str, approved: bool) -> bool {
        let sender = self
            .shared
            .pending_approvals
            .lock()
            .await
            .remove(request_id);
        if let Some(tx) = sender {
            tx.send(approved).is_ok()
        } else {
            false
        }
    }

    /// Returns the live status snapshot of the IDE MCP Server.
    pub async fn status(&self) -> IdeMcpServerStatus {
        let allow_write = self.shared.allow_write_tools.load(Ordering::SeqCst);
        let exposed_tool_count = list_active_ide_tools(allow_write).len();
        let total_calls = self.shared.total_calls.load(Ordering::SeqCst);

        let mut connected_clients: Vec<IdeMcpClientInfo> =
            self.shared.clients.lock().await.values().cloned().collect();
        connected_clients.sort_by_key(|a| a.connected_at_ms);

        let guard = self.running.lock().await;
        match guard.as_ref() {
            Some(h) => IdeMcpServerStatus {
                running: true,
                port: Some(h.port),
                url: Some(h.url.clone()),
                protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
                allow_write_tools: allow_write,
                lockfile_path: Some(h.lockfile_path.to_string_lossy().into_owned()),
                exposed_tool_count,
                connected_clients,
                total_calls,
            },
            None => IdeMcpServerStatus {
                running: false,
                port: None,
                url: None,
                protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
                allow_write_tools: allow_write,
                lockfile_path: None,
                exposed_tool_count,
                connected_clients: Vec::new(),
                total_calls,
            },
        }
    }

    /// Returns a snapshot of the bounded call log (newest first).
    pub async fn call_log(&self) -> Vec<IdeMcpCallLogEntry> {
        self.shared
            .call_log
            .lock()
            .await
            .iter()
            .rev()
            .cloned()
            .collect()
    }

    /// Generates a ready-to-copy client configuration snippet for connecting to Dev Commander's
    /// IDE MCP Server (preferring the `dc mcp` stdio bridge so ephemeral ports and rotating session
    /// tokens are discovered automatically via the `0600` lockfile!).
    pub async fn build_client_config_snippet(
        &self,
        kind: McpClientSnippetKind,
    ) -> IdeMcpClientConfigSnippet {
        let status = self.status().await;
        let url_hint = status
            .url
            .as_deref()
            .unwrap_or("http://127.0.0.1:<port>/mcp");
        let dc_bin = resolve_dc_cli_display_command();

        match kind {
            McpClientSnippetKind::ClaudeCode => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Claude Code CLI".to_string(),
                target_path_hint: "Run in terminal (or add to .mcp.json)".to_string(),
                format: "shell".to_string(),
                content: format!("claude mcp add --transport stdio dev-commander -- {dc_bin} mcp"),
                notes: format!(
                    "Uses `dc mcp` stdio bridge to discover the active IDE MCP endpoint ({url_hint}) and Bearer token automatically."
                ),
            },
            McpClientSnippetKind::Codex => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "OpenAI Codex CLI".to_string(),
                target_path_hint: "~/.codex/config.toml".to_string(),
                format: "toml".to_string(),
                content: format!(
                    "[mcp_servers.dev_commander]\ncommand = \"{dc_bin}\"\nargs = [\"mcp\"]\n"
                ),
                notes: format!(
                    "Connects Codex via `dc mcp` stdio bridge to {url_hint} with automatic lockfile token discovery."
                ),
            },
            McpClientSnippetKind::Cursor => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Cursor".to_string(),
                target_path_hint: "~/.cursor/mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "mcpServers": {
                        "dev-commander": {
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: "Add to ~/.cursor/mcp.json or project .cursor/mcp.json.".to_string(),
            },
            McpClientSnippetKind::VsCode => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "VS Code".to_string(),
                target_path_hint: ".vscode/mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "servers": {
                        "dev-commander": {
                            "type": "stdio",
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: "Uses VS Code's `servers` schema with the `dc mcp` stdio bridge."
                    .to_string(),
            },
            McpClientSnippetKind::GenericMcpJson => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Generic .mcp.json".to_string(),
                target_path_hint: ".mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "mcpServers": {
                        "dev-commander": {
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: format!(
                    "Works with any MCP client supporting stdio; live Streamable HTTP endpoint is {url_hint}."
                ),
            },
        }
    }
}

impl Drop for IdeMcpServerManager {
    fn drop(&mut self) {
        self.stop_sync();
    }
}

fn resolve_dc_cli_display_command() -> String {
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        #[cfg(windows)]
        let bin = dir.join("dc.exe");
        #[cfg(not(windows))]
        let bin = dir.join("dc");
        if bin.is_file() {
            return bin.to_string_lossy().into_owned();
        }
    }
    "dc".to_string()
}
