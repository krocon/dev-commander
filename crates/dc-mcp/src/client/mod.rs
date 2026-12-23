//! Upgraded async MCP Client runtime (`crates/dc-mcp`):
//! - Protocol version negotiation (`2025-11-25` preferred, fallback to `2026-07-28`/`2025-06-18`/`2025-03-26`/`2024-11-05`)
//! - Stdio + Streamable HTTP (`POST` + background `GET` SSE stream + `DELETE` teardown)
//! - OAuth 2.1 + PKCE (`credentials.rs` OS Keychain via [`McpSecretStore`]) + auto-refresh
//! - Custom headers, Bearer tokens, `${VAR}` environment expansion without secret leaks
//! - `tools/*`, `resources/*`, `prompts/*`, `elicitation/create` (Form & URL modes),
//!   and live `notifications/tools/list_changed`
//! - Strict project MCP server approval hash check & Restricted Mode refusal

mod http;
mod operations;
mod protocol;
mod stdio;

use crate::models::{
    MCP_LATEST_PROTOCOL_VERSION, MCP_SUPPORTED_PROTOCOL_VERSIONS, McpAuthKind, McpClientEvent,
    McpElicitationResponse, McpPromptInfo, McpResourceInfo, McpServerConfig, McpServerHealth,
    McpServerStatus, McpToolInfo, McpTransportKind,
};
use crate::oauth::{
    PendingOAuthFlow, delete_oauth_token_record, load_oauth_token_record, start_oauth_pkce_flow,
};
use crate::security::{
    InMemoryMcpSecretStore, McpSecretStore, compute_mcp_server_signature,
    is_project_mcp_server_approved, redact_secrets_in_text, validate_mcp_server,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use http::{post_http_jsonrpc_fire_and_forget, resolve_http_auth_headers};
use protocol::{
    parse_prompts_list, parse_resources_list, parse_tools_list, send_request_with_store,
};
use reqwest::Client;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin};
use tokio::sync::{Mutex as AsyncMutex, RwLock, broadcast, oneshot};

const MAX_STDERR_LINES: usize = 64;
const MCP_REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_MCP_HTTP_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const ELICITATION_TIMEOUT_SECS: u64 = 180;

type PendingRequestsMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<Value>>>>;
type PendingElicitationsMap =
    Arc<AsyncMutex<HashMap<String, oneshot::Sender<McpElicitationResponse>>>>;

struct StdioRuntime {
    child: AsyncMutex<Child>,
    stdin: Arc<AsyncMutex<ChildStdin>>,
    stderr_lines: Arc<AsyncMutex<VecDeque<String>>>,
    pending_requests: PendingRequestsMap,
    reader_task: tokio::task::JoinHandle<()>,
}

struct HttpRuntime {
    client: Client,
    url: String,
    headers: BTreeMap<String, String>,
    auth_kind: McpAuthKind,
    bearer_token_env_var: Option<String>,
    session_id: RwLock<Option<String>>,
    protocol_version: RwLock<Option<String>>,
    sse_task: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
}

enum TransportRuntime {
    Stdio(Arc<StdioRuntime>),
    Http(Arc<HttpRuntime>),
}

struct SessionMeta {
    server_name: Option<String>,
    server_version: Option<String>,
    protocol_version: Option<String>,
    cached_tools: Vec<McpToolInfo>,
    cached_resources: Vec<McpResourceInfo>,
    cached_prompts: Vec<McpPromptInfo>,
    oauth_authenticated: bool,
    health: McpServerHealth,
    last_error: Option<String>,
}

struct ActiveMcpSession {
    server_id: String,
    config_name: String,
    transport_kind: McpTransportKind,
    runtime: TransportRuntime,
    next_id: AtomicU64,
    meta: RwLock<SessionMeta>,
}

/// Manages active async MCP JSON-RPC 2.0 client sessions (Stdio & Streamable HTTP/SSE).
pub struct McpClientManager {
    sessions: Arc<AsyncMutex<HashMap<String, Arc<ActiveMcpSession>>>>,
    last_errors: Arc<AsyncMutex<HashMap<String, String>>>,
    pending_elicitations: PendingElicitationsMap,
    next_elicitation_id: Arc<AtomicU64>,
    event_tx: broadcast::Sender<McpClientEvent>,
    secret_store: Arc<dyn McpSecretStore>,
}

impl Default for McpClientManager {
    fn default() -> Self {
        Self::new()
    }
}

impl McpClientManager {
    pub fn new() -> Self {
        Self::with_secret_store(Arc::new(InMemoryMcpSecretStore::new()))
    }

    pub fn with_secret_store(secret_store: Arc<dyn McpSecretStore>) -> Self {
        let (event_tx, _) = broadcast::channel(128);
        Self {
            sessions: Arc::new(AsyncMutex::new(HashMap::new())),
            last_errors: Arc::new(AsyncMutex::new(HashMap::new())),
            pending_elicitations: Arc::new(AsyncMutex::new(HashMap::new())),
            next_elicitation_id: Arc::new(AtomicU64::new(1)),
            event_tx,
            secret_store,
        }
    }

    /// Subscribes to live [`McpClientEvent`] updates (tool changes, elicitation requests, status).
    pub fn subscribe_events(&self) -> broadcast::Receiver<McpClientEvent> {
        self.event_tx.subscribe()
    }

    /// Starts an OAuth 2.1 + PKCE browser flow for an HTTP MCP server and stores tokens in keychain.
    pub async fn start_oauth_flow(
        &self,
        config: &McpServerConfig,
        explicit_resource_metadata_url: Option<&str>,
    ) -> DcResult<PendingOAuthFlow> {
        let url = config
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "OAuth 2.1 requires an HTTP/Streamable-HTTP MCP server URL",
                )
            })?;
        start_oauth_pkce_flow(
            &config.id,
            url,
            explicit_resource_metadata_url,
            config.oauth.as_ref(),
            Arc::clone(&self.secret_store),
        )
        .await
    }

    /// Clears stored OAuth 2.1 tokens for `config` from the OS Keychain.
    pub fn logout_oauth(&self, config: &McpServerConfig) -> DcResult<bool> {
        let Some(url) = config
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(false);
        };
        delete_oauth_token_record(self.secret_store.as_ref(), &config.id, url)
    }

    /// Updates cached session/error state after a background OAuth 2.1 flow finishes and emits
    /// `McpClientEvent::ServerStatusChanged` to the UI on both success and failure.
    pub async fn notify_oauth_outcome(&self, server_id: &str, outcome: DcResult<()>) {
        let maybe_session = self.sessions.lock().await.get(server_id).cloned();
        match outcome {
            Ok(()) => {
                self.last_errors.lock().await.remove(server_id);
                if let Some(session) = maybe_session {
                    {
                        let mut meta = session.meta.write().await;
                        meta.oauth_authenticated = true;
                        meta.last_error = None;
                    }
                    let status = self.snapshot_session(&session).await;
                    let _ = self
                        .event_tx
                        .send(McpClientEvent::ServerStatusChanged { status });
                } else {
                    let status = McpServerStatus {
                        server_id: server_id.to_string(),
                        transport: McpTransportKind::StreamableHttp,
                        health: McpServerHealth::Stopped,
                        server_name: None,
                        server_version: None,
                        protocol_version: None,
                        tool_count: 0,
                        resource_count: 0,
                        prompt_count: 0,
                        oauth_authenticated: true,
                        last_error: None,
                        recent_stderr: Vec::new(),
                    };
                    let _ = self
                        .event_tx
                        .send(McpClientEvent::ServerStatusChanged { status });
                }
            }
            Err(err) => {
                let clean_err = redact_secrets_in_text(&err.message);
                self.last_errors
                    .lock()
                    .await
                    .insert(server_id.to_string(), clean_err.clone());
                if let Some(session) = maybe_session {
                    {
                        let mut meta = session.meta.write().await;
                        meta.oauth_authenticated = false;
                        meta.last_error = Some(clean_err);
                    }
                    let status = self.snapshot_session(&session).await;
                    let _ = self
                        .event_tx
                        .send(McpClientEvent::ServerStatusChanged { status });
                } else {
                    let status = McpServerStatus {
                        server_id: server_id.to_string(),
                        transport: McpTransportKind::StreamableHttp,
                        health: McpServerHealth::Error,
                        server_name: None,
                        server_version: None,
                        protocol_version: None,
                        tool_count: 0,
                        resource_count: 0,
                        prompt_count: 0,
                        oauth_authenticated: false,
                        last_error: Some(clean_err),
                        recent_stderr: Vec::new(),
                    };
                    let _ = self
                        .event_tx
                        .send(McpClientEvent::ServerStatusChanged { status });
                }
            }
        }
    }

    /// Updates cached session state after OAuth logout and emits `ServerStatusChanged`.
    pub async fn notify_oauth_logged_out(&self, server_id: &str) {
        let maybe_session = self.sessions.lock().await.get(server_id).cloned();
        if let Some(session) = maybe_session {
            session.meta.write().await.oauth_authenticated = false;
            let status = self.snapshot_session(&session).await;
            let _ = self
                .event_tx
                .send(McpClientEvent::ServerStatusChanged { status });
        } else {
            let status = self.server_status(server_id).await;
            let _ = self
                .event_tx
                .send(McpClientEvent::ServerStatusChanged { status });
        }
    }

    /// Best-effort synchronous teardown for Tauri `RunEvent::Exit` and `Drop`,
    /// terminating spawned stdio child processes and aborting background SSE/reader tasks.
    pub fn stop_all_sync(&self) {
        if let Ok(mut guard) = self.sessions.try_lock() {
            for (_, session) in guard.drain() {
                match &session.runtime {
                    TransportRuntime::Stdio(stdio) => {
                        stdio.reader_task.abort();
                        if let Ok(mut child) = stdio.child.try_lock() {
                            let _ = child.start_kill();
                        }
                    }
                    TransportRuntime::Http(http) => {
                        if let Ok(mut task_guard) = http.sse_task.try_lock()
                            && let Some(task) = task_guard.take()
                        {
                            task.abort();
                        }
                    }
                }
            }
        }
    }

    /// Resolves a pending `elicitation/create` prompt from the UI.
    pub async fn respond_elicitation(
        &self,
        request_id: &str,
        response: McpElicitationResponse,
    ) -> bool {
        let sender = self.pending_elicitations.lock().await.remove(request_id);
        if let Some(tx) = sender {
            tx.send(response).is_ok()
        } else {
            false
        }
    }

    /// Starts and initializes an MCP server session, enforcing:
    /// 1. Workspace Trust (never spawns Stdio or ANY project-scoped MCP server in Restricted Mode).
    /// 2. Persistent SHA-256 approval hash for project-scoped servers (`.mcp.json` / `.vscode/mcp.json`).
    pub async fn start_server_with_policy(
        &self,
        config: &McpServerConfig,
        workspace_root: &Path,
        workspace_trusted: bool,
        approval_config_dir: Option<&Path>,
    ) -> DcResult<McpServerStatus> {
        validate_mcp_server(config)?;

        if config.source.is_project_scoped() {
            if !workspace_trusted {
                let msg = format!(
                    "Refused to start project MCP server '{}' in Restricted Mode (workspace is untrusted)",
                    config.name
                );
                self.last_errors
                    .lock()
                    .await
                    .insert(config.id.clone(), msg.clone());
                return Err(DcError::new(DcErrorCode::PermissionDenied, msg));
            }
            let sig = compute_mcp_server_signature(config);
            let approved = approval_config_dir
                .map(|dir| is_project_mcp_server_approved(dir, workspace_root, &config.id, &sig))
                .transpose()?
                .unwrap_or(false);
            if !approved {
                let msg = format!(
                    "Project MCP server '{}' requires explicit user approval before starting (or its configuration changed).",
                    config.name
                );
                self.last_errors
                    .lock()
                    .await
                    .insert(config.id.clone(), msg.clone());
                return Err(DcError::new(DcErrorCode::PermissionDenied, msg));
            }
        }

        if config.transport == McpTransportKind::Stdio && !workspace_trusted {
            let msg = format!(
                "Refused to spawn stdio MCP server '{}' in Restricted Mode (workspace is untrusted)",
                config.name
            );
            self.last_errors
                .lock()
                .await
                .insert(config.id.clone(), msg.clone());
            return Err(DcError::new(DcErrorCode::PermissionDenied, msg));
        }

        // Stop any existing session with the same id cleanly before restarting.
        let _ = self.stop_server(&config.id).await;

        let session = match config.transport {
            McpTransportKind::Stdio => self.spawn_stdio_session(config, workspace_root).await?,
            McpTransportKind::Sse | McpTransportKind::StreamableHttp => {
                self.build_http_session(config)?
            }
        };

        // JSON-RPC 2.0 MCP `initialize` handshake advertising latest spec & elicitation support
        let init_result = self
            .send_request_on(
                &session,
                "initialize",
                json!({
                    "protocolVersion": MCP_LATEST_PROTOCOL_VERSION,
                    "capabilities": {
                        "roots": { "listChanged": false },
                        "elicitation": {
                            "form": {},
                            "url": {}
                        }
                    },
                    "clientInfo": {
                        "name": "dev-commander",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
            )
            .await;

        let init_val = match init_result {
            Ok(v) => v,
            Err(err) => {
                self.shutdown_session(&session).await;
                self.last_errors
                    .lock()
                    .await
                    .insert(config.id.clone(), err.message.clone());
                return Err(err);
            }
        };

        let negotiated_version = init_val
            .get("protocolVersion")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if let Some(ref v) = negotiated_version
            && !MCP_SUPPORTED_PROTOCOL_VERSIONS.contains(&v.as_str())
        {
            self.shutdown_session(&session).await;
            let msg = format!(
                "MCP server '{}' negotiated unsupported protocol version '{v}'",
                config.name
            );
            self.last_errors
                .lock()
                .await
                .insert(config.id.clone(), msg.clone());
            return Err(DcError::new(DcErrorCode::InvalidInput, msg));
        }

        if let TransportRuntime::Http(ref http) = session.runtime {
            *http.protocol_version.write().await = negotiated_version.clone();
        }

        let server_name = init_val
            .get("serverInfo")
            .and_then(|s| s.get("name"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let server_version = init_val
            .get("serverInfo")
            .and_then(|s| s.get("version"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        {
            let mut meta = session.meta.write().await;
            meta.protocol_version = negotiated_version;
            meta.server_name = server_name;
            meta.server_version = server_version;
        }

        let _ = self
            .send_notification_on(&session, "notifications/initialized", json!({}))
            .await;

        // Discover initial tools, resources, and prompts based on advertised server capabilities.
        let caps = init_val.get("capabilities");
        let supports_tools = caps.is_none_or(|c| {
            c.get("tools").is_some() || c.as_object().is_some_and(|o| o.is_empty())
        });
        let supports_resources = caps.is_some_and(|c| c.get("resources").is_some());
        let supports_prompts = caps.is_some_and(|c| c.get("prompts").is_some());

        let tools = if supports_tools {
            self.send_request_on(&session, "tools/list", json!({}))
                .await
                .map(|v| parse_tools_list(&config.id, &v))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let resources = if supports_resources {
            self.send_request_on(&session, "resources/list", json!({}))
                .await
                .map(|v| parse_resources_list(&config.id, &v))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let prompts = if supports_prompts {
            self.send_request_on(&session, "prompts/list", json!({}))
                .await
                .map(|v| parse_prompts_list(&config.id, &v))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let oauth_authed = config
            .url
            .as_deref()
            .and_then(|u| load_oauth_token_record(self.secret_store.as_ref(), &config.id, u).ok())
            .flatten()
            .is_some();

        {
            let mut meta = session.meta.write().await;
            meta.cached_tools = tools;
            meta.cached_resources = resources;
            meta.cached_prompts = prompts;
            meta.oauth_authenticated = oauth_authed;
            meta.health = McpServerHealth::Running;
        }

        self.last_errors.lock().await.remove(&config.id);
        self.sessions
            .lock()
            .await
            .insert(config.id.clone(), Arc::clone(&session));

        // Start background Streamable HTTP GET SSE stream for live notifications & elicitation.
        if let TransportRuntime::Http(ref http) = session.runtime {
            self.spawn_http_sse_listener(&session, http).await;
        }

        let status = self.snapshot_session(&session).await;
        let _ = self.event_tx.send(McpClientEvent::ServerStatusChanged {
            status: status.clone(),
        });
        Ok(status)
    }

    /// Backwards-compatible entry point (used by existing tests & user-configured servers).
    pub async fn start_server(
        &self,
        config: &McpServerConfig,
        workspace_root: &Path,
        workspace_trusted: bool,
    ) -> DcResult<McpServerStatus> {
        self.start_server_with_policy(config, workspace_root, workspace_trusted, None)
            .await
    }

    async fn send_request_on(
        &self,
        session: &Arc<ActiveMcpSession>,
        method: &str,
        params: Value,
    ) -> DcResult<Value> {
        send_request_with_store(
            session,
            method,
            params,
            self.secret_store.as_ref(),
            &self.pending_elicitations,
            &self.next_elicitation_id,
            &self.event_tx,
        )
        .await
    }

    async fn send_notification_on(
        &self,
        session: &Arc<ActiveMcpSession>,
        method: &str,
        params: Value,
    ) -> DcResult<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        match &session.runtime {
            TransportRuntime::Stdio(stdio) => {
                let mut line = serde_json::to_string(&payload).map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to serialize MCP notification: {err}"),
                    )
                })?;
                line.push('\n');
                let mut guard = stdio.stdin.lock().await;
                guard.write_all(line.as_bytes()).await.map_err(|err| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to write MCP notification: {err}"),
                    )
                })?;
                let _ = guard.flush().await;
            }
            TransportRuntime::Http(http) => {
                post_http_jsonrpc_fire_and_forget(
                    &session.server_id,
                    http,
                    self.secret_store.as_ref(),
                    &payload,
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn shutdown_session(&self, session: &Arc<ActiveMcpSession>) {
        match &session.runtime {
            TransportRuntime::Stdio(stdio) => {
                stdio.reader_task.abort();
                let mut child = stdio.child.lock().await;
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            TransportRuntime::Http(http) => {
                if let Some(task) = http.sse_task.lock().await.take() {
                    task.abort();
                }
                if let Some(sid) = http.session_id.read().await.clone() {
                    let mut req = http.client.delete(&http.url).header("mcp-session-id", sid);
                    if let Ok(hdrs) = resolve_http_auth_headers(
                        &session.server_id,
                        http,
                        self.secret_store.as_ref(),
                    )
                    .await
                    {
                        for (k, v) in hdrs {
                            req = req.header(k, v);
                        }
                    }
                    let _ = req.send().await;
                }
            }
        }
        session.meta.write().await.health = McpServerHealth::Stopped;
    }

    async fn snapshot_session(&self, session: &Arc<ActiveMcpSession>) -> McpServerStatus {
        let recent_stderr = match &session.runtime {
            TransportRuntime::Stdio(stdio) => {
                stdio.stderr_lines.lock().await.iter().cloned().collect()
            }
            TransportRuntime::Http(_) => Vec::new(),
        };
        let meta = session.meta.read().await;
        McpServerStatus {
            server_id: session.server_id.clone(),
            transport: session.transport_kind,
            health: meta.health,
            server_name: meta.server_name.clone(),
            server_version: meta.server_version.clone(),
            protocol_version: meta.protocol_version.clone(),
            tool_count: meta.cached_tools.len(),
            resource_count: meta.cached_resources.len(),
            prompt_count: meta.cached_prompts.len(),
            oauth_authenticated: meta.oauth_authenticated,
            last_error: meta.last_error.clone(),
            recent_stderr,
        }
    }

    /// Stops a running MCP server session cleanly.
    pub async fn stop_server(&self, server_id: &str) -> DcResult<()> {
        let removed = self.sessions.lock().await.remove(server_id);
        if let Some(session) = removed {
            self.shutdown_session(&session).await;
            let status = self.snapshot_session(&session).await;
            let _ = self
                .event_tx
                .send(McpClientEvent::ServerStatusChanged { status });
        }
        Ok(())
    }

    /// Returns the live status of a specific MCP server id.
    pub async fn server_status(&self, server_id: &str) -> McpServerStatus {
        let maybe_session = self.sessions.lock().await.get(server_id).cloned();
        if let Some(session) = maybe_session {
            return self.snapshot_session(&session).await;
        }
        let last_error = self.last_errors.lock().await.get(server_id).cloned();
        McpServerStatus {
            server_id: server_id.to_string(),
            transport: McpTransportKind::Stdio,
            health: if last_error.is_some() {
                McpServerHealth::Error
            } else {
                McpServerHealth::Stopped
            },
            server_name: None,
            server_version: None,
            protocol_version: None,
            tool_count: 0,
            resource_count: 0,
            prompt_count: 0,
            oauth_authenticated: false,
            last_error,
            recent_stderr: Vec::new(),
        }
    }

    /// Lists statuses of all currently active MCP sessions.
    pub async fn list_all_statuses(&self) -> Vec<McpServerStatus> {
        let handles: Vec<Arc<ActiveMcpSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(self.snapshot_session(&h).await);
        }
        out.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        out
    }

    async fn require_session(&self, server_id: &str) -> DcResult<Arc<ActiveMcpSession>> {
        self.sessions
            .lock()
            .await
            .get(server_id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("MCP server '{server_id}' is not running; start it first"),
                )
            })
    }
}

impl Drop for McpClientManager {
    fn drop(&mut self) {
        self.stop_all_sync();
    }
}
