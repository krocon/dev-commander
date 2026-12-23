use super::transport::{parse_and_validate_http_url, urls_same_origin};
use super::*;
use crate::models::{HttpHeader, HttpMethod, HttpTimingBreakdown};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn parses_urls_and_validates_origins() {
    let a =
        parse_and_validate_http_url("http://127.0.0.1:8080/api/v1/items?a=1#sec").expect("url a");
    let b = parse_and_validate_http_url("http://127.0.0.1:8080/other").expect("url b");
    let c = parse_and_validate_http_url("http://127.0.0.1:9090/other").expect("url c");
    assert!(urls_same_origin(&a, &b));
    assert!(!urls_same_origin(&a, &c));
    assert!(parse_and_validate_http_url("ftp://example.com/file").is_err());
    assert!(parse_and_validate_http_url("example.com/no-scheme").is_err());
}

#[test]
fn parses_set_cookie_attributes() {
    let cookie = parse_set_cookie(
        "session_id=abc123; Domain=example.com; Path=/; Max-Age=3600; HttpOnly; Secure; SameSite=Lax",
    )
    .expect("cookie");
    assert_eq!(cookie.name, "session_id");
    assert_eq!(cookie.value, "abc123");
    assert_eq!(cookie.domain.as_deref(), Some("example.com"));
    assert_eq!(cookie.path.as_deref(), Some("/"));
    assert_eq!(cookie.max_age, Some(3600));
    assert!(cookie.http_only);
    assert!(cookie.secure);
    assert_eq!(cookie.same_site.as_deref(), Some("Lax"));
}

#[test]
fn evaluates_status_jsonpath_header_and_regex_assertions() {
    let resp = HttpResponseData {
        status: 200,
        status_text: "OK".to_owned(),
        http_version: "HTTP/1.1".to_owned(),
        final_url: "http://127.0.0.1/api".to_owned(),
        headers: vec![HttpHeader::new(
            "Content-Type",
            "application/json; charset=utf-8",
        )],
        cookies: Vec::new(),
        body: r#"{"ok":true,"items":[{"id":1,"name":"alpha"},{"id":2,"name":"beta"}]}"#.to_owned(),
        content_type: Some("application/json; charset=utf-8".to_owned()),
        is_json: true,
        is_binary: false,
        headers_size_bytes: 40,
        body_size_bytes: 70,
        total_size_bytes: 110,
        redirect_count: 0,
        timing: HttpTimingBreakdown {
            total_ms: 12,
            ..HttpTimingBreakdown::default()
        },
        assertions: Vec::new(),
        saved_output_path: None,
        raw_body_bytes: None,
    };

    let results = evaluate_assertions(
        &resp,
        &[
            "status == 200".to_owned(),
            "body.ok == true".to_owned(),
            "body.items.length > 0".to_owned(),
            "body.items[1].name == \"beta\"".to_owned(),
            "header.Content-Type contains application/json".to_owned(),
            "body.items[0].name matches ^alp".to_owned(),
            "body.ok exists".to_owned(),
            "status == 404".to_owned(),
        ],
    );

    assert_eq!(results.len(), 8);
    assert!(results[0].passed);
    assert!(results[1].passed);
    assert!(results[2].passed);
    assert!(results[3].passed);
    assert!(results[4].passed);
    assert!(results[5].passed);
    assert!(results[6].passed);
    assert!(!results[7].passed);
}

#[test]
fn persists_redacted_history_atomically_and_supports_search() {
    let dir = TempDir::new().expect("temp dir");
    let store = HttpHistoryStore::new(dir.path().join(HISTORY_FILE_NAME));

    let mut req = HttpRequestBlock::new(
        HttpMethod::Post,
        "http://127.0.0.1:3000/auth?key=supersecret123",
    );
    req.name = Some("login".to_owned());
    req.headers
        .push(HttpHeader::new("Authorization", "Bearer my-jwt-token"));
    req.headers
        .push(HttpHeader::new("Cookie", "sid=cookie-secret"));

    let resp = HttpResponseData {
        status: 201,
        status_text: "Created".to_owned(),
        http_version: "HTTP/1.1".to_owned(),
        final_url: req.url.clone(),
        headers: vec![HttpHeader::new(
            "Set-Cookie",
            "session=raw-cookie-val; HttpOnly",
        )],
        cookies: Vec::new(),
        body: r#"{"ok":true}"#.to_owned(),
        content_type: Some("application/json".to_owned()),
        is_json: true,
        is_binary: false,
        headers_size_bytes: 32,
        body_size_bytes: 11,
        total_size_bytes: 43,
        redirect_count: 0,
        timing: HttpTimingBreakdown {
            total_ms: 15,
            ..HttpTimingBreakdown::default()
        },
        assertions: Vec::new(),
        saved_output_path: None,
        raw_body_bytes: None,
    };

    let entry = store
        .record(&req, &resp, Some("dev"), &["supersecret123".to_owned()])
        .expect("record history");
    assert!(!entry.url.contains("supersecret123"));
    assert_eq!(entry.request_headers[0].value, "Bearer [REDACTED]");
    assert_eq!(entry.request_headers[1].value, "sid=[REDACTED]");
    assert_eq!(
        entry.response_headers[0].value,
        "session=[REDACTED]; HttpOnly"
    );

    let raw_file = std::fs::read_to_string(store.path()).expect("read history file");
    assert!(!raw_file.contains("my-jwt-token"));
    assert!(!raw_file.contains("cookie-secret"));
    assert!(!raw_file.contains("raw-cookie-val"));
    assert!(!raw_file.contains("supersecret123"));

    let found = store.search("login").expect("search");
    assert_eq!(found.len(), 1);
    assert!(store.delete(&entry.id).expect("delete"));
    assert!(store.load().expect("load empty").is_empty());
}

#[test]
fn confines_file_directives_to_base_dir() {
    let base = TempDir::new().expect("base dir");
    assert!(
        resolve_confined_directive_path("../outside.json", Some(&base.path().to_string_lossy()))
            .is_err()
    );
    assert!(
        resolve_confined_directive_path("/etc/passwd", Some(&base.path().to_string_lossy()))
            .is_err()
    );
    assert!(
        resolve_confined_directive_path("./payload.json", Some(&base.path().to_string_lossy()))
            .is_ok()
    );
}

#[tokio::test]
async fn handles_302_redirect_with_html_body_cookies_basic_auth_and_binary_downloads() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let binary_payload: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0xFF, 0x00, 0xAB,
    ];
    let bin_for_server = binary_payload.clone();

    let server = tokio::spawn(async move {
        for _ in 0..5 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let mut req_buf = vec![0u8; 4096];
            let n = sock.read(&mut req_buf).await.unwrap_or(0);
            let req_str = String::from_utf8_lossy(&req_buf[..n]);
            let first_line = req_str.lines().next().unwrap_or("");

            if first_line.starts_with("POST /submit ") {
                let html = "<html><body>Found -> /done</body></html>";
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: /done\r\nSet-Cookie: sid=live42; Path=/\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                    html.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            } else if first_line.starts_with("GET /done ") {
                let has_cookie = req_str.to_ascii_lowercase().contains("cookie: sid=live42");
                let body = format!(r#"{{"method":"GET","cookie":{has_cookie}}}"#);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            } else if first_line.starts_with("GET /basic ") {
                let has_basic = req_str.lines().any(|l| {
                    l.to_ascii_lowercase().starts_with("authorization:")
                        && l.contains("Basic YWRtaW46c2VjcmV0")
                });
                let body = format!(r#"{{"basicOk":{has_basic}}}"#);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            } else if first_line.starts_with("GET /binary ") {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bin_for_server.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&bin_for_server).await;
            } else if first_line.starts_with("GET /oversize ") {
                let big = vec![b'x'; 2048];
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    big.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&big).await;
            }
            let _ = sock.shutdown().await;
        }
    });

    let mut client = HttpClient::new();
    let base_url = format!("http://{addr}");

    // 1. 302 redirect with HTML body switches POST -> GET and persists Set-Cookie into Jar.
    let mut post_req = HttpRequestBlock::new(HttpMethod::Post, format!("{base_url}/submit"));
    post_req.body = Some("payload=1".to_owned());
    let resp1 = client
        .execute_request(
            &post_req,
            &BTreeMap::new(),
            &HttpEnvConfig::default(),
            &HttpExecutionOptions::default(),
        )
        .await
        .expect("302 redirect with HTML body must succeed");
    assert_eq!(resp1.status, 200);
    assert_eq!(resp1.redirect_count, 1);
    assert!(resp1.body.contains("\"method\":\"GET\""));
    assert!(resp1.body.contains("\"cookie\":true"));

    // 2. URL embedded Basic Auth (`admin:secret@host`) is sent properly.
    let auth_req =
        HttpRequestBlock::new(HttpMethod::Get, format!("http://admin:secret@{addr}/basic"));
    let resp2 = send_http_request(&auth_req, &HttpExecutionOptions::default())
        .await
        .expect("basic auth");
    assert!(resp2.body.contains("\"basicOk\":true"));

    // 3. Binary response saves exact unmodified bytes via `>> ./out.png`.
    let dir = TempDir::new().expect("dir");
    let mut bin_req = HttpRequestBlock::new(HttpMethod::Get, format!("{base_url}/binary"));
    bin_req.output_file = Some("./out.png".to_owned());
    let opts = HttpExecutionOptions {
        base_dir: Some(dir.path().to_string_lossy().into_owned()),
        ..HttpExecutionOptions::default()
    };
    let resp3 = client
        .execute_request(&bin_req, &BTreeMap::new(), &HttpEnvConfig::default(), &opts)
        .await
        .expect("binary download");
    assert!(resp3.is_binary);
    let saved = std::fs::read(dir.path().join("out.png")).expect("read saved png");
    assert_eq!(saved, binary_payload);

    // 4. Streaming `max_response_bytes` rejects oversized response cleanly.
    let big_req = HttpRequestBlock::new(HttpMethod::Get, format!("{base_url}/oversize"));
    let tiny_opts = HttpExecutionOptions {
        max_response_bytes: 256,
        ..HttpExecutionOptions::default()
    };
    assert!(send_http_request(&big_req, &tiny_opts).await.is_err());

    server.abort();
}
