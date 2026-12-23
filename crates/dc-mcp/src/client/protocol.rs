//! JSON-RPC dispatch, list-changed notifications, elicitation formatting, and catalog parsers.

use super::http::send_http_jsonrpc_with_retry;
use super::{ActiveMcpSession, MCP_REQUEST_TIMEOUT_SECS, PendingElicitationsMap, TransportRuntime};
use crate::models::{
    McpClientEvent, McpElicitationAction, McpElicitationMode, McpElicitationRequest,
    McpElicitationResponse, McpPromptArgument, McpPromptInfo, McpResourceInfo, McpToolInfo,
};
use crate::security::{McpSecretStore, redact_secrets_in_text};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, oneshot};

pub(super) async fn handle_list_changed_notification(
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

pub(super) async fn send_request_with_store(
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

pub(super) fn extract_u64_id(val: &Value) -> Option<u64> {
    val.get("id").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
    })
}

pub(super) fn build_elicitation_request(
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

pub(super) fn format_elicitation_jsonrpc_response(
    id: &Value,
    resp: &McpElicitationResponse,
) -> Value {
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

pub(super) fn parse_tools_list(server_id: &str, val: &Value) -> Vec<McpToolInfo> {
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

pub(super) fn parse_resources_list(server_id: &str, val: &Value) -> Vec<McpResourceInfo> {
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

pub(super) fn parse_prompts_list(server_id: &str, val: &Value) -> Vec<McpPromptInfo> {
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
