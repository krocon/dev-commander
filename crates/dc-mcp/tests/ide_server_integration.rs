//! Integration tests for the live Streamable HTTP IDE MCP Server & `dc mcp` stdio bridge.

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_mcp::{
    IdeMcpCallStatus, IdeMcpHost, IdeMcpHostFuture, IdeMcpServerConfig, IdeMcpServerEvent,
    IdeMcpServerManager, MCP_LATEST_PROTOCOL_VERSION, McpAuthKind, McpClientManager,
    McpClientSnippetKind, McpSecretStore, McpServerConfig, McpServerSource, McpTransportKind,
    discover_running_ide_mcp_server, ide_mcp_lockfile_path, run_stdio_bridge_io,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex as AsyncMutex, broadcast};

type OpenedFileEntry = (String, Option<u32>, Option<u32>);

struct LiveTestIdeHost {
    workspace_root: PathBuf,
    trusted: AtomicBool,
    opened_files: AsyncMutex<Vec<OpenedFileEntry>>,
    renamed_symbols: AsyncMutex<Vec<String>>,
}

impl LiveTestIdeHost {
    fn new(workspace_root: PathBuf, trusted: bool) -> Self {
        Self {
            workspace_root,
            trusted: AtomicBool::new(trusted),
            opened_files: AsyncMutex::new(Vec::new()),
            renamed_symbols: AsyncMutex::new(Vec::new()),
        }
    }
}

impl IdeMcpHost for LiveTestIdeHost {
    fn active_workspace_root(&self) -> Option<PathBuf> {
        Some(self.workspace_root.clone())
    }

    fn is_workspace_trusted(&self, _workspace_root: &Path) -> bool {
        self.trusted.load(Ordering::SeqCst)
    }

    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: Value,
        event_tx: &'a broadcast::Sender<IdeMcpServerEvent>,
    ) -> IdeMcpHostFuture<'a, DcResult<Value>> {
        Box::pin(async move {
            match tool_name {
                "ide_get_diagnostics" => Ok(json!({
                    "diagnostics": [
                        {
                            "path": "src/math.ts",
                            "line": 4,
                            "column": 12,
                            "severity": "error",
                            "message": "Type 'string' is not assignable to type 'number'."
                        }
                    ]
                })),
                "ide_open_file" => {
                    let path = arguments
                        .get("path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "missing path"))?
                        .to_string();
                    let line = arguments
                        .get("line")
                        .and_then(Value::as_u64)
                        .map(|v| v as u32);
                    let column = arguments
                        .get("column")
                        .and_then(Value::as_u64)
                        .map(|v| v as u32);
                    self.opened_files
                        .lock()
                        .await
                        .push((path.clone(), line, column));
                    let _ = event_tx.send(IdeMcpServerEvent::OpenFileRequested {
                        path: path.clone(),
                        line,
                        column,
                    });
                    Ok(json!({ "opened": path, "line": line, "column": column }))
                }
                "ide_get_buffer_content" => Ok(json!({
                    "path": "src/math.ts",
                    "dirty": true,
                    "content": "export const unsaved = 42;\n"
                })),
                "ide_git_status" => Ok(json!({
                    "branch": "main",
                    "modified": ["src/math.ts"]
                })),
                "ide_debug_get_state" => Ok(json!({
                    "sessions": [{ "id": "dbg-1", "state": "paused", "breakpoints": 2 }]
                })),
                "ide_rename_symbol" => {
                    let new_name = arguments
                        .get("newName")
                        .and_then(Value::as_str)
                        .unwrap_or("renamed")
                        .to_string();
                    self.renamed_symbols.lock().await.push(new_name.clone());
                    Ok(json!({ "renamedTo": new_name, "filesChanged": 1 }))
                }
                other => Err(DcError::new(
                    DcErrorCode::NotFound,
                    format!("Unhandled test tool: {other}"),
                )),
            }
        })
    }
}

#[tokio::test]
async fn ide_server_auth_origin_live_tools_approval_and_stdio_bridge() {
    let cfg_dir = TempDir::new().expect("cfg tempdir");
    let ws_dir = TempDir::new().expect("ws tempdir");
    let host = Arc::new(LiveTestIdeHost::new(ws_dir.path().to_path_buf(), true));
    let server = Arc::new(IdeMcpServerManager::new());

    // Start IDE MCP server in default read-only mode
    let status = server
        .start(cfg_dir.path(), IdeMcpServerConfig::default(), host.clone())
        .await
        .expect("start ide mcp server");
    assert!(status.running);
    let url = status.url.clone().expect("url");
    assert!(
        url.starts_with("http://127.0.0.1:"),
        "IDE MCP server must bind exclusively to 127.0.0.1, got {url}"
    );
    assert!(
        !status.allow_write_tools,
        "write tools must default to false"
    );

    // Verify 0600 lockfile written and discoverable
    let lock_path = ide_mcp_lockfile_path(cfg_dir.path());
    let lock = discover_running_ide_mcp_server(&lock_path).expect("discover lockfile");
    assert_eq!(lock.url, url);
    assert!(!lock.token.is_empty());

    // 1. Security checks: missing/wrong Bearer token -> 401; foreign Origin -> 403
    let raw_http = reqwest::Client::new();
    let no_auth = raw_http
        .post(&url)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"ping"}))
        .send()
        .await
        .expect("no auth req");
    assert_eq!(no_auth.status().as_u16(), 401);

    let wrong_auth = raw_http
        .post(&url)
        .header("Authorization", "Bearer wrong-token-value")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"ping"}))
        .send()
        .await
        .expect("wrong auth req");
    assert_eq!(wrong_auth.status().as_u16(), 401);

    let bad_origin = raw_http
        .post(&url)
        .header("Authorization", format!("Bearer {}", lock.token))
        .header("Origin", "https://evil.attacker.example")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"ping"}))
        .send()
        .await
        .expect("bad origin req");
    assert_eq!(bad_origin.status().as_u16(), 403);

    let null_origin = raw_http
        .post(&url)
        .header("Authorization", format!("Bearer {}", lock.token))
        .header("Origin", "null")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"ping"}))
        .send()
        .await
        .expect("null origin req");
    assert_eq!(null_origin.status().as_u16(), 403);

    // 2. Real MCP client connects via Streamable HTTP with Bearer token (via SecretStore)
    let mut ui_events = server.subscribe_events();

    // Use direct Bearer via SecretStore so we don't mutate process-global env vars in parallel tests.
    let secret_store = Arc::new(dc_mcp::InMemoryMcpSecretStore::new());
    secret_store
        .set_secret("DC_TEST_IDE_MCP_TOK", &lock.token)
        .expect("set secret");
    let authed_client = McpClientManager::with_secret_store(secret_store);
    let mut authed_client_events = authed_client.subscribe_events();
    let mcp_cfg = McpServerConfig {
        id: "ide-self".to_string(),
        name: "Dev Commander IDE".to_string(),
        command: String::new(),
        args: Vec::new(),
        enabled: true,
        expose_ide_context_opt_in: false,
        transport: McpTransportKind::StreamableHttp,
        url: Some(url.clone()),
        env: BTreeMap::new(),
        headers: BTreeMap::new(),
        auth_kind: McpAuthKind::Bearer,
        bearer_token_env_var: Some("DC_TEST_IDE_MCP_TOK".to_string()),
        oauth: None,
        source: McpServerSource::User,
    };

    let client_status = authed_client
        .start_server(&mcp_cfg, ws_dir.path(), true)
        .await
        .expect("connect real MCP client to IDE server");
    assert_eq!(
        client_status.protocol_version.as_deref(),
        Some(MCP_LATEST_PROTOCOL_VERSION)
    );
    assert_eq!(
        client_status.tool_count, 19,
        "read-only default exposes 19 tools (including codebase_search)"
    );

    let tools = authed_client
        .list_tools("ide-self")
        .await
        .expect("list tools");
    assert!(tools.iter().any(|t| t.name == "ide_get_diagnostics"));
    assert!(tools.iter().any(|t| t.name == "codebase_search"));
    assert!(tools.iter().any(|t| t.name == "ide_open_file"));
    assert!(
        !tools.iter().any(|t| t.name == "ide_rename_symbol"),
        "write tool must NOT be listed while allow_write_tools == false"
    );

    // Call live tools: diagnostics, open_file, buffer content, git status, debug state
    let diag_res = authed_client
        .call_tool("ide-self", "ide_get_diagnostics", json!({}))
        .await
        .expect("call ide_get_diagnostics");
    assert!(!diag_res.is_error);
    assert!(diag_res.content_text.contains("src/math.ts"));

    let open_res = authed_client
        .call_tool(
            "ide-self",
            "ide_open_file",
            json!({ "path": "src/math.ts", "line": 4, "column": 12 }),
        )
        .await
        .expect("call ide_open_file");
    assert!(!open_res.is_error);
    assert_eq!(
        host.opened_files.lock().await.as_slice(),
        &[("src/math.ts".to_string(), Some(4), Some(12))]
    );

    let buf_res = authed_client
        .call_tool("ide-self", "ide_get_buffer_content", json!({}))
        .await
        .expect("call ide_get_buffer_content");
    assert!(buf_res.content_text.contains("unsaved = 42"));

    let git_res = authed_client
        .call_tool("ide-self", "ide_git_status", json!({}))
        .await
        .expect("call ide_git_status");
    assert!(git_res.content_text.contains("main"));

    let dbg_res = authed_client
        .call_tool("ide-self", "ide_debug_get_state", json!({}))
        .await
        .expect("call ide_debug_get_state");
    assert!(dbg_res.content_text.contains("dbg-1"));

    // Write tool MUST be refused while allow_write_tools == false
    let write_disabled_err = authed_client
        .call_tool(
            "ide-self",
            "ide_rename_symbol",
            json!({ "path": "src/math.ts", "line": 1, "column": 1, "newName": "calc" }),
        )
        .await
        .expect_err("write tool must fail when write tools disabled");
    assert!(write_disabled_err.message.contains("disabled"));

    // Toggle write tools ON -> server emits notifications/tools/list_changed over GET SSE!
    let updated_status = server.set_allow_write_tools(true).await;
    assert_eq!(updated_status.exposed_tool_count, 25);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if let Ok(dc_mcp::McpClientEvent::ToolsListChanged { tools, .. }) =
                authed_client_events.recv().await
            {
                assert_eq!(tools.len(), 25);
                break;
            }
        }
    })
    .await
    .expect("client must receive live notifications/tools/list_changed over GET SSE");

    // In Restricted Mode (`trusted == false`), write tool AND git subprocess tools MUST be blocked!
    host.trusted.store(false, Ordering::SeqCst);
    let restricted_err = authed_client
        .call_tool(
            "ide-self",
            "ide_rename_symbol",
            json!({ "path": "src/math.ts", "line": 1, "column": 1, "newName": "calc" }),
        )
        .await
        .expect_err("write tool must fail in Restricted Mode");
    assert!(restricted_err.message.contains("Restricted Mode"));

    let git_status_restricted = authed_client
        .call_tool("ide-self", "ide_git_status", json!({}))
        .await
        .expect_err("ide_git_status must fail in Restricted Mode");
    assert!(git_status_restricted.message.contains("Restricted Mode"));

    let git_diff_restricted = authed_client
        .call_tool("ide-self", "ide_git_diff", json!({}))
        .await
        .expect_err("ide_git_diff must fail in Restricted Mode");
    assert!(git_diff_restricted.message.contains("Restricted Mode"));

    // Restore trust -> approval gate fires -> test Approve flow!
    host.trusted.store(true, Ordering::SeqCst);
    let server_for_approve = Arc::clone(&server);
    let approver_task = tokio::spawn(async move {
        while let Ok(ev) = ui_events.recv().await {
            if let IdeMcpServerEvent::ApprovalRequested { request } = ev {
                assert_eq!(request.tool_name, "ide_rename_symbol");
                let ok = server_for_approve
                    .respond_approval(&request.request_id, true)
                    .await;
                assert!(ok);
                break;
            }
        }
    });

    let rename_res = authed_client
        .call_tool(
            "ide-self",
            "ide_rename_symbol",
            json!({ "path": "src/math.ts", "line": 1, "column": 1, "newName": "calc" }),
        )
        .await
        .expect("approved write tool should execute");
    approver_task.await.expect("approver task");
    assert!(!rename_res.is_error);
    assert!(rename_res.content_text.contains("calc"));

    // Verify call log & connected clients
    let log = server.call_log().await;
    assert!(
        log.iter()
            .any(|e| e.tool_name == "ide_get_diagnostics" && e.status == IdeMcpCallStatus::Ok)
    );
    assert!(
        log.iter()
            .any(|e| e.tool_name == "ide_rename_symbol" && e.status == IdeMcpCallStatus::Denied)
    );
    assert!(
        log.iter()
            .any(|e| e.tool_name == "ide_rename_symbol" && e.status == IdeMcpCallStatus::Ok)
    );

    let cur_status = server.status().await;
    assert_eq!(cur_status.connected_clients.len(), 1);
    assert_eq!(cur_status.connected_clients[0].client_name, "dev-commander");

    // Verify client snippet generation
    let claude_snippet = server
        .build_client_config_snippet(McpClientSnippetKind::ClaudeCode)
        .await;
    assert!(claude_snippet.content.contains("mcp"));

    // 3. Verify `dc mcp` stdio-to-Streamable-HTTP bridge over duplex pipes!
    let (mut client_write, bridge_read) = tokio::io::duplex(16 * 1024);
    let (bridge_write, client_read) = tokio::io::duplex(16 * 1024);
    let lock_clone = lock.clone();
    let bridge_task = tokio::spawn(async move {
        run_stdio_bridge_io(&lock_clone, BufReader::new(bridge_read), bridge_write).await
    });

    let mut out_lines = BufReader::new(client_read).lines();
    client_write
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"clientInfo\":{\"name\":\"claude-code-test\"}}}\n",
        )
        .await
        .expect("write init");
    let init_line = out_lines
        .next_line()
        .await
        .expect("read init")
        .expect("init line");
    let init_json: Value = serde_json::from_str(&init_line).expect("parse init");
    assert_eq!(
        init_json["result"]["serverInfo"]["name"],
        "dev-commander-ide"
    );

    client_write
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"ide_get_diagnostics\",\"arguments\":{}}}\n",
        )
        .await
        .expect("write diag");
    let diag_line = out_lines
        .next_line()
        .await
        .expect("read diag")
        .expect("diag line");
    let diag_json: Value = serde_json::from_str(&diag_line).expect("parse diag");
    assert!(
        diag_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("src/math.ts")
    );

    drop(client_write);
    bridge_task.await.expect("bridge join").expect("bridge ok");

    // 4. Hardened HTTP parser: oversized request line / header line without '\n' must be rejected
    //    immediately with 414 / 431 without unbounded allocation.
    {
        let mut raw_req_stream = tokio::net::TcpStream::connect(("127.0.0.1", lock.port))
            .await
            .expect("connect raw tcp for oversized request line");
        let huge_req_line = format!("POST /{} HTTP/1.1", "A".repeat(10_000));
        raw_req_stream
            .write_all(huge_req_line.as_bytes())
            .await
            .expect("write huge request line");
        let _ = raw_req_stream.flush().await;
        let mut resp_line = String::new();
        let mut br = BufReader::new(raw_req_stream);
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            br.read_line(&mut resp_line),
        )
        .await
        .expect("oversized request line must respond promptly")
        .expect("read status");
        assert!(
            resp_line.contains("414"),
            "expected HTTP 414 for oversized request line without newline, got: {resp_line}"
        );
    }
    {
        let mut raw_hdr_stream = tokio::net::TcpStream::connect(("127.0.0.1", lock.port))
            .await
            .expect("connect raw tcp for oversized header line");
        let mut payload = String::from("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Overflow: ");
        payload.push_str(&"B".repeat(20_000));
        raw_hdr_stream
            .write_all(payload.as_bytes())
            .await
            .expect("write huge header line");
        let _ = raw_hdr_stream.flush().await;
        let mut resp_line = String::new();
        let mut br = BufReader::new(raw_hdr_stream);
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            br.read_line(&mut resp_line),
        )
        .await
        .expect("oversized header line must respond promptly")
        .expect("read status");
        assert!(
            resp_line.contains("431"),
            "expected HTTP 431 for oversized header line without newline, got: {resp_line}"
        );
    }

    // 5. Open a raw GET /mcp SSE stream and verify `server.stop()` closes it immediately (< 2s)
    //    rather than hanging until the 20s keepalive interval.
    let mut sse_stream = tokio::net::TcpStream::connect(("127.0.0.1", lock.port))
        .await
        .expect("connect raw sse");
    let sse_req = format!(
        "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: text/event-stream\r\nAuthorization: Bearer {}\r\n\r\n",
        lock.port, lock.token
    );
    sse_stream
        .write_all(sse_req.as_bytes())
        .await
        .expect("write sse req");
    let mut sse_reader = BufReader::new(sse_stream);
    let mut sse_first = String::new();
    sse_reader
        .read_line(&mut sse_first)
        .await
        .expect("read sse status");
    assert!(sse_first.contains("200"), "SSE must connect with 200 OK");

    // 6. Clean shutdown removes lockfile AND terminates open SSE immediately
    let _ = authed_client.stop_server("ide-self").await;
    let stopped = server.stop().await;
    assert!(!stopped.running);
    assert!(
        !lock_path.exists(),
        "lockfile must be removed on server stop"
    );

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let mut line = String::new();
        loop {
            line.clear();
            let n = sse_reader.read_line(&mut line).await.unwrap_or(0);
            if n == 0 {
                break;
            }
        }
    })
    .await
    .expect("open GET /mcp SSE stream must terminate promptly on server.stop()");
}
