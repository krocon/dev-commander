//! Type-safe HTTP AI provider request builders, credential resolution, CLI agent discovery,
//! and workspace rule file loading (`crates/dc-ai`).

mod anthropic;
mod config_cli;
mod gemini;
mod openai;

pub use crate::streaming::{SseStreamAssembler, parse_non_stream_response};
pub use anthropic::AnthropicProvider;
pub use config_cli::{
    CliAgentCommand, CliAgentMode, build_cli_agent_command, build_quick_action_prompt,
    collect_project_rule_files, default_api_providers, default_claude_code_cli_provider,
    default_cli_agent_profiles, detect_cli_agents, detect_cli_agents_in_path,
    estimate_cost_for_usage, estimate_cost_usd, load_api_providers,
    load_default_ai_provider_setting, provider_credential_statuses,
    provider_credential_statuses_with_store, resolve_provider_api_key,
    resolve_provider_api_key_with_store, resolve_provider_for_workflow, save_api_providers,
};
pub use gemini::GeminiProvider;
pub use openai::{LocalOpenAiProvider, OpenAiProvider};

use crate::models::{
    ChatMessage, ContextBundle, ContextItemKind, HttpProviderConfig, HttpProviderKind, LlmToolSpec,
    ThinkingConfig, redact_secret, redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Persistent provider configuration filename inside Dev Commander config dir (zero raw keys).
pub const AI_PROVIDERS_FILE_NAME: &str = "ai_providers.json";

/// Project-level AI instruction files discovered automatically as transparent context.
pub const PROJECT_RULE_FILES: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md"];

pub(super) const MAX_RULE_FILE_BYTES: usize = 64 * 1024;
pub(super) const ANTHROPIC_API_VERSION: &str = "2023-06-01";
pub(super) const MIN_ANTHROPIC_THINKING_BUDGET: u32 = 1024;

/// Strictly typed HTTP methods permitted for outbound AI API requests.
///
/// Using an enum instead of a raw `String` makes invalid pseudo-methods like `"CLI"`
/// structurally impossible at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
}

impl HttpMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }

    pub fn to_reqwest(self) -> reqwest::Method {
        match self {
            Self::Get => reqwest::Method::GET,
            Self::Post => reqwest::Method::POST,
        }
    }
}

/// Outbound HTTP request descriptor produced by an [`HttpAiProvider`].
///
/// Implements a secret-redacting `Debug` representation so authorization and
/// API key headers never leak into logs.
#[derive(Clone, PartialEq)]
pub struct AiHttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl fmt::Debug for AiHttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let safe_headers: Vec<(&str, String)> = self
            .headers
            .iter()
            .map(|(key, val)| {
                let lower = key.to_ascii_lowercase();
                if lower == "authorization" || lower == "x-api-key" || lower == "x-goog-api-key" {
                    (key.as_str(), redact_secret(val))
                } else {
                    (key.as_str(), redact_secrets_in_text(val))
                }
            })
            .collect();

        f.debug_struct("AiHttpRequest")
            .field("method", &self.method)
            .field("url", &redact_secrets_in_text(&self.url))
            .field("headers", &safe_headers)
            .field("body", &self.body)
            .finish()
    }
}

/// Provider-agnostic chat/agent request input.
#[derive(Debug, Clone, PartialEq)]
pub struct AiChatRequest {
    pub model: String,
    pub system_prompt: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub context: ContextBundle,
    pub tools: Vec<LlmToolSpec>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub thinking: Option<ThinkingConfig>,
    pub enable_prompt_caching: bool,
    pub gemini_cached_content: Option<String>,
    pub stream: bool,
}

impl Default for AiChatRequest {
    fn default() -> Self {
        Self {
            model: String::new(),
            system_prompt: None,
            messages: Vec::new(),
            context: ContextBundle::default(),
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
            thinking: None,
            enable_prompt_caching: true,
            gemini_cached_content: None,
            stream: true,
        }
    }
}

impl AiChatRequest {
    /// Combines the optional system prompt with all included items from `context`.
    pub fn composed_system_prompt(&self) -> Option<String> {
        let context_section = self.context.render_prompt_section();
        match (self.system_prompt.as_deref(), context_section.is_empty()) {
            (Some(sys), true) if !sys.trim().is_empty() => Some(sys.to_string()),
            (Some(sys), false) if !sys.trim().is_empty() => Some(format!(
                "{sys}\n\n## Attached IDE Context\n{context_section}"
            )),
            (_, false) => Some(format!("## Attached IDE Context\n{context_section}")),
            _ => None,
        }
    }

    /// Splits included context into stable cacheable context (`ProjectRules`, `OpenFile`)
    /// and dynamic per-turn context (`Selection`, `Diagnostics`, `GitDiff`, `TerminalError`).
    pub fn split_context_sections(&self) -> (String, String) {
        let mut stable = ContextBundle::default();
        let mut dynamic = ContextBundle::default();
        for item in self.context.included_items() {
            match item.kind {
                ContextItemKind::ProjectRules
                | ContextItemKind::ProjectMemory
                | ContextItemKind::OpenFile
                | ContextItemKind::Folder
                | ContextItemKind::OpenTabs => {
                    stable.add_item(item.clone());
                }
                ContextItemKind::Selection
                | ContextItemKind::Symbol
                | ContextItemKind::Diagnostics
                | ContextItemKind::GitDiff
                | ContextItemKind::Commit
                | ContextItemKind::TerminalError
                | ContextItemKind::TestFailures
                | ContextItemKind::Url
                | ContextItemKind::Image
                | ContextItemKind::McpResource => {
                    dynamic.add_item(item.clone());
                }
            }
        }
        (
            stable.render_prompt_section(),
            dynamic.render_prompt_section(),
        )
    }
}

/// Unified abstraction implemented strictly by HTTP API providers.
///
/// `ClaudeCodeCli` cannot implement this trait because it is excluded from [`HttpProviderKind`]
/// and [`HttpProviderConfig`].
pub trait HttpAiProvider: Send + Sync {
    fn http_kind(&self) -> HttpProviderKind;

    fn build_request(
        &self,
        config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest>;
}

/// Instantiates the concrete [`HttpAiProvider`] implementation for a given [`HttpProviderKind`].
///
/// Exhaustive over HTTP kinds only; CLI providers cannot be passed here at compile time.
pub fn http_provider_for_kind(kind: HttpProviderKind) -> Box<dyn HttpAiProvider> {
    match kind {
        HttpProviderKind::Anthropic => Box::new(AnthropicProvider),
        HttpProviderKind::OpenAi => Box::new(OpenAiProvider),
        HttpProviderKind::Gemini => Box::new(GeminiProvider),
        HttpProviderKind::LocalOpenAi => Box::new(LocalOpenAiProvider),
    }
}

pub(super) fn resolve_model<'a>(
    config: &'a HttpProviderConfig,
    request: &'a AiChatRequest,
) -> &'a str {
    if request.model.trim().is_empty() {
        config.model()
    } else {
        request.model.as_str()
    }
}

pub(super) fn require_api_key<'a>(
    provider_name: &str,
    api_key: Option<&'a str>,
) -> DcResult<&'a str> {
    api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Missing API key for {provider_name}; configure its environment variable or OS keyring entry"
                ),
            )
        })
}
