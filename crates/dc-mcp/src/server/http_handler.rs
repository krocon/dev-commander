//! Hardened HTTP/1.1 request parsing, authentication/Origin enforcement, and SSE/DELETE handling.

use super::http_io::{linger_after_rejection, write_http_response};
use super::rpc::handle_post_mcp;
use super::{IdeMcpHost, SharedServerState};
use crate::models::{MCP_LATEST_PROTOCOL_VERSION, MCP_SUPPORTED_PROTOCOL_VERSIONS};
use crate::security::{constant_time_eq, validate_ide_server_origin};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::broadcast;

const MAX_REQUEST_LINE_BYTES: usize = 4096;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_HEADER_COUNT: usize = 64;
const MAX_CHUNK_LINE_BYTES: usize = 128;
const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct ParsedHttpRequest {
    method: String,
    path: String,
    pub(super) headers: HashMap<String, String>,
    pub(super) body: Vec<u8>,
}

enum BoundedLine {
    Eof,
    Line(String),
    TooLong,
    Timeout,
    IoError,
}

/// Reads a single `\n`-terminated UTF-8 line from `reader` with a hard pre-allocation byte cap
/// (`take(max_bytes + 1)`) and an async read timeout to defend against slowloris / unbounded-line DoS.
async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
    timeout_dur: Duration,
) -> BoundedLine {
    let mut buf = String::new();
    let limit = max_bytes.saturating_add(1) as u64;
    let res = tokio::time::timeout(timeout_dur, reader.take(limit).read_line(&mut buf)).await;
    match res {
        Err(_) => BoundedLine::Timeout,
        Ok(Err(_)) => BoundedLine::IoError,
        Ok(Ok(0)) => BoundedLine::Eof,
        Ok(Ok(n)) => {
            if n > max_bytes || (n == max_bytes && !buf.ends_with('\n')) {
                BoundedLine::TooLong
            } else {
                BoundedLine::Line(buf)
            }
        }
    }
}

async fn read_http_request(
    stream: &mut TcpStream,
) -> Result<ParsedHttpRequest, (u16, &'static str)> {
    let mut reader = BufReader::new(stream);
    let request_line =
        match read_bounded_line(&mut reader, MAX_REQUEST_LINE_BYTES, HTTP_READ_TIMEOUT).await {
            BoundedLine::Eof => return Err((400, "Empty connection")),
            BoundedLine::TooLong => return Err((414, "Request line too long")),
            BoundedLine::Timeout => return Err((408, "Request Timeout")),
            BoundedLine::IoError => return Err((400, "Failed to read request line")),
            BoundedLine::Line(line) => line,
        };

    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or((400, "Missing HTTP method"))?
        .to_string();
    let raw_target = parts.next().ok_or((400, "Missing HTTP target"))?;
    let path = raw_target
        .split('?')
        .next()
        .unwrap_or(raw_target)
        .to_string();

    let mut headers = HashMap::new();
    let mut total_header_bytes = request_line.len();
    let mut header_count = 0usize;
    loop {
        let remaining = MAX_HTTP_HEADER_BYTES.saturating_sub(total_header_bytes);
        if remaining == 0 {
            return Err((431, "HTTP headers too large"));
        }
        let line = match read_bounded_line(&mut reader, remaining, HTTP_READ_TIMEOUT).await {
            BoundedLine::Eof => break,
            BoundedLine::TooLong => return Err((431, "HTTP headers too large")),
            BoundedLine::Timeout => return Err((408, "Request Timeout")),
            BoundedLine::IoError => return Err((400, "Failed reading HTTP headers")),
            BoundedLine::Line(l) => l,
        };
        total_header_bytes += line.len();
        if total_header_bytes > MAX_HTTP_HEADER_BYTES {
            return Err((431, "HTTP headers too large"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_HTTP_HEADER_COUNT {
            return Err((431, "Too many HTTP headers"));
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let mut body = Vec::new();
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    if is_chunked {
        loop {
            let size_line =
                match read_bounded_line(&mut reader, MAX_CHUNK_LINE_BYTES, HTTP_READ_TIMEOUT).await
                {
                    BoundedLine::Eof => break,
                    BoundedLine::TooLong => return Err((400, "Chunk size line too long")),
                    BoundedLine::Timeout => return Err((408, "Request Timeout")),
                    BoundedLine::IoError => return Err((400, "Invalid chunked body")),
                    BoundedLine::Line(l) => l,
                };
            let hex_part = size_line.trim().split(';').next().unwrap_or("").trim();
            let chunk_size =
                usize::from_str_radix(hex_part, 16).map_err(|_| (400, "Invalid chunk size"))?;
            if chunk_size == 0 {
                let _ =
                    read_bounded_line(&mut reader, MAX_CHUNK_LINE_BYTES, HTTP_READ_TIMEOUT).await;
                break;
            }
            if body.len().saturating_add(chunk_size) > MAX_HTTP_BODY_BYTES {
                return Err((413, "Request payload too large"));
            }
            let start = body.len();
            body.resize(start + chunk_size, 0);
            tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut body[start..]))
                .await
                .map_err(|_| (408, "Request Timeout"))?
                .map_err(|_| (400, "Truncated chunked payload"))?;
            let mut crlf = [0u8; 2];
            let _ = tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut crlf)).await;
        }
    } else if let Some(cl_str) = headers.get("content-length") {
        let content_len = cl_str
            .trim()
            .parse::<usize>()
            .map_err(|_| (400, "Invalid Content-Length"))?;
        if content_len > MAX_HTTP_BODY_BYTES {
            return Err((413, "Request payload too large"));
        }
        if content_len > 0 {
            body.resize(content_len, 0);
            tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut body))
                .await
                .map_err(|_| (408, "Request Timeout"))?
                .map_err(|_| (400, "Truncated request body"))?;
        }
    }

    Ok(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    })
}

pub(super) async fn handle_http_connection(
    mut stream: TcpStream,
    shared: Arc<SharedServerState>,
    expected_token: Arc<String>,
    host: Arc<dyn IdeMcpHost>,
) {
    let req = match read_http_request(&mut stream).await {
        Ok(r) => r,
        Err((code, msg)) => {
            let body = json!({ "error": msg }).to_string();
            write_http_response(
                &mut stream,
                code,
                http_reason(code),
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            )
            .await;
            linger_after_rejection(&mut stream).await;
            return;
        }
    };

    // 1. Strict Origin check (DNS rebinding defense)
    let origin = req.headers.get("origin").map(String::as_str);
    if !validate_ide_server_origin(origin) {
        let body = json!({ "error": "Forbidden Origin header" }).to_string();
        write_http_response(
            &mut stream,
            403,
            "Forbidden",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 2. Constant-time Bearer token authentication
    let provided_token = req
        .headers
        .get("authorization")
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim)
        .unwrap_or("");
    if !constant_time_eq(provided_token.as_bytes(), expected_token.as_bytes()) {
        let body = json!({ "error": "Unauthorized: invalid or missing Bearer token" }).to_string();
        write_http_response(
            &mut stream,
            401,
            "Unauthorized",
            &[
                ("Content-Type", "application/json"),
                ("WWW-Authenticate", "Bearer realm=\"dev-commander-ide\""),
            ],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 3. Only serve `/mcp` (and `/` alias)
    if req.path != "/mcp" && req.path != "/" {
        let body = json!({ "error": "Not Found" }).to_string();
        write_http_response(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 4. Optional `MCP-Protocol-Version` header validation
    if let Some(proto_hdr) = req
        .headers
        .get("mcp-protocol-version")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !MCP_SUPPORTED_PROTOCOL_VERSIONS.contains(&proto_hdr)
    {
        let body = json!({
            "error": format!("Unsupported MCP-Protocol-Version '{proto_hdr}'")
        })
        .to_string();
        write_http_response(
            &mut stream,
            400,
            "Bad Request",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    match req.method.as_str() {
        "POST" => handle_post_mcp(&mut stream, req, shared, host).await,
        "GET" => handle_get_mcp_sse(&mut stream, req, shared).await,
        "DELETE" => handle_delete_mcp(&mut stream, req, shared).await,
        _ => {
            let body = json!({ "error": "Method Not Allowed" }).to_string();
            write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[
                    ("Content-Type", "application/json"),
                    ("Allow", "POST, GET, DELETE"),
                ],
                body.as_bytes(),
            )
            .await;
        }
    }
}

async fn handle_get_mcp_sse(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
) {
    let accepts_sse = req
        .headers
        .get("accept")
        .is_none_or(|a| a.contains("text/event-stream") || a.contains("*/*"));
    if !accepts_sse {
        write_http_response(
            stream,
            406,
            "Not Acceptable",
            &[("Content-Type", "application/json")],
            b"{\"error\":\"GET /mcp requires Accept: text/event-stream\"}",
        )
        .await;
        return;
    }

    let hdrs = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nMCP-Protocol-Version: {MCP_LATEST_PROTOCOL_VERSION}\r\n\r\n: connected\n\n"
    );
    if stream.write_all(hdrs.as_bytes()).await.is_err() {
        return;
    }
    let _ = stream.flush().await;

    let mut rx = shared.sse_tx.subscribe();
    let mut shutdown_rx = shared.shutdown_watch.subscribe();
    if *shutdown_rx.borrow() {
        return;
    }
    let mut keepalive = tokio::time::interval(Duration::from_secs(20));
    keepalive.tick().await;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            msg = rx.recv() => {
                match msg {
                    Ok(payload) => {
                        let frame = format!("event: message\ndata: {payload}\n\n");
                        if stream.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                        let _ = stream.flush().await;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = keepalive.tick() => {
                if stream.write_all(b": keepalive\n\n").await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
            }
        }
    }
}

async fn handle_delete_mcp(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
) {
    if let Some(sid) = req.headers.get("mcp-session-id") {
        shared.clients.lock().await.remove(sid);
    }
    write_http_response(stream, 204, "No Content", &[], b"").await;
}

fn http_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    }
}
