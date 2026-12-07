use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

/// Supported LLM provider protocols (direct HTTP APIs and official local CLI login bridges).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
}

/// Supported local CLI coding agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CliAgentKind {
    ClaudeCode,
    GeminiCli,
    CodexCli,
}

/// Discovery profile for a locally installed CLI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// Aggregated token & estimated cost usage returned after a completed LLM request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageMetrics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

/// Single chat turn exchanged with an AI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub timestamp: String,
}

/// Incremental SSE stream chunk delivered over IPC channels to the frontend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamChunk {
    pub delta_text: String,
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
    pub estimated_cost_usd: Option<f64>,
}

/// Structured result of an inline code generation request (`Cmd+#`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
