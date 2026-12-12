//! Headless, Tauri-free Dev Commander remote workspace server (`dc-server`).
//!
//! Runs on the remote target (SSH host, Dev Container, or WSL distribution) and serves
//! filesystem, Rope editor, search, Git, PTY shell, LSP, test runner, debugger discovery,
//! listening port detection, built-in agent tools, and ACP agent sessions over a single
//! multiplexed NDJSON stdio channel.

pub mod handlers_agent_patches;
pub mod handlers_agents;
pub mod handlers_debug_test;
pub mod handlers_dev_tools;
pub mod handlers_editor;
pub mod handlers_fs_editor;
pub mod handlers_git_sync;
pub mod handlers_tcp_tunnel;
pub mod state;

pub use state::{RemoteServerConfig, RemoteServerState};

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_remote::{
    MAX_WIRE_FRAME_BYTES, REMOTE_PROTOCOL_VERSION, RemotePlatform, ServerReadyInfo, WirePayload,
    decode_wire_frame, encode_wire_frame,
};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Dispatches a single incoming JSON-RPC request method to its domain handler.
pub async fn dispatch_request(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Value> {
    if let Some(val) = handlers_fs_editor::dispatch_fs_search(state, method, params.clone()).await?
    {
        return Ok(val);
    }
    if let Some(val) = handlers_editor::dispatch_editor(state, method, params.clone()).await? {
        return Ok(val);
    }
    if let Some(val) = handlers_dev_tools::dispatch_dev_tools(state, method, params.clone()).await?
    {
        return Ok(val);
    }
    if let Some(val) = handlers_git_sync::dispatch_git_sync(state, method, params.clone()).await? {
        return Ok(val);
    }
    if let Some(val) =
        handlers_debug_test::dispatch_debug_test(state, method, params.clone()).await?
    {
        return Ok(val);
    }
    if let Some(val) = handlers_agents::dispatch_agents(state, method, params.clone()).await? {
        return Ok(val);
    }
    if let Some(val) =
        handlers_agent_patches::dispatch_agent_patches(state, method, params.clone()).await?
    {
        return Ok(val);
    }
    if let Some(val) = handlers_tcp_tunnel::dispatch_tcp_tunnel(state, method, params).await? {
        return Ok(val);
    }
    Err(DcError::new(
        DcErrorCode::NotFound,
        format!("Unknown dc-server RPC method '{method}'"),
    ))
}

/// Runs the headless remote server on stdin/stdout until EOF or `sys.shutdown`.
pub async fn run_stdio_server(config: RemoteServerConfig) -> DcResult<()> {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    run_server_on_io(config, stdin, stdout).await
}

/// Runs the headless remote server over arbitrary async reader/writer pipes.
pub async fn run_server_on_io<R, W>(
    config: RemoteServerConfig,
    reader: R,
    mut writer: W,
) -> DcResult<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<WirePayload>();
    let state = Arc::new(RemoteServerState::new(config, out_tx.clone()));

    let platform = RemotePlatform::current_host();
    let ready = WirePayload::Ready(ServerReadyInfo {
        protocol_version: REMOTE_PROTOCOL_VERSION,
        server_version: state.reported_version.clone(),
        os: platform.os,
        arch: platform.arch,
        pid: std::process::id(),
        workspace_root: state.workspace_root().to_string_lossy().into_owned(),
        capabilities: vec![
            "fs".to_string(),
            "editor".to_string(),
            "search".to_string(),
            "git".to_string(),
            "shell".to_string(),
            "lsp".to_string(),
            "test".to_string(),
            "debug".to_string(),
            "ports".to_string(),
            "agent-tools".to_string(),
            "acp".to_string(),
        ],
    });
    let _ = out_tx.send(ready);

    // Writer task serializes all responses & push events atomically to stdout.
    let writer_task = tokio::spawn(async move {
        while let Some(payload) = out_rx.recv().await {
            if let Ok(frame) = encode_wire_frame(&payload) {
                if writer.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
                if writer.flush().await.is_err() {
                    break;
                }
            }
        }
    });

    let mut buf_reader = BufReader::new(reader);
    let mut line_buf = Vec::new();

    loop {
        line_buf.clear();
        match buf_reader.read_until(b'\n', &mut line_buf).await {
            Ok(0) => break,
            Err(_) => break,
            Ok(n) if n > MAX_WIRE_FRAME_BYTES => {
                let _ = out_tx.send(WirePayload::Response {
                    id: 0,
                    ok: false,
                    result: None,
                    error: Some(DcError::new(
                        DcErrorCode::InvalidInput,
                        "Incoming frame exceeded 16 MiB limit",
                    )),
                });
                break;
            }
            Ok(_) => {
                let line = String::from_utf8_lossy(&line_buf);
                match decode_wire_frame(&line) {
                    Ok(Some(WirePayload::Request { id, method, params })) => {
                        let st = Arc::clone(&state);
                        let tx = out_tx.clone();
                        let is_shutdown = method == "sys.shutdown";
                        tokio::spawn(async move {
                            let resp = match dispatch_request(&st, &method, params).await {
                                Ok(val) => WirePayload::Response {
                                    id,
                                    ok: true,
                                    result: Some(val),
                                    error: None,
                                },
                                Err(err) => WirePayload::Response {
                                    id,
                                    ok: false,
                                    result: None,
                                    error: Some(err),
                                },
                            };
                            let _ = tx.send(resp);
                        });
                        if is_shutdown {
                            // Give the response a brief moment to flush cleanly before closing.
                            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                            break;
                        }
                    }
                    Ok(Some(WirePayload::Cancel { .. })) | Ok(None) => {}
                    Ok(Some(
                        WirePayload::Ready(_)
                        | WirePayload::Response { .. }
                        | WirePayload::Event(_),
                    )) => {}
                    Err(err) => {
                        let _ = out_tx.send(WirePayload::Response {
                            id: 0,
                            ok: false,
                            result: None,
                            error: Some(err),
                        });
                    }
                }
            }
        }

        if state.shutdown_requested.load(Ordering::Acquire) {
            break;
        }
    }

    // Orderly cleanup of child ACP/LSP/DAP/Test/PTY/TCP tunnel processes & tasks on exit.
    if let Ok(mut guard) = state.live_test_watcher.lock()
        && let Some(prev) = guard.take()
    {
        prev.stop();
    }
    state.close_all_tcp_tunnels().await;
    state.debug_manager.shutdown_all().await;
    state.acp_manager.stop_all().await;
    let _ = state.lsp.shutdown_all().await;
    drop(out_tx);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), writer_task).await;
    Ok(())
}
