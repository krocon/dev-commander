//! Real `dc mcp` stdio-to-Streamable-HTTP bridge (`crates/dc-mcp`).
//!
//! Discovers the running Dev Commander IDE MCP Server via its `0600` lockfile, forwards
//! newline-delimited (or Content-Length framed) JSON-RPC 2.0 messages from stdin to the local
//! `127.0.0.1:<port>/mcp` endpoint with `Authorization: Bearer <token>`, relays server-pushed
//! `GET /mcp` SSE notifications back to stdout, and cleanly terminates the session on EOF.

use crate::models::{IdeMcpLockfile, MCP_LATEST_PROTOCOL_VERSION};
use crate::oauth::read_bounded_response_bytes;
use crate::security::{
    ide_mcp_lockfile_path, read_ide_mcp_lockfile, redact_secrets_in_text, validate_mcp_url,
};
use dc_core::{DcError, DcErrorCode, DcResult, default_config_dir};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::sync::{Mutex as AsyncMutex, RwLock};

const MAX_BRIDGE_HTTP_BYTES: usize = 8 * 1024 * 1024;

/// Resolves the lockfile path for `dc mcp`:
/// 1. Explicit `--lockfile <PATH>` CLI argument
/// 2. `DC_MCP_LOCKFILE` environment variable
/// 3. Default OS app config directory (`<default_config_dir>/ide-mcp-server.json`)
pub fn resolve_bridge_lockfile_path(explicit_path: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit_path {
        return p.to_path_buf();
    }
    if let Some(env_path) = std::env::var_os("DC_MCP_LOCKFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(env_path);
    }
    ide_mcp_lockfile_path(&default_config_dir())
}

/// Discovers the active IDE MCP server from `lockfile_path` and validates it is loopback-only.
pub fn discover_running_ide_mcp_server(lockfile_path: &Path) -> DcResult<IdeMcpLockfile> {
    if !lockfile_path.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Dev Commander IDE MCP server lockfile not found. Start Dev Commander IDE first.",
            lockfile_path,
        ));
    }
    let lock = read_ide_mcp_lockfile(lockfile_path)?;
    let parsed = validate_mcp_url(&lock.url)?;
    let is_loopback = parsed
        .host_str()
        .is_some_and(crate::security::is_loopback_host);
    if !is_loopback {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Refusing to connect `dc mcp` bridge to a non-loopback endpoint",
        ));
    }
    Ok(lock)
}

/// Runs the `dc mcp` stdio-to-Streamable-HTTP bridge over `tokio::io::stdin()` / `stdout()`.
pub async fn run_stdio_bridge(explicit_lockfile: Option<&Path>) -> DcResult<()> {
    let lock_path = resolve_bridge_lockfile_path(explicit_lockfile);
    let lock = discover_running_ide_mcp_server(&lock_path)?;
    let stdin = BufReader::new(tokio::io::stdin());
    let stdout = tokio::io::stdout();
    run_stdio_bridge_io(&lock, stdin, stdout).await
}

/// Generic IO entry point for deterministic in-process & subprocess bridge testing.
pub async fn run_stdio_bridge_io<R, W>(
    lock: &IdeMcpLockfile,
    mut reader: R,
    writer: W,
) -> DcResult<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(130))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("dev-commander-cli-mcp/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to build `dc mcp` HTTP client: {err}"),
            )
        })?;

    let writer = Arc::new(AsyncMutex::new(writer));
    let session_id: Arc<RwLock<Option<String>>> = Arc::new(RwLock::new(None));
    let protocol_version: Arc<RwLock<String>> =
        Arc::new(RwLock::new(if lock.protocol_version.is_empty() {
            MCP_LATEST_PROTOCOL_VERSION.to_string()
        } else {
            lock.protocol_version.clone()
        }));
    let mut sse_task: Option<tokio::task::JoinHandle<()>> = None;

    while let Some(raw_json) = read_stdio_jsonrpc_message(&mut reader).await? {
        let parsed: Value = match serde_json::from_str(&raw_json) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let is_initialize = parsed.get("method").and_then(Value::as_str) == Some("initialize");

        let mut req = client
            .post(&lock.url)
            .header("authorization", format!("Bearer {}", lock.token))
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .json(&parsed);

        if let Some(sid) = session_id.read().await.clone() {
            req = req.header("mcp-session-id", sid);
        }
        let pv = protocol_version.read().await.clone();
        if !pv.is_empty() {
            req = req.header("mcp-protocol-version", pv);
        }

        let resp = req.send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Failed forwarding MCP request to IDE server: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;

        if let Some(sid) = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            *session_id.write().await = Some(sid.to_string());
        }
        if let Some(resp_pv) = resp
            .headers()
            .get("mcp-protocol-version")
            .and_then(|v| v.to_str().ok())
        {
            *protocol_version.write().await = resp_pv.to_string();
        }

        let status = resp.status();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let body_bytes = read_bounded_response_bytes(resp, MAX_BRIDGE_HTTP_BYTES).await?;

        if status.as_u16() == 202 || body_bytes.is_empty() {
            // Notification accepted with no response body
            continue;
        }
        if !status.is_success() {
            if let Some(id) = parsed.get("id") {
                let err_payload = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32000,
                        "message": format!(
                            "IDE MCP server returned HTTP {}: {}",
                            status.as_u16(),
                            redact_secrets_in_text(&String::from_utf8_lossy(&body_bytes))
                        )
                    }
                });
                write_json_line(&writer, &err_payload.to_string()).await?;
            }
            continue;
        }

        let body_str = String::from_utf8_lossy(&body_bytes);
        if content_type.contains("text/event-stream") {
            for line in body_str.lines() {
                if let Some(data) = line.trim().strip_prefix("data:") {
                    let trimmed = data.trim();
                    if !trimmed.is_empty() {
                        write_json_line(&writer, trimmed).await?;
                    }
                }
            }
        } else {
            let trimmed = body_str.trim();
            if !trimmed.is_empty() {
                write_json_line(&writer, trimmed).await?;
            }
        }

        // Open background GET SSE notification relay once initialize succeeds.
        if is_initialize && sse_task.is_none() {
            let url = lock.url.clone();
            let token = lock.token.clone();
            let sid_arc = Arc::clone(&session_id);
            let pv_arc = Arc::clone(&protocol_version);
            let writer_arc = Arc::clone(&writer);
            sse_task = Some(tokio::spawn(async move {
                let Ok(sse_client) = Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                else {
                    return;
                };
                let mut req = sse_client
                    .get(&url)
                    .header("authorization", format!("Bearer {token}"))
                    .header("accept", "text/event-stream");
                if let Some(sid) = sid_arc.read().await.clone() {
                    req = req.header("mcp-session-id", sid);
                }
                let pv = pv_arc.read().await.clone();
                if !pv.is_empty() {
                    req = req.header("mcp-protocol-version", pv);
                }
                let Ok(resp) = req.send().await else {
                    return;
                };
                if !resp.status().is_success() {
                    return;
                }
                let mut stream = resp.bytes_stream();
                let mut buf = String::new();
                while let Some(Ok(chunk)) = stream.next().await {
                    buf.push_str(&String::from_utf8_lossy(&chunk));
                    while let Some(pos) = buf.find('\n') {
                        let line = buf[..pos].trim_end_matches('\r').to_string();
                        buf.drain(..=pos);
                        if let Some(data) = line.strip_prefix("data:") {
                            let trimmed = data.trim();
                            if !trimmed.is_empty() {
                                let _ = write_json_line(&writer_arc, trimmed).await;
                            }
                        }
                    }
                }
            }));
        }
    }

    if let Some(task) = sse_task.take() {
        task.abort();
    }

    // Best-effort session teardown on stdin EOF.
    if let Some(sid) = session_id.read().await.clone() {
        let _ = client
            .delete(&lock.url)
            .header("authorization", format!("Bearer {}", lock.token))
            .header("mcp-session-id", sid)
            .send()
            .await;
    }

    Ok(())
}

async fn write_json_line<W: AsyncWrite + Unpin>(
    writer: &AsyncMutex<W>,
    json_line: &str,
) -> DcResult<()> {
    let mut guard = writer.lock().await;
    guard
        .write_all(json_line.as_bytes())
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
    guard
        .write_all(b"\n")
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
    guard
        .flush()
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
    Ok(())
}

async fn read_stdio_jsonrpc_message<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> DcResult<Option<String>> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let content_len = rest.trim().parse::<usize>().map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid Content-Length header on stdin: {err}"),
                )
            })?;
            if content_len > MAX_BRIDGE_HTTP_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "stdin MCP message exceeded size limit",
                ));
            }
            let mut hdr = String::new();
            loop {
                hdr.clear();
                let r = reader
                    .read_line(&mut hdr)
                    .await
                    .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
                if r == 0 || hdr.trim().is_empty() {
                    break;
                }
            }
            let mut buf = vec![0u8; content_len];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
            let text = String::from_utf8(buf).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid UTF-8 on MCP stdin: {err}"),
                )
            })?;
            return Ok(Some(text));
        }
        return Ok(Some(trimmed.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::write_ide_mcp_lockfile;
    use tempfile::TempDir;

    #[test]
    fn discover_running_ide_mcp_server_rejects_loopback_lookalike_domains() {
        let dir = TempDir::new().expect("tempdir");
        for bad_url in [
            "http://127.evil.com:49999/mcp",
            "http://127.0.0.1.nip.io:49999/mcp",
            "https://127.evil.com:49999/mcp",
            "https://127.0.0.1.nip.io:49999/mcp",
            "https://localhost.evil.example/mcp",
        ] {
            let lock_path = dir.path().join("ide-mcp-server.json");
            let lock = IdeMcpLockfile {
                pid: 42,
                port: 49999,
                url: bad_url.to_string(),
                token: "test-token-0123456789abcdef".to_string(),
                protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
                workspace_root: None,
                started_at_ms: 1000,
            };
            write_ide_mcp_lockfile(&lock_path, &lock).expect("write lockfile");
            let err = discover_running_ide_mcp_server(&lock_path).expect_err(&format!(
                "discover_running_ide_mcp_server must reject '{bad_url}'"
            ));
            assert!(
                matches!(
                    err.code,
                    DcErrorCode::InvalidInput | DcErrorCode::PermissionDenied
                ),
                "unexpected error code {:?} for '{bad_url}': {}",
                err.code,
                err.message
            );
        }

        // Valid loopback lockfile succeeds
        let ok_path = dir.path().join("ok-lock.json");
        let ok_lock = IdeMcpLockfile {
            pid: 42,
            port: 49999,
            url: "http://127.0.0.1:49999/mcp".to_string(),
            token: "test-token-0123456789abcdef".to_string(),
            protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
            workspace_root: None,
            started_at_ms: 1000,
        };
        write_ide_mcp_lockfile(&ok_path, &ok_lock).expect("write ok lock");
        let loaded = discover_running_ide_mcp_server(&ok_path).expect("valid loopback lock");
        assert_eq!(loaded.url, ok_lock.url);
    }
}
