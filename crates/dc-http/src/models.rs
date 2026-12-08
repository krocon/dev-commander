use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// Default request timeout in milliseconds (30 seconds).
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// Default maximum redirect hops followed when redirects are enabled.
pub const DEFAULT_MAX_REDIRECTS: usize = 10;

/// Default maximum response body size in bytes (10 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

const fn default_true() -> bool {
    true
}

const fn default_one() -> usize {
    1
}

const fn default_max_redirects() -> usize {
    DEFAULT_MAX_REDIRECTS
}

const fn default_max_response_bytes() -> usize {
    DEFAULT_MAX_RESPONSE_BYTES
}

/// Supported HTTP and GraphQL request methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[serde(alias = "get", alias = "Get")]
    Get,
    #[serde(alias = "post", alias = "Post")]
    Post,
    #[serde(alias = "put", alias = "Put")]
    Put,
    #[serde(alias = "patch", alias = "Patch")]
    Patch,
    #[serde(alias = "delete", alias = "Delete")]
    Delete,
    #[serde(alias = "head", alias = "Head")]
    Head,
    #[serde(alias = "options", alias = "Options")]
    Options,
    #[serde(alias = "graphql", alias = "graphQl", alias = "Graphql")]
    Graphql,
}

impl HttpMethod {
    /// Returns the canonical uppercase method token used in `.http` files.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
            Self::Graphql => "GRAPHQL",
        }
    }

    /// Returns the HTTP wire verb transmitted over TCP/TLS (`GRAPHQL` transmits as `POST`).
    #[must_use]
    pub const fn wire_method(self) -> &'static str {
        match self {
            Self::Graphql => "POST",
            _ => self.as_str(),
        }
    }

    /// Returns whether this method typically carries a request body.
    #[must_use]
    pub const fn typically_has_body(self) -> bool {
        matches!(self, Self::Post | Self::Put | Self::Patch | Self::Graphql)
    }
}

impl fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for HttpMethod {
    type Err = DcError;

    fn from_str(value: &str) -> DcResult<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "GET" => Ok(Self::Get),
            "POST" => Ok(Self::Post),
            "PUT" => Ok(Self::Put),
            "PATCH" => Ok(Self::Patch),
            "DELETE" => Ok(Self::Delete),
            "HEAD" => Ok(Self::Head),
            "OPTIONS" => Ok(Self::Options),
            "GRAPHQL" => Ok(Self::Graphql),
            other => Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported HTTP method: '{other}'"),
            )),
        }
    }
}

/// Single HTTP header key-value entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl HttpHeader {
    /// Creates an enabled HTTP header.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            enabled: true,
        }
    }
}

/// Single URL query parameter key-value entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpQueryParam {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl HttpQueryParam {
    /// Creates an enabled query parameter.
    #[must_use]
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
        }
    }
}

/// Parsed HTTP / REST / GraphQL request block with exact 1-based editor line boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpRequestBlock {
    /// Zero-based index of this block inside its `.http` document.
    #[serde(default)]
    pub index: usize,
    /// Optional request identifier from `# @name <id>` (also used for response chaining).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    /// Optional title from the preceding `### <title>` separator line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    pub method: HttpMethod,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub http_version: Option<String>,
    #[serde(default)]
    pub query_params: Vec<HttpQueryParam>,
    #[serde(default)]
    pub headers: Vec<HttpHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub body: Option<String>,
    /// Optional JSON variables payload separated by a blank line inside a `GRAPHQL` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub graphql_variables: Option<String>,
    /// External request payload path from `< ./payload.json` or `<@ ./payload.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub body_file: Option<String>,
    /// Whether the external body file should undergo variable interpolation (`<@`).
    #[serde(default)]
    pub body_file_interpolate: bool,
    /// Response output file directive from `>> ./out.json` or `>>! ./out.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_file: Option<String>,
    /// Whether `>>!` overwrite mode was requested instead of `>>`.
    #[serde(default)]
    pub output_overwrite: bool,
    /// Disables following 3xx redirects when set via `# @no-redirect`.
    #[serde(default)]
    pub no_redirect: bool,
    /// Per-request timeout override in milliseconds from `# @timeout <ms>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub timeout_ms: Option<u64>,
    /// Post-response assertions (e.g., `status == 200`, `body.items.length > 0`).
    #[serde(default)]
    pub assertions: Vec<String>,
    /// Exact 1-based line number of the request line (used for editor gutter Play icons).
    #[serde(default = "default_one")]
    pub start_line: usize,
    /// Exact 1-based inclusive end line number of the request block.
    #[serde(default = "default_one")]
    pub end_line: usize,
}

impl HttpRequestBlock {
    /// Creates a minimal request block for programmatic construction or tests.
    #[must_use]
    pub fn new(method: HttpMethod, url: impl Into<String>) -> Self {
        Self {
            index: 0,
            name: None,
            title: None,
            method,
            url: url.into(),
            http_version: None,
            query_params: Vec::new(),
            headers: Vec::new(),
            body: None,
            graphql_variables: None,
            body_file: None,
            body_file_interpolate: false,
            output_file: None,
            output_overwrite: false,
            no_redirect: false,
            timeout_ms: None,
            assertions: Vec::new(),
            start_line: 1,
            end_line: 1,
        }
    }
}

/// Complete parsed `.http` / `.rest` document containing file variables and request blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpDocument {
    /// File-level `@key = value` variables.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// Parsed request blocks in document order.
    #[serde(default)]
    pub requests: Vec<HttpRequestBlock>,
    /// Non-fatal parser warnings (e.g., malformed header lines).
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Merged public (`http-client.env.json`) and private (`http-client.private.env.json`) environments.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpEnvConfig {
    /// Named environments (e.g., `"dev"`, `"staging"`, `"prod"`).
    #[serde(default)]
    pub environments: BTreeMap<String, BTreeMap<String, String>>,
    /// Shared variables (`$shared`) available as fallback across all environments.
    #[serde(default)]
    pub shared: BTreeMap<String, String>,
    /// Variable names originating from `http-client.private.env.json`.
    #[serde(default)]
    pub secret_keys: Vec<String>,
    /// Currently selected environment name, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_environment: Option<String>,
}

/// Execution options for running an HTTP / REST / GraphQL request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpExecutionOptions {
    /// Active environment name inside `HttpEnvConfig`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Timeout in milliseconds (overrides default; per-request `# @timeout` also honored).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Whether to follow 3xx redirects unless `# @no-redirect` is set on the request.
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    /// Maximum number of redirects to follow.
    #[serde(default = "default_max_redirects")]
    pub max_redirects: usize,
    /// Base directory for resolving relative `< ./file`, `>> ./out`, and `.env` paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_dir: Option<String>,
    /// Ad-hoc variable overrides applied with highest precedence.
    #[serde(default)]
    pub extra_variables: BTreeMap<String, String>,
    /// Additional post-response assertions evaluated alongside `HttpRequestBlock::assertions`.
    #[serde(default)]
    pub assertions: Vec<String>,
    /// Upper bound in bytes when reading a response body.
    #[serde(default = "default_max_response_bytes")]
    pub max_response_bytes: usize,
    /// Optional HTTP/HTTPS/SOCKS proxy URL (e.g. `http://127.0.0.1:8888`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    /// Optional PEM-encoded custom root CA certificate for private HTTPS endpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_cert_pem: Option<String>,
    /// Allows connecting to self-signed HTTPS certificates when explicitly enabled.
    #[serde(default)]
    pub accept_invalid_certs: bool,
}

impl Default for HttpExecutionOptions {
    fn default() -> Self {
        Self {
            environment: None,
            timeout_ms: None,
            follow_redirects: true,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            base_dir: None,
            extra_variables: BTreeMap::new(),
            assertions: Vec::new(),
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            proxy_url: None,
            ca_cert_pem: None,
            accept_invalid_certs: false,
        }
    }
}

/// Phase-by-phase timing breakdown for an executed HTTP request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpTimingBreakdown {
    pub dns_ms: u64,
    pub connect_ms: u64,
    pub tls_ms: u64,
    pub ttfb_ms: u64,
    pub transfer_ms: u64,
    pub total_ms: u64,
}

/// Parsed HTTP response cookie from a `Set-Cookie` header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpCookie {
    pub name: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub expires: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub max_age: Option<i64>,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub same_site: Option<String>,
}

/// Evaluation outcome of a single post-response assertion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpAssertionResult {
    pub expression: String,
    pub passed: bool,
    pub actual: String,
    pub expected: String,
    pub message: String,
}

/// Complete HTTP response payload returned by the native executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponseData {
    pub status: u16,
    pub status_text: String,
    pub http_version: String,
    pub final_url: String,
    pub headers: Vec<HttpHeader>,
    pub cookies: Vec<HttpCookie>,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub content_type: Option<String>,
    pub is_json: bool,
    #[serde(default)]
    pub is_binary: bool,
    pub headers_size_bytes: u64,
    pub body_size_bytes: u64,
    pub total_size_bytes: u64,
    pub redirect_count: usize,
    pub timing: HttpTimingBreakdown,
    #[serde(default)]
    pub assertions: Vec<HttpAssertionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub saved_output_path: Option<String>,
    /// Unmodified raw response payload bytes (not serialized over JSON; used for lossless `>>` writes).
    #[serde(skip)]
    pub raw_body_bytes: Option<Vec<u8>>,
}

/// Persisted request/response history record (with sensitive headers redacted).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HttpHistoryEntry {
    pub id: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub request_name: Option<String>,
    pub method: HttpMethod,
    pub url: String,
    #[serde(default)]
    pub request_headers: Vec<HttpHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub request_body: Option<String>,
    pub status: u16,
    pub status_text: String,
    pub duration_ms: u64,
    pub response_size_bytes: u64,
    #[serde(default)]
    pub response_headers: Vec<HttpHeader>,
    pub response_body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub environment: Option<String>,
}

/// Supported target languages for "Copy as..." code snippet generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodeSnippetLanguage {
    Curl,
    Fetch,
    AngularHttpClient,
    RustReqwest,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_method_serializes_uppercase_and_parses_case_insensitively() {
        let json = serde_json::to_string(&HttpMethod::Graphql).expect("serialize method");
        assert_eq!(json, "\"GRAPHQL\"");

        let parsed: HttpMethod = serde_json::from_str("\"post\"").expect("deserialize alias");
        assert_eq!(parsed, HttpMethod::Post);
        assert_eq!(HttpMethod::Graphql.wire_method(), "POST");
        assert_eq!(HttpMethod::Get.wire_method(), "GET");
        assert_eq!(
            "patch".parse::<HttpMethod>().expect("from_str"),
            HttpMethod::Patch
        );
        assert!("BREW".parse::<HttpMethod>().is_err());
    }

    #[test]
    fn code_snippet_language_uses_camel_case_json() {
        assert_eq!(
            serde_json::to_string(&CodeSnippetLanguage::Curl).expect("serialize"),
            "\"curl\""
        );
        assert_eq!(
            serde_json::to_string(&CodeSnippetLanguage::Fetch).expect("serialize"),
            "\"fetch\""
        );
        assert_eq!(
            serde_json::to_string(&CodeSnippetLanguage::AngularHttpClient).expect("serialize"),
            "\"angularHttpClient\""
        );
        assert_eq!(
            serde_json::to_string(&CodeSnippetLanguage::RustReqwest).expect("serialize"),
            "\"rustReqwest\""
        );
    }

    #[test]
    fn request_block_and_response_serialize_in_camel_case() {
        let mut req = HttpRequestBlock::new(HttpMethod::Post, "http://localhost:3000/items");
        req.start_line = 5;
        req.end_line = 12;
        req.no_redirect = true;
        req.timeout_ms = Some(5000);

        let val = serde_json::to_value(&req).expect("serialize request");
        assert_eq!(val["startLine"], 5);
        assert_eq!(val["endLine"], 12);
        assert_eq!(val["noRedirect"], true);
        assert_eq!(val["timeoutMs"], 5000);
        assert_eq!(val["method"], "POST");
    }

    #[test]
    fn header_defaults_enabled_to_true_on_deserialization() {
        let header: HttpHeader =
            serde_json::from_str(r#"{"name":"Accept","value":"application/json"}"#)
                .expect("deserialize header");
        assert!(header.enabled);
        assert_eq!(header.name, "Accept");
        assert_eq!(header.value, "application/json");
    }
}
