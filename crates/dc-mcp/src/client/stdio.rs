//! Stdio MCP transport spawning, reader loop, and JSON-RPC framing.

use super::protocol::{
    build_elicitation_request, extract_u64_id, format_elicitation_jsonrpc_response,
    handle_list_changed_notification,
};
use super::{
    ActiveMcpSession, ELICITATION_TIMEOUT_SECS, MAX_MCP_HTTP_RESPONSE_BYTES, MAX_STDERR_LINES,
    McpClientManager, PendingRequestsMap, SessionMeta, StdioRuntime, TransportRuntime,
};
use crate::models::{
    McpClientEvent, McpElicitationAction, McpElicitationResponse, McpServerConfig, McpServerHealth,
    McpTransportKind,
};
use crate::security::{expand_env_placeholders, redact_secrets_in_text};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdout, Command};
use tokio::sync::{Mutex as AsyncMutex, RwLock, oneshot};

impl McpClientManager {
    pub(super) async fn spawn_stdio_session(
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
