use dc_lsp::client::{LspClient, LspOrchestrator, path_to_file_uri};
use dc_lsp::custom::{
    CustomLspServerSpec, PROJECT_CUSTOM_LSP_REL_PATH, approve_project_lsp_server,
    compute_custom_server_spec_hash,
};
use dc_lsp::discovery::find_executable_in_path;
use dc_lsp::protocol::{
    LspPosition, LspServerKind, LspServerState, encode_rpc_message, read_rpc_message,
};
use dc_lsp::registry::find_registry_entry;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tempfile::TempDir;
use tokio::io::{AsyncWriteExt, BufReader};

const FAKE_NODE_LSP_SCRIPT: &str = r#"
const fs = require('node:fs');
const capturePath = process.argv[2];
let buf = Buffer.alloc(0);

function send(msg) {
  const body = Buffer.from(JSON.stringify(msg), 'utf8');
  const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'utf8');
  process.stdout.write(Buffer.concat([header, body]));
}

process.stdin.on('data', (chunk) => {
  buf = Buffer.concat([buf, chunk]);
  while (true) {
    const idx = buf.indexOf('\r\n\r\n');
    if (idx === -1) break;
    const headerStr = buf.slice(0, idx).toString('utf8');
    const m = /Content-Length:\s*(\d+)/i.exec(headerStr);
    if (!m) break;
    const len = parseInt(m[1], 10);
    const total = idx + 4 + len;
    if (buf.length < total) break;
    const raw = buf.slice(idx + 4, total).toString('utf8');
    buf = buf.slice(total);
    const msg = JSON.parse(raw);

    if (msg.method === 'initialize') {
      fs.writeFileSync(
        capturePath,
        JSON.stringify({
          initializationOptions: msg.params && msg.params.initializationOptions,
          rootUri: msg.params && msg.params.rootUri,
          envToken: process.env.DC_CUSTOM_ENV_TOKEN || null,
        }),
      );
      send({
        jsonrpc: '2.0',
        id: msg.id,
        result: {
          serverInfo: { name: 'custom-myext-lsp', version: '9.8.7' },
          capabilities: {
            positionEncoding: 'utf-8',
            textDocumentSync: 1,
            hoverProvider: true,
          },
        },
      });
    } else if (msg.method === 'textDocument/hover') {
      send({
        jsonrpc: '2.0',
        id: msg.id,
        result: {
          contents: { kind: 'markdown', value: 'Custom server hover OK' },
        },
      });
    } else if (msg.method === 'shutdown') {
      send({ jsonrpc: '2.0', id: msg.id, result: null });
    } else if (msg.method === 'exit') {
      process.exit(0);
    }
  }
});
"#;

#[tokio::test]
async fn project_custom_lsp_requires_trust_and_approval_then_starts_with_init_options_and_env() {
    let node_bin =
        find_executable_in_path("node").expect("node binary required for custom LSP test");
    let cfg_dir = TempDir::new().expect("cfg dir");
    let workspace = TempDir::new().expect("workspace");

    // Create subproject with marker `myproj.toml` and sample file `pkg/demo.myext`
    let subproj = workspace.path().join("pkg");
    std::fs::create_dir_all(&subproj).expect("mkdir subproj");
    std::fs::write(subproj.join("myproj.toml"), "name = 'demo'\n").expect("write marker");
    let sample_file = subproj.join("demo.myext");
    std::fs::write(&sample_file, "hello custom lsp\n").expect("write sample");

    let script_path = cfg_dir.path().join("fake-custom-lsp.js");
    std::fs::write(&script_path, FAKE_NODE_LSP_SCRIPT).expect("write script");
    let capture_path = cfg_dir.path().join("captured-init.json");

    let mut env = BTreeMap::new();
    env.insert(
        "DC_CUSTOM_ENV_TOKEN".to_owned(),
        "verified-env-42".to_owned(),
    );
    let spec = CustomLspServerSpec {
        id: "myext-lsp".to_owned(),
        name: "MyExt Custom LSP".to_owned(),
        command: node_bin.to_string_lossy().into_owned(),
        args: vec![
            script_path.to_string_lossy().into_owned(),
            capture_path.to_string_lossy().into_owned(),
        ],
        languages: vec!["myext".to_owned()],
        file_extensions: vec!["myext".to_owned()],
        root_markers: vec!["myproj.toml".to_owned()],
        initialization_options: json!({
            "staticcheck": true,
            "customFeature": { "depth": 7 }
        }),
        env,
        enabled: true,
    };
    let spec_hash = compute_custom_server_spec_hash(&spec);

    // Write `<workspace>/.dc/lsp.json`
    let project_cfg = workspace.path().join(PROJECT_CUSTOM_LSP_REL_PATH);
    std::fs::create_dir_all(project_cfg.parent().expect("parent")).expect("mkdir .dc");
    std::fs::write(
        &project_cfg,
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "servers": [spec],
        }))
        .expect("serialize .dc/lsp.json"),
    )
    .expect("write .dc/lsp.json");

    let orchestrator = LspOrchestrator::new();
    orchestrator.set_config_dir(cfg_dir.path().to_path_buf());
    orchestrator.update_workspace_folders(vec![workspace.path().to_path_buf()]);

    // 1. Restricted Mode: MUST NOT start project `.dc/lsp.json` server
    let restricted = orchestrator
        .ensure_servers_for_document(&sample_file, "myext", false)
        .await;
    assert!(
        restricted.is_empty(),
        "Restricted Mode must never start .dc/lsp.json server"
    );
    assert!(!capture_path.exists());

    // 2. Trusted workspace WITHOUT approval: MUST NOT start `.dc/lsp.json` server
    let unapproved = orchestrator
        .ensure_servers_for_document(&sample_file, "myext", true)
        .await;
    assert!(
        unapproved.is_empty(),
        "Unapproved .dc/lsp.json server must not start"
    );
    assert!(!capture_path.exists());

    // 3. Approve exact `spec_hash` and re-run `ensure_servers_for_document`
    let snap = approve_project_lsp_server(
        cfg_dir.path(),
        workspace.path(),
        "myext-lsp",
        &spec_hash,
        true,
        true,
        true,
    )
    .expect("approve project custom server");
    assert!(snap.project_servers[0].approved);

    let started = orchestrator
        .ensure_servers_for_document(&sample_file, "myext", true)
        .await;
    assert_eq!(
        started.len(),
        1,
        "expected 1 approved custom server to start"
    );
    let st = &started[0];
    assert_eq!(st.kind, LspServerKind::Custom);
    assert_eq!(st.server_id.as_deref(), Some("myext-lsp"));
    assert_eq!(st.state, LspServerState::Ready);
    assert_eq!(st.version.as_deref(), Some("9.8.7"));

    // Verify `statuses()` exposes the running custom server
    let statuses = orchestrator.statuses();
    assert!(statuses.iter().any(|s| {
        s.kind == LspServerKind::Custom
            && s.server_id.as_deref() == Some("myext-lsp")
            && s.state == LspServerState::Ready
    }));

    // Verify captured `initialize` request received `initializationOptions`, root marker dir, & env!
    let captured_raw = std::fs::read_to_string(&capture_path).expect("read captured init");
    let captured: Value = serde_json::from_str(&captured_raw).expect("parse captured init");
    assert_eq!(captured["envToken"], json!("verified-env-42"));
    assert_eq!(
        captured["initializationOptions"]["staticcheck"],
        json!(true)
    );
    assert_eq!(
        captured["initializationOptions"]["customFeature"]["depth"],
        json!(7)
    );
    assert!(
        captured["rootUri"]
            .as_str()
            .is_some_and(|u| u.ends_with("/pkg")),
        "expected custom root_markers to resolve to subproject `/pkg`, got {}",
        captured["rootUri"]
    );

    // Verify routing (`clients_for_uri`) and live hover request through `LspOrchestrator`
    let uri = path_to_file_uri(&sample_file);
    let routed = orchestrator.clients_for_uri(&uri, Some("myext"));
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0].status().server_id.as_deref(), Some("myext-lsp"));

    let hover = orchestrator
        .merged_hover(&uri, Some("myext"), LspPosition { line: 1, column: 1 })
        .await
        .expect("hover request")
        .expect("hover payload");
    assert!(hover.contents.contains("Custom server hover OK"));

    orchestrator.shutdown_all().await.expect("shutdown all");
    assert!(orchestrator.statuses().is_empty());
}

#[tokio::test]
async fn registry_initialization_options_are_sent_in_initialize_request() {
    let gopls_entry = find_registry_entry("gopls").expect("gopls registry entry");
    let (client_in, server_out) = tokio::io::duplex(64 * 1024);
    let (server_in, client_out) = tokio::io::duplex(64 * 1024);

    let server_task = tokio::spawn(async move {
        let mut reader = BufReader::new(server_in);
        let mut writer = server_out;
        let req = read_rpc_message(&mut reader)
            .await
            .expect("read initialize")
            .expect("initialize payload");
        let id = req["id"].clone();
        let init_opts = req["params"]["initializationOptions"].clone();
        let resp = encode_rpc_message(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "serverInfo": { "name": "gopls", "version": "0.18.1" },
                "capabilities": { "positionEncoding": "utf-8" }
            }
        }))
        .expect("encode resp");
        writer.write_all(&resp).await.expect("write resp");
        writer.flush().await.expect("flush resp");
        init_opts
    });

    let client = LspClient::from_io(
        LspServerKind::Go,
        "gopls",
        client_in,
        client_out,
        Some("/tmp/go-ws".to_owned()),
        Some("/usr/local/bin/gopls".to_owned()),
        0,
    );
    client.set_server_id(Some("gopls".to_owned()));
    client.set_initialization_options(Some(gopls_entry.initialization_options.clone()));
    client
        .initialize(&PathBuf::from("/tmp/go-ws"))
        .await
        .expect("initialize gopls");

    let received_init_opts = server_task.await.expect("server join");
    assert_eq!(received_init_opts["staticcheck"], json!(true));
    assert_eq!(received_init_opts["usePlaceholders"], json!(true));
    assert_eq!(client.status().version.as_deref(), Some("0.18.1"));
    assert_eq!(client.status().server_id.as_deref(), Some("gopls"));
}
