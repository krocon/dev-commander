//! Low-latency Full-Line (Offline Local FIM) and opt-in Cloud AI Inline Ghost-Text Completion
//! engine (`crates/dc-ai`).

mod cache_post;
mod context;
mod coordinator;
#[cfg(test)]
mod tests;

pub use cache_post::{
    InlineCompletionCacheKey, InlineCompletionLruCache, build_cloud_fim_chat_request,
    build_ollama_fim_payload, build_openai_fim_payload, detect_local_fim_models,
    post_process_completion,
};
pub use context::{
    collect_index_signatures_for_completion, evaluate_inline_completion_status,
    extract_imports_from_source, is_inline_path_excluded, is_sensitive_inline_path,
    truncate_prefix_window, truncate_suffix_window, validate_local_fim_url,
};
pub use coordinator::InlineCompletionCoordinator;

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Default loopback Ollama endpoint used for zero-cloud local FIM.
pub const DEFAULT_LOCAL_FIM_BASE_URL: &str = "http://127.0.0.1:11434";

/// Default local FIM model name when none is explicitly configured.
pub const DEFAULT_LOCAL_FIM_MODEL: &str = "qwen2.5-coder:1.5b";

/// Documented latency target (ms) for Time-to-First-Ghost-Text with a local FIM model.
pub const TARGET_LOCAL_INLINE_LATENCY_MS: u64 = 300;

/// Documented latency target (ms) for Time-to-First-Ghost-Text with a fast cloud FIM model.
pub const TARGET_CLOUD_INLINE_LATENCY_MS: u64 = 600;

/// Maximum number of prefix-cache entries kept in memory.
pub const INLINE_COMPLETION_CACHE_CAPACITY: usize = 128;

pub(super) const MAX_LATENCY_SAMPLES: usize = 64;
pub(super) const MAX_RECENT_EDIT_CONTEXTS: usize = 4;
pub(super) const MAX_RECENT_EDIT_CHARS: usize = 240;
pub(super) const MAX_IMPORT_LINES: usize = 16;
pub(super) const MAX_INDEX_SIGNATURES: usize = 10;
pub(super) const MAX_INDEX_SIGNATURES_CHARS: usize = 1_200;

/// Maximum prefix window sent to FIM models (characters).
pub const MAX_PREFIX_CHARS: usize = 4_000;

/// Maximum suffix window sent to FIM models (characters).
pub const MAX_SUFFIX_CHARS: usize = 1_500;

/// Maximum prefix lines retained in the FIM window.
pub const MAX_PREFIX_LINES: usize = 80;

/// Maximum suffix lines retained in the FIM window.
pub const MAX_SUFFIX_LINES: usize = 30;

/// Maximum open-tab header snippets prepended to FIM context.
pub(super) const MAX_OPEN_TABS: usize = 3;

/// Maximum characters kept per open-tab header snippet.
pub(super) const MAX_OPEN_TAB_CHARS: usize = 400;

/// Maximum lines returned in single-line (full-line) mode.
pub const MAX_SINGLE_LINE_LINES: usize = 1;

/// Maximum lines returned in multi-line mode.
pub const MAX_MULTI_LINE_LINES: usize = 6;

pub(super) const LOCAL_FIM_TIMEOUT: Duration = Duration::from_secs(8);
pub(super) const LOCAL_DETECT_TIMEOUT: Duration = Duration::from_millis(1_500);
pub(super) const CLOUD_FIM_MAX_TOKENS_MULTI: u32 = 128;
pub(super) const LOCAL_FIM_MAX_TOKENS_MULTI: u32 = 160;
pub(super) const FIM_MAX_TOKENS_SINGLE: u32 = 64;

/// Execution mode for inline ghost-text completions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum InlineCompletionMode {
    Disabled,
    #[default]
    LocalFim,
    CloudFim,
}

/// Honest 4-state status bar indicator for inline completion availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum InlineCompletionStatusKind {
    Local,
    Cloud,
    Off,
    NoModel,
}

/// Rolling Time-to-First-Ghost-Text latency telemetry for inline completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionTelemetry {
    pub sample_count: u64,
    pub cache_hits: u64,
    #[ts(optional = nullable)]
    pub last_latency_ms: Option<u64>,
    #[ts(optional = nullable)]
    pub p50_latency_ms: Option<u64>,
    #[ts(optional = nullable)]
    pub p95_latency_ms: Option<u64>,
    pub target_local_ms: u64,
    pub target_cloud_ms: u64,
}

impl Default for InlineCompletionTelemetry {
    fn default() -> Self {
        Self {
            sample_count: 0,
            cache_hits: 0,
            last_latency_ms: None,
            p50_latency_ms: None,
            p95_latency_ms: None,
            target_local_ms: TARGET_LOCAL_INLINE_LATENCY_MS,
            target_cloud_ms: TARGET_CLOUD_INLINE_LATENCY_MS,
        }
    }
}

/// Honest status snapshot returned to the status bar & onboarding prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionStatusDto {
    pub state: InlineCompletionStatusKind,
    pub configured_mode: InlineCompletionMode,
    #[ts(optional = nullable)]
    pub active_model: Option<String>,
    #[ts(optional = nullable)]
    pub active_provider_label: Option<String>,
    pub local_models_count: usize,
    pub cloud_provider_available: bool,
    #[ts(optional = nullable)]
    pub cloud_provider_label: Option<String>,
    /// `true` ONLY when local FIM has no reachable model AND a cloud provider is configured
    /// AND the user has not yet explicitly opted in. Never silently enables cloud mode.
    pub cloud_opt_in_recommended: bool,
    pub telemetry: InlineCompletionTelemetry,
}

/// Compact recently-edited code location sent as additional FIM context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionRecentEdit {
    pub file_path: String,
    pub line: usize,
    pub snippet: String,
}

/// Compact header context from another open editor tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionOpenTabContext {
    pub path: String,
    pub language: String,
    pub header: String,
}

/// Request payload for inline FIM / ghost-text completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionRequest {
    pub request_id: String,
    #[serde(default)]
    pub buffer_id: String,
    pub file_path: String,
    pub language: String,
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default)]
    pub mode: InlineCompletionMode,
    #[serde(default = "default_multiline")]
    pub multiline: bool,
    #[serde(default = "default_max_candidates")]
    pub max_candidates: u8,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub base_url: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
    #[serde(default)]
    pub open_tabs: Vec<InlineCompletionOpenTabContext>,
    #[serde(default)]
    pub recent_edits: Vec<InlineCompletionRecentEdit>,
    #[serde(default)]
    pub imports: Vec<String>,
    #[serde(default)]
    pub index_signatures: Vec<String>,
}

fn default_multiline() -> bool {
    true
}

fn default_max_candidates() -> u8 {
    1
}

/// Single post-processed inline ghost-text suggestion candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionCandidate {
    pub text: String,
    pub display_text: String,
    pub provider_label: String,
    pub model: String,
    pub from_cache: bool,
}

/// Result returned by [`InlineCompletionCoordinator::complete`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCompletionResponse {
    pub request_id: String,
    pub candidates: Vec<InlineCompletionCandidate>,
    pub cancelled: bool,
    pub from_cache: bool,
    pub excluded_by_ignore: bool,
    pub redacted_secrets: usize,
    pub latency_ms: u64,
}

/// Discovered local Ollama FIM/coder model descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalFimModelInfo {
    pub name: String,
    pub family: String,
    pub size_bytes: u64,
    pub supports_native_fim: bool,
    pub recommended: bool,
}

/// FIM token family used when calling OpenAI-compatible `/v1/completions` endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FimTokenTemplate {
    Qwen,
    StarCoder,
    DeepSeek,
    CodeLlama,
}

impl FimTokenTemplate {
    /// Infers the appropriate FIM token template from a local model identifier.
    pub fn for_model(model: &str) -> Self {
        let lower = model.to_ascii_lowercase();
        if lower.contains("starcoder") {
            Self::StarCoder
        } else if lower.contains("deepseek") {
            Self::DeepSeek
        } else if lower.contains("codellama") || lower.contains("code-llama") {
            Self::CodeLlama
        } else {
            Self::Qwen
        }
    }

    /// Formats `prefix` and `suffix` into a model-specific FIM prompt string.
    pub fn format_prompt(self, prefix: &str, suffix: &str) -> String {
        match self {
            Self::Qwen => format!("<|fim_prefix|>{prefix}<|fim_suffix|>{suffix}<|fim_middle|>"),
            Self::StarCoder => format!("<fim_prefix>{prefix}<fim_suffix>{suffix}<fim_middle>"),
            Self::DeepSeek => {
                format!("<｜fim▁begin｜>{prefix}<｜fim▁hole｜>{suffix}<｜fim▁end｜>")
            }
            Self::CodeLlama => format!("<PRE> {prefix} <SUF>{suffix} <MID>"),
        }
    }
}
