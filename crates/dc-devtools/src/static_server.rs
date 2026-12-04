use dc_core::{DcError, DcErrorCode, DcResult};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

const MAX_REQUEST_HEADER_BYTES: usize = 16 * 1024;
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// HTML comment & script hook injected when `inject_live_reload` is enabled.
pub const LIVE_RELOAD_COMMENT: &str = "<!-- dc-live-reload: active -->";
const LIVE_RELOAD_SNIPPET: &str = "\n<!-- dc-live-reload: active -->\n<script data-dc-live-reload=\"true\">/* Dev Commander Live Reload */</script>\n";

/// Configuration for [`StaticPreviewServer`].
#[derive(Debug, Clone)]
pub struct StaticServerConfig {
    pub root_dir: PathBuf,
    /// Loopback TCP port (`0` selects an OS-assigned ephemeral port).
    pub port: u16,
    /// Inject a live-reload hook comment/script into served HTML documents.
    pub inject_live_reload: bool,
    /// Default file served for directory requests (defaults to `"index.html"`).
    pub index_file: String,
}

impl StaticServerConfig {
    #[must_use]
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            port: 0,
            inject_live_reload: true,
            index_file: "index.html".to_owned(),
        }
    }
}

#[derive(Debug)]
struct ServerState {
    canonical_root: PathBuf,
    inject_live_reload: bool,
    index_file: String,
}

/// Lightweight loopback-only (`127.0.0.1`) HTTP/1.1 static file server for Live Preview.
pub struct StaticPreviewServer {
    addr: SocketAddr,
    root_dir: PathBuf,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
}

impl StaticPreviewServer {
    /// Binds to `127.0.0.1:<port>` and spawns the async accept loop.
    pub async fn start(config: StaticServerConfig) -> DcResult<Self> {
        let root_dir_for_check = config.root_dir.clone();
        let canonical_root = tokio::task::spawn_blocking(move || -> DcResult<PathBuf> {
            let meta = std::fs::metadata(&root_dir_for_check)
                .map_err(|err| DcError::from_io(err, &root_dir_for_check))?;
            if !meta.is_dir() {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Static preview root must be a directory",
                    &root_dir_for_check,
                ));
            }
            std::fs::canonicalize(&root_dir_for_check)
                .map_err(|err| DcError::from_io(err, &root_dir_for_check))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join failed: {err}")))??;

        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), config.port);
        let listener = TcpListener::bind(bind_addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind static preview server on {bind_addr}: {err}"),
            )
        })?;
        let local_addr = listener.local_addr().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to inspect static preview socket address: {err}"),
            )
        })?;

        let state = Arc::new(ServerState {
            canonical_root: canonical_root.clone(),
            inject_live_reload: config.inject_live_reload,
            index_file: config.index_file,
        });

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let join_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let conn_state = Arc::clone(&state);
                                tokio::spawn(async move {
                                    let _ = handle_connection(stream, conn_state).await;
                                });
                            }
                            Err(_) => {
                                break;
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            addr: local_addr,
            root_dir: canonical_root,
            shutdown_tx: Some(shutdown_tx),
            join_handle: Some(join_handle),
        })
    }

    /// Returns the bound loopback socket address (`127.0.0.1:<port>`).
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Returns the base HTTP URL for the running loopback preview server.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }

    /// Returns the canonicalized root directory served by this instance.
    #[must_use]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Gracefully stops the listener task and waits for it to exit.
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.await;
        }
    }
}

impl Drop for StaticPreviewServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            handle.abort();
        }
    }
}

/// Resolves the HTTP `Content-Type` header for a static asset path.
#[must_use]
pub fn resolve_mime_type(path: &Path) -> &'static str {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return "application/octet-stream";
    };
    match ext.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" | "map" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        "xml" => "application/xml; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Injects the live-reload script comment into an HTML byte buffer.
#[must_use]
pub fn inject_live_reload_html(raw: &[u8]) -> Vec<u8> {
    let Ok(html) = std::str::from_utf8(raw) else {
        return raw.to_vec();
    };
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + LIVE_RELOAD_SNIPPET.len());
        out.push_str(&html[..pos]);
        out.push_str(LIVE_RELOAD_SNIPPET);
        out.push_str(&html[pos..]);
        out.into_bytes()
    } else {
        let mut out = String::with_capacity(html.len() + LIVE_RELOAD_SNIPPET.len());
        out.push_str(html);
        out.push_str(LIVE_RELOAD_SNIPPET);
        out.into_bytes()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PathResolutionError {
    BadRequest,
    Forbidden,
    NotFound,
}

/// Safely resolves an HTTP request target against `canonical_root`, rejecting any traversal.
fn resolve_safe_path(
    canonical_root: &Path,
    request_target: &str,
    index_file: &str,
) -> Result<PathBuf, PathResolutionError> {
    let raw_path = request_target
        .split(['?', '#'])
        .next()
        .unwrap_or(request_target);
    if !raw_path.starts_with('/') {
        return Err(PathResolutionError::BadRequest);
    }
    if raw_path.contains('\\') || raw_path.contains('\0') {
        return Err(PathResolutionError::Forbidden);
    }

    let decoded = percent_decode(raw_path).ok_or(PathResolutionError::BadRequest)?;
    if decoded.contains('\\') || decoded.contains('\0') {
        return Err(PathResolutionError::Forbidden);
    }

    let mut candidate = canonical_root.to_path_buf();
    for segment in decoded.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(PathResolutionError::Forbidden);
        }
        let seg_path = Path::new(segment);
        let mut comps = seg_path.components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(os_seg)), None) => candidate.push(os_seg),
            _ => return Err(PathResolutionError::Forbidden),
        }
    }

    if candidate.is_dir() {
        candidate.push(index_file);
    }

    let canonical_target = match std::fs::canonicalize(&candidate) {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(PathResolutionError::NotFound);
        }
        Err(_) => return Err(PathResolutionError::Forbidden),
    };

    if !canonical_target.starts_with(canonical_root) {
        return Err(PathResolutionError::Forbidden);
    }
    if !canonical_target.is_file() {
        return Err(PathResolutionError::NotFound);
    }

    Ok(canonical_target)
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            let decoded = (hi << 4) | lo;
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

async fn handle_connection(mut stream: TcpStream, state: Arc<ServerState>) -> std::io::Result<()> {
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
    let Some(first_line) = request_text.lines().next() else {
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

    let root = state.canonical_root.clone();
    let target_owned = target.to_owned();
    let index_file = state.index_file.clone();
    let inject_live_reload = state.inject_live_reload;

    let served = tokio::task::spawn_blocking(move || {
        let resolved = resolve_safe_path(&root, &target_owned, &index_file)?;
        let mime = resolve_mime_type(&resolved);
        let raw_bytes = std::fs::read(&resolved).map_err(|_| PathResolutionError::NotFound)?;
        let body = if inject_live_reload && mime == "text/html; charset=utf-8" {
            inject_live_reload_html(&raw_bytes)
        } else {
            raw_bytes
        };
        Ok::<(&'static str, Vec<u8>), PathResolutionError>((mime, body))
    })
    .await;

    match served {
        Ok(Ok((mime, body))) => write_response(&mut stream, "200 OK", mime, &body, is_head).await,
        Ok(Err(PathResolutionError::BadRequest)) => {
            write_simple_response(&mut stream, "400 Bad Request", "Bad Request", is_head).await
        }
        Ok(Err(PathResolutionError::Forbidden)) => {
            write_simple_response(&mut stream, "403 Forbidden", "Forbidden", is_head).await
        }
        Ok(Err(PathResolutionError::NotFound)) => {
            write_simple_response(&mut stream, "404 Not Found", "Not Found", is_head).await
        }
        Err(_) => {
            write_simple_response(
                &mut stream,
                "500 Internal Server Error",
                "Internal Server Error",
                is_head,
            )
            .await
        }
    }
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
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !is_head {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn raw_http_request(addr: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr)
            .await
            .expect("connect loopback preview server");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write HTTP request");
        stream.flush().await.expect("flush request");

        let mut buf = Vec::new();
        stream
            .read_to_end(&mut buf)
            .await
            .expect("read HTTP response");
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[test]
    fn resolves_expected_mime_types() {
        assert_eq!(
            resolve_mime_type(Path::new("index.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            resolve_mime_type(Path::new("styles.css")),
            "text/css; charset=utf-8"
        );
        assert_eq!(
            resolve_mime_type(Path::new("app.js")),
            "application/javascript; charset=utf-8"
        );
        assert_eq!(resolve_mime_type(Path::new("icon.svg")), "image/svg+xml");
        assert_eq!(
            resolve_mime_type(Path::new("manifest.json")),
            "application/json; charset=utf-8"
        );
        assert_eq!(resolve_mime_type(Path::new("logo.png")), "image/png");
    }

    #[tokio::test]
    async fn serves_html_css_svg_json_and_blocks_path_traversal_on_loopback() {
        let outer = TempDir::new().expect("create outer tempdir");
        let secret_path = outer.path().join("secret.txt");
        std::fs::write(&secret_path, "TOP_SECRET_DO_NOT_LEAK").expect("write secret outside root");

        let web_root = outer.path().join("public");
        std::fs::create_dir_all(web_root.join("assets")).expect("create public/assets");
        std::fs::write(
            web_root.join("index.html"),
            "<!doctype html><html><body><h1>Hello Preview</h1></body></html>",
        )
        .expect("write index.html");
        std::fs::write(
            web_root.join("assets/styles.css"),
            "body { color: var(--dc-text-primary); }",
        )
        .expect("write styles.css");
        std::fs::write(
            web_root.join("assets/logo.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"></svg>",
        )
        .expect("write logo.svg");
        std::fs::write(web_root.join("data.json"), r#"{"ok":true}"#).expect("write data.json");

        let server = StaticPreviewServer::start(StaticServerConfig::new(&web_root))
            .await
            .expect("start static preview server");
        assert!(server.addr().ip().is_loopback());

        // 1. Directory root resolves index.html with injected live-reload comment
        let html_resp =
            raw_http_request(server.addr(), "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(html_resp.starts_with("HTTP/1.1 200 OK\r\n"), "{html_resp}");
        assert!(html_resp.contains("Content-Type: text/html; charset=utf-8\r\n"));
        assert!(html_resp.contains("<h1>Hello Preview</h1>"));
        assert!(html_resp.contains(LIVE_RELOAD_COMMENT));

        // 2. CSS file served with text/css and no HTML injection
        let css_resp = raw_http_request(
            server.addr(),
            "GET /assets/styles.css?v=123 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(css_resp.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(css_resp.contains("Content-Type: text/css; charset=utf-8\r\n"));
        assert!(css_resp.contains("var(--dc-text-primary)"));
        assert!(!css_resp.contains(LIVE_RELOAD_COMMENT));

        // 3. SVG & JSON MIME types
        let svg_resp = raw_http_request(
            server.addr(),
            "GET /assets/logo.svg HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(svg_resp.contains("Content-Type: image/svg+xml\r\n"));

        let json_resp = raw_http_request(
            server.addr(),
            "GET /data.json HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(json_resp.contains("Content-Type: application/json; charset=utf-8\r\n"));

        // 4. HEAD returns headers with empty body
        let head_resp = raw_http_request(
            server.addr(),
            "HEAD /data.json HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(head_resp.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(!head_resp.contains(r#"{"ok":true}"#));

        // 5. Path traversal attempts MUST be rejected with 403 and NEVER leak secret.txt
        for attack in [
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/assets/../../secret.txt",
            "/..\\secret.txt",
            "/%2e%2e%2fsecret.txt",
        ] {
            let resp = raw_http_request(
                server.addr(),
                &format!("GET {attack} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            )
            .await;
            assert!(
                resp.starts_with("HTTP/1.1 403 Forbidden\r\n"),
                "Expected 403 for traversal '{attack}', got: {resp}"
            );
            assert!(
                !resp.contains("TOP_SECRET_DO_NOT_LEAK"),
                "Leaked parent file on '{attack}'"
            );
        }

        // 6. Missing asset -> 404, non-GET method -> 405
        let missing = raw_http_request(
            server.addr(),
            "GET /does-not-exist.js HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(missing.starts_with("HTTP/1.1 404 Not Found\r\n"));

        let post = raw_http_request(
            server.addr(),
            "POST /index.html HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(post.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));

        server.shutdown().await;
    }

    #[tokio::test]
    async fn disables_live_reload_injection_when_configured_off() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(
            dir.path().join("index.html"),
            "<html><body>Plain</body></html>",
        )
        .expect("write html");
        let mut cfg = StaticServerConfig::new(dir.path());
        cfg.inject_live_reload = false;
        let server = StaticPreviewServer::start(cfg).await.expect("start server");

        let resp = raw_http_request(
            server.addr(),
            "GET /index.html HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(!resp.contains(LIVE_RELOAD_COMMENT));
        assert!(resp.ends_with("<html><body>Plain</body></html>"));

        server.shutdown().await;
    }

    #[tokio::test]
    async fn rejects_non_directory_root_and_symlink_escapes() {
        let outer = TempDir::new().expect("outer tempdir");
        let file_path = outer.path().join("not-a-dir.txt");
        std::fs::write(&file_path, "secret").expect("write file");

        let start_err = StaticPreviewServer::start(StaticServerConfig::new(&file_path)).await;
        assert!(start_err.is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let web_root = outer.path().join("web");
            std::fs::create_dir_all(&web_root).expect("create web root");
            symlink(&file_path, web_root.join("escape.txt")).expect("create escape symlink");

            let server = StaticPreviewServer::start(StaticServerConfig::new(&web_root))
                .await
                .expect("start server");
            let resp = raw_http_request(
                server.addr(),
                "GET /escape.txt HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await;
            assert!(resp.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{resp}");
            assert!(!resp.contains("secret"));
            server.shutdown().await;
        }
    }
}
