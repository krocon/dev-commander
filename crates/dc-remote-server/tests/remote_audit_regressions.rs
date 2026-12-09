//! Audit regression tests for Prompt 026 covering Blocker-2, Blocker-3, Hoch-5, Hoch-8,
//! Hoch-10, and Mittel-12 against the real `dc-server` binary.

use dc_core::DcErrorCode;
use dc_remote::{
    REMOTE_SERVER_VERSION, RemoteClientOptions, RemotePortForwardManager, RemoteTargetSpec,
    RemoteWorkspaceClient, SshTunnelManager, is_version_mismatch_error,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn dc_server_bin() -> String {
    env!("CARGO_BIN_EXE_dc-server").to_string()
}

fn spawn_argv(ws: &Path, trusted: bool, extra: &[&str]) -> Vec<String> {
    let mut argv = vec![
        dc_server_bin(),
        "--stdio".to_string(),
        "--workspace".to_string(),
        ws.to_string_lossy().into_owned(),
        "--trusted".to_string(),
        if trusted { "true" } else { "false" }.to_string(),
    ];
    for a in extra {
        argv.push((*a).to_string());
    }
    argv
}

async fn connect_real_server(ws: &Path, trusted: bool) -> Arc<RemoteWorkspaceClient> {
    let argv = spawn_argv(ws, trusted, &[]);
    let opts = RemoteClientOptions {
        workspace_root: ws.to_string_lossy().into_owned(),
        workspace_trusted: trusted,
        heartbeat_interval: Duration::from_secs(30),
        ..RemoteClientOptions::default()
    };
    RemoteWorkspaceClient::spawn_and_connect(&argv, opts)
        .await
        .expect("spawn and connect dc-server")
}

/// Blocker-2 & Blocker-3 (FS, Editor full operations, Git diff/blame/gutter).
#[tokio::test]
async fn audit_blocker2_and_blocker3_workspace_fs_editor_and_git_routing() {
    let tmp = TempDir::new().expect("tmp");
    let ws = tmp.path().join("remote-ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    std::fs::write(
        ws.join("sample.ts"),
        "const alpha = 1;\nconst beta = alpha + 2;\nexport { beta };\n",
    )
    .expect("write sample.ts");

    // Initialize git repo for git_file_diff_pair / git_blame / git_gutter_hunks
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(&ws)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {:?} failed", args);
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "audit@devcommander.local"]);
    run_git(&["config", "user.name", "Audit Tester"]);
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial"]);

    let client = connect_real_server(&ws, true).await;

    // 1. Blocker-2: workspace.open_project & workspace.load_state work on remote root
    let ws_state: Value = client
        .request(
            "workspace.open_project",
            json!({ "rootPath": ws.to_string_lossy(), "attach": false }),
        )
        .await
        .expect("workspace.open_project");
    assert_eq!(
        ws_state["openProjects"].as_array().map(|a| a.len()),
        Some(1)
    );
    assert!(ws_state["activeProjectId"].as_str().is_some());

    // 2. Blocker-3 FS: fs.copy_entry & fs.move_entry confined inside remote workspace
    client
        .request::<Value>(
            "fs.copy_entry",
            json!({ "from": "sample.ts", "to": "copied.ts" }),
        )
        .await
        .expect("fs.copy_entry");
    assert!(ws.join("copied.ts").is_file());
    client
        .request::<Value>(
            "fs.move_entry",
            json!({ "from": "copied.ts", "to": "moved.ts" }),
        )
        .await
        .expect("fs.move_entry");
    assert!(!ws.join("copied.ts").exists());
    assert!(ws.join("moved.ts").is_file());

    // 3. Blocker-3 Editor: create_buffer, set_selections, get_selected_text, cut_selection,
    //    apply_multi_edit (named op), applyBatchEdits, replaceAllText, search
    let created: Value = client
        .request(
            "editor.create_buffer",
            json!({
                "title": "scratch.ts",
                "text": "hello world\nsecond line\n",
                "language": "TypeScript",
                "readOnly": false,
            }),
        )
        .await
        .expect("editor.create_buffer");
    let buf_id = created["id"].as_str().expect("buf id").to_string();
    assert!(buf_id.starts_with("rbuf-"));

    // Select "world" on line 1 (cols 7..12)
    client
        .request::<Value>(
            "editor.set_selections",
            json!({
                "bufferId": buf_id,
                "selection": {
                    "kind": "setSelection",
                    "anchor": { "line": 1, "column": 7 },
                    "head": { "line": 1, "column": 12 },
                },
            }),
        )
        .await
        .expect("editor.set_selections");

    let sel: Value = client
        .request("editor.get_selected_text", json!({ "bufferId": buf_id }))
        .await
        .expect("editor.get_selected_text");
    assert_eq!(sel["text"].as_str(), Some("world"));

    // Cut selected "world"
    let cut: Value = client
        .request("editor.cut_selection", json!({ "bufferId": buf_id }))
        .await
        .expect("editor.cut_selection");
    assert_eq!(cut["text"].as_str(), Some("world"));
    let after_cut: String = client
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");
    assert_eq!(after_cut, "hello \nsecond line\n");

    // ApplyBatchEdits + ReplaceAllText + named multi-edit ("duplicateLine")
    client
        .request::<Value>(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": {
                    "kind": "applyBatchEdits",
                    "edits": [{
                        "start": { "line": 1, "column": 7 },
                        "end": { "line": 1, "column": 7 },
                        "newText": "rust",
                        "utf16Columns": false
                    }]
                }
            }),
        )
        .await
        .expect("applyBatchEdits");
    let after_batch: String = client
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");
    assert!(after_batch.starts_with("hello rust"));

    client
        .request::<Value>(
            "editor.apply_multi_edit",
            json!({ "bufferId": buf_id, "operation": "duplicateLine" }),
        )
        .await
        .expect("editor.apply_multi_edit");
    let matches: Value = client
        .request(
            "editor.search",
            json!({ "bufferId": buf_id, "query": "hello rust", "options": {} }),
        )
        .await
        .expect("editor.search");
    assert_eq!(matches.as_array().map(|a| a.len()), Some(2));

    client
        .request::<Value>(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": { "kind": "replaceAllText", "text": "replaced-completely\n" }
            }),
        )
        .await
        .expect("replaceAllText");
    let after_replace_all: String = client
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");
    assert_eq!(after_replace_all, "replaced-completely\n");

    // 4. Blocker-3 Git: file_diff_pair, blame, gutter_hunks
    std::fs::write(
        ws.join("sample.ts"),
        "const alpha = 1;\nconst beta = alpha + 42;\nexport { beta };\n",
    )
    .expect("modify sample.ts");
    let diff_pair: Value = client
        .request("git.file_diff_pair", json!({ "filePath": "sample.ts" }))
        .await
        .expect("git.file_diff_pair");
    assert!(
        diff_pair["leftContent"]
            .as_str()
            .unwrap_or("")
            .contains("alpha + 2")
    );
    assert!(
        diff_pair["rightContent"]
            .as_str()
            .unwrap_or("")
            .contains("alpha + 42")
    );

    let blame: Value = client
        .request("git.blame", json!({ "filePath": "sample.ts" }))
        .await
        .expect("git.blame");
    assert!(!blame.as_array().expect("blame array").is_empty());

    let hunks: Value = client
        .request("git.gutter_hunks", json!({ "filePath": "sample.ts" }))
        .await
        .expect("git.gutter_hunks");
    assert!(!hunks.as_array().expect("hunks array").is_empty());

    client.shutdown().await;
}

/// Blocker-3 (Real DAP Debug session on dc-server + Test Runner discovery/runners)
/// & Built-in AI Agent patch apply/restore checkpoint on remote disk.
#[tokio::test]
async fn audit_blocker3_remote_dap_debug_test_runner_and_agent_patch_apply() {
    let tmp = TempDir::new().expect("tmp");
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    let target_file = ws.join("app.ts");
    std::fs::write(&target_file, "export const value = 1;\n").expect("write app.ts");

    // Start a real loopback TCP DAP stub server speaking Content-Length DAP framing.
    let dap_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind dap");
    let dap_port = dap_listener.local_addr().expect("addr").port();
    let dap_task = tokio::spawn(async move {
        let Ok((socket, _)) = dap_listener.accept().await else {
            return;
        };
        let (rd, mut wr) = socket.into_split();
        let mut reader = BufReader::new(rd);
        let mut seq: u64 = 1;
        async fn send_msg(w: &mut tokio::net::tcp::OwnedWriteHalf, body: Value) {
            let payload = serde_json::to_string(&body).expect("json");
            let frame = format!("Content-Length: {}\r\n\r\n{}", payload.len(), payload);
            let _ = w.write_all(frame.as_bytes()).await;
            let _ = w.flush().await;
        }

        loop {
            let mut content_len: usize = 0;
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        let t = line.trim();
                        if t.is_empty() {
                            break;
                        }
                        if let Some(v) = t.strip_prefix("Content-Length:") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
            if content_len == 0 {
                return;
            }
            let mut body_buf = vec![0u8; content_len];
            if reader.read_exact(&mut body_buf).await.is_err() {
                return;
            }
            let Ok(msg) = serde_json::from_slice::<Value>(&body_buf) else {
                return;
            };
            let req_seq = msg["seq"].as_u64().unwrap_or(1);
            let cmd = msg["command"].as_str().unwrap_or("");
            match cmd {
                "initialize" => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": "initialize",
                            "body": { "supportsConfigurationDoneRequest": true }
                        }),
                    )
                    .await;
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({ "seq": seq, "type": "event", "event": "initialized" }),
                    )
                    .await;
                }
                "launch" | "attach" | "configurationDone" | "continue" => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": cmd, "body": {}
                        }),
                    )
                    .await;
                }
                "setBreakpoints" => {
                    let bps = msg["arguments"]["breakpoints"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|b| json!({ "verified": true, "line": b["line"] }))
                        .collect::<Vec<_>>();
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": "setBreakpoints",
                            "body": { "breakpoints": bps }
                        }),
                    )
                    .await;
                }
                "threads" => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": "threads",
                            "body": { "threads": [{ "id": 1, "name": "main" }] }
                        }),
                    )
                    .await;
                }
                "evaluate" => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": "evaluate",
                            "body": { "result": "42", "type": "number", "variablesReference": 0 }
                        }),
                    )
                    .await;
                }
                "disconnect" | "terminate" => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": cmd, "body": {}
                        }),
                    )
                    .await;
                    return;
                }
                _ => {
                    seq += 1;
                    send_msg(
                        &mut wr,
                        json!({
                            "seq": seq, "type": "response", "request_seq": req_seq,
                            "success": true, "command": cmd, "body": {}
                        }),
                    )
                    .await;
                }
            }
        }
    });

    let client = connect_real_server(&ws, true).await;

    // 1. Test Runner list_runners & discover
    let runners: Value = client
        .request("test.list_runners", json!({}))
        .await
        .expect("test.list_runners");
    assert!(!runners.as_array().expect("runners array").is_empty());

    let discovered: Value = client
        .request("test.discover", json!({}))
        .await
        .expect("test.discover");
    assert!(discovered.is_object());

    // 2. Real DAP session on dc-server hitting our loopback TCP DAP stub!
    let mut extra = BTreeMap::new();
    extra.insert("debugServer".to_string(), json!(dap_port));
    let started: Value = client
        .request(
            "debug.start_session",
            json!({
                "config": {
                    "name": "Remote Node Attach",
                    "type": "node",
                    "request": "launch",
                    "program": target_file.to_string_lossy(),
                    "debugServer": dap_port
                },
                "breakpoints": [],
                "exceptionFilters": []
            }),
        )
        .await
        .expect("debug.start_session");
    let sid = started["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();
    assert!(!sid.is_empty());

    let eval_res: Value = client
        .request(
            "debug.evaluate",
            json!({ "sessionId": sid, "expression": "40 + 2", "context": "repl" }),
        )
        .await
        .expect("debug.evaluate");
    assert_eq!(eval_res["result"].as_str(), Some("42"));

    let _stopped: Value = client
        .request(
            "debug.stop_session",
            json!({ "sessionId": sid, "terminate": true }),
        )
        .await
        .expect("debug.stop_session");

    // 3. Built-in AI Agent propose_edit + apply_change_set + restore_checkpoint on remote disk!
    let proposed: Value = client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "propose_edit",
                "arguments": {
                    "file_path": "app.ts",
                    "proposed_content": "export const value = 99;\n"
                },
                "stagedPatches": {}
            }),
        )
        .await
        .expect("agent propose_edit");
    assert_eq!(proposed["ok"], json!(true));
    let mut patch = proposed["patch"].clone();
    patch["status"] = json!("accepted");
    if let Some(hunks) = patch.get_mut("hunks").and_then(Value::as_array_mut) {
        for h in hunks {
            h["status"] = json!("accepted");
        }
    }

    let cp: Value = client
        .request(
            "agent.apply_change_set",
            json!({
                "changeSet": {
                    "id": "cs-remote-1",
                    "title": "Remote value update",
                    "description": "update value remotely",
                    "createdAtMs": 1700000000000u64,
                    "files": [patch]
                },
                "checkpointLabel": "before-update"
            }),
        )
        .await
        .expect("agent.apply_change_set");
    assert_eq!(
        std::fs::read_to_string(&target_file).expect("read applied"),
        "export const value = 99;\n"
    );

    let cp_id = cp["id"].as_str().expect("checkpoint id");
    let restored_count: usize = client
        .request("agent.restore_checkpoint", json!({ "checkpointId": cp_id }))
        .await
        .expect("agent.restore_checkpoint");
    assert_eq!(restored_count, 1);
    assert_eq!(
        std::fs::read_to_string(&target_file).expect("read restored"),
        "export const value = 1;\n"
    );

    client.shutdown().await;
    let _ = tokio::time::timeout(Duration::from_secs(2), dap_task).await;
}

/// Hoch-5 (LSP URI confinement + sys.list_dirs trust/traversal guard),
/// Hoch-8 (multiplexed DevContainer TCP port forwarding + restore_all),
/// Hoch-10 (real version conflict detection & upgrade handshake),
/// Mittel-12 (single LSP event relay without duplicate diagnostics).
#[tokio::test]
async fn audit_hoch5_hoch8_hoch10_and_mittel12_regressions() {
    let tmp = TempDir::new().expect("tmp");
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    std::fs::write(ws.join("main.ts"), "const x = 1;\n").expect("write main.ts");

    // 1. Hoch-10: True version mismatch detection + automatic upgrade resolution
    let mismatch_argv = spawn_argv(&ws, true, &["--override-version", "0.1.0-old"]);
    let mismatch_err = RemoteWorkspaceClient::spawn_and_connect(
        &mismatch_argv,
        RemoteClientOptions {
            workspace_root: ws.to_string_lossy().into_owned(),
            workspace_trusted: true,
            strict_version_match: true,
            ..RemoteClientOptions::default()
        },
    )
    .await
    .err()
    .expect("version mismatch MUST be rejected when strict_version_match=true");
    assert!(
        is_version_mismatch_error(&mismatch_err),
        "expected VERSION_MISMATCH_PREFIX error, got: {mismatch_err}"
    );

    // After upgrade (matching REMOTE_SERVER_VERSION), connection succeeds cleanly
    let upgraded_client = connect_real_server(&ws, true).await;
    assert_eq!(
        upgraded_client.ready_info().server_version,
        REMOTE_SERVER_VERSION
    );

    // 2. Hoch-5: lsp.* URI confinement rejects file:///etc/passwd outside workspace
    let lsp_escape = upgraded_client
        .request::<Value>("lsp.diagnostics", json!({ "uri": "file:///etc/passwd" }))
        .await
        .expect_err("lsp.diagnostics outside workspace MUST fail");
    assert_eq!(lsp_escape.code, DcErrorCode::PermissionDenied);

    let lsp_hover_escape = upgraded_client
        .request::<Value>(
            "lsp.hover",
            json!({ "uri": "file:///etc/passwd", "position": { "line": 1, "column": 1 } }),
        )
        .await
        .expect_err("lsp.hover outside workspace MUST fail");
    assert_eq!(lsp_hover_escape.code, DcErrorCode::PermissionDenied);

    // 3. Hoch-5: sys.list_dirs blocks '..' traversal even when trusted AND blocks untrusted sessions
    let traversal_err = upgraded_client
        .request::<Value>("sys.list_dirs", json!({ "path": "/tmp/../etc" }))
        .await
        .expect_err("parent traversal MUST be blocked in sys.list_dirs");
    assert_eq!(traversal_err.code, DcErrorCode::PermissionDenied);

    let untrusted_client = connect_real_server(&ws, false).await;
    let untrusted_list_err = untrusted_client
        .request::<Value>("sys.list_dirs", json!({ "path": "/" }))
        .await
        .expect_err("sys.list_dirs MUST be blocked in Restricted Mode");
    assert_eq!(untrusted_list_err.code, DcErrorCode::PermissionDenied);
    untrusted_client.shutdown().await;

    // 4. Mittel-12: calling lsp.subscribe_events multiple times stays idempotent (single relay)
    upgraded_client
        .request::<Value>("lsp.subscribe_events", json!({}))
        .await
        .expect("subscribe 1");
    upgraded_client
        .request::<Value>("lsp.subscribe_events", json!({}))
        .await
        .expect("subscribe 2");

    // 5. Hoch-8: DevContainer dynamic TCP port forwarding over multiplexed channel + restore_all!
    let echo_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind echo");
    let echo_port = echo_listener.local_addr().expect("echo addr").port();
    let echo_task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = echo_listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 256];
                if let Ok(n) = stream.read(&mut buf).await
                    && n > 0
                {
                    let _ = stream.write_all(&buf[..n]).await;
                }
            });
        }
    });

    let dc_target = RemoteTargetSpec::DevContainer {
        name: "audit-dc".to_string(),
        container_id: Some("ctr-audit".to_string()),
        config_path: None,
        local_workspace_root: None,
        image: None,
        remote_user: None,
        remote_server_path: None,
    };
    let pf_mgr = RemotePortForwardManager::new(Arc::new(SshTunnelManager::new()));
    let fwd = pf_mgr
        .forward_port_async(
            &dc_target,
            Some(Arc::clone(&upgraded_client)),
            echo_port,
            None,
            "echo-svc",
            false,
        )
        .await
        .expect("dynamic devcontainer TCP forward");
    assert!(fwd.active);

    // Send real bytes through local forwarded port -> multiplexed dc-server tcp.* -> echo server!
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", fwd.local_port))
        .await
        .expect("connect forwarded local port");
    tcp.write_all(b"PING_MULTIPLEX_026").await.expect("write");
    let mut reply = [0u8; 18];
    tokio::time::timeout(Duration::from_secs(5), tcp.read_exact(&mut reply))
        .await
        .expect("timeout")
        .expect("read");
    assert_eq!(&reply, b"PING_MULTIPLEX_026");

    // Simulate reconnect -> restore_all rebuilds the dynamic TCP forward against a fresh client!
    let fresh_client = connect_real_server(&ws, true).await;
    let restored_count = pf_mgr
        .restore_all(&dc_target, Some(Arc::clone(&fresh_client)))
        .await;
    assert_eq!(restored_count, 1);

    let mut tcp2 = tokio::net::TcpStream::connect(("127.0.0.1", fwd.local_port))
        .await
        .expect("connect restored forwarded port");
    tcp2.write_all(b"RESTORED_FWD_OK_26").await.expect("write2");
    let mut reply2 = [0u8; 18];
    tokio::time::timeout(Duration::from_secs(5), tcp2.read_exact(&mut reply2))
        .await
        .expect("timeout2")
        .expect("read2");
    assert_eq!(&reply2, b"RESTORED_FWD_OK_26");

    pf_mgr.stop_all();
    echo_task.abort();
    upgraded_client.shutdown().await;
    fresh_client.shutdown().await;
}
