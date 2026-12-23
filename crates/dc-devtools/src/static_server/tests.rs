use super::{LIVE_RELOAD_COMMENT, StaticPreviewServer, StaticServerConfig, resolve_mime_type};
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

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

    // 1. Directory root resolves index.html with real EventSource live-reload script
    let html_resp =
        raw_http_request(server.addr(), "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
    assert!(html_resp.starts_with("HTTP/1.1 200 OK\r\n"), "{html_resp}");
    assert!(html_resp.contains("Content-Type: text/html; charset=utf-8\r\n"));
    assert!(html_resp.contains("<h1>Hello Preview</h1>"));
    assert!(html_resp.contains(LIVE_RELOAD_COMMENT));
    assert!(html_resp.contains("new EventSource('/___dc_live_reload')"));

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
async fn streams_range_requests_redirects_subdirs_and_emits_sse_live_reload() {
    let dir = TempDir::new().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("docs")).expect("create docs subdir");
    std::fs::write(dir.path().join("docs/index.html"), "<h1>Docs</h1>").expect("write docs");
    std::fs::write(dir.path().join("video.bin"), "0123456789ABCDEF").expect("write bin");
    std::fs::write(dir.path().join("style.css"), "body { color: red; }").expect("write css");

    let server = StaticPreviewServer::start(StaticServerConfig::new(dir.path()))
        .await
        .expect("start server");

    // 1. Subdir without trailing slash returns 301 redirect to `/docs/` preserving query string.
    let redir = raw_http_request(
        server.addr(),
        "GET /docs?tab=api HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
    )
    .await;
    assert!(
        redir.starts_with("HTTP/1.1 301 Moved Permanently\r\n"),
        "Expected 301 redirect, got: {redir}"
    );
    assert!(redir.contains("Location: /docs/?tab=api\r\n"), "{redir}");

    // 2. HTTP Range request returns 206 Partial Content with exact byte slice.
    let partial = raw_http_request(
        server.addr(),
        "GET /video.bin HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=4-9\r\n\r\n",
    )
    .await;
    assert!(
        partial.starts_with("HTTP/1.1 206 Partial Content\r\n"),
        "{partial}"
    );
    assert!(partial.contains("Content-Range: bytes 4-9/16\r\n"));
    assert!(partial.ends_with("456789"), "{partial}");

    // 3. Invalid Range returns 416 Range Not Satisfiable.
    let invalid_range = raw_http_request(
        server.addr(),
        "GET /video.bin HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=50-60\r\n\r\n",
    )
    .await;
    assert!(
        invalid_range.starts_with("HTTP/1.1 416 Range Not Satisfiable\r\n"),
        "{invalid_range}"
    );

    // 4. Real SSE Live-Reload stream emits `event: reload` on file modification!
    let mut sse = TcpStream::connect(server.addr())
        .await
        .expect("connect sse");
    sse.write_all(b"GET /___dc_live_reload HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .expect("write sse req");
    sse.flush().await.expect("flush sse req");

    let mut initial_buf = [0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(2), sse.read(&mut initial_buf))
        .await
        .expect("read initial sse timeout")
        .expect("read initial sse");
    let head = String::from_utf8_lossy(&initial_buf[..n]);
    assert!(head.contains("text/event-stream"), "{head}");

    // Modify a CSS file on disk to trigger real WorkspaceWatcher -> SSE broadcast!
    std::fs::write(dir.path().join("style.css"), "body { color: blue; }")
        .expect("modify style.css");

    let mut acc = String::new();
    let mut tmp = [0u8; 512];
    let received = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let m = sse.read(&mut tmp).await.expect("read sse event");
            if m == 0 {
                break;
            }
            acc.push_str(&String::from_utf8_lossy(&tmp[..m]));
            // The watcher may first deliver a late event for the fixture
            // files created above (seen on Windows); wait for the CSS one.
            if acc.contains("\"kind\":\"css\"") {
                break;
            }
        }
    })
    .await;
    assert!(
        received.is_ok() && acc.contains("event: reload") && acc.contains("\"kind\":\"css\""),
        "Expected SSE CSS live reload event on file write, got: {acc}"
    );

    drop(sse);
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
