//! Debug-only Desktop E2E WebView automation bridge (`feature = "desktop-e2e"`).
//!
//! Strictly compiled out in standard and release builds via
//! `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]` and guarded by a
//! `compile_error!` in `lib.rs` against accidental release activation.
//!
//! Responsibilities:
//! 1. Isolate config/trust storage to `DC_DESKTOP_E2E_CONFIG_DIR` and optionally pre-seed
//!    Workspace Trust for `DC_DESKTOP_E2E_TRUSTED_ROOT` inside that isolated temp directory
//!    before the WebView opens (never touching the user's real OS config dir).
//! 2. When `DC_DESKTOP_E2E_TOKEN` is set (macOS debug-bridge mode where `tauri-driver` is
//!    unavailable), expose an authenticated loopback HTTP control endpoint on `127.0.0.1:0`
//!    (`GET /health`, `POST /eval`, `POST /window`, `POST /quit`) that executes async JS inside
//!    a real WebView (`main`, or the window named in the request) and receives results back over
//!    the debug-only `dc-e2e://` URI scheme. `/window` does what a page cannot: it chooses a menu
//!    entry, presses a close button, and tells where a window is.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, Wry};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const ENV_TOKEN: &str = "DC_DESKTOP_E2E_TOKEN";
const ENV_CONFIG_DIR: &str = "DC_DESKTOP_E2E_CONFIG_DIR";
const ENV_TRUSTED_ROOT: &str = "DC_DESKTOP_E2E_TRUSTED_ROOT";
const ENV_WORKSPACE_ROOT: &str = "DC_DESKTOP_E2E_WORKSPACE_ROOT";
const ENV_OPENED_URLS_FILE: &str = "DC_DESKTOP_E2E_OPENED_URLS_FILE";
const ENV_CLONE_AUTHORIZE: &str = "DC_DESKTOP_E2E_CLONE_AUTHORIZE";
const ENV_CLONE_PICK_DIRECTORY: &str = "DC_DESKTOP_E2E_CLONE_PICK_DIRECTORY";
const ENV_SECRET_STORE_FILE: &str = "DC_DESKTOP_E2E_SECRET_STORE_FILE";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvalReply {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeReplyPayload {
    token: String,
    id: u64,
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvalRequestBody {
    script: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
    /// Label of the window; `main` if absent.
    #[serde(default)]
    window: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum WindowRequest {
    /// The open windows: label, inner size and position in logical pixels.
    List,
    /// The close button of a window.
    Close { window: String },
    /// Chooses an entry of the native menu.
    Menu { id: String },
}

struct E2eBridgeState {
    token: String,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<EvalReply>>>,
}

impl E2eBridgeState {
    fn new(token: String) -> Self {
        Self {
            token,
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
        }
    }
}

/// Returns true only when the debug-bridge env token is set at launch.
pub(crate) fn is_bridge_enabled() -> bool {
    std::env::var(ENV_TOKEN)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

/// Seeds Workspace Trust strictly inside `DC_DESKTOP_E2E_CONFIG_DIR` for `DC_DESKTOP_E2E_TRUSTED_ROOT`.
///
/// Refuses to write if `DC_DESKTOP_E2E_CONFIG_DIR` is absent so the real OS config directory
/// can never be mutated by automated tests.
pub(crate) fn seed_isolated_trust_from_env() {
    let Some(cfg_dir) = std::env::var_os(ENV_CONFIG_DIR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    else {
        return;
    };
    let Some(trusted_root) = std::env::var_os(ENV_TRUSTED_ROOT)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    else {
        return;
    };
    if let Err(err) = dc_core::trust_folder(&cfg_dir, &trusted_root) {
        eprintln!(
            "desktop-e2e: failed to pre-seed isolated trust for {}: {err}",
            trusted_root.display()
        );
    }
}

/// When `DC_DESKTOP_E2E_OPENED_URLS_FILE` is set, `open_external_url` appends the validated URL
/// to that file instead of starting the system browser, so a desktop spec can check the link a
/// menu entry produced without opening a browser on the test machine. Returns `true` when the
/// URL was recorded (the caller must then not open it).
pub fn record_external_url(url: &str) -> bool {
    let Some(path) = std::env::var_os(ENV_OPENED_URLS_FILE) else {
        return false;
    };
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(PathBuf::from(path))
        .and_then(|mut file| writeln!(file, "{url}"));
    if let Err(err) = written {
        eprintln!("desktop-e2e: failed to record opened URL: {err}");
    }
    true
}

/// Answer for the native "Allow cloning into this folder" confirmation, taken from
/// `DC_DESKTOP_E2E_CLONE_AUTHORIZE` (`accept` / `deny`). `None` shows the real dialog. A desktop
/// spec cannot operate a native dialog, so it decides the answer deterministically.
pub(crate) fn clone_authorize_answer() -> Option<bool> {
    match std::env::var(ENV_CLONE_AUTHORIZE).ok()?.trim() {
        "accept" => Some(true),
        "deny" => Some(false),
        _ => None,
    }
}

/// Folder the native clone-folder dialog "picks", from `DC_DESKTOP_E2E_CLONE_PICK_DIRECTORY`.
pub(crate) fn clone_pick_directory_answer() -> Option<String> {
    std::env::var(ENV_CLONE_PICK_DIRECTORY)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Isolated file-backed VCS secret store for Desktop E2E tests (`DC_DESKTOP_E2E_SECRET_STORE_FILE`).
///
/// Refuses to activate unless `DC_DESKTOP_E2E_CONFIG_DIR` is also set so automated tests can never
/// mix a test secret file with the user's real OS configuration directory.
pub(crate) fn vcs_secret_store_override() -> Option<PathBuf> {
    let has_isolated_cfg = std::env::var_os(ENV_CONFIG_DIR)
        .filter(|v| !v.is_empty())
        .is_some();
    if !has_isolated_cfg {
        return None;
    }
    std::env::var_os(ENV_SECRET_STORE_FILE)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Workspace the desktop driver wants opened, taken from `DC_DESKTOP_E2E_WORKSPACE_ROOT`.
///
/// The driver also passes the workspace root as the first process argument. On Linux that is
/// plain argv (`webkitgtk:browserOptions.args`), but on Windows the arguments travel through
/// `msedgedriver` as `ms:edgeOptions.args`, and the app does not reliably receive a clean
/// positional path there: the strict CLI parser then rejects the command line and the workbench
/// boots without a workspace. The environment is inherited unchanged by every transport, so
/// inside the E2E harness it takes precedence over the process arguments.
pub(crate) fn workspace_invocation_from_env() -> Option<dc_core::ParsedCliInvocation> {
    workspace_invocation_for(std::env::var(ENV_WORKSPACE_ROOT).ok().as_deref())
}

fn workspace_invocation_for(root: Option<&str>) -> Option<dc_core::ParsedCliInvocation> {
    let root = root.map(str::trim).filter(|root| !root.is_empty())?;
    Some(dc_core::ParsedCliInvocation {
        action: dc_core::CliLaunchAction::OpenWorkspace {
            path: Some(root.to_string()),
        },
        wait: false,
        new_window: false,
        print_plan: false,
    })
}

/// Attaches the debug-only `dc-e2e` URI scheme responder when `DC_DESKTOP_E2E_TOKEN` is set.
pub(crate) fn attach_to_builder(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    let Ok(token) = std::env::var(ENV_TOKEN) else {
        return builder;
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        return builder;
    }

    let bridge = Arc::new(E2eBridgeState::new(token));
    let bridge_for_scheme = Arc::clone(&bridge);

    builder
        .manage(bridge)
        .register_uri_scheme_protocol("dc-e2e", move |_ctx, request| {
            let method = request.method().as_str();
            if method.eq_ignore_ascii_case("OPTIONS") {
                return build_cors_response(204, b"");
            }
            if !method.eq_ignore_ascii_case("POST") {
                return build_cors_response(405, br#"{"ok":false,"error":"method not allowed"}"#);
            }
            let body = request.body();
            let parsed: Result<BridgeReplyPayload, _> = serde_json::from_slice(body);
            let Ok(payload) = parsed else {
                return build_cors_response(400, br#"{"ok":false,"error":"invalid json payload"}"#);
            };
            if payload.token != bridge_for_scheme.token {
                return build_cors_response(403, br#"{"ok":false,"error":"invalid token"}"#);
            }
            if let Ok(mut pending) = bridge_for_scheme.pending.lock()
                && let Some(tx) = pending.remove(&payload.id)
            {
                let _ = tx.send(EvalReply {
                    ok: payload.ok,
                    value: payload.value,
                    error: payload.error,
                });
            }
            build_cors_response(200, br#"{"ok":true}"#)
        })
}

fn build_cors_response(status: u16, body: &[u8]) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "POST, OPTIONS")
        .header("Access-Control-Allow-Headers", "*")
        .body(body.to_vec())
        .unwrap_or_else(|_| tauri::http::Response::new(body.to_vec()))
}

/// Starts the loopback control HTTP server on `127.0.0.1:0` when `DC_DESKTOP_E2E_TOKEN` is set.
pub(crate) fn start_loopback_server(app: AppHandle<Wry>) -> tauri::Result<()> {
    if !is_bridge_enabled() {
        return Ok(());
    }
    let bridge = Arc::clone(&*app.state::<Arc<E2eBridgeState>>());

    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::bind("127.0.0.1:0").await {
            Ok(l) => l,
            Err(err) => {
                eprintln!("desktop-e2e: failed to bind loopback control server: {err}");
                return;
            }
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(err) => {
                eprintln!("desktop-e2e: failed to read bound port: {err}");
                return;
            }
        };

        let ready_line = format!("DC_DESKTOP_E2E_READY={{\"port\":{port}}}\n");
        let _ = std::io::stdout().write_all(ready_line.as_bytes());
        let _ = std::io::stdout().flush();

        loop {
            let Ok((stream, _peer)) = listener.accept().await else {
                break;
            };
            let app_clone = app.clone();
            let bridge_clone = Arc::clone(&bridge);
            tauri::async_runtime::spawn(async move {
                handle_connection(stream, app_clone, bridge_clone).await;
            });
        }
    });

    Ok(())
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttpRequest> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end;

    loop {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_header_end(&buf) {
            header_end = pos;
            break;
        }
        if buf.len() > 256 * 1024 {
            return None;
        }
    }

    let header_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if content_len > 8 * 1024 * 1024 {
        return None;
    }

    let body_start = header_end + 4;
    while buf.len() < body_start + content_len {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }

    let body_end = (body_start + content_len).min(buf.len());
    Some(ParsedHttpRequest {
        method,
        path,
        headers,
        body: buf[body_start..body_end].to_vec(),
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_json_response(stream: &mut TcpStream, status: u16, reason: &str, payload: &Value) {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes()).await;
    let _ = stream.write_all(&body).await;
    let _ = stream.flush().await;
}

async fn handle_connection(
    mut stream: TcpStream,
    app: AppHandle<Wry>,
    bridge: Arc<E2eBridgeState>,
) {
    let Some(req) = read_http_request(&mut stream).await else {
        return;
    };

    let provided_token = req
        .headers
        .get("x-e2e-token")
        .map(String::as_str)
        .unwrap_or("");
    if provided_token != bridge.token {
        write_json_response(
            &mut stream,
            401,
            "Unauthorized",
            &json!({ "ok": false, "error": "invalid x-e2e-token" }),
        )
        .await;
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/health") => {
            let main_win = app.get_webview_window("main");
            let title = main_win
                .as_ref()
                .and_then(|w| w.title().ok())
                .unwrap_or_default();
            let url = main_win
                .as_ref()
                .and_then(|w| w.url().ok())
                .map(|u| u.to_string())
                .unwrap_or_default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ok": true,
                    "hasMainWindow": main_win.is_some(),
                    "title": title,
                    "url": url,
                }),
            )
            .await;
        }
        ("POST", "/eval") => {
            let parsed: Result<EvalRequestBody, _> = serde_json::from_slice(&req.body);
            let Ok(eval_req) = parsed else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({ "ok": false, "error": "invalid /eval JSON body" }),
                )
                .await;
                return;
            };
            let reply = execute_webview_eval(&app, &bridge, &eval_req).await;
            let body = serde_json::to_value(&reply).unwrap_or_else(|_| json!({ "ok": false }));
            write_json_response(&mut stream, 200, "OK", &body).await;
        }
        ("POST", "/window") => {
            let reply = match serde_json::from_slice(&req.body) {
                Ok(request) => handle_window_request(&app, request),
                Err(err) => json!({ "ok": false, "error": err.to_string() }),
            };
            write_json_response(&mut stream, 200, "OK", &reply).await;
        }
        ("POST", "/quit") => {
            write_json_response(&mut stream, 200, "OK", &json!({ "ok": true })).await;
            app.exit(0);
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({ "ok": false, "error": "unknown endpoint" }),
            )
            .await;
        }
    }
}

fn handle_window_request(app: &AppHandle<Wry>, request: WindowRequest) -> Value {
    match request {
        WindowRequest::List => {
            let windows: Vec<Value> = app
                .webview_windows()
                .into_iter()
                .filter_map(|(label, window)| {
                    let scale = window.scale_factor().ok()?;
                    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
                    let at = window.outer_position().ok()?.to_logical::<f64>(scale);
                    Some(json!({
                        "label": label,
                        "x": at.x, "y": at.y, "width": size.width, "height": size.height,
                    }))
                })
                .collect();
            json!({ "ok": true, "value": windows })
        }
        WindowRequest::Close { window } => match app.get_webview_window(&window) {
            Some(found) => json!({ "ok": found.close().is_ok() }),
            None => json!({ "ok": false, "error": format!("no window {window}") }),
        },
        WindowRequest::Menu { id } => {
            crate::menu::emit_menu_action(app, &id);
            json!({ "ok": true })
        }
    }
}

async fn execute_webview_eval(
    app: &AppHandle<Wry>,
    bridge: &Arc<E2eBridgeState>,
    req: &EvalRequestBody,
) -> EvalReply {
    let label = req.window.as_deref().unwrap_or("main");
    let Some(window) = app.get_webview_window(label) else {
        return EvalReply {
            ok: false,
            value: Value::Null,
            error: Some(format!("{label} webview window not found")),
        };
    };

    let id = bridge.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    if let Ok(mut pending) = bridge.pending.lock() {
        pending.insert(id, tx);
    }

    #[cfg(target_os = "windows")]
    let reply_url = "http://dc-e2e.localhost/reply";
    #[cfg(not(target_os = "windows"))]
    let reply_url = "dc-e2e://localhost/reply";

    let token_json = serde_json::to_string(&bridge.token).unwrap_or_else(|_| "\"\"".to_string());
    let url_json = serde_json::to_string(reply_url).unwrap_or_else(|_| "\"\"".to_string());

    let wrapped = format!(
        "(async () => {{\n\
           const __dcId = {id};\n\
           const __dcToken = {token_json};\n\
           const __dcUrl = {url_json};\n\
           const __dcSend = async (payload) => {{\n\
             await fetch(__dcUrl, {{\n\
               method: 'POST',\n\
               headers: {{ 'Content-Type': 'text/plain' }},\n\
               body: JSON.stringify({{ token: __dcToken, id: __dcId, ...payload }}),\n\
             }});\n\
           }};\n\
           try {{\n\
             const __dcVal = await (async () => {{\n{script}\n}})();\n\
             await __dcSend({{ ok: true, value: __dcVal === undefined ? null : __dcVal }});\n\
           }} catch (err) {{\n\
             let msg;\n\
             if (err instanceof Error) {{\n\
               msg = err.stack || err.message;\n\
             }} else if (typeof err === 'object' && err !== null) {{\n\
               try {{ msg = JSON.stringify(err); }} catch {{ msg = String(err); }}\n\
             }} else {{\n\
               msg = String(err);\n\
             }}\n\
             await __dcSend({{ ok: false, error: msg }});\n\
           }}\n\
         }})();",
        script = req.script
    );

    if let Err(err) = window.eval(&wrapped) {
        if let Ok(mut pending) = bridge.pending.lock() {
            pending.remove(&id);
        }
        return EvalReply {
            ok: false,
            value: Value::Null,
            error: Some(format!("window.eval failed: {err}")),
        };
    }

    let timeout = Duration::from_millis(req.timeout_ms.unwrap_or(30_000));
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(_)) => EvalReply {
            ok: false,
            value: Value::Null,
            error: Some("e2e eval channel dropped before reply".to_string()),
        },
        Err(_) => {
            if let Ok(mut pending) = bridge.pending.lock() {
                pending.remove(&id);
            }
            EvalReply {
                ok: false,
                value: Value::Null,
                error: Some(format!(
                    "e2e eval timed out after {}ms",
                    timeout.as_millis()
                )),
            }
        }
    }
}
