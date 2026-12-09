//! Type-safe HTTP AI provider request builders, credential resolution, CLI agent discovery,
//! and workspace rule file loading (`crates/dc-ai`).

use crate::catalog::{ModelApiMode, ModelThinkingMode, embedded_model_catalog};
use crate::claude_cli::{CliAuthStatus, resolve_cli_binary};
use crate::credentials::SecretStore;
use crate::models::{
    AiProviderKind, AiUsageMetrics, ApiProviderConfig, ChatContentBlock, ChatMessage, ChatRole,
    CliAgentKind, CliAgentProfile, ContextBundle, ContextItem, ContextItemKind, HttpProviderConfig,
    HttpProviderKind, LlmToolSpec, ProviderCredentialStatus, QuickAiActionKind, ThinkingConfig,
    ThinkingEffort, redact_secret, redact_secrets_in_text,
};
pub use crate::streaming::{SseStreamAssembler, parse_non_stream_response};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, read_text_preview,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::fmt;
use std::path::Path;

/// Persistent provider configuration filename inside Dev Commander config dir (zero raw keys).
pub const AI_PROVIDERS_FILE_NAME: &str = "ai_providers.json";

/// Project-level AI instruction files discovered automatically as transparent context.
pub const PROJECT_RULE_FILES: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md"];

const MAX_RULE_FILE_BYTES: usize = 64 * 1024;
const ANTHROPIC_API_VERSION: &str = "2023-06-01";
const MIN_ANTHROPIC_THINKING_BUDGET: u32 = 1024;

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

/// Anthropic Claude Messages API provider (`POST /v1/messages`).
#[derive(Debug, Default, Clone, Copy)]
pub struct AnthropicProvider;

impl HttpAiProvider for AnthropicProvider {
    fn http_kind(&self) -> HttpProviderKind {
        HttpProviderKind::Anthropic
    }

    fn build_request(
        &self,
        config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        let key = require_api_key("Anthropic", api_key)?;
        let model = resolve_model(config, request);
        let catalog = embedded_model_catalog();
        let entry = catalog.find_model(AiProviderKind::Anthropic, model);
        let mut max_tokens =
            catalog.resolve_max_tokens_for(AiProviderKind::Anthropic, model, request.max_tokens);
        let url = format!("{}/v1/messages", config.base_url().trim_end_matches('/'));

        let mut messages = Vec::with_capacity(request.messages.len());
        let mut inline_system = Vec::new();
        for msg in &request.messages {
            match msg.role {
                ChatRole::System => {
                    if !msg.content.trim().is_empty() {
                        inline_system.push(msg.content.as_str());
                    }
                }
                ChatRole::User => {
                    messages.push(serialize_anthropic_message("user", msg));
                }
                ChatRole::Assistant => {
                    messages.push(serialize_anthropic_message("assistant", msg));
                }
            }
        }
        let image_attachments = request.context.included_image_attachments();
        if !image_attachments.is_empty() {
            append_anthropic_images(&mut messages, &image_attachments);
        }

        let caching_enabled =
            request.enable_prompt_caching && entry.is_none_or(|e| e.supports_prompt_caching);

        // Build structured `system` blocks with `cache_control` on static base prompt & stable context.
        let mut system_blocks: Vec<Value> = Vec::new();
        let mut base_sys_parts = Vec::new();
        if let Some(sys) = request
            .system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            base_sys_parts.push(sys.to_string());
        }
        if !inline_system.is_empty() {
            base_sys_parts.push(inline_system.join("\n\n"));
        }
        if !base_sys_parts.is_empty() {
            let mut blk = json!({
                "type": "text",
                "text": base_sys_parts.join("\n\n"),
            });
            if caching_enabled && let Some(obj) = blk.as_object_mut() {
                obj.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
            }
            system_blocks.push(blk);
        }

        let (stable_ctx, dynamic_ctx) = request.split_context_sections();
        if !stable_ctx.is_empty() {
            let mut blk = json!({
                "type": "text",
                "text": format!("## Attached IDE Context\n{stable_ctx}"),
            });
            if caching_enabled && let Some(obj) = blk.as_object_mut() {
                obj.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
            }
            system_blocks.push(blk);
        }
        if !dynamic_ctx.is_empty() {
            system_blocks.push(json!({
                "type": "text",
                "text": format!("## Active Turn Context\n{dynamic_ctx}"),
            }));
        }

        // Configure Extended / Adaptive Thinking per catalog model family.
        let thinking_mode = entry
            .map(|e| e.thinking_mode)
            .unwrap_or(ModelThinkingMode::AdaptiveConfigurable);
        let mut thinking_payload: Option<Value> = None;
        let mut output_config_payload: Option<Value> = None;
        let mut thinking_active = false;

        match thinking_mode {
            ModelThinkingMode::AdaptiveRequired => {
                // Opus 5.5 / Fable 5.2: adaptive thinking is always active; never send `disabled` or `temperature`.
                thinking_payload = Some(json!({ "type": "adaptive" }));
                thinking_active = true;
                if let Some(cfg) = request.thinking.as_ref()
                    && cfg.effort != ThinkingEffort::Off
                {
                    output_config_payload = Some(json!({
                        "effort": map_anthropic_effort(cfg.effort),
                    }));
                }
            }
            ModelThinkingMode::AdaptiveConfigurable => {
                if let Some(cfg) = request.thinking.as_ref()
                    && cfg.enabled
                {
                    if let Some(budget) = cfg.budget_tokens {
                        let clamped_budget = budget.max(MIN_ANTHROPIC_THINKING_BUDGET);
                        let cap = entry.map(|e| e.max_output_tokens).unwrap_or(128_000);
                        if max_tokens <= clamped_budget {
                            max_tokens = clamped_budget.saturating_add(1024).min(cap);
                        }
                        thinking_payload = Some(json!({
                            "type": "enabled",
                            "budget_tokens": clamped_budget,
                        }));
                        thinking_active = true;
                    } else if cfg.effort != ThinkingEffort::Off {
                        thinking_payload = Some(json!({ "type": "adaptive" }));
                        output_config_payload = Some(json!({
                            "effort": map_anthropic_effort(cfg.effort),
                        }));
                        thinking_active = true;
                    }
                }
            }
            _ => {}
        }

        let mut body = json!({
            "model": model,
            "max_tokens": max_tokens,
            "stream": request.stream,
            "messages": messages,
        });

        if let Some(obj) = body.as_object_mut() {
            if !system_blocks.is_empty() {
                obj.insert("system".to_string(), Value::Array(system_blocks));
            }
            if let Some(thinking_val) = thinking_payload {
                obj.insert("thinking".to_string(), thinking_val);
            }
            if let Some(out_cfg) = output_config_payload {
                obj.insert("output_config".to_string(), out_cfg);
            }
            let allow_temperature =
                !thinking_active && entry.is_none_or(|e| e.supports_temperature);
            if allow_temperature && let Some(temp) = request.temperature {
                obj.insert("temperature".to_string(), json!(temp));
            }
            if !request.tools.is_empty() {
                let mut tool_defs: Vec<Value> = request
                    .tools
                    .iter()
                    .map(|t| {
                        json!({
                            "name": t.name,
                            "description": t.description,
                            "input_schema": t.input_schema,
                        })
                    })
                    .collect();
                if caching_enabled
                    && let Some(last) = tool_defs.last_mut()
                    && let Some(last_obj) = last.as_object_mut()
                {
                    last_obj.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
                }
                obj.insert("tools".to_string(), Value::Array(tool_defs));
            }
        }

        Ok(AiHttpRequest {
            method: HttpMethod::Post,
            url,
            headers: vec![
                ("content-type".to_string(), "application/json".to_string()),
                (
                    "anthropic-version".to_string(),
                    ANTHROPIC_API_VERSION.to_string(),
                ),
                ("x-api-key".to_string(), key.to_string()),
            ],
            body,
        })
    }
}

fn serialize_anthropic_message(role: &str, msg: &ChatMessage) -> Value {
    if msg.blocks.is_empty() {
        return json!({
            "role": role,
            "content": msg.content,
        });
    }

    let mut content_blocks = Vec::with_capacity(msg.blocks.len());
    for block in &msg.blocks {
        match block {
            ChatContentBlock::Text { text } => {
                if !text.is_empty() {
                    content_blocks.push(json!({
                        "type": "text",
                        "text": text,
                    }));
                }
            }
            ChatContentBlock::Thinking {
                thinking,
                signature,
            } => {
                let mut obj = json!({
                    "type": "thinking",
                    "thinking": thinking,
                });
                if let Some(sig) = signature.as_deref()
                    && let Some(map) = obj.as_object_mut()
                {
                    map.insert("signature".to_string(), Value::String(sig.to_string()));
                }
                content_blocks.push(obj);
            }
            ChatContentBlock::RedactedThinking { data } => {
                content_blocks.push(json!({
                    "type": "redacted_thinking",
                    "data": data,
                }));
            }
            ChatContentBlock::ToolUse {
                id, name, input, ..
            } => {
                content_blocks.push(json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input,
                }));
            }
            ChatContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => {
                let mut obj = json!({
                    "type": "tool_result",
                    "tool_use_id": tool_use_id,
                    "content": content,
                });
                if *is_error && let Some(map) = obj.as_object_mut() {
                    map.insert("is_error".to_string(), Value::Bool(true));
                }
                content_blocks.push(obj);
            }
        }
    }

    if content_blocks.is_empty() {
        json!({
            "role": role,
            "content": msg.content,
        })
    } else {
        json!({
            "role": role,
            "content": content_blocks,
        })
    }
}

fn map_anthropic_effort(effort: ThinkingEffort) -> &'static str {
    match effort {
        ThinkingEffort::Off | ThinkingEffort::Minimal | ThinkingEffort::Low => "low",
        ThinkingEffort::Medium => "medium",
        ThinkingEffort::High => "high",
        ThinkingEffort::XHigh | ThinkingEffort::Max => "max",
    }
}

/// OpenAI Responses API & Chat Completions API provider.
#[derive(Debug, Default, Clone, Copy)]
pub struct OpenAiProvider;

impl HttpAiProvider for OpenAiProvider {
    fn http_kind(&self) -> HttpProviderKind {
        HttpProviderKind::OpenAi
    }

    fn build_request(
        &self,
        config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        let key = require_api_key("OpenAI", api_key)?;
        let model = resolve_model(config, request);
        let catalog = embedded_model_catalog();
        let entry = catalog.find_model(AiProviderKind::OpenAi, model);
        let api_mode = entry
            .map(|e| e.api_mode)
            .unwrap_or(ModelApiMode::OpenAiResponses);

        match api_mode {
            ModelApiMode::OpenAiChatCompletions => {
                build_openai_chat_completions_request(config, request, Some(key), true)
            }
            _ => build_openai_responses_request(config, request, key),
        }
    }
}

fn build_openai_responses_request(
    config: &HttpProviderConfig,
    request: &AiChatRequest,
    api_key: &str,
) -> DcResult<AiHttpRequest> {
    let model = resolve_model(config, request);
    let catalog = embedded_model_catalog();
    let entry = catalog.find_model(AiProviderKind::OpenAi, model);
    let max_output_tokens =
        catalog.resolve_max_tokens_for(AiProviderKind::OpenAi, model, request.max_tokens);

    let trimmed_base = config.base_url().trim_end_matches('/');
    let url = if trimmed_base.ends_with("/v1") {
        format!("{trimmed_base}/responses")
    } else {
        format!("{trimmed_base}/v1/responses")
    };

    let mut instructions_parts = Vec::new();
    if let Some(sys) = request.composed_system_prompt() {
        instructions_parts.push(sys);
    }

    let mut input_items: Vec<Value> = Vec::with_capacity(request.messages.len());
    for msg in &request.messages {
        match msg.role {
            ChatRole::System => {
                if !msg.content.trim().is_empty() {
                    instructions_parts.push(msg.content.clone());
                }
            }
            ChatRole::User => {
                if msg.blocks.is_empty() {
                    input_items.push(json!({
                        "role": "user",
                        "content": msg.content,
                    }));
                } else {
                    for block in &msg.blocks {
                        match block {
                            ChatContentBlock::Text { text } if !text.is_empty() => {
                                input_items.push(json!({
                                    "role": "user",
                                    "content": text,
                                }));
                            }
                            ChatContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                ..
                            } => {
                                input_items.push(json!({
                                    "type": "function_call_output",
                                    "call_id": tool_use_id,
                                    "output": content,
                                }));
                            }
                            _ => {}
                        }
                    }
                }
            }
            ChatRole::Assistant => {
                if msg.blocks.is_empty() {
                    input_items.push(json!({
                        "role": "assistant",
                        "content": msg.content,
                    }));
                } else {
                    for block in &msg.blocks {
                        match block {
                            ChatContentBlock::Thinking {
                                thinking,
                                signature: Some(encrypted),
                            } if !encrypted.is_empty() => {
                                input_items.push(json!({
                                    "type": "reasoning",
                                    "encrypted_content": encrypted,
                                    "summary": if thinking.is_empty() {
                                        json!([])
                                    } else {
                                        json!([{ "type": "summary_text", "text": thinking }])
                                    },
                                }));
                            }
                            ChatContentBlock::Text { text } if !text.is_empty() => {
                                input_items.push(json!({
                                    "type": "message",
                                    "role": "assistant",
                                    "content": [{ "type": "output_text", "text": text }],
                                }));
                            }
                            ChatContentBlock::ToolUse {
                                id, name, input, ..
                            } => {
                                input_items.push(json!({
                                    "type": "function_call",
                                    "call_id": id,
                                    "name": name,
                                    "arguments": input.to_string(),
                                }));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    let image_attachments = request.context.included_image_attachments();
    if !image_attachments.is_empty() {
        append_openai_responses_images(&mut input_items, &image_attachments);
    }

    let thinking_mode = entry
        .map(|e| e.thinking_mode)
        .unwrap_or(ModelThinkingMode::OpenAiReasoningOptional);
    let allowed = entry.map(|e| e.allowed_thinking_efforts.as_slice());

    let mut reasoning_payload: Option<Value> = None;
    let mut reasoning_active = false;
    match thinking_mode {
        ModelThinkingMode::OpenAiReasoningRequired => {
            reasoning_active = true;
            let requested_effort = request
                .thinking
                .as_ref()
                .map(|t| t.effort)
                .filter(|&e| e != ThinkingEffort::Off)
                .unwrap_or(ThinkingEffort::Medium);
            let eff_str = map_openai_effort(requested_effort, allowed, false);
            let want_summary = request.thinking.as_ref().is_some_and(|t| t.enabled);
            reasoning_payload = Some(if want_summary {
                json!({ "effort": eff_str, "summary": "auto" })
            } else {
                json!({ "effort": eff_str })
            });
        }
        ModelThinkingMode::OpenAiReasoningOptional => {
            if let Some(cfg) = request.thinking.as_ref()
                && cfg.enabled
                && cfg.effort != ThinkingEffort::Off
            {
                reasoning_active = true;
                let eff_str = map_openai_effort(cfg.effort, allowed, true);
                reasoning_payload = Some(json!({
                    "effort": eff_str,
                    "summary": "auto",
                }));
            }
        }
        _ => {}
    }

    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "input": input_items,
        "max_output_tokens": max_output_tokens,
    });

    if let Some(obj) = body.as_object_mut() {
        if !instructions_parts.is_empty() {
            obj.insert(
                "instructions".to_string(),
                Value::String(instructions_parts.join("\n\n")),
            );
        }
        if let Some(reasoning) = reasoning_payload {
            obj.insert("reasoning".to_string(), reasoning);
        }
        let allow_temperature = !reasoning_active && entry.is_some_and(|e| e.supports_temperature);
        if allow_temperature && let Some(temp) = request.temperature {
            obj.insert("temperature".to_string(), json!(temp));
        }
        if !request.tools.is_empty() {
            // Responses API uses a flat function tool definition (no nested `function` wrapper).
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema,
                    })
                })
                .collect();
            obj.insert("tools".to_string(), Value::Array(tools));
        }
    }

    Ok(AiHttpRequest {
        method: HttpMethod::Post,
        url,
        headers: vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("authorization".to_string(), format!("Bearer {api_key}")),
        ],
        body,
    })
}

fn map_openai_effort(
    effort: ThinkingEffort,
    allowed: Option<&[ThinkingEffort]>,
    allow_none: bool,
) -> &'static str {
    let clamped = if let Some(list) = allowed
        && !list.is_empty()
        && !list.contains(&effort)
    {
        match effort {
            ThinkingEffort::Off if allow_none && list.contains(&ThinkingEffort::Off) => {
                ThinkingEffort::Off
            }
            ThinkingEffort::Off | ThinkingEffort::Minimal | ThinkingEffort::Low => {
                if list.contains(&ThinkingEffort::Low) {
                    ThinkingEffort::Low
                } else {
                    list[0]
                }
            }
            ThinkingEffort::XHigh | ThinkingEffort::Max => {
                if list.contains(&ThinkingEffort::High) {
                    ThinkingEffort::High
                } else {
                    *list.last().unwrap_or(&ThinkingEffort::Medium)
                }
            }
            ThinkingEffort::Medium | ThinkingEffort::High => {
                if list.contains(&ThinkingEffort::Medium) {
                    ThinkingEffort::Medium
                } else {
                    list[0]
                }
            }
        }
    } else {
        effort
    };

    match clamped {
        ThinkingEffort::Off if allow_none => "none",
        ThinkingEffort::Off | ThinkingEffort::Minimal | ThinkingEffort::Low => "low",
        ThinkingEffort::Medium => "medium",
        ThinkingEffort::High => "high",
        ThinkingEffort::XHigh => "xhigh",
        ThinkingEffort::Max => "max",
    }
}

/// Google Gemini `streamGenerateContent` / `generateContent` API provider.
#[derive(Debug, Default, Clone, Copy)]
pub struct GeminiProvider;

impl HttpAiProvider for GeminiProvider {
    fn http_kind(&self) -> HttpProviderKind {
        HttpProviderKind::Gemini
    }

    fn build_request(
        &self,
        config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        let key = require_api_key("Gemini", api_key)?;
        let model = resolve_model(config, request);
        let catalog = embedded_model_catalog();
        let entry = catalog.find_model(AiProviderKind::Gemini, model);
        let max_output_tokens =
            catalog.resolve_max_tokens_for(AiProviderKind::Gemini, model, request.max_tokens);

        let action = if request.stream {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        let url = format!(
            "{}/v1beta/models/{model}:{action}",
            config.base_url().trim_end_matches('/')
        );

        let mut contents = Vec::with_capacity(request.messages.len());
        let mut inline_system = Vec::new();
        for msg in &request.messages {
            match msg.role {
                ChatRole::System => {
                    if !msg.content.trim().is_empty() {
                        inline_system.push(msg.content.as_str());
                    }
                }
                ChatRole::User => {
                    contents.push(serialize_gemini_message("user", msg));
                }
                ChatRole::Assistant => {
                    contents.push(serialize_gemini_message("model", msg));
                }
            }
        }
        let image_attachments = request.context.included_image_attachments();
        if !image_attachments.is_empty() {
            append_gemini_images(&mut contents, &image_attachments);
        }

        let mut system_parts = Vec::new();
        if let Some(sys) = request.composed_system_prompt() {
            system_parts.push(sys);
        }
        if !inline_system.is_empty() {
            system_parts.push(inline_system.join("\n\n"));
        }

        let mut body = json!({
            "contents": contents,
        });

        if let Some(obj) = body.as_object_mut() {
            if let Some(cached_name) = request
                .gemini_cached_content
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                obj.insert(
                    "cachedContent".to_string(),
                    Value::String(cached_name.to_string()),
                );
            }
            if !system_parts.is_empty() {
                obj.insert(
                    "systemInstruction".to_string(),
                    json!({
                        "parts": [{ "text": system_parts.join("\n\n") }]
                    }),
                );
            }

            let mut gen_cfg = serde_json::Map::new();
            gen_cfg.insert("maxOutputTokens".to_string(), json!(max_output_tokens));
            if entry.is_none_or(|e| e.supports_temperature)
                && let Some(temp) = request.temperature
            {
                gen_cfg.insert("temperature".to_string(), json!(temp));
            }

            let thinking_mode = entry
                .map(|e| e.thinking_mode)
                .unwrap_or(ModelThinkingMode::GeminiThinkingLevel);
            if let Some(cfg) = request.thinking.as_ref()
                && cfg.enabled
                && cfg.effort != ThinkingEffort::Off
            {
                match thinking_mode {
                    ModelThinkingMode::GeminiThinkingLevel => {
                        let allowed = entry.map(|e| e.allowed_thinking_efforts.as_slice());
                        let level = map_gemini_thinking_level(cfg.effort, allowed);
                        gen_cfg.insert(
                            "thinkingConfig".to_string(),
                            json!({
                                "thinkingLevel": level,
                                "includeThoughts": true,
                            }),
                        );
                    }
                    ModelThinkingMode::GeminiThinkingBudget => {
                        let budget = cfg.budget_tokens.unwrap_or(match cfg.effort {
                            ThinkingEffort::Minimal | ThinkingEffort::Low => 1024,
                            ThinkingEffort::Medium => 4096,
                            ThinkingEffort::High | ThinkingEffort::XHigh | ThinkingEffort::Max => {
                                8192
                            }
                            ThinkingEffort::Off => 0,
                        });
                        gen_cfg.insert(
                            "thinkingConfig".to_string(),
                            json!({
                                "thinkingBudget": budget,
                                "includeThoughts": true,
                            }),
                        );
                    }
                    _ => {}
                }
            }

            obj.insert("generationConfig".to_string(), Value::Object(gen_cfg));

            if !request.tools.is_empty() {
                let decls: Vec<Value> = request
                    .tools
                    .iter()
                    .map(|t| {
                        json!({
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        })
                    })
                    .collect();
                obj.insert(
                    "tools".to_string(),
                    json!([{ "functionDeclarations": decls }]),
                );
            }
        }

        Ok(AiHttpRequest {
            method: HttpMethod::Post,
            url,
            headers: vec![
                ("content-type".to_string(), "application/json".to_string()),
                ("x-goog-api-key".to_string(), key.to_string()),
            ],
            body,
        })
    }
}

fn serialize_gemini_message(role: &str, msg: &ChatMessage) -> Value {
    if msg.blocks.is_empty() {
        return json!({
            "role": role,
            "parts": [{ "text": msg.content }],
        });
    }

    let mut parts = Vec::with_capacity(msg.blocks.len());
    for block in &msg.blocks {
        match block {
            ChatContentBlock::Text { text } => {
                if !text.is_empty() {
                    parts.push(json!({ "text": text }));
                }
            }
            ChatContentBlock::Thinking {
                thinking,
                signature,
            } => {
                let mut part = json!({
                    "thought": true,
                    "text": thinking,
                });
                if let Some(sig) = signature.as_deref()
                    && let Some(map) = part.as_object_mut()
                {
                    map.insert(
                        "thoughtSignature".to_string(),
                        Value::String(sig.to_string()),
                    );
                }
                parts.push(part);
            }
            ChatContentBlock::ToolUse {
                name,
                input,
                thought_signature,
                ..
            } => {
                let mut part = json!({
                    "functionCall": {
                        "name": name,
                        "args": input,
                    }
                });
                if let Some(sig) = thought_signature.as_deref()
                    && let Some(map) = part.as_object_mut()
                {
                    map.insert(
                        "thoughtSignature".to_string(),
                        Value::String(sig.to_string()),
                    );
                }
                parts.push(part);
            }
            ChatContentBlock::ToolResult {
                tool_use_id,
                tool_name,
                content,
                is_error,
            } => {
                let fn_name = tool_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(tool_use_id.as_str());
                let response_obj = if *is_error {
                    json!({ "error": content })
                } else {
                    json!({ "result": content })
                };
                parts.push(json!({
                    "functionResponse": {
                        "name": fn_name,
                        "response": response_obj,
                    }
                }));
            }
            ChatContentBlock::RedactedThinking { .. } => {}
        }
    }

    if parts.is_empty() {
        parts.push(json!({ "text": msg.content }));
    }

    json!({
        "role": role,
        "parts": parts,
    })
}

fn map_gemini_thinking_level(
    effort: ThinkingEffort,
    allowed: Option<&[ThinkingEffort]>,
) -> &'static str {
    let clamped = if let Some(list) = allowed
        && !list.is_empty()
        && !list.contains(&effort)
    {
        match effort {
            ThinkingEffort::XHigh | ThinkingEffort::Max => [
                ThinkingEffort::XHigh,
                ThinkingEffort::High,
                ThinkingEffort::Medium,
                ThinkingEffort::Low,
                ThinkingEffort::Minimal,
            ]
            .into_iter()
            .find(|candidate| list.contains(candidate))
            .unwrap_or_else(|| *list.last().unwrap_or(&ThinkingEffort::Medium)),
            ThinkingEffort::Off | ThinkingEffort::Minimal => [
                ThinkingEffort::Minimal,
                ThinkingEffort::Low,
                ThinkingEffort::Medium,
                ThinkingEffort::High,
            ]
            .into_iter()
            .find(|candidate| list.contains(candidate))
            .unwrap_or(list[0]),
            ThinkingEffort::Low => [
                ThinkingEffort::Low,
                ThinkingEffort::Minimal,
                ThinkingEffort::Medium,
                ThinkingEffort::High,
            ]
            .into_iter()
            .find(|candidate| list.contains(candidate))
            .unwrap_or(list[0]),
            ThinkingEffort::Medium | ThinkingEffort::High => [
                ThinkingEffort::High,
                ThinkingEffort::Medium,
                ThinkingEffort::Low,
                ThinkingEffort::Minimal,
            ]
            .into_iter()
            .find(|candidate| list.contains(candidate))
            .unwrap_or(list[0]),
        }
    } else {
        effort
    };

    match clamped {
        ThinkingEffort::Off | ThinkingEffort::Minimal => "MINIMAL",
        ThinkingEffort::Low => "LOW",
        ThinkingEffort::Medium => "MEDIUM",
        ThinkingEffort::High => "HIGH",
        ThinkingEffort::XHigh | ThinkingEffort::Max => "XHIGH",
    }
}

/// Local / custom OpenAI-compatible provider (Ollama, LM Studio, vLLM).
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalOpenAiProvider;

impl HttpAiProvider for LocalOpenAiProvider {
    fn http_kind(&self) -> HttpProviderKind {
        HttpProviderKind::LocalOpenAi
    }

    fn build_request(
        &self,
        config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        let optional_key = api_key.filter(|k| !k.trim().is_empty());
        build_openai_chat_completions_request(config, request, optional_key, false)
    }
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

fn append_anthropic_images(messages: &mut Vec<Value>, images: &[(&str, &str, &str)]) {
    let image_blocks: Vec<Value> = images
        .iter()
        .map(|(mime, b64, _)| {
            json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": mime,
                    "data": b64,
                }
            })
        })
        .collect();
    if let Some(last_user) = messages
        .iter_mut()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        && let Some(map) = last_user.as_object_mut()
    {
        let mut blocks = match map.remove("content") {
            Some(Value::Array(arr)) => arr,
            Some(Value::String(s)) if !s.is_empty() => vec![json!({ "type": "text", "text": s })],
            _ => Vec::new(),
        };
        blocks.extend(image_blocks);
        map.insert("content".to_string(), Value::Array(blocks));
        return;
    }
    messages.push(json!({
        "role": "user",
        "content": image_blocks,
    }));
}

fn append_openai_responses_images(input_items: &mut Vec<Value>, images: &[(&str, &str, &str)]) {
    let image_blocks: Vec<Value> = images
        .iter()
        .map(|(mime, b64, _)| {
            json!({
                "type": "input_image",
                "image_url": format!("data:{mime};base64,{b64}"),
            })
        })
        .collect();
    if let Some(last_user) = input_items
        .iter_mut()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        && let Some(map) = last_user.as_object_mut()
    {
        let mut blocks = match map.remove("content") {
            Some(Value::Array(arr)) => arr,
            Some(Value::String(s)) if !s.is_empty() => {
                vec![json!({ "type": "input_text", "text": s })]
            }
            _ => Vec::new(),
        };
        blocks.extend(image_blocks);
        map.insert("content".to_string(), Value::Array(blocks));
        return;
    }
    input_items.push(json!({
        "role": "user",
        "content": image_blocks,
    }));
}

fn append_gemini_images(contents: &mut Vec<Value>, images: &[(&str, &str, &str)]) {
    let image_parts: Vec<Value> = images
        .iter()
        .map(|(mime, b64, _)| {
            json!({
                "inlineData": {
                    "mimeType": mime,
                    "data": b64,
                }
            })
        })
        .collect();
    if let Some(last_user) = contents
        .iter_mut()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        && let Some(parts) = last_user.get_mut("parts").and_then(Value::as_array_mut)
    {
        parts.extend(image_parts);
        return;
    }
    contents.push(json!({
        "role": "user",
        "parts": image_parts,
    }));
}

fn append_openai_chat_images(
    messages: &mut Vec<Value>,
    images: &[(&str, &str, &str)],
    include_ollama_images_field: bool,
) {
    let image_blocks: Vec<Value> = images
        .iter()
        .map(|(mime, b64, _)| {
            json!({
                "type": "image_url",
                "image_url": {
                    "url": format!("data:{mime};base64,{b64}"),
                }
            })
        })
        .collect();
    let raw_b64_list: Vec<Value> = images
        .iter()
        .map(|(_, b64, _)| Value::String((*b64).to_string()))
        .collect();

    if let Some(last_user) = messages
        .iter_mut()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        && let Some(map) = last_user.as_object_mut()
    {
        let mut blocks = match map.remove("content") {
            Some(Value::Array(arr)) => arr,
            Some(Value::String(s)) if !s.is_empty() => vec![json!({ "type": "text", "text": s })],
            _ => Vec::new(),
        };
        blocks.extend(image_blocks);
        map.insert("content".to_string(), Value::Array(blocks));
        if include_ollama_images_field {
            map.insert("images".to_string(), Value::Array(raw_b64_list));
        }
        return;
    }

    let mut msg = json!({
        "role": "user",
        "content": image_blocks,
    });
    if include_ollama_images_field && let Some(map) = msg.as_object_mut() {
        map.insert("images".to_string(), Value::Array(raw_b64_list));
    }
    messages.push(msg);
}

fn resolve_model<'a>(config: &'a HttpProviderConfig, request: &'a AiChatRequest) -> &'a str {
    if request.model.trim().is_empty() {
        config.model()
    } else {
        request.model.as_str()
    }
}

fn require_api_key<'a>(provider_name: &str, api_key: Option<&'a str>) -> DcResult<&'a str> {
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

fn build_openai_chat_completions_request(
    config: &HttpProviderConfig,
    request: &AiChatRequest,
    api_key: Option<&str>,
    is_openai_cloud: bool,
) -> DcResult<AiHttpRequest> {
    let model = resolve_model(config, request);
    let catalog = embedded_model_catalog();
    let provider_kind = config.http_kind().as_provider_kind();
    let entry = catalog.find_model(provider_kind, model);
    let max_tokens = catalog.resolve_max_tokens_for(provider_kind, model, request.max_tokens);

    let trimmed_base = config.base_url().trim_end_matches('/');
    let url = if trimmed_base.ends_with("/v1") {
        format!("{trimmed_base}/chat/completions")
    } else {
        format!("{trimmed_base}/v1/chat/completions")
    };

    let mut messages = Vec::with_capacity(request.messages.len() + 1);
    if let Some(sys) = request.composed_system_prompt() {
        messages.push(json!({
            "role": "system",
            "content": sys,
        }));
    }
    for msg in &request.messages {
        match msg.role {
            ChatRole::System => {
                messages.push(json!({
                    "role": "system",
                    "content": msg.content,
                }));
            }
            ChatRole::User => {
                if msg.blocks.is_empty() {
                    messages.push(json!({
                        "role": "user",
                        "content": msg.content,
                    }));
                } else {
                    for block in &msg.blocks {
                        match block {
                            ChatContentBlock::Text { text } if !text.is_empty() => {
                                messages.push(json!({ "role": "user", "content": text }));
                            }
                            ChatContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                ..
                            } => {
                                messages.push(json!({
                                    "role": "tool",
                                    "tool_call_id": tool_use_id,
                                    "content": content,
                                }));
                            }
                            _ => {}
                        }
                    }
                }
            }
            ChatRole::Assistant => {
                if msg.blocks.is_empty() {
                    messages.push(json!({
                        "role": "assistant",
                        "content": msg.content,
                    }));
                } else {
                    let mut text_parts = Vec::new();
                    let mut tool_calls = Vec::new();
                    for block in &msg.blocks {
                        match block {
                            ChatContentBlock::Text { text } if !text.is_empty() => {
                                text_parts.push(text.as_str());
                            }
                            ChatContentBlock::ToolUse {
                                id, name, input, ..
                            } => {
                                tool_calls.push(json!({
                                    "id": id,
                                    "type": "function",
                                    "function": {
                                        "name": name,
                                        "arguments": input.to_string(),
                                    }
                                }));
                            }
                            _ => {}
                        }
                    }
                    let mut obj = json!({
                        "role": "assistant",
                        "content": if text_parts.is_empty() { Value::Null } else { Value::String(text_parts.join("")) },
                    });
                    if !tool_calls.is_empty()
                        && let Some(map) = obj.as_object_mut()
                    {
                        map.insert("tool_calls".to_string(), Value::Array(tool_calls));
                    }
                    messages.push(obj);
                }
            }
        }
    }

    let image_attachments = request.context.included_image_attachments();
    if !image_attachments.is_empty() {
        append_openai_chat_images(&mut messages, &image_attachments, !is_openai_cloud);
    }

    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "messages": messages,
    });
    if let Some(obj) = body.as_object_mut() {
        if request.stream && is_openai_cloud {
            obj.insert(
                "stream_options".to_string(),
                json!({ "include_usage": true }),
            );
        }
        // OpenAI cloud Chat Completions uses `max_completion_tokens`; local Ollama/vLLM uses `max_tokens`.
        let limit_key = if is_openai_cloud {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        obj.insert(limit_key.to_string(), json!(max_tokens));

        if entry.is_none_or(|e| e.supports_temperature)
            && let Some(temp) = request.temperature
        {
            obj.insert("temperature".to_string(), json!(temp));
        }

        if !request.tools.is_empty() {
            let openai_tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        }
                    })
                })
                .collect();
            obj.insert("tools".to_string(), Value::Array(openai_tools));
        }
    }

    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if let Some(key) = api_key {
        headers.push(("authorization".to_string(), format!("Bearer {key}")));
    }

    Ok(AiHttpRequest {
        method: HttpMethod::Post,
        url,
        headers,
        body,
    })
}

/// Estimates USD cost strictly from the versioned model catalog (zero substring guessing).
///
/// Returns `None` for any model not present in `crates/dc-ai/data/model-catalog.json`.
pub fn estimate_cost_usd(
    model: &str,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
) -> Option<f64> {
    let usage = AiUsageMetrics {
        input_tokens,
        output_tokens,
        ..AiUsageMetrics::default()
    };
    embedded_model_catalog().estimate_cost_for_usage(None, model, &usage)
}

/// Estimates USD cost from full usage metrics (including cache read/write & thinking tokens)
/// strictly via the versioned model catalog.
pub fn estimate_cost_for_usage(
    kind: Option<AiProviderKind>,
    model: &str,
    usage: &AiUsageMetrics,
) -> Option<f64> {
    embedded_model_catalog().estimate_cost_for_usage(kind, model, usage)
}

/// Built-in provider descriptor for locally authenticated Claude Code CLI (`claude auth login`).
pub fn default_claude_code_cli_provider() -> ApiProviderConfig {
    let catalog = embedded_model_catalog();
    ApiProviderConfig {
        id: "claude-code-cli".to_string(),
        kind: AiProviderKind::ClaudeCodeCli,
        label: "Claude Code (CLI / Login)".to_string(),
        model: catalog
            .default_model_for(AiProviderKind::ClaudeCodeCli)
            .to_string(),
        base_url: "https://claude.ai".to_string(),
        api_key_env_var: None,
        enabled: true,
    }
}

/// Loads persisted API provider configs from `<config_dir>/ai_providers.json`, falling back to
/// [`default_api_providers`] if no file exists yet. Automatically merges the built-in
/// `claude-code-cli` entry into legacy config files so existing installations see it immediately.
/// Never stores or reads plaintext API keys.
pub fn load_api_providers(config_dir: &Path) -> DcResult<Vec<ApiProviderConfig>> {
    let target = config_dir.join(AI_PROVIDERS_FILE_NAME);
    let stored: Option<Vec<ApiProviderConfig>> = read_json_optional(&target)?;
    match stored {
        Some(mut list) if !list.is_empty() => {
            if !list
                .iter()
                .any(|p| p.kind == AiProviderKind::ClaudeCodeCli || p.id == "claude-code-cli")
            {
                list.insert(0, default_claude_code_cli_provider());
            }
            Ok(list)
        }
        _ => Ok(default_api_providers()),
    }
}

/// Validates and atomically persists API provider configs to `<config_dir>/ai_providers.json`.
/// Rejects any raw secret accidentally entered in `api_key_env_var` or `base_url`.
pub fn save_api_providers(config_dir: &Path, providers: &[ApiProviderConfig]) -> DcResult<()> {
    for cfg in providers {
        cfg.validate()?;
    }
    let target = config_dir.join(AI_PROVIDERS_FILE_NAME);
    atomic_write_json(&target, &providers)
}

/// Resolves a provider's API key securely from its configured environment variable (never persisted).
pub fn resolve_provider_api_key(config: &ApiProviderConfig) -> Option<String> {
    let env_name = config.api_key_env_var.as_deref()?.trim();
    if env_name.is_empty() {
        return None;
    }
    std::env::var(env_name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Resolves a provider's API key from environment variable first, then from the provided OS keyring
/// `SecretStore`. Returns `(secret, credential_source)` where source is `env:<VAR>` or `keyring:<VAR>`.
pub fn resolve_provider_api_key_with_store(
    config: &ApiProviderConfig,
    store: &dyn SecretStore,
) -> Option<(String, String)> {
    let env_name = config.api_key_env_var.as_deref()?.trim();
    if env_name.is_empty() {
        return None;
    }
    if let Ok(val) = std::env::var(env_name) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), format!("env:{env_name}")));
        }
    }
    if let Ok(Some(val)) = store.get_secret(env_name) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), format!("keyring:{env_name}")));
        }
    }
    None
}

/// Computes non-sensitive credential readiness status for every configured API provider using
/// environment variables only (deterministic for pure unit tests).
pub fn provider_credential_statuses(
    providers: &[ApiProviderConfig],
) -> Vec<ProviderCredentialStatus> {
    providers
        .iter()
        .map(|cfg| {
            let (has_credentials, credential_source) = match cfg.kind {
                AiProviderKind::ClaudeCodeCli => (false, "claude-login-required".to_string()),
                AiProviderKind::LocalOpenAi => {
                    if let Some(env_var) = cfg.api_key_env_var.as_deref()
                        && resolve_provider_api_key(cfg).is_some()
                    {
                        (true, format!("env:{env_var}"))
                    } else {
                        (true, "local-no-key".to_string())
                    }
                }
                _ => match cfg.api_key_env_var.as_deref() {
                    Some(env_var) if resolve_provider_api_key(cfg).is_some() => {
                        (true, format!("env:{env_var}"))
                    }
                    Some(env_var) => (false, format!("missing:{env_var}")),
                    None => (false, "missing".to_string()),
                },
            };
            let ready = cfg.enabled && has_credentials && cfg.validate().is_ok();
            ProviderCredentialStatus {
                id: cfg.id.clone(),
                kind: cfg.kind,
                label: cfg.label.clone(),
                model: cfg.model.clone(),
                base_url: cfg.base_url.clone(),
                api_key_env_var: cfg.api_key_env_var.clone(),
                enabled: cfg.enabled,
                has_credentials,
                ready,
                credential_source,
                capabilities: cfg.kind.capabilities(),
            }
        })
        .collect()
}

/// Computes non-sensitive credential readiness status combining environment variables,
/// the OS keyring `SecretStore`, and the live Claude Code CLI authentication status.
pub fn provider_credential_statuses_with_store(
    providers: &[ApiProviderConfig],
    store: &dyn SecretStore,
    claude_auth: Option<&CliAuthStatus>,
) -> Vec<ProviderCredentialStatus> {
    providers
        .iter()
        .map(|cfg| {
            let (has_credentials, credential_source) = match cfg.kind {
                AiProviderKind::ClaudeCodeCli => match claude_auth {
                    Some(status) => (
                        status.installed && status.logged_in,
                        status.display_credential_source(),
                    ),
                    None => (false, "claude-login-required".to_string()),
                },
                AiProviderKind::LocalOpenAi => {
                    if let Some((_, source)) = resolve_provider_api_key_with_store(cfg, store) {
                        (true, source)
                    } else {
                        (true, "local-no-key".to_string())
                    }
                }
                _ => {
                    if let Some((_, source)) = resolve_provider_api_key_with_store(cfg, store) {
                        (true, source)
                    } else if let Some(env_var) = cfg.api_key_env_var.as_deref() {
                        (false, format!("missing:{env_var}"))
                    } else {
                        (false, "missing".to_string())
                    }
                }
            };
            let ready = cfg.enabled && has_credentials && cfg.validate().is_ok();
            ProviderCredentialStatus {
                id: cfg.id.clone(),
                kind: cfg.kind,
                label: cfg.label.clone(),
                model: cfg.model.clone(),
                base_url: cfg.base_url.clone(),
                api_key_env_var: cfg.api_key_env_var.clone(),
                enabled: cfg.enabled,
                has_credentials,
                ready,
                credential_source,
                capabilities: cfg.kind.capabilities(),
            }
        })
        .collect()
}

/// Built-in default API provider configurations (zero raw API keys; model IDs come exclusively
/// from `crates/dc-ai/data/model-catalog.json`).
pub fn default_api_providers() -> Vec<ApiProviderConfig> {
    let catalog = embedded_model_catalog();
    vec![
        default_claude_code_cli_provider(),
        ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic Claude".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::Anthropic)
                .to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("ANTHROPIC_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "openai-gpt".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI ChatGPT / Codex".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::OpenAi)
                .to_string(),
            base_url: "https://api.openai.com".to_string(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "google-gemini".to_string(),
            kind: AiProviderKind::Gemini,
            label: "Google Gemini".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::Gemini)
                .to_string(),
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            api_key_env_var: Some("GEMINI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::LocalOpenAi)
                .to_string(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
    ]
}

/// Execution mode for launching a local CLI coding agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CliAgentMode {
    Interactive,
    HeadlessJson,
}

/// Constructed command invocation for a CLI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliAgentCommand {
    pub program: String,
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// Returns the default CLI agent profile definitions before `PATH` probing.
pub fn default_cli_agent_profiles() -> Vec<CliAgentProfile> {
    vec![
        CliAgentProfile {
            id: "cli-claude-code".to_string(),
            kind: CliAgentKind::ClaudeCode,
            label: "Claude Code".to_string(),
            binary: "claude".to_string(),
            default_args: Vec::new(),
            available: false,
        },
        CliAgentProfile {
            id: "cli-gemini".to_string(),
            kind: CliAgentKind::GeminiCli,
            label: "Gemini CLI".to_string(),
            binary: "gemini".to_string(),
            default_args: Vec::new(),
            available: false,
        },
        CliAgentProfile {
            id: "cli-codex".to_string(),
            kind: CliAgentKind::CodexCli,
            label: "Codex CLI".to_string(),
            binary: "codex".to_string(),
            default_args: Vec::new(),
            available: false,
        },
    ]
}

/// Detects locally installed CLI agents (`claude`, `gemini`, `codex`) using `PATH` plus common
/// user-local install paths (so Finder-launched desktop bundles also find `~/.local/bin/claude`).
pub fn detect_cli_agents() -> Vec<CliAgentProfile> {
    let mut profiles = default_cli_agent_profiles();
    for profile in &mut profiles {
        profile.available = resolve_cli_binary(&profile.binary).is_some();
    }
    profiles
}

/// Detects CLI agents using an explicit `PATH` value (deterministic for unit tests).
pub fn detect_cli_agents_in_path(path_var: Option<&OsStr>) -> Vec<CliAgentProfile> {
    let mut profiles = default_cli_agent_profiles();
    for profile in &mut profiles {
        profile.available = find_executable_in_path(&profile.binary, path_var);
    }
    profiles
}

fn find_executable_in_path(binary: &str, path_var: Option<&OsStr>) -> bool {
    let Some(paths) = path_var else {
        return false;
    };
    for dir in std::env::split_paths(paths) {
        if is_executable_in_dir(&dir, binary) {
            return true;
        }
    }
    false
}

#[cfg(unix)]
fn is_executable_in_dir(dir: &Path, binary: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let Ok(meta) = std::fs::metadata(&candidate) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn is_executable_in_dir(dir: &Path, binary: &str) -> bool {
    let direct = dir.join(binary);
    if direct.is_file() {
        return true;
    }
    const EXTS: &[&str] = &["exe", "cmd", "bat", "com"];
    for ext in EXTS {
        let candidate = dir.join(format!("{binary}.{ext}"));
        if candidate.is_file() {
            return true;
        }
    }
    false
}

/// Builds the command and arguments to run a CLI agent interactively or in headless JSON mode.
pub fn build_cli_agent_command(
    profile: &CliAgentProfile,
    mode: CliAgentMode,
    prompt: Option<&str>,
    workspace_root: Option<&Path>,
) -> DcResult<CliAgentCommand> {
    if profile.binary.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "CLI agent binary must not be empty",
        ));
    }

    let mut args = profile.default_args.clone();
    match mode {
        CliAgentMode::Interactive => {
            if let Some(p) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
                args.push(p.to_string());
            }
        }
        CliAgentMode::HeadlessJson => {
            let prompt_text = prompt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        "Headless CLI agent execution requires a non-empty prompt",
                    )
                })?;

            match profile.kind {
                CliAgentKind::ClaudeCode => {
                    args.push("-p".to_string());
                    args.push(prompt_text.to_string());
                    args.push("--output-format".to_string());
                    args.push("stream-json".to_string());
                    args.push("--verbose".to_string());
                }
                CliAgentKind::GeminiCli => {
                    args.push("-p".to_string());
                    args.push(prompt_text.to_string());
                    args.push("--output-format".to_string());
                    args.push("stream-json".to_string());
                }
                CliAgentKind::CodexCli => {
                    args.push("exec".to_string());
                    args.push("--json".to_string());
                    args.push(prompt_text.to_string());
                }
            }
        }
    }

    Ok(CliAgentCommand {
        program: profile.binary.clone(),
        args,
        cwd: workspace_root.map(|p| p.to_string_lossy().into_owned()),
    })
}

/// Discovers `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md` at `workspace_root` into a transparent `ContextBundle`.
pub fn collect_project_rule_files(workspace_root: &Path) -> DcResult<ContextBundle> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            workspace_root,
        ));
    }

    let mut bundle = ContextBundle::default();
    for file_name in PROJECT_RULE_FILES {
        let candidate = workspace_root.join(file_name);
        if !candidate.is_file() {
            continue;
        }
        let preview = read_text_preview(&candidate, Some(MAX_RULE_FILE_BYTES))?;
        if preview.is_binary {
            continue;
        }
        let id = format!("rule-{}", file_name.to_ascii_lowercase().replace('.', "-"));
        let item = ContextItem::new(
            id,
            ContextItemKind::ProjectRules,
            format!("@{file_name}"),
            Some(preview.path),
            preview.content,
            true,
        );
        bundle.add_item(item);
    }

    Ok(bundle)
}

/// Builds a deterministic prompt string for IDE Quick AI actions.
pub fn build_quick_action_prompt(
    action: QuickAiActionKind,
    code_or_input: &str,
    language: Option<&str>,
    extra_instruction: Option<&str>,
) -> String {
    let lang = language.unwrap_or("").trim();
    let fenced = format!("```{lang}\n{code_or_input}\n```");
    let extra = extra_instruction
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\n\nAdditional context:\n{s}"))
        .unwrap_or_default();

    match action {
        QuickAiActionKind::ExplainCode => {
            format!(
                "Explain the following code concisely, highlighting control flow, edge cases, and potential pitfalls:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::FixDiagnostic => {
            format!(
                "Fix the reported diagnostic/compiler error in the following code and return a minimal corrected version:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::GenerateUnitTests => {
            format!(
                "Generate comprehensive, deterministic unit tests covering normal and boundary cases for the following code:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::GenerateCommitMessage => {
            format!(
                "Generate a concise Conventional Commit message (subject <= 72 chars plus optional bullet body) for the following git diff:\n\n```diff\n{code_or_input}\n```{extra}"
            )
        }
        QuickAiActionKind::GenerateInlineCode => {
            let instruction = extra_instruction
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Improve and complete the selected code.");
            format!(
                "Apply the following inline edit instruction and return ONLY the updated code block for diff preview.\n\nInstruction: {instruction}\n\nOriginal code:\n{fenced}"
            )
        }
    }
}
