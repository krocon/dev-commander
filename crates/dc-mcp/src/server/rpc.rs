//! JSON-RPC POST dispatch, write-tool approval gate, call logging, and secret redaction.

use super::catalog::ide_mcp_tool_catalog;
use super::http_handler::ParsedHttpRequest;
use super::http_io::write_http_response;
use super::{IdeMcpHost, MAX_CALL_LOG_ENTRIES, SharedServerState};
use crate::models::{
    IdeMcpApprovalRequest, IdeMcpCallLogEntry, IdeMcpCallStatus, IdeMcpClientInfo,
    IdeMcpServerEvent, MCP_LATEST_PROTOCOL_VERSION, MCP_SUPPORTED_PROTOCOL_VERSIONS,
};
use crate::security::{current_epoch_ms, generate_random_hex, redact_secrets_in_text};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

const APPROVAL_TIMEOUT_SECS: u64 = 120;

pub(super) async fn handle_post_mcp(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
    host: Arc<dyn IdeMcpHost>,
) {
    let parsed: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {err}") }
            })
            .to_string();
            write_http_response(
                stream,
                400,
                "Bad Request",
                &[("Content-Type", "application/json")],
                err_json.as_bytes(),
            )
            .await;
            return;
        }
    };

    let method = parsed
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let id_opt = parsed.get("id").cloned();

    // JSON-RPC notifications (no `id`) -> 202 Accepted
    if id_opt.is_none()
        || id_opt.as_ref().is_some_and(Value::is_null) && method.starts_with("notifications/")
    {
        write_http_response(stream, 202, "Accepted", &[], b"").await;
        return;
    }

    let id = id_opt.unwrap_or(Value::Null);
    let session_id_hdr = req.headers.get("mcp-session-id").cloned();

    match method.as_str() {
        "initialize" => {
            let requested_version = parsed
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(MCP_LATEST_PROTOCOL_VERSION);
            let negotiated = negotiate_server_protocol_version(requested_version);
            let client_name = parsed
                .get("params")
                .and_then(|p| p.get("clientInfo"))
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("mcp-client")
                .to_string();
            let client_version = parsed
                .get("params")
                .and_then(|p| p.get("clientInfo"))
                .and_then(|c| c.get("version"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            let new_sid = generate_random_hex(16).unwrap_or_else(|_| "session-default".to_string());
            let now = current_epoch_ms();
            shared.clients.lock().await.insert(
                new_sid.clone(),
                IdeMcpClientInfo {
                    session_id: new_sid.clone(),
                    client_name,
                    client_version,
                    protocol_version: negotiated.to_string(),
                    connected_at_ms: now,
                    last_seen_ms: now,
                    call_count: 0,
                },
            );

            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": true },
                        "resources": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "dev-commander-ide",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", &new_sid),
                    ("MCP-Protocol-Version", negotiated),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "ping" => {
            let resp_body = json!({ "jsonrpc": "2.0", "id": id, "result": {} }).to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "tools/list" => {
            let allow_write = shared.allow_write_tools.load(Ordering::SeqCst);
            let tools: Vec<Value> = ide_mcp_tool_catalog()
                .into_iter()
                .filter(|spec| allow_write || spec.descriptor.read_only)
                .map(|spec| {
                    json!({
                        "name": spec.descriptor.name,
                        "title": spec.descriptor.title,
                        "description": spec.descriptor.description,
                        "inputSchema": spec.input_schema,
                        "annotations": {
                            "readOnlyHint": spec.descriptor.read_only,
                            "destructiveHint": !spec.descriptor.read_only,
                            "openWorldHint": false
                        }
                    })
                })
                .collect();
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "tools/call" => {
            let resp_val = handle_tools_call(
                &id,
                parsed.get("params"),
                session_id_hdr.as_deref(),
                &shared,
                &host,
            )
            .await;
            let resp_body = resp_val.to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "resources/list" => {
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "resources": [
                        {
                            "uri": "ide://open-files",
                            "name": "Open Editor Files",
                            "description": "Live list of open buffers in Dev Commander",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "ide://diagnostics",
                            "name": "Workspace LSP Diagnostics",
                            "description": "Live LSP diagnostics across open/indexed workspace files",
                            "mimeType": "application/json"
                        }
                    ]
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "resources/read" => {
            let uri = parsed
                .get("params")
                .and_then(|p| p.get("uri"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let mapped_tool = match uri {
                "ide://open-files" => Some("ide_get_open_files"),
                "ide://diagnostics" => Some("ide_get_diagnostics"),
                _ => None,
            };
            let resp_val = if let Some(tool) = mapped_tool {
                match host.call_tool(tool, json!({}), &shared.ui_event_tx).await {
                    Ok(val) => {
                        let text = redact_secrets_in_text(&value_to_display_text(&val));
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "contents": [{
                                    "uri": uri,
                                    "mimeType": "application/json",
                                    "text": text
                                }]
                            }
                        })
                    }
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": redact_secrets_in_text(&err.message) }
                    }),
                }
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": format!("Unknown IDE MCP resource: {uri}") }
                })
            };
            let resp_body = resp_val.to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        other => {
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("Unsupported MCP method: {other}")
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
    }
}

async fn handle_tools_call(
    id: &Value,
    params: Option<&Value>,
    session_id_hdr: Option<&str>,
    shared: &Arc<SharedServerState>,
    host: &Arc<dyn IdeMcpHost>,
) -> Value {
    let started = Instant::now();
    let tool_name = params
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let arguments = params
        .and_then(|p| p.get("arguments"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    let sid = session_id_hdr.unwrap_or("stateless").to_string();
    let client_name = {
        let mut guard = shared.clients.lock().await;
        if let Some(client) = guard.get_mut(&sid) {
            client.last_seen_ms = current_epoch_ms();
            client.call_count = client.call_count.saturating_add(1);
            client.client_name.clone()
        } else {
            "external-client".to_string()
        }
    };

    let catalog = ide_mcp_tool_catalog();
    let Some(spec) = catalog.into_iter().find(|s| s.descriptor.name == tool_name) else {
        let msg = format!("Unknown IDE MCP tool: {tool_name}");
        record_call_log(
            shared,
            &sid,
            &client_name,
            tool_name,
            true,
            started,
            IdeMcpCallStatus::Error,
            Some(msg.clone()),
        )
        .await;
        return json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": msg }
        });
    };

    let read_only = spec.descriptor.read_only;
    // Git subprocess tools spawn `git` and must remain blocked in Restricted Mode (consistent
    // with all `git_*` IPC commands against `.git/config` filter/hook attacks).
    if matches!(
        tool_name,
        "ide_git_status" | "ide_git_diff" | "ide_git_log" | "ide_git_blame"
    ) {
        let trusted = host
            .active_workspace_root()
            .is_some_and(|ws| host.is_workspace_trusted(&ws));
        if !trusted {
            let msg = format!(
                "Tool '{tool_name}' blocked: git subprocess execution is disabled in Restricted Mode."
            );
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                true,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }
    }
    if !read_only {
        // 1. Write-tools opt-in check
        if !shared.allow_write_tools.load(Ordering::SeqCst) {
            let msg = format!(
                "Tool '{tool_name}' is write/execute and disabled by default. Enable write tools in Dev Commander MCP settings first."
            );
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }

        // 2. Authoritative Workspace Trust check (always blocked in Restricted Mode!)
        let trusted = host
            .active_workspace_root()
            .is_some_and(|ws| host.is_workspace_trusted(&ws));
        if !trusted {
            let msg =
                format!("Tool '{tool_name}' blocked: workspace is untrusted (Restricted Mode).");
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }

        // 3. Interactive User Approval Gate
        let req_num = shared.next_approval_id.fetch_add(1, Ordering::SeqCst);
        let request_id = format!("mcp-approve-{req_num}");
        let (tx, rx) = oneshot::channel::<bool>();
        shared
            .pending_approvals
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let args_preview = redact_secrets_in_text(
            &serde_json::to_string_pretty(&arguments).unwrap_or_else(|_| "{}".to_string()),
        );
        let approval_req = IdeMcpApprovalRequest {
            request_id: request_id.clone(),
            session_id: sid.clone(),
            client_name: client_name.clone(),
            tool_name: spec.descriptor.name.clone(),
            tool_title: spec.descriptor.title.clone(),
            summary: format!(
                "External MCP client '{}' wants to run '{}'",
                client_name, spec.descriptor.title
            ),
            arguments_preview: args_preview.chars().take(1200).collect(),
        };
        let _ = shared
            .ui_event_tx
            .send(IdeMcpServerEvent::ApprovalRequested {
                request: approval_req,
            });

        let approved = tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        shared.pending_approvals.lock().await.remove(&request_id);

        if !approved {
            let msg = format!("User denied execution of IDE MCP tool '{tool_name}'.");
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }
    }

    match host
        .call_tool(tool_name, arguments, &shared.ui_event_tx)
        .await
    {
        Ok(val) => {
            let clean_text = redact_secrets_in_text(&value_to_display_text(&val));
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                read_only,
                started,
                IdeMcpCallStatus::Ok,
                None,
            )
            .await;
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean_text }],
                    "structuredContent": redact_json_strings(val),
                    "isError": false
                }
            })
        }
        Err(err) => {
            let clean_err = redact_secrets_in_text(&err.message);
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                read_only,
                started,
                IdeMcpCallStatus::Error,
                Some(clean_err.clone()),
            )
            .await;
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean_err }],
                    "isError": true
                }
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn record_call_log(
    shared: &Arc<SharedServerState>,
    session_id: &str,
    client_name: &str,
    tool_name: &str,
    read_only: bool,
    started: Instant,
    status: IdeMcpCallStatus,
    error_message: Option<String>,
) {
    let call_num = shared.next_call_id.fetch_add(1, Ordering::SeqCst);
    shared.total_calls.fetch_add(1, Ordering::SeqCst);
    let entry = IdeMcpCallLogEntry {
        id: format!("call-{call_num}"),
        timestamp_ms: current_epoch_ms(),
        session_id: session_id.to_string(),
        client_name: client_name.to_string(),
        tool_name: tool_name.to_string(),
        read_only,
        duration_ms: started.elapsed().as_millis() as u64,
        status,
        error_message,
    };
    {
        let mut log = shared.call_log.lock().await;
        if log.len() >= MAX_CALL_LOG_ENTRIES {
            log.pop_front();
        }
        log.push_back(entry.clone());
    }
    let _ = shared
        .ui_event_tx
        .send(IdeMcpServerEvent::CallLogged { entry });
}

fn negotiate_server_protocol_version(requested: &str) -> &'static str {
    for &supported in MCP_SUPPORTED_PROTOCOL_VERSIONS {
        if supported == requested {
            return supported;
        }
    }
    MCP_LATEST_PROTOCOL_VERSION
}

fn value_to_display_text(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}

fn redact_json_strings(val: Value) -> Value {
    match val {
        Value::String(s) => Value::String(redact_secrets_in_text(&s)),
        Value::Array(arr) => Value::Array(arr.into_iter().map(redact_json_strings).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, redact_json_strings(v)))
                .collect(),
        ),
        other => other,
    }
}
