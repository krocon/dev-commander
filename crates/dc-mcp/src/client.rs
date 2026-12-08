//! Upgraded async MCP Client runtime (`crates/dc-mcp`):
//! - Protocol version negotiation (`2025-11-25` preferred, fallback to `2026-07-28`/`2025-06-18`/`2025-03-26`/`2024-11-05`)
//! - Stdio + Streamable HTTP (`POST` + background `GET` SSE stream + `DELETE` teardown)
//! - OAuth 2.1 + PKCE (`credentials.rs` OS Keychain via [`McpSecretStore`]) + auto-refresh
//! - Custom headers, Bearer tokens, `${VAR}` environment expansion without secret leaks
//! - `tools/*`, `resources/*`, `prompts/*`, `elicitation/create` (Form & URL modes),
//!   and live `notifications/tools/list_changed`
//! - Strict project MCP server approval hash check & Restricted Mode refusal

use crate::models::{
    MCP_LATEST_PROTOCOL_VERSION, MCP_SUPPORTED_PROTOCOL_VERSIONS, McpAuthKind, McpClientEvent,
    McpElicitationAction, McpElicitationMode, McpElicitationRequest, McpElicitationResponse,
    McpPromptArgument, McpPromptGetResult, McpPromptInfo, McpPromptMessage, McpResourceContent,
    McpResourceInfo, McpServerConfig, McpServerHealth, McpServerStatus, McpToolCallResult,
    McpToolInfo, McpTransportKind,
};
use crate::oauth::{
    PendingOAuthFlow, delete_oauth_token_record, load_oauth_token_record,
    parse_www_authenticate_resource_metadata, read_bounded_response_bytes, refresh_oauth_token,
    start_oauth_pkce_flow,
};
use crate::security::{
    InMemoryMcpSecretStore, McpSecretStore, compute_mcp_server_signature, current_epoch_ms,
    expand_env_placeholders, is_project_mcp_server_approved, redact_secrets_in_text,
    validate_mcp_server, validate_mcp_url,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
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

    async fn spawn_stdio_session(
        &self,
        config: &McpServerConfig,
        workspace_root: &Path,
    ) -> DcResult<Arc<ActiveMcpSession>> {
        let expanded_args: Vec<String> = config
            .args
            .iter()
            .map(|a| expand_env_placeholders(a, false))
            .collect::<DcResult<_>>()?;

        let mut cmd = Command::new(&config.command);
        cmd.args(&expanded_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if workspace_root.is_dir() {
            cmd.current_dir(workspace_root);
        }
        for (k, v) in &config.env {
            let resolved = expand_env_placeholders(v, false)?;
            cmd.env(k, resolved);
        }

        let mut child = cmd.spawn().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Failed to spawn MCP server '{}' ({}): {err}",
                    config.name, config.command
                ),
            )
        })?;

        let stdin = Arc::new(AsyncMutex::new(child.stdin.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "MCP child process stdin unavailable")
        })?));
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "MCP child process stdout unavailable")
        })?;
        let stderr_lines = Arc::new(AsyncMutex::new(VecDeque::with_capacity(MAX_STDERR_LINES)));
        if let Some(stderr) = child.stderr.take() {
            let ring = Arc::clone(&stderr_lines);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let clean = redact_secrets_in_text(&line);
                    let mut guard = ring.lock().await;
                    if guard.len() >= MAX_STDERR_LINES {
                        guard.pop_front();
                    }
                    guard.push_back(clean);
                }
            });
        }

        let pending_requests: PendingRequestsMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let reader_pending = Arc::clone(&pending_requests);
        let reader_stdin = Arc::clone(&stdin);
        let reader_sessions = Arc::clone(&self.sessions);
        let reader_elicitations = Arc::clone(&self.pending_elicitations);
        let reader_elic_id = Arc::clone(&self.next_elicitation_id);
        let reader_secret_store = Arc::clone(&self.secret_store);
        let reader_events = self.event_tx.clone();
        let server_id = config.id.clone();
        let server_name = config.name.clone();

        let reader_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(val)) = read_next_jsonrpc_message(&mut reader).await {
                // 1. Response to one of our outgoing requests
                let is_response = val.get("method").is_none()
                    && (val.get("result").is_some() || val.get("error").is_some());
                if is_response {
                    if let Some(id) = extract_u64_id(&val)
                        && let Some(tx) = reader_pending.lock().await.remove(&id)
                    {
                        let _ = tx.send(val);
                    }
                    continue;
                }

                let method = val.get("method").and_then(Value::as_str).unwrap_or("");

                // 2. Server-initiated `elicitation/create`
                if method == "elicitation/create" {
                    let rpc_id = val.get("id").cloned().unwrap_or(Value::Null);
                    let params = val.get("params").cloned().unwrap_or_else(|| json!({}));
                    let req = build_elicitation_request(
                        &reader_elic_id,
                        &server_id,
                        &server_name,
                        &params,
                    );
                    let (tx, rx) = oneshot::channel();
                    reader_elicitations
                        .lock()
                        .await
                        .insert(req.request_id.clone(), tx);
                    let _ = reader_events.send(McpClientEvent::ElicitationRequested {
                        request: req.clone(),
                    });
                    let stdin_clone = Arc::clone(&reader_stdin);
                    let elicit_map = Arc::clone(&reader_elicitations);
                    tokio::spawn(async move {
                        let resp =
                            tokio::time::timeout(Duration::from_secs(ELICITATION_TIMEOUT_SECS), rx)
                                .await
                                .ok()
                                .and_then(Result::ok)
                                .unwrap_or(McpElicitationResponse {
                                    action: McpElicitationAction::Cancel,
                                    content: None,
                                });
                        elicit_map.lock().await.remove(&req.request_id);
                        let reply = format_elicitation_jsonrpc_response(&rpc_id, &resp);
                        let mut line = reply.to_string();
                        line.push('\n');
                        let mut guard = stdin_clone.lock().await;
                        let _ = guard.write_all(line.as_bytes()).await;
                        let _ = guard.flush().await;
                    });
                    continue;
                }

                // 3. Server-initiated `notifications/tools/list_changed` (or prompts/resources)
                if method == "notifications/tools/list_changed"
                    || method == "notifications/prompts/list_changed"
                    || method == "notifications/resources/list_changed"
                {
                    let sessions_clone = Arc::clone(&reader_sessions);
                    let sid_clone = server_id.clone();
                    let ev_tx = reader_events.clone();
                    let store_clone = Arc::clone(&reader_secret_store);
                    let elicit_clone = Arc::clone(&reader_elicitations);
                    let elic_id_clone = Arc::clone(&reader_elic_id);
                    let method_owned = method.to_string();
                    tokio::spawn(async move {
                        let maybe_sess = sessions_clone.lock().await.get(&sid_clone).cloned();
                        if let Some(sess) = maybe_sess {
                            handle_list_changed_notification(
                                &sess,
                                &method_owned,
                                store_clone.as_ref(),
                                &elicit_clone,
                                &elic_id_clone,
                                &ev_tx,
                            )
                            .await;
                        }
                    });
                }
            }
        });

        let runtime = Arc::new(StdioRuntime {
            child: AsyncMutex::new(child),
            stdin,
            stderr_lines,
            pending_requests,
            reader_task,
        });

        Ok(Arc::new(ActiveMcpSession {
            server_id: config.id.clone(),
            config_name: config.name.clone(),
            transport_kind: McpTransportKind::Stdio,
            runtime: TransportRuntime::Stdio(runtime),
            next_id: AtomicU64::new(1),
            meta: RwLock::new(SessionMeta {
                server_name: None,
                server_version: None,
                protocol_version: None,
                cached_tools: Vec::new(),
                cached_resources: Vec::new(),
                cached_prompts: Vec::new(),
                oauth_authenticated: false,
                health: McpServerHealth::Starting,
                last_error: None,
            }),
        }))
    }

    fn build_http_session(&self, config: &McpServerConfig) -> DcResult<Arc<ActiveMcpSession>> {
        let url = config
            .url
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        validate_mcp_url(&url)?;

        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(MCP_REQUEST_TIMEOUT_SECS))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("dev-commander-mcp/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to build MCP HTTP client: {err}"),
                )
            })?;

        let runtime = Arc::new(HttpRuntime {
            client,
            url,
            headers: config.headers.clone(),
            auth_kind: config.auth_kind,
            bearer_token_env_var: config.bearer_token_env_var.clone(),
            session_id: RwLock::new(None),
            protocol_version: RwLock::new(None),
            sse_task: AsyncMutex::new(None),
        });

        Ok(Arc::new(ActiveMcpSession {
            server_id: config.id.clone(),
            config_name: config.name.clone(),
            transport_kind: config.transport,
            runtime: TransportRuntime::Http(runtime),
            next_id: AtomicU64::new(1),
            meta: RwLock::new(SessionMeta {
                server_name: None,
                server_version: None,
                protocol_version: None,
                cached_tools: Vec::new(),
                cached_resources: Vec::new(),
                cached_prompts: Vec::new(),
                oauth_authenticated: false,
                health: McpServerHealth::Starting,
                last_error: None,
            }),
        }))
    }

    async fn spawn_http_sse_listener(
        &self,
        session: &Arc<ActiveMcpSession>,
        http: &Arc<HttpRuntime>,
    ) {
        let http_clone = Arc::clone(http);
        let sess_clone = Arc::clone(session);
        let secret_store = Arc::clone(&self.secret_store);
        let elicitations = Arc::clone(&self.pending_elicitations);
        let elic_id = Arc::clone(&self.next_elicitation_id);
        let event_tx = self.event_tx.clone();

        let task = tokio::spawn(async move {
            let Ok(headers) = resolve_http_auth_headers(
                &sess_clone.server_id,
                &http_clone,
                secret_store.as_ref(),
            )
            .await
            else {
                return;
            };
            // Separate client without the 30s request timeout for long-lived GET SSE stream.
            let Ok(sse_client) = Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(concat!("dev-commander-mcp/", env!("CARGO_PKG_VERSION")))
                .build()
            else {
                return;
            };
            let mut req = sse_client
                .get(&http_clone.url)
                .header("accept", "text/event-stream");
            if let Some(sid) = http_clone.session_id.read().await.clone() {
                req = req.header("mcp-session-id", sid);
            }
            if let Some(pv) = http_clone.protocol_version.read().await.clone() {
                req = req.header("mcp-protocol-version", pv);
            }
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let Ok(resp) = req.send().await else {
                return;
            };
            if !resp.status().is_success() {
                return;
            }
            let is_sse = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
            if !is_sse {
                return;
            }

            let mut stream = resp.bytes_stream();
            let mut line_buf = String::new();
            while let Some(Ok(chunk)) = stream.next().await {
                if line_buf.len() > 2 * 1024 * 1024 {
                    line_buf.clear();
                }
                line_buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = line_buf.find('\n') {
                    let line = line_buf[..pos].trim_end_matches('\r').to_string();
                    line_buf.drain(..=pos);
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let payload = data.trim();
                    if payload.is_empty() {
                        continue;
                    }
                    let Ok(val) = serde_json::from_str::<Value>(payload) else {
                        continue;
                    };
                    let method = val.get("method").and_then(Value::as_str).unwrap_or("");
                    if method == "notifications/tools/list_changed"
                        || method == "notifications/prompts/list_changed"
                        || method == "notifications/resources/list_changed"
                    {
                        let s = Arc::clone(&sess_clone);
                        let ev = event_tx.clone();
                        let store_ref = Arc::clone(&secret_store);
                        let elicit_ref = Arc::clone(&elicitations);
                        let elic_id_ref = Arc::clone(&elic_id);
                        let m = method.to_string();
                        tokio::spawn(async move {
                            handle_list_changed_notification(
                                &s,
                                &m,
                                store_ref.as_ref(),
                                &elicit_ref,
                                &elic_id_ref,
                                &ev,
                            )
                            .await;
                        });
                    } else if method == "elicitation/create" {
                        let rpc_id = val.get("id").cloned().unwrap_or(Value::Null);
                        let params = val.get("params").cloned().unwrap_or_else(|| json!({}));
                        let req_dto = build_elicitation_request(
                            &elic_id,
                            &sess_clone.server_id,
                            &sess_clone.config_name,
                            &params,
                        );
                        let (tx, rx) = oneshot::channel();
                        elicitations
                            .lock()
                            .await
                            .insert(req_dto.request_id.clone(), tx);
                        let _ = event_tx.send(McpClientEvent::ElicitationRequested {
                            request: req_dto.clone(),
                        });
                        let http_for_reply = Arc::clone(&http_clone);
                        let sid_for_reply = sess_clone.server_id.clone();
                        let store_for_reply = Arc::clone(&secret_store);
                        let elicit_map = Arc::clone(&elicitations);
                        tokio::spawn(async move {
                            let answer = tokio::time::timeout(
                                Duration::from_secs(ELICITATION_TIMEOUT_SECS),
                                rx,
                            )
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or(McpElicitationResponse {
                                action: McpElicitationAction::Cancel,
                                content: None,
                            });
                            elicit_map.lock().await.remove(&req_dto.request_id);
                            let reply = format_elicitation_jsonrpc_response(&rpc_id, &answer);
                            let _ = post_http_jsonrpc_fire_and_forget(
                                &sid_for_reply,
                                &http_for_reply,
                                store_for_reply.as_ref(),
                                &reply,
                            )
                            .await;
                        });
                    }
                }
            }
        });

        *http.sse_task.lock().await = Some(task);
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

    /// Calls `tools/list` on an active MCP server and updates its cached tool catalog.
    pub async fn list_tools(&self, server_id: &str) -> DcResult<Vec<McpToolInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "tools/list", json!({}))
            .await?;
        let tools = parse_tools_list(server_id, &val);
        session.meta.write().await.cached_tools = tools.clone();
        Ok(tools)
    }

    /// Returns cached tools across all running MCP servers (used by the autonomous agent loop).
    pub async fn list_all_cached_tools(&self) -> Vec<McpToolInfo> {
        let handles: Vec<Arc<ActiveMcpSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::new();
        for h in handles {
            let meta = h.meta.read().await;
            if meta.health == McpServerHealth::Running {
                out.extend(meta.cached_tools.clone());
            }
        }
        out
    }

    /// Calls `tools/call` on an active MCP server and returns secret-redacted text + raw JSON.
    pub async fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> DcResult<McpToolCallResult> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(
                &session,
                "tools/call",
                json!({
                    "name": tool_name,
                    "arguments": arguments,
                }),
            )
            .await?;

        let is_error = val.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let raw_content = val.get("content").cloned().unwrap_or_else(|| val.clone());
        let mut text_parts = Vec::new();
        if let Some(arr) = raw_content.as_array() {
            for item in arr {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    text_parts.push(t.to_string());
                } else {
                    text_parts.push(item.to_string());
                }
            }
        } else if let Some(s) = raw_content.as_str() {
            text_parts.push(s.to_string());
        } else {
            text_parts.push(raw_content.to_string());
        }
        let clean_text = redact_secrets_in_text(&text_parts.join("\n"));

        Ok(McpToolCallResult {
            server_id: server_id.to_string(),
            tool_name: tool_name.to_string(),
            is_error,
            content_text: clean_text,
            raw_content,
        })
    }

    /// Calls `resources/list` on an active MCP server.
    pub async fn list_resources(&self, server_id: &str) -> DcResult<Vec<McpResourceInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "resources/list", json!({}))
            .await?;
        let resources = parse_resources_list(server_id, &val);
        session.meta.write().await.cached_resources = resources.clone();
        Ok(resources)
    }

    /// Calls `resources/read` on an active MCP server and redacts any embedded secrets.
    pub async fn read_resource(&self, server_id: &str, uri: &str) -> DcResult<McpResourceContent> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "resources/read", json!({ "uri": uri }))
            .await?;

        let first = val
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());
        let mime_type = first
            .and_then(|c| c.get("mimeType"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let raw_text = first
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let clean_text = redact_secrets_in_text(&raw_text);

        Ok(McpResourceContent {
            server_id: server_id.to_string(),
            uri: uri.to_string(),
            mime_type,
            text: clean_text,
        })
    }

    /// Calls `prompts/list` on an active MCP server and updates its cached prompt catalog.
    pub async fn list_prompts(&self, server_id: &str) -> DcResult<Vec<McpPromptInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "prompts/list", json!({}))
            .await?;
        let prompts = parse_prompts_list(server_id, &val);
        session.meta.write().await.cached_prompts = prompts.clone();
        Ok(prompts)
    }

    /// Returns cached prompts across all running MCP servers (powers chat `/` slash commands).
    pub async fn list_all_cached_prompts(&self) -> Vec<McpPromptInfo> {
        let handles: Vec<Arc<ActiveMcpSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::new();
        for h in handles {
            let meta = h.meta.read().await;
            if meta.health == McpServerHealth::Running {
                out.extend(meta.cached_prompts.clone());
            }
        }
        out
    }

    /// Calls `prompts/get` on an active MCP server and redacts any embedded secrets.
    pub async fn get_prompt(
        &self,
        server_id: &str,
        name: &str,
        arguments: Value,
    ) -> DcResult<McpPromptGetResult> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(
                &session,
                "prompts/get",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            )
            .await?;
        let description = val
            .get("description")
            .and_then(Value::as_str)
            .map(redact_secrets_in_text);
        let mut messages = Vec::new();
        if let Some(arr) = val.get("messages").and_then(Value::as_array) {
            for item in arr {
                let role = item
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("user")
                    .to_string();
                let raw_text = if let Some(content) = item.get("content") {
                    if let Some(t) = content.get("text").and_then(Value::as_str) {
                        t.to_string()
                    } else if let Some(s) = content.as_str() {
                        s.to_string()
                    } else {
                        content.to_string()
                    }
                } else {
                    String::new()
                };
                messages.push(McpPromptMessage {
                    role,
                    text: redact_secrets_in_text(&raw_text),
                });
            }
        }
        Ok(McpPromptGetResult {
            server_id: server_id.to_string(),
            name: name.to_string(),
            description,
            messages,
        })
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

async fn handle_list_changed_notification(
    session: &Arc<ActiveMcpSession>,
    method: &str,
    secret_store: &dyn McpSecretStore,
    pending_elicitations: &PendingElicitationsMap,
    next_elicitation_id: &Arc<AtomicU64>,
    event_tx: &broadcast::Sender<McpClientEvent>,
) {
    match method {
        "notifications/tools/list_changed" => {
            if let Ok(val) = send_request_with_store(
                session,
                "tools/list",
                json!({}),
                secret_store,
                pending_elicitations,
                next_elicitation_id,
                event_tx,
            )
            .await
            {
                let tools = parse_tools_list(&session.server_id, &val);
                session.meta.write().await.cached_tools = tools.clone();
                let _ = event_tx.send(McpClientEvent::ToolsListChanged {
                    server_id: session.server_id.clone(),
                    tools,
                });
            }
        }
        "notifications/prompts/list_changed" => {
            if let Ok(val) = send_request_with_store(
                session,
                "prompts/list",
                json!({}),
                secret_store,
                pending_elicitations,
                next_elicitation_id,
                event_tx,
            )
            .await
            {
                let prompts = parse_prompts_list(&session.server_id, &val);
                session.meta.write().await.cached_prompts = prompts.clone();
                let _ = event_tx.send(McpClientEvent::PromptsListChanged {
                    server_id: session.server_id.clone(),
                    prompts,
                });
            }
        }
        "notifications/resources/list_changed" => {
            if let Ok(val) = send_request_with_store(
                session,
                "resources/list",
                json!({}),
                secret_store,
                pending_elicitations,
                next_elicitation_id,
                event_tx,
            )
            .await
            {
                let resources = parse_resources_list(&session.server_id, &val);
                session.meta.write().await.cached_resources = resources.clone();
                let _ = event_tx.send(McpClientEvent::ResourcesListChanged {
                    server_id: session.server_id.clone(),
                    resources,
                });
            }
        }
        _ => {}
    }
}

async fn send_request_with_store(
    session: &Arc<ActiveMcpSession>,
    method: &str,
    params: Value,
    secret_store: &dyn McpSecretStore,
    pending_elicitations: &PendingElicitationsMap,
    next_elicitation_id: &Arc<AtomicU64>,
    event_tx: &broadcast::Sender<McpClientEvent>,
) -> DcResult<Value> {
    let id = session.next_id.fetch_add(1, Ordering::SeqCst);
    let payload = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });

    let response_val = match &session.runtime {
        TransportRuntime::Stdio(stdio) => {
            let mut line = serde_json::to_string(&payload).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to serialize MCP JSON-RPC request: {err}"),
                )
            })?;
            line.push('\n');

            let (tx, rx) = oneshot::channel();
            stdio.pending_requests.lock().await.insert(id, tx);

            {
                let mut stdin = stdio.stdin.lock().await;
                if let Err(err) = stdin.write_all(line.as_bytes()).await {
                    stdio.pending_requests.lock().await.remove(&id);
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to write to MCP stdio process: {err}"),
                    ));
                }
                if let Err(err) = stdin.flush().await {
                    stdio.pending_requests.lock().await.remove(&id);
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to flush MCP stdio stdin: {err}"),
                    ));
                }
            }

            let res = tokio::time::timeout(Duration::from_secs(MCP_REQUEST_TIMEOUT_SECS), rx).await;
            match res {
                Ok(Ok(val)) => val,
                Ok(Err(_)) => {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!(
                            "MCP server '{}' closed stdout before responding to '{method}'",
                            session.server_id
                        ),
                    ));
                }
                Err(_) => {
                    stdio.pending_requests.lock().await.remove(&id);
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        format!(
                            "MCP server '{}' timed out waiting for '{method}'",
                            session.server_id
                        ),
                    ));
                }
            }
        }
        TransportRuntime::Http(http) => {
            send_http_jsonrpc_with_retry(
                session,
                http,
                method,
                id,
                &payload,
                secret_store,
                pending_elicitations,
                next_elicitation_id,
                event_tx,
            )
            .await?
        }
    };

    if let Some(err_obj) = response_val.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("MCP server returned JSON-RPC error");
        return Err(DcError::new(
            DcErrorCode::Internal,
            redact_secrets_in_text(msg),
        ));
    }

    Ok(response_val.get("result").cloned().unwrap_or(Value::Null))
}

#[allow(clippy::too_many_arguments)]
async fn send_http_jsonrpc_with_retry(
    session: &Arc<ActiveMcpSession>,
    http: &Arc<HttpRuntime>,
    method: &str,
    id: u64,
    payload: &Value,
    secret_store: &dyn McpSecretStore,
    pending_elicitations: &PendingElicitationsMap,
    next_elicitation_id: &Arc<AtomicU64>,
    event_tx: &broadcast::Sender<McpClientEvent>,
) -> DcResult<Value> {
    let mut attempted_refresh = false;
    loop {
        let auth_headers =
            resolve_http_auth_headers(&session.server_id, http, secret_store).await?;
        let mut req = http
            .client
            .post(&http.url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .json(payload);
        if let Some(sid) = http.session_id.read().await.clone() {
            req = req.header("mcp-session-id", sid);
        }
        if let Some(pv) = http.protocol_version.read().await.clone() {
            req = req.header("mcp-protocol-version", pv);
        }
        for (k, v) in auth_headers {
            req = req.header(k, v);
        }

        let resp = req.send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "MCP HTTP request '{method}' failed: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;

        if let Some(sid) = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            *http.session_id.write().await = Some(sid.to_string());
        }

        let status = resp.status();
        // Automatic OAuth 2.1 refresh on 401 Unauthorized (once per request)
        if status.as_u16() == 401 && !attempted_refresh && http.auth_kind == McpAuthKind::OAuth2 {
            attempted_refresh = true;
            let www_auth = resp
                .headers()
                .get(reqwest::header::WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);
            if let Ok(Some(existing)) =
                load_oauth_token_record(secret_store, &session.server_id, &http.url)
                && existing.refresh_token.is_some()
                && refresh_oauth_token(secret_store, &session.server_id, &http.url, &existing)
                    .await
                    .is_ok()
            {
                continue;
            }
            let prm_hint = www_auth
                .as_deref()
                .and_then(parse_www_authenticate_resource_metadata)
                .map(|u| format!(" (resource_metadata: {u})"))
                .unwrap_or_default();
            session.meta.write().await.health = McpServerHealth::AuthRequired;
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "MCP server '{}' requires OAuth 2.1 authentication (HTTP 401){prm_hint}",
                    session.server_id
                ),
            ));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = read_bounded_response_bytes(resp, MAX_MCP_HTTP_RESPONSE_BYTES).await?;
        let body = String::from_utf8_lossy(&bytes).into_owned();

        if !status.is_success() {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!(
                    "MCP server '{}' returned HTTP {}: {}",
                    session.server_id,
                    status.as_u16(),
                    redact_secrets_in_text(&body)
                ),
            ));
        }

        if content_type.contains("text/event-stream") {
            return parse_sse_response_and_handle_sidebands(
                session,
                http,
                &body,
                id,
                secret_store,
                pending_elicitations,
                next_elicitation_id,
                event_tx,
            )
            .await;
        }
        return serde_json::from_str(&body).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Invalid JSON-RPC response from MCP HTTP server: {err}"),
            )
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn parse_sse_response_and_handle_sidebands(
    session: &Arc<ActiveMcpSession>,
    http: &Arc<HttpRuntime>,
    body: &str,
    expected_id: u64,
    secret_store: &dyn McpSecretStore,
    pending_elicitations: &PendingElicitationsMap,
    next_elicitation_id: &Arc<AtomicU64>,
    event_tx: &broadcast::Sender<McpClientEvent>,
) -> DcResult<Value> {
    let mut last_parsed: Option<Value> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let payload = data.trim();
        if payload.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        if val.get("method").and_then(Value::as_str) == Some("elicitation/create") {
            let rpc_id = val.get("id").cloned().unwrap_or(Value::Null);
            let params = val.get("params").cloned().unwrap_or_else(|| json!({}));
            let req = build_elicitation_request(
                next_elicitation_id,
                &session.server_id,
                &session.config_name,
                &params,
            );
            let (tx, rx) = oneshot::channel();
            pending_elicitations
                .lock()
                .await
                .insert(req.request_id.clone(), tx);
            let _ = event_tx.send(McpClientEvent::ElicitationRequested {
                request: req.clone(),
            });
            let answer = tokio::time::timeout(Duration::from_secs(ELICITATION_TIMEOUT_SECS), rx)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(McpElicitationResponse {
                    action: McpElicitationAction::Cancel,
                    content: None,
                });
            pending_elicitations.lock().await.remove(&req.request_id);
            let reply = format_elicitation_jsonrpc_response(&rpc_id, &answer);
            let _ =
                post_http_jsonrpc_fire_and_forget(&session.server_id, http, secret_store, &reply)
                    .await;
            continue;
        }
        if extract_u64_id(&val) == Some(expected_id) {
            return Ok(val);
        }
        last_parsed = Some(val);
    }
    last_parsed.ok_or_else(|| {
        DcError::new(
            DcErrorCode::Internal,
            "MCP SSE response contained no JSON-RPC payload",
        )
    })
}

async fn post_http_jsonrpc_fire_and_forget(
    server_id: &str,
    http: &HttpRuntime,
    secret_store: &dyn McpSecretStore,
    payload: &Value,
) -> DcResult<()> {
    let auth_headers = resolve_http_auth_headers(server_id, http, secret_store).await?;
    let mut req = http
        .client
        .post(&http.url)
        .header("content-type", "application/json")
        .json(payload);
    if let Some(sid) = http.session_id.read().await.clone() {
        req = req.header("mcp-session-id", sid);
    }
    if let Some(pv) = http.protocol_version.read().await.clone() {
        req = req.header("mcp-protocol-version", pv);
    }
    for (k, v) in auth_headers {
        req = req.header(k, v);
    }
    let _ = req.send().await;
    Ok(())
}

async fn resolve_http_auth_headers(
    server_id: &str,
    http: &HttpRuntime,
    secret_store: &dyn McpSecretStore,
) -> DcResult<Vec<(String, String)>> {
    let mut resolved = Vec::new();
    let mut has_auth_header = false;

    for (k, v) in &http.headers {
        let expanded = expand_env_placeholders(v, true)?;
        if k.eq_ignore_ascii_case("authorization") {
            has_auth_header = true;
        }
        resolved.push((k.clone(), expanded));
    }

    if !has_auth_header {
        match http.auth_kind {
            McpAuthKind::None => {}
            McpAuthKind::Bearer => {
                if let Some(ref env_var) = http.bearer_token_env_var {
                    let var_name = env_var.trim();
                    if !var_name.is_empty() {
                        let token = std::env::var(var_name)
                            .ok()
                            .or_else(|| secret_store.get_secret(var_name).ok().flatten())
                            .ok_or_else(|| {
                                DcError::new(
                                    DcErrorCode::PermissionDenied,
                                    format!(
                                        "Bearer token '{var_name}' is not set in environment or OS Keychain"
                                    ),
                                )
                            })?;
                        resolved.push(("Authorization".to_string(), format!("Bearer {token}")));
                    }
                }
            }
            McpAuthKind::OAuth2 => {
                if let Some(mut record) =
                    load_oauth_token_record(secret_store, server_id, &http.url)?
                {
                    let now_secs = current_epoch_ms() / 1000;
                    if record.is_expired_or_near(now_secs) && record.refresh_token.is_some() {
                        record = refresh_oauth_token(secret_store, server_id, &http.url, &record)
                            .await?;
                    }
                    resolved.push((
                        "Authorization".to_string(),
                        format!("Bearer {}", record.access_token),
                    ));
                }
            }
        }
    }

    Ok(resolved)
}

async fn read_next_jsonrpc_message(reader: &mut BufReader<ChildStdout>) -> DcResult<Option<Value>> {
    let mut line = String::new();
    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read from MCP server stdout: {err}"),
            )
        })?;
        if bytes_read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let payload_str = if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let content_len = rest.trim().parse::<usize>().map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Invalid MCP Content-Length header: {err}"),
                )
            })?;
            if content_len > MAX_MCP_HTTP_RESPONSE_BYTES {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "MCP stdio frame exceeded maximum size limit",
                ));
            }
            let mut hdr = String::new();
            loop {
                hdr.clear();
                let n = reader.read_line(&mut hdr).await.map_err(|err| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed reading MCP header: {err}"),
                    )
                })?;
                if n == 0 || hdr.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0u8; content_len];
            reader.read_exact(&mut body).await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed reading MCP framed body: {err}"),
                )
            })?;
            String::from_utf8(body).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Invalid UTF-8 in MCP framed response: {err}"),
                )
            })?
        } else {
            trimmed.to_string()
        };

        if let Ok(val) = serde_json::from_str::<Value>(&payload_str) {
            return Ok(Some(val));
        }
    }
}

fn extract_u64_id(val: &Value) -> Option<u64> {
    val.get("id").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
    })
}

fn build_elicitation_request(
    next_id: &AtomicU64,
    server_id: &str,
    server_name: &str,
    params: &Value,
) -> McpElicitationRequest {
    let seq = next_id.fetch_add(1, Ordering::SeqCst);
    let mode = match params.get("mode").and_then(Value::as_str) {
        Some("url") => McpElicitationMode::Url,
        _ => McpElicitationMode::Form,
    };
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("MCP server requests additional input.")
        .to_string();
    let requested_schema = params.get("requestedSchema").cloned();
    let url = params
        .get("url")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let target_host = url
        .as_deref()
        .and_then(|u| reqwest::Url::parse(u).ok())
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned));

    McpElicitationRequest {
        request_id: format!("elicit-{seq}"),
        server_id: server_id.to_string(),
        server_name: server_name.to_string(),
        mode,
        message: redact_secrets_in_text(&message),
        requested_schema,
        url,
        target_host,
    }
}

fn format_elicitation_jsonrpc_response(id: &Value, resp: &McpElicitationResponse) -> Value {
    let action_str = match resp.action {
        McpElicitationAction::Accept => "accept",
        McpElicitationAction::Decline => "decline",
        McpElicitationAction::Cancel => "cancel",
    };
    let mut result = serde_json::Map::new();
    result.insert("action".to_string(), Value::String(action_str.to_string()));
    if resp.action == McpElicitationAction::Accept
        && let Some(content) = &resp.content
    {
        result.insert("content".to_string(), content.clone());
    }
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": Value::Object(result)
    })
}

fn parse_tools_list(server_id: &str, val: &Value) -> Vec<McpToolInfo> {
    let Some(arr) = val.get("tools").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let input_schema = item
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
            Some(McpToolInfo {
                server_id: server_id.to_string(),
                name,
                description,
                input_schema,
            })
        })
        .collect()
}

fn parse_resources_list(server_id: &str, val: &Value) -> Vec<McpResourceInfo> {
    let Some(arr) = val.get("resources").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let uri = item.get("uri")?.as_str()?.to_string();
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&uri)
                .to_string();
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let mime_type = item
                .get("mimeType")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(McpResourceInfo {
                server_id: server_id.to_string(),
                uri,
                name,
                description,
                mime_type,
            })
        })
        .collect()
}

fn parse_prompts_list(server_id: &str, val: &Value) -> Vec<McpPromptInfo> {
    let Some(arr) = val.get("prompts").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let arguments = item
                .get("arguments")
                .and_then(Value::as_array)
                .map(|args| {
                    args.iter()
                        .filter_map(|a| {
                            let arg_name = a.get("name")?.as_str()?.to_string();
                            Some(McpPromptArgument {
                                name: arg_name,
                                description: a
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .map(ToOwned::to_owned),
                                required: a
                                    .get("required")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(McpPromptInfo {
                server_id: server_id.to_string(),
                name,
                title,
                description,
                arguments,
            })
        })
        .collect()
}
