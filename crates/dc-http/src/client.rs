use crate::env::{
    VariableContext, collect_secret_values, current_iso8601_utc, generate_uuid_v4,
    interpolate_request, interpolate_template, is_sensitive_header, json_value_to_string,
    load_dotenv, redact_headers, redact_secret_values, resolve_json_path,
};
use crate::models::{
    DEFAULT_TIMEOUT_MS, HttpAssertionResult, HttpCookie, HttpDocument, HttpEnvConfig,
    HttpExecutionOptions, HttpHeader, HttpHistoryEntry, HttpMethod, HttpRequestBlock,
    HttpResponseData, HttpTimingBreakdown,
};
use crate::parser::build_effective_url;
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, atomic_write_json, default_config_dir,
    read_json_optional,
};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;

/// Default filename for persisted HTTP request history inside the config directory.
pub const HISTORY_FILE_NAME: &str = "http-history.json";

const MAX_HEADER_BYTES: usize = 256 * 1024;
const MAX_HISTORY_ENTRIES: usize = 500;
const MAX_HISTORY_BODY_BYTES: usize = 256 * 1024;
const CURL_SENTINEL: &str = "__DC_HTTP_META__";

/// Persistent JSON store for redacted HTTP execution history.
#[derive(Debug, Clone)]
pub struct HttpHistoryStore {
    path: PathBuf,
    max_entries: usize,
}

impl HttpHistoryStore {
    /// Creates a history store backed by a specific JSON file path.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_entries: MAX_HISTORY_ENTRIES,
        }
    }

    /// Creates a history store using Dev Commander's default config directory.
    #[must_use]
    pub fn default_store() -> Self {
        Self::new(default_config_dir().join(HISTORY_FILE_NAME))
    }

    /// Sets the maximum number of retained entries (newest first).
    #[must_use]
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries.max(1);
        self
    }

    /// Returns the backing file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads all persisted history entries (newest first).
    pub fn load(&self) -> DcResult<Vec<HttpHistoryEntry>> {
        Ok(read_json_optional::<Vec<HttpHistoryEntry>>(&self.path)?.unwrap_or_default())
    }

    /// Builds a redacted `HttpHistoryEntry` from a request/response pair and persists it atomically.
    pub fn record(
        &self,
        req: &HttpRequestBlock,
        resp: &HttpResponseData,
        environment: Option<&str>,
        secret_values: &[String],
    ) -> DcResult<HttpHistoryEntry> {
        let entry = build_redacted_history_entry(req, resp, environment, secret_values);
        self.append_entry(entry.clone())?;
        Ok(entry)
    }

    /// Prepends `entry` to the persisted history list, enforcing `max_entries`.
    pub fn append_entry(&self, entry: HttpHistoryEntry) -> DcResult<Vec<HttpHistoryEntry>> {
        let mut entries = self.load()?;
        entries.insert(0, entry);
        entries.truncate(self.max_entries);
        atomic_write_json(&self.path, &entries)?;
        Ok(entries)
    }

    /// Searches persisted entries case-insensitively across method, URL, name, and status.
    pub fn search(&self, query: &str) -> DcResult<Vec<HttpHistoryEntry>> {
        let entries = self.load()?;
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Ok(entries);
        }
        Ok(entries
            .into_iter()
            .filter(|entry| {
                entry.url.to_ascii_lowercase().contains(&needle)
                    || entry.method.as_str().to_ascii_lowercase().contains(&needle)
                    || entry.status.to_string().contains(&needle)
                    || entry
                        .request_name
                        .as_deref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
            })
            .collect())
    }

    /// Looks up a single history entry by `id`.
    pub fn get(&self, id: &str) -> DcResult<Option<HttpHistoryEntry>> {
        Ok(self.load()?.into_iter().find(|e| e.id == id))
    }

    /// Deletes a single entry by `id`, returning `true` if one was removed.
    pub fn delete(&self, id: &str) -> DcResult<bool> {
        let mut entries = self.load()?;
        let before = entries.len();
        entries.retain(|e| e.id != id);
        if entries.len() == before {
            return Ok(false);
        }
        atomic_write_json(&self.path, &entries)?;
        Ok(true)
    }

    /// Clears all persisted history entries.
    pub fn clear(&self) -> DcResult<()> {
        let empty: Vec<HttpHistoryEntry> = Vec::new();
        atomic_write_json(&self.path, &empty)
    }
}

/// Stateful HTTP / REST / GraphQL client maintaining chained responses and optional history.
#[derive(Debug, Default)]
pub struct HttpClient {
    responses: BTreeMap<String, HttpResponseData>,
    history_store: Option<HttpHistoryStore>,
}

impl HttpClient {
    /// Creates a new `HttpClient` without persistent history storage.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches a persistent `HttpHistoryStore` for automatic redacted history recording.
    #[must_use]
    pub fn with_history(mut self, store: HttpHistoryStore) -> Self {
        self.history_store = Some(store);
        self
    }

    /// Stores a named response for downstream `{{name.response.body...}}` chaining.
    pub fn record_response(&mut self, name: impl Into<String>, response: HttpResponseData) {
        self.responses.insert(name.into(), response);
    }

    /// Returns all recorded named responses available for chaining.
    #[must_use]
    pub fn responses(&self) -> &BTreeMap<String, HttpResponseData> {
        &self.responses
    }

    /// Clears all recorded in-memory responses.
    pub fn clear_responses(&mut self) {
        self.responses.clear();
    }

    /// Executes a single `HttpRequestBlock` by index from a parsed `HttpDocument`.
    pub async fn execute_document_request(
        &mut self,
        doc: &HttpDocument,
        request_index: usize,
        env_config: &HttpEnvConfig,
        options: &HttpExecutionOptions,
    ) -> DcResult<HttpResponseData> {
        let req = doc.requests.get(request_index).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "Request index {request_index} out of range (document has {} requests)",
                    doc.requests.len()
                ),
            )
        })?;
        self.execute_request(req, &doc.variables, env_config, options)
            .await
    }

    /// Interpolates variables/chaining, executes the request, evaluates assertions,
    /// writes any `>>` output file, caches named responses, and records redacted history.
    pub async fn execute_request(
        &mut self,
        request: &HttpRequestBlock,
        document_vars: &BTreeMap<String, String>,
        env_config: &HttpEnvConfig,
        options: &HttpExecutionOptions,
    ) -> DcResult<HttpResponseData> {
        let active_env = options
            .environment
            .as_deref()
            .or(env_config.active_environment.as_deref());

        let dotenv = if let Some(base_dir) = &options.base_dir {
            let dir = PathBuf::from(base_dir);
            tokio::task::spawn_blocking(move || load_dotenv(&dir))
                .await
                .map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to join dotenv task: {err}"),
                    )
                })??
        } else {
            BTreeMap::new()
        };

        let ctx = VariableContext::new(
            env_config,
            active_env,
            document_vars,
            &options.extra_variables,
            &self.responses,
        )
        .with_dotenv(dotenv);

        let mut resolved = interpolate_request(request, &ctx);

        // Load external body file (`< ./payload.json` or `<@ ./payload.json`) confined to base_dir.
        if let Some(body_file) = &resolved.body_file {
            let file_path =
                resolve_confined_directive_path(body_file, options.base_dir.as_deref())?;
            let path_clone = file_path.clone();
            let raw_body = tokio::task::spawn_blocking(move || {
                std::fs::read_to_string(&path_clone)
                    .map_err(|err| DcError::from_io(err, &path_clone))
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join body file read task: {err}"),
                )
            })??;

            resolved.body = Some(if resolved.body_file_interpolate {
                interpolate_template(&raw_body, &ctx)
            } else {
                raw_body
            });
        }

        let mut response = send_http_request(&resolved, options).await?;

        // Evaluate combined assertions from request directives and execution options.
        let mut all_assertions = resolved.assertions.clone();
        all_assertions.extend(options.assertions.iter().cloned());
        if !all_assertions.is_empty() {
            response.assertions = evaluate_assertions(&response, &all_assertions);
        }

        // Handle output file directive (`>> ./out.json` / `>>! ./out.json`) confined to base_dir.
        if let Some(output_file) = &resolved.output_file {
            let target = resolve_confined_directive_path(output_file, options.base_dir.as_deref())?;
            let overwrite = resolved.output_overwrite;
            let body_bytes = response.body.as_bytes().to_vec();
            let written_path = tokio::task::spawn_blocking(move || {
                write_output_file(&target, &body_bytes, overwrite)
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join output file write task: {err}"),
                )
            })??;
            response.saved_output_path = Some(written_path.to_string_lossy().into_owned());
        }

        if let Some(name) = &resolved.name {
            self.responses.insert(name.clone(), response.clone());
        }

        if let Some(store) = &self.history_store {
            let secrets = collect_secret_values(env_config, active_env);
            let store_clone = store.clone();
            let req_clone = resolved.clone();
            let resp_clone = response.clone();
            let env_owned = active_env.map(str::to_owned);
            tokio::task::spawn_blocking(move || {
                store_clone.record(&req_clone, &resp_clone, env_owned.as_deref(), &secrets)
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join history write task: {err}"),
                )
            })??;
        }

        Ok(response)
    }
}

/// Stateless async HTTP executor supporting pure-Rust HTTP/1.1 (`http://`) and
/// `curl`-backed HTTPS (`https://`) with timeouts, redirects, GraphQL wrapping, and timings.
pub async fn send_http_request(
    request: &HttpRequestBlock,
    options: &HttpExecutionOptions,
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
    let exec_cfg = RedirectExecConfig {
        follow_redirects,
        max_redirects,
        timeout_ms,
        max_response_bytes,
    };

    let fut = execute_with_redirects(effective_url, payload, exec_cfg);

    tokio::time::timeout(Duration::from_millis(timeout_ms), fut)
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                format!("HTTP request timed out after {timeout_ms} ms"),
            )
        })?
}

/// Evaluates a list of post-response assertion expressions against `response`.
#[must_use]
pub fn evaluate_assertions(
    response: &HttpResponseData,
    expressions: &[String],
) -> Vec<HttpAssertionResult> {
    let parsed_json: Option<Value> = serde_json::from_str(&response.body).ok();
    expressions
        .iter()
        .map(|expr| evaluate_single_assertion(response, parsed_json.as_ref(), expr))
        .collect()
}

/// Builds a redacted `HttpHistoryEntry` suitable for logging or persistence.
#[must_use]
pub fn build_redacted_history_entry(
    req: &HttpRequestBlock,
    resp: &HttpResponseData,
    environment: Option<&str>,
    secret_values: &[String],
) -> HttpHistoryEntry {
    let effective_url = build_effective_url(&req.url, &req.query_params);
    let redacted_url = redact_secret_values(&effective_url, secret_values);
    let redacted_req_headers = redact_headers(&req.headers, secret_values);
    let redacted_resp_headers = redact_headers(&resp.headers, secret_values);
    let redacted_req_body = req.body.as_deref().map(|b| {
        truncate_utf8(
            &redact_secret_values(b, secret_values),
            MAX_HISTORY_BODY_BYTES,
        )
    });
    let redacted_resp_body = truncate_utf8(
        &redact_secret_values(&resp.body, secret_values),
        MAX_HISTORY_BODY_BYTES,
    );

    HttpHistoryEntry {
        id: generate_uuid_v4(),
        timestamp: current_iso8601_utc(),
        request_name: req.name.clone(),
        method: req.method,
        url: redacted_url,
        request_headers: redacted_req_headers,
        request_body: redacted_req_body,
        status: resp.status,
        status_text: resp.status_text.clone(),
        duration_ms: resp.timing.total_ms,
        response_size_bytes: resp.total_size_bytes,
        response_headers: redacted_resp_headers,
        response_body: redacted_resp_body,
        environment: environment.map(str::to_owned),
    }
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
    timeout_ms: u64,
    max_response_bytes: usize,
}

async fn execute_with_redirects(
    initial_url: String,
    mut payload: WirePayload,
    cfg: RedirectExecConfig,
) -> DcResult<HttpResponseData> {
    let overall_start = Instant::now();
    let mut current_url = initial_url;
    let mut redirect_count = 0usize;
    let mut total_dns_ms = 0u64;
    let mut total_connect_ms = 0u64;
    let mut total_tls_ms = 0u64;
    let mut total_ttfb_ms = 0u64;
    let mut total_transfer_ms = 0u64;

    loop {
        let parsed = ParsedUrl::parse(&current_url)?;
        // Execute single-hop HTTP or HTTPS so redirect handling (and cross-origin stripping of
        // Authorization, Cookie, Proxy-Authorization, X-API-Key, etc.) is enforced uniformly.
        let mut resp = if parsed.scheme == "https" {
            execute_https_curl(&current_url, &payload, cfg).await?
        } else {
            execute_http_direct(&parsed, &current_url, &payload, cfg.max_response_bytes).await?
        };

        total_dns_ms += resp.timing.dns_ms;
        total_connect_ms += resp.timing.connect_ms;
        total_tls_ms += resp.timing.tls_ms;
        total_ttfb_ms += resp.timing.ttfb_ms;
        total_transfer_ms += resp.timing.transfer_ms;

        let is_redirect = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
        if cfg.follow_redirects
            && is_redirect
            && let Some(location) = find_header_value(&resp.headers, "location")
        {
            redirect_count += 1;
            if redirect_count > cfg.max_redirects {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("Exceeded maximum redirects ({})", cfg.max_redirects),
                ));
            }

            let next_url = parsed.resolve_redirect(location)?;
            let next_parsed = ParsedUrl::parse(&next_url)?;

            // Strip sensitive credentials if redirect crosses origin boundaries.
            if !parsed.same_origin(&next_parsed) {
                payload.headers.retain(|h| !is_sensitive_header(&h.name));
            }

            if resp.status == 303
                || ((resp.status == 301 || resp.status == 302) && payload.method == "POST")
            {
                payload.method = "GET".to_owned();
                payload.body = None;
                payload.headers.retain(|h| {
                    !h.name.eq_ignore_ascii_case("content-length")
                        && !h.name.eq_ignore_ascii_case("content-type")
                });
            }

            current_url = next_url;
            continue;
        }

        resp.redirect_count = redirect_count;
        resp.timing = HttpTimingBreakdown {
            dns_ms: total_dns_ms,
            connect_ms: total_connect_ms,
            tls_ms: total_tls_ms,
            ttfb_ms: total_ttfb_ms,
            transfer_ms: total_transfer_ms,
            total_ms: overall_start.elapsed().as_millis() as u64,
        };
        return Ok(resp);
    }
}

async fn execute_http_direct(
    parsed: &ParsedUrl,
    original_url: &str,
    payload: &WirePayload,
    max_response_bytes: usize,
) -> DcResult<HttpResponseData> {
    let wire_method = payload.method.as_str();
    let headers = payload.headers.as_slice();
    let body = payload.body.as_deref();
    let req_start = Instant::now();

    // 1. DNS resolution
    let dns_start = Instant::now();
    let addrs: Vec<std::net::SocketAddr> =
        tokio::net::lookup_host((parsed.host.as_str(), parsed.port))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "DNS lookup failed for '{}:{}': {err}",
                        parsed.host, parsed.port
                    ),
                )
            })?
            .collect();
    let dns_ms = dns_start.elapsed().as_millis() as u64;

    if addrs.is_empty() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("DNS lookup returned no addresses for '{}'", parsed.host),
        ));
    }

    // 2. TCP connect
    let connect_start = Instant::now();
    let mut stream_result = None;
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect(addr).await {
            Ok(s) => {
                stream_result = Some(s);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }
    let mut stream = match stream_result {
        Some(s) => s,
        None => {
            let msg = last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "connection failed".to_owned());
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "TCP connect to '{}:{}' failed: {msg}",
                    parsed.host, parsed.port
                ),
            ));
        }
    };
    let connect_ms = connect_start.elapsed().as_millis() as u64;

    // 3. Serialize & send HTTP/1.1 request
    let raw_request = build_http1_request_bytes(parsed, wire_method, headers, body);
    stream.write_all(&raw_request).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to send HTTP request: {err}"),
        )
    })?;
    stream.flush().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to flush HTTP request: {err}"),
        )
    })?;

    // 4. Wait for first byte (TTFB) and read response head
    let wait_start = Instant::now();
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0_u8; 4096];
    let mut ttfb_ms = 0u64;
    let mut transfer_start = Instant::now();
    let mut first_byte_seen = false;

    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "HTTP response headers exceeded maximum allowed size",
            ));
        }
        let n = stream.read(&mut tmp).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed reading HTTP response headers: {err}"),
            )
        })?;
        if n == 0 {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "Connection closed before complete HTTP response headers were received",
            ));
        }
        if !first_byte_seen {
            ttfb_ms = wait_start.elapsed().as_millis() as u64;
            transfer_start = Instant::now();
            first_byte_seen = true;
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head_bytes = &buf[..header_end];
    let leftover = &buf[header_end + 4..];
    let head = parse_http_head(head_bytes)?;

    // 5. Read response body according to framing headers
    let no_body_status = wire_method.eq_ignore_ascii_case("HEAD")
        || head.status == 204
        || head.status == 304
        || (100..200).contains(&head.status);

    let is_chunked = head.headers.iter().any(|h| {
        h.name.eq_ignore_ascii_case("transfer-encoding")
            && h.value.to_ascii_lowercase().contains("chunked")
    });

    let content_length = find_header_value(&head.headers, "content-length")
        .and_then(|v| v.trim().parse::<usize>().ok());

    let body_bytes = if no_body_status {
        Vec::new()
    } else if is_chunked {
        read_chunked_body(&mut stream, leftover, max_response_bytes).await?
    } else if let Some(len) = content_length {
        read_exact_length_body(&mut stream, leftover, len, max_response_bytes).await?
    } else {
        read_until_eof_body(&mut stream, leftover, max_response_bytes).await?
    };

    let transfer_ms = transfer_start.elapsed().as_millis() as u64;
    let total_ms = req_start.elapsed().as_millis() as u64;

    Ok(assemble_response_data(
        head,
        body_bytes,
        head_bytes.len() as u64 + 4,
        original_url.to_owned(),
        0,
        HttpTimingBreakdown {
            dns_ms,
            connect_ms,
            tls_ms: 0,
            ttfb_ms,
            transfer_ms,
            total_ms,
        },
    ))
}

fn escape_curl_config_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\r' | '\n' | '\0' => {}
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out
}

fn build_curl_stdin_config(headers: &[HttpHeader], body_file_path: Option<&Path>) -> String {
    let mut cfg = String::new();
    for header in headers.iter().filter(|h| h.enabled) {
        let name = escape_curl_config_value(&header.name);
        let value = escape_curl_config_value(&header.value);
        cfg.push_str(&format!("header = \"{name}: {value}\"\n"));
    }
    if let Some(path) = body_file_path {
        let escaped_path = escape_curl_config_value(&path.to_string_lossy());
        cfg.push_str(&format!("data-binary = \"@{escaped_path}\"\n"));
    }
    cfg
}

struct TempBodyGuard(PathBuf);

impl Drop for TempBodyGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write_restricted_temp_body(bytes: &[u8]) -> DcResult<TempBodyGuard> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static BODY_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = BODY_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(".dc-http-body-{}-{seq}.tmp", std::process::id()));

    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
            .map_err(|err| DcError::from_io(err, &path))?
    };
    #[cfg(not(unix))]
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|err| DcError::from_io(err, &path))?;

    file.write_all(bytes)
        .map_err(|err| DcError::from_io(err, &path))?;
    Ok(TempBodyGuard(path))
}

async fn execute_https_curl(
    url: &str,
    payload: &WirePayload,
    cfg: RedirectExecConfig,
) -> DcResult<HttpResponseData> {
    let wire_method = payload.method.as_str();
    let headers = payload.headers.as_slice();
    let body = payload.body.as_deref();
    let timeout_ms = cfg.timeout_ms;
    let max_response_bytes = cfg.max_response_bytes;
    let start = Instant::now();

    let send_body = body.filter(|b| !b.is_empty() && !wire_method.eq_ignore_ascii_case("HEAD"));
    let body_guard = if let Some(body_bytes) = send_body {
        let owned = body_bytes.to_vec();
        Some(
            tokio::task::spawn_blocking(move || write_restricted_temp_body(&owned))
                .await
                .map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to create temporary body file: {err}"),
                    )
                })??,
        )
    } else {
        None
    };

    // Pass all headers (including Authorization/Cookie/X-API-Key) via `--config -` on stdin
    // so secrets NEVER appear in OS process command lines (`ps` / `/proc/<pid>/cmdline`).
    // Redirects are intentionally NOT handled by curl `-L`; `execute_with_redirects` handles
    // every hop and strips sensitive headers across origins.
    let stdin_config = build_curl_stdin_config(headers, body_guard.as_ref().map(|g| g.0.as_path()));

    let mut cmd = Command::new("curl");
    cmd.arg("-sS").arg("-i");

    if wire_method.eq_ignore_ascii_case("HEAD") {
        cmd.arg("-I");
    } else {
        cmd.arg("-X").arg(wire_method);
    }

    let max_time_secs = (timeout_ms as f64 / 1_000.0).max(0.001);
    cmd.arg("--max-time").arg(format!("{max_time_secs:.3}"));
    cmd.arg("--config").arg("-");

    let write_out = format!(
        "\n{CURL_SENTINEL}%{{http_code}}|%{{time_namelookup}}|%{{time_connect}}|%{{time_appconnect}}|%{{time_starttransfer}}|%{{time_total}}|%{{url_effective}}|%{{num_redirects}}"
    );
    cmd.arg("-w").arg(write_out).arg("--").arg(url);

    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            DcError::new(
                DcErrorCode::NotFound,
                "HTTPS execution requires 'curl' in PATH, but it was not found",
            )
        } else {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to launch 'curl' for HTTPS request: {err}"),
            )
        }
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_config.as_bytes())
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed writing curl config to stdin: {err}"),
                )
            })?;
        drop(stdin);
    }

    let output = child.wait_with_output().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed waiting for curl HTTPS execution: {err}"),
        )
    })?;
    drop(body_guard);

    if !output.status.success() {
        let stderr_msg = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr_msg.is_empty() {
            format!("curl exited with status {}", output.status)
        } else {
            stderr_msg
        };
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("HTTPS request failed: {detail}"),
        ));
    }

    parse_curl_output(
        &output.stdout,
        url,
        start.elapsed().as_millis() as u64,
        max_response_bytes,
    )
}

fn parse_curl_output(
    stdout: &[u8],
    fallback_url: &str,
    wall_total_ms: u64,
    max_response_bytes: usize,
) -> DcResult<HttpResponseData> {
    let sentinel_bytes = CURL_SENTINEL.as_bytes();
    let Some(sentinel_pos) = rfind_subslice(stdout, sentinel_bytes) else {
        return Err(DcError::new(
            DcErrorCode::IoError,
            "Unexpected curl output format: missing timing metadata",
        ));
    };

    let meta_str = String::from_utf8_lossy(&stdout[sentinel_pos + sentinel_bytes.len()..]);
    let raw_response = stdout[..sentinel_pos]
        .strip_suffix(b"\n")
        .unwrap_or(&stdout[..sentinel_pos]);

    let fields: Vec<&str> = meta_str.trim().split('|').collect();
    let dns_s = parse_f64_field(fields.get(1).copied());
    let connect_s = parse_f64_field(fields.get(2).copied());
    let appconnect_s = parse_f64_field(fields.get(3).copied());
    let starttransfer_s = parse_f64_field(fields.get(4).copied());
    let total_s = parse_f64_field(fields.get(5).copied());
    let effective_url = fields
        .get(6)
        .filter(|s| !s.is_empty())
        .map_or_else(|| fallback_url.to_owned(), |s| (*s).to_owned());
    let redirect_count = fields
        .get(7)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);

    let dns_ms = secs_to_ms(dns_s);
    let connect_ms = secs_to_ms((connect_s - dns_s).max(0.0));
    let tls_ms = if appconnect_s > connect_s {
        secs_to_ms(appconnect_s - connect_s)
    } else {
        0
    };
    let handshake_end = appconnect_s.max(connect_s);
    let ttfb_ms = secs_to_ms((starttransfer_s - handshake_end).max(0.0));
    let transfer_ms = secs_to_ms((total_s - starttransfer_s).max(0.0));
    let total_ms = secs_to_ms(total_s).max(wall_total_ms);

    // Strip intermediate HTTP header blocks (e.g., 100 Continue, 301/302 redirect hops).
    let (head_bytes, body_slice) = extract_final_http_response(raw_response)?;
    if body_slice.len() > max_response_bytes {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Response body exceeded max_response_bytes ({max_response_bytes})"),
        ));
    }
    let head = parse_http_head(head_bytes)?;

    Ok(assemble_response_data(
        head,
        body_slice.to_vec(),
        head_bytes.len() as u64 + 4,
        effective_url,
        redirect_count,
        HttpTimingBreakdown {
            dns_ms,
            connect_ms,
            tls_ms,
            ttfb_ms,
            transfer_ms,
            total_ms,
        },
    ))
}

fn extract_final_http_response(mut slice: &[u8]) -> DcResult<(&[u8], &[u8])> {
    loop {
        let Some((head_end, sep_len)) = find_header_end_any(slice) else {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "Malformed HTTP response headers from curl",
            ));
        };
        let head = &slice[..head_end];
        let rest = &slice[head_end + sep_len..];

        // If another HTTP response header block immediately follows (100 Continue / redirects), advance.
        if rest.starts_with(b"HTTP/") {
            slice = rest;
            continue;
        }
        return Ok((head, rest));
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

fn build_http1_request_bytes(
    parsed: &ParsedUrl,
    wire_method: &str,
    headers: &[HttpHeader],
    body: Option<&[u8]>,
) -> Vec<u8> {
    let mut head = String::with_capacity(256);
    let _ = write!(head, "{wire_method} {} HTTP/1.1\r\n", parsed.path_and_query);

    let has_host = headers.iter().any(|h| h.name.eq_ignore_ascii_case("host"));
    if !has_host {
        let _ = write!(head, "Host: {}\r\n", parsed.host_header());
    }

    let has_user_agent = headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("user-agent"));
    if !has_user_agent {
        head.push_str("User-Agent: DevCommander-HTTP/0.1\r\n");
    }

    let has_accept = headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("accept"));
    if !has_accept {
        head.push_str("Accept: */*\r\n");
    }

    let has_connection = headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("connection"));
    if !has_connection {
        head.push_str("Connection: close\r\n");
    }

    let has_content_length = headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("content-length"));

    for header in headers.iter().filter(|h| h.enabled) {
        let clean_name = sanitize_header_part(&header.name);
        let clean_val = sanitize_header_part(&header.value);
        if !clean_name.is_empty() {
            let _ = write!(head, "{clean_name}: {clean_val}\r\n");
        }
    }

    if let Some(bytes) = body {
        if !has_content_length {
            let _ = write!(head, "Content-Length: {}\r\n", bytes.len());
        }
    } else if matches!(wire_method, "POST" | "PUT" | "PATCH") && !has_content_length {
        head.push_str("Content-Length: 0\r\n");
    }

    head.push_str("\r\n");

    let mut out = head.into_bytes();
    if let Some(bytes) = body {
        out.extend_from_slice(bytes);
    }
    out
}

fn sanitize_header_part(value: &str) -> String {
    value.replace(['\r', '\n'], "")
}

struct ParsedHttpHead {
    http_version: String,
    status: u16,
    status_text: String,
    headers: Vec<HttpHeader>,
}

fn parse_http_head(head_bytes: &[u8]) -> DcResult<ParsedHttpHead> {
    let head_str = String::from_utf8_lossy(head_bytes);
    let mut lines = head_str.split('\n');
    let status_line = lines
        .next()
        .ok_or_else(|| DcError::new(DcErrorCode::IoError, "Empty HTTP status line"))?
        .trim_end_matches('\r');

    let mut parts = status_line.splitn(3, ' ');
    let http_version = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Invalid HTTP status line: '{status_line}'"),
            )
        })?
        .to_owned();
    let status = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Invalid HTTP status code in line: '{status_line}'"),
            )
        })?;
    let status_text = parts.next().unwrap_or("").trim().to_owned();

    let mut headers = Vec::new();
    for raw_line in lines {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            let clean_name = name.trim();
            if !clean_name.is_empty() {
                headers.push(HttpHeader::new(clean_name, value.trim()));
            }
        }
    }

    Ok(ParsedHttpHead {
        http_version,
        status,
        status_text,
        headers,
    })
}

fn assemble_response_data(
    head: ParsedHttpHead,
    body_bytes: Vec<u8>,
    headers_size_bytes: u64,
    final_url: String,
    redirect_count: usize,
    timing: HttpTimingBreakdown,
) -> HttpResponseData {
    let cookies: Vec<HttpCookie> = head
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("set-cookie"))
        .filter_map(|h| parse_set_cookie(&h.value))
        .collect();

    let content_type = find_header_value(&head.headers, "content-type").map(str::to_owned);
    let body_size_bytes = body_bytes.len() as u64;
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    let is_json = !body.trim().is_empty() && serde_json::from_str::<Value>(&body).is_ok();

    HttpResponseData {
        status: head.status,
        status_text: head.status_text,
        http_version: head.http_version,
        final_url,
        headers: head.headers,
        cookies,
        body,
        content_type,
        is_json,
        headers_size_bytes,
        body_size_bytes,
        total_size_bytes: headers_size_bytes + body_size_bytes,
        redirect_count,
        timing,
        assertions: Vec::new(),
        saved_output_path: None,
    }
}

async fn read_exact_length_body(
    stream: &mut TcpStream,
    leftover: &[u8],
    expected_len: usize,
    max_bytes: usize,
) -> DcResult<Vec<u8>> {
    if expected_len > max_bytes {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Response Content-Length ({expected_len}) exceeds limit ({max_bytes} bytes)"),
        ));
    }

    let mut body = Vec::with_capacity(expected_len);
    let take_initial = leftover.len().min(expected_len);
    body.extend_from_slice(&leftover[..take_initial]);

    let mut buf = [0_u8; 8192];
    while body.len() < expected_len {
        let remaining = expected_len - body.len();
        let to_read = remaining.min(buf.len());
        let n = stream.read(&mut buf[..to_read]).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed reading HTTP response body: {err}"),
            )
        })?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }

    Ok(body)
}

async fn read_until_eof_body(
    stream: &mut TcpStream,
    leftover: &[u8],
    max_bytes: usize,
) -> DcResult<Vec<u8>> {
    if leftover.len() > max_bytes {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Response body exceeded limit ({max_bytes} bytes)"),
        ));
    }

    let mut body = leftover.to_vec();
    let mut buf = [0_u8; 8192];
    loop {
        let n = stream.read(&mut buf).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed reading HTTP response body: {err}"),
            )
        })?;
        if n == 0 {
            break;
        }
        if body.len().saturating_add(n) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Response body exceeded limit ({max_bytes} bytes)"),
            ));
        }
        body.extend_from_slice(&buf[..n]);
    }
    Ok(body)
}

async fn read_chunked_body(
    stream: &mut TcpStream,
    leftover: &[u8],
    max_bytes: usize,
) -> DcResult<Vec<u8>> {
    let mut pending = leftover.to_vec();
    let mut decoded = Vec::new();
    let mut tmp = [0_u8; 8192];

    loop {
        let line_end = loop {
            if let Some(pos) = find_crlf(&pending) {
                break pos;
            }
            if pending.len() > 8192 {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Chunked transfer-encoding size line too long",
                ));
            }
            let n = stream.read(&mut tmp).await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed reading chunked response size: {err}"),
                )
            })?;
            if n == 0 {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Unexpected EOF while reading chunked response header",
                ));
            }
            pending.extend_from_slice(&tmp[..n]);
        };

        let size_line = String::from_utf8_lossy(&pending[..line_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_size = usize::from_str_radix(size_hex, 16).map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Invalid chunked encoding size: '{size_hex}'"),
            )
        })?;
        pending.drain(..line_end + 2);

        if chunk_size == 0 {
            break;
        }

        if decoded.len().saturating_add(chunk_size) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Chunked response body exceeded limit ({max_bytes} bytes)"),
            ));
        }

        while pending.len() < chunk_size + 2 {
            let n = stream.read(&mut tmp).await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed reading chunked response payload: {err}"),
                )
            })?;
            if n == 0 {
                if pending.len() >= chunk_size {
                    break;
                }
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Unexpected EOF while reading chunked response payload",
                ));
            }
            pending.extend_from_slice(&tmp[..n]);
        }

        decoded.extend_from_slice(&pending[..chunk_size]);
        pending.drain(..chunk_size);
        if pending.starts_with(b"\r\n") {
            pending.drain(..2);
        } else if pending.starts_with(b"\n") {
            pending.drain(..1);
        }
    }

    Ok(decoded)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    scheme: String,
    host: String,
    port: u16,
    is_ipv6: bool,
    path_and_query: String,
}

impl ParsedUrl {
    fn parse(raw: &str) -> DcResult<Self> {
        let trimmed = raw.trim();
        let (scheme_raw, after_scheme) = trimmed.split_once("://").ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("URL must include http:// or https:// scheme: '{trimmed}'"),
            )
        })?;
        let scheme = scheme_raw.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported URL scheme '{scheme}' (expected http or https)"),
            ));
        }

        let default_port = if scheme == "https" { 443 } else { 80 };
        let without_fragment = after_scheme.split('#').next().unwrap_or(after_scheme);

        let authority_end = without_fragment
            .find(['/', '?'])
            .unwrap_or(without_fragment.len());
        let authority = &without_fragment[..authority_end];
        let tail = &without_fragment[authority_end..];

        if authority.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("URL is missing host: '{trimmed}'"),
            ));
        }

        // Strip optional userinfo (`user:pass@host`) if present.
        let host_port = match authority.rsplit_once('@') {
            Some((_, hp)) => hp,
            None => authority,
        };

        let (host, port, is_ipv6) = if let Some(after_open) = host_port.strip_prefix('[') {
            let (ipv6_host, rest) = after_open.split_once(']').ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Malformed IPv6 host in URL: '{trimmed}'"),
                )
            })?;
            let port = if let Some(port_str) = rest.strip_prefix(':') {
                port_str.parse::<u16>().map_err(|_| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Invalid port in URL: '{trimmed}'"),
                    )
                })?
            } else if rest.is_empty() {
                default_port
            } else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Malformed authority in URL: '{trimmed}'"),
                ));
            };
            (ipv6_host.to_owned(), port, true)
        } else if let Some((h, p)) = host_port.rsplit_once(':') {
            let port = p.parse::<u16>().map_err(|_| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid port '{p}' in URL: '{trimmed}'"),
                )
            })?;
            (h.to_owned(), port, false)
        } else {
            (host_port.to_owned(), default_port, false)
        };

        if host.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Empty host in URL: '{trimmed}'"),
            ));
        }

        let path_and_query = if tail.is_empty() {
            "/".to_owned()
        } else if tail.starts_with('?') {
            format!("/{tail}")
        } else {
            tail.to_owned()
        };

        Ok(Self {
            scheme,
            host,
            port,
            is_ipv6,
            path_and_query,
        })
    }

    fn host_header(&self) -> String {
        let default_port = if self.scheme == "https" { 443 } else { 80 };
        let formatted_host = if self.is_ipv6 {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default_port {
            formatted_host
        } else {
            format!("{formatted_host}:{}", self.port)
        }
    }

    fn same_origin(&self, other: &Self) -> bool {
        self.scheme == other.scheme
            && self.host.eq_ignore_ascii_case(&other.host)
            && self.port == other.port
    }

    fn resolve_redirect(&self, location: &str) -> DcResult<String> {
        let loc = location.trim();
        if loc.starts_with("http://") || loc.starts_with("https://") {
            return Ok(loc.to_owned());
        }
        if loc.starts_with("//") {
            return Ok(format!("{}:{loc}", self.scheme));
        }
        let origin = format!("{}://{}", self.scheme, self.host_header());
        if loc.starts_with('/') {
            return Ok(format!("{origin}{loc}"));
        }
        let base_path = self.path_and_query.split('?').next().unwrap_or("/");
        let dir = match base_path.rfind('/') {
            Some(idx) => &base_path[..=idx],
            None => "/",
        };
        Ok(format!("{origin}{dir}{loc}"))
    }
}

fn find_header_value<'a>(headers: &'a [HttpHeader], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn find_header_end_any(buf: &[u8]) -> Option<(usize, usize)> {
    for i in 0..buf.len() {
        if buf[i..].starts_with(b"\r\n\r\n") {
            return Some((i, 4));
        }
        if buf[i..].starts_with(b"\n\n") {
            return Some((i, 2));
        }
    }
    None
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&idx| &haystack[idx..idx + needle.len()] == needle)
}

fn parse_f64_field(raw: Option<&str>) -> f64 {
    raw.and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn secs_to_ms(secs: f64) -> u64 {
    if secs <= 0.0 || !secs.is_finite() {
        0
    } else {
        (secs * 1_000.0).round() as u64
    }
}

fn resolve_confined_directive_path(raw: &str, base_dir: Option<&str>) -> DcResult<PathBuf> {
    let root = match base_dir {
        Some(base) if !base.trim().is_empty() => PathBuf::from(base),
        _ => std::env::current_dir().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidPath,
                format!("Unable to resolve base directory for file directive: {err}"),
            )
        })?,
    };
    dc_core::resolve_confined_path(&root, Path::new(raw))
}

fn write_output_file(target: &Path, bytes: &[u8], overwrite: bool) -> DcResult<PathBuf> {
    let final_path = if overwrite || !target.exists() {
        target.to_path_buf()
    } else {
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let stem = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("response");
        let ext = target.extension().and_then(|e| e.to_str());
        let mut idx = 1usize;
        loop {
            let candidate_name = match ext {
                Some(e) => format!("{stem}-{idx}.{e}"),
                None => format!("{stem}-{idx}"),
            };
            let candidate = parent.join(candidate_name);
            if !candidate.exists() {
                break candidate;
            }
            idx += 1;
        }
    };

    atomic_write_bytes(&final_path, bytes)?;
    Ok(final_path)
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[derive(Debug, Clone)]
enum EvalVal {
    Missing,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Json(Value),
}

impl EvalVal {
    fn from_json(v: Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(b),
            Value::Number(n) => match n.as_f64() {
                Some(f) => Self::Number(f),
                None => Self::String(n.to_string()),
            },
            Value::String(s) => Self::String(s),
            other => Self::Json(other),
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Missing => "<missing>".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            Self::String(s) => s.clone(),
            Self::Json(v) => json_value_to_string(v),
        }
    }
}

fn evaluate_single_assertion(
    response: &HttpResponseData,
    parsed_json: Option<&Value>,
    expr: &str,
) -> HttpAssertionResult {
    let trimmed = expr.trim();

    if let Some(lhs_raw) = trimmed.strip_suffix(" exists") {
        let actual = resolve_assertion_lhs(response, parsed_json, lhs_raw.trim());
        let passed = !matches!(actual, EvalVal::Missing | EvalVal::Null);
        let actual_str = actual.display();
        return HttpAssertionResult {
            expression: trimmed.to_owned(),
            passed,
            actual: actual_str.clone(),
            expected: "exists".to_owned(),
            message: if passed {
                format!("Passed: '{lhs_raw}' exists ({actual_str})")
            } else {
                format!("Failed: '{lhs_raw}' is missing or null")
            },
        };
    }

    let operators = [
        " not contains ",
        " !contains ",
        " contains ",
        " matches ",
        " == ",
        " != ",
        " >= ",
        " <= ",
        " > ",
        " < ",
        "==",
        "!=",
        ">=",
        "<=",
        ">",
        "<",
    ];

    for op in operators {
        if let Some((lhs_raw, rhs_raw)) = trimmed.split_once(op) {
            let op_trimmed = op.trim();
            let actual = resolve_assertion_lhs(response, parsed_json, lhs_raw.trim());
            let expected_clean = unquote_assertion_rhs(rhs_raw.trim());
            let (passed, detail) = compare_assertion(&actual, op_trimmed, &expected_clean);
            return HttpAssertionResult {
                expression: trimmed.to_owned(),
                passed,
                actual: actual.display(),
                expected: format!("{op_trimmed} {expected_clean}"),
                message: detail,
            };
        }
    }

    HttpAssertionResult {
        expression: trimmed.to_owned(),
        passed: false,
        actual: "<invalid>".to_owned(),
        expected: "<operator>".to_owned(),
        message: format!("Unsupported assertion syntax: '{trimmed}'"),
    }
}

fn resolve_assertion_lhs(
    response: &HttpResponseData,
    parsed_json: Option<&Value>,
    lhs: &str,
) -> EvalVal {
    match lhs {
        "status" | "response.status" => EvalVal::Number(f64::from(response.status)),
        "size" | "bodySize" | "body.size" => EvalVal::Number(response.body_size_bytes as f64),
        "timing.total" | "timing.totalMs" => EvalVal::Number(response.timing.total_ms as f64),
        "timing.ttfb" | "timing.ttfbMs" => EvalVal::Number(response.timing.ttfb_ms as f64),
        "timing.dns" | "timing.dnsMs" => EvalVal::Number(response.timing.dns_ms as f64),
        "timing.connect" | "timing.connectMs" => EvalVal::Number(response.timing.connect_ms as f64),
        "body" => match parsed_json {
            Some(json) => EvalVal::from_json(json.clone()),
            None => EvalVal::String(response.body.clone()),
        },
        other => {
            if let Some(header_name) = other
                .strip_prefix("header.")
                .or_else(|| other.strip_prefix("headers."))
            {
                match find_header_value(&response.headers, header_name.trim()) {
                    Some(v) => EvalVal::String(v.to_owned()),
                    None => EvalVal::Missing,
                }
            } else if let Some(json_path) = other
                .strip_prefix("body.")
                .or_else(|| other.strip_prefix("$."))
            {
                match parsed_json.and_then(|json| resolve_json_path(json, json_path)) {
                    Some(val) => EvalVal::from_json(val),
                    None => EvalVal::Missing,
                }
            } else {
                EvalVal::Missing
            }
        }
    }
}

fn unquote_assertion_rhs(raw: &str) -> String {
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        raw[1..raw.len() - 1].to_owned()
    } else {
        raw.to_owned()
    }
}

fn compare_assertion(actual: &EvalVal, op: &str, rhs: &str) -> (bool, String) {
    let actual_disp = actual.display();
    if matches!(actual, EvalVal::Missing) {
        return (
            false,
            format!("Failed: value was missing (expected {op} {rhs})"),
        );
    }

    match op {
        "==" => {
            let eq = values_equal(actual, rhs);
            let msg = if eq {
                format!("Passed: {actual_disp} == {rhs}")
            } else {
                format!("Failed: expected {rhs}, got {actual_disp}")
            };
            (eq, msg)
        }
        "!=" => {
            let neq = !values_equal(actual, rhs);
            let msg = if neq {
                format!("Passed: {actual_disp} != {rhs}")
            } else {
                format!("Failed: expected value != {rhs}, got {actual_disp}")
            };
            (neq, msg)
        }
        ">" | ">=" | "<" | "<=" => {
            let (Some(a), Ok(b)) = (actual.as_f64(), rhs.parse::<f64>()) else {
                return (
                    false,
                    format!("Failed: cannot numerically compare '{actual_disp}' {op} '{rhs}'"),
                );
            };
            let ok = match op {
                ">" => a > b,
                ">=" => a >= b,
                "<" => a < b,
                "<=" => a <= b,
                _ => false,
            };
            let msg = if ok {
                format!("Passed: {actual_disp} {op} {rhs}")
            } else {
                format!("Failed: {actual_disp} is not {op} {rhs}")
            };
            (ok, msg)
        }
        "contains" | "not contains" | "!contains" => {
            let contains = match actual {
                EvalVal::Json(Value::Array(items)) => {
                    items.iter().any(|item| json_value_to_string(item) == rhs)
                }
                _ => actual_disp.contains(rhs),
            };
            let passed = if op == "contains" {
                contains
            } else {
                !contains
            };
            let msg = if passed {
                format!("Passed: '{actual_disp}' {op} '{rhs}'")
            } else {
                format!("Failed: '{actual_disp}' did not satisfy '{op} {rhs}'")
            };
            (passed, msg)
        }
        "matches" => match Regex::new(rhs) {
            Ok(re) => {
                let passed = re.is_match(&actual_disp);
                let msg = if passed {
                    format!("Passed: '{actual_disp}' matches /{rhs}/")
                } else {
                    format!("Failed: '{actual_disp}' does not match /{rhs}/")
                };
                (passed, msg)
            }
            Err(err) => (false, format!("Invalid regex '{rhs}': {err}")),
        },
        _ => (false, format!("Unsupported operator '{op}'")),
    }
}

fn values_equal(actual: &EvalVal, rhs: &str) -> bool {
    match actual {
        EvalVal::Null => rhs.eq_ignore_ascii_case("null"),
        EvalVal::Bool(b) => rhs.parse::<bool>().is_ok_and(|rb| rb == *b),
        EvalVal::Number(n) => rhs
            .parse::<f64>()
            .is_ok_and(|rn| (*n - rn).abs() < f64::EPSILON),
        EvalVal::String(s) => s == rhs,
        EvalVal::Json(v) => json_value_to_string(v) == rhs,
        EvalVal::Missing => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_urls_and_resolves_redirects() {
        let u = ParsedUrl::parse("http://127.0.0.1:8080/api/v1/items?a=1#section").expect("url");
        assert_eq!(u.scheme, "http");
        assert_eq!(u.host, "127.0.0.1");
        assert_eq!(u.port, 8080);
        assert_eq!(u.path_and_query, "/api/v1/items?a=1");
        assert_eq!(u.host_header(), "127.0.0.1:8080");
        assert_eq!(
            u.resolve_redirect("/next").expect("abs redirect"),
            "http://127.0.0.1:8080/next"
        );
        assert_eq!(
            u.resolve_redirect("details").expect("rel redirect"),
            "http://127.0.0.1:8080/api/v1/details"
        );

        let v6 = ParsedUrl::parse("http://[::1]:9090/ping").expect("ipv6 url");
        assert!(v6.is_ipv6);
        assert_eq!(v6.host, "::1");
        assert_eq!(v6.host_header(), "[::1]:9090");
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
            body: r#"{"ok":true,"items":[{"id":1,"name":"alpha"},{"id":2,"name":"beta"}]}"#
                .to_owned(),
            content_type: Some("application/json; charset=utf-8".to_owned()),
            is_json: true,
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
    fn parses_curl_output_with_redirect_and_timing_metadata() {
        let fake_curl = b"HTTP/1.1 301 Moved Permanently\r\nLocation: https://example.com/final\r\n\r\nHTTP/2 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: a=1; Secure\r\n\r\n{\"ok\":true}\n__DC_HTTP_META__200|0.010|0.025|0.060|0.100|0.120|https://example.com/final|1";
        let resp = parse_curl_output(fake_curl, "https://example.com/", 120, 1024 * 1024)
            .expect("parse curl");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.final_url, "https://example.com/final");
        assert_eq!(resp.redirect_count, 1);
        assert_eq!(resp.body, "{\"ok\":true}");
        assert!(resp.is_json);
        assert_eq!(resp.cookies.len(), 1);
        assert_eq!(resp.timing.dns_ms, 10);
        assert_eq!(resp.timing.connect_ms, 15);
        assert_eq!(resp.timing.tls_ms, 35);
        assert_eq!(resp.timing.ttfb_ms, 40);
        assert_eq!(resp.timing.transfer_ms, 20);
        assert_eq!(resp.timing.total_ms, 120);
    }

    #[test]
    fn confines_file_directives_and_serializes_curl_headers_via_stdin_config() {
        let base = tempfile::TempDir::new().expect("base dir");
        assert!(
            resolve_confined_directive_path(
                "../outside.json",
                Some(&base.path().to_string_lossy())
            )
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

        let cfg = build_curl_stdin_config(
            &[HttpHeader {
                name: "Authorization".to_string(),
                value: "Bearer \"secret\"\r\nInjected: bad".to_string(),
                enabled: true,
            }],
            None,
        );
        assert!(cfg.contains("header = \"Authorization: Bearer \\\"secret\\\"Injected: bad\""));
        assert_eq!(cfg.lines().count(), 1);
    }
}
