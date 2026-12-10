//! Multiplexed loopback TCP tunnel handlers (`tcp.open`, `tcp.write`, `tcp.eof`, `tcp.close`)
//! enabling dynamic port forwarding for Dev Containers and other stdio-tunneled targets
//! without requiring static `docker run -p` port publishing.
//!
//! Concurrency & safety guarantees:
//! - Enforces a strict concurrent tunnel limit (`MAX_CONCURRENT_TCP_TUNNELS = 64`).
//! - Never holds the `tcp_tunnels` map lock across async socket I/O (`write_all` / `shutdown`).
//! - Supports TCP half-close (`tcp.eof`) so callers can send `SHUT_WR` and still drain the full
//!   remote server response before closing.
//! - Aborts reader tasks cleanly on `tcp.close` and server shutdown.

use crate::state::{RemoteServerState, TcpTunnelEntry};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MAX_TUNNEL_WRITE_BYTES: usize = 4 * 1024 * 1024;
const TUNNEL_READ_CHUNK_BYTES: usize = 32 * 1024;
pub const MAX_CONCURRENT_TCP_TUNNELS: usize = 64;

/// Dispatches `tcp.*` requests over the multiplexed remote channel.
pub async fn dispatch_tcp_tunnel(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "tcp.open" => Ok(Some(handle_tcp_open(state, params).await?)),
        "tcp.write" => Ok(Some(handle_tcp_write(state, params).await?)),
        "tcp.eof" => Ok(Some(handle_tcp_eof(state, params).await?)),
        "tcp.close" => Ok(Some(handle_tcp_close(state, params).await?)),
        _ => Ok(None),
    }
}

async fn handle_tcp_open(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("tcp.open")?;
    let tunnel_id = params
        .get("tunnelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'tunnelId'"))?
        .to_string();
    let port = params
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Invalid target TCP 'port'"))?;

    {
        let tunnels = state.tcp_tunnels.lock().await;
        if tunnels.len() >= MAX_CONCURRENT_TCP_TUNNELS && !tunnels.contains_key(&tunnel_id) {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Maximum concurrent TCP tunnels ({MAX_CONCURRENT_TCP_TUNNELS}) exceeded"),
            ));
        }
    }

    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to connect remote loopback port 127.0.0.1:{port}: {err}"),
            )
        })?;
    let _ = stream.set_nodelay(true);
    let (mut read_half, write_half) = stream.into_split();
    let writer = Arc::new(tokio::sync::Mutex::new(write_half));

    let st = Arc::clone(state);
    let tid = tunnel_id.clone();
    let reader_task = tokio::spawn(async move {
        let mut buf = vec![0u8; TUNNEL_READ_CHUNK_BYTES];
        loop {
            match read_half.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    let encoded = BASE64.encode(&buf[..n]);
                    st.emit_event(
                        "tcp",
                        &tid,
                        json!({
                            "kind": "data",
                            "dataBase64": encoded,
                        }),
                    );
                }
                Err(_) => break,
            }
        }
        st.tcp_tunnels.lock().await.remove(&tid);
        st.emit_event("tcp", &tid, json!({ "kind": "closed" }));
    });

    let replaced = {
        let mut tunnels = state.tcp_tunnels.lock().await;
        if tunnels.len() >= MAX_CONCURRENT_TCP_TUNNELS && !tunnels.contains_key(&tunnel_id) {
            drop(tunnels);
            reader_task.abort();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Maximum concurrent TCP tunnels ({MAX_CONCURRENT_TCP_TUNNELS}) exceeded"),
            ));
        }
        tunnels.insert(
            tunnel_id.clone(),
            TcpTunnelEntry {
                writer,
                reader_task,
            },
        )
    };
    if let Some(prev) = replaced {
        prev.reader_task.abort();
        let _ = prev.writer.lock().await.shutdown().await;
    }

    Ok(json!({ "ok": true, "tunnelId": tunnel_id, "port": port }))
}

async fn handle_tcp_write(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("tcp.write")?;
    let tunnel_id = params
        .get("tunnelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'tunnelId'"))?;
    let b64 = params
        .get("dataBase64")
        .and_then(Value::as_str)
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'dataBase64'"))?;
    let bytes = BASE64.decode(b64).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid base64 payload: {err}"),
        )
    })?;
    if bytes.len() > MAX_TUNNEL_WRITE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "TCP tunnel write chunk exceeds 4 MiB limit",
        ));
    }

    // Clone the per-tunnel writer Arc under a short map lock so socket I/O never blocks other tunnels.
    let writer = {
        let tunnels = state.tcp_tunnels.lock().await;
        tunnels
            .get(tunnel_id)
            .map(|entry| Arc::clone(&entry.writer))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Unknown TCP tunnel '{tunnel_id}'"),
                )
            })?
    };

    if let Err(err) = writer.lock().await.write_all(&bytes).await {
        let removed = state.tcp_tunnels.lock().await.remove(tunnel_id);
        if let Some(entry) = removed {
            entry.reader_task.abort();
        }
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("TCP tunnel write failed: {err}"),
        ));
    }
    Ok(json!({ "ok": true, "bytes": bytes.len() }))
}

/// Half-closes the write side (`SHUT_WR`) of a TCP tunnel while keeping the remote reader alive
/// so the remote service's response can finish streaming cleanly back to the client.
async fn handle_tcp_eof(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("tcp.eof")?;
    let tunnel_id = params
        .get("tunnelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'tunnelId'"))?;

    let writer_opt = {
        let tunnels = state.tcp_tunnels.lock().await;
        tunnels
            .get(tunnel_id)
            .map(|entry| Arc::clone(&entry.writer))
    };
    if let Some(writer) = writer_opt {
        let _ = writer.lock().await.shutdown().await;
    }
    Ok(json!({ "ok": true }))
}

async fn handle_tcp_close(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let tunnel_id = params
        .get("tunnelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'tunnelId'"))?;
    let removed = {
        let mut tunnels = state.tcp_tunnels.lock().await;
        tunnels.remove(tunnel_id)
    };
    if let Some(entry) = removed {
        entry.reader_task.abort();
        let _ = entry.writer.lock().await.shutdown().await;
    }
    Ok(json!({ "ok": true }))
}
