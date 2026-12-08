//! Versioned AI model catalog, live provider model discovery with TTL caching,
//! and exact catalog-backed cost calculation (`crates/dc-ai`).

use crate::models::{
    AiProviderKind, AiUsageMetrics, ApiProviderConfig, HttpProviderConfig, HttpProviderKind,
    ThinkingEffort, redact_secrets_in_text,
};
use crate::transport::AiHttpTransport;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex as AsyncMutex;

const EMBEDDED_CATALOG_JSON: &str = include_str!("../data/model-catalog.json");
const DEFAULT_DISCOVERY_TTL_SECS: u64 = 600;
const DISCOVERY_TIMEOUT_SECS: u64 = 10;
const FALLBACK_DEFAULT_MAX_TOKENS: u32 = 8192;
const FALLBACK_MAX_OUTPUT_TOKENS: u32 = 16384;
const FALLBACK_CONTEXT_WINDOW: u32 = 128_000;
const ANTHROPIC_API_VERSION: &str = "2023-06-01";

/// Wire API protocol family selected per model from the catalog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ModelApiMode {
    AnthropicMessages,
    #[default]
    OpenAiResponses,
    OpenAiChatCompletions,
    GeminiGenerateContent,
    Cli,
}

/// Thinking / reasoning parameter protocol selected per model from the catalog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ModelThinkingMode {
    #[default]
    None,
    /// Anthropic models where adaptive thinking is optional or manual budget can be set.
    AdaptiveConfigurable,
    /// Anthropic models (e.g. Claude Opus 5.5, Claude Fable 5.2) where adaptive thinking is always on.
    AdaptiveRequired,
    /// OpenAI reasoning models that reject `reasoning.effort = "none"` (e.g. GPT-6.2 Sol/Astra, o4-mini).
    OpenAiReasoningRequired,
    /// OpenAI models where `reasoning.effort` can be `none` or enabled (e.g. GPT-6.1 Terra, GPT-6 Luna).
    OpenAiReasoningOptional,
    /// Gemini 3.x / 4.x models configured via `thinkingConfig.thinkingLevel`.
    GeminiThinkingLevel,
    /// Gemini 2.5 models configured via `thinkingConfig.thinkingBudget`.
    GeminiThinkingBudget,
}

/// Exact token pricing rates from the versioned catalog (USD per 1 million tokens).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricing {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_per_million_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_per_million_usd: Option<f64>,
    /// True when the provider's `input_tokens` / `promptTokenCount` already includes cached tokens
    /// (OpenAI, Gemini). False when `input_tokens` only counts uncached input (Anthropic).
    #[serde(default)]
    pub cached_included_in_input: bool,
    /// True when the provider reports `thinking_tokens` separately from `output_tokens` (Gemini).
    #[serde(default)]
    pub thinking_separate_from_output: bool,
}

/// Complete capability, token-limit, and pricing descriptor for a single model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogEntry {
    pub id: String,
    pub provider_kind: AiProviderKind,
    pub display_name: String,
    #[serde(default)]
    pub family: String,
    pub context_window: u32,
    pub max_output_tokens: u32,
    pub default_max_tokens: u32,
    pub api_mode: ModelApiMode,
    pub supports_temperature: bool,
    pub supports_tools: bool,
    pub supports_streaming_tools: bool,
    pub supports_prompt_caching: bool,
    #[serde(default)]
    pub thinking_mode: ModelThinkingMode,
    #[serde(default)]
    pub allowed_thinking_efforts: Vec<ThinkingEffort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
    #[serde(default)]
    pub discovered: bool,
}

/// Root schema of `crates/dc-ai/data/model-catalog.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogFile {
    pub schema_version: u32,
    pub updated_at: String,
    pub defaults: BTreeMap<String, String>,
    pub models: Vec<ModelCatalogEntry>,
}

/// Indexed, immutable view of the versioned offline model catalog.
#[derive(Debug, Clone)]
pub struct ModelCatalog {
    file: ModelCatalogFile,
}

impl ModelCatalog {
    pub fn from_json_str(raw: &str) -> Result<Self, serde_json::Error> {
        let file: ModelCatalogFile = serde_json::from_str(raw)?;
        Ok(Self { file })
    }

    pub fn schema_version(&self) -> u32 {
        self.file.schema_version
    }

    pub fn updated_at(&self) -> &str {
        &self.file.updated_at
    }

    pub fn all_models(&self) -> &[ModelCatalogEntry] {
        &self.file.models
    }

    pub fn models_for_provider(&self, kind: AiProviderKind) -> Vec<ModelCatalogEntry> {
        self.file
            .models
            .iter()
            .filter(|m| m.provider_kind == kind)
            .cloned()
            .collect()
    }

    pub fn default_model_for(&self, kind: AiProviderKind) -> &str {
        let key = provider_kind_catalog_key(kind);
        if let Some(id) = self.file.defaults.get(key)
            && !id.trim().is_empty()
        {
            return id.as_str();
        }
        self.file
            .models
            .iter()
            .find(|m| m.provider_kind == kind)
            .map(|m| m.id.as_str())
            .unwrap_or("")
    }

    /// Exact lookup by `(provider_kind, model_id)`.
    pub fn find_model(&self, kind: AiProviderKind, model_id: &str) -> Option<&ModelCatalogEntry> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.file
            .models
            .iter()
            .find(|m| m.provider_kind == kind && m.id == trimmed)
    }

    /// Exact lookup across providers by exact `model_id` (prefers direct HTTP API entry over CLI alias).
    pub fn find_model_by_id(&self, model_id: &str) -> Option<&ModelCatalogEntry> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.file
            .models
            .iter()
            .find(|m| m.id == trimmed && !m.provider_kind.capabilities().is_cli)
            .or_else(|| self.file.models.iter().find(|m| m.id == trimmed))
    }

    /// Resolves the default `max_tokens` output limit for `(kind, model_id)` from the catalog.
    pub fn default_max_tokens_for(&self, kind: AiProviderKind, model_id: &str) -> u32 {
        self.find_model(kind, model_id)
            .or_else(|| self.find_model_by_id(model_id))
            .map(|m| m.default_max_tokens)
            .unwrap_or(FALLBACK_DEFAULT_MAX_TOKENS)
    }

    /// Resolves the effective output token limit: uses `requested` clamped to catalog `max_output_tokens`,
    /// or the catalog's `default_max_tokens` when `requested` is `None`.
    pub fn resolve_max_tokens_for(
        &self,
        kind: AiProviderKind,
        model_id: &str,
        requested: Option<u32>,
    ) -> u32 {
        let entry = self
            .find_model(kind, model_id)
            .or_else(|| self.find_model_by_id(model_id));
        match (entry, requested) {
            (Some(e), Some(req)) => req.clamp(1, e.max_output_tokens.max(1)),
            (Some(e), None) => e.default_max_tokens,
            (None, Some(req)) => req.max(1),
            (None, None) => FALLBACK_DEFAULT_MAX_TOKENS,
        }
    }

    /// Resolves accurate total token count for a single turn using catalog accounting flags
    /// (`cached_included_in_input` and `thinking_separate_from_output`) whenever `usage.total_tokens`
    /// is not explicitly provided by the upstream API.
    pub fn resolve_total_tokens(
        &self,
        kind: Option<AiProviderKind>,
        model_id: &str,
        usage: &AiUsageMetrics,
    ) -> Option<u64> {
        if let Some(total) = usage.total_tokens
            && total > 0
        {
            return Some(total);
        }
        let entry = kind
            .and_then(|k| self.find_model(k, model_id))
            .or_else(|| self.find_model_by_id(model_id));
        let cached_included_in_input = entry
            .and_then(|e| e.pricing.as_ref())
            .map(|p| p.cached_included_in_input)
            .unwrap_or_else(|| {
                !matches!(
                    kind,
                    Some(AiProviderKind::Anthropic | AiProviderKind::ClaudeCodeCli)
                )
            });
        let thinking_separate_from_output = entry
            .and_then(|e| e.pricing.as_ref())
            .map(|p| p.thinking_separate_from_output)
            .unwrap_or_else(|| matches!(kind, Some(AiProviderKind::Gemini)));

        let input = usage.input_tokens.unwrap_or(0);
        let output = usage.output_tokens.unwrap_or(0);
        let cache_write = usage.cache_creation_input_tokens.unwrap_or(0);
        let cache_read = usage.cache_read_input_tokens.unwrap_or(0);
        let thinking = usage.thinking_tokens.unwrap_or(0);

        let mut total = input.saturating_add(output);
        if !cached_included_in_input {
            total = total.saturating_add(cache_write).saturating_add(cache_read);
        }
        if thinking_separate_from_output {
            total = total.saturating_add(thinking);
        }
        (total > 0).then_some(total)
    }

    /// Computes exact USD cost strictly from catalog pricing (zero substring guessing).
    ///
    /// Returns `None` if the model is not in the catalog, has no pricing entry, or all token
    /// counters are zero/absent.
    pub fn estimate_cost_for_usage(
        &self,
        kind: Option<AiProviderKind>,
        model_id: &str,
        usage: &AiUsageMetrics,
    ) -> Option<f64> {
        let entry = kind
            .and_then(|k| self.find_model(k, model_id))
            .or_else(|| self.find_model_by_id(model_id))?;
        let pricing = entry.pricing.as_ref()?;

        let input = usage.input_tokens.unwrap_or(0);
        let output = usage.output_tokens.unwrap_or(0);
        let cache_write = usage.cache_creation_input_tokens.unwrap_or(0);
        let cache_read = usage.cache_read_input_tokens.unwrap_or(0);
        let thinking = usage.thinking_tokens.unwrap_or(0);

        if input == 0 && output == 0 && cache_write == 0 && cache_read == 0 && thinking == 0 {
            return None;
        }

        let billable_uncached_input = if pricing.cached_included_in_input {
            input.saturating_sub(cache_read)
        } else {
            input
        };
        let billable_output = if pricing.thinking_separate_from_output {
            output.saturating_add(thinking)
        } else {
            output
        };

        let cache_write_rate = pricing
            .cache_write_per_million_usd
            .unwrap_or(pricing.input_per_million_usd);
        let cache_read_rate = pricing
            .cache_read_per_million_usd
            .unwrap_or(pricing.input_per_million_usd);

        let total_usd = ((billable_uncached_input as f64 * pricing.input_per_million_usd)
            + (cache_write as f64 * cache_write_rate)
            + (cache_read as f64 * cache_read_rate)
            + (billable_output as f64 * pricing.output_per_million_usd))
            / 1_000_000.0;

        Some(total_usd)
    }

    /// Synthesizes a conservative metadata descriptor for a live-discovered model not yet in the
    /// offline catalog. `pricing` is intentionally `None` so unknown models report "Cost unknown".
    pub fn fallback_entry_for_discovered(
        &self,
        kind: AiProviderKind,
        id: String,
        display_name: Option<String>,
        context_window: Option<u32>,
        max_output_tokens: Option<u32>,
    ) -> ModelCatalogEntry {
        if let Some(known) = self.find_model(kind, &id) {
            let mut merged = known.clone();
            merged.discovered = true;
            if let Some(ctx) = context_window.filter(|&v| v > 0) {
                merged.context_window = ctx;
            }
            if let Some(max_out) = max_output_tokens.filter(|&v| v > 0) {
                merged.max_output_tokens = max_out;
                merged.default_max_tokens = merged.default_max_tokens.min(max_out);
            }
            return merged;
        }

        let (api_mode, supports_caching, thinking_mode) = match kind {
            AiProviderKind::Anthropic => (
                ModelApiMode::AnthropicMessages,
                true,
                ModelThinkingMode::AdaptiveConfigurable,
            ),
            AiProviderKind::OpenAi => (
                ModelApiMode::OpenAiResponses,
                true,
                ModelThinkingMode::OpenAiReasoningOptional,
            ),
            AiProviderKind::Gemini => (
                ModelApiMode::GeminiGenerateContent,
                true,
                ModelThinkingMode::GeminiThinkingLevel,
            ),
            AiProviderKind::LocalOpenAi => (
                ModelApiMode::OpenAiChatCompletions,
                false,
                ModelThinkingMode::None,
            ),
            AiProviderKind::ClaudeCodeCli => (
                ModelApiMode::Cli,
                true,
                ModelThinkingMode::AdaptiveConfigurable,
            ),
        };

        let ctx = context_window
            .filter(|&v| v > 0)
            .unwrap_or(FALLBACK_CONTEXT_WINDOW);
        let max_out = max_output_tokens
            .filter(|&v| v > 0)
            .unwrap_or(FALLBACK_MAX_OUTPUT_TOKENS);
        let default_out = FALLBACK_DEFAULT_MAX_TOKENS.min(max_out);

        ModelCatalogEntry {
            display_name: display_name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone()),
            id,
            provider_kind: kind,
            family: "discovered".to_string(),
            context_window: ctx,
            max_output_tokens: max_out,
            default_max_tokens: default_out,
            api_mode,
            supports_temperature: kind != AiProviderKind::OpenAi,
            supports_tools: !kind.capabilities().is_cli,
            supports_streaming_tools: !kind.capabilities().is_cli,
            supports_prompt_caching: supports_caching,
            thinking_mode,
            allowed_thinking_efforts: Vec::new(),
            pricing: None,
            discovered: true,
        }
    }
}

static EMBEDDED_CATALOG: OnceLock<ModelCatalog> = OnceLock::new();

/// Returns the process-wide embedded model catalog loaded from `crates/dc-ai/data/model-catalog.json`.
pub fn embedded_model_catalog() -> &'static ModelCatalog {
    EMBEDDED_CATALOG.get_or_init(|| {
        ModelCatalog::from_json_str(EMBEDDED_CATALOG_JSON).unwrap_or_else(|_| ModelCatalog {
            file: ModelCatalogFile {
                schema_version: 1,
                updated_at: String::new(),
                defaults: BTreeMap::new(),
                models: Vec::new(),
            },
        })
    })
}

fn provider_kind_catalog_key(kind: AiProviderKind) -> &'static str {
    match kind {
        AiProviderKind::ClaudeCodeCli => "claudeCodeCli",
        AiProviderKind::Anthropic => "anthropic",
        AiProviderKind::OpenAi => "openAi",
        AiProviderKind::Gemini => "gemini",
        AiProviderKind::LocalOpenAi => "localOpenAi",
    }
}

/// Discovery response returned to callers and Tauri IPC (`ai_discover_models`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredModelsResult {
    pub provider_id: String,
    pub provider_kind: AiProviderKind,
    pub default_model: String,
    pub models: Vec<ModelCatalogEntry>,
    pub from_discovery: bool,
    pub from_cache: bool,
    pub fetched_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

struct CachedDiscoveryEntry {
    result: DiscoveredModelsResult,
    expires_at: Instant,
}

/// TTL-bounded cache for provider model discovery responses.
pub struct ModelDiscoveryCache {
    ttl: Duration,
    entries: AsyncMutex<HashMap<String, CachedDiscoveryEntry>>,
}

impl Default for ModelDiscoveryCache {
    fn default() -> Self {
        Self::new(Duration::from_secs(DEFAULT_DISCOVERY_TTL_SECS))
    }
}

impl ModelDiscoveryCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: AsyncMutex::new(HashMap::new()),
        }
    }

    pub async fn clear(&self) {
        self.entries.lock().await.clear();
    }

    /// Discovers models for `provider_config` using live provider endpoints with TTL caching,
    /// falling back gracefully to the versioned offline catalog when offline or unauthenticated.
    pub async fn discover(
        &self,
        provider_config: &ApiProviderConfig,
        api_key: Option<&str>,
        transport: &AiHttpTransport,
        force_refresh: bool,
    ) -> DiscoveredModelsResult {
        let has_key = api_key.map(str::trim).is_some_and(|k| !k.is_empty());
        let cache_key = format!(
            "{}::{}::{}::auth={}",
            provider_config.id,
            provider_kind_catalog_key(provider_config.kind),
            provider_config.base_url.trim_end_matches('/'),
            if has_key { "1" } else { "0" }
        );

        if !force_refresh {
            let guard = self.entries.lock().await;
            if let Some(hit) = guard.get(&cache_key)
                && Instant::now() < hit.expires_at
            {
                let mut res = hit.result.clone();
                res.from_cache = true;
                return res;
            }
        }

        let fresh = discover_models_uncached(provider_config, api_key, transport).await;
        if fresh.from_discovery {
            let mut guard = self.entries.lock().await;
            guard.insert(
                cache_key,
                CachedDiscoveryEntry {
                    result: fresh.clone(),
                    expires_at: Instant::now() + self.ttl,
                },
            );
        } else if force_refresh {
            self.entries.lock().await.remove(&cache_key);
        }
        fresh
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn discover_models_uncached(
    provider_config: &ApiProviderConfig,
    api_key: Option<&str>,
    transport: &AiHttpTransport,
) -> DiscoveredModelsResult {
    let catalog = embedded_model_catalog();
    let offline_models = catalog.models_for_provider(provider_config.kind);
    let default_model = catalog.default_model_for(provider_config.kind).to_string();
    let fetched_at_ms = now_unix_ms();

    let Ok(http_cfg) = HttpProviderConfig::try_from_config(provider_config) else {
        // CLI provider: return curated catalog entries without making any HTTP request.
        return DiscoveredModelsResult {
            provider_id: provider_config.id.clone(),
            provider_kind: provider_config.kind,
            default_model,
            models: offline_models,
            from_discovery: false,
            from_cache: false,
            fetched_at_ms,
            warning: None,
        };
    };

    match fetch_http_models(&http_cfg, api_key, transport).await {
        Ok(discovered) if !discovered.is_empty() => {
            let merged = merge_discovered_with_catalog(discovered, &offline_models);
            DiscoveredModelsResult {
                provider_id: provider_config.id.clone(),
                provider_kind: provider_config.kind,
                default_model,
                models: merged,
                from_discovery: true,
                from_cache: false,
                fetched_at_ms,
                warning: None,
            }
        }
        Ok(_) => DiscoveredModelsResult {
            provider_id: provider_config.id.clone(),
            provider_kind: provider_config.kind,
            default_model,
            models: offline_models,
            from_discovery: false,
            from_cache: false,
            fetched_at_ms,
            warning: Some(
                "Provider model endpoint returned an empty list; using offline catalog fallback."
                    .to_string(),
            ),
        },
        Err(reason) => DiscoveredModelsResult {
            provider_id: provider_config.id.clone(),
            provider_kind: provider_config.kind,
            default_model,
            models: offline_models,
            from_discovery: false,
            from_cache: false,
            fetched_at_ms,
            warning: Some(redact_secrets_in_text(&reason)),
        },
    }
}

fn merge_discovered_with_catalog(
    discovered: Vec<ModelCatalogEntry>,
    offline: &[ModelCatalogEntry],
) -> Vec<ModelCatalogEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(discovered.len() + offline.len());

    // Place discovered models that also exist in the curated catalog first (in curated priority order).
    let discovered_by_id: HashMap<&str, &ModelCatalogEntry> =
        discovered.iter().map(|m| (m.id.as_str(), m)).collect();
    for curated in offline {
        if let Some(disc) = discovered_by_id.get(curated.id.as_str())
            && seen.insert(disc.id.clone())
        {
            out.push((*disc).clone());
        }
    }

    // Append remaining live-discovered models in provider order.
    for disc in discovered {
        if seen.insert(disc.id.clone()) {
            out.push(disc);
        }
    }

    out
}

async fn fetch_http_models(
    config: &HttpProviderConfig,
    api_key: Option<&str>,
    transport: &AiHttpTransport,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let base = config.base_url().trim_end_matches('/');
    let key = api_key.map(str::trim).filter(|k| !k.is_empty());

    match config.http_kind() {
        HttpProviderKind::Anthropic => {
            let Some(k) = key else {
                return Err(
                    "API key not configured; showing offline Anthropic catalog.".to_string()
                );
            };
            let url = format!("{base}/v1/models");
            let val = get_json(
                transport,
                &url,
                &[
                    ("x-api-key", k),
                    ("anthropic-version", ANTHROPIC_API_VERSION),
                ],
            )
            .await?;
            Ok(parse_anthropic_models_response(&val))
        }
        HttpProviderKind::OpenAi => {
            let Some(k) = key else {
                return Err("API key not configured; showing offline OpenAI catalog.".to_string());
            };
            let url = if base.ends_with("/v1") {
                format!("{base}/models")
            } else {
                format!("{base}/v1/models")
            };
            let auth = format!("Bearer {k}");
            let val = get_json(transport, &url, &[("authorization", &auth)]).await?;
            Ok(parse_openai_models_response(&val, AiProviderKind::OpenAi))
        }
        HttpProviderKind::Gemini => {
            let Some(k) = key else {
                return Err("API key not configured; showing offline Gemini catalog.".to_string());
            };
            let url = format!("{base}/v1beta/models");
            let val = get_json(transport, &url, &[("x-goog-api-key", k)]).await?;
            Ok(parse_gemini_models_response(&val))
        }
        HttpProviderKind::LocalOpenAi => {
            // Try Ollama native `/api/tags` first, then OpenAI-compatible `/v1/models`.
            let ollama_base = base.strip_suffix("/v1").unwrap_or(base);
            let tags_url = format!("{ollama_base}/api/tags");
            let auth_header = key.map(|k| format!("Bearer {k}"));
            let headers: Vec<(&str, &str)> = auth_header
                .as_deref()
                .map(|v| vec![("authorization", v)])
                .unwrap_or_default();

            if let Ok(val) = get_json(transport, &tags_url, &headers).await {
                let parsed = parse_ollama_tags_response(&val);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }

            let v1_url = if base.ends_with("/v1") {
                format!("{base}/models")
            } else {
                format!("{base}/v1/models")
            };
            let val = get_json(transport, &v1_url, &headers).await?;
            Ok(parse_openai_models_response(
                &val,
                AiProviderKind::LocalOpenAi,
            ))
        }
    }
}

async fn get_json(
    transport: &AiHttpTransport,
    url: &str,
    headers: &[(&str, &str)],
) -> Result<Value, String> {
    let mut req = transport
        .client()
        .get(url)
        .timeout(Duration::from_secs(DISCOVERY_TIMEOUT_SECS));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = req
        .send()
        .await
        .map_err(|err| format!("Model discovery request failed: {err}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!(
            "Model discovery endpoint returned HTTP {}",
            status.as_u16()
        ));
    }
    resp.json::<Value>()
        .await
        .map_err(|err| format!("Invalid model discovery JSON: {err}"))
}

/// Parses Anthropic `GET /v1/models` JSON into catalog-enriched entries.
pub fn parse_anthropic_models_response(val: &Value) -> Vec<ModelCatalogEntry> {
    let catalog = embedded_model_catalog();
    let Some(items) = val.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let display = item
            .get("display_name")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        out.push(catalog.fallback_entry_for_discovered(
            AiProviderKind::Anthropic,
            id.to_string(),
            display,
            None,
            None,
        ));
    }
    out
}

/// Parses OpenAI / OpenAI-compatible `GET /v1/models` JSON into catalog-enriched entries.
pub fn parse_openai_models_response(val: &Value, kind: AiProviderKind) -> Vec<ModelCatalogEntry> {
    let catalog = embedded_model_catalog();
    let Some(items) = val.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if kind == AiProviderKind::OpenAi && is_non_text_openai_model(id) {
            continue;
        }
        out.push(catalog.fallback_entry_for_discovered(kind, id.to_string(), None, None, None));
    }
    out
}

fn is_non_text_openai_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.starts_with("whisper")
        || lower.starts_with("tts-")
        || lower.starts_with("dall-e")
        || lower.starts_with("text-embedding")
        || lower.starts_with("omni-moderation")
        || lower.starts_with("babbage")
        || lower.starts_with("davinci")
        || lower.contains("embedding")
        || lower.contains("moderation")
        || lower.contains("transcribe")
        || lower.contains("realtime")
        || lower.contains("image-gen")
}

/// Parses Google Gemini `GET /v1beta/models` JSON, keeping `generateContent`-capable models.
pub fn parse_gemini_models_response(val: &Value) -> Vec<ModelCatalogEntry> {
    let catalog = embedded_model_catalog();
    let Some(items) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let supports_gen = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            .is_none_or(|methods| {
                methods.is_empty()
                    || methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
            });
        if !supports_gen {
            continue;
        }
        let raw_name = item
            .get("baseModelId")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let id = raw_name.strip_prefix("models/").unwrap_or(raw_name).trim();
        if id.is_empty() || id.to_ascii_lowercase().contains("embedding") {
            continue;
        }
        let display = item
            .get("displayName")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let ctx = item
            .get("inputTokenLimit")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let max_out = item
            .get("outputTokenLimit")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        out.push(catalog.fallback_entry_for_discovered(
            AiProviderKind::Gemini,
            id.to_string(),
            display,
            ctx,
            max_out,
        ));
    }
    out
}

/// Parses Ollama `GET /api/tags` JSON into catalog-enriched entries.
pub fn parse_ollama_tags_response(val: &Value) -> Vec<ModelCatalogEntry> {
    let catalog = embedded_model_catalog();
    let Some(items) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("name")
            .or_else(|| item.get("model"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        out.push(catalog.fallback_entry_for_discovered(
            AiProviderKind::LocalOpenAi,
            id.to_string(),
            None,
            None,
            None,
        ));
    }
    out
}
