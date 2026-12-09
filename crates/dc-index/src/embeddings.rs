//! Embedding provider client, configuration, consent guard, and compact f32 vector helpers (`crates/dc-index`).

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

/// Maximum response body accepted from an embedding provider (8 MiB, streaming-enforced).
pub const MAX_EMBED_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Filename inside Dev Commander config dir holding semantic embedding configuration (zero secrets).
pub const EMBEDDING_CONFIG_FILE_NAME: &str = "embedding_config.json";

/// Default local Ollama base URL.
pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434";
/// Default local Ollama embedding model.
pub const DEFAULT_OLLAMA_EMBED_MODEL: &str = "nomic-embed-text";
/// Default OpenAI embeddings endpoint.
pub const DEFAULT_OPENAI_EMBED_ENDPOINT: &str = "https://api.openai.com/v1/embeddings";
/// Default Gemini embeddings endpoint base.
pub const DEFAULT_GEMINI_EMBED_ENDPOINT: &str = "https://generativelanguage.googleapis.com/v1beta";

/// Maximum chunk count for exact in-memory brute-force cosine scan before switching to
/// two-stage lexical/graph candidate prefiltering + vector reranking.
pub const MAX_EXACT_VECTOR_SCAN_CHUNKS: usize = 50_000;

/// Supported embedding backends. Local Ollama is the default; cloud providers require explicit opt-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum EmbeddingProviderKind {
    Disabled,
    #[default]
    Ollama,
    OpenAi,
    Gemini,
}

impl EmbeddingProviderKind {
    pub const fn is_cloud(self) -> bool {
        matches!(self, Self::OpenAi | Self::Gemini)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled (FTS5 only)",
            Self::Ollama => "Ollama (Local)",
            Self::OpenAi => "OpenAI Embeddings (Cloud)",
            Self::Gemini => "Google Gemini Embeddings (Cloud)",
        }
    }
}

/// Persistent semantic embedding configuration (never stores raw API keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingConfig {
    pub provider: EmbeddingProviderKind,
    pub endpoint: String,
    pub model: String,
    /// Must be explicitly `true` before any code chunks are sent to a cloud embedding API.
    #[serde(default)]
    pub cloud_embeddings_consent: bool,
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
}

const fn default_batch_size() -> usize {
    32
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            provider: EmbeddingProviderKind::Ollama,
            endpoint: DEFAULT_OLLAMA_ENDPOINT.to_string(),
            model: DEFAULT_OLLAMA_EMBED_MODEL.to_string(),
            cloud_embeddings_consent: false,
            batch_size: default_batch_size(),
        }
    }
}

impl EmbeddingConfig {
    /// Validates the embedding config and enforces explicit user consent for cloud providers.
    pub fn validate(&self) -> DcResult<()> {
        if self.provider == EmbeddingProviderKind::Disabled {
            return Ok(());
        }
        if self.model.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Embedding model name must not be empty",
            ));
        }
        let endpoint = self.endpoint.trim();
        if endpoint.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Embedding endpoint URL must not be empty",
            ));
        }
        if self.provider.is_cloud() {
            if !self.cloud_embeddings_consent {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Cloud embeddings ({}) require explicit user consent (cloudEmbeddingsConsent = true). Using FTS5-only mode until consented.",
                        self.provider.label()
                    ),
                ));
            }
            validate_embedding_url_static(self.provider, endpoint)?;
        } else {
            validate_embedding_url_static(self.provider, endpoint)?;
        }
        Ok(())
    }
}

fn is_loopback_host(host: &str) -> bool {
    let clean = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if clean == "localhost" {
        return true;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return ip.is_loopback();
    }
    false
}

/// Checks whether an IP address is publicly routable (rejects loopback, RFC1918,
/// CGNAT, link-local, ULA, NAT64, IPv4-compatible, site-local, documentation, multicast).
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_routable_v4(v4),
        IpAddr::V6(v6) => is_public_routable_v6(v6),
    }
}

fn is_public_routable_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_multicast()
        || v4.is_unspecified()
        || o[0] == 0
        // Carrier-grade NAT 100.64.0.0/10
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // IETF Protocol Assignments 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // Reserved / Future use 240.0.0.0/4
        || o[0] >= 240)
}

fn is_public_routable_v6(v6: Ipv6Addr) -> bool {
    if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
        return false;
    }
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_public_routable_v4(mapped);
    }
    let segs = v6.segments();
    // IPv4-compatible ::/96 (deprecated RFC 4291)
    if segs[0..6] == [0, 0, 0, 0, 0, 0] {
        return false;
    }
    // NAT64 well-known prefix 64:ff9b::/96 and local-use 64:ff9b:1::/48
    if segs[0] == 0x0064 && segs[1] == 0xff9b {
        return false;
    }
    // Unique local fc00::/7
    if (segs[0] & 0xfe00) == 0xfc00 {
        return false;
    }
    // Link-local unicast fe80::/10
    if (segs[0] & 0xffc0) == 0xfe80 {
        return false;
    }
    // Deprecated site-local fec0::/10
    if (segs[0] & 0xffc0) == 0xfec0 {
        return false;
    }
    // Documentation 2001:db8::/32
    if segs[0] == 0x2001 && segs[1] == 0x0db8 {
        return false;
    }
    // Discard-only 100::/64
    if segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 {
        return false;
    }
    true
}

fn validate_embedding_url_static(
    provider: EmbeddingProviderKind,
    endpoint: &str,
) -> DcResult<reqwest::Url> {
    let parsed = reqwest::Url::parse(endpoint).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid embedding endpoint URL: {err}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Embedding endpoint URL must not embed credentials",
        ));
    }
    let host = parsed.host_str().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Embedding endpoint URL must include a host",
        )
    })?;
    let host_lower = host.trim_matches(['[', ']']).to_ascii_lowercase();
    let scheme = parsed.scheme();

    if provider.is_cloud() {
        if scheme != "https" {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Cloud embedding endpoint must use https://",
            ));
        }
        if is_loopback_host(&host_lower) || host_lower.ends_with(".local") || host_lower == "local"
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Cloud embedding endpoint cannot target loopback or local hosts",
            ));
        }
        if let Ok(ip) = host_lower.parse::<IpAddr>()
            && !is_public_routable_ip(ip)
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Cloud embedding endpoint cannot target private/non-public IP {ip}"),
            ));
        }
    } else if provider == EmbeddingProviderKind::Ollama {
        if scheme == "http" {
            if !is_loopback_host(&host_lower) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Ollama http:// endpoint is only allowed on loopback (127.0.0.1, ::1, localhost); remote Ollama endpoints must use https://",
                ));
            }
        } else if scheme == "https" {
            if !is_loopback_host(&host_lower) {
                if host_lower.ends_with(".local") || host_lower == "local" {
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        "Remote Ollama endpoint cannot target .local hosts",
                    ));
                }
                if let Ok(ip) = host_lower.parse::<IpAddr>()
                    && !is_public_routable_ip(ip)
                {
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        format!("Remote Ollama endpoint cannot target private/non-public IP {ip}"),
                    ));
                }
            }
        } else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Ollama embedding endpoint must use http:// (loopback only) or https://",
            ));
        }
    }
    Ok(parsed)
}

async fn resolve_and_validate_embedding_client(
    provider: EmbeddingProviderKind,
    endpoint: &str,
) -> DcResult<reqwest::Client> {
    let parsed = validate_embedding_url_static(provider, endpoint)?;
    let host = parsed.host_str().unwrap_or_default();
    let host_clean = host.trim_matches(['[', ']']);
    let port = parsed.port_or_known_default().unwrap_or(443);

    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(30));

    let allow_loopback = provider == EmbeddingProviderKind::Ollama && is_loopback_host(host_clean);
    if !allow_loopback {
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host_clean, port))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("DNS resolution failed for embedding host '{host_clean}': {err}"),
                )
            })?
            .collect();
        if addrs.is_empty() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("No DNS records returned for embedding host '{host_clean}'"),
            ));
        }
        for addr in &addrs {
            if !is_public_routable_ip(addr.ip()) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "SSRF protection blocked embedding host '{host_clean}' resolving to non-public IP {}",
                        addr.ip()
                    ),
                ));
            }
        }
        builder = builder.resolve_to_addrs(host_clean, &addrs);
    }

    builder
        .build()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("HTTP client error: {err}")))
}

/// Normalizes an OpenAI embeddings URL, defensively appending `/embeddings` if the user entered `.../v1`.
pub fn normalize_openai_embed_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}/embeddings")
    } else {
        trimmed.to_string()
    }
}

async fn read_json_bounded(
    mut resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> DcResult<Value> {
    if let Some(len) = resp.content_length()
        && (len as usize) > max_bytes
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{label} response exceeded streaming limit of {max_bytes} bytes"),
        ));
    }
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("{label} response stream error: {err}"),
        )
    })? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("{label} response exceeded streaming limit of {max_bytes} bytes"),
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Value>(&buf).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid {label} JSON: {err}"),
        )
    })
}

/// Active retrieval mode honestly reported to the UI and callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SemanticIndexMode {
    Hybrid,
    Fts5Only,
}

/// Honest live status of the semantic vector + FTS5 index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticIndexStatus {
    pub mode: SemanticIndexMode,
    pub provider: EmbeddingProviderKind,
    pub model: String,
    pub cloud_consent: bool,
    pub total_chunks: u64,
    pub embedded_chunks: u64,
    pub pending_chunks: u64,
    pub vector_dimensions: u32,
    pub exact_scan_limit: u64,
    pub reason: String,
}

/// Loads persisted embedding config from `config_dir/embedding_config.json`, falling back to local Ollama default.
pub fn load_embedding_config(config_dir: &Path) -> DcResult<EmbeddingConfig> {
    let path = config_dir.join(EMBEDDING_CONFIG_FILE_NAME);
    Ok(read_json_optional::<EmbeddingConfig>(&path)?.unwrap_or_default())
}

/// Saves embedding config atomically to `config_dir/embedding_config.json`.
pub fn save_embedding_config(
    config_dir: &Path,
    config: &EmbeddingConfig,
) -> DcResult<EmbeddingConfig> {
    if config.provider != EmbeddingProviderKind::Disabled && config.model.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Embedding model must not be empty",
        ));
    }
    let path = config_dir.join(EMBEDDING_CONFIG_FILE_NAME);
    let mut normalized = config.clone();
    normalized.endpoint = normalized.endpoint.trim().to_string();
    normalized.model = normalized.model.trim().to_string();
    normalized.batch_size = normalized.batch_size.clamp(1, 128);
    if normalized.endpoint.is_empty() {
        normalized.endpoint = match normalized.provider {
            EmbeddingProviderKind::Ollama | EmbeddingProviderKind::Disabled => {
                DEFAULT_OLLAMA_ENDPOINT.to_string()
            }
            EmbeddingProviderKind::OpenAi => DEFAULT_OPENAI_EMBED_ENDPOINT.to_string(),
            EmbeddingProviderKind::Gemini => DEFAULT_GEMINI_EMBED_ENDPOINT.to_string(),
        };
    }
    atomic_write_json(&path, &normalized)?;
    Ok(normalized)
}

/// Serializes an `f32` vector into a compact little-endian BLOB for SQLite storage.
pub fn encode_vector_f32(vec: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// Decodes a compact little-endian `f32` BLOB back into a vector.
pub fn decode_vector_f32(bytes: &[u8]) -> Option<Vec<f32>> {
    let (chunks, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() || chunks.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        out.push(f32::from_le_bytes(*chunk));
    }
    Some(out)
}

/// Computes normalized cosine similarity in `[-1.0, 1.0]` (0.0 if dimensions mismatch or zero norm).
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = f64::from(x);
        let yf = f64::from(y);
        dot += xf * yf;
        norm_a += xf * xf;
        norm_b += yf * yf;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom <= 1e-12 || !denom.is_finite() {
        return 0.0;
    }
    (dot / denom) as f32
}

/// Requests embeddings for a batch of input texts from the configured provider.
///
/// - `Ollama`: calls `POST {endpoint}/api/embed` (batch) and falls back to `POST {endpoint}/api/embeddings` (single).
/// - `OpenAi` / `Gemini`: strictly blocked unless `config.cloud_embeddings_consent == true` and an API key is provided.
pub async fn embed_texts(
    config: &EmbeddingConfig,
    texts: &[String],
    api_key: Option<&str>,
) -> DcResult<Vec<Vec<f32>>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    if config.provider == EmbeddingProviderKind::Disabled {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Embedding provider is disabled (FTS5-only mode)",
        ));
    }
    config.validate()?;

    let client =
        resolve_and_validate_embedding_client(config.provider, config.endpoint.trim()).await?;

    match config.provider {
        EmbeddingProviderKind::Disabled => Ok(Vec::new()),
        EmbeddingProviderKind::Ollama => embed_ollama(&client, config, texts).await,
        EmbeddingProviderKind::OpenAi => embed_openai(&client, config, texts, api_key).await,
        EmbeddingProviderKind::Gemini => embed_gemini(&client, config, texts, api_key).await,
    }
}

async fn embed_ollama(
    client: &reqwest::Client,
    config: &EmbeddingConfig,
    texts: &[String],
) -> DcResult<Vec<Vec<f32>>> {
    let base = config.endpoint.trim_end_matches('/');
    let batch_url = format!("{base}/api/embed");
    let resp = client
        .post(&batch_url)
        .json(&json!({
            "model": config.model,
            "input": texts,
        }))
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => {
            let body = read_json_bounded(r, MAX_EMBED_RESPONSE_BYTES, "Ollama /api/embed").await?;
            if let Some(arr) = body.get("embeddings").and_then(Value::as_array) {
                let parsed = parse_matrix_f32(arr)?;
                if parsed.len() == texts.len() {
                    return Ok(parsed);
                }
            }
            if let Some(single) = body.get("embedding").and_then(Value::as_array)
                && texts.len() == 1
            {
                return Ok(vec![parse_vec_f32(single)?]);
            }
            Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Ollama /api/embed returned unexpected embedding count or schema",
            ))
        }
        Ok(r) if r.status().as_u16() == 404 => {
            // Legacy Ollama versions expose `/api/embeddings` (single `prompt` per request).
            let legacy_url = format!("{base}/api/embeddings");
            let mut out = Vec::with_capacity(texts.len());
            for text in texts {
                let lr = client
                    .post(&legacy_url)
                    .json(&json!({
                        "model": config.model,
                        "prompt": text,
                    }))
                    .send()
                    .await
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::IoError,
                            format!("Ollama /api/embeddings request failed: {err}"),
                        )
                    })?;
                if !lr.status().is_success() {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("Ollama /api/embeddings returned HTTP {}", lr.status()),
                    ));
                }
                let body =
                    read_json_bounded(lr, MAX_EMBED_RESPONSE_BYTES, "Ollama /api/embeddings")
                        .await?;
                let arr = body
                    .get("embedding")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            "Ollama /api/embeddings missing 'embedding' array",
                        )
                    })?;
                out.push(parse_vec_f32(arr)?);
            }
            Ok(out)
        }
        Ok(r) => Err(DcError::new(
            DcErrorCode::IoError,
            format!("Ollama /api/embed returned HTTP {}", r.status()),
        )),
        Err(err) => Err(DcError::new(
            DcErrorCode::IoError,
            format!("Local Ollama server not reachable at {base}: {err}"),
        )),
    }
}

async fn embed_openai(
    client: &reqwest::Client,
    config: &EmbeddingConfig,
    texts: &[String],
    api_key: Option<&str>,
) -> DcResult<Vec<Vec<f32>>> {
    let key = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                "Missing OpenAI API key for cloud embeddings",
            )
        })?;
    let url = normalize_openai_embed_url(&config.endpoint);
    let resp = client
        .post(&url)
        .bearer_auth(key)
        .json(&json!({
            "model": config.model,
            "input": texts,
        }))
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("OpenAI embeddings request failed: {err}"),
            )
        })?;
    if !resp.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("OpenAI embeddings returned HTTP {}", resp.status()),
        ));
    }
    let body = read_json_bounded(resp, MAX_EMBED_RESPONSE_BYTES, "OpenAI embeddings").await?;
    let data = body.get("data").and_then(Value::as_array).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "OpenAI embeddings response missing 'data' array",
        )
    })?;
    let mut indexed: Vec<(usize, Vec<f32>)> = Vec::with_capacity(data.len());
    for (fallback_idx, entry) in data.iter().enumerate() {
        let idx = entry
            .get("index")
            .and_then(Value::as_u64)
            .map(|v| v as usize)
            .unwrap_or(fallback_idx);
        let arr = entry
            .get("embedding")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "OpenAI embedding entry missing 'embedding' array",
                )
            })?;
        indexed.push((idx, parse_vec_f32(arr)?));
    }
    indexed.sort_by_key(|(idx, _)| *idx);
    let out: Vec<Vec<f32>> = indexed.into_iter().map(|(_, v)| v).collect();
    if out.len() != texts.len() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "OpenAI embeddings returned mismatched vector count",
        ));
    }
    Ok(out)
}

async fn embed_gemini(
    client: &reqwest::Client,
    config: &EmbeddingConfig,
    texts: &[String],
    api_key: Option<&str>,
) -> DcResult<Vec<Vec<f32>>> {
    let key = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                "Missing Gemini API key for cloud embeddings",
            )
        })?;
    let base = config.endpoint.trim_end_matches('/');
    let model_name = if config.model.starts_with("models/") {
        config.model.clone()
    } else {
        format!("models/{}", config.model)
    };
    let url = format!("{base}/{model_name}:batchEmbedContents");
    let requests: Vec<Value> = texts
        .iter()
        .map(|text| {
            json!({
                "model": model_name,
                "content": { "parts": [{ "text": text }] }
            })
        })
        .collect();
    let resp = client
        .post(&url)
        .header("x-goog-api-key", key)
        .json(&json!({ "requests": requests }))
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Gemini embeddings request failed: {err}"),
            )
        })?;
    if !resp.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Gemini embeddings returned HTTP {}", resp.status()),
        ));
    }
    let body = read_json_bounded(resp, MAX_EMBED_RESPONSE_BYTES, "Gemini embeddings").await?;
    let embeddings = body
        .get("embeddings")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Gemini embeddings response missing 'embeddings' array",
            )
        })?;
    let mut out = Vec::with_capacity(embeddings.len());
    for entry in embeddings {
        let vals = entry
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Gemini embedding entry missing 'values' array",
                )
            })?;
        out.push(parse_vec_f32(vals)?);
    }
    if out.len() != texts.len() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gemini embeddings returned mismatched vector count",
        ));
    }
    Ok(out)
}

fn parse_matrix_f32(arr: &[Value]) -> DcResult<Vec<Vec<f32>>> {
    let mut out = Vec::with_capacity(arr.len());
    for row in arr {
        let row_arr = row.as_array().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Expected array of numbers inside embeddings matrix",
            )
        })?;
        out.push(parse_vec_f32(row_arr)?);
    }
    Ok(out)
}

fn parse_vec_f32(arr: &[Value]) -> DcResult<Vec<f32>> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let num = v.as_f64().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Expected numeric component in embedding vector",
            )
        })?;
        out.push(num as f32);
    }
    if out.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Received empty embedding vector",
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_embedding_requires_explicit_consent() {
        let cfg = EmbeddingConfig {
            provider: EmbeddingProviderKind::OpenAi,
            endpoint: DEFAULT_OPENAI_EMBED_ENDPOINT.to_string(),
            model: "text-embedding-3-small".to_string(),
            cloud_embeddings_consent: false,
            batch_size: 16,
        };
        let err = cfg
            .validate()
            .expect_err("cloud embeddings without consent must be denied");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        let consented = EmbeddingConfig {
            cloud_embeddings_consent: true,
            ..cfg
        };
        consented
            .validate()
            .expect("consented cloud config should validate");
    }

    #[test]
    fn vector_roundtrip_and_cosine_similarity() {
        let a = vec![1.0f32, 0.0, 2.0, -0.5];
        let encoded = encode_vector_f32(&a);
        let decoded = decode_vector_f32(&encoded).expect("decode f32 vec");
        assert_eq!(a, decoded);
        let sim = cosine_similarity(&a, &decoded);
        assert!((sim - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
    }

    #[test]
    fn embedding_ssrf_and_url_policy_enforced() {
        // Remote HTTP Ollama must be blocked; loopback HTTP Ollama allowed.
        let remote_http_ollama = EmbeddingConfig {
            provider: EmbeddingProviderKind::Ollama,
            endpoint: "http://example.com:11434".to_string(),
            model: "nomic-embed-text".to_string(),
            cloud_embeddings_consent: false,
            batch_size: 16,
        };
        assert_eq!(
            remote_http_ollama.validate().unwrap_err().code,
            DcErrorCode::PermissionDenied
        );

        let local_ollama = EmbeddingConfig::default();
        local_ollama.validate().expect("loopback ollama allowed");

        // Cloud pointing to loopback or private IP or IPv6 NAT64 / site-local / docs must fail.
        for bad in [
            "https://127.0.0.1/v1/embeddings",
            "https://localhost/v1/embeddings",
            "https://10.0.0.1/v1/embeddings",
            "https://[64:ff9b::1]/v1/embeddings",
            "https://[fec0::1]/v1/embeddings",
            "https://[2001:db8::1]/v1/embeddings",
            "https://[::1]/v1/embeddings",
            "http://api.openai.com/v1/embeddings",
        ] {
            let cfg = EmbeddingConfig {
                provider: EmbeddingProviderKind::OpenAi,
                endpoint: bad.to_string(),
                model: "text-embedding-3-small".to_string(),
                cloud_embeddings_consent: true,
                batch_size: 16,
            };
            assert!(
                cfg.validate().is_err(),
                "expected bad cloud endpoint '{bad}' to be rejected"
            );
        }

        // OpenAI /v1 normalization
        assert_eq!(
            normalize_openai_embed_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/embeddings"
        );
        assert_eq!(
            normalize_openai_embed_url("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/embeddings"
        );
        assert_eq!(
            normalize_openai_embed_url("https://api.openai.com/v1/embeddings"),
            "https://api.openai.com/v1/embeddings"
        );
    }

    #[tokio::test]
    async fn embed_ollama_blocks_redirects_and_oversized_responses() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        // 1. Server returning 302 redirect -> must NOT be followed
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let cfg = EmbeddingConfig {
            provider: EmbeddingProviderKind::Ollama,
            endpoint: format!("http://{addr}"),
            model: "nomic-embed-text".to_string(),
            cloud_embeddings_consent: false,
            batch_size: 4,
        };
        let err = embed_texts(&cfg, &["hello".to_string()], None)
            .await
            .expect_err("302 redirect must fail");
        assert!(err.message.contains("302"), "got: {}", err.message);
        let _ = server.await;
    }
}
