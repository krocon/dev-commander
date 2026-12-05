//! MCP server registry, real async JSON-RPC 2.0 client runtime (Stdio & SSE/Streamable-HTTP),
//! and opt-in read-only IDE MCP bridge (`crates/dc-ai`).

use crate::agent::redact_agent_secrets;
use crate::models::{
    McpIdeToolDescriptor, McpResourceContent, McpResourceInfo, McpServerConfig, McpServerHealth,
    McpServerStatus, McpToolCallResult, McpToolInfo, McpTransportKind, looks_like_raw_secret,
    redact_secrets_in_text, validate_provider_base_url,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

/// Persistent filename stored inside the Dev Commander configuration directory.
pub const MCP_SERVERS_FILE_NAME: &str = "mcp_servers.json";

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_STDERR_LINES: usize = 64;
const MCP_REQUEST_TIMEOUT_SECS: u64 = 30;

/// Loads configured MCP servers from `<config_dir>/mcp_servers.json`.
///
/// Returns an empty list if the file does not exist yet.
pub fn load_mcp_servers(config_dir: &Path) -> DcResult<Vec<McpServerConfig>> {
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    Ok(read_json_optional(&target)?.unwrap_or_default())
}

/// Validates and atomically persists MCP server configurations to `<config_dir>/mcp_servers.json`.
pub fn save_mcp_servers(config_dir: &Path, servers: &[McpServerConfig]) -> DcResult<()> {
    for server in servers {
        validate_mcp_server(server)?;
    }
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    atomic_write_json(&target, &servers)
}

/// Validates an individual MCP server configuration and prevents plaintext secret persistence.
pub fn validate_mcp_server(server: &McpServerConfig) -> DcResult<()> {
    if server.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server id must not be empty",
        ));
    }
    if server.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server name must not be empty",
        ));
    }
    match server.transport {
        McpTransportKind::Stdio => {
            if server.command.trim().is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "MCP server command must not be empty for stdio transport",
                ));
            }
        }
        McpTransportKind::Sse => {
            let Some(url) = server
                .url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
            else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "MCP server url must not be empty for SSE/HTTP transport",
                ));
            };
            validate_provider_base_url(url)?;
        }
    }
    for arg in &server.args {
        if looks_like_raw_secret(arg) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server args must not contain raw API keys or bearer tokens; pass environment variables instead",
            ));
        }
    }
    for (k, v) in &server.env {
        if k.trim().is_empty() || looks_like_raw_secret(v) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server env entries must not embed raw API keys or bearer tokens",
            ));
        }
    }
    Ok(())
}

/// Returns the list of IDE context tools exposed over MCP.
///
/// Enforces an explicit opt-in security boundary: returns an empty list unless `opt_in == true`.
pub fn list_exposed_ide_tools(opt_in: bool) -> Vec<McpIdeToolDescriptor> {
    if !opt_in {
        return Vec::new();
    }

    vec![
        McpIdeToolDescriptor {
            name: "ide_get_open_files".to_string(),
            title: "Read Open Editor Files".to_string(),
            description: "Lists currently open editor tabs and returns bounded previews of active workspace buffers.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_diagnostics".to_string(),
            title: "Read LSP Diagnostics".to_string(),
            description: "Returns current compiler, TypeScript, and Rust Clippy diagnostics for open workspace files.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_selection".to_string(),
            title: "Read Active Selection".to_string(),
            description: "Returns the active editor selection and surrounding line numbers for targeted assistance.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_git_diff".to_string(),
            title: "Read Working Tree Diff".to_string(),
            description: "Returns staged or unstaged git diff hunks for the active workspace repository.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
    ]
}

/// Returns the exposed IDE context tools for a specific MCP server config.
///
/// Both `server.enabled` and `server.expose_ide_context_opt_in` must be `true`.
pub fn list_exposed_tools_for_server(server: &McpServerConfig) -> Vec<McpIdeToolDescriptor> {
    list_exposed_ide_tools(server.enabled && server.expose_ide_context_opt_in)
}

// ---------------------------------------------------------------------------
// Live Async JSON-RPC 2.0 MCP Client Runtime (Stdio + SSE/Streamable HTTP)
// ---------------------------------------------------------------------------

struct StdioConnection {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    stderr_lines: Arc<Mutex<VecDeque<String>>>,
}

struct SseConnection {
    client: Client,
    url: String,
    session_id: Option<String>,
}

enum McpTransportConn {
    Stdio(Box<StdioConnection>),
    Sse(SseConnection),
}

struct ActiveMcpSession {
    server_id: String,
    transport: McpTransportKind,
    conn: McpTransportConn,
    next_id: AtomicU64,
    server_name: Option<String>,
    server_version: Option<String>,
    protocol_version: Option<String>,
    cached_tools: Vec<McpToolInfo>,
    cached_resources: Vec<McpResourceInfo>,
    health: McpServerHealth,
    last_error: Option<String>,
}

impl ActiveMcpSession {
    async fn send_request(&mut self, method: &str, params: Value) -> DcResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        let response_val = match &mut self.conn {
            McpTransportConn::Stdio(stdio) => {
                let mut line = serde_json::to_string(&payload).map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to serialize MCP JSON-RPC request: {err}"),
                    )
                })?;
                line.push('\n');
                stdio
                    .stdin
                    .write_all(line.as_bytes())
                    .await
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::IoError,
                            format!("Failed to write to MCP stdio process: {err}"),
                        )
                    })?;
                stdio.stdin.flush().await.map_err(|err| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to flush MCP stdio stdin: {err}"),
                    )
                })?;

                tokio::time::timeout(
                    Duration::from_secs(MCP_REQUEST_TIMEOUT_SECS),
                    read_matching_jsonrpc_response(&mut stdio.stdout, id),
                )
                .await
                .map_err(|_| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!(
                            "MCP server '{}' timed out waiting for '{method}'",
                            self.server_id
                        ),
                    )
                })??
            }
            McpTransportConn::Sse(sse) => {
                let mut req = sse
                    .client
                    .post(&sse.url)
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .json(&payload);
                if let Some(session_id) = &sse.session_id {
                    req = req.header("mcp-session-id", session_id);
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
                    sse.session_id = Some(sid.to_string());
                }

                let status = resp.status();
                let content_type = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let body = resp.text().await.map_err(|err| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to read MCP HTTP response: {err}"),
                    )
                })?;

                if !status.is_success() {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        format!(
                            "MCP server '{}' returned HTTP {}: {}",
                            self.server_id,
                            status.as_u16(),
                            redact_secrets_in_text(&body)
                        ),
                    ));
                }

                if content_type.contains("text/event-stream") {
                    extract_jsonrpc_from_sse(&body, id)?
                } else {
                    serde_json::from_str(&body).map_err(|err| {
                        DcError::new(
                            DcErrorCode::Internal,
                            format!("Invalid JSON-RPC response from MCP HTTP server: {err}"),
                        )
                    })?
                }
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

    async fn send_notification(&mut self, method: &str, params: Value) -> DcResult<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        match &mut self.conn {
            McpTransportConn::Stdio(stdio) => {
                let mut line = serde_json::to_string(&payload).map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to serialize MCP notification: {err}"),
                    )
                })?;
                line.push('\n');
                stdio
                    .stdin
                    .write_all(line.as_bytes())
                    .await
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::IoError,
                            format!("Failed to write MCP notification: {err}"),
                        )
                    })?;
                let _ = stdio.stdin.flush().await;
            }
            McpTransportConn::Sse(sse) => {
                let mut req = sse
                    .client
                    .post(&sse.url)
                    .header("content-type", "application/json")
                    .json(&payload);
                if let Some(session_id) = &sse.session_id {
                    req = req.header("mcp-session-id", session_id);
                }
                let _ = req.send().await;
            }
        }
        Ok(())
    }

    async fn status_snapshot(&self) -> McpServerStatus {
        let recent_stderr = match &self.conn {
            McpTransportConn::Stdio(stdio) => {
                let guard = stdio.stderr_lines.lock().await;
                guard.iter().cloned().collect()
            }
            McpTransportConn::Sse(_) => Vec::new(),
        };
        McpServerStatus {
            server_id: self.server_id.clone(),
            transport: self.transport,
            health: self.health,
            server_name: self.server_name.clone(),
            server_version: self.server_version.clone(),
            protocol_version: self.protocol_version.clone(),
            tool_count: self.cached_tools.len(),
            resource_count: self.cached_resources.len(),
            last_error: self.last_error.clone(),
            recent_stderr,
        }
    }

    async fn shutdown(&mut self) {
        if let McpTransportConn::Stdio(stdio) = &mut self.conn {
            let _ = stdio.child.kill().await;
            let _ = stdio.child.wait().await;
        }
        self.health = McpServerHealth::Stopped;
    }
}

/// Manages active async MCP JSON-RPC 2.0 server sessions (Stdio and SSE/Streamable-HTTP).
#[derive(Default)]
pub struct McpClientManager {
    sessions: Mutex<HashMap<String, Arc<Mutex<ActiveMcpSession>>>>,
    last_errors: Mutex<HashMap<String, String>>,
}

impl McpClientManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts and initializes an MCP server session, enforcing Workspace Trust for stdio processes.
    pub async fn start_server(
        &self,
        config: &McpServerConfig,
        workspace_root: &Path,
        workspace_trusted: bool,
    ) -> DcResult<McpServerStatus> {
        validate_mcp_server(config)?;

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

        // Stop any existing session with the same id before restarting cleanly.
        let _ = self.stop_server(&config.id).await;

        let conn = match config.transport {
            McpTransportKind::Stdio => {
                let mut cmd = Command::new(&config.command);
                cmd.args(&config.args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true);
                if workspace_root.is_dir() {
                    cmd.current_dir(workspace_root);
                }
                for (k, v) in &config.env {
                    cmd.env(k, v);
                }

                let mut child = cmd.spawn().map_err(|err| {
                    let msg = format!(
                        "Failed to spawn MCP server '{}' ({}): {err}",
                        config.name, config.command
                    );
                    DcError::new(DcErrorCode::IoError, msg)
                })?;

                let stdin = child.stdin.take().ok_or_else(|| {
                    DcError::new(DcErrorCode::IoError, "MCP child process stdin unavailable")
                })?;
                let stdout = child.stdout.take().ok_or_else(|| {
                    DcError::new(DcErrorCode::IoError, "MCP child process stdout unavailable")
                })?;
                let stderr_lines = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_STDERR_LINES)));
                if let Some(stderr) = child.stderr.take() {
                    let ring = Arc::clone(&stderr_lines);
                    tokio::spawn(async move {
                        let mut reader = BufReader::new(stderr).lines();
                        while let Ok(Some(line)) = reader.next_line().await {
                            let (clean, _) = redact_agent_secrets(&line);
                            let mut guard = ring.lock().await;
                            if guard.len() >= MAX_STDERR_LINES {
                                guard.pop_front();
                            }
                            guard.push_back(clean);
                        }
                    });
                }

                McpTransportConn::Stdio(Box::new(StdioConnection {
                    child,
                    stdin,
                    stdout: BufReader::new(stdout),
                    stderr_lines,
                }))
            }
            McpTransportKind::Sse => {
                let url = config
                    .url
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string();
                let client = Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .timeout(Duration::from_secs(MCP_REQUEST_TIMEOUT_SECS))
                    .user_agent("dev-commander-mcp/0.1")
                    .build()
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::Internal,
                            format!("Failed to build MCP HTTP client: {err}"),
                        )
                    })?;
                McpTransportConn::Sse(SseConnection {
                    client,
                    url,
                    session_id: None,
                })
            }
        };

        let mut session = ActiveMcpSession {
            server_id: config.id.clone(),
            transport: config.transport,
            conn,
            next_id: AtomicU64::new(1),
            server_name: None,
            server_version: None,
            protocol_version: None,
            cached_tools: Vec::new(),
            cached_resources: Vec::new(),
            health: McpServerHealth::Starting,
            last_error: None,
        };

        // JSON-RPC 2.0 MCP `initialize` handshake
        let init_result = session
            .send_request(
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "roots": { "listChanged": false },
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
                session.shutdown().await;
                self.last_errors
                    .lock()
                    .await
                    .insert(config.id.clone(), err.message.clone());
                return Err(err);
            }
        };

        session.protocol_version = init_val
            .get("protocolVersion")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        session.server_name = init_val
            .get("serverInfo")
            .and_then(|s| s.get("name"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        session.server_version = init_val
            .get("serverInfo")
            .and_then(|s| s.get("version"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        let _ = session
            .send_notification("notifications/initialized", json!({}))
            .await;

        // Discover initial tools & resources (best-effort if server doesn't implement resources).
        if let Ok(tools_val) = session.send_request("tools/list", json!({})).await {
            session.cached_tools = parse_tools_list(&config.id, &tools_val);
        }
        if let Ok(res_val) = session.send_request("resources/list", json!({})).await {
            session.cached_resources = parse_resources_list(&config.id, &res_val);
        }

        session.health = McpServerHealth::Running;
        let status = session.status_snapshot().await;
        self.last_errors.lock().await.remove(&config.id);
        self.sessions
            .lock()
            .await
            .insert(config.id.clone(), Arc::new(Mutex::new(session)));
        Ok(status)
    }

    /// Stops a running MCP server session cleanly.
    pub async fn stop_server(&self, server_id: &str) -> DcResult<()> {
        let removed = self.sessions.lock().await.remove(server_id);
        if let Some(session) = removed {
            let mut guard = session.lock().await;
            guard.shutdown().await;
        }
        Ok(())
    }

    /// Returns the live status of a specific MCP server id.
    pub async fn server_status(&self, server_id: &str) -> McpServerStatus {
        let maybe_session = self.sessions.lock().await.get(server_id).cloned();
        if let Some(session) = maybe_session {
            return session.lock().await.status_snapshot().await;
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
            last_error,
            recent_stderr: Vec::new(),
        }
    }

    /// Lists statuses of all currently active MCP sessions.
    pub async fn list_all_statuses(&self) -> Vec<McpServerStatus> {
        let handles: Vec<Arc<Mutex<ActiveMcpSession>>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(h.lock().await.status_snapshot().await);
        }
        out.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        out
    }

    /// Calls `tools/list` on an active MCP server and updates its cached tool catalog.
    pub async fn list_tools(&self, server_id: &str) -> DcResult<Vec<McpToolInfo>> {
        let session = self.require_session(server_id).await?;
        let mut guard = session.lock().await;
        let val = guard.send_request("tools/list", json!({})).await?;
        let tools = parse_tools_list(server_id, &val);
        guard.cached_tools = tools.clone();
        Ok(tools)
    }

    /// Returns cached tools across all running MCP servers (used by the autonomous agent loop).
    pub async fn list_all_cached_tools(&self) -> Vec<McpToolInfo> {
        let handles: Vec<Arc<Mutex<ActiveMcpSession>>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::new();
        for h in handles {
            let guard = h.lock().await;
            if guard.health == McpServerHealth::Running {
                out.extend(guard.cached_tools.clone());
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
        let mut guard = session.lock().await;
        let val = guard
            .send_request(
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
        let (clean_text, _) = redact_agent_secrets(&text_parts.join("\n"));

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
        let mut guard = session.lock().await;
        let val = guard.send_request("resources/list", json!({})).await?;
        let resources = parse_resources_list(server_id, &val);
        guard.cached_resources = resources.clone();
        Ok(resources)
    }

    /// Calls `resources/read` on an active MCP server and redacts any embedded secrets.
    pub async fn read_resource(&self, server_id: &str, uri: &str) -> DcResult<McpResourceContent> {
        let session = self.require_session(server_id).await?;
        let mut guard = session.lock().await;
        let val = guard
            .send_request("resources/read", json!({ "uri": uri }))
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
        let (clean_text, _) = redact_agent_secrets(&raw_text);

        Ok(McpResourceContent {
            server_id: server_id.to_string(),
            uri: uri.to_string(),
            mime_type,
            text: clean_text,
        })
    }

    async fn require_session(&self, server_id: &str) -> DcResult<Arc<Mutex<ActiveMcpSession>>> {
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

async fn read_matching_jsonrpc_response(
    reader: &mut BufReader<ChildStdout>,
    expected_id: u64,
) -> DcResult<Value> {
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
            return Err(DcError::new(
                DcErrorCode::IoError,
                "MCP server closed stdout unexpectedly before responding",
            ));
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Support both standard MCP newline-delimited JSON and Content-Length framing.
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
            // Consume remaining header lines until blank line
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

        let Ok(val) = serde_json::from_str::<Value>(&payload_str) else {
            // Skip stray non-JSON diagnostic log lines printed by third-party MCP servers.
            continue;
        };

        let matches_id = val
            .get("id")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
            })
            .is_some_and(|id| id == expected_id);

        if matches_id {
            return Ok(val);
        }
    }
}

fn extract_jsonrpc_from_sse(body: &str, expected_id: u64) -> DcResult<Value> {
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
        if let Ok(val) = serde_json::from_str::<Value>(payload) {
            if val.get("id").and_then(Value::as_u64) == Some(expected_id) {
                return Ok(val);
            }
            last_parsed = Some(val);
        }
    }
    last_parsed.ok_or_else(|| {
        DcError::new(
            DcErrorCode::Internal,
            "MCP SSE response contained no JSON-RPC payload",
        )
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

// ---------------------------------------------------------------------------
// Opt-in Local IDE MCP Bridge (JSON-RPC 2.0 Dispatcher for the 4 Read-Only IDE Tools)
// ---------------------------------------------------------------------------

/// Bounded read-only IDE context snapshot supplied to the opt-in local MCP bridge.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpBridgeSnapshot {
    pub open_files: Vec<String>,
    pub diagnostics_summary: String,
    pub active_selection: String,
    pub git_diff: String,
}

/// Handles a single JSON-RPC 2.0 MCP request targeting the local opt-in IDE context bridge.
///
/// Strictly enforces `opt_in == true`: when disabled, `tools/list` returns empty and `tools/call`
/// returns JSON-RPC error `-32001` (opt-in required). All returned text is secret-redacted.
pub fn handle_ide_bridge_jsonrpc(
    request: &Value,
    opt_in: bool,
    snapshot: &IdeMcpBridgeSnapshot,
) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");

    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "dev-commander-ide-bridge",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            },
        }),
        "tools/list" => {
            let tools: Vec<Value> = list_exposed_ide_tools(opt_in)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": { "type": "object", "properties": {} },
                    })
                })
                .collect();
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools },
            })
        }
        "tools/call" => {
            if !opt_in {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32001,
                        "message": "IDE MCP context exposure is disabled; enable explicit opt-in first.",
                    },
                });
            }
            let tool_name = request
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_text = match tool_name {
                "ide_get_open_files" => snapshot.open_files.join("\n"),
                "ide_get_diagnostics" => snapshot.diagnostics_summary.clone(),
                "ide_get_selection" => snapshot.active_selection.clone(),
                "ide_get_git_diff" => snapshot.git_diff.clone(),
                other => {
                    return json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": format!("Unknown IDE MCP tool: {other}"),
                        },
                    });
                }
            };
            let (clean, _) = redact_agent_secrets(&raw_text);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean }],
                    "isError": false,
                },
            })
        }
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Unsupported MCP method: {other}"),
            },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const NODE_STDIO_MCP_SERVER_SCRIPT: &str = r#"
const readline = require('readline');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  let req;
  try { req = JSON.parse(line); } catch { return; }
  if (req.id === undefined || req.id === null) return;
  if (req.method === 'initialize') {
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: req.id,
      result: {
        protocolVersion: '2024-11-05',
        capabilities: { tools: {}, resources: {} },
        serverInfo: { name: 'dc-test-mcp', version: '1.2.3' }
      }
    }) + '\n');
  } else if (req.method === 'tools/list') {
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: req.id,
      result: {
        tools: [{
          name: 'echo_upper',
          description: 'Converts input text to uppercase',
          inputSchema: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] }
        }]
      }
    }) + '\n');
  } else if (req.method === 'tools/call') {
    const input = (req.params && req.params.arguments && req.params.arguments.text) || '';
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: req.id,
      result: {
        content: [{ type: 'text', text: String(input).toUpperCase() }],
        isError: false
      }
    }) + '\n');
  } else if (req.method === 'resources/list') {
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: req.id,
      result: {
        resources: [{ uri: 'memo://readme', name: 'Readme Memo', mimeType: 'text/plain' }]
      }
    }) + '\n');
  } else if (req.method === 'resources/read') {
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      id: req.id,
      result: {
        contents: [{ uri: 'memo://readme', mimeType: 'text/plain', text: 'MCP Resource OK' }]
      }
    }) + '\n');
  }
});
"#;

    #[tokio::test]
    async fn stdio_mcp_client_handshake_tools_resources_and_restricted_mode_refusal() {
        let ws = TempDir::new().expect("temp ws");
        let server_cfg = McpServerConfig {
            id: "test-stdio".to_string(),
            name: "Test Stdio MCP".to_string(),
            command: "node".to_string(),
            args: vec!["-e".to_string(), NODE_STDIO_MCP_SERVER_SCRIPT.to_string()],
            enabled: true,
            expose_ide_context_opt_in: false,
            transport: McpTransportKind::Stdio,
            url: None,
            env: BTreeMap::new(),
        };

        let manager = McpClientManager::new();

        // 1. Restricted Mode MUST refuse to spawn stdio MCP server!
        let denied = manager
            .start_server(&server_cfg, ws.path(), false)
            .await
            .expect_err("untrusted workspace must block stdio MCP spawn");
        assert_eq!(denied.code, DcErrorCode::PermissionDenied);

        // 2. Trusted workspace spawns real stdio JSON-RPC 2.0 server and runs full protocol.
        let status = manager
            .start_server(&server_cfg, ws.path(), true)
            .await
            .expect("start stdio mcp server");
        assert_eq!(status.health, McpServerHealth::Running);
        assert_eq!(status.server_name.as_deref(), Some("dc-test-mcp"));
        assert_eq!(status.server_version.as_deref(), Some("1.2.3"));
        assert_eq!(status.tool_count, 1);
        assert_eq!(status.resource_count, 1);

        let tools = manager.list_tools("test-stdio").await.expect("tools/list");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "echo_upper");

        let call = manager
            .call_tool("test-stdio", "echo_upper", json!({ "text": "hello mcp" }))
            .await
            .expect("tools/call");
        assert!(!call.is_error);
        assert_eq!(call.content_text, "HELLO MCP");

        let resources = manager
            .list_resources("test-stdio")
            .await
            .expect("resources/list");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].uri, "memo://readme");

        let res_body = manager
            .read_resource("test-stdio", "memo://readme")
            .await
            .expect("resources/read");
        assert_eq!(res_body.text, "MCP Resource OK");

        manager.stop_server("test-stdio").await.expect("stop");
        assert_eq!(
            manager.server_status("test-stdio").await.health,
            McpServerHealth::Stopped
        );
    }

    #[tokio::test]
    async fn sse_mcp_client_communicates_over_streamable_http() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let url = format!("http://127.0.0.1:{}/mcp", addr.port());

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let body_str = raw.split("\r\n\r\n").nth(1).unwrap_or("{}");
                let req: Value = serde_json::from_str(body_str).unwrap_or(Value::Null);
                let id = req.get("id").cloned().unwrap_or(json!(1));
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                let resp_json = match method {
                    "initialize" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "serverInfo": { "name": "sse-mock", "version": "0.9" }
                        }
                    }),
                    "tools/list" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [{ "name": "ping", "description": "Ping" }] }
                    }),
                    "tools/call" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "content": [{ "type": "text", "text": "pong" }], "isError": false }
                    }),
                    _ => json!({ "jsonrpc": "2.0", "id": id, "result": { "resources": [] } }),
                };
                let sse_body = format!("event: message\ndata: {}\n\n", resp_json);
                let http_resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: sess-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    sse_body.len(),
                    sse_body
                );
                let _ = socket.write_all(http_resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let ws = TempDir::new().expect("ws");
        let cfg = McpServerConfig {
            id: "sse-1".to_string(),
            name: "SSE MCP".to_string(),
            command: String::new(),
            args: Vec::new(),
            enabled: true,
            expose_ide_context_opt_in: false,
            transport: McpTransportKind::Sse,
            url: Some(url),
            env: BTreeMap::new(),
        };

        let manager = McpClientManager::new();
        let status = manager
            .start_server(&cfg, ws.path(), false)
            .await
            .expect("start sse mcp");
        assert_eq!(status.health, McpServerHealth::Running);
        assert_eq!(status.server_name.as_deref(), Some("sse-mock"));

        let res = manager
            .call_tool("sse-1", "ping", json!({}))
            .await
            .expect("call ping");
        assert_eq!(res.content_text, "pong");

        manager.stop_server("sse-1").await.expect("stop");
        server.abort();
    }

    #[test]
    fn ide_mcp_bridge_enforces_opt_in_and_redacts_secrets() {
        let snapshot = IdeMcpBridgeSnapshot {
            open_files: vec!["src/lib.rs".to_string()],
            diagnostics_summary: "0 errors".to_string(),
            active_selection: "const KEY = \"sk-ant-api03-secretvalue\";".to_string(),
            git_diff: "+fn ok() {}".to_string(),
        };

        let denied = handle_ide_bridge_jsonrpc(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "ide_get_selection" } }),
            false,
            &snapshot,
        );
        assert!(denied.get("error").is_some());

        let allowed = handle_ide_bridge_jsonrpc(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "ide_get_selection" } }),
            true,
            &snapshot,
        );
        let text = allowed["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(!text.contains("sk-ant-api03-secretvalue"));
        assert!(text.contains("[REDACTED]"));
    }
}
