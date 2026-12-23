//! Native `reqwest` + `rustls` HTTP transport, redirect handling, and cookie parsing.

use crate::env::is_sensitive_header;
use crate::models::{
    DEFAULT_TIMEOUT_MS, HttpCookie, HttpExecutionOptions, HttpHeader, HttpMethod, HttpRequestBlock,
    HttpResponseData, HttpTimingBreakdown,
};
use crate::parser::build_effective_url;
use dc_core::{DcError, DcErrorCode, DcResult};
use reqwest::cookie::Jar;
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Certificate, Client, Method, Proxy, Url, Version};
use serde_json::Value;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Shared persistent cookie jar type for HTTP/HTTPS sessions.
pub type HttpCookieJar = Arc<Jar>;

/// Creates a new empty shared cookie jar.
#[must_use]
pub fn new_cookie_jar() -> HttpCookieJar {
    Arc::new(Jar::default())
}

/// Stateless async native Rust HTTP/1.1, HTTP/2 & HTTPS (`reqwest` + `rustls`) executor
/// supporting gzip/brotli/deflate decompression, cookies, URL Basic Auth, proxy, custom CA,
/// chunk-streamed `max_response_bytes` enforcement, and safe cross-origin redirect handling.
pub async fn send_http_request(
    request: &HttpRequestBlock,
    options: &HttpExecutionOptions,
) -> DcResult<HttpResponseData> {
    send_http_request_with_jar(request, options, None).await
}

/// Executes a request using an optional shared [`reqwest::cookie::Jar`].
pub async fn send_http_request_with_jar(
    request: &HttpRequestBlock,
    options: &HttpExecutionOptions,
    cookie_jar: Option<Arc<Jar>>,
) -> DcResult<HttpResponseData> {
    let timeout_ms = request
        .timeout_ms
        .or(options.timeout_ms)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .max(1);

    let effective_url = build_effective_url(&request.url, &request.query_params);
    let follow_redirects = options.follow_redirects && !request.no_redirect;
    let max_redirects = options.max_redirects;
    let max_response_bytes = options.max_response_bytes.max(1);

    let payload = prepare_wire_payload(request)?;
    let jar = cookie_jar.unwrap_or_else(|| Arc::new(Jar::default()));
    let client = build_reqwest_client(options, timeout_ms, Arc::clone(&jar))?;

    let exec_cfg = RedirectExecConfig {
        follow_redirects,
        max_redirects,
        max_response_bytes,
    };

    let fut = execute_with_redirects(client, effective_url, payload, exec_cfg);

    tokio::time::timeout(Duration::from_millis(timeout_ms), fut)
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                format!("HTTP request timed out after {timeout_ms} ms"),
            )
        })?
}

fn build_reqwest_client(
    options: &HttpExecutionOptions,
    timeout_ms: u64,
    cookie_jar: Arc<Jar>,
) -> DcResult<Client> {
    let mut builder = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .cookie_provider(cookie_jar)
        .timeout(Duration::from_millis(timeout_ms))
        .user_agent("DevCommander-HTTP/0.1")
        .gzip(true)
        .brotli(true)
        .deflate(true);

    if let Some(ref proxy_raw) = options.proxy_url {
        let trimmed = proxy_raw.trim();
        if !trimmed.is_empty() {
            let proxy = Proxy::all(trimmed).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid proxy URL '{trimmed}': {err}"),
                )
            })?;
            builder = builder.proxy(proxy);
        }
    }

    if let Some(ref pem) = options.ca_cert_pem {
        let trimmed = pem.trim();
        if !trimmed.is_empty() {
            let cert = Certificate::from_pem(trimmed.as_bytes()).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid custom CA certificate PEM: {err}"),
                )
            })?;
            builder = builder.add_root_certificate(cert);
        }
    }

    if options.accept_invalid_certs {
        builder = builder.danger_accept_invalid_certs(true);
    }

    builder.build().map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to initialize native HTTP client: {err}"),
        )
    })
}

/// Parses a single `Set-Cookie` header value into a structured `HttpCookie`.
#[must_use]
pub fn parse_set_cookie(header_value: &str) -> Option<HttpCookie> {
    let mut parts = header_value.split(';');
    let first = parts.next()?.trim();
    let (raw_name, raw_val) = first.split_once('=')?;
    let name = raw_name.trim();
    if name.is_empty() {
        return None;
    }

    let mut cookie = HttpCookie {
        name: name.to_owned(),
        value: raw_val.trim().to_owned(),
        domain: None,
        path: None,
        expires: None,
        max_age: None,
        http_only: false,
        secure: false,
        same_site: None,
    };

    for attr in parts {
        let trimmed = attr.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.split_once('=') {
            Some((k, v)) => match k.trim().to_ascii_lowercase().as_str() {
                "domain" => cookie.domain = Some(v.trim().to_owned()),
                "path" => cookie.path = Some(v.trim().to_owned()),
                "expires" => cookie.expires = Some(v.trim().to_owned()),
                "max-age" => cookie.max_age = v.trim().parse::<i64>().ok(),
                "samesite" => cookie.same_site = Some(v.trim().to_owned()),
                _ => {}
            },
            None => match trimmed.to_ascii_lowercase().as_str() {
                "httponly" => cookie.http_only = true,
                "secure" => cookie.secure = true,
                _ => {}
            },
        }
    }

    Some(cookie)
}

struct WirePayload {
    method: String,
    headers: Vec<HttpHeader>,
    body: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct RedirectExecConfig {
    follow_redirects: bool,
    max_redirects: usize,
    max_response_bytes: usize,
}

async fn execute_with_redirects(
    client: Client,
    initial_url: String,
    mut payload: WirePayload,
    cfg: RedirectExecConfig,
) -> DcResult<HttpResponseData> {
    let overall_start = Instant::now();
    let mut current_url = parse_and_validate_http_url(&initial_url)?;
    let mut redirect_count = 0usize;
    let mut total_ttfb_ms = 0u64;
    let mut total_transfer_ms = 0u64;

    loop {
        let hop_start = Instant::now();
        let method = Method::from_str(&payload.method).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported HTTP wire method '{}': {err}", payload.method),
            )
        })?;

        // Extract optional URL embedded credentials (`user:pass@host`) and strip from wire URL.
        let mut req_url = current_url.clone();
        let url_username = req_url.username().to_owned();
        let url_password = req_url.password().map(str::to_owned);
        if !url_username.is_empty() || url_password.is_some() {
            let _ = req_url.set_username("");
            let _ = req_url.set_password(None);
        }

        let mut req_builder = client.request(method, req_url.clone());

        let has_explicit_auth = payload
            .headers
            .iter()
            .any(|h| h.enabled && h.name.eq_ignore_ascii_case("authorization"));
        if !has_explicit_auth && !url_username.is_empty() {
            req_builder = req_builder.basic_auth(url_username, url_password);
        }

        for header in payload.headers.iter().filter(|h| h.enabled) {
            let clean_name = sanitize_header_part(&header.name);
            let clean_val = sanitize_header_part(&header.value);
            if clean_name.is_empty() {
                continue;
            }
            let h_name = HeaderName::from_bytes(clean_name.as_bytes()).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid HTTP header name '{clean_name}': {err}"),
                )
            })?;
            let h_val = HeaderValue::from_str(&clean_val).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid HTTP header value for '{clean_name}': {err}"),
                )
            })?;
            req_builder = req_builder.header(h_name, h_val);
        }

        if let Some(ref body_bytes) = payload.body
            && !payload.method.eq_ignore_ascii_case("HEAD")
        {
            req_builder = req_builder.body(body_bytes.clone());
        }

        let mut resp = req_builder.send().await.map_err(map_reqwest_error)?;
        let ttfb_ms = hop_start.elapsed().as_millis() as u64;
        total_ttfb_ms += ttfb_ms;

        let status = resp.status();
        let status_code = status.as_u16();
        let status_text = status.canonical_reason().unwrap_or("").to_owned();
        let http_version = format_http_version(resp.version());

        let mut headers = Vec::new();
        let mut headers_size_bytes: u64 = 0;
        for (name, val) in resp.headers() {
            let val_str = val
                .to_str()
                .map(str::to_owned)
                .unwrap_or_else(|_| String::from_utf8_lossy(val.as_bytes()).into_owned());
            headers_size_bytes += name.as_str().len() as u64 + val_str.len() as u64 + 4;
            headers.push(HttpHeader::new(name.as_str(), val_str));
        }

        let is_redirect = matches!(status_code, 301 | 302 | 303 | 307 | 308);
        if cfg.follow_redirects
            && is_redirect
            && let Some(location) = find_header_value(&headers, "location")
        {
            redirect_count += 1;
            if redirect_count > cfg.max_redirects {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("Exceeded maximum redirects ({})", cfg.max_redirects),
                ));
            }

            let next_url = current_url.join(location.trim()).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid redirect Location '{location}': {err}"),
                )
            })?;
            validate_http_scheme(&next_url)?;

            // Strip sensitive headers if redirect crosses origin boundaries.
            if !urls_same_origin(&current_url, &next_url) {
                payload.headers.retain(|h| !is_sensitive_header(&h.name));
            }

            // RFC 9110: 303 always switches to GET; 301/302 switch POST to GET and drop body.
            if status_code == 303
                || ((status_code == 301 || status_code == 302) && payload.method == "POST")
            {
                payload.method = "GET".to_owned();
                payload.body = None;
                payload.headers.retain(|h| {
                    !h.name.eq_ignore_ascii_case("content-length")
                        && !h.name.eq_ignore_ascii_case("content-type")
                });
            }

            // Drop intermediate redirect response without buffering its HTML body.
            drop(resp);
            current_url = next_url;
            continue;
        }

        // Stream response body chunk-by-chunk enforcing `max_response_bytes` before allocation.
        if let Some(cl) = resp.content_length()
            && cl as usize > cfg.max_response_bytes
        {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Response Content-Length ({cl}) exceeds limit ({} bytes)",
                    cfg.max_response_bytes
                ),
            ));
        }

        let transfer_start = Instant::now();
        let mut body_bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_error)? {
            if body_bytes.len().saturating_add(chunk.len()) > cfg.max_response_bytes {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "Response body exceeded max_response_bytes ({} bytes)",
                        cfg.max_response_bytes
                    ),
                ));
            }
            body_bytes.extend_from_slice(&chunk);
        }
        let transfer_ms = transfer_start.elapsed().as_millis() as u64;
        total_transfer_ms += transfer_ms;

        let timing = HttpTimingBreakdown {
            dns_ms: 0,
            connect_ms: 0,
            tls_ms: 0,
            ttfb_ms: total_ttfb_ms,
            transfer_ms: total_transfer_ms,
            total_ms: overall_start.elapsed().as_millis() as u64,
        };

        return Ok(assemble_response_data(
            status_code,
            status_text,
            http_version,
            headers,
            body_bytes,
            headers_size_bytes,
            req_url.to_string(),
            redirect_count,
            timing,
        ));
    }
}

pub(super) fn parse_and_validate_http_url(raw: &str) -> DcResult<Url> {
    let trimmed = raw.trim();
    if !trimmed.contains("://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("URL must include http:// or https:// scheme: '{trimmed}'"),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid URL '{trimmed}': {err}"),
        )
    })?;
    validate_http_scheme(&parsed)?;
    if parsed.host_str().is_none() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("URL is missing host: '{trimmed}'"),
        ));
    }
    Ok(parsed)
}

fn validate_http_scheme(url: &Url) -> DcResult<()> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported URL scheme '{scheme}' (expected http or https)"),
        ));
    }
    Ok(())
}

pub(super) fn urls_same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str()
            .zip(b.host_str())
            .is_some_and(|(ha, hb)| ha.eq_ignore_ascii_case(hb))
        && a.port_or_known_default() == b.port_or_known_default()
}

fn format_http_version(version: Version) -> String {
    match version {
        Version::HTTP_09 => "HTTP/0.9".to_owned(),
        Version::HTTP_10 => "HTTP/1.0".to_owned(),
        Version::HTTP_11 => "HTTP/1.1".to_owned(),
        Version::HTTP_2 => "HTTP/2".to_owned(),
        Version::HTTP_3 => "HTTP/3".to_owned(),
        _ => "HTTP/1.1".to_owned(),
    }
}

fn map_reqwest_error(err: reqwest::Error) -> DcError {
    if err.is_timeout() {
        DcError::new(
            DcErrorCode::IoError,
            format!("HTTP request timed out: {err}"),
        )
    } else if err.is_connect() {
        DcError::new(
            DcErrorCode::IoError,
            format!("HTTP connection/DNS/TLS error: {err}"),
        )
    } else if err.is_builder() {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid HTTP request configuration: {err}"),
        )
    } else {
        DcError::new(DcErrorCode::IoError, format!("HTTP transport error: {err}"))
    }
}

fn prepare_wire_payload(request: &HttpRequestBlock) -> DcResult<WirePayload> {
    let wire_method = request.method.wire_method().to_owned();
    let mut headers: Vec<HttpHeader> = request
        .headers
        .iter()
        .filter(|h| h.enabled)
        .cloned()
        .collect();

    if request.method == HttpMethod::Graphql {
        let has_content_type = headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("content-type"));
        if !has_content_type {
            headers.push(HttpHeader::new("Content-Type", "application/json"));
        }

        let query_text = request.body.as_deref().unwrap_or("").trim();
        let payload = build_graphql_payload(query_text, request.graphql_variables.as_deref())?;
        return Ok(WirePayload {
            method: wire_method,
            headers,
            body: Some(payload.into_bytes()),
        });
    }

    let body = request.body.as_ref().map(|b| b.as_bytes().to_vec());
    Ok(WirePayload {
        method: wire_method,
        headers,
        body,
    })
}

fn build_graphql_payload(query_text: &str, variables_json: Option<&str>) -> DcResult<String> {
    if query_text.starts_with('{')
        && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(query_text)
        && map.contains_key("query")
    {
        return Ok(query_text.to_owned());
    }

    let mut envelope = serde_json::Map::new();
    envelope.insert("query".to_owned(), Value::String(query_text.to_owned()));

    if let Some(vars_str) = variables_json {
        let trimmed = vars_str.trim();
        if !trimmed.is_empty() {
            let vars_val: Value = serde_json::from_str(trimmed).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid GraphQL variables JSON: {err}"),
                )
            })?;
            envelope.insert("variables".to_owned(), vars_val);
        }
    }

    serde_json::to_string(&Value::Object(envelope)).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize GraphQL payload: {err}"),
        )
    })
}

fn sanitize_header_part(value: &str) -> String {
    value.replace(['\r', '\n'], "")
}

#[allow(clippy::too_many_arguments)]
fn assemble_response_data(
    status: u16,
    status_text: String,
    http_version: String,
    headers: Vec<HttpHeader>,
    body_bytes: Vec<u8>,
    headers_size_bytes: u64,
    final_url: String,
    redirect_count: usize,
    timing: HttpTimingBreakdown,
) -> HttpResponseData {
    let cookies: Vec<HttpCookie> = headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("set-cookie"))
        .filter_map(|h| parse_set_cookie(&h.value))
        .collect();

    let content_type = find_header_value(&headers, "content-type").map(str::to_owned);
    let body_size_bytes = body_bytes.len() as u64;
    let is_binary_ct = content_type.as_deref().is_some_and(|ct| {
        let lower = ct.to_ascii_lowercase();
        lower.starts_with("image/")
            || lower.starts_with("audio/")
            || lower.starts_with("video/")
            || lower.starts_with("application/octet-stream")
            || lower.starts_with("application/pdf")
            || lower.starts_with("application/zip")
    });
    let (body, is_binary) = match std::str::from_utf8(&body_bytes) {
        Ok(text) if !is_binary_ct => (text.to_owned(), false),
        Ok(text) => (text.to_owned(), true),
        Err(_) => (
            format!(
                "[Binary payload: {} bytes ({})]",
                body_bytes.len(),
                content_type
                    .as_deref()
                    .unwrap_or("application/octet-stream")
            ),
            true,
        ),
    };
    let is_json =
        !is_binary && !body.trim().is_empty() && serde_json::from_str::<Value>(&body).is_ok();

    HttpResponseData {
        status,
        status_text,
        http_version,
        final_url,
        headers,
        cookies,
        body,
        content_type,
        is_json,
        is_binary,
        headers_size_bytes,
        body_size_bytes,
        total_size_bytes: headers_size_bytes + body_size_bytes,
        redirect_count,
        timing,
        assertions: Vec::new(),
        saved_output_path: None,
        raw_body_bytes: Some(body_bytes),
    }
}

pub(super) fn find_header_value<'a>(headers: &'a [HttpHeader], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}
