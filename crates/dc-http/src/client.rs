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
use reqwest::cookie::Jar;
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Certificate, Client, Method, Proxy, Url, Version};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

/// Default filename for persisted HTTP request history inside the config directory.
pub const HISTORY_FILE_NAME: &str = "http-history.json";

const MAX_HISTORY_ENTRIES: usize = 500;
const MAX_HISTORY_BODY_BYTES: usize = 256 * 1024;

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

/// Stateful native Rust HTTP/1.1, HTTP/2 & HTTPS (`rustls`) client maintaining chained responses,
/// a persistent cookie jar across requests, and optional redacted history.
#[derive(Debug)]
pub struct HttpClient {
    responses: BTreeMap<String, HttpResponseData>,
    history_store: Option<HttpHistoryStore>,
    cookie_jar: Arc<Jar>,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    /// Creates a new `HttpClient` without persistent history storage.
    #[must_use]
    pub fn new() -> Self {
        Self {
            responses: BTreeMap::new(),
            history_store: None,
            cookie_jar: Arc::new(Jar::default()),
        }
    }

    /// Attaches a persistent `HttpHistoryStore` for automatic redacted history recording.
    #[must_use]
    pub fn with_history(mut self, store: HttpHistoryStore) -> Self {
        self.history_store = Some(store);
        self
    }

    /// Returns the shared cookie jar used across requests on this client instance.
    #[must_use]
    pub fn cookie_jar(&self) -> Arc<Jar> {
        Arc::clone(&self.cookie_jar)
    }

    /// Resets the persistent cookie jar.
    pub fn clear_cookies(&mut self) {
        self.cookie_jar = Arc::new(Jar::default());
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

    /// Interpolates variables/chaining, executes the request via native `reqwest`/`rustls`,
    /// evaluates assertions, writes any `>>` output file losslessly (preserving binary bytes),
    /// caches named responses, and records redacted history.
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

        let mut response =
            send_http_request_with_jar(&resolved, options, Some(Arc::clone(&self.cookie_jar)))
                .await?;

        // Evaluate combined assertions from request directives and execution options.
        let mut all_assertions = resolved.assertions.clone();
        all_assertions.extend(options.assertions.iter().cloned());
        if !all_assertions.is_empty() {
            response.assertions = evaluate_assertions(&response, &all_assertions);
        }

        // Handle output file directive (`>> ./out.bin` / `>>! ./out.bin`) using lossless raw bytes.
        if let Some(output_file) = &resolved.output_file {
            let target = resolve_confined_directive_path(output_file, options.base_dir.as_deref())?;
            let overwrite = resolved.output_overwrite;
            let body_bytes = response
                .raw_body_bytes
                .clone()
                .unwrap_or_else(|| response.body.as_bytes().to_vec());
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

fn parse_and_validate_http_url(raw: &str) -> DcResult<Url> {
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

fn urls_same_origin(a: &Url, b: &Url) -> bool {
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

fn find_header_value<'a>(headers: &'a [HttpHeader], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_urls_and_validates_origins() {
        let a = parse_and_validate_http_url("http://127.0.0.1:8080/api/v1/items?a=1#sec")
            .expect("url a");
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
            body: r#"{"ok":true,"items":[{"id":1,"name":"alpha"},{"id":2,"name":"beta"}]}"#
                .to_owned(),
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
}
