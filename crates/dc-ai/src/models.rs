use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

/// Static capability profile for an [`AiProviderKind`].
///
/// Every workflow checks these capabilities before dispatching so CLI providers
/// can never accidentally enter the HTTP transport layer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderCapabilities {
    pub supports_http_chat: bool,
    pub supports_tools: bool,
    pub supports_agent_loop: bool,
    pub is_cli: bool,
}

/// High-level AI workflow routed by provider capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiWorkflow {
    Chat,
    InlineCode,
    InlineFim,
    AgentLoop,
    CodeReview,
    DocGeneration,
    TerminalSuggest,
    CodebaseQa,
}

impl AiWorkflow {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Chat => "AI Chat",
            Self::InlineCode => "Inline Code Generation",
            Self::InlineFim => "Inline FIM Completion",
            Self::AgentLoop => "AI Agent Loop",
            Self::CodeReview => "AI Code Review",
            Self::DocGeneration => "Documentation Generation",
            Self::TerminalSuggest => "Terminal Command Suggestion",
            Self::CodebaseQa => "Codebase Q&A",
        }
    }
}

/// Supported LLM provider protocols (direct HTTP APIs and official local CLI login bridges).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AiProviderKind {
    ClaudeCodeCli,
    Anthropic,
    OpenAi,
    Gemini,
    LocalOpenAi,
}

impl AiProviderKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCodeCli => "Claude Code (CLI / Login)",
            Self::Anthropic => "Anthropic Claude",
            Self::OpenAi => "OpenAI ChatGPT / Codex",
            Self::Gemini => "Google Gemini",
            Self::LocalOpenAi => "Local OpenAI-Compatible (Ollama)",
        }
    }

    pub const fn capabilities(self) -> AiProviderCapabilities {
        match self {
            Self::ClaudeCodeCli => AiProviderCapabilities {
                supports_http_chat: false,
                supports_tools: false,
                supports_agent_loop: false,
                is_cli: true,
            },
            Self::Anthropic | Self::OpenAi | Self::Gemini | Self::LocalOpenAi => {
                AiProviderCapabilities {
                    supports_http_chat: true,
                    supports_tools: true,
                    supports_agent_loop: true,
                    is_cli: false,
                }
            }
        }
    }

    pub const fn supports_workflow(self, workflow: AiWorkflow) -> bool {
        let caps = self.capabilities();
        match workflow {
            AiWorkflow::AgentLoop => caps.supports_agent_loop && caps.supports_tools,
            AiWorkflow::InlineFim => caps.supports_http_chat,
            AiWorkflow::Chat
            | AiWorkflow::InlineCode
            | AiWorkflow::CodeReview
            | AiWorkflow::DocGeneration
            | AiWorkflow::TerminalSuggest
            | AiWorkflow::CodebaseQa => caps.supports_http_chat || caps.is_cli,
        }
    }
}

/// Strict subset of [`AiProviderKind`] that speaks HTTP APIs.
///
/// `ClaudeCodeCli` is intentionally excluded at the type level so a CLI provider
/// cannot reach [`crate::transport::AiHttpTransport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HttpProviderKind {
    Anthropic,
    OpenAi,
    Gemini,
    LocalOpenAi,
}

impl HttpProviderKind {
    pub const fn as_provider_kind(self) -> AiProviderKind {
        match self {
            Self::Anthropic => AiProviderKind::Anthropic,
            Self::OpenAi => AiProviderKind::OpenAi,
            Self::Gemini => AiProviderKind::Gemini,
            Self::LocalOpenAi => AiProviderKind::LocalOpenAi,
        }
    }
}

impl From<HttpProviderKind> for AiProviderKind {
    fn from(value: HttpProviderKind) -> Self {
        value.as_provider_kind()
    }
}

impl TryFrom<AiProviderKind> for HttpProviderKind {
    type Error = DcError;

    fn try_from(value: AiProviderKind) -> DcResult<Self> {
        match value {
            AiProviderKind::Anthropic => Ok(Self::Anthropic),
            AiProviderKind::OpenAi => Ok(Self::OpenAi),
            AiProviderKind::Gemini => Ok(Self::Gemini),
            AiProviderKind::LocalOpenAi => Ok(Self::LocalOpenAi),
            AiProviderKind::ClaudeCodeCli => Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Claude Code (CLI / Login) is a CLI provider and cannot use the HTTP API transport. Select an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama) or run external CLI agents via ACP (Prompt 013).",
            )),
        }
    }
}

/// Validated HTTP-capable provider configuration.
///
/// Only constructible for [`HttpProviderKind`] variants; guarantees at the Rust type
/// level that CLI providers cannot reach HTTP transport or HTTP request builders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpProviderConfig {
    kind: HttpProviderKind,
    raw: ApiProviderConfig,
}

impl HttpProviderConfig {
    pub fn try_from_config(config: &ApiProviderConfig) -> DcResult<Self> {
        config.validate()?;
        let kind = HttpProviderKind::try_from(config.kind)?;
        Ok(Self {
            kind,
            raw: config.clone(),
        })
    }

    pub fn try_from_for_workflow(
        config: &ApiProviderConfig,
        workflow: AiWorkflow,
    ) -> DcResult<Self> {
        config.validate()?;
        if !config.kind.supports_workflow(workflow) {
            return Err(unsupported_workflow_error(config, workflow));
        }
        let kind = HttpProviderKind::try_from(config.kind)?;
        Ok(Self {
            kind,
            raw: config.clone(),
        })
    }

    pub const fn http_kind(&self) -> HttpProviderKind {
        self.kind
    }

    pub fn raw(&self) -> &ApiProviderConfig {
        &self.raw
    }

    pub fn id(&self) -> &str {
        &self.raw.id
    }

    pub fn label(&self) -> &str {
        &self.raw.label
    }

    pub fn model(&self) -> &str {
        &self.raw.model
    }

    pub fn base_url(&self) -> &str {
        &self.raw.base_url
    }

    pub fn api_key_env_var(&self) -> Option<&str> {
        self.raw.api_key_env_var.as_deref()
    }
}

impl TryFrom<&ApiProviderConfig> for HttpProviderConfig {
    type Error = DcError;

    fn try_from(value: &ApiProviderConfig) -> DcResult<Self> {
        Self::try_from_config(value)
    }
}

/// Validated CLI-backed provider configuration (currently Claude Code CLI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliProviderConfig {
    raw: ApiProviderConfig,
}

impl CliProviderConfig {
    pub fn try_from_config(config: &ApiProviderConfig) -> DcResult<Self> {
        config.validate()?;
        if !config.kind.capabilities().is_cli {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Provider '{}' is not a CLI provider", config.label),
            ));
        }
        Ok(Self {
            raw: config.clone(),
        })
    }

    pub fn raw(&self) -> &ApiProviderConfig {
        &self.raw
    }

    pub fn label(&self) -> &str {
        &self.raw.label
    }

    pub fn model(&self) -> &str {
        &self.raw.model
    }
}

/// Type-safe route selected for an AI workflow based on provider capabilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedAiRoute {
    Http(HttpProviderConfig),
    Cli(CliProviderConfig),
}

impl ResolvedAiRoute {
    pub fn for_workflow(config: &ApiProviderConfig, workflow: AiWorkflow) -> DcResult<Self> {
        config.validate()?;
        if !config.kind.supports_workflow(workflow) {
            return Err(unsupported_workflow_error(config, workflow));
        }
        let caps = config.kind.capabilities();
        if caps.supports_http_chat {
            Ok(Self::Http(HttpProviderConfig::try_from_config(config)?))
        } else if caps.is_cli {
            Ok(Self::Cli(CliProviderConfig::try_from_config(config)?))
        } else {
            Err(unsupported_workflow_error(config, workflow))
        }
    }
}

pub fn unsupported_workflow_error(config: &ApiProviderConfig, workflow: AiWorkflow) -> DcError {
    if config.kind.capabilities().is_cli {
        match workflow {
            AiWorkflow::AgentLoop => DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Provider '{}' is a CLI provider and does not support the built-in HTTP tool-calling Agent Loop. Choose an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama), or run Claude Code via ACP (Prompt 013) / Terminal.",
                    config.label
                ),
            ),
            AiWorkflow::InlineFim => DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Provider '{}' is a CLI provider and does not support low-latency HTTP Inline FIM completion. Choose Local Ollama or an HTTP API provider.",
                    config.label
                ),
            ),
            _ => DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Provider '{}' does not support workflow '{}'. External CLI agent workflows are routed via ACP (Prompt 013).",
                    config.label,
                    workflow.display_name()
                ),
            ),
        }
    } else {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Provider '{}' does not support workflow '{}'.",
                config.label,
                workflow.display_name()
            ),
        )
    }
}

/// Supported local CLI coding agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CliAgentKind {
    ClaudeCode,
    GeminiCli,
    CodexCli,
}

/// Discovery profile for a locally installed CLI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CliAgentProfile {
    pub id: String,
    pub kind: CliAgentKind,
    pub label: String,
    pub binary: String,
    pub default_args: Vec<String>,
    pub available: bool,
}

/// Persistent configuration for a direct AI API provider.
///
/// Never stores raw API keys in memory for serialization or on disk; only stores
/// the environment variable / keyring reference name (`api_key_env_var`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProviderConfig {
    pub id: String,
    pub kind: AiProviderKind,
    pub label: String,
    pub model: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env_var: Option<String>,
    pub enabled: bool,
}

impl fmt::Debug for ApiProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let safe_env_var = self.api_key_env_var.as_deref().map(|val| {
            if looks_like_raw_secret(val) {
                redact_secret(val)
            } else {
                val.to_string()
            }
        });
        f.debug_struct("ApiProviderConfig")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("label", &self.label)
            .field("model", &self.model)
            .field("base_url", &redact_secrets_in_text(&self.base_url))
            .field("api_key_env_var", &safe_env_var)
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl ApiProviderConfig {
    /// Validates that no raw secret was accidentally placed in `api_key_env_var` or `base_url`.
    pub fn validate(&self) -> DcResult<()> {
        if self.id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Provider id must not be empty",
            ));
        }
        if self.model.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Provider model must not be empty",
            ));
        }
        if self.base_url.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Provider base_url must not be empty",
            ));
        }
        if looks_like_raw_secret(&self.base_url) || self.base_url.contains("key=") {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Provider base_url must not embed raw API credentials",
            ));
        }
        validate_provider_base_url(&self.base_url)?;
        if let Some(env_var) = &self.api_key_env_var {
            let trimmed = env_var.trim();
            if trimmed.is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "api_key_env_var must be omitted or a non-empty environment variable name",
                ));
            }
            if looks_like_raw_secret(trimmed) || !is_valid_env_var_name(trimmed) {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "api_key_env_var must be an environment variable name (e.g. ANTHROPIC_API_KEY), never a raw API key",
                ));
            }
        }
        Ok(())
    }
}

/// Validates that an AI provider or remote MCP endpoint uses `https://`, or `http://` strictly
/// for loopback addresses (`localhost`, `127.0.0.1`, `[::1]`), with zero embedded credentials.
pub fn validate_provider_base_url(raw_url: &str) -> DcResult<()> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Provider base_url must be a valid URL without control characters",
        ));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid provider base_url '{trimmed}': {err}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Provider base_url must not contain embedded username/password credentials",
        ));
    }
    let Some(host) = parsed.host_str() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Provider base_url must include a host",
        ));
    };
    match parsed.scheme() {
        "https" => Ok(()),
        "http" => {
            if is_loopback_host(host) {
                Ok(())
            } else {
                Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Insecure http:// provider base_url is only allowed for loopback hosts (localhost / 127.0.0.1 / [::1]); use https:// for '{host}'"
                    ),
                ))
            }
        }
        other => Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported URL scheme '{other}' for provider base_url; use https://"),
        )),
    }
}

/// Returns `true` if `host` refers to the local loopback interface.
pub fn is_loopback_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    lower == "localhost"
        || lower == "127.0.0.1"
        || lower == "::1"
        || lower == "[::1]"
        || lower.starts_with("127.")
}

/// Runtime credential & readiness status for an API provider (never contains raw secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCredentialStatus {
    pub id: String,
    pub kind: AiProviderKind,
    pub label: String,
    pub model: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env_var: Option<String>,
    pub enabled: bool,
    pub has_credentials: bool,
    pub ready: bool,
    pub credential_source: String,
    #[serde(default)]
    pub capabilities: AiProviderCapabilities,
}

/// Aggregated token & estimated cost usage returned after a completed LLM request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageMetrics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub total_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub thinking_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub estimated_cost_usd: Option<f64>,
    #[serde(default)]
    pub cost_known: bool,
}

/// Redacts a secret string so zero raw characters ever appear in logs or diagnostics.
pub fn redact_secret(secret: &str) -> String {
    if secret.is_empty() {
        String::new()
    } else {
        "[REDACTED]".to_string()
    }
}

/// Returns `true` if `value` resembles a raw API key or bearer token.
pub fn looks_like_raw_secret(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    trimmed.starts_with("sk-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("xoxb-")
        || lower.starts_with("bearer ")
        || lower.contains("sk-ant-")
        || lower.contains("sk-proj-")
}

/// Scrubs recognizable API keys, bearer tokens, and key query parameters from arbitrary text.
pub fn redact_secrets_in_text(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;

    while !rest.is_empty() {
        if let Some((prefix_len, after_prefix)) = match_secret_prefix(rest) {
            result.push_str(&rest[..prefix_len]);
            let token_len = after_prefix
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']')
                })
                .unwrap_or(after_prefix.len());
            if token_len > 0 {
                result.push_str("[REDACTED]");
                rest = &after_prefix[token_len..];
            } else {
                rest = after_prefix;
            }
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            result.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }

    result
}

fn match_secret_prefix(text: &str) -> Option<(usize, &str)> {
    // Prefix-preserving redactions (e.g. "Bearer [REDACTED]", "key=[REDACTED]")
    const LABELED_PREFIXES: &[&str] = &[
        "Bearer ",
        "bearer ",
        "x-api-key: ",
        "x-goog-api-key: ",
        "api_key=",
        "key=",
    ];
    for prefix in LABELED_PREFIXES {
        if let Some(after) = text.strip_prefix(prefix) {
            return Some((prefix.len(), after));
        }
    }

    // Whole-token redactions (e.g. "sk-ant-..." -> "[REDACTED]")
    const RAW_TOKEN_PREFIXES: &[&str] = &["sk-ant-", "sk-proj-", "sk-", "AIza", "ghp_"];
    for prefix in RAW_TOKEN_PREFIXES {
        if text.starts_with(prefix) {
            return Some((0, text));
        }
    }

    None
}

pub fn is_valid_env_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Kind of transparent context item attached to an AI request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContextItemKind {
    Selection,
    OpenFile,
    Diagnostics,
    GitDiff,
    TerminalError,
    ProjectRules,
}

/// Individual inspectable and toggleable context item sent with a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextItem {
    pub id: String,
    pub kind: ContextItemKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub content: String,
    pub byte_len: usize,
    pub included: bool,
}

impl ContextItem {
    pub fn new(
        id: impl Into<String>,
        kind: ContextItemKind,
        label: impl Into<String>,
        path: Option<String>,
        content: impl Into<String>,
        included: bool,
    ) -> Self {
        let content = content.into();
        let byte_len = content.len();
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            path,
            content,
            byte_len,
            included,
        }
    }
}

/// Transparent bundle of context items attached to an AI prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextBundle {
    pub items: Vec<ContextItem>,
    pub total_bytes: usize,
}

impl ContextBundle {
    pub fn new(items: Vec<ContextItem>) -> Self {
        let mut bundle = Self {
            items,
            total_bytes: 0,
        };
        bundle.recalculate_total_bytes();
        bundle
    }

    pub fn add_item(&mut self, item: ContextItem) {
        if item.included {
            self.total_bytes = self.total_bytes.saturating_add(item.byte_len);
        }
        self.items.push(item);
    }

    pub fn set_included(&mut self, id: &str, included: bool) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if item.id == id {
                item.included = included;
                changed = true;
            }
        }
        if changed {
            self.recalculate_total_bytes();
        }
        changed
    }

    pub fn recalculate_total_bytes(&mut self) {
        self.total_bytes = self
            .items
            .iter()
            .filter(|item| item.included)
            .map(|item| item.byte_len)
            .fold(0usize, usize::saturating_add);
    }

    pub fn included_items(&self) -> impl Iterator<Item = &ContextItem> {
        self.items.iter().filter(|item| item.included)
    }

    /// Renders all included context items into a deterministic prompt section.
    pub fn render_prompt_section(&self) -> String {
        let mut out = String::new();
        for item in self.included_items() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("### ");
            out.push_str(&item.label);
            if let Some(path) = &item.path {
                out.push_str(" (");
                out.push_str(path);
                out.push(')');
            }
            out.push('\n');
            out.push_str(&item.content);
        }
        out
    }
}

/// Role of a chat message in an AI session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

/// Thinking / reasoning effort level configurable per request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ThinkingEffort {
    Off,
    Minimal,
    Low,
    #[default]
    Medium,
    High,
    #[serde(rename = "xhigh", alias = "xHigh")]
    XHigh,
    Max,
}

/// Provider-agnostic extended / adaptive thinking configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub effort: ThinkingEffort,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub budget_tokens: Option<u32>,
}

/// Structured content block inside a [`ChatMessage`] enabling verbatim round-tripping
/// of thinking blocks, cryptographic signatures, redacted thinking, and tool calls/results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        signature: Option<String>,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        thought_signature: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        tool_name: Option<String>,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
}

/// Single chat turn exchanged with an AI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ChatContentBlock>,
}

impl ChatMessage {
    pub fn text(
        id: impl Into<String>,
        role: ChatRole,
        content: impl Into<String>,
        timestamp: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            role,
            content: content.into(),
            timestamp: timestamp.into(),
            blocks: Vec::new(),
        }
    }
}

/// Incremental tool-call delta surfaced while streaming tool-calling responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolCallStreamDelta {
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments_delta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_arguments: Option<Value>,
}

/// Status of a read-only workspace tool executed during an AI Chat turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatToolEventStatus {
    Running,
    Completed,
    Error,
}

/// Live notification emitted when AI Chat invokes a read-only workspace inspection tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolEvent {
    pub call_id: String,
    pub tool_name: String,
    pub status: ChatToolEventStatus,
    pub summary: String,
}

/// Incremental SSE stream chunk delivered over IPC channels to the frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamChunk {
    pub delta_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacted_thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_delta: Option<AiToolCallStreamDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_execution_event: Option<ChatToolEvent>,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_known: Option<bool>,
}

/// Structured result of an inline code generation request (`Cmd+#`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCodeResult {
    pub original_code: String,
    pub proposed_code: String,
    pub summary: String,
    pub provider_label: String,
    pub model: String,
    pub usage: AiUsageMetrics,
}

/// Built-in IDE Quick AI workflow actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickAiActionKind {
    ExplainCode,
    FixDiagnostic,
    GenerateUnitTests,
    GenerateCommitMessage,
    GenerateInlineCode,
}

/// Transport protocol used to communicate with an external MCP server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpTransportKind {
    #[default]
    Stdio,
    Sse,
}

/// Persistent configuration for an external MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub enabled: bool,
    pub expose_ide_context_opt_in: bool,
    #[serde(default)]
    pub transport: McpTransportKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// Lifecycle state of a managed MCP server connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpServerHealth {
    Stopped,
    Starting,
    Running,
    Error,
}

/// Live status snapshot of a managed MCP server connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub server_id: String,
    pub transport: McpTransportKind,
    pub health: McpServerHealth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<String>,
    pub tool_count: usize,
    pub resource_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default)]
    pub recent_stderr: Vec<String>,
}

/// Tool descriptor returned by an MCP server's `tools/list` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub server_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

/// Result returned by an MCP server's `tools/call` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
    pub server_id: String,
    pub tool_name: String,
    pub is_error: bool,
    pub content_text: String,
    pub raw_content: Value,
}

/// Resource descriptor returned by an MCP server's `resources/list` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceInfo {
    pub server_id: String,
    pub uri: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// Content returned by an MCP server's `resources/read` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceContent {
    pub server_id: String,
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    pub text: String,
}

/// Provider-agnostic tool schema passed to an LLM during chat or agent turns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Structured tool invocation emitted by an LLM provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
}

/// Descriptor for an IDE context tool optionally exposed to opted-in MCP servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpIdeToolDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    pub read_only: bool,
    pub requires_opt_in: bool,
}
