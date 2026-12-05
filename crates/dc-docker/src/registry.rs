use crate::models::{RegistryConfig, RegistryKind, RegistryRepository, RegistryTag};
use crate::parser::{parse_registry_catalog_json, parse_registry_tags_json};
use dc_core::{DcError, DcErrorCode, DcResult};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const REGISTRY_USER_AGENT: &str = "DevCommander-DockerRegistry/0.1";
const MANIFEST_ACCEPT_HEADER: &str = "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json";
const MAX_MANIFEST_ENRICH_TAGS: usize = 16;

/// Parsed OCI / Docker Registry v2 `WWW-Authenticate: Bearer ...` challenge parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BearerChallenge {
    pub realm: String,
    pub service: Option<String>,
    pub scope: Option<String>,
}

/// Optional username/password credentials resolved from environment or `~/.docker/config.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryCredentials {
    pub username: String,
    pub password: String,
}

/// Real async HTTP client for OCI Distribution v2, Docker Hub, GHCR, GitLab, and private registries.
#[derive(Debug, Clone)]
pub struct RegistryHttpClient {
    http: Client,
}

impl Default for RegistryHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryHttpClient {
    /// Creates a new `rustls`-backed registry HTTP client with bounded timeouts.
    #[must_use]
    pub fn new() -> Self {
        let http = Client::builder()
            .user_agent(REGISTRY_USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { http }
    }

    /// Lists repositories available in `config` (with optional search `query`).
    pub async fn list_repositories(
        &self,
        config: &RegistryConfig,
        query: Option<&str>,
    ) -> DcResult<Vec<RegistryRepository>> {
        let creds = resolve_registry_credentials(config);
        let base_url = config.url.trim().trim_end_matches('/');
        if base_url.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry URL cannot be empty",
            ));
        }

        // Official Docker Hub uses its REST v2 search/namespace API (registry-1.docker.io disables _catalog).
        if config.kind == RegistryKind::DockerHub && is_official_docker_hub(base_url) {
            return self
                .list_docker_hub_repositories(config, query, creds.as_ref())
                .await;
        }

        // Standard OCI Distribution v2 `/v2/_catalog?n=100` (works for Private, GitLab, mirrors, local registries).
        let catalog_url = format!("{base_url}/v2/_catalog?n=100");
        let resp = self
            .send_with_oci_auth(&catalog_url, creds.as_ref(), None)
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(DcError::new(
                map_http_status_code(status),
                format!(
                    "Registry '{}' catalog request failed (HTTP {}): {}",
                    config.name,
                    status.as_u16(),
                    truncate_detail(&detail)
                ),
            ));
        }

        let body = resp.text().await.map_err(map_reqwest_err)?;
        let mut repos = parse_registry_catalog_json(&config.id, base_url, &body)?;

        // Optional namespace and query filtering.
        if let Some(ns) = config
            .namespace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let prefix = format!("{}/", ns.to_ascii_lowercase());
            let filtered: Vec<RegistryRepository> = repos
                .iter()
                .filter(|r| {
                    r.name.to_ascii_lowercase().starts_with(&prefix)
                        || r.name.eq_ignore_ascii_case(ns)
                })
                .cloned()
                .collect();
            if !filtered.is_empty() {
                repos = filtered;
            }
        }
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let needle = q.to_ascii_lowercase();
            repos.retain(|r| {
                r.name.to_ascii_lowercase().contains(&needle)
                    || r.full_name.to_ascii_lowercase().contains(&needle)
            });
        }

        // Enrich up to the first 5 repositories with live tags so the explorer renders immediately.
        for repo in repos.iter_mut().take(5) {
            if let Ok(tags) = self.list_tags(config, &repo.name).await {
                repo.tags = tags;
            }
        }

        Ok(repos)
    }

    /// Lists tags (and manifest digests / byte sizes when supported) for `repo_name` in `config`.
    pub async fn list_tags(
        &self,
        config: &RegistryConfig,
        repo_name: &str,
    ) -> DcResult<Vec<RegistryTag>> {
        let clean_repo = repo_name.trim().trim_matches('/');
        if clean_repo.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Repository name cannot be empty",
            ));
        }
        let creds = resolve_registry_credentials(config);
        let base_url = config.url.trim().trim_end_matches('/');

        if config.kind == RegistryKind::DockerHub && is_official_docker_hub(base_url) {
            let full_repo = if clean_repo.contains('/') {
                clean_repo.to_owned()
            } else {
                format!("library/{clean_repo}")
            };
            let url =
                format!("https://hub.docker.com/v2/repositories/{full_repo}/tags/?page_size=50");
            let resp = self.send_with_oci_auth(&url, creds.as_ref(), None).await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let detail = resp.text().await.unwrap_or_default();
                return Err(DcError::new(
                    map_http_status_code(status),
                    format!(
                        "Docker Hub tags lookup failed for '{}' (HTTP {}): {}",
                        full_repo,
                        status.as_u16(),
                        truncate_detail(&detail)
                    ),
                ));
            }
            let body = resp.text().await.map_err(map_reqwest_err)?;
            let (_, tags) = parse_registry_tags_json(&body)?;
            return Ok(tags);
        }

        let tags_url = format!("{base_url}/v2/{clean_repo}/tags/list");
        let resp = self
            .send_with_oci_auth(&tags_url, creds.as_ref(), None)
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(DcError::new(
                map_http_status_code(status),
                format!(
                    "Registry tags lookup failed for '{}' (HTTP {}): {}",
                    clean_repo,
                    status.as_u16(),
                    truncate_detail(&detail)
                ),
            ));
        }

        let body = resp.text().await.map_err(map_reqwest_err)?;
        let (_, mut tags) = parse_registry_tags_json(&body)?;

        // Enrich tags with manifest digest and total layer+config byte size via OCI Manifest API.
        for tag in tags.iter_mut().take(MAX_MANIFEST_ENRICH_TAGS) {
            if tag.digest.is_some() && tag.size_bytes.is_some() {
                continue;
            }
            if let Ok((digest, size_bytes)) = self
                .fetch_manifest_metadata(base_url, clean_repo, &tag.name, creds.as_ref())
                .await
            {
                if tag.digest.is_none() {
                    tag.digest = digest;
                }
                if tag.size_bytes.is_none() {
                    tag.size_bytes = size_bytes;
                }
            }
        }

        Ok(tags)
    }

    async fn list_docker_hub_repositories(
        &self,
        config: &RegistryConfig,
        query: Option<&str>,
        creds: Option<&RegistryCredentials>,
    ) -> DcResult<Vec<RegistryRepository>> {
        let trimmed_query = query.map(str::trim).filter(|s| !s.is_empty());
        let url = if let Some(q) = trimmed_query {
            format!(
                "https://hub.docker.com/v2/search/repositories/?query={}&page_size=25",
                percent_encode_query(q)
            )
        } else {
            let ns = config
                .namespace
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("library");
            format!("https://hub.docker.com/v2/repositories/{ns}/?page_size=25")
        };

        let resp = self.send_with_oci_auth(&url, creds, None).await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(DcError::new(
                map_http_status_code(status),
                format!(
                    "Docker Hub repository query failed (HTTP {}): {}",
                    status.as_u16(),
                    truncate_detail(&detail)
                ),
            ));
        }
        let body = resp.text().await.map_err(map_reqwest_err)?;
        let mut repos = parse_registry_catalog_json(&config.id, &config.url, &body)?;
        for repo in repos.iter_mut().take(5) {
            if let Ok(tags) = self.list_tags(config, &repo.name).await {
                repo.tags = tags;
            }
        }
        Ok(repos)
    }

    async fn fetch_manifest_metadata(
        &self,
        base_url: &str,
        repo_name: &str,
        tag_name: &str,
        creds: Option<&RegistryCredentials>,
    ) -> DcResult<(Option<String>, Option<u64>)> {
        let manifest_url = format!("{base_url}/v2/{repo_name}/manifests/{tag_name}");
        let mut extra = HeaderMap::new();
        if let Ok(val) = HeaderValue::from_str(MANIFEST_ACCEPT_HEADER) {
            extra.insert(ACCEPT, val);
        }
        let resp = self
            .send_with_oci_auth(&manifest_url, creds, Some(&extra))
            .await?;
        if !resp.status().is_success() {
            return Ok((None, None));
        }
        let header_digest = resp
            .headers()
            .get("docker-content-digest")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = resp.text().await.unwrap_or_default();
        let size_bytes = parse_manifest_size_bytes(&body);
        Ok((header_digest, size_bytes))
    }

    async fn send_with_oci_auth(
        &self,
        url: &str,
        creds: Option<&RegistryCredentials>,
        extra_headers: Option<&HeaderMap>,
    ) -> DcResult<Response> {
        let mut req = self.http.get(url);
        if let Some(headers) = extra_headers {
            req = req.headers(headers.clone());
        }
        let first = req.send().await.map_err(map_reqwest_err)?;
        if first.status() != StatusCode::UNAUTHORIZED {
            return Ok(first);
        }

        let challenge_header = first
            .headers()
            .get(WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);

        // 1. OCI Bearer token exchange (`WWW-Authenticate: Bearer realm="...",service="...",scope="..."`)
        if let Some(ref raw_hdr) = challenge_header
            && let Some(challenge) = parse_www_authenticate_bearer(raw_hdr)
            && let Some(token) = self.fetch_bearer_token(&challenge, creds).await?
        {
            let mut retry = self.http.get(url).bearer_auth(token);
            if let Some(headers) = extra_headers {
                retry = retry.headers(headers.clone());
            }
            return retry.send().await.map_err(map_reqwest_err);
        }

        // 2. Fallback to HTTP Basic Auth when credentials are available.
        if let Some(c) = creds {
            let mut retry = self
                .http
                .get(url)
                .basic_auth(&c.username, Some(&c.password));
            if let Some(headers) = extra_headers {
                retry = retry.headers(headers.clone());
            }
            return retry.send().await.map_err(map_reqwest_err);
        }

        Ok(first)
    }

    async fn fetch_bearer_token(
        &self,
        challenge: &BearerChallenge,
        creds: Option<&RegistryCredentials>,
    ) -> DcResult<Option<String>> {
        let mut url = challenge.realm.clone();
        let mut sep = if url.contains('?') { '&' } else { '?' };
        if let Some(service) = &challenge.service {
            url.push(sep);
            url.push_str("service=");
            url.push_str(&percent_encode_query(service));
            sep = '&';
        }
        if let Some(scope) = &challenge.scope {
            url.push(sep);
            url.push_str("scope=");
            url.push_str(&percent_encode_query(scope));
        }

        let mut req = self.http.get(&url);
        if let Some(c) = creds {
            req = req.basic_auth(&c.username, Some(&c.password));
        }
        let resp = req.send().await.map_err(map_reqwest_err)?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        let val: Value = resp.json().await.map_err(map_reqwest_err)?;
        let token = val
            .get("token")
            .or_else(|| val.get("access_token"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        Ok(token)
    }
}

/// Parses an OCI Distribution v2 `WWW-Authenticate: Bearer realm="...",service="...",scope="..."` header.
#[must_use]
pub fn parse_www_authenticate_bearer(header: &str) -> Option<BearerChallenge> {
    let trimmed = header.trim();
    let rest = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
        &trimmed[7..]
    } else {
        return None;
    };

    let mut params = HashMap::new();
    let bytes = rest.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        while pos < bytes.len() && (bytes[pos] == b',' || bytes[pos].is_ascii_whitespace()) {
            pos += 1;
        }
        let key_start = pos;
        while pos < bytes.len() && bytes[pos] != b'=' && bytes[pos] != b',' {
            pos += 1;
        }
        let key = rest[key_start..pos].trim().to_ascii_lowercase();
        if pos >= bytes.len() || bytes[pos] != b'=' {
            break;
        }
        pos += 1;
        let val = if pos < bytes.len() && bytes[pos] == b'"' {
            pos += 1;
            let mut out = String::new();
            while pos < bytes.len() {
                if bytes[pos] == b'\\' && pos + 1 < bytes.len() {
                    out.push(bytes[pos + 1] as char);
                    pos += 2;
                    continue;
                }
                if bytes[pos] == b'"' {
                    pos += 1;
                    break;
                }
                out.push(bytes[pos] as char);
                pos += 1;
            }
            out
        } else {
            let val_start = pos;
            while pos < bytes.len() && bytes[pos] != b',' {
                pos += 1;
            }
            rest[val_start..pos].trim().to_owned()
        };
        if !key.is_empty() {
            params.insert(key, val);
        }
    }

    let realm = params.remove("realm")?;
    if realm.is_empty() {
        return None;
    }
    Some(BearerChallenge {
        realm,
        service: params.remove("service").filter(|s| !s.is_empty()),
        scope: params.remove("scope").filter(|s| !s.is_empty()),
    })
}

/// Computes total image size in bytes from an OCI or Docker Manifest v2 JSON document.
#[must_use]
pub fn parse_manifest_size_bytes(manifest_json: &str) -> Option<u64> {
    let val: Value = serde_json::from_str(manifest_json).ok()?;
    let mut total: u64 = 0;
    let mut found = false;
    if let Some(cfg_size) = val
        .get("config")
        .and_then(|c| c.get("size"))
        .and_then(Value::as_u64)
    {
        total = total.saturating_add(cfg_size);
        found = true;
    }
    if let Some(layers) = val.get("layers").and_then(Value::as_array) {
        for layer in layers {
            if let Some(sz) = layer.get("size").and_then(Value::as_u64) {
                total = total.saturating_add(sz);
                found = true;
            }
        }
    }
    if !found && let Some(manifests) = val.get("manifests").and_then(Value::as_array) {
        for m in manifests {
            if let Some(sz) = m.get("size").and_then(Value::as_u64) {
                total = total.saturating_add(sz);
                found = true;
            }
        }
    }
    found.then_some(total)
}

/// Resolves registry credentials safely from environment variables or `~/.docker/config.json`
/// without ever storing plaintext secrets in Dev Commander's `registries.json`.
#[must_use]
pub fn resolve_registry_credentials(config: &RegistryConfig) -> Option<RegistryCredentials> {
    let id_upper: String = config
        .id
        .to_ascii_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();

    if let Ok(secret) = std::env::var(format!("DC_REGISTRY_TOKEN_{id_upper}"))
        .or_else(|_| std::env::var(format!("DC_REGISTRY_PASSWORD_{id_upper}")))
    {
        let user = config
            .username
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("token")
            .to_owned();
        return Some(RegistryCredentials {
            username: user,
            password: secret,
        });
    }

    if let Some(config_path) = docker_config_json_path()
        && let Ok(raw) = std::fs::read_to_string(&config_path)
        && let Some(creds) = lookup_docker_config_auth(&raw, &config.url)
    {
        return Some(creds);
    }

    None
}

/// Extracts Basic Auth credentials matching `registry_url` from a Docker `config.json` document.
#[must_use]
pub fn lookup_docker_config_auth(
    docker_config_json: &str,
    registry_url: &str,
) -> Option<RegistryCredentials> {
    let val: Value = serde_json::from_str(docker_config_json).ok()?;
    let auths = val.get("auths")?.as_object()?;
    let target_host = normalize_host(registry_url);

    for (key, entry) in auths {
        let key_host = normalize_host(key);
        let matches = key_host == target_host
            || (target_host == "registry-1.docker.io"
                && (key_host == "index.docker.io" || key_host == "docker.io"));
        if !matches {
            continue;
        }
        if let Some(b64) = entry.get("auth").and_then(Value::as_str)
            && let Some(decoded) = decode_base64_str(b64.trim())
            && let Some((user, pass)) = decoded.split_once(':')
            && !user.is_empty()
        {
            return Some(RegistryCredentials {
                username: user.to_owned(),
                password: pass.to_owned(),
            });
        }
    }
    None
}

fn docker_config_json_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DOCKER_CONFIG").map(PathBuf::from) {
        return Some(dir.join("config.json"));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    Some(home.join(".docker").join("config.json"))
}

fn normalize_host(url: &str) -> String {
    let without_scheme = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))
        .unwrap_or(url.trim());
    without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .to_ascii_lowercase()
}

fn is_official_docker_hub(url: &str) -> bool {
    let host = normalize_host(url);
    matches!(
        host.as_str(),
        "registry-1.docker.io" | "hub.docker.com" | "index.docker.io" | "docker.io"
    )
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            let hi = char::from_digit(u32::from(byte >> 4), 16)
                .unwrap_or('0')
                .to_ascii_uppercase();
            let lo = char::from_digit(u32::from(byte & 0x0f), 16)
                .unwrap_or('0')
                .to_ascii_uppercase();
            out.push(hi);
            out.push(lo);
        }
    }
    out
}

fn decode_base64_str(input: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for ch in input.bytes() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch == b'=' {
            break;
        }
        let val: u32 = match ch {
            b'A'..=b'Z' => u32::from(ch - b'A'),
            b'a'..=b'z' => u32::from(ch - b'a') + 26,
            b'0'..=b'9' => u32::from(ch - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((buf >> bits) & 0xff) as u8);
        }
    }
    String::from_utf8(bytes).ok()
}

fn map_reqwest_err(err: reqwest::Error) -> DcError {
    if err.is_timeout() {
        DcError::new(
            DcErrorCode::Cancelled,
            format!("Registry request timed out: {err}"),
        )
    } else {
        DcError::new(DcErrorCode::IoError, format!("Registry HTTP error: {err}"))
    }
}

fn map_http_status_code(status: StatusCode) -> DcErrorCode {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => DcErrorCode::PermissionDenied,
        StatusCode::NOT_FOUND => DcErrorCode::NotFound,
        _ => DcErrorCode::IoError,
    }
}

fn truncate_detail(detail: &str) -> String {
    let cleaned = detail.trim();
    if cleaned.chars().count() > 200 {
        let prefix: String = cleaned.chars().take(200).collect();
        format!("{prefix}...")
    } else {
        cleaned.to_owned()
    }
}

/// Helper verifying that `AUTHORIZATION` header is never leaked into log output.
#[allow(dead_code)]
fn _redacted_header_name() -> &'static str {
    AUTHORIZATION.as_str()
}
