//! Embedding provider client, configuration, consent guard, and compact f32 vector helpers (`crates/dc-index`).

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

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
            if !endpoint.starts_with("https://") {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Cloud embedding endpoint must use https://",
                ));
            }
        } else if !endpoint.starts_with("http://") && !endpoint.starts_with("https://") {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Local Ollama embedding endpoint must start with http:// or https://",
            ));
        }
        Ok(())
    }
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

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("HTTP client error: {err}")))?;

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
            let body: Value = r.json().await.map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid Ollama /api/embed response JSON: {err}"),
                )
            })?;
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
                let body: Value = lr.json().await.map_err(|err| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Invalid Ollama /api/embeddings JSON: {err}"),
                    )
                })?;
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
    let url = config.endpoint.trim();
    let resp = client
        .post(url)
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
    let body: Value = resp.json().await.map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid OpenAI embeddings JSON: {err}"),
        )
    })?;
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
    let body: Value = resp.json().await.map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Gemini embeddings JSON: {err}"),
        )
    })?;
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
}
