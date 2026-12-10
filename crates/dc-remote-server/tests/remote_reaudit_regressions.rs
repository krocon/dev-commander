//! Re-Audit regression tests for Prompt 026 covering:
//! - Hoch-C (`propose_edit` Workspace Trust guard + `.dcaiignore` canonical/symlink enforcement across agent tools)
//! - Niedrig-C (`acp.respond_permission` Cancelled allowed after trust revocation)
//! - Mittel-B (TCP tunnel lossless >2 MiB burst, half-close `SHUT_WR` via `tcp.eof`, max 64 tunnels, shutdown cleanup)
//! - Mittel-D (`debug.start_session` `resolved_cwd` workspace confinement)

use dc_core::DcErrorCode;
use dc_remote::{
    RemoteClientOptions, RemotePortForwardManager, RemoteTargetSpec, RemoteWorkspaceClient,
    SshTunnelManager,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn dc_server_bin() -> String {
    env!("CARGO_BIN_EXE_dc-server").to_string()
}

async fn connect_real_server(ws: &Path, trusted: bool) -> Arc<RemoteWorkspaceClient> {
    let argv = vec![
        dc_server_bin(),
        "--stdio".to_string(),
        "--workspace".to_string(),
        ws.to_string_lossy().into_owned(),
        "--trusted".to_string(),
        if trusted { "true" } else { "false" }.to_string(),
    ];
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

/// Re-Audit Hoch-C & Niedrig-C:
/// - `propose_edit` MUST fail closed in Untrusted Mode (`PermissionDenied`).
/// - `propose_edit`, `read_file`, and `edit_file` MUST block `.dcaiignore` files via absolute
///   workspace paths AND via intra-workspace symlinks (`safe-link.txt -> .env`).
/// - `acp.respond_permission` with `Cancelled` MUST remain allowed even after trust revocation.
#[tokio::test]
async fn reaudit_hoch_c_propose_edit_trust_dcaiignore_symlinks_and_niedrig_c_acp_cancel() {
    let ws = TempDir::new().expect("ws");
    std::fs::write(ws.path().join(".dcaiignore"), ".env\nsecrets/**\n").expect("dcaiignore");
    std::fs::write(ws.path().join(".env"), "DB_PASSWORD=topsecret\n").expect(".env");
    std::fs::create_dir_all(ws.path().join("secrets")).expect("secrets dir");
    std::fs::write(
        ws.path().join("secrets/prod.env"),
        "API_TOKEN=supersecret\n",
    )
    .expect("prod.env");
    std::fs::create_dir_all(ws.path().join("src")).expect("src dir");
    std::fs::write(ws.path().join("src/ok.ts"), "export const x = 1;\n").expect("ok.ts");

    #[cfg(unix)]
    std::os::unix::fs::symlink(ws.path().join(".env"), ws.path().join("safe-link.txt"))
        .expect("create symlink to .env");

    // 1. Untrusted Mode: propose_edit MUST fail with PermissionDenied!
    let client = connect_real_server(ws.path(), false).await;
    let err_untrusted = client
        .request::<Value>(
            "agent_tool.execute",
            json!({
                "toolName": "propose_edit",
                "arguments": {
                    "file_path": "src/ok.ts",
                    "proposed_content": "export const x = 2;\n"
                }
            }),
        )
        .await
        .expect_err("propose_edit must be blocked in Untrusted Mode");
    assert_eq!(err_untrusted.code, DcErrorCode::PermissionDenied);

    // 2. Elevate trust -> verify absolute path & symlink .dcaiignore bypasses are blocked!
    client.set_workspace_trusted(true).await.expect("trust");

    let abs_ignored = ws
        .path()
        .join("secrets/prod.env")
        .to_string_lossy()
        .into_owned();
    let abs_res: Value = client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "propose_edit",
                "arguments": {
                    "file_path": abs_ignored,
                    "proposed_content": "LEAK=1\n"
                }
            }),
        )
        .await
        .expect("propose_edit abs response");
    assert_eq!(abs_res["ok"].as_bool(), Some(false));
    assert!(
        abs_res["error"]
            .as_str()
            .unwrap_or("")
            .contains(".dcaiignore"),
        "expected .dcaiignore error for absolute workspace path, got {abs_res}"
    );

    #[cfg(unix)]
    {
        for (tool, args) in [
            (
                "propose_edit",
                json!({ "file_path": "safe-link.txt", "proposed_content": "HACK=1\n" }),
            ),
            ("read_file", json!({ "path": "safe-link.txt" })),
            (
                "edit_file",
                json!({
                    "file_path": "safe-link.txt",
                    "old_string": "topsecret",
                    "new_string": "pwned"
                }),
            ),
        ] {
            let sym_res: Value = client
                .request(
                    "agent_tool.execute",
                    json!({ "toolName": tool, "arguments": args }),
                )
                .await
                .expect("symlink tool response");
            assert_eq!(
                sym_res["ok"].as_bool(),
                Some(false),
                "tool '{tool}' MUST block intra-workspace symlink to .dcaiignore target, got {sym_res}"
            );
            assert!(
                sym_res["error"]
                    .as_str()
                    .unwrap_or("")
                    .contains(".dcaiignore"),
                "expected .dcaiignore error for tool '{tool}', got {sym_res}"
            );
        }
    }

    // Legitimate workspace file succeeds with canonical relative path and secret redaction on diffPreview.
    let ok_res: Value = client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "propose_edit",
                "arguments": {
                    "file_path": ws.path().join("src/ok.ts").to_string_lossy(),
                    "proposed_content": "export const x = 2;\nconst k = \"sk-proj-1234567890abcdefghijklmnop\";\n"
                }
            }),
        )
        .await
        .expect("legit propose_edit");
    assert_eq!(ok_res["ok"].as_bool(), Some(true));
    assert_eq!(ok_res["patch"]["filePath"].as_str(), Some("src/ok.ts"));
    assert!(
        !ok_res["diffPreview"]
            .as_str()
            .unwrap_or("")
            .contains("sk-proj-1234567890"),
        "secrets in diffPreview must be redacted"
    );

    // 3. Niedrig-C: After revoking trust, ACP Selected is denied while Cancelled is allowed!
    client.set_workspace_trusted(false).await.expect("revoke");
    let err_grant = client
        .request::<Value>(
            "acp.respond_permission",
            json!({
                "sessionId": "s-1",
                "requestId": "req-1",
                "decision": { "outcome": "selected", "option_id": "allow_once" }
            }),
        )
        .await
        .expect_err("granting ACP permission after trust revocation must fail");
    assert_eq!(err_grant.code, DcErrorCode::PermissionDenied);

    let cancel_ok: Value = client
        .request(
            "acp.respond_permission",
            json!({
                "sessionId": "s-1",
                "requestId": "req-1",
                "decision": { "outcome": "cancelled" }
            }),
        )
        .await
        .expect("cancelling ACP permission must remain allowed even when untrusted");
    assert_eq!(cancel_ok.as_bool(), Some(false));

    client.shutdown().await;
}

/// Re-Audit Mittel-B:
/// - Large (> 2 MiB, > 600 chunks) burst transfer over DevContainer TCP tunnel arrives byte-for-byte
///   intact with ZERO silent broadcast drops.
/// - Half-close (`SHUT_WR`) propagates `tcp.eof` and still receives the complete remote response.
/// - Enforces `MAX_CONCURRENT_TCP_TUNNELS = 64` and cleans up all tasks on close/shutdown.
#[tokio::test]
async fn reaudit_mittel_b_tcp_tunnel_large_burst_half_close_and_max_limit() {
    let ws = TempDir::new().expect("ws");
    let client = connect_real_server(ws.path(), true).await;

    // 1. Large burst (> 2.25 MiB = ~750 x 3 KiB chunks) server: waits for trigger, blasts 2.25 MiB!
    let burst_payload: Vec<u8> = (0..2_250_000usize)
        .map(|i| ((i * 31 + 17) & 0xff) as u8)
        .collect();
    let expected_burst = Arc::new(burst_payload);
    let burst_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind burst server");
    let burst_port = burst_listener.local_addr().expect("addr").port();
    let payload_for_srv = Arc::clone(&expected_burst);
    let burst_srv = tokio::spawn(async move {
        if let Ok((mut sock, _)) = burst_listener.accept().await {
            let mut trigger = [0u8; 4];
            let _ = sock.read_exact(&mut trigger).await;
            for chunk in payload_for_srv.chunks(3 * 1024) {
                if sock.write_all(chunk).await.is_err() {
                    break;
                }
            }
            let _ = sock.shutdown().await;
        }
    });

    // 2. Half-close (`SHUT_WR`) server: reads until client EOF before writing full response!
    let hc_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind half-close server");
    let hc_port = hc_listener.local_addr().expect("hc addr").port();
    let hc_srv = tokio::spawn(async move {
        if let Ok((mut sock, _)) = hc_listener.accept().await {
            let mut req_buf = Vec::new();
            let _ = sock.read_to_end(&mut req_buf).await;
            let resp = format!("ECHO_AFTER_EOF:{}", String::from_utf8_lossy(&req_buf));
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });

    // 3. Idle accept server for concurrent tunnel limit test
    let limit_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind limit server");
    let limit_port = limit_listener.local_addr().expect("limit addr").port();
    let limit_srv = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((sock, _)) = limit_listener.accept().await {
            sockets.push(sock);
        }
    });

    let dc_target = RemoteTargetSpec::DevContainer {
        name: "mittel-b-dc".to_string(),
        container_id: Some("ctr-mb".to_string()),
        config_path: None,
        local_workspace_root: None,
        image: None,
        remote_user: None,
        remote_server_path: None,
    };
    let pf_mgr = RemotePortForwardManager::new(Arc::new(SshTunnelManager::new()));
    let burst_fwd = pf_mgr
        .forward_port_async(
            &dc_target,
            Some(Arc::clone(&client)),
            burst_port,
            None,
            "burst-svc",
            false,
        )
        .await
        .expect("forward burst port");

    let mut tcp_burst = tokio::net::TcpStream::connect(("127.0.0.1", burst_fwd.local_port))
        .await
        .expect("connect burst forward");
    tcp_burst.write_all(b"GO!!").await.expect("write trigger");
    let mut received = Vec::with_capacity(expected_burst.len());
    tokio::time::timeout(
        Duration::from_secs(20),
        tcp_burst.read_to_end(&mut received),
    )
    .await
    .expect("burst transfer timeout")
    .expect("burst read_to_end");
    assert_eq!(received.len(), expected_burst.len());
    assert_eq!(
        received, *expected_burst,
        "2.25 MiB burst over DevContainer TCP tunnel MUST be byte-for-byte lossless"
    );

    // Half-close verification: client writes payload, calls SHUT_WR (`shutdown()`), and drains response!
    let hc_fwd = pf_mgr
        .forward_port_async(
            &dc_target,
            Some(Arc::clone(&client)),
            hc_port,
            None,
            "half-close-svc",
            false,
        )
        .await
        .expect("forward half-close port");
    let mut tcp_hc = tokio::net::TcpStream::connect(("127.0.0.1", hc_fwd.local_port))
        .await
        .expect("connect half-close forward");
    tcp_hc
        .write_all(b"REQ_PAYLOAD_SHUT_WR")
        .await
        .expect("write hc req");
    tcp_hc.shutdown().await.expect("half-close SHUT_WR");
    let mut hc_resp = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), tcp_hc.read_to_end(&mut hc_resp))
        .await
        .expect("half-close response timeout")
        .expect("half-close read_to_end");
    assert_eq!(
        String::from_utf8_lossy(&hc_resp),
        "ECHO_AFTER_EOF:REQ_PAYLOAD_SHUT_WR"
    );

    // Concurrent tunnel cap verification (64 allowed, 65th rejected cleanly).
    for i in 0..64 {
        let _: Value = client
            .request(
                "tcp.open",
                json!({ "tunnelId": format!("cap-tun-{i}"), "port": limit_port }),
            )
            .await
            .expect("open within 64 limit");
    }
    let err_65 = client
        .request::<Value>(
            "tcp.open",
            json!({ "tunnelId": "cap-tun-overflow", "port": limit_port }),
        )
        .await
        .expect_err("65th concurrent TCP tunnel MUST be rejected");
    assert!(
        err_65.message.contains("Maximum concurrent TCP tunnels"),
        "unexpected overflow error: {}",
        err_65.message
    );

    // Server shutdown cleanly tears down all remaining open tunnels without hanging.
    pf_mgr.stop_all();
    client.shutdown().await;
    burst_srv.abort();
    hc_srv.abort();
    limit_srv.abort();
}

/// Re-Audit Mittel-D: `debug.start_session` MUST confine `resolved_cwd` strictly to `workspace_root`.
#[tokio::test]
async fn reaudit_mittel_d_debug_start_session_confines_cwd_to_workspace() {
    let ws = TempDir::new().expect("ws");
    let client = connect_real_server(ws.path(), true).await;

    for bad_cwd in ["${workspaceFolder}/../outside", "/etc"] {
        let err = client
            .request::<Value>(
                "debug.start_session",
                json!({
                    "config": {
                        "name": "Escape Attempt",
                        "type": "node",
                        "request": "launch",
                        "program": "app.js",
                        "cwd": bad_cwd,
                        "debugServer": 4711
                    },
                    "breakpoints": [],
                    "exceptionFilters": []
                }),
            )
            .await
            .expect_err("out-of-workspace debug cwd MUST be rejected");
        assert_eq!(
            err.code,
            DcErrorCode::PermissionDenied,
            "expected PermissionDenied for cwd '{bad_cwd}', got {err:?}"
        );
    }

    client.shutdown().await;
}
