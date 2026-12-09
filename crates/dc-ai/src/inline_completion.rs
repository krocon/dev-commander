//! Low-latency Full-Line (Offline Local FIM) and opt-in Cloud AI Inline Ghost-Text Completion
//! engine (`crates/dc-ai`).
//!
//! Features:
//! - Offline Local FIM via Ollama `/api/generate` (`prompt` + `suffix`) or OpenAI-compatible
//!   `/v1/completions` (LM Studio / `llama.cpp`) restricted strictly to loopback hosts.
//! - Opt-in Cloud AI FIM reusing configured `dc-ai` providers (`Anthropic`, `OpenAi`, `Gemini`).
//! - Privacy guardrails: sensitive file blocking (`.env*`, `*.pem`, `*.key`, `id_rsa`, ...),
//!   `.dcaiignore` / `.aiignore` enforcement, and `redact_agent_secrets` scrubbing prior to any
//!   outbound payload.
//! - 128-entry LRU prefix cache with 0 ms continuation slicing when the user types characters
//!   matching the start of a cached suggestion.
//! - Per-buffer cooperative request cancellation (`InlineCompletionCoordinator`) so newer
//!   keystrokes immediately abort any in-flight HTTP call.
//! - Post-processing: markdown fence stripping, FIM control-token scrubbing, suffix-overlap
//!   deduplication, and line-count capping (`1` for single-line / `6` for multi-line).

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{
    AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle, HttpProviderConfig,
    is_loopback_host, redact_secrets_in_text,
};
use crate::providers::AiChatRequest;
use crate::transport::{
    AiHttpTransport, CancellationHandle, MAX_LOCAL_JSON_RESPONSE_BYTES, read_bounded_response_bytes,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::WorkspaceIndexStore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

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

const MAX_LATENCY_SAMPLES: usize = 64;
const MAX_RECENT_EDIT_CONTEXTS: usize = 4;
const MAX_RECENT_EDIT_CHARS: usize = 240;
const MAX_IMPORT_LINES: usize = 16;
const MAX_INDEX_SIGNATURES: usize = 10;
const MAX_INDEX_SIGNATURES_CHARS: usize = 1_200;

/// Maximum prefix window sent to FIM models (characters).
pub const MAX_PREFIX_CHARS: usize = 4_000;

/// Maximum suffix window sent to FIM models (characters).
pub const MAX_SUFFIX_CHARS: usize = 1_500;

/// Maximum prefix lines retained in the FIM window.
pub const MAX_PREFIX_LINES: usize = 80;

/// Maximum suffix lines retained in the FIM window.
pub const MAX_SUFFIX_LINES: usize = 30;

/// Maximum open-tab header snippets prepended to FIM context.
const MAX_OPEN_TABS: usize = 3;

/// Maximum characters kept per open-tab header snippet.
const MAX_OPEN_TAB_CHARS: usize = 400;

/// Maximum lines returned in single-line (full-line) mode.
pub const MAX_SINGLE_LINE_LINES: usize = 1;

/// Maximum lines returned in multi-line mode.
pub const MAX_MULTI_LINE_LINES: usize = 6;

const LOCAL_FIM_TIMEOUT: Duration = Duration::from_secs(8);
const LOCAL_DETECT_TIMEOUT: Duration = Duration::from_millis(1_500);
const CLOUD_FIM_MAX_TOKENS_MULTI: u32 = 128;
const LOCAL_FIM_MAX_TOKENS_MULTI: u32 = 160;
const FIM_MAX_TOKENS_SINGLE: u32 = 64;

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

/// Returns `true` if `path` matches a hard-blocked sensitive secret/key filename
/// (`.env*`, `*.pem`, `*.key`, `id_rsa`, SSH keys, credential files).
pub fn is_sensitive_inline_path(path: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return false;
    }
    let file_name = normalized
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.is_empty() {
        return false;
    }

    if file_name == ".env" || file_name.starts_with(".env.") || file_name.ends_with(".env") {
        return true;
    }
    if file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
        || file_name.ends_with(".jks")
    {
        return true;
    }
    if matches!(
        file_name.as_str(),
        "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | ".npmrc"
            | ".netrc"
            | ".pypirc"
            | "credentials.json"
            | "secrets.json"
            | "secrets.yaml"
            | "secrets.yml"
    ) {
        return true;
    }
    false
}

/// Returns `true` if `file_path` must be excluded due to sensitive filename rules or `.dcaiignore`.
pub fn is_inline_path_excluded(file_path: &str, ignore_rules: Option<&AiIgnoreRules>) -> bool {
    if is_sensitive_inline_path(file_path) {
        return true;
    }
    ignore_rules.is_some_and(|rules| rules.is_ignored(file_path))
}

/// Validates that a local FIM endpoint is strictly a loopback address (`localhost`, `127.0.0.1`, `[::1]`).
pub fn validate_local_fim_url(raw_url: &str) -> DcResult<String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must be a valid URL",
        ));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid local FIM base URL '{trimmed}': {err}"),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Local FIM base URL must use http:// or https://, got '{}'",
                parsed.scheme()
            ),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must not contain embedded credentials",
        ));
    }
    let host = parsed.host_str().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must include a loopback host",
        )
    })?;
    if !is_loopback_host(host) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Local FIM mode only permits loopback hosts (localhost / 127.0.0.1 / [::1]); refused '{host}'"
            ),
        ));
    }
    Ok(trimmed.to_string())
}

/// Truncates `prefix` from the end, keeping at most `max_lines` lines and `max_chars` characters.
pub fn truncate_prefix_window(prefix: &str, max_chars: usize, max_lines: usize) -> String {
    if prefix.is_empty() || max_chars == 0 || max_lines == 0 {
        return String::new();
    }
    // Keep last `max_lines` lines without allocating a Vec of all lines.
    let mut line_start = 0usize;
    let mut newline_count = 0usize;
    for (idx, ch) in prefix.char_indices().rev() {
        if ch == '\n' {
            newline_count += 1;
            if newline_count >= max_lines {
                line_start = idx + 1;
                break;
            }
        }
    }
    let line_bounded = &prefix[line_start..];
    let total_chars = line_bounded.chars().count();
    if total_chars <= max_chars {
        return line_bounded.to_string();
    }
    let skip = total_chars - max_chars;
    let byte_start = line_bounded
        .char_indices()
        .nth(skip)
        .map_or(line_bounded.len(), |(idx, _)| idx);
    line_bounded[byte_start..].to_string()
}

/// Truncates `suffix` from the start, keeping at most `max_lines` lines and `max_chars` characters.
pub fn truncate_suffix_window(suffix: &str, max_chars: usize, max_lines: usize) -> String {
    if suffix.is_empty() || max_chars == 0 || max_lines == 0 {
        return String::new();
    }
    let mut line_end = suffix.len();
    let mut newline_count = 0usize;
    for (idx, ch) in suffix.char_indices() {
        if ch == '\n' {
            newline_count += 1;
            if newline_count >= max_lines {
                line_end = idx;
                break;
            }
        }
    }
    let line_bounded = &suffix[..line_end];
    if line_bounded.chars().count() <= max_chars {
        return line_bounded.to_string();
    }
    let byte_end = line_bounded
        .char_indices()
        .nth(max_chars)
        .map_or(line_bounded.len(), |(idx, _)| idx);
    line_bounded[..byte_end].to_string()
}

#[derive(Debug, Clone)]
struct SanitizedFimContext {
    prefix_with_tabs: String,
    raw_prefix: String,
    suffix: String,
    redacted_secrets: usize,
}

fn comment_prefix_for_language(language: &str) -> &'static str {
    match language.to_ascii_lowercase().as_str() {
        "python" | "shell" | "yaml" | "toml" | "dockerfile" => "#",
        "sql" => "--",
        _ => "//",
    }
}

fn build_sanitized_context(
    request: &InlineCompletionRequest,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Option<SanitizedFimContext> {
    if is_inline_path_excluded(&request.file_path, ignore_rules) {
        return None;
    }

    let mut redacted_secrets = 0usize;
    let bounded_prefix =
        truncate_prefix_window(&request.prefix, MAX_PREFIX_CHARS, MAX_PREFIX_LINES);
    let bounded_suffix =
        truncate_suffix_window(&request.suffix, MAX_SUFFIX_CHARS, MAX_SUFFIX_LINES);

    let (clean_prefix, prefix_redactions) = redact_agent_secrets(&bounded_prefix);
    redacted_secrets = redacted_secrets.saturating_add(prefix_redactions);

    let (clean_suffix, suffix_redactions) = redact_agent_secrets(&bounded_suffix);
    redacted_secrets = redacted_secrets.saturating_add(suffix_redactions);

    let mut header_preamble = String::new();
    let comment_sig = comment_prefix_for_language(&request.language);

    // 1. Imports from the current file (when outside the bounded prefix window).
    let mut included_imports = 0usize;
    for raw_imp in &request.imports {
        if included_imports >= MAX_IMPORT_LINES {
            break;
        }
        let trimmed_imp = raw_imp.trim();
        if trimmed_imp.is_empty() || clean_prefix.contains(trimmed_imp) {
            continue;
        }
        let (clean_imp, imp_red) = redact_agent_secrets(trimmed_imp);
        redacted_secrets = redacted_secrets.saturating_add(imp_red);
        header_preamble.push_str(&format!("{comment_sig} Import: {clean_imp}\n"));
        included_imports += 1;
    }

    // 2. Symbol signatures resolved from dc-index (already .dcaiignore-filtered, still redacted here).
    let mut sig_chars = 0usize;
    for sig in request.index_signatures.iter().take(MAX_INDEX_SIGNATURES) {
        let trimmed_sig = sig.trim();
        if trimmed_sig.is_empty() {
            continue;
        }
        let (clean_sig, sig_red) = redact_agent_secrets(trimmed_sig);
        redacted_secrets = redacted_secrets.saturating_add(sig_red);
        if sig_chars + clean_sig.len() > MAX_INDEX_SIGNATURES_CHARS {
            break;
        }
        header_preamble.push_str(&format!("{comment_sig} Symbol: {clean_sig}\n"));
        sig_chars += clean_sig.len();
    }

    // 3. Recently edited code locations (strictly .dcaiignore-filtered & secret-redacted).
    let mut included_edits = 0usize;
    for edit in &request.recent_edits {
        if included_edits >= MAX_RECENT_EDIT_CONTEXTS {
            break;
        }
        if edit.file_path.trim().is_empty()
            || is_inline_path_excluded(&edit.file_path, ignore_rules)
        {
            continue;
        }
        let clipped = truncate_suffix_window(&edit.snippet, MAX_RECENT_EDIT_CHARS, 6);
        let (clean_snip, edit_red) = redact_agent_secrets(&clipped);
        redacted_secrets = redacted_secrets.saturating_add(edit_red);
        let trimmed = clean_snip.trim();
        if trimmed.is_empty() {
            continue;
        }
        header_preamble.push_str(&format!(
            "{comment_sig} Recent edit: {}:{}\n",
            edit.file_path,
            edit.line.max(1)
        ));
        for line in trimmed.lines() {
            header_preamble.push_str(&format!("{comment_sig} {line}\n"));
        }
        included_edits += 1;
    }

    // 4. Open editor tabs.
    let mut included_tabs = 0usize;
    for tab in &request.open_tabs {
        if included_tabs >= MAX_OPEN_TABS {
            break;
        }
        if tab.path.trim().is_empty() || tab.path == request.file_path {
            continue;
        }
        if is_inline_path_excluded(&tab.path, ignore_rules) {
            continue;
        }
        let clipped_header = truncate_suffix_window(&tab.header, MAX_OPEN_TAB_CHARS, 12);
        let (clean_header, tab_redactions) = redact_agent_secrets(&clipped_header);
        redacted_secrets = redacted_secrets.saturating_add(tab_redactions);
        let trimmed = clean_header.trim();
        if trimmed.is_empty() {
            continue;
        }
        header_preamble.push_str(&format!("{comment_sig} Open tab: {}\n", tab.path));
        for line in trimmed.lines() {
            header_preamble.push_str(&format!("{comment_sig} {line}\n"));
        }
        included_tabs += 1;
    }

    let prefix_with_tabs = if header_preamble.is_empty() {
        clean_prefix.clone()
    } else {
        format!("{header_preamble}{clean_prefix}")
    };

    Some(SanitizedFimContext {
        prefix_with_tabs,
        raw_prefix: clean_prefix,
        suffix: clean_suffix,
        redacted_secrets,
    })
}

/// Extracts bounded import/use lines from a source file for extended inline-completion context.
pub fn extract_imports_from_source(source: &str, language: &str) -> Vec<String> {
    let lang = language.to_ascii_lowercase();
    let mut out = Vec::new();
    for line in source.lines().take(120) {
        let trimmed = line.trim();
        let is_import = match lang.as_str() {
            "rust" | "rs" => trimmed.starts_with("use ") || trimmed.starts_with("pub use "),
            "python" | "py" => trimmed.starts_with("import ") || trimmed.starts_with("from "),
            "java" => trimmed.starts_with("import "),
            _ => {
                trimmed.starts_with("import ")
                    || trimmed.starts_with("export ") && trimmed.contains(" from ")
                    || (trimmed.starts_with("const ") && trimmed.contains("require("))
            }
        };
        if is_import {
            out.push(trimmed.chars().take(160).collect());
            if out.len() >= MAX_IMPORT_LINES {
                break;
            }
        }
    }
    out
}

/// Queries `dc-index` for relevant symbol signatures referenced by `imports` or `prefix_tail`,
/// strictly filtering `.dcaiignore` / sensitive files and redacting any accidental secrets.
pub fn collect_index_signatures_for_completion(
    workspace_root: &Path,
    index_db_path: Option<&Path>,
    current_file_path: &str,
    imports: &[String],
    prefix_tail: &str,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Vec<String> {
    if !workspace_root.is_dir() {
        return Vec::new();
    }
    let Some(db_path) = index_db_path else {
        return Vec::new();
    };
    if !db_path.is_file() {
        return Vec::new();
    }
    let Ok(store) = WorkspaceIndexStore::open(db_path) else {
        return Vec::new();
    };

    let mut terms: BTreeSet<String> = BTreeSet::new();
    for imp in imports {
        for tok in imp.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if tok.len() >= 3
                && !matches!(
                    tok,
                    "import" | "from" | "export" | "type" | "const" | "use" | "crate" | "pub"
                )
            {
                terms.insert(tok.to_string());
            }
        }
    }
    for tok in prefix_tail
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .rev()
        .take(12)
    {
        if tok.len() >= 3 && tok.chars().next().is_some_and(char::is_alphabetic) {
            terms.insert(tok.to_string());
        }
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut signatures = Vec::new();
    let norm_current = current_file_path.replace('\\', "/");

    for term in terms.into_iter().take(6) {
        let Ok(hits) = store.search_symbols(&term, 4) else {
            continue;
        };
        for sym in hits {
            let norm_rel = sym.rel_path.replace('\\', "/");
            if norm_rel == norm_current
                || norm_current.ends_with(&format!("/{norm_rel}"))
                || is_inline_path_excluded(&norm_rel, ignore_rules)
            {
                continue;
            }
            let entry = format!("{:?} {} ({}:{})", sym.kind, sym.name, norm_rel, sym.line);
            let (clean, _) = redact_agent_secrets(&entry);
            if seen.insert(clean.clone()) {
                signatures.push(clean);
                if signatures.len() >= MAX_INDEX_SIGNATURES {
                    return signatures;
                }
            }
        }
    }
    signatures
}

/// Evaluates the honest 4-state inline completion status (`local` / `cloud` / `off` / `noModel`)
/// and whether an explicit opt-in Cloud-Completion onboarding prompt should be offered.
pub fn evaluate_inline_completion_status(
    configured_mode: InlineCompletionMode,
    cloud_opt_in_accepted: bool,
    local_models: &[LocalFimModelInfo],
    configured_local_model: Option<&str>,
    cloud_provider_label: Option<&str>,
    cloud_model: Option<&str>,
    telemetry: InlineCompletionTelemetry,
) -> InlineCompletionStatusDto {
    let cloud_available = cloud_provider_label.is_some();
    match configured_mode {
        InlineCompletionMode::Disabled => InlineCompletionStatusDto {
            state: InlineCompletionStatusKind::Off,
            configured_mode,
            active_model: None,
            active_provider_label: None,
            local_models_count: local_models.len(),
            cloud_provider_available: cloud_available,
            cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
            cloud_opt_in_recommended: false,
            telemetry,
        },
        InlineCompletionMode::LocalFim => {
            if let Some(first) = local_models.first() {
                let model_name = configured_local_model
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| first.name.clone());
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::Local,
                    configured_mode,
                    active_model: Some(model_name),
                    active_provider_label: Some("Local FIM (Ollama)".to_string()),
                    local_models_count: local_models.len(),
                    cloud_provider_available: cloud_available,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            } else {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::NoModel,
                    configured_mode,
                    active_model: None,
                    active_provider_label: None,
                    local_models_count: 0,
                    cloud_provider_available: cloud_available,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    // Offer opt-in ONLY when no local model runs, a cloud provider IS configured,
                    // and the user has not already consented.
                    cloud_opt_in_recommended: cloud_available && !cloud_opt_in_accepted,
                    telemetry,
                }
            }
        }
        InlineCompletionMode::CloudFim => {
            if cloud_available {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::Cloud,
                    configured_mode,
                    active_model: cloud_model.map(ToOwned::to_owned),
                    active_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    local_models_count: local_models.len(),
                    cloud_provider_available: true,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            } else {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::NoModel,
                    configured_mode,
                    active_model: None,
                    active_provider_label: None,
                    local_models_count: local_models.len(),
                    cloud_provider_available: false,
                    cloud_provider_label: None,
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            }
        }
    }
}

/// Strips markdown fences, leaked FIM control tokens, trailing suffix overlap, and enforces line limits.
pub fn post_process_completion(
    raw: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n");
    let without_tokens = strip_fim_control_tokens(&normalized);
    let without_fences = strip_markdown_fences(&without_tokens);

    // Avoid echoing the incomplete current line if a cloud LLM repeated the prefix tail.
    let without_prefix_echo = strip_prefix_line_echo(&without_fences, prefix);

    // Enforce max line limit: 1 for single-line / 6 for multi-line.
    let max_lines = if multiline {
        MAX_MULTI_LINE_LINES
    } else {
        MAX_SINGLE_LINE_LINES
    };
    let line_limited = enforce_line_limit(&without_prefix_echo, max_lines);

    // Deduplicate overlap with the beginning of the existing suffix text.
    let deduped = deduplicate_suffix_overlap(&line_limited, suffix);

    let final_text = deduped.trim_end_matches('\n');
    if final_text.trim().is_empty() {
        return None;
    }
    Some(final_text.to_string())
}

fn strip_fim_control_tokens(input: &str) -> String {
    const TOKENS: &[&str] = &[
        "<|fim_middle|>",
        "<|fim_prefix|>",
        "<|fim_suffix|>",
        "<|endoftext|>",
        "<|file_sep|>",
        "<|eot_id|>",
        "<fim_middle>",
        "<fim_prefix>",
        "<fim_suffix>",
        "<｜fim▁begin｜>",
        "<｜fim▁hole｜>",
        "<｜fim▁end｜>",
        "<PRE>",
        "<SUF>",
        "<MID>",
        "<EOT>",
    ];
    let mut out = input.to_string();
    for tok in TOKENS {
        if out.contains(tok) {
            out = out.replace(tok, "");
        }
    }
    out
}

fn strip_markdown_fences(input: &str) -> String {
    let trimmed_start = input.trim_start_matches(['\n', '\r']);
    if let Some(after_open) = trimmed_start.strip_prefix("```") {
        let body = match after_open.find('\n') {
            Some(nl) => &after_open[nl + 1..],
            None => return String::new(),
        };
        let without_close = match body.rfind("```") {
            Some(close_idx) => &body[..close_idx],
            None => body,
        };
        return without_close.trim_end_matches('\n').to_string();
    }
    if let Some(fence_idx) = input.find("\n```") {
        return input[..fence_idx].to_string();
    }
    input.to_string()
}

fn strip_prefix_line_echo(candidate: &str, prefix: &str) -> String {
    let current_line = prefix.rsplit('\n').next().unwrap_or("");
    let trimmed_line = current_line.trim();
    if trimmed_line.len() >= 4
        && let Some(rest) = candidate.strip_prefix(current_line)
        && !rest.trim().is_empty()
    {
        return rest.to_string();
    }
    candidate.to_string()
}

fn enforce_line_limit(input: &str, max_lines: usize) -> String {
    if max_lines == 0 {
        return String::new();
    }
    if max_lines == 1 {
        let first_line = input.split('\n').next().unwrap_or("");
        return first_line.to_string();
    }
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').take(max_lines).enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn deduplicate_suffix_overlap(candidate: &str, suffix: &str) -> String {
    if candidate.is_empty() || suffix.is_empty() {
        return candidate.to_string();
    }
    let suffix_head = suffix.split('\n').next().unwrap_or("");
    let suffix_trimmed = suffix_head.trim_start();
    let probe = if suffix_head.is_empty() {
        suffix_trimmed
    } else {
        suffix_head
    };
    if probe.is_empty() {
        return candidate.to_string();
    }

    let max_check_bytes = candidate.len().min(probe.len()).min(128);
    // Walk down from longest possible overlap on valid UTF-8 char boundaries.
    for overlap in (1..=max_check_bytes).rev() {
        if !probe.is_char_boundary(overlap) {
            continue;
        }
        let cand_start = candidate.len() - overlap;
        if !candidate.is_char_boundary(cand_start) {
            continue;
        }
        if candidate[cand_start..] == probe[..overlap] {
            return candidate[..cand_start].to_string();
        }
    }
    candidate.to_string()
}

fn fnv1a_64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Clone)]
struct CacheEntry {
    file_path: String,
    language: String,
    mode: InlineCompletionMode,
    multiline: bool,
    suffix_hash: u64,
    prefix: String,
    candidates: Vec<InlineCompletionCandidate>,
}

/// 128-entry LRU prefix cache supporting 0 ms continuation slicing as the user types through
/// a previously predicted completion.
#[derive(Debug)]
pub struct InlineCompletionLruCache {
    capacity: usize,
    entries: VecDeque<CacheEntry>,
}

impl Default for InlineCompletionLruCache {
    fn default() -> Self {
        Self::new(INLINE_COMPLETION_CACHE_CAPACITY)
    }
}

/// Lookup/insert key for [`InlineCompletionLruCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineCompletionCacheKey<'a> {
    pub file_path: &'a str,
    pub language: &'a str,
    pub mode: InlineCompletionMode,
    pub multiline: bool,
    pub prefix: &'a str,
    pub suffix: &'a str,
}

impl InlineCompletionLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Looks up an exact prefix hit OR a prefix-continuation match where the user typed the first
    /// characters of a cached candidate, returning remaining sliced text in 0 ms.
    pub fn lookup_or_continue(
        &mut self,
        key: InlineCompletionCacheKey<'_>,
    ) -> Option<Vec<InlineCompletionCandidate>> {
        let suffix_hash = fnv1a_64(key.suffix);

        // Pass 1: Exact prefix match (most recent first).
        if let Some(idx) = self.entries.iter().rposition(|e| {
            e.file_path == key.file_path
                && e.language == key.language
                && e.mode == key.mode
                && e.multiline == key.multiline
                && e.suffix_hash == suffix_hash
                && e.prefix == key.prefix
        }) && let Some(entry) = self.entries.remove(idx)
        {
            let candidates = entry
                .candidates
                .iter()
                .map(|c| InlineCompletionCandidate {
                    from_cache: true,
                    ..c.clone()
                })
                .collect();
            self.entries.push_back(entry);
            return Some(candidates);
        }

        // Pass 2: Prefix continuation slicing (0 ms as user types matching prefix chars).
        let mut best_match: Option<(usize, Vec<InlineCompletionCandidate>)> = None;
        for (idx, entry) in self.entries.iter().enumerate().rev() {
            if entry.file_path != key.file_path
                || entry.language != key.language
                || entry.mode != key.mode
                || entry.multiline != key.multiline
                || entry.suffix_hash != suffix_hash
            {
                continue;
            }
            if key.prefix.len() <= entry.prefix.len() || !key.prefix.starts_with(&entry.prefix) {
                continue;
            }
            let typed_delta = &key.prefix[entry.prefix.len()..];
            if typed_delta.is_empty() {
                continue;
            }
            let sliced: Vec<InlineCompletionCandidate> = entry
                .candidates
                .iter()
                .filter_map(|cand| {
                    let remainder = cand.text.strip_prefix(typed_delta)?;
                    if remainder.trim().is_empty() {
                        return None;
                    }
                    Some(InlineCompletionCandidate {
                        text: remainder.to_string(),
                        display_text: remainder.to_string(),
                        provider_label: cand.provider_label.clone(),
                        model: cand.model.clone(),
                        from_cache: true,
                    })
                })
                .collect();
            if !sliced.is_empty() {
                best_match = Some((idx, sliced));
                break;
            }
        }

        if let Some((idx, sliced)) = best_match {
            if let Some(entry) = self.entries.remove(idx) {
                self.entries.push_back(entry);
            }
            return Some(sliced);
        }

        None
    }

    pub fn insert(
        &mut self,
        key: InlineCompletionCacheKey<'_>,
        candidates: Vec<InlineCompletionCandidate>,
    ) {
        if candidates.is_empty() {
            return;
        }
        let suffix_hash = fnv1a_64(key.suffix);
        if let Some(existing_idx) = self.entries.iter().position(|e| {
            e.file_path == key.file_path
                && e.language == key.language
                && e.mode == key.mode
                && e.multiline == key.multiline
                && e.suffix_hash == suffix_hash
                && e.prefix == key.prefix
        }) {
            self.entries.remove(existing_idx);
        }
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(CacheEntry {
            file_path: key.file_path.to_string(),
            language: key.language.to_string(),
            mode: key.mode,
            multiline: key.multiline,
            suffix_hash,
            prefix: key.prefix.to_string(),
            candidates,
        });
    }
}

/// Builds an Ollama `/api/generate` JSON payload using native `prompt` + `suffix` FIM fields.
pub fn build_ollama_fim_payload(model: &str, prefix: &str, suffix: &str, multiline: bool) -> Value {
    let max_tokens = if multiline {
        LOCAL_FIM_MAX_TOKENS_MULTI
    } else {
        FIM_MAX_TOKENS_SINGLE
    };
    let stop: Vec<&str> = if multiline {
        vec!["```", "<|endoftext|>", "<|file_sep|>"]
    } else {
        vec!["\n\n", "\n", "```", "<|endoftext|>"]
    };
    json!({
        "model": model,
        "prompt": prefix,
        "suffix": suffix,
        "stream": false,
        "options": {
            "temperature": 0.0,
            "num_predict": max_tokens,
            "stop": stop,
        }
    })
}

/// Builds an OpenAI-compatible `/v1/completions` JSON payload with model-appropriate FIM tokens.
pub fn build_openai_fim_payload(
    model: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
    max_candidates: u8,
) -> Value {
    let template = FimTokenTemplate::for_model(model);
    let prompt = template.format_prompt(prefix, suffix);
    let max_tokens = if multiline {
        LOCAL_FIM_MAX_TOKENS_MULTI
    } else {
        FIM_MAX_TOKENS_SINGLE
    };
    let stop: Vec<&str> = if multiline {
        vec!["```", "<|endoftext|>", "<|file_sep|>", "<EOT>"]
    } else {
        vec!["\n\n", "\n", "```", "<|endoftext|>", "<EOT>"]
    };
    json!({
        "model": model,
        "prompt": prompt,
        "max_tokens": max_tokens,
        "temperature": 0.0,
        "n": max_candidates.clamp(1, 3),
        "stop": stop,
    })
}

/// Builds a compact Cloud FIM [`AiChatRequest`] (`max_tokens: 128` multi-line / `64` single-line,
/// `temperature: 0.0`) reusing `dc-ai`'s existing Anthropic/OpenAI/Gemini providers.
pub fn build_cloud_fim_chat_request(
    model: &str,
    file_path: &str,
    language: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
) -> AiChatRequest {
    let line_rule = if multiline {
        "Return at most 6 lines of code."
    } else {
        "Return at most 1 single line of code (no newlines)."
    };
    let system_prompt = format!(
        "You are an ultra-concise Fill-in-the-Middle (FIM) code completion engine. \
         Output ONLY the exact raw code to insert between <PREFIX> and <SUFFIX>. \
         Do NOT include explanations, prose, or markdown code fences (```). \
         Do NOT repeat text already present in <PREFIX> or <SUFFIX>. {line_rule}"
    );
    let user_prompt = format!(
        "<FILE>{file_path}</FILE>\n<LANGUAGE>{language}</LANGUAGE>\n<PREFIX>\n{prefix}\n</PREFIX>\n<SUFFIX>\n{suffix}\n</SUFFIX>"
    );
    AiChatRequest {
        model: model.to_string(),
        system_prompt: Some(system_prompt),
        messages: vec![ChatMessage::text(
            "fim-user",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(if multiline {
            CLOUD_FIM_MAX_TOKENS_MULTI
        } else {
            FIM_MAX_TOKENS_SINGLE
        }),
        temperature: Some(0.0),
        enable_prompt_caching: false,
        stream: false,
        ..AiChatRequest::default()
    }
}

fn is_openai_completions_url(base_url: &str) -> bool {
    let trimmed = base_url.trim_end_matches('/');
    trimmed.ends_with("/v1") || trimmed.ends_with("/v1/completions")
}

fn is_fim_coder_model(name: &str, family: &str) -> (bool, bool) {
    let combined = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        family.to_ascii_lowercase()
    );
    let recommended = combined.contains("qwen2.5-coder")
        || combined.contains("qwen-coder")
        || combined.contains("starcoder2")
        || combined.contains("deepseek-coder")
        || combined.contains("codestral");
    let supports_fim = recommended
        || combined.contains("starcoder")
        || combined.contains("codellama")
        || combined.contains("codegemma")
        || combined.contains("yi-coder")
        || combined.contains("granite-code")
        || combined.contains("coder");
    (supports_fim, recommended)
}

/// Probes a local loopback Ollama server (`GET /api/tags`) and lists installed models annotated
/// with FIM support. Returns an empty `Vec` cleanly when Ollama is offline or unreachable.
pub async fn detect_local_fim_models(
    base_url: Option<&str>,
    transport: &AiHttpTransport,
) -> DcResult<Vec<LocalFimModelInfo>> {
    let raw_base = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_LOCAL_FIM_BASE_URL);
    let validated = validate_local_fim_url(raw_base)?;
    let root = validated
        .trim_end_matches("/v1/completions")
        .trim_end_matches("/v1")
        .trim_end_matches('/');
    let tags_url = format!("{root}/api/tags");

    let response = match transport
        .client()
        .get(&tags_url)
        .timeout(LOCAL_DETECT_TIMEOUT)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_redirection() => {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refusing HTTP redirect on local FIM model discovery endpoint",
            ));
        }
        Ok(resp) if resp.status().is_success() => resp,
        _ => return Ok(Vec::new()),
    };

    let Some(bytes) = read_bounded_response_bytes(
        response,
        MAX_LOCAL_JSON_RESPONSE_BYTES,
        None,
        "Local FIM model discovery",
    )
    .await?
    else {
        return Ok(Vec::new());
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(Vec::new());
    };
    let Some(models_arr) = payload.get("models").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(models_arr.len());
    for entry in models_arr {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        let lower_name = name.to_ascii_lowercase();
        let family = entry
            .get("details")
            .and_then(|d| d.get("family"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let lower_family = family.to_ascii_lowercase();
        // Skip pure embedding models (e.g. bge-m3, nomic-embed-text, bert) which cannot perform FIM.
        if lower_name.contains("embed")
            || lower_name.starts_with("bge-")
            || lower_family.contains("bert")
        {
            continue;
        }
        let size_bytes = entry.get("size").and_then(Value::as_u64).unwrap_or(0);
        let (supports_native_fim, recommended) = is_fim_coder_model(name, &family);
        out.push(LocalFimModelInfo {
            name: name.to_string(),
            family,
            size_bytes,
            supports_native_fim,
            recommended,
        });
    }

    out.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| b.supports_native_fim.cmp(&a.supports_native_fim))
            .then_with(|| a.size_bytes.cmp(&b.size_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}

#[derive(Default)]
struct CoordinatorState {
    in_flight_by_buffer: HashMap<String, (String, CancellationHandle)>,
    in_flight_by_request: HashMap<String, CancellationHandle>,
}

#[derive(Default)]
struct LatencyMetrics {
    samples: VecDeque<u64>,
    sample_count: u64,
    cache_hits: u64,
    last_latency_ms: Option<u64>,
}

impl LatencyMetrics {
    fn record(&mut self, latency_ms: u64, from_cache: bool) {
        self.sample_count = self.sample_count.saturating_add(1);
        if from_cache {
            self.cache_hits = self.cache_hits.saturating_add(1);
        }
        self.last_latency_ms = Some(latency_ms);
        if self.samples.len() >= MAX_LATENCY_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(latency_ms);
    }

    fn snapshot(&self) -> InlineCompletionTelemetry {
        let mut sorted: Vec<u64> = self.samples.iter().copied().collect();
        sorted.sort_unstable();
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        InlineCompletionTelemetry {
            sample_count: self.sample_count,
            cache_hits: self.cache_hits,
            last_latency_ms: self.last_latency_ms,
            p50_latency_ms: p50,
            p95_latency_ms: p95,
            target_local_ms: TARGET_LOCAL_INLINE_LATENCY_MS,
            target_cloud_ms: TARGET_CLOUD_INLINE_LATENCY_MS,
        }
    }
}

fn percentile(sorted: &[u64], pct: usize) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len().saturating_sub(1)) * pct) / 100;
    sorted.get(idx).copied()
}

/// Coordinates per-buffer request cancellation, latency telemetry, and the 128-entry LRU
/// continuation cache across concurrent Tauri inline-completion invocations.
pub struct InlineCompletionCoordinator {
    cache: StdMutex<InlineCompletionLruCache>,
    state: Arc<StdMutex<CoordinatorState>>,
    metrics: StdMutex<LatencyMetrics>,
}

impl Default for InlineCompletionCoordinator {
    fn default() -> Self {
        Self::new(INLINE_COMPLETION_CACHE_CAPACITY)
    }
}

impl InlineCompletionCoordinator {
    pub fn new(cache_capacity: usize) -> Self {
        Self {
            cache: StdMutex::new(InlineCompletionLruCache::new(cache_capacity)),
            state: Arc::new(StdMutex::new(CoordinatorState::default())),
            metrics: StdMutex::new(LatencyMetrics::default()),
        }
    }

    /// Returns a snapshot of measured Time-to-First-Ghost-Text latency telemetry.
    pub fn telemetry_snapshot(&self) -> InlineCompletionTelemetry {
        self.metrics
            .lock()
            .map(|m| m.snapshot())
            .unwrap_or_default()
    }

    fn record_latency(&self, latency_ms: u64, from_cache: bool) {
        if let Ok(mut m) = self.metrics.lock() {
            m.record(latency_ms, from_cache);
        }
    }

    /// Cancels an active inline-completion request by `request_id` (or buffer key).
    pub fn cancel_request(&self, request_id: &str) -> bool {
        let mut cancelled = false;
        if let Ok(mut guard) = self.state.lock() {
            if let Some(handle) = guard.in_flight_by_request.remove(request_id) {
                handle.cancel();
                cancelled = true;
            }
            if let Some((_, handle)) = guard.in_flight_by_buffer.remove(request_id) {
                handle.cancel();
                cancelled = true;
            }
        }
        cancelled
    }

    /// Clears the in-memory LRU prefix cache.
    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    /// Executes an inline-completion request with privacy checks, 0 ms LRU continuation cache,
    /// per-buffer cancellation of older in-flight calls, and FIM post-processing.
    pub async fn complete(
        &self,
        request: &InlineCompletionRequest,
        cloud_provider: Option<(&ApiProviderConfig, Option<&str>)>,
        transport: &AiHttpTransport,
    ) -> DcResult<InlineCompletionResponse> {
        let started = Instant::now();

        if request.mode == InlineCompletionMode::Disabled {
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: Vec::new(),
                cancelled: false,
                from_cache: false,
                excluded_by_ignore: false,
                redacted_secrets: 0,
                latency_ms: 0,
            });
        }

        let buffer_key = if request.buffer_id.trim().is_empty() {
            request.file_path.clone()
        } else {
            request.buffer_id.clone()
        };

        // Immediately abort any previous in-flight request for this buffer.
        let cancel = CancellationHandle::new();
        {
            let mut guard = self.state.lock().map_err(|_| {
                DcError::new(
                    DcErrorCode::Internal,
                    "Inline completion coordinator lock poisoned",
                )
            })?;
            if let Some((prev_req_id, prev_handle)) = guard.in_flight_by_buffer.insert(
                buffer_key.clone(),
                (request.request_id.clone(), cancel.clone()),
            ) {
                prev_handle.cancel();
                guard.in_flight_by_request.remove(&prev_req_id);
            }
            guard
                .in_flight_by_request
                .insert(request.request_id.clone(), cancel.clone());
        }
        let _cleanup = InFlightCleanupGuard {
            state: Arc::clone(&self.state),
            buffer_key,
            request_id: request.request_id.clone(),
        };

        // Load workspace `.dcaiignore` / `.aiignore` rules off the async runtime thread.
        let ignore_rules = match request
            .workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            Some(root) => {
                tokio::task::spawn_blocking(move || AiIgnoreRules::load_from_workspace(&root).ok())
                    .await
                    .ok()
                    .flatten()
            }
            None => None,
        };

        // Enforce sensitive-file blocking + `.dcaiignore` + secret redaction BEFORE cache or network.
        let Some(sanitized) = build_sanitized_context(request, ignore_rules.as_ref()) else {
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: Vec::new(),
                cancelled: false,
                from_cache: false,
                excluded_by_ignore: true,
                redacted_secrets: 0,
                latency_ms: started.elapsed().as_millis() as u64,
            });
        };

        // 0 ms LRU prefix cache & continuation slicing lookup.
        let cache_key = InlineCompletionCacheKey {
            file_path: &request.file_path,
            language: &request.language,
            mode: request.mode,
            multiline: request.multiline,
            prefix: &sanitized.raw_prefix,
            suffix: &sanitized.suffix,
        };
        if let Ok(mut cache) = self.cache.lock()
            && let Some(cached) = cache.lookup_or_continue(cache_key)
        {
            self.record_latency(0, true);
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: cached,
                cancelled: false,
                from_cache: true,
                excluded_by_ignore: false,
                redacted_secrets: sanitized.redacted_secrets,
                latency_ms: 0,
            });
        }

        if cancel.is_cancelled() {
            return Ok(cancelled_response(
                &request.request_id,
                sanitized.redacted_secrets,
                started,
            ));
        }

        let max_candidates = request.max_candidates.clamp(1, 3);
        let raw_results = match request.mode {
            InlineCompletionMode::Disabled => Vec::new(),
            InlineCompletionMode::LocalFim => {
                self.execute_local_fim(request, &sanitized, max_candidates, transport, &cancel)
                    .await?
            }
            InlineCompletionMode::CloudFim => {
                let Some((provider_cfg, api_key)) = cloud_provider else {
                    return Ok(InlineCompletionResponse {
                        request_id: request.request_id.clone(),
                        candidates: Vec::new(),
                        cancelled: false,
                        from_cache: false,
                        excluded_by_ignore: false,
                        redacted_secrets: sanitized.redacted_secrets,
                        latency_ms: started.elapsed().as_millis() as u64,
                    });
                };
                self.execute_cloud_fim(
                    request,
                    &sanitized,
                    provider_cfg,
                    api_key,
                    ignore_rules.as_ref(),
                    transport,
                    &cancel,
                )
                .await?
            }
        };

        if cancel.is_cancelled() {
            return Ok(cancelled_response(
                &request.request_id,
                sanitized.redacted_secrets,
                started,
            ));
        }

        let mut candidates = Vec::new();
        for (raw_text, provider_label, model_name) in raw_results {
            if let Some(processed) = post_process_completion(
                &raw_text,
                &sanitized.raw_prefix,
                &sanitized.suffix,
                request.multiline,
            ) && !candidates
                .iter()
                .any(|c: &InlineCompletionCandidate| c.text == processed)
            {
                candidates.push(InlineCompletionCandidate {
                    display_text: processed.clone(),
                    text: processed,
                    provider_label,
                    model: model_name,
                    from_cache: false,
                });
            }
        }

        if !candidates.is_empty()
            && let Ok(mut cache) = self.cache.lock()
        {
            cache.insert(cache_key, candidates.clone());
        }

        let elapsed_ms = started.elapsed().as_millis() as u64;
        if !candidates.is_empty() {
            self.record_latency(elapsed_ms, false);
        }

        Ok(InlineCompletionResponse {
            request_id: request.request_id.clone(),
            candidates,
            cancelled: false,
            from_cache: false,
            excluded_by_ignore: false,
            redacted_secrets: sanitized.redacted_secrets,
            latency_ms: elapsed_ms,
        })
    }

    async fn execute_local_fim(
        &self,
        request: &InlineCompletionRequest,
        sanitized: &SanitizedFimContext,
        max_candidates: u8,
        transport: &AiHttpTransport,
        cancel: &CancellationHandle,
    ) -> DcResult<Vec<(String, String, String)>> {
        let raw_base = request
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOCAL_FIM_BASE_URL);
        let base_url = validate_local_fim_url(raw_base)?;
        let model = request
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOCAL_FIM_MODEL)
            .to_string();

        if is_openai_completions_url(&base_url) {
            let endpoint = if base_url.ends_with("/v1/completions") {
                base_url
            } else {
                format!("{base_url}/completions")
            };
            let body = build_openai_fim_payload(
                &model,
                &sanitized.prefix_with_tabs,
                &sanitized.suffix,
                request.multiline,
                max_candidates,
            );
            let Some(val) = send_local_json_post(transport, &endpoint, &body, cancel).await? else {
                return Ok(Vec::new());
            };
            let mut results = Vec::new();
            if let Some(choices) = val.get("choices").and_then(Value::as_array) {
                for choice in choices {
                    if let Some(text) = choice.get("text").and_then(Value::as_str) {
                        results.push((
                            text.to_string(),
                            "Local FIM (OpenAI-Compatible)".to_string(),
                            model.clone(),
                        ));
                    }
                }
            }
            return Ok(results);
        }

        // Default: Ollama native `/api/generate` with `prompt` + `suffix`.
        let endpoint = format!("{base_url}/api/generate");
        let body = build_ollama_fim_payload(
            &model,
            &sanitized.prefix_with_tabs,
            &sanitized.suffix,
            request.multiline,
        );
        let Some(val) = send_local_json_post(transport, &endpoint, &body, cancel).await? else {
            return Ok(Vec::new());
        };
        let mut results = Vec::new();
        if let Some(text) = val.get("response").and_then(Value::as_str) {
            results.push((text.to_string(), "Local FIM (Ollama)".to_string(), model));
        }
        Ok(results)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_cloud_fim(
        &self,
        request: &InlineCompletionRequest,
        sanitized: &SanitizedFimContext,
        provider_cfg: &ApiProviderConfig,
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        transport: &AiHttpTransport,
        cancel: &CancellationHandle,
    ) -> DcResult<Vec<(String, String, String)>> {
        let http_cfg =
            HttpProviderConfig::try_from_for_workflow(provider_cfg, AiWorkflow::InlineFim)?;
        let model = request
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| http_cfg.model());
        let chat_req = build_cloud_fim_chat_request(
            model,
            &request.file_path,
            &request.language,
            &sanitized.prefix_with_tabs,
            &sanitized.suffix,
            request.multiline,
        );
        let result = transport
            .complete_chat(&http_cfg, &chat_req, api_key, ignore_rules, cancel)
            .await?;
        if result.cancelled || result.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![(
            result.text,
            provider_cfg.label.clone(),
            model.to_string(),
        )])
    }
}

struct InFlightCleanupGuard {
    state: Arc<StdMutex<CoordinatorState>>,
    buffer_key: String,
    request_id: String,
}

impl Drop for InFlightCleanupGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.in_flight_by_request.remove(&self.request_id);
            let matches_current = guard
                .in_flight_by_buffer
                .get(&self.buffer_key)
                .is_some_and(|(id, _)| id == &self.request_id);
            if matches_current {
                guard.in_flight_by_buffer.remove(&self.buffer_key);
            }
        }
    }
}

fn cancelled_response(
    request_id: &str,
    redacted_secrets: usize,
    started: Instant,
) -> InlineCompletionResponse {
    InlineCompletionResponse {
        request_id: request_id.to_string(),
        candidates: Vec::new(),
        cancelled: true,
        from_cache: false,
        excluded_by_ignore: false,
        redacted_secrets,
        latency_ms: started.elapsed().as_millis() as u64,
    }
}

async fn send_local_json_post(
    transport: &AiHttpTransport,
    url: &str,
    body: &Value,
    cancel: &CancellationHandle,
) -> DcResult<Option<Value>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let req = transport
        .client()
        .post(url)
        .timeout(LOCAL_FIM_TIMEOUT)
        .json(body);

    let send_res = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(None),
        res = req.send() => res,
    };

    let response = match send_res {
        Ok(resp) => resp,
        Err(err) => {
            // Local FIM servers (Ollama / LM Studio) may simply not be running; fail honestly
            // without crashing the editor when connection is refused.
            if err.is_connect() || err.is_timeout() {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!(
                    "Local FIM HTTP error: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            ));
        }
    };

    if response.status().is_redirection() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Refusing HTTP redirect on local FIM endpoint",
        ));
    }
    if !response.status().is_success() {
        return Ok(None);
    }

    let Some(bytes) = read_bounded_response_bytes(
        response,
        MAX_LOCAL_JSON_RESPONSE_BYTES,
        Some(cancel),
        "Local FIM",
    )
    .await?
    else {
        return Ok(None);
    };

    let parsed: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Invalid JSON from local FIM server: {err}"),
        )
    })?;
    Ok(Some(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http_server<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
    where
        F: Fn(String, String) -> (u16, String, Duration) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback mock server");
        let addr = listener.local_addr().expect("local addr");
        let handler = Arc::new(handler);

        let join = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 32 * 1024];
                    let mut total = 0usize;
                    let mut expected_body_len: Option<usize> = None;
                    let mut header_end: Option<usize> = None;

                    loop {
                        let Ok(n) = stream.read(&mut buf[total..]).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        total += n;
                        let so_far = String::from_utf8_lossy(&buf[..total]);
                        if header_end.is_none()
                            && let Some(pos) = so_far.find("\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            for line in so_far[..pos].lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    expected_body_len = v.trim().parse::<usize>().ok();
                                }
                            }
                        }
                        if let Some(h_end) = header_end {
                            let body_have = total.saturating_sub(h_end);
                            if body_have >= expected_body_len.unwrap_or(0) {
                                break;
                            }
                        }
                        if total == buf.len() {
                            break;
                        }
                    }

                    let raw_req = String::from_utf8_lossy(&buf[..total]).into_owned();
                    let path = raw_req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let body = header_end
                        .map(|end| raw_req[end..].to_string())
                        .unwrap_or_default();

                    let (status, resp_body, delay) = h(path, body);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let status_text = if status == 200 { "OK" } else { "ERROR" };
                    let http = format!(
                        "HTTP/1.1 {status} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    );
                    let _ = stream.write_all(http.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        (format!("http://{addr}"), join)
    }

    #[test]
    fn fim_templates_format_qwen_starcoder_deepseek_and_codellama() {
        assert_eq!(
            FimTokenTemplate::for_model("qwen2.5-coder:1.5b").format_prompt("fn a()", "}"),
            "<|fim_prefix|>fn a()<|fim_suffix|>}".to_string() + "<|fim_middle|>"
        );
        assert_eq!(
            FimTokenTemplate::for_model("qwen2.5-coder:3b").format_prompt("let x = ", ";"),
            "<|fim_prefix|>let x = <|fim_suffix|>;<|fim_middle|>"
        );
        assert_eq!(
            FimTokenTemplate::for_model("starcoder2:3b").format_prompt("let x = ", ";"),
            "<fim_prefix>let x = <fim_suffix>;<fim_middle>"
        );
        assert_eq!(
            FimTokenTemplate::for_model("deepseek-coder:1.3b").format_prompt("let x = ", ";"),
            "<｜fim▁begin｜>let x = <｜fim▁hole｜>;<｜fim▁end｜>"
        );
        assert_eq!(
            FimTokenTemplate::for_model("codellama:7b").format_prompt("let x = ", ";"),
            "<PRE> let x =  <SUF>; <MID>"
        );
    }

    #[test]
    fn sensitive_files_dcaiignore_and_secret_redaction_protect_privacy() {
        assert!(is_sensitive_inline_path(".env"));
        assert!(is_sensitive_inline_path("config/.env.production"));
        assert!(is_sensitive_inline_path("certs/server.pem"));
        assert!(is_sensitive_inline_path("/Users/dev/.ssh/id_rsa"));
        assert!(is_sensitive_inline_path("tls/private.key"));
        assert!(!is_sensitive_inline_path("src/main.rs"));

        let dir = TempDir::new().expect("temp workspace");
        fs::write(
            dir.path().join(".dcaiignore"),
            "internal-secrets/**\n*.secret\n",
        )
        .expect("write .dcaiignore");
        let rules = AiIgnoreRules::load_from_workspace(dir.path()).expect("load ignore rules");
        assert!(is_inline_path_excluded(
            "internal-secrets/keys.ts",
            Some(&rules)
        ));
        assert!(is_inline_path_excluded("foo.secret", Some(&rules)));
        assert!(!is_inline_path_excluded("src/app.ts", Some(&rules)));

        let req = InlineCompletionRequest {
            request_id: "r1".to_string(),
            buffer_id: "buf-1".to_string(),
            file_path: "src/auth.ts".to_string(),
            language: "typeScript".to_string(),
            prefix: "const api = 'sk-proj-supersecret123456';\nconst gh = 'ghp_1234567890abcdef1234567890abcdef1234';\nconst aws = 'AKIAIOSFODNN7EXAMPLE';\nconst hdr = 'Bearer tok_secret_value';\n".to_string(),
            suffix: "-----BEGIN RSA PRIVATE KEY-----\nMIIE...\n-----END RSA PRIVATE KEY-----\n".to_string(),
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            max_candidates: 1,
            model: None,
            provider_id: None,
            base_url: None,
            workspace_root: Some(dir.path().to_string_lossy().into_owned()),
            open_tabs: vec![
                InlineCompletionOpenTabContext {
                    path: ".env.local".to_string(),
                    language: "plainText".to_string(),
                    header: "SECRET=should_never_be_included".to_string(),
                },
                InlineCompletionOpenTabContext {
                    path: "src/types.ts".to_string(),
                    language: "typeScript".to_string(),
                    header: "export interface User { id: string; }".to_string(),
                },
            ],
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };

        let ctx = build_sanitized_context(&req, Some(&rules)).expect("allowed file");
        assert!(ctx.redacted_secrets >= 4);
        assert!(!ctx.prefix_with_tabs.contains("sk-proj-supersecret123456"));
        assert!(!ctx.prefix_with_tabs.contains("ghp_1234567890abcdef"));
        assert!(!ctx.prefix_with_tabs.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(!ctx.prefix_with_tabs.contains("tok_secret_value"));
        assert!(!ctx.prefix_with_tabs.contains("should_never_be_included"));
        assert!(!ctx.suffix.contains("MIIE"));
        assert!(ctx.prefix_with_tabs.contains("export interface User"));
    }

    #[test]
    fn post_processing_strips_fences_dedupes_suffix_overlap_and_caps_lines() {
        let fenced = "```ts\nreturn items.filter((x) => x > 0);\n```";
        let cleaned = post_process_completion(fenced, "function run() {\n  ", ");\n}", false)
            .expect("cleaned");
        assert_eq!(cleaned, "return items.filter((x) => x > 0");

        let multiline_raw = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8";
        let capped_multi = post_process_completion(multiline_raw, "", "", true).expect("multi");
        assert_eq!(capped_multi.lines().count(), 6);

        let capped_single = post_process_completion(multiline_raw, "", "", false).expect("single");
        assert_eq!(capped_single, "line1");

        assert!(post_process_completion("   \n  \n", "", "", true).is_none());
    }

    #[test]
    fn lru_cache_handles_continuation_slicing_and_eviction() {
        let mut cache = InlineCompletionLruCache::new(2);
        cache.insert(
            InlineCompletionCacheKey {
                file_path: "src/app.ts",
                language: "typeScript",
                mode: InlineCompletionMode::LocalFim,
                multiline: true,
                prefix: "const total = items.",
                suffix: "\n}",
            },
            vec![InlineCompletionCandidate {
                text: "reduce((acc, x) => acc + x, 0);".to_string(),
                display_text: "reduce((acc, x) => acc + x, 0);".to_string(),
                provider_label: "Local FIM (Ollama)".to_string(),
                model: "qwen2.5-coder:1.5b".to_string(),
                from_cache: false,
            }],
        );

        // User types "red" -> 0 ms continuation slicing returns "uce((acc, x) => acc + x, 0);"
        let continued = cache
            .lookup_or_continue(InlineCompletionCacheKey {
                file_path: "src/app.ts",
                language: "typeScript",
                mode: InlineCompletionMode::LocalFim,
                multiline: true,
                prefix: "const total = items.red",
                suffix: "\n}",
            })
            .expect("continuation cache hit");
        assert_eq!(continued.len(), 1);
        assert_eq!(continued[0].text, "uce((acc, x) => acc + x, 0);");
        assert!(continued[0].from_cache);

        // Insert 2 more entries -> evicts LRU entry (capacity = 2).
        cache.insert(
            InlineCompletionCacheKey {
                file_path: "src/b.ts",
                language: "typeScript",
                mode: InlineCompletionMode::LocalFim,
                multiline: true,
                prefix: "const b = ",
                suffix: "",
            },
            vec![InlineCompletionCandidate {
                text: "2;".to_string(),
                display_text: "2;".to_string(),
                provider_label: "Local FIM".to_string(),
                model: "m".to_string(),
                from_cache: false,
            }],
        );
        cache.insert(
            InlineCompletionCacheKey {
                file_path: "src/c.ts",
                language: "typeScript",
                mode: InlineCompletionMode::LocalFim,
                multiline: true,
                prefix: "const c = ",
                suffix: "",
            },
            vec![InlineCompletionCandidate {
                text: "3;".to_string(),
                display_text: "3;".to_string(),
                provider_label: "Local FIM".to_string(),
                model: "m".to_string(),
                from_cache: false,
            }],
        );
        assert_eq!(cache.len(), 2);
        assert!(
            cache
                .lookup_or_continue(InlineCompletionCacheKey {
                    file_path: "src/app.ts",
                    language: "typeScript",
                    mode: InlineCompletionMode::LocalFim,
                    multiline: true,
                    prefix: "const total = items.",
                    suffix: "\n}",
                })
                .is_none()
        );
    }

    #[test]
    fn local_fim_url_validation_rejects_remote_hosts() {
        assert!(validate_local_fim_url("http://127.0.0.1:11434").is_ok());
        assert!(validate_local_fim_url("http://localhost:1234/v1").is_ok());
        assert!(validate_local_fim_url("https://api.openai.com/v1").is_err());
        assert!(validate_local_fim_url("http://10.0.0.5:11434").is_err());
    }

    #[tokio::test]
    async fn local_mock_ollama_generate_and_continuation_cache_hit() {
        let captured_body = Arc::new(StdMutex::new(String::new()));
        let captured_clone = Arc::clone(&captured_body);
        let (base_url, _server) = spawn_mock_http_server(move |path, body| {
            if path == "/api/generate" {
                *captured_clone.lock().expect("lock body") = body;
                (
                    200,
                    json!({ "response": "return a + b;\n}" }).to_string(),
                    Duration::ZERO,
                )
            } else {
                (404, "{}".to_string(), Duration::ZERO)
            }
        })
        .await;

        let coordinator = InlineCompletionCoordinator::default();
        let transport = AiHttpTransport::default();
        let req = InlineCompletionRequest {
            request_id: "req-ollama-1".to_string(),
            buffer_id: "buf-main".to_string(),
            file_path: "src/math.ts".to_string(),
            language: "typeScript".to_string(),
            prefix: "export function add(a: number, b: number): number {\n  ".to_string(),
            suffix: "\nexport const zero = 0;".to_string(),
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            max_candidates: 1,
            model: Some("qwen2.5-coder:1.5b".to_string()),
            provider_id: None,
            base_url: Some(base_url.clone()),
            workspace_root: None,
            open_tabs: Vec::new(),
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };

        let resp = coordinator
            .complete(&req, None, &transport)
            .await
            .expect("ollama fim response");
        assert!(!resp.cancelled);
        assert!(!resp.from_cache);
        assert_eq!(resp.candidates.len(), 1);
        assert_eq!(resp.candidates[0].text, "return a + b;\n}");

        // Verify Ollama native `prompt` + `suffix` fields were sent.
        let sent: Value = serde_json::from_str(&captured_body.lock().expect("read body"))
            .expect("parse sent json");
        assert_eq!(sent["model"], "qwen2.5-coder:1.5b");
        assert!(
            sent["prompt"]
                .as_str()
                .expect("prompt")
                .contains("export function add")
        );
        assert!(
            sent["suffix"]
                .as_str()
                .expect("suffix")
                .contains("export const zero")
        );

        // Typing "ret" hits the 0 ms continuation cache without calling the server again.
        let mut req2 = req.clone();
        req2.request_id = "req-ollama-2".to_string();
        req2.prefix.push_str("ret");
        let resp2 = coordinator
            .complete(&req2, None, &transport)
            .await
            .expect("continuation response");
        assert!(resp2.from_cache);
        assert_eq!(resp2.latency_ms, 0);
        assert_eq!(resp2.candidates[0].text, "urn a + b;\n}");
    }

    #[tokio::test]
    async fn local_mock_openai_completions_detect_models_and_cancellation() {
        let (base_url, _server) = spawn_mock_http_server(move |path, body| {
            if path == "/v1/completions" {
                let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                let prompt = parsed["prompt"].as_str().unwrap_or("");
                let delay = if prompt.contains("SLOW_REQ") {
                    Duration::from_millis(350)
                } else {
                    Duration::ZERO
                };
                (
                    200,
                    json!({
                        "choices": [
                            { "text": "Ok(value)" },
                            { "text": "Err(DcError::internal())" }
                        ]
                    })
                    .to_string(),
                    delay,
                )
            } else if path == "/api/tags" {
                (
                    200,
                    json!({
                        "models": [
                            { "name": "llama3.2:3b", "size": 2000000000u64, "details": { "family": "llama" } },
                            { "name": "qwen2.5-coder:1.5b", "size": 980000000u64, "details": { "family": "qwen2" } }
                        ]
                    })
                    .to_string(),
                    Duration::ZERO,
                )
            } else {
                (404, "{}".to_string(), Duration::ZERO)
            }
        })
        .await;

        let transport = AiHttpTransport::default();
        let models = detect_local_fim_models(Some(&base_url), &transport)
            .await
            .expect("detect models");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "qwen2.5-coder:1.5b");
        assert!(models[0].recommended);
        assert!(models[0].supports_native_fim);

        let coordinator = Arc::new(InlineCompletionCoordinator::default());
        let openai_url = format!("{base_url}/v1");

        // Test OpenAI /v1/completions multi-candidate response.
        let fast_req = InlineCompletionRequest {
            request_id: "req-oai-1".to_string(),
            buffer_id: "buf-rs".to_string(),
            file_path: "src/lib.rs".to_string(),
            language: "rust".to_string(),
            prefix: "fn load() -> Result<i32, Error> { ".to_string(),
            suffix: " }".to_string(),
            mode: InlineCompletionMode::LocalFim,
            multiline: false,
            max_candidates: 2,
            model: Some("qwen2.5-coder:1.5b".to_string()),
            provider_id: None,
            base_url: Some(openai_url.clone()),
            workspace_root: None,
            open_tabs: Vec::new(),
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };
        let fast_resp = coordinator
            .complete(&fast_req, None, &transport)
            .await
            .expect("openai completions");
        assert_eq!(fast_resp.candidates.len(), 2);
        assert_eq!(fast_resp.candidates[0].text, "Ok(value)");

        // Test per-buffer cancellation: a newer request on the same buffer aborts the slow request.
        let slow_req = InlineCompletionRequest {
            request_id: "req-slow".to_string(),
            buffer_id: "buf-cancel".to_string(),
            file_path: "src/cancel.rs".to_string(),
            language: "rust".to_string(),
            prefix: "// SLOW_REQ\nlet a = ".to_string(),
            suffix: ";".to_string(),
            mode: InlineCompletionMode::LocalFim,
            multiline: false,
            max_candidates: 1,
            model: Some("qwen2.5-coder:1.5b".to_string()),
            provider_id: None,
            base_url: Some(openai_url.clone()),
            workspace_root: None,
            open_tabs: Vec::new(),
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };
        let coord_bg = Arc::clone(&coordinator);
        let transport_bg = transport.clone();
        let slow_task = tokio::spawn(async move {
            coord_bg
                .complete(&slow_req, None, &transport_bg)
                .await
                .expect("slow completes cancelled")
        });

        tokio::time::sleep(Duration::from_millis(30)).await;
        let newer_req = InlineCompletionRequest {
            request_id: "req-newer".to_string(),
            buffer_id: "buf-cancel".to_string(),
            file_path: "src/cancel.rs".to_string(),
            language: "rust".to_string(),
            prefix: "let b = ".to_string(),
            suffix: ";".to_string(),
            mode: InlineCompletionMode::LocalFim,
            multiline: false,
            max_candidates: 1,
            model: Some("qwen2.5-coder:1.5b".to_string()),
            provider_id: None,
            base_url: Some(openai_url),
            workspace_root: None,
            open_tabs: Vec::new(),
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };
        let newer_resp = coordinator
            .complete(&newer_req, None, &transport)
            .await
            .expect("newer succeeds");
        assert!(!newer_resp.cancelled);
        assert_eq!(newer_resp.candidates[0].text, "Ok(value)");

        let slow_resp = slow_task.await.expect("join slow task");
        assert!(slow_resp.cancelled);
        assert!(slow_resp.candidates.is_empty());
    }

    #[tokio::test]
    async fn blocks_sensitive_env_files_with_zero_network_calls() {
        let coordinator = InlineCompletionCoordinator::default();
        let transport = AiHttpTransport::default();
        let req = InlineCompletionRequest {
            request_id: "req-env".to_string(),
            buffer_id: "buf-env".to_string(),
            file_path: "/repo/.env.local".to_string(),
            language: "plainText".to_string(),
            prefix: "API_KEY=".to_string(),
            suffix: String::new(),
            mode: InlineCompletionMode::LocalFim,
            multiline: false,
            max_candidates: 1,
            model: None,
            provider_id: None,
            base_url: Some("http://127.0.0.1:1".to_string()),
            workspace_root: None,
            open_tabs: Vec::new(),
            recent_edits: Vec::new(),
            imports: Vec::new(),
            index_signatures: Vec::new(),
        };
        let resp = coordinator
            .complete(&req, None, &transport)
            .await
            .expect("excluded cleanly");
        assert!(resp.excluded_by_ignore);
        assert!(resp.candidates.is_empty());
    }
}
