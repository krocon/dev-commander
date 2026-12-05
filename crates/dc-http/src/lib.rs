//! Native Tauri-free HTTP, REST and GraphQL client engine for Dev Commander.
//!
//! Provides WebStorm/Visual Studio `.http` file parsing, public/private environment loading,
//! dynamic & chained variable interpolation, native Rust async HTTP/1.1, HTTP/2 & HTTPS
//! execution (`reqwest` + `rustls`) with compression & cookie jar, post-response assertions,
//! redacted persistent history, cURL importing, and multi-language snippet generation.

pub mod api_explorer;
pub mod client;
pub mod codegen;
pub mod env;
pub mod models;
pub mod parser;

pub use api_explorer::{
    ApiEndpointNode, ApiExplorerTree, ApiParameterSpec, ApiSpecKind,
    generate_http_request_for_endpoint, parse_graphql_schema, parse_openapi_json,
};

pub use client::{
    HISTORY_FILE_NAME, HttpClient, HttpCookieJar, HttpHistoryStore, build_redacted_history_entry,
    evaluate_assertions, new_cookie_jar, parse_set_cookie, send_http_request,
    send_http_request_with_jar,
};
pub use codegen::{encode_base64, generate_snippet, import_curl, import_curl_as_http};
pub use env::{
    ENV_FILE_NAME, InterpolationResult, PRIVATE_ENV_FILE_NAME, REDACTED_PLACEHOLDER,
    VariableContext, collect_secret_values, current_iso8601_utc, format_unix_secs_iso8601,
    generate_uuid_v4, interpolate_detailed, interpolate_request, interpolate_template,
    is_sensitive_header, json_value_to_string, load_dotenv, load_env_config, parse_dotenv,
    parse_env_json, redact_header_value, redact_headers, redact_secret_values, resolve_json_path,
    save_env_config,
};
pub use models::{
    CodeSnippetLanguage, DEFAULT_MAX_REDIRECTS, DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_TIMEOUT_MS,
    HttpAssertionResult, HttpCookie, HttpDocument, HttpEnvConfig, HttpExecutionOptions, HttpHeader,
    HttpHistoryEntry, HttpMethod, HttpQueryParam, HttpRequestBlock, HttpResponseData,
    HttpTimingBreakdown,
};
pub use parser::{
    build_effective_url, extract_query_params, format_request_as_http, parse_http_document,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::Duration;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_http_request_from_stream(stream: &mut tokio::net::TcpStream) -> String {
        let mut raw = Vec::new();
        let mut chunk = [0_u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;

        loop {
            let n = stream.read(&mut chunk).await.expect("read server socket");
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);

            if header_end.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let head_str = String::from_utf8_lossy(&raw[..pos]);
                for line in head_str.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_length = v.trim().parse::<usize>().unwrap_or(0);
                    }
                }
            }

            if let Some(h_end) = header_end
                && raw.len() >= h_end + content_length
            {
                break;
            }
        }

        String::from_utf8_lossy(&raw).into_owned()
    }

    async fn spawn_loopback_http_server() -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback listener");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let req_text = read_http_request_from_stream(&mut stream).await;
                    let (head_part, body_part) =
                        req_text.split_once("\r\n\r\n").unwrap_or((&req_text, ""));
                    let mut lines = head_part.lines();
                    let first_line = lines.next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let target = parts.next().unwrap_or("/");

                    let mut headers = BTreeMap::new();
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':') {
                            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                        }
                    }

                    let response_bytes: Vec<u8> = match (method, target) {
                        ("POST", "/auth/login") => {
                            if body_part.contains("dev-secret-pass") {
                                let json = r#"{"accessToken":"chained-jwt-777","user":{"id":42,"role":"admin"}}"#;
                                format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Trace: trace-login-1\r\nSet-Cookie: sid=topsecretcookie; Path=/; HttpOnly; Secure; SameSite=Strict\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                                    json.len()
                                )
                                .into_bytes()
                            } else {
                                b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 12\r\nConnection: close\r\n\r\nunauthorized".to_vec()
                            }
                        }
                        ("GET", "/api/items?page=1&limit=2") => {
                            let auth = headers
                                .get("authorization")
                                .map(String::as_str)
                                .unwrap_or("");
                            let trace = headers.get("x-prev-trace").map(String::as_str).unwrap_or("");
                            let client_id =
                                headers.get("x-client-id").map(String::as_str).unwrap_or("");

                            if auth == "Bearer chained-jwt-777"
                                && trace == "trace-login-1"
                                && client_id == "dc-ide-client"
                            {
                                // Return HTTP/1.1 chunked transfer-encoding across two chunks.
                                let chunk1 = r#"{"ok":true,"items":[{"id":1,"name":"Widget"},"#;
                                let chunk2 = r#"{"id":2,"name":"Gadget"}]}"#;
                                format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{chunk1}\r\n{:x}\r\n{chunk2}\r\n0\r\n\r\n",
                                    chunk1.len(),
                                    chunk2.len()
                                )
                                .into_bytes()
                            } else {
                                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\nConnection: close\r\n\r\nforbidden".to_vec()
                            }
                        }
                        ("POST", "/graphql") => {
                            let parsed: serde_json::Value =
                                serde_json::from_str(body_part).unwrap_or(serde_json::Value::Null);
                            let has_query = parsed.get("query").is_some();
                            let var_id = parsed
                                .get("variables")
                                .and_then(|v| v.get("id"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let json = format!(
                                r#"{{"data":{{"hasQuery":{has_query},"user":{{"id":"{var_id}","name":"Ada"}}}}}}"#
                            );
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                                json.len()
                            )
                            .into_bytes()
                        }
                        ("GET", "/redirect-start") => {
                            b"HTTP/1.1 302 Found\r\nLocation: /redirect-final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                        }
                        ("GET", "/redirect-final") => {
                            let json = r#"{"landed":true}"#;
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                                json.len()
                            )
                            .into_bytes()
                        }
                        ("GET", "/slow") => {
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                                .to_vec()
                        }
                        ("POST", "/echo") => {
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_part}",
                                body_part.len()
                            )
                            .into_bytes()
                        }
                        _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found".to_vec(),
                    };

                    let _ = stream.write_all(&response_bytes).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        (base_url, handle)
    }

    #[tokio::test]
    async fn full_loopback_workflow_parse_env_chaining_chunked_graphql_redirects_redaction_and_curl()
     {
        let (base_url, server_handle) = spawn_loopback_http_server().await;
        let dir = TempDir::new().expect("create temp workspace");

        // Write public + private environment files, .env, and external request body file.
        std::fs::write(
            dir.path().join(ENV_FILE_NAME),
            format!(
                r#"{{
                    "$shared": {{ "defaultLimit": 2 }},
                    "dev": {{ "host": "{base_url}", "password": "public-placeholder" }}
                }}"#
            ),
        )
        .expect("write public env");
        std::fs::write(
            dir.path().join(PRIVATE_ENV_FILE_NAME),
            r#"{ "dev": { "password": "dev-secret-pass" } }"#,
        )
        .expect("write private env");
        std::fs::write(dir.path().join(".env"), "CLIENT_ID=dc-ide-client\n").expect("write .env");
        std::fs::write(
            dir.path().join("login-payload.json"),
            r#"{"user":"alice","password":"{{password}}"}"#,
        )
        .expect("write login payload");

        let http_file = "\
@apiPrefix = /api

### 1. Login using external interpolated payload
# @name login
# @timeout 5000
# @assert status == 200
# @assert body.user.role == admin
POST {{host}}/auth/login
Content-Type: application/json

<@ ./login-payload.json

### 2. Fetch items with response chaining, multiline query, dotenv, and output file
# @name fetchItems
# @assert status == 200
# @assert body.items.length == 2
# @assert body.items[0].name == \"Widget\"
GET {{host}}{{apiPrefix}}/items
  ?page=1
  &limit={{defaultLimit}}
Authorization: Bearer {{login.response.body.accessToken}}
X-Prev-Trace: {{login.response.headers.X-Trace}}
X-Client-Id: {{$dotenv CLIENT_ID}}
X-Run-Id: {{$uuid}}

>>! ./saved-items.json

### 3. GraphQL query with variables
# @name getUser
# @assert status == 200
# @assert body.data.hasQuery == true
# @assert body.data.user.id == \"42\"
GRAPHQL {{host}}/graphql

query GetUser($id: ID!) {
  user(id: $id) {
    id
    name
  }
}

{
  \"id\": \"{{login.response.body.user.id}}\"
}

### 4. Follow redirect
GET {{host}}/redirect-start

### 5. Disable redirect
# @no-redirect
GET {{host}}/redirect-start
";

        let doc = parse_http_document(http_file);
        assert!(doc.warnings.is_empty(), "warnings: {:?}", doc.warnings);
        assert_eq!(doc.requests.len(), 5);
        assert_eq!(doc.requests[0].start_line, 8);
        assert_eq!(doc.requests[1].start_line, 18);

        let env_config = load_env_config(dir.path()).expect("load env");
        assert_eq!(env_config.secret_keys, vec!["password"]);

        let history_path = dir.path().join("history").join(HISTORY_FILE_NAME);
        let history_store = HttpHistoryStore::new(history_path.clone());
        let mut client = HttpClient::new().with_history(history_store.clone());

        let options = HttpExecutionOptions {
            environment: Some("dev".to_owned()),
            base_dir: Some(dir.path().to_string_lossy().into_owned()),
            ..HttpExecutionOptions::default()
        };

        // 1. Execute login POST
        let login_resp = client
            .execute_document_request(&doc, 0, &env_config, &options)
            .await
            .expect("execute login");
        assert_eq!(login_resp.status, 200);
        assert!(login_resp.is_json);
        assert_eq!(login_resp.cookies.len(), 1);
        assert_eq!(login_resp.cookies[0].name, "sid");
        assert!(login_resp.cookies[0].http_only);
        assert!(login_resp.cookies[0].secure);
        assert!(login_resp.assertions.iter().all(|a| a.passed));
        assert!(login_resp.timing.total_ms < 5_000);

        // 2. Execute chained GET (chunked transfer encoding + output file)
        let items_resp = client
            .execute_document_request(&doc, 1, &env_config, &options)
            .await
            .expect("execute chained items GET");
        assert_eq!(items_resp.status, 200);
        assert!(items_resp.is_json);
        assert_eq!(items_resp.assertions.len(), 3);
        assert!(
            items_resp.assertions.iter().all(|a| a.passed),
            "assertions: {:?}",
            items_resp.assertions
        );
        let saved_path = items_resp
            .saved_output_path
            .as_deref()
            .expect("saved output path");
        let saved_content = std::fs::read_to_string(saved_path).expect("read saved output");
        assert!(saved_content.contains("\"Widget\""));
        assert!(saved_content.contains("\"Gadget\""));

        // 3. Execute GraphQL with chained numeric ID interpolated into variables
        let gql_resp = client
            .execute_document_request(&doc, 2, &env_config, &options)
            .await
            .expect("execute graphql");
        assert_eq!(gql_resp.status, 200);
        assert!(
            gql_resp.assertions.iter().all(|a| a.passed),
            "gql assertions: {:?}",
            gql_resp.assertions
        );

        // 4. Follow 302 redirect
        let redir_resp = client
            .execute_document_request(&doc, 3, &env_config, &options)
            .await
            .expect("execute redirect");
        assert_eq!(redir_resp.status, 200);
        assert_eq!(redir_resp.redirect_count, 1);
        assert!(redir_resp.final_url.ends_with("/redirect-final"));
        assert!(redir_resp.body.contains("\"landed\":true"));

        // 5. Respect `# @no-redirect`
        let no_redir_resp = client
            .execute_document_request(&doc, 4, &env_config, &options)
            .await
            .expect("execute no-redirect");
        assert_eq!(no_redir_resp.status, 302);
        assert_eq!(no_redir_resp.redirect_count, 0);

        // 6. Verify persisted history has all 5 entries with secrets fully redacted!
        let history = history_store.load().expect("load history");
        assert_eq!(history.len(), 5);
        let raw_history = std::fs::read_to_string(&history_path).expect("read raw history");
        assert!(!raw_history.contains("Bearer chained-jwt-777"));
        assert!(!raw_history.contains("topsecretcookie"));
        assert!(!raw_history.contains("dev-secret-pass"));
        assert!(raw_history.contains("Bearer [REDACTED]"));
        assert!(raw_history.contains("sid=[REDACTED]"));

        let fetch_entry = history
            .iter()
            .find(|e| e.request_name.as_deref() == Some("fetchItems"))
            .expect("fetchItems history entry");
        let auth_hdr = fetch_entry
            .request_headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("authorization"))
            .expect("auth header in history");
        assert_eq!(auth_hdr.value, "Bearer [REDACTED]");

        // 7. Verify cURL export -> import -> real loopback POST execution!
        let mut echo_req = HttpRequestBlock::new(HttpMethod::Post, format!("{base_url}/echo"));
        echo_req
            .headers
            .push(HttpHeader::new("Content-Type", "application/json"));
        echo_req.body = Some(r#"{"ping":"pong"}"#.to_owned());

        let curl_cmd = generate_snippet(&echo_req, CodeSnippetLanguage::Curl);
        let imported = import_curl(&curl_cmd).expect("import generated curl");
        let echo_resp = send_http_request(&imported, &HttpExecutionOptions::default())
            .await
            .expect("execute imported curl request");
        assert_eq!(echo_resp.status, 200);
        assert_eq!(echo_resp.body, r#"{"ping":"pong"}"#);

        // 8. Verify request timeout aborts slow endpoint cleanly
        let slow_req = HttpRequestBlock::new(HttpMethod::Get, format!("{base_url}/slow"));
        let fast_timeout = HttpExecutionOptions {
            timeout_ms: Some(50),
            ..HttpExecutionOptions::default()
        };
        let timeout_err = send_http_request(&slow_req, &fast_timeout)
            .await
            .expect_err("expected timeout error");
        assert_eq!(timeout_err.code, dc_core::DcErrorCode::IoError);
        assert!(timeout_err.message.contains("timed out"));

        server_handle.abort();
    }

    #[tokio::test]
    async fn strips_auth_header_on_cross_origin_redirect_and_handles_head_and_204() {
        // Server B (different port => different origin) echoes whether Authorization arrived.
        let listener_b = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind server B");
        let port_b = listener_b.local_addr().expect("addr B").port();
        let handle_b = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener_b.accept().await else {
                return;
            };
            let req_text = read_http_request_from_stream(&mut stream).await;
            let has_auth = req_text
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("authorization:"));
            let body = format!(r#"{{"hasAuth":{has_auth}}}"#);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        });

        // Server A handles redirect -> Server B, HEAD, 204, and infinite loop redirect.
        let listener_a = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind server A");
        let port_a = listener_a.local_addr().expect("addr A").port();
        let handle_a = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener_a.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let req_text = read_http_request_from_stream(&mut stream).await;
                    let first = req_text.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("/");

                    let resp = match (method, path) {
                        ("GET", "/cross") => format!(
                            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port_b}/target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        ),
                        ("GET", "/loop") => {
                            "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                                .to_owned()
                        }
                        ("HEAD", "/head") => {
                            "HTTP/1.1 200 OK\r\nContent-Length: 9999\r\nConnection: close\r\n\r\n"
                                .to_owned()
                        }
                        ("DELETE", "/empty") => {
                            "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_owned()
                        }
                        _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_owned(),
                    };
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let base_a = format!("http://127.0.0.1:{port_a}");

        // 1. Cross-origin redirect strips Authorization header
        let mut req = HttpRequestBlock::new(HttpMethod::Get, format!("{base_a}/cross"));
        req.headers
            .push(HttpHeader::new("Authorization", "Bearer secret-origin-a"));
        let resp = send_http_request(&req, &HttpExecutionOptions::default())
            .await
            .expect("cross-origin redirect");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.redirect_count, 1);
        assert_eq!(resp.body, r#"{"hasAuth":false}"#);

        // 2. Exceeding max_redirects fails cleanly
        let loop_req = HttpRequestBlock::new(HttpMethod::Get, format!("{base_a}/loop"));
        let loop_opts = HttpExecutionOptions {
            max_redirects: 2,
            ..HttpExecutionOptions::default()
        };
        let loop_err = send_http_request(&loop_req, &loop_opts)
            .await
            .expect_err("redirect loop must fail");
        assert!(loop_err.message.contains("maximum redirects"));

        // 3. HEAD with non-zero Content-Length returns empty body immediately
        let head_req = HttpRequestBlock::new(HttpMethod::Head, format!("{base_a}/head"));
        let head_resp = send_http_request(&head_req, &HttpExecutionOptions::default())
            .await
            .expect("HEAD request");
        assert_eq!(head_resp.status, 200);
        assert!(head_resp.body.is_empty());

        // 4. 204 No Content returns empty body
        let del_req = HttpRequestBlock::new(HttpMethod::Delete, format!("{base_a}/empty"));
        let del_resp = send_http_request(&del_req, &HttpExecutionOptions::default())
            .await
            .expect("DELETE 204");
        assert_eq!(del_resp.status, 204);
        assert!(del_resp.body.is_empty());

        handle_a.abort();
        handle_b.abort();
    }

    #[test]
    fn variable_interpolation_handles_cycles_without_infinite_loop() {
        let env_cfg = HttpEnvConfig::default();
        let mut file_vars = BTreeMap::new();
        file_vars.insert("a".to_owned(), "{{b}}".to_owned());
        file_vars.insert("b".to_owned(), "{{a}}".to_owned());
        let empty = BTreeMap::new();
        let responses = BTreeMap::new();

        let ctx = VariableContext::new(&env_cfg, None, &file_vars, &empty, &responses);
        let result = interpolate_template("value={{a}}", &ctx);
        assert!(result.starts_with("value="));
    }
}
