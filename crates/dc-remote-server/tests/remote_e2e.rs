//! Full end-to-end integration tests against the REAL compiled `dc-server` binary over stdio.
//!
//! These tests run unconditionally in `pnpm rust:test` on every OS (macOS, Linux, Windows)
//! and verify every remote workspace capability required by Prompt 026:
//! - Handshake, version-conflict detection & upgrade resolution
//! - File open / Rope edit / viewport frames / save + traversal & symlink confinement
//! - Workspace search with streamed hits
//! - Real PTY shell spawn / I/O / streamed chunks / close
//! - Real Git status / stage / commit / log-graph
//! - Real LSP server spawned on `dc-server` publishing diagnostics
//! - Built-in AI Agent remote tools (`.dcaiignore`, secret redaction, 0 API keys sent)
//! - Remote ACP v1 agent spawned on `dc-server` with events tunneled over the single channel
//! - Transport drop & reconnect WITHOUT losing unsaved dirty buffers
//! - Workspace Trust enforcement across write/exec/git/lsp/test/agent/acp RPCs

use dc_acp::{AcpAgentDescriptor, AcpAgentSource};
use dc_core::DcErrorCode;
use dc_remote::{
    DirtyBufferJournal, REMOTE_SERVER_VERSION, RemoteClientOptions, RemoteDirtyBufferSnapshot,
    RemoteWorkspaceClient, is_version_mismatch_error,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn dc_server_bin() -> String {
    env!("CARGO_BIN_EXE_dc-server").to_string()
}

fn spawn_argv(
    workspace: &Path,
    config_dir: &Path,
    trusted: bool,
    override_version: Option<&str>,
) -> Vec<String> {
    let mut argv = vec![
        dc_server_bin(),
        "--stdio".to_string(),
        "--workspace".to_string(),
        workspace.to_string_lossy().into_owned(),
        "--config-dir".to_string(),
        config_dir.to_string_lossy().into_owned(),
        "--trusted".to_string(),
        if trusted { "true" } else { "false" }.to_string(),
    ];
    if let Some(ver) = override_version {
        argv.push("--override-version".to_string());
        argv.push(ver.to_string());
    }
    argv
}

async fn connect_local_server(
    workspace: &Path,
    config_dir: &Path,
    trusted: bool,
) -> Arc<RemoteWorkspaceClient> {
    let argv = spawn_argv(workspace, config_dir, trusted, None);
    let opts = RemoteClientOptions {
        workspace_root: workspace.to_string_lossy().into_owned(),
        workspace_trusted: trusted,
        heartbeat_interval: Duration::from_secs(30),
        ..RemoteClientOptions::default()
    };
    RemoteWorkspaceClient::spawn_and_connect(&argv, opts)
        .await
        .expect("spawn and connect dc-server")
}

#[tokio::test]
async fn e2e_file_open_edit_save_search_and_confinement() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let outside = TempDir::new().expect("outside");

    let hello = ws.path().join("src").join("hello.ts");
    std::fs::create_dir_all(hello.parent().expect("parent")).expect("mkdir");
    std::fs::write(&hello, "export const greeting = 'initial';\n").expect("write hello");
    let outside_secret = outside.path().join("secret.txt");
    std::fs::write(&outside_secret, "OUTSIDE_SECRET").expect("write outside");

    #[cfg(unix)]
    {
        let escape_link = ws.path().join("escape_link.txt");
        std::os::unix::fs::symlink(&outside_secret, &escape_link).expect("symlink");
    }

    let client = connect_local_server(ws.path(), cfg.path(), true).await;
    assert_eq!(client.ready_info().server_version, REMOTE_SERVER_VERSION);

    // 1. Open file via Rope editor engine on dc-server
    let summary: Value = client
        .request("editor.open_file", json!({ "path": "src/hello.ts" }))
        .await
        .expect("open_file");
    let buf_id = summary["id"].as_str().expect("buffer id").to_string();
    assert_eq!(summary["dirty"], json!(false));

    // 2. Fetch viewport frame & apply edit + undo/redo
    let frame: Value = client
        .request(
            "editor.get_frame",
            json!({ "bufferId": buf_id, "window": { "firstLine": 1, "visibleRows": 10 } }),
        )
        .await
        .expect("get_frame");
    assert!(
        frame["lines"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("greeting")
    );

    let edited_frame: Value = client
        .request(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": { "kind": "insertText", "text": "// Remote edit\n" }
            }),
        )
        .await
        .expect("apply_edit");
    assert_eq!(edited_frame["dirty"], json!(true));

    // 3. Save atomically to remote disk
    let saved: Value = client
        .request("editor.save_file", json!({ "bufferId": buf_id }))
        .await
        .expect("save_file");
    assert_eq!(saved["dirty"], json!(false));

    let disk_after = std::fs::read_to_string(&hello).expect("read back");
    assert!(disk_after.starts_with("// Remote edit\nexport const greeting"));

    // 4. Workspace search streams hits and returns totalHits
    let mut events_rx = client.subscribe_events();
    let search_res: Value = client
        .request(
            "search.workspace",
            json!({
                "searchId": "s1",
                "options": { "query": "Remote edit" }
            }),
        )
        .await
        .expect("search.workspace");
    assert!(search_res["totalHits"].as_u64().unwrap_or(0) >= 1);

    let mut saw_search_event = false;
    while let Ok(ev) = events_rx.try_recv() {
        if ev.stream == "search" && ev.session_id == "s1" {
            saw_search_event = true;
            break;
        }
    }
    assert!(saw_search_event, "expected streamed remote search event");

    // 5. Traversal & symlink confinement checks MUST reject escapes
    let trav_err = client
        .request::<Value>("fs.read_text_file", json!({ "path": "../outside.txt" }))
        .await
        .expect_err("traversal must fail");
    assert!(
        matches!(
            trav_err.code,
            DcErrorCode::PermissionDenied | DcErrorCode::InvalidPath
        ),
        "unexpected error: {trav_err:?}"
    );

    #[cfg(unix)]
    {
        let sym_err = client
            .request::<Value>("fs.read_text_file", json!({ "path": "escape_link.txt" }))
            .await
            .expect_err("symlink escape must fail");
        assert!(
            matches!(
                sym_err.code,
                DcErrorCode::PermissionDenied | DcErrorCode::InvalidPath
            ),
            "unexpected symlink escape error: {sym_err:?}"
        );
    }

    client.shutdown().await;
}

#[tokio::test]
async fn e2e_terminal_pty_and_git_commit_on_remote_server() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");

    // Initialize a real Git repo in the remote workspace
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(ws.path())
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "remote-e2e@example.com"]);
    run_git(&["config", "user.name", "Remote E2E"]);
    std::fs::write(ws.path().join("README.md"), "# Remote Repo\n").expect("write readme");
    run_git(&["add", "README.md"]);
    run_git(&["commit", "-m", "initial commit"]);

    let client = connect_local_server(ws.path(), cfg.path(), true).await;

    // 1. Real PTY spawn -> command -> streamed output -> close
    let mut events_rx = client.subscribe_events();
    let shell_info: Value = client
        .request(
            "shell.spawn",
            json!({
                "cols": 80,
                "rows": 24,
                "cwd": ws.path().to_string_lossy()
            }),
        )
        .await
        .expect("shell.spawn");
    let sid = shell_info["sessionId"]
        .as_str()
        .or_else(|| shell_info["id"].as_str())
        .expect("shell session id")
        .to_string();

    client
        .request::<Value>(
            "shell.write",
            json!({ "sessionId": sid, "data": "echo DC_REMOTE_PTY_VERIFIED\n" }),
        )
        .await
        .expect("shell.write");

    let mut collected = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(400), events_rx.recv()).await
            && ev.stream == "shell"
            && ev.session_id == sid
            && let Some(data) = ev.payload.get("raw").and_then(Value::as_str)
        {
            collected.push_str(data);
            if collected.contains("DC_REMOTE_PTY_VERIFIED") {
                break;
            }
        }
    }
    assert!(
        collected.contains("DC_REMOTE_PTY_VERIFIED"),
        "expected PTY marker in remote shell output, got: {collected:?}"
    );
    let _ = client
        .request::<Value>("shell.close", json!({ "sessionId": sid }))
        .await;

    // 2. Real Git write -> status -> stage -> commit -> log_graph
    client
        .request::<Value>(
            "fs.write_text_file",
            json!({ "path": "feature.txt", "content": "remote git commit test\n" }),
        )
        .await
        .expect("write feature.txt");

    let status_before: Value = client
        .request("git.status", json!({}))
        .await
        .expect("git.status");
    assert!(
        !status_before["files"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .is_empty()
    );

    client
        .request::<Value>("git.stage", json!({ "paths": ["feature.txt"] }))
        .await
        .expect("git.stage");

    let hash: String = client
        .request(
            "git.commit",
            json!({ "message": "feat: remote commit via dc-server" }),
        )
        .await
        .expect("git.commit");
    assert!(!hash.trim().is_empty());

    let log_rows: Vec<Value> = client
        .request("git.log_graph", json!({ "filter": { "limit": 10 } }))
        .await
        .expect("git.log_graph");
    assert!(
        log_rows.iter().any(|row| {
            row["commit"]["subject"]
                .as_str()
                .unwrap_or("")
                .contains("remote commit via dc-server")
        }),
        "expected new commit in git.log_graph: {log_rows:?}"
    );

    client.shutdown().await;
}

#[tokio::test]
async fn e2e_lsp_diagnostics_stream_and_query_on_remote_server() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let target_file = ws.path().join("diag.ts");
    std::fs::write(&target_file, "const REMOTE_DIAG_TRIGGER = 42;\n").expect("write diag.ts");

    // Portable minimal LSP 3.17 stdio responder running on Node (available in every workspace & CI)
    let lsp_script = cfg.path().join("mini-lsp.mjs");
    std::fs::write(
        &lsp_script,
        r#"
let buf = Buffer.alloc(0);
function send(msg) {
  const body = Buffer.from(JSON.stringify(msg), 'utf8');
  process.stdout.write(`Content-Length: ${body.length}\r\n\r\n`);
  process.stdout.write(body);
}
process.stdin.on('data', (chunk) => {
  buf = Buffer.concat([buf, chunk]);
  while (true) {
    const sep = buf.indexOf('\r\n\r\n');
    if (sep < 0) break;
    const header = buf.slice(0, sep).toString('utf8');
    const m = /Content-Length:\s*(\d+)/i.exec(header);
    if (!m) break;
    const len = parseInt(m[1], 10);
    if (buf.length < sep + 4 + len) break;
    const msg = JSON.parse(buf.slice(sep + 4, sep + 4 + len).toString('utf8'));
    buf = buf.slice(sep + 4 + len);
    if (msg.method === 'initialize') {
      send({ jsonrpc: '2.0', id: msg.id, result: { capabilities: { textDocumentSync: 1 } } });
    } else if (msg.method === 'textDocument/didOpen') {
      const uri = msg.params.textDocument.uri;
      const text = msg.params.textDocument.text || '';
      if (text.includes('REMOTE_DIAG_TRIGGER')) {
        send({
          jsonrpc: '2.0',
          method: 'textDocument/publishDiagnostics',
          params: {
            uri,
            diagnostics: [{
              range: { start: { line: 0, character: 6 }, end: { line: 0, character: 25 } },
              severity: 2,
              source: 'remote-mini-lsp',
              code: 'RM001',
              message: 'Remote LSP diagnostic verified'
            }]
          }
        });
      }
    } else if (msg.method === 'shutdown') {
      send({ jsonrpc: '2.0', id: msg.id, result: null });
    } else if (msg.method === 'exit') {
      process.exit(0);
    }
  }
});
"#,
    )
    .expect("write mini-lsp.mjs");

    let client = connect_local_server(ws.path(), cfg.path(), true).await;
    let mut events_rx = client.subscribe_events();

    let status: Value = client
        .request(
            "lsp.start_custom_server",
            json!({
                "id": "remote-mini-lsp",
                "name": "Remote Mini LSP",
                "command": "node",
                "args": [lsp_script.to_string_lossy()],
                "languages": ["typescript"],
                "fileExtensions": ["ts"],
                "enabled": true
            }),
        )
        .await
        .expect("start custom LSP on remote server");
    assert_eq!(status["state"], json!("ready"));

    // Opening the file via editor triggers didOpen on the remote LSP server
    client
        .request::<Value>("editor.open_file", json!({ "path": "diag.ts" }))
        .await
        .expect("open diag.ts");

    // Wait for remote publishDiagnostics event
    let mut saw_diag_event = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(400), events_rx.recv()).await
            && ev.stream == "lsp"
            && ev
                .payload
                .to_string()
                .contains("Remote LSP diagnostic verified")
        {
            saw_diag_event = true;
            break;
        }
    }
    assert!(
        saw_diag_event,
        "expected streamed remote LSP diagnostic event"
    );

    let diags: Vec<Value> = client
        .request("lsp.diagnostics", json!({ "path": "diag.ts" }))
        .await
        .expect("lsp.diagnostics");
    assert!(
        diags
            .iter()
            .any(|d| d["message"] == json!("Remote LSP diagnostic verified")),
        "expected diagnostic from remote LSP cache: {diags:?}"
    );

    client.shutdown().await;
}

fn ensure_fake_acp_agent_bin() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "dc-fake-acp-agent.exe"
    } else {
        "dc-fake-acp-agent"
    };
    let candidate = Path::new(env!("CARGO_BIN_EXE_dc-server")).with_file_name(exe_name);
    if candidate.is_file() {
        return candidate;
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");
    let status = Command::new("cargo")
        .args(["build", "-p", "dc-acp", "--bin", "dc-fake-acp-agent"])
        .current_dir(workspace_root)
        .status()
        .expect("build dc-fake-acp-agent");
    assert!(status.success(), "building dc-fake-acp-agent failed");
    assert!(
        candidate.is_file(),
        "expected fake ACP agent binary at {}",
        candidate.display()
    );
    candidate
}

#[tokio::test]
async fn e2e_agent_tools_and_remote_acp_agent_tunnel() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    std::fs::write(ws.path().join(".dcaiignore"), "ignored.env\n").expect("dcaiignore");
    std::fs::write(ws.path().join("ignored.env"), "SECRET=DO_NOT_LEAK\n").expect("ignored.env");
    std::fs::write(
        ws.path().join("app.ts"),
        "export const token = 'sk-1234567890abcdef1234567890abcdef';\nexport const val = 1;\n",
    )
    .expect("app.ts");

    let client = connect_local_server(ws.path(), cfg.path(), true).await;

    // 1. Built-in agent read_file redacts secrets and never sees LLM keys
    let read_res: Value = client
        .request(
            "agent_tool.execute",
            json!({ "toolName": "read_file", "arguments": { "path": "app.ts" } }),
        )
        .await
        .expect("agent read_file");
    assert_eq!(read_res["ok"], json!(true));
    let out = read_res["output"].as_str().unwrap_or("");
    assert!(
        !out.contains("sk-1234567890abcdef1234567890abcdef"),
        "secret must be redacted: {out}"
    );
    assert!(read_res["redactions"].as_u64().unwrap_or(0) >= 1);

    // 2. .dcaiignore is enforced on remote server
    let ignored_res: Value = client
        .request(
            "agent_tool.execute",
            json!({ "toolName": "read_file", "arguments": { "path": "ignored.env" } }),
        )
        .await
        .expect("agent read_file ignored");
    assert_eq!(ignored_res["ok"], json!(false));

    // 3. edit_file prepares staged patch with unified diff preview
    let edit_res: Value = client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "edit_file",
                "arguments": {
                    "file_path": "app.ts",
                    "old_string": "export const val = 1;",
                    "new_string": "export const val = 2;"
                }
            }),
        )
        .await
        .expect("agent edit_file");
    assert_eq!(edit_res["ok"], json!(true));
    assert!(
        edit_res["diffPreview"]
            .as_str()
            .unwrap_or("")
            .contains("+export const val = 2;")
    );

    // 4. Remote ACP agent (`dc-fake-acp-agent`) spawned on `dc-server` & events tunneled back
    let fake_acp_bin = ensure_fake_acp_agent_bin();
    let desc = AcpAgentDescriptor {
        id: "remote-fake-acp".to_string(),
        name: "Remote Fake ACP".to_string(),
        description: "Deterministic ACP agent running on dc-server".to_string(),
        version: Some("1.0.0".to_string()),
        source: AcpAgentSource::ProjectConfig,
        command: fake_acp_bin.to_string_lossy().into_owned(),
        args: Vec::new(),
        env: BTreeMap::new(),
        installed: true,
        available: true,
        resolved_binary: Some(fake_acp_bin.to_string_lossy().into_owned()),
        install_hint: String::new(),
        homepage: None,
        requires_runtime: None,
        runtime_available: true,
        requires_workspace_trust: true,
    };

    let mut events_rx = client.subscribe_events();
    let session_info: Value = client
        .request(
            "acp.start_session",
            json!({ "sessionId": "rem-acp-1", "agent": desc }),
        )
        .await
        .expect("acp.start_session");
    assert_eq!(session_info["sessionId"], json!("rem-acp-1"));

    let prompt_res: Value = client
        .request(
            "acp.send_prompt",
            json!({
                "sessionId": "rem-acp-1",
                "prompt": "Explain app.ts",
                "attachments": []
            }),
        )
        .await
        .expect("acp.send_prompt");
    assert!(
        prompt_res.get("stopReason").is_some(),
        "expected ACP stopReason: {prompt_res:?}"
    );

    let mut saw_acp_chunk = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(200), events_rx.recv()).await {
            Ok(Ok(ev)) if ev.stream == "acp" && ev.session_id == "rem-acp-1" => {
                saw_acp_chunk = true;
                break;
            }
            _ => {
                if saw_acp_chunk {
                    break;
                }
            }
        }
    }
    assert!(
        saw_acp_chunk,
        "expected tunneled ACP events from remote server"
    );

    client
        .request::<Value>("acp.stop_session", json!({ "sessionId": "rem-acp-1" }))
        .await
        .expect("acp.stop_session");
    client.shutdown().await;
}

#[tokio::test]
async fn e2e_disconnect_reconnect_preserves_unsaved_buffers() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let file_path = ws.path().join("notes.md");
    std::fs::write(&file_path, "# Original\n").expect("write notes.md");

    let client1 = connect_local_server(ws.path(), cfg.path(), true).await;
    let opened: Value = client1
        .request("editor.open_file", json!({ "path": "notes.md" }))
        .await
        .expect("open");
    let buf_id = opened["id"].as_str().expect("id").to_string();

    // Edit WITHOUT saving
    client1
        .request::<Value>(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": { "kind": "insertText", "text": "UNSAVED_CRITICAL_CHANGE\n" }
            }),
        )
        .await
        .expect("edit");
    let dirty_text: String = client1
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");
    assert!(dirty_text.starts_with("UNSAVED_CRITICAL_CHANGE\n# Original"));

    // Record dirty state in local journal (as Tauri BackendConnectionManager does on every edit)
    let journal = DirtyBufferJournal::new();
    journal.upsert(RemoteDirtyBufferSnapshot {
        buffer_id: buf_id.clone(),
        path: Some("notes.md".to_string()),
        language: "markdown".to_string(),
        content: dirty_text.clone(),
        caret_line: 2,
        caret_col: 1,
        revision: 1,
    });

    // Simulate abrupt network / transport disconnect
    let mut events_rx = client1.subscribe_events();
    client1.force_kill_transport();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    let mut saw_disconnect = false;
    while tokio::time::Instant::now() < deadline {
        if !client1.is_connected() {
            saw_disconnect = true;
            break;
        }
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(150), events_rx.recv()).await
            && ev.stream == "lifecycle"
            && ev.session_id == "disconnected"
        {
            saw_disconnect = true;
            break;
        }
    }
    assert!(
        saw_disconnect,
        "expected disconnect detection after transport drop"
    );

    // Disk must STILL have original untouched text before reconnect + save
    assert_eq!(
        std::fs::read_to_string(&file_path).expect("read"),
        "# Original\n"
    );

    // Reconnect a brand new dc-server process & rehydrate dirty buffers!
    let client2 = connect_local_server(ws.path(), cfg.path(), true).await;
    let restored_count = client2
        .rehydrate_dirty_buffers(&journal.snapshot_all())
        .await
        .expect("rehydrate dirty buffers");
    assert_eq!(restored_count, 1);

    let after_text: String = client2
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text after reconnect");
    assert_eq!(after_text, dirty_text);

    let buffers: Vec<Value> = client2
        .request("editor.list_buffers", json!({}))
        .await
        .expect("list_buffers");
    assert_eq!(buffers[0]["dirty"], json!(true));

    // Save the rehydrated buffer and verify exact bytes on disk!
    client2
        .request::<Value>("editor.save_file", json!({ "bufferId": buf_id }))
        .await
        .expect("save after reconnect");
    assert_eq!(
        std::fs::read_to_string(&file_path).expect("read after save"),
        dirty_text
    );

    client2.shutdown().await;
}

#[tokio::test]
async fn e2e_version_conflict_detection_and_upgrade_resolution() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");

    // 1. Outdated server reports version 0.0.1 -> client detects version mismatch!
    let outdated_argv = spawn_argv(ws.path(), cfg.path(), true, Some("0.0.1"));
    let opts = RemoteClientOptions {
        workspace_root: ws.path().to_string_lossy().into_owned(),
        workspace_trusted: true,
        strict_version_match: true,
        ..RemoteClientOptions::default()
    };
    let err = match RemoteWorkspaceClient::spawn_and_connect(&outdated_argv, opts.clone()).await {
        Ok(_) => panic!("version mismatch must fail strict handshake"),
        Err(e) => e,
    };
    assert!(
        is_version_mismatch_error(&err),
        "expected version mismatch error, got: {err:?}"
    );

    // 2. Upgraded server reports current REMOTE_SERVER_VERSION -> connects cleanly!
    let upgraded_argv = spawn_argv(ws.path(), cfg.path(), true, None);
    let client = RemoteWorkspaceClient::spawn_and_connect(&upgraded_argv, opts)
        .await
        .expect("upgraded server must connect");
    assert_eq!(client.ready_info().server_version, REMOTE_SERVER_VERSION);
    client.shutdown().await;
}

#[tokio::test]
async fn e2e_git_stage_directory_and_rollback_paths_on_remote_server() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(ws.path())
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "remote-e2e@example.com"]);
    run_git(&["config", "user.name", "Remote E2E"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    // Git for Windows defaults to `core.autocrlf=true`, which rewrites LF to CRLF on checkout.
    run_git(&["config", "core.autocrlf", "false"]);
    std::fs::write(ws.path().join("tracked.txt"), "v1\n").expect("write tracked");
    run_git(&["add", "tracked.txt"]);
    run_git(&["commit", "-m", "initial"]);
    std::fs::create_dir_all(ws.path().join("site/css")).expect("mkdir site");
    std::fs::write(ws.path().join("site/index.html"), "<html></html>\n").expect("write index");
    std::fs::write(ws.path().join("site/css/app.css"), "body {}\n").expect("write css");

    let client = connect_local_server(ws.path(), cfg.path(), true).await;

    // A directory pathspec stages every file below it and reports how many.
    let staged: Value = client
        .request("git.stage", json!({ "paths": ["site"] }))
        .await
        .expect("git.stage directory");
    assert_eq!(staged["count"], json!(2));
    let porcelain = run_git(&["status", "--porcelain"]);
    assert!(porcelain.contains("A  site/index.html"), "{porcelain}");
    assert!(porcelain.contains("A  site/css/app.css"), "{porcelain}");

    client
        .request::<Value>("git.unstage", json!({ "paths": ["site"] }))
        .await
        .expect("git.unstage directory");
    let porcelain = run_git(&["status", "--porcelain", "-uall"]);
    assert!(porcelain.contains("?? site/index.html"), "{porcelain}");

    // Rollback restores tracked content and leaves untracked files alone unless asked.
    std::fs::write(ws.path().join("tracked.txt"), "dirty\n").expect("dirty tracked");
    let result: Value = client
        .request(
            "git.rollback_paths",
            json!({ "paths": ["."], "deleteUntracked": false }),
        )
        .await
        .expect("git.rollback_paths");
    assert_eq!(result["revertedFiles"], json!(["tracked.txt"]));
    assert_eq!(result["deletedUntracked"], json!([]));
    assert_eq!(
        std::fs::read_to_string(ws.path().join("tracked.txt")).expect("read tracked"),
        "v1\n"
    );
    assert!(ws.path().join("site/index.html").exists());

    let err = client
        .request::<Value>(
            "git.rollback_paths",
            json!({ "paths": ["../outside"], "deleteUntracked": true }),
        )
        .await
        .expect_err("traversal must be rejected remotely");
    assert_eq!(err.code, DcErrorCode::InvalidPath);

    client.shutdown().await;
}

#[tokio::test]
async fn e2e_git_read_file_at_revision_and_diff_path_against_rev_on_remote_server() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(ws.path())
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "remote-e2e@example.com"]);
    run_git(&["config", "user.name", "Remote E2E"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "core.autocrlf", "false"]);
    std::fs::create_dir_all(ws.path().join("site")).expect("mkdir site");
    std::fs::write(ws.path().join("site/index.html"), "<h1>main</h1>\n").expect("write index");
    std::fs::write(ws.path().join("README.md"), "readme\n").expect("write readme");
    run_git(&["add", "-A"]);
    run_git(&["commit", "-m", "initial"]);
    run_git(&["checkout", "-q", "-b", "feature"]);
    std::fs::write(ws.path().join("site/index.html"), "<h1>feature</h1>\n").expect("feature index");
    run_git(&["commit", "-am", "feature work"]);
    run_git(&["checkout", "-q", "main"]);
    let head_short = run_git(&["rev-parse", "--short", "HEAD"]);
    std::fs::write(ws.path().join("site/index.html"), "<h1>dirty</h1>\n").expect("dirty index");
    std::fs::write(ws.path().join("site/notes.txt"), "untracked\n").expect("untracked");
    std::fs::write(ws.path().join("README.md"), "readme changed\n").expect("dirty readme");

    let client = connect_local_server(ws.path(), cfg.path(), true).await;

    // HEAD content is returned without touching the dirty working copy.
    let head: Value = client
        .request(
            "git.read_file_at_revision",
            json!({ "revision": "HEAD", "filePath": "site/index.html" }),
        )
        .await
        .expect("git.read_file_at_revision");
    assert_eq!(head["content"], json!("<h1>main</h1>\n"));
    assert_eq!(head["isBinary"], json!(false));
    assert_eq!(head["resolvedShortHash"], json!(head_short.trim()));
    assert_eq!(
        std::fs::read_to_string(ws.path().join("site/index.html")).expect("read dirty"),
        "<h1>dirty</h1>\n"
    );

    let missing = client
        .request::<Value>(
            "git.read_file_at_revision",
            json!({ "revision": "HEAD", "filePath": "site/notes.txt" }),
        )
        .await
        .expect_err("untracked file is not part of HEAD");
    assert_eq!(missing.code, DcErrorCode::NotFound);

    // The folder diff against a branch stays inside the folder; untracked files are opt-in.
    let tracked: Value = client
        .request(
            "git.diff_path_against_rev",
            json!({ "rev": "feature", "path": "site" }),
        )
        .await
        .expect("git.diff_path_against_rev tracked");
    let tracked = tracked.as_array().expect("array");
    assert_eq!(tracked.len(), 1);
    assert_eq!(tracked[0]["path"], json!("site/index.html"));
    assert_eq!(tracked[0]["status"], json!("modified"));

    let with_untracked: Value = client
        .request(
            "git.diff_path_against_rev",
            json!({ "rev": "feature", "path": "site", "includeUntracked": true }),
        )
        .await
        .expect("git.diff_path_against_rev with untracked");
    let paths: Vec<&str> = with_untracked
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    assert_eq!(paths, vec!["site/index.html", "site/notes.txt"]);

    // Comparing a file with a branch reads both sides; an unknown revision is an error instead
    // of an empty left side.
    let pair: Value = client
        .request(
            "git.file_diff_pair",
            json!({ "filePath": "site/index.html", "commitHash": "feature", "compareWithLocal": true }),
        )
        .await
        .expect("git.file_diff_pair compare with local");
    assert_eq!(pair["leftContent"], json!("<h1>feature</h1>\n"));
    assert_eq!(pair["rightContent"], json!("<h1>dirty</h1>\n"));
    let unknown = client
        .request::<Value>(
            "git.file_diff_pair",
            json!({ "filePath": "site/index.html", "commitHash": "no-such-branch", "compareWithLocal": true }),
        )
        .await
        .expect_err("unknown revision must be reported remotely");
    assert_eq!(unknown.code, DcErrorCode::NotFound);

    let option = client
        .request::<Value>(
            "git.diff_path_against_rev",
            json!({ "rev": "--output=/tmp/pwned", "path": "site" }),
        )
        .await
        .expect_err("options must be rejected remotely");
    assert_eq!(option.code, DcErrorCode::InvalidInput);

    client.shutdown().await;
}

#[tokio::test]
async fn e2e_git_push_preview_context_summary_and_web_url_on_remote_server() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let bare = TempDir::new().expect("bare");
    let git_at = |dir: &std::path::Path, args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git_at(bare.path(), &["init", "-q", "--bare"]);
    let root = ws.path();
    git_at(root, &["init", "-q", "-b", "main"]);
    git_at(root, &["config", "user.email", "remote-e2e@example.com"]);
    git_at(root, &["config", "user.name", "Remote E2E"]);
    git_at(root, &["config", "commit.gpgsign", "false"]);
    git_at(root, &["config", "core.autocrlf", "false"]);
    std::fs::write(root.join("a.txt"), "a\n").expect("write");
    git_at(root, &["add", "-A"]);
    git_at(root, &["commit", "-q", "-m", "initial"]);
    git_at(
        root,
        &[
            "remote",
            "add",
            "origin",
            bare.path().to_str().expect("utf8"),
        ],
    );
    git_at(root, &["push", "-q", "-u", "origin", "main"]);
    git_at(
        root,
        &["remote", "add", "lab", "git@gitlab.com:org/sub/repo.git"],
    );
    std::fs::write(root.join("b.txt"), "b\n").expect("write");
    git_at(root, &["add", "-A"]);
    git_at(root, &["commit", "-q", "-m", "feat: outgoing"]);
    let head = git_at(root, &["rev-parse", "HEAD"]);

    let client = connect_local_server(root, cfg.path(), true).await;
    let preview: Value = client
        .request("git.push_preview", json!({}))
        .await
        .expect("git.push_preview");
    assert_eq!(preview["remote"], json!("origin"));
    assert_eq!(preview["hasUpstream"], json!(true));
    assert_eq!(preview["commits"][0]["subject"], json!("feat: outgoing"));
    assert_eq!(preview["commits"].as_array().map(Vec::len), Some(1));

    let summary: Value = client
        .request("git.repo_context_summary", json!({}))
        .await
        .expect("git.repo_context_summary");
    assert_eq!(summary["isGitRepo"], json!(true));
    assert_eq!(summary["remoteCount"], json!(2));
    assert_eq!(summary["stashCount"], json!(0));

    let link: Value = client
        .request(
            "git.build_remote_web_url",
            json!({ "relPath": "b.txt", "isDir": false, "startLine": 1, "preferCommitSha": true }),
        )
        .await
        .expect("git.build_remote_web_url");
    assert_eq!(
        link["url"],
        json!(format!(
            "https://gitlab.com/org/sub/repo/-/blob/{head}/b.txt#L1"
        ))
    );
    assert_eq!(link["provider"], json!("gitLab"));

    client.shutdown().await;
}

#[tokio::test]
async fn e2e_untrusted_workspace_blocks_write_exec_git_lsp_test_agent_acp() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    std::fs::write(ws.path().join("readonly.txt"), "safe read\n").expect("write");

    let client = connect_local_server(ws.path(), cfg.path(), false).await;

    // Read-only operations MUST succeed in Restricted Mode
    let content: String = client
        .request("fs.read_text_file", json!({ "path": "readonly.txt" }))
        .await
        .expect("read in restricted mode");
    assert_eq!(content, "safe read\n");

    let opened: Value = client
        .request("editor.open_file", json!({ "path": "readonly.txt" }))
        .await
        .expect("open in restricted mode");
    let buf_id = opened["id"].as_str().expect("id").to_string();

    // All mutating / exec / git / lsp / test / agent-exec / acp RPCs MUST be denied!
    let denied_calls: Vec<(&str, Value)> = vec![
        (
            "fs.write_text_file",
            json!({ "path": "pwn.txt", "content": "x" }),
        ),
        ("editor.save_file", json!({ "bufferId": buf_id })),
        ("shell.spawn", json!({ "cols": 80, "rows": 24 })),
        ("git.commit", json!({ "message": "blocked" })),
        (
            "git.rollback_paths",
            json!({ "paths": ["readonly.txt"], "deleteUntracked": true }),
        ),
        (
            "git.read_file_at_revision",
            json!({ "revision": "HEAD", "filePath": "readonly.txt" }),
        ),
        (
            "git.diff_path_against_rev",
            json!({ "rev": "HEAD", "includeUntracked": true }),
        ),
        ("git.push_preview", json!({})),
        ("git.repo_context_summary", json!({})),
        ("git.abort_operation", json!({})),
        (
            "git.build_remote_web_url",
            json!({ "relPath": "readonly.txt", "isDir": false }),
        ),
        ("lsp.start_server", json!({ "kind": "typescript" })),
        (
            "test.run",
            json!({ "runId": "r1", "workspaceRoot": ws.path().to_string_lossy() }),
        ),
        (
            "agent_tool.execute",
            json!({ "toolName": "run_command", "arguments": { "command": "echo hi" } }),
        ),
        (
            "acp.start_session",
            json!({ "sessionId": "blocked-acp", "agentId": "claude-code" }),
        ),
    ];

    for (method, params) in denied_calls {
        let err = client
            .request::<Value>(method, params)
            .await
            .expect_err(&format!("expected untrusted {method} to be denied"));
        assert_eq!(
            err.code,
            DcErrorCode::PermissionDenied,
            "expected PermissionDenied for untrusted {method}, got: {err:?}"
        );
    }

    // Elevating trust allows mutating writes cleanly
    client
        .request::<Value>("sys.set_trust", json!({ "trusted": true }))
        .await
        .expect("set_trust true");
    client
        .request::<Value>(
            "fs.write_text_file",
            json!({ "path": "trusted_ok.txt", "content": "now allowed\n" }),
        )
        .await
        .expect("write after trusting");
    assert_eq!(
        std::fs::read_to_string(ws.path().join("trusted_ok.txt")).expect("read"),
        "now allowed\n"
    );

    client.shutdown().await;
}
