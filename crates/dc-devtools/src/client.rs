use crate::cdp::CdpSessionState;
use crate::models::{CdpCommand, CdpErrorDetail, CdpEvent, CdpResponse, DevToolsSnapshot};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

const CDP_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
const CDP_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// Metadata for an inspectable Chrome / Chromium / Edge / Node Inspector target
/// discovered from `http://127.0.0.1:<port>/json/list` or `/json/version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CdpTargetInfo {
    pub id: String,
    pub title: String,
    pub target_type: String,
    pub url: String,
    pub web_socket_debugger_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devtools_frontend_url: Option<String>,
}

/// Result of executing `Runtime.evaluate` against a live CDP target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CdpEvalResult {
    pub value_preview: String,
    pub value_type: String,
    pub raw_value: Value,
    pub is_exception: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exception_text: Option<String>,
}

/// Event streamed from a live [`CdpClient`] to UI subscribers (e.g. Tauri `Channel`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CdpStreamMessage {
    pub kind: String,
    pub method: String,
    pub snapshot: DevToolsSnapshot,
}

/// Validates that a CDP WebSocket URL targets loopback (`ws://127.0.0.1`, `ws://localhost`, `ws://[::1]`)
/// or an explicit TLS `wss://` endpoint.
pub fn validate_cdp_ws_url(ws_url: &str) -> DcResult<String> {
    let trimmed = ws_url.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "CDP WebSocket URL must not be empty",
        ));
    }
    if trimmed.starts_with("wss://") {
        return Ok(trimmed.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("ws://") {
        let host_port = rest.split('/').next().unwrap_or("");
        let host = if host_port.starts_with('[') {
            host_port
                .split(']')
                .next()
                .map(|s| format!("{s}]"))
                .unwrap_or_default()
        } else {
            host_port.split(':').next().unwrap_or("").to_owned()
        };
        if matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "[::1]"
        ) {
            return Ok(trimmed.to_owned());
        }
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Plaintext ws:// CDP connections are restricted to loopback (got '{host}')"),
        ));
    }
    Err(DcError::new(
        DcErrorCode::InvalidInput,
        format!("Unsupported CDP URL scheme (expected ws:// or wss://): {trimmed}"),
    ))
}

/// Discovers live Chrome/Chromium/Edge/Node Inspector targets on loopback port `port`.
pub async fn discover_cdp_targets(port: u16) -> DcResult<Vec<CdpTargetInfo>> {
    if port == 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "CDP discovery port must be non-zero",
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(CDP_DISCOVERY_TIMEOUT)
        .no_proxy()
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to create HTTP client for CDP discovery: {err}"),
            )
        })?;

    let list_url = format!("http://127.0.0.1:{port}/json/list");
    let resp = client.get(&list_url).send().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!(
                "No CDP debug endpoint reachable at http://127.0.0.1:{port} (start Chrome with --remote-debugging-port={port} or Node with --inspect={port}): {err}"
            ),
        )
    })?;

    if !resp.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("CDP /json/list returned HTTP {}", resp.status()),
        ));
    }

    let raw_list: Value = resp.json().await.map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse CDP /json/list JSON: {err}"),
        )
    })?;

    let mut targets = Vec::new();
    if let Some(arr) = raw_list.as_array() {
        for item in arr {
            let Some(ws_url) = item
                .get("webSocketDebuggerUrl")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            targets.push(CdpTargetInfo {
                id: item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("target")
                    .to_owned(),
                title: item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Untitled Target")
                    .to_owned(),
                target_type: item
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("page")
                    .to_owned(),
                url: item
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                web_socket_debugger_url: ws_url.to_owned(),
                devtools_frontend_url: item
                    .get("devtoolsFrontendUrl")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
            });
        }
    }

    // Fallback to `/json/version` when `/json/list` returns no WS targets (e.g. browser root).
    if targets.is_empty()
        && let Ok(ver_resp) = client
            .get(format!("http://127.0.0.1:{port}/json/version"))
            .send()
            .await
        && ver_resp.status().is_success()
        && let Ok(ver_json) = ver_resp.json::<Value>().await
        && let Some(ws_url) = ver_json
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    {
        targets.push(CdpTargetInfo {
            id: "browser".to_owned(),
            title: ver_json
                .get("Browser")
                .and_then(Value::as_str)
                .unwrap_or("Browser Target")
                .to_owned(),
            target_type: "browser".to_owned(),
            url: format!("http://127.0.0.1:{port}"),
            web_socket_debugger_url: ws_url.to_owned(),
            devtools_frontend_url: None,
        });
    }

    Ok(targets)
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<DcResult<CdpResponse>>>>>;

/// Live async Chrome DevTools Protocol WebSocket client (`tokio-tungstenite`).
pub struct CdpClient {
    ws_url: String,
    outbound_tx: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    session: Arc<Mutex<CdpSessionState>>,
    next_id: AtomicU64,
    io_task: JoinHandle<()>,
}

impl CdpClient {
    /// Connects to a real CDP WebSocket debugger URL and begins streaming protocol events.
    pub async fn connect<F>(ws_url: &str, on_update: F) -> DcResult<Self>
    where
        F: Fn(CdpStreamMessage) + Send + Sync + 'static,
    {
        let validated = validate_cdp_ws_url(ws_url)?;
        let (ws_stream, _resp) = connect_async(&validated).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to connect CDP WebSocket '{validated}': {err}"),
            )
        })?;

        let (mut ws_write, mut ws_read) = ws_stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let session = Arc::new(Mutex::new(CdpSessionState::new()));
        let pending_reader = Arc::clone(&pending);
        let session_reader = Arc::clone(&session);
        let on_update_cb = Arc::new(on_update);

        let io_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    maybe_out = outbound_rx.recv() => {
                        match maybe_out {
                            Some(payload) => {
                                if ws_write.send(Message::Text(payload.into())).await.is_err() {
                                    break;
                                }
                            }
                            None => {
                                let _ = ws_write.close().await;
                                break;
                            }
                        }
                    }
                    maybe_in = ws_read.next() => {
                        match maybe_in {
                            Some(Ok(Message::Text(text))) => {
                                handle_incoming_frame(
                                    text.as_str(),
                                    &pending_reader,
                                    &session_reader,
                                    &*on_update_cb,
                                );
                            }
                            Some(Ok(Message::Ping(data))) => {
                                let _ = ws_write.send(Message::Pong(data)).await;
                            }
                            Some(Ok(Message::Close(_))) | None => break,
                            Some(Ok(_)) => {}
                            Some(Err(_)) => break,
                        }
                    }
                }
            }

            // Fail any remaining in-flight CDP requests cleanly when disconnected.
            if let Ok(mut guard) = pending_reader.lock() {
                for (_, tx) in guard.drain() {
                    let _ = tx.send(Err(DcError::new(
                        DcErrorCode::IoError,
                        "CDP WebSocket connection closed",
                    )));
                }
            }
        });

        Ok(Self {
            ws_url: validated,
            outbound_tx,
            pending,
            session,
            next_id: AtomicU64::new(1),
            io_task,
        })
    }

    #[must_use]
    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    /// Sends a raw CDP JSON-RPC command and awaits its typed response.
    pub async fn send_command(&self, method: &str, params: Option<Value>) -> DcResult<CdpResponse> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cmd = CdpCommand {
            id,
            method: method.to_owned(),
            params: params.clone(),
            session_id: None,
        };
        let encoded = serde_json::to_string(&cmd).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize CDP command '{method}': {err}"),
            )
        })?;

        let (tx, rx) = oneshot::channel();
        if let Ok(mut guard) = self.pending.lock() {
            guard.insert(id, tx);
        } else {
            return Err(DcError::new(
                DcErrorCode::Internal,
                "CDP pending request map poisoned",
            ));
        }

        if self.outbound_tx.send(encoded).is_err() {
            if let Ok(mut guard) = self.pending.lock() {
                guard.remove(&id);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "CDP session is disconnected",
            ));
        }

        let response = tokio::time::timeout(CDP_COMMAND_TIMEOUT, rx)
            .await
            .map_err(|_| {
                if let Ok(mut guard) = self.pending.lock() {
                    guard.remove(&id);
                }
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Timed out waiting for CDP response to '{method}'"),
                )
            })?
            .map_err(|_| DcError::new(DcErrorCode::IoError, "CDP response channel cancelled"))??;

        if let Some(err) = &response.error {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!("CDP error on '{method}' ({}): {}", err.code, err.message),
            ));
        }

        if let Ok(mut guard) = self.session.lock() {
            let _ = guard.ingest_response(method, &response, params.as_ref());
        }
        Ok(response)
    }

    /// Enables Runtime, Network, DOM, and CSS domains (best-effort for Node targets lacking DOM/CSS).
    pub async fn enable_domains(&self) -> DcResult<()> {
        self.send_command("Runtime.enable", None).await?;
        let _ = self.send_command("Network.enable", None).await;
        let _ = self.send_command("DOM.enable", None).await;
        let _ = self.send_command("CSS.enable", None).await;
        let _ = self.send_command("Page.enable", None).await;
        Ok(())
    }

    /// Evaluates a JavaScript expression in the live remote target via `Runtime.evaluate`.
    pub async fn evaluate(&self, expression: &str) -> DcResult<CdpEvalResult> {
        let resp = self
            .send_command(
                "Runtime.evaluate",
                Some(json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                    "generatePreview": true,
                })),
            )
            .await?;

        let result = resp.result.unwrap_or(Value::Null);
        if let Some(exc) = result.get("exceptionDetails") {
            let exc_text = exc
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .or_else(|| exc.get("text").and_then(Value::as_str))
                .unwrap_or("Uncaught exception")
                .to_owned();
            return Ok(CdpEvalResult {
                value_preview: exc_text.clone(),
                value_type: "exception".to_owned(),
                raw_value: exc.clone(),
                is_exception: true,
                exception_text: Some(exc_text),
            });
        }

        let remote = result.get("result").cloned().unwrap_or(Value::Null);
        let value_type = remote
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("undefined")
            .to_owned();
        let raw_value = remote.get("value").cloned().unwrap_or(Value::Null);
        let value_preview = if let Some(desc) = remote.get("description").and_then(Value::as_str) {
            desc.to_owned()
        } else if !raw_value.is_null() {
            match &raw_value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }
        } else {
            value_type.clone()
        };

        Ok(CdpEvalResult {
            value_preview,
            value_type,
            raw_value,
            is_exception: false,
            exception_text: None,
        })
    }

    /// Fetches the current DOM document tree (`DOM.getDocument`) into the session snapshot.
    pub async fn get_document(&self, depth: i64) -> DcResult<DevToolsSnapshot> {
        let _ = self
            .send_command("DOM.getDocument", Some(json!({ "depth": depth })))
            .await?;
        Ok(self.snapshot())
    }

    /// Inspects computed CSS styles & box model for `node_id`.
    pub async fn inspect_node(&self, node_id: u64) -> DcResult<DevToolsSnapshot> {
        let _ = self
            .send_command(
                "CSS.getComputedStyleForNode",
                Some(json!({ "nodeId": node_id })),
            )
            .await;
        let _ = self
            .send_command("DOM.getBoxModel", Some(json!({ "nodeId": node_id })))
            .await;
        Ok(self.snapshot())
    }

    /// Triggers a live page reload via `Page.reload`.
    pub async fn reload(&self, ignore_cache: bool) -> DcResult<()> {
        let _ = self
            .send_command("Page.reload", Some(json!({ "ignoreCache": ignore_cache })))
            .await?;
        Ok(())
    }

    /// Returns the current DevTools session snapshot (console logs, network requests, DOM, CSS).
    #[must_use]
    pub fn snapshot(&self) -> DevToolsSnapshot {
        self.session
            .lock()
            .map(|guard| guard.snapshot())
            .unwrap_or_default()
    }

    /// Cleanly disconnects the WebSocket transport.
    pub fn disconnect(self) {
        self.io_task.abort();
    }
}

impl Drop for CdpClient {
    fn drop(&mut self) {
        self.io_task.abort();
    }
}

fn handle_incoming_frame(
    text: &str,
    pending: &PendingMap,
    session: &Arc<Mutex<CdpSessionState>>,
    on_update: &(dyn Fn(CdpStreamMessage) + Send + Sync),
) {
    let Ok(val) = serde_json::from_str::<Value>(text) else {
        return;
    };

    // Response frame has numeric `id`.
    if let Some(id) = val.get("id").and_then(Value::as_u64) {
        let error = val.get("error").and_then(|e| {
            Some(CdpErrorDetail {
                code: e.get("code")?.as_i64()?,
                message: e.get("message")?.as_str()?.to_owned(),
                data: e.get("data").cloned(),
            })
        });
        let resp = CdpResponse {
            id,
            result: val.get("result").cloned(),
            error,
            session_id: val
                .get("sessionId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        };
        if let Ok(mut guard) = pending.lock()
            && let Some(tx) = guard.remove(&id)
        {
            let _ = tx.send(Ok(resp));
        }
        return;
    }

    // Event frame has string `method`.
    if let Some(method) = val.get("method").and_then(Value::as_str) {
        let event = CdpEvent {
            method: method.to_owned(),
            params: val.get("params").cloned(),
            session_id: val
                .get("sessionId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        };
        let snapshot_opt = if let Ok(mut guard) = session.lock() {
            let _ = guard.ingest_event(&event);
            Some(guard.snapshot())
        } else {
            None
        };
        if let Some(snapshot) = snapshot_opt {
            on_update(CdpStreamMessage {
                kind: "event".to_owned(),
                method: method.to_owned(),
                snapshot,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[test]
    fn validates_loopback_and_wss_cdp_urls() {
        assert!(validate_cdp_ws_url("ws://127.0.0.1:9222/devtools/page/1").is_ok());
        assert!(validate_cdp_ws_url("ws://localhost:9229/abc").is_ok());
        assert!(validate_cdp_ws_url("wss://remote.example.com/cdp").is_ok());
        assert!(validate_cdp_ws_url("ws://10.0.0.5:9222/devtools/page/1").is_err());
        assert!(validate_cdp_ws_url("http://127.0.0.1:9222").is_err());
    }

    #[tokio::test]
    async fn connects_to_real_local_websocket_cdp_server_streams_events_and_evaluates() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback ws test server");
        let addr = listener.local_addr().expect("local addr");

        let server_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept ws");
            let mut ws = accept_async(stream).await.expect("ws handshake");

            while let Some(Ok(Message::Text(raw))) = ws.next().await {
                let req: Value = serde_json::from_str(raw.as_str()).expect("valid cdp cmd");
                let id = req["id"].as_u64().expect("cmd id");
                let method = req["method"].as_str().unwrap_or("");
                match method {
                    "Runtime.enable" => {
                        let ok = json!({ "id": id, "result": {} });
                        let _ = ws.send(Message::Text(ok.to_string().into())).await;
                        // Push a real live Console event immediately after Runtime.enable!
                        let console_ev = json!({
                            "method": "Runtime.consoleAPICalled",
                            "params": {
                                "type": "warning",
                                "timestamp": 1765000001.0,
                                "args": [{ "type": "string", "value": "Hydration mismatch on <dc-preview>" }]
                            }
                        });
                        let _ = ws.send(Message::Text(console_ev.to_string().into())).await;
                    }
                    "Network.enable" => {
                        let ok = json!({ "id": id, "result": {} });
                        let _ = ws.send(Message::Text(ok.to_string().into())).await;
                        let req_ev = json!({
                            "method": "Network.requestWillBeSent",
                            "params": {
                                "requestId": "req-42",
                                "timestamp": 100.0,
                                "type": "Fetch",
                                "request": {
                                    "url": "http://127.0.0.1:1460/api/health",
                                    "method": "GET",
                                    "headers": { "Accept": "application/json" }
                                }
                            }
                        });
                        let resp_ev = json!({
                            "method": "Network.responseReceived",
                            "params": {
                                "requestId": "req-42",
                                "timestamp": 100.05,
                                "type": "Fetch",
                                "response": {
                                    "url": "http://127.0.0.1:1460/api/health",
                                    "status": 200,
                                    "statusText": "OK",
                                    "mimeType": "application/json",
                                    "headers": { "Content-Type": "application/json" }
                                }
                            }
                        });
                        let _ = ws.send(Message::Text(req_ev.to_string().into())).await;
                        let _ = ws.send(Message::Text(resp_ev.to_string().into())).await;
                    }
                    "DOM.getDocument" => {
                        let ok = json!({
                            "id": id,
                            "result": {
                                "root": {
                                    "nodeId": 1,
                                    "nodeType": 9,
                                    "nodeName": "#document",
                                    "localName": "",
                                    "children": [
                                        {
                                            "nodeId": 2,
                                            "nodeType": 1,
                                            "nodeName": "HTML",
                                            "localName": "html",
                                            "attributes": ["lang", "en"],
                                            "children": []
                                        }
                                    ]
                                }
                            }
                        });
                        let _ = ws.send(Message::Text(ok.to_string().into())).await;
                    }
                    "Runtime.evaluate" => {
                        let expr = req["params"]["expression"].as_str().unwrap_or("");
                        let val = if expr.trim() == "21 * 2" {
                            json!(42)
                        } else {
                            json!(expr)
                        };
                        let ok = json!({
                            "id": id,
                            "result": {
                                "result": {
                                    "type": "number",
                                    "value": val,
                                    "description": "42"
                                }
                            }
                        });
                        let _ = ws.send(Message::Text(ok.to_string().into())).await;
                    }
                    _ => {
                        let ok = json!({ "id": id, "result": {} });
                        let _ = ws.send(Message::Text(ok.to_string().into())).await;
                    }
                }
            }
        });

        let events_received = Arc::new(Mutex::new(Vec::<String>::new()));
        let events_clone = Arc::clone(&events_received);
        let ws_url = format!("ws://127.0.0.1:{}/devtools/page/test", addr.port());
        let client = CdpClient::connect(&ws_url, move |msg| {
            if let Ok(mut guard) = events_clone.lock() {
                guard.push(msg.method);
            }
        })
        .await
        .expect("connect CdpClient");

        client.enable_domains().await.expect("enable domains");
        let dom_snap = client.get_document(3).await.expect("get_document");
        let eval_res = client.evaluate("21 * 2").await.expect("Runtime.evaluate");

        assert!(!eval_res.is_exception);
        assert_eq!(eval_res.value_preview, "42");
        assert_eq!(eval_res.raw_value, json!(42));
        assert!(dom_snap.dom_document.is_some());

        // Allow incoming notifications to settle.
        tokio::time::sleep(Duration::from_millis(40)).await;
        let snap = client.snapshot();
        assert_eq!(snap.console_logs.len(), 1);
        assert!(snap.console_logs[0].text.contains("Hydration mismatch"));
        assert_eq!(snap.network_requests.len(), 1);
        assert_eq!(snap.network_requests[0].status, 200);

        let methods = events_received.lock().expect("lock").clone();
        assert!(methods.contains(&"Runtime.consoleAPICalled".to_string()));
        assert!(methods.contains(&"Network.responseReceived".to_string()));

        client.disconnect();
        server_task.abort();
    }
}
