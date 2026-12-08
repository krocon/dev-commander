//! Integration tests for the upgraded MCP Client:
//! - Full OAuth 2.1 + PKCE (`S256`) + RFC 9728 + RFC 8414 + RFC 7591 DCR + Keychain + auto-refresh
//! - Custom headers & `${ENV}` expansion without secret leaks
//! - `resources/list`, `resources/read`, `prompts/list`, `prompts/get`
//! - `elicitation/create` (Form & URL modes)
//! - `notifications/tools/list_changed` live refresh
//! - Protocol version negotiation (`2025-11-25` & `2024-11-05` fallback)
//! - Project `.mcp.json` approval hash & Restricted Mode enforcement

use dc_mcp::{
    InMemoryMcpSecretStore, McpAuthKind, McpClientEvent, McpClientManager, McpElicitationAction,
    McpElicitationMode, McpElicitationResponse, McpServerConfig, McpServerSource, McpTransportKind,
    approve_project_mcp_server, compute_mcp_server_signature, compute_pkce_s256_challenge,
    discover_project_mcp_servers, load_oauth_token_record,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex as AsyncMutex;

async fn read_simple_http(
    stream: &mut TcpStream,
) -> (String, String, HashMap<String, String>, String) {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    let _ = reader.read_line(&mut first).await;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let mut headers = HashMap::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await.unwrap_or(0);
        if n == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.trim().split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    if len > 0 {
        let _ = reader.read_exact(&mut body).await;
    }
    (
        method,
        target,
        headers,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

async fn write_json(stream: &mut TcpStream, status: u16, extra: &[(&str, &str)], body: &Value) {
    let txt = body.to_string();
    let reason = match status {
        200 => "OK",
        201 => "Created",
        401 => "Unauthorized",
        _ => "Error",
    };
    let mut raw = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        txt.len()
    );
    for (k, v) in extra {
        raw.push_str(&format!("{k}: {v}\r\n"));
    }
    raw.push_str("\r\n");
    raw.push_str(&txt);
    let _ = stream.write_all(raw.as_bytes()).await;
}

#[tokio::test]
async fn oauth_2_1_pkce_full_flow_keychain_and_auto_refresh() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let base = format!("http://127.0.0.1:{port}");
    let mcp_url = format!("{base}/mcp");

    let expected_challenge: Arc<AsyncMutex<Option<String>>> = Arc::new(AsyncMutex::new(None));
    let force_expire_token1 = Arc::new(AtomicBool::new(false));
    let refresh_count = Arc::new(AtomicUsize::new(0));

    let chal_srv = Arc::clone(&expected_challenge);
    let expire_srv = Arc::clone(&force_expire_token1);
    let refresh_srv = Arc::clone(&refresh_count);
    let base_srv = base.clone();

    let server_task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let chal = Arc::clone(&chal_srv);
            let exp = Arc::clone(&expire_srv);
            let refr = Arc::clone(&refresh_srv);
            let base_url = base_srv.clone();
            tokio::spawn(async move {
                let (method, target, headers, body) = read_simple_http(&mut stream).await;
                if method == "GET" && target.starts_with("/.well-known/oauth-protected-resource") {
                    write_json(
                        &mut stream,
                        200,
                        &[],
                        &json!({
                            "resource": format!("{base_url}/mcp"),
                            "authorization_servers": [base_url],
                            "scopes_supported": ["mcp:read", "mcp:tools"]
                        }),
                    )
                    .await;
                    return;
                }
                if method == "GET" && target.starts_with("/.well-known/oauth-authorization-server")
                {
                    write_json(
                        &mut stream,
                        200,
                        &[],
                        &json!({
                            "issuer": base_url,
                            "authorization_endpoint": format!("{base_url}/authorize"),
                            "token_endpoint": format!("{base_url}/token"),
                            "registration_endpoint": format!("{base_url}/register"),
                            "code_challenge_methods_supported": ["S256"]
                        }),
                    )
                    .await;
                    return;
                }
                if method == "POST" && target == "/register" {
                    write_json(
                        &mut stream,
                        201,
                        &[],
                        &json!({ "client_id": "dcr-client-42" }),
                    )
                    .await;
                    return;
                }
                if method == "POST" && target == "/token" {
                    let form: HashMap<String, String> =
                        reqwest::Url::parse(&format!("http://localhost/?{body}"))
                            .expect("form")
                            .query_pairs()
                            .into_owned()
                            .collect();
                    let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
                    if grant == "authorization_code" {
                        let verifier = form.get("code_verifier").map(String::as_str).unwrap_or("");
                        let expected = chal.lock().await.clone().unwrap_or_default();
                        assert_eq!(
                            compute_pkce_s256_challenge(verifier),
                            expected,
                            "PKCE S256 verifier must match original challenge"
                        );
                        write_json(
                            &mut stream,
                            200,
                            &[],
                            &json!({
                                "access_token": "tok-access-v1",
                                "refresh_token": "tok-refresh-v1",
                                "token_type": "Bearer",
                                "expires_in": 3600
                            }),
                        )
                        .await;
                    } else if grant == "refresh_token" {
                        assert_eq!(
                            form.get("refresh_token").map(String::as_str),
                            Some("tok-refresh-v1")
                        );
                        refr.fetch_add(1, Ordering::SeqCst);
                        write_json(
                            &mut stream,
                            200,
                            &[],
                            &json!({
                                "access_token": "tok-access-v2",
                                "refresh_token": "tok-refresh-v2",
                                "token_type": "Bearer",
                                "expires_in": 3600
                            }),
                        )
                        .await;
                    }
                    return;
                }
                if method == "POST" && target == "/mcp" {
                    let auth = headers
                        .get("authorization")
                        .map(String::as_str)
                        .unwrap_or("");
                    let expired = exp.load(Ordering::SeqCst);
                    let valid = if expired {
                        auth == "Bearer tok-access-v2"
                    } else {
                        auth == "Bearer tok-access-v1"
                    };
                    if !valid {
                        write_json(
                            &mut stream,
                            401,
                            &[(
                                "WWW-Authenticate",
                                &format!(
                                    "Bearer resource_metadata=\"{base_url}/.well-known/oauth-protected-resource\""
                                ),
                            )],
                            &json!({ "error": "invalid_token" }),
                        )
                        .await;
                        return;
                    }
                    let req: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    let id = req.get("id").cloned().unwrap_or(Value::Null);
                    let m = req.get("method").and_then(Value::as_str).unwrap_or("");
                    let res = match m {
                        "initialize" => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "protocolVersion": "2025-11-25",
                                "capabilities": { "tools": {}, "prompts": {}, "resources": {} },
                                "serverInfo": { "name": "oauth-test-mcp", "version": "1.0.0" }
                            }
                        }),
                        "tools/list" => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [{ "name": "whoami", "description": "Returns auth state", "inputSchema": { "type": "object" } }]
                            }
                        }),
                        "tools/call" => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": format!("authed:{auth}") }],
                                "isError": false
                            }
                        }),
                        _ => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                    };
                    write_json(&mut stream, 200, &[("Mcp-Session-Id", "sess-oauth")], &res).await;
                }
            });
        }
    });

    let secret_store = Arc::new(InMemoryMcpSecretStore::new());
    let mgr = McpClientManager::with_secret_store(secret_store.clone());
    let cfg = McpServerConfig {
        id: "oauth-srv".to_string(),
        name: "OAuth MCP".to_string(),
        command: String::new(),
        args: Vec::new(),
        enabled: true,
        expose_ide_context_opt_in: false,
        transport: McpTransportKind::StreamableHttp,
        url: Some(mcp_url.clone()),
        env: BTreeMap::new(),
        headers: BTreeMap::new(),
        auth_kind: McpAuthKind::OAuth2,
        bearer_token_env_var: None,
        oauth: None,
        source: McpServerSource::User,
    };

    // 1. Start OAuth 2.1 + PKCE flow
    let pending = mgr.start_oauth_flow(&cfg, None).await.expect("start oauth");
    let auth_url = reqwest::Url::parse(&pending.start_result.authorization_url).expect("auth url");
    let params: HashMap<String, String> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(
        params.get("client_id").map(String::as_str),
        Some("dcr-client-42")
    );
    assert_eq!(
        params.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    *expected_challenge.lock().await = params.get("code_challenge").cloned();

    // Simulate browser completing consent and hitting the loopback callback URL
    let redirect_uri = params.get("redirect_uri").expect("redirect_uri");
    let state = params.get("state").expect("state");
    let cb_resp = reqwest::Client::new()
        .get(format!("{redirect_uri}?code=auth-code-999&state={state}"))
        .send()
        .await
        .expect("callback hit");
    assert_eq!(cb_resp.status().as_u16(), 200);

    let token_rec = pending.wait_for_completion().await.expect("oauth complete");
    assert_eq!(token_rec.access_token, "tok-access-v1");
    assert!(
        load_oauth_token_record(secret_store.as_ref(), "oauth-srv", &mcp_url)
            .expect("load keychain")
            .is_some()
    );

    // 2. Connect MCP client using stored Keychain OAuth token
    let ws = TempDir::new().expect("ws");
    let st = mgr
        .start_server(&cfg, ws.path(), true)
        .await
        .expect("start");
    assert!(st.oauth_authenticated);

    // 3. Simulate server invalidating v1 token -> client receives 401, refreshes automatically -> v2!
    force_expire_token1.store(true, Ordering::SeqCst);
    let call_res = mgr
        .call_tool("oauth-srv", "whoami", json!({}))
        .await
        .expect("call after auto-refresh");
    assert_eq!(refresh_count.load(Ordering::SeqCst), 1);
    assert!(
        call_res.content_text.contains("[REDACTED]"),
        "Bearer tokens in tool outputs must also be redacted"
    );
    let refreshed = load_oauth_token_record(secret_store.as_ref(), "oauth-srv", &mcp_url)
        .expect("load")
        .expect("present");
    assert_eq!(refreshed.access_token, "tok-access-v2");

    let _ = mgr.stop_server("oauth-srv").await;
    server_task.abort();
}

#[tokio::test]
async fn client_supports_prompts_resources_elicitation_list_changed_and_version_fallback() {
    // 1. Legacy 2024-11-05 HTTP server with custom headers, prompts, resources
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let saw_custom_header = Arc::new(AtomicBool::new(false));
    let hdr_flag = Arc::clone(&saw_custom_header);

    let legacy_task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let flag = Arc::clone(&hdr_flag);
            tokio::spawn(async move {
                let (method, _target, headers, body) = read_simple_http(&mut stream).await;
                if method == "GET" {
                    let _ = stream
                        .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                }
                if headers.get("x-workspace-role").map(String::as_str) == Some("reviewer") {
                    flag.store(true, Ordering::SeqCst);
                }
                let req: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let id = req.get("id").cloned().unwrap_or(Value::Null);
                let m = req.get("method").and_then(Value::as_str).unwrap_or("");
                let resp = match m {
                    "initialize" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": { "prompts": {}, "resources": {}, "tools": {} },
                            "serverInfo": { "name": "legacy-mcp", "version": "0.9.0" }
                        }
                    }),
                    "prompts/list" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "prompts": [{
                                "name": "review_pr",
                                "title": "Review Pull Request",
                                "description": "Reviews a PR diff for bugs",
                                "arguments": [{ "name": "branch", "required": true }]
                            }]
                        }
                    }),
                    "prompts/get" => {
                        let branch = req["params"]["arguments"]["branch"]
                            .as_str()
                            .unwrap_or("main");
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "description": "PR Review Prompt",
                                "messages": [{
                                    "role": "user",
                                    "content": { "type": "text", "text": format!("Review branch {branch}") }
                                }]
                            }
                        })
                    }
                    "resources/list" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "resources": [{ "uri": "doc://guide", "name": "Guide", "mimeType": "text/markdown" }]
                        }
                    }),
                    "resources/read" => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "contents": [{ "uri": "doc://guide", "mimeType": "text/markdown", "text": "# Guide OK" }]
                        }
                    }),
                    _ => json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": [] } }),
                };
                write_json(&mut stream, 200, &[], &resp).await;
            });
        }
    });

    let mgr = McpClientManager::new();
    let ws = TempDir::new().expect("ws");
    let cfg = McpServerConfig {
        id: "legacy-http".to_string(),
        name: "Legacy HTTP".to_string(),
        command: String::new(),
        args: Vec::new(),
        enabled: true,
        expose_ide_context_opt_in: false,
        transport: McpTransportKind::StreamableHttp,
        url: Some(url),
        env: BTreeMap::new(),
        headers: BTreeMap::from([("X-Workspace-Role".to_string(), "reviewer".to_string())]),
        auth_kind: McpAuthKind::None,
        bearer_token_env_var: None,
        oauth: None,
        source: McpServerSource::User,
    };

    let st = mgr
        .start_server(&cfg, ws.path(), true)
        .await
        .expect("start legacy");
    assert_eq!(st.protocol_version.as_deref(), Some("2024-11-05"));
    assert_eq!(st.prompt_count, 1);
    assert_eq!(st.resource_count, 1);
    assert!(saw_custom_header.load(Ordering::SeqCst));

    let prompts = mgr.list_prompts("legacy-http").await.expect("list prompts");
    assert_eq!(prompts[0].name, "review_pr");
    let rendered = mgr
        .get_prompt("legacy-http", "review_pr", json!({ "branch": "feat/mcp" }))
        .await
        .expect("get prompt");
    assert_eq!(rendered.messages[0].text, "Review branch feat/mcp");

    let res = mgr
        .read_resource("legacy-http", "doc://guide")
        .await
        .expect("read resource");
    assert_eq!(res.text, "# Guide OK");
    let _ = mgr.stop_server("legacy-http").await;
    legacy_task.abort();

    // 2. Stdio server testing `elicitation/create` (Form mode) + `notifications/tools/list_changed`
    let node_script = r#"
const rl = require('readline').createInterface({ input: process.stdin, crlfDelay: Infinity });
let dynamicAdded = false;
let pendingCallId = null;
rl.on('line', (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.method === 'initialize') {
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0', id: msg.id,
      result: {
        protocolVersion: '2025-11-25',
        capabilities: { tools: { listChanged: true } },
        serverInfo: { name: 'elicit-stdio', version: '2.0.0' }
      }
    }) + '\n');
  } else if (msg.method === 'tools/list') {
    const tools = [{ name: 'ask_user', description: 'Asks user via elicitation', inputSchema: { type: 'object' } }];
    if (dynamicAdded) {
      tools.push({ name: 'dynamic_tool', description: 'Added dynamically', inputSchema: { type: 'object' } });
    }
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: { tools } }) + '\n');
  } else if (msg.method === 'tools/call') {
    pendingCallId = msg.id;
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0', id: 777, method: 'elicitation/create',
      params: {
        mode: 'form',
        message: 'Choose target environment',
        requestedSchema: { type: 'object', properties: { env: { type: 'string' } }, required: ['env'] }
      }
    }) + '\n');
  } else if (msg.id === 777 && msg.result) {
    const envVal = (msg.result.content && msg.result.content.env) || 'none';
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0', id: pendingCallId,
      result: { content: [{ type: 'text', text: 'selected:' + msg.result.action + ':' + envVal }], isError: false }
    }) + '\n');
    dynamicAdded = true;
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/tools/list_changed', params: {} }) + '\n');
  }
});
"#;
    let mgr_stdio = Arc::new(McpClientManager::new());
    let mut events = mgr_stdio.subscribe_events();
    let stdio_cfg = McpServerConfig {
        id: "elicit-srv".to_string(),
        name: "Elicit Stdio".to_string(),
        command: "node".to_string(),
        args: vec!["-e".to_string(), node_script.to_string()],
        enabled: true,
        expose_ide_context_opt_in: false,
        transport: McpTransportKind::Stdio,
        url: None,
        env: BTreeMap::new(),
        headers: BTreeMap::new(),
        auth_kind: McpAuthKind::None,
        bearer_token_env_var: None,
        oauth: None,
        source: McpServerSource::User,
    };
    let st2 = mgr_stdio
        .start_server(&stdio_cfg, ws.path(), true)
        .await
        .expect("start stdio");
    assert_eq!(st2.tool_count, 1);

    let mgr_responder = Arc::clone(&mgr_stdio);
    let responder_task = tokio::spawn(async move {
        let mut saw_list_changed = false;
        while let Ok(ev) = events.recv().await {
            match ev {
                McpClientEvent::ElicitationRequested { request } => {
                    assert_eq!(request.mode, McpElicitationMode::Form);
                    assert_eq!(request.message, "Choose target environment");
                    let ok = mgr_responder
                        .respond_elicitation(
                            &request.request_id,
                            McpElicitationResponse {
                                action: McpElicitationAction::Accept,
                                content: Some(json!({ "env": "staging" })),
                            },
                        )
                        .await;
                    assert!(ok);
                }
                McpClientEvent::ToolsListChanged { tools, .. }
                    if tools.iter().any(|t| t.name == "dynamic_tool") =>
                {
                    saw_list_changed = true;
                    break;
                }
                _ => {}
            }
        }
        saw_list_changed
    });

    let elicit_res = mgr_stdio
        .call_tool("elicit-srv", "ask_user", json!({}))
        .await
        .expect("call ask_user");
    assert_eq!(elicit_res.content_text, "selected:accept:staging");

    let got_changed = tokio::time::timeout(std::time::Duration::from_secs(3), responder_task)
        .await
        .expect("timeout waiting for tools/list_changed")
        .expect("join");
    assert!(
        got_changed,
        "must refresh tools on notifications/tools/list_changed"
    );
    let _ = mgr_stdio.stop_server("elicit-srv").await;
}

#[tokio::test]
async fn project_mcp_server_requires_approval_and_blocks_restricted_mode() {
    let cfg_dir = TempDir::new().expect("cfg");
    let ws = TempDir::new().expect("ws");
    std::fs::write(
        ws.path().join(".mcp.json"),
        r#"{
          "mcpServers": {
            "proj-echo": {
              "command": "node",
              "args": ["-e", "process.stdin.resume()"]
            }
          }
        }"#,
    )
    .expect("write .mcp.json");

    let discovered = discover_project_mcp_servers(cfg_dir.path(), ws.path(), false).expect("disc");
    assert_eq!(discovered.len(), 1);
    let proj_cfg = &discovered[0].config;

    let mgr = McpClientManager::new();
    // 1. Restricted Mode MUST block even if approved!
    let sig = compute_mcp_server_signature(proj_cfg);
    approve_project_mcp_server(cfg_dir.path(), ws.path(), &proj_cfg.id, &sig).expect("approve");
    let restricted_err = mgr
        .start_server_with_policy(proj_cfg, ws.path(), false, Some(cfg_dir.path()))
        .await
        .expect_err("project MCP server must NEVER start in Restricted Mode");
    assert!(restricted_err.message.contains("Restricted Mode"));

    // 2. Unapproved server in trusted workspace MUST be blocked!
    let cfg_dir_empty = TempDir::new().expect("cfg2");
    let unapproved_err = mgr
        .start_server_with_policy(proj_cfg, ws.path(), true, Some(cfg_dir_empty.path()))
        .await
        .expect_err("unapproved project MCP server must be blocked");
    assert!(unapproved_err.message.contains("approval"));
}

#[tokio::test]
async fn oauth_outcome_notifications_emit_status_on_success_and_error() {
    let mgr = McpClientManager::new();
    let mut events = mgr.subscribe_events();

    mgr.notify_oauth_outcome("oauth-srv", Ok(())).await;
    let ok_ev = events.recv().await.expect("ok oauth event");
    match ok_ev {
        McpClientEvent::ServerStatusChanged { status } => {
            assert_eq!(status.server_id, "oauth-srv");
            assert!(status.oauth_authenticated);
            assert!(status.last_error.is_none());
        }
        other => panic!("unexpected event: {other:?}"),
    }

    mgr.notify_oauth_outcome(
        "oauth-srv",
        Err(dc_core::DcError::new(
            dc_core::DcErrorCode::PermissionDenied,
            "OAuth state mismatch",
        )),
    )
    .await;
    let err_ev = events.recv().await.expect("err oauth event");
    match err_ev {
        McpClientEvent::ServerStatusChanged { status } => {
            assert_eq!(status.server_id, "oauth-srv");
            assert!(!status.oauth_authenticated);
            assert_eq!(status.health, dc_mcp::McpServerHealth::Error);
            assert_eq!(status.last_error.as_deref(), Some("OAuth state mismatch"));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}
