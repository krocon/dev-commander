//! Raw HTTP/1.1 response I/O of the IDE MCP server.

use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// How long a rejected connection is kept open to discard what the client still sends.
const REJECT_LINGER_TIMEOUT: Duration = Duration::from_secs(1);
/// Upper bound of discarded bytes; this path handles hostile input.
const REJECT_LINGER_MAX_BYTES: usize = 256 * 1024;

pub(super) async fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut header_buf = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        header_buf.push_str(k);
        header_buf.push_str(": ");
        header_buf.push_str(v);
        header_buf.push_str("\r\n");
    }
    header_buf.push_str("\r\n");
    let _ = stream.write_all(header_buf.as_bytes()).await;
    if !body.is_empty() {
        let _ = stream.write_all(body).await;
    }
    let _ = stream.flush().await;
}

/// Closes a connection whose request was rejected before it was read completely.
///
/// Dropping a socket that still has unread bytes in its receive buffer makes the OS send a reset
/// instead of an orderly close. On Windows the peer then loses the error response it has not read
/// yet and sees `ConnectionReset` instead of the `414`/`431`. So finish our side first, then
/// discard what the client sends until it closes - bounded in time and volume.
pub(super) async fn linger_after_rejection(stream: &mut TcpStream) {
    let _ = stream.shutdown().await;
    let deadline = tokio::time::Instant::now() + REJECT_LINGER_TIMEOUT;
    let mut discarded = 0usize;
    let mut buf = [0u8; 4096];
    while discarded < REJECT_LINGER_MAX_BYTES {
        match tokio::time::timeout_at(deadline, stream.read(&mut buf)).await {
            Ok(Ok(n)) if n > 0 => discarded += n,
            _ => break,
        }
    }
}
