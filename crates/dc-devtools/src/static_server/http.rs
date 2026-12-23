use super::assets::{
    PathResolution, PathResolutionError, inject_live_reload_html, parse_byte_range,
    resolve_mime_type, resolve_safe_path,
};
use super::{LIVE_RELOAD_ENDPOINT, ServerState};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::broadcast;

const MAX_REQUEST_HEADER_BYTES: usize = 16 * 1024;
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_secs(5);
const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const MAX_HTML_INJECT_BYTES: u64 = 8 * 1024 * 1024;
const SSE_HEARTBEAT_SECS: u64 = 15;

pub(super) async fn handle_connection(
    mut stream: TcpStream,
    state: Arc<ServerState>,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let read_result = tokio::time::timeout(CONNECTION_READ_TIMEOUT, async {
        loop {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= MAX_REQUEST_HEADER_BYTES {
                break;
            }
        }
        Ok::<(), std::io::Error>(())
    })
    .await;

    if read_result.is_err() || buf.is_empty() {
        return Ok(());
    }
    if buf.len() >= MAX_REQUEST_HEADER_BYTES && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        return write_simple_response(
            &mut stream,
            "431 Request Header Fields Too Large",
            "Request headers too large",
            false,
        )
        .await;
    }

    let request_text = String::from_utf8_lossy(&buf);
    let mut lines = request_text.lines();
    let Some(first_line) = lines.next() else {
        return write_simple_response(&mut stream, "400 Bad Request", "Empty request", false).await;
    };
    let mut parts = first_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return write_simple_response(
            &mut stream,
            "400 Bad Request",
            "Malformed HTTP request line",
            false,
        )
        .await;
    };

    if !version.starts_with("HTTP/1.") {
        return write_simple_response(
            &mut stream,
            "505 HTTP Version Not Supported",
            "Only HTTP/1.x is supported",
            false,
        )
        .await;
    }

    let mut range_header: Option<String> = None;
    for header_line in lines {
        if header_line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = header_line.split_once(':')
            && k.trim().eq_ignore_ascii_case("range")
        {
            range_header = Some(v.trim().to_owned());
        }
    }

    let is_head = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            return write_simple_response(
                &mut stream,
                "405 Method Not Allowed",
                "Method not allowed",
                false,
            )
            .await;
        }
    };

    // Real SSE Live-Reload stream endpoint (`/___dc_live_reload`).
    let req_path_only = target.split(['?', '#']).next().unwrap_or(target);
    if req_path_only == LIVE_RELOAD_ENDPOINT {
        return handle_sse_live_reload(stream, &state, is_head).await;
    }

    let root = state.canonical_root.clone();
    let target_owned = target.to_owned();
    let index_file = state.index_file.clone();

    let resolved =
        tokio::task::spawn_blocking(move || resolve_safe_path(&root, &target_owned, &index_file))
            .await;

    let file_path = match resolved {
        Ok(Ok(PathResolution::File(path))) => path,
        Ok(Ok(PathResolution::Redirect(location))) => {
            let header = format!(
                "HTTP/1.1 301 Moved Permanently\r\nLocation: {location}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes()).await?;
            return stream.flush().await;
        }
        Ok(Err(PathResolutionError::BadRequest)) => {
            return write_simple_response(&mut stream, "400 Bad Request", "Bad Request", is_head)
                .await;
        }
        Ok(Err(PathResolutionError::Forbidden)) => {
            return write_simple_response(&mut stream, "403 Forbidden", "Forbidden", is_head).await;
        }
        Ok(Err(PathResolutionError::NotFound)) => {
            return write_simple_response(&mut stream, "404 Not Found", "Not Found", is_head).await;
        }
        Err(_) => {
            return write_simple_response(
                &mut stream,
                "500 Internal Server Error",
                "Internal Server Error",
                is_head,
            )
            .await;
        }
    };

    let Ok(meta) = tokio::fs::metadata(&file_path).await else {
        return write_simple_response(&mut stream, "404 Not Found", "Not Found", is_head).await;
    };
    let file_len = meta.len();
    if file_len > state.max_file_bytes {
        return write_simple_response(
            &mut stream,
            "413 Payload Too Large",
            "Static preview asset exceeds size limit",
            is_head,
        )
        .await;
    }

    let mime = resolve_mime_type(&file_path);

    // HTML live-reload injection (bounded to MAX_HTML_INJECT_BYTES).
    if state.inject_live_reload
        && mime == "text/html; charset=utf-8"
        && range_header.is_none()
        && file_len <= MAX_HTML_INJECT_BYTES
    {
        let Ok(raw_bytes) = tokio::fs::read(&file_path).await else {
            return write_simple_response(&mut stream, "404 Not Found", "Not Found", is_head).await;
        };
        let body = inject_live_reload_html(&raw_bytes);
        return write_response(&mut stream, "200 OK", mime, &body, is_head).await;
    }

    // Stream file asynchronously via `tokio::fs::File` with optional HTTP `Range` support!
    let range = match parse_byte_range(range_header.as_deref(), file_len) {
        Ok(r) => r,
        Err(()) => {
            let header = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{file_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes()).await?;
            return stream.flush().await;
        }
    };

    let (status_line, start_offset, bytes_to_send, extra_range_header) = match range {
        Some((start, end)) => (
            "206 Partial Content",
            start,
            end - start + 1,
            format!("Content-Range: bytes {start}-{end}/{file_len}\r\n"),
        ),
        None => ("200 OK", 0, file_len, String::new()),
    };

    let header = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: {mime}\r\nContent-Length: {bytes_to_send}\r\nAccept-Ranges: bytes\r\n{extra_range_header}Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes()).await?;

    if !is_head && bytes_to_send > 0 {
        let mut file = tokio::fs::File::open(&file_path).await?;
        if start_offset > 0 {
            file.seek(std::io::SeekFrom::Start(start_offset)).await?;
        }
        let mut remaining = bytes_to_send;
        let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = file.read(&mut buf[..to_read]).await?;
            if n == 0 {
                break;
            }
            stream.write_all(&buf[..n]).await?;
            remaining = remaining.saturating_sub(n as u64);
        }
    }
    stream.flush().await
}

async fn handle_sse_live_reload(
    mut stream: TcpStream,
    state: &ServerState,
    is_head: bool,
) -> std::io::Result<()> {
    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-store\r\nConnection: keep-alive\r\nX-Content-Type-Options: nosniff\r\n\r\n";
    stream.write_all(header.as_bytes()).await?;
    stream.flush().await?;
    if is_head {
        return Ok(());
    }

    stream.write_all(b": dc-live-reload connected\n\n").await?;
    stream.flush().await?;

    let mut rx = state.reload_tx.subscribe();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(SSE_HEARTBEAT_SECS));
    heartbeat.tick().await;

    loop {
        tokio::select! {
            recv = rx.recv() => {
                match recv {
                    Ok(ev) => {
                        let json = serde_json::to_string(&ev).unwrap_or_else(|_| r#"{"kind":"full","path":""}"#.to_owned());
                        let frame = format!("event: reload\ndata: {json}\n\n");
                        if stream.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                        if stream.flush().await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        if stream.write_all(b"event: reload\ndata: {\"kind\":\"full\",\"path\":\"\"}\n\n").await.is_err() {
                            break;
                        }
                        let _ = stream.flush().await;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = heartbeat.tick() => {
                if stream.write_all(b": keepalive\n\n").await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
            }
        }
    }
    Ok(())
}

async fn write_simple_response(
    stream: &mut TcpStream,
    status: &str,
    message: &str,
    is_head: bool,
) -> std::io::Result<()> {
    write_response(
        stream,
        status,
        "text/plain; charset=utf-8",
        message.as_bytes(),
        is_head,
    )
    .await
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    is_head: bool,
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !is_head {
        stream.write_all(body).await?;
    }
    stream.flush().await
}
