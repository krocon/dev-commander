//! Streamable HTTP and SSE MCP client transport, auth header resolution, and OAuth refresh retry.

use super::protocol::{
    build_elicitation_request, extract_u64_id, format_elicitation_jsonrpc_response,
    handle_list_changed_notification,
};
use super::{
    ActiveMcpSession, ELICITATION_TIMEOUT_SECS, HttpRuntime, MAX_MCP_HTTP_RESPONSE_BYTES,
    MCP_REQUEST_TIMEOUT_SECS, McpClientManager, PendingElicitationsMap, SessionMeta,
    TransportRuntime,
};
use crate::models::{
    McpAuthKind, McpClientEvent, McpElicitationAction, McpElicitationResponse, McpServerConfig,
    McpServerHealth,
};
use crate::oauth::{
    load_oauth_token_record, parse_www_authenticate_resource_metadata, read_bounded_response_bytes,
    refresh_oauth_token,
};
use crate::security::{
    McpSecretStore, current_epoch_ms, expand_env_placeholders, redact_secrets_in_text,
    validate_mcp_url,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, RwLock, broadcast, oneshot};

impl McpClientManager {
    pub(super) fn build_http_session(
        &self,
        config: &McpServerConfig,
    ) -> DcResult<Arc<ActiveMcpSession>> {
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

    pub(super) async fn spawn_http_sse_listener(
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
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn send_http_jsonrpc_with_retry(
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

pub(super) async fn post_http_jsonrpc_fire_and_forget(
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

pub(super) async fn resolve_http_auth_headers(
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
