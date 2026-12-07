use crate::claude_cli::{
    ClaudeStreamEvent, CliAuthStatus, build_claude_cli_prompts, parse_claude_stream_json_line,
    resolve_cli_binary,
};
use crate::credentials::SecretStore;
use crate::models::{
    AiProviderKind, AiStreamChunk, AiUsageMetrics, ApiProviderConfig, ChatMessage, ChatRole,
    CliAgentKind, CliAgentProfile, ContextBundle, ContextItem, ContextItemKind,
    ProviderCredentialStatus, QuickAiActionKind, redact_secret, redact_secrets_in_text,
};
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
const DEFAULT_MAX_TOKENS: u32 = 4096;

/// Outbound HTTP request descriptor produced by an `AiProvider`.
///
/// Implements a secret-redacting `Debug` representation so authorization and
/// API key headers never leak into logs.
#[derive(Clone, PartialEq)]
pub struct AiHttpRequest {
    pub method: String,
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

/// Provider-agnostic chat request input.
#[derive(Debug, Clone, PartialEq)]
pub struct AiChatRequest {
    pub model: String,
    pub system_prompt: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub context: ContextBundle,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub stream: bool,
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
}

/// Unified abstraction implemented by all direct AI API providers.
pub trait AiProvider: Send + Sync {
    fn kind(&self) -> AiProviderKind;

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest>;

    /// Parses the JSON/control payload of a single SSE `data:` frame.
    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>>;
}

/// Anthropic Claude Messages API provider.
#[derive(Debug, Default, Clone, Copy)]
pub struct AnthropicProvider;

impl AiProvider for AnthropicProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::Anthropic
    }

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        config.validate()?;
        let key = require_api_key("Anthropic", api_key)?;
        let model = resolve_model(config, request);
        let url = format!("{}/v1/messages", config.base_url.trim_end_matches('/'));

        let mut messages = Vec::with_capacity(request.messages.len());
        let mut inline_system = Vec::new();
        for msg in &request.messages {
            match msg.role {
                ChatRole::System => inline_system.push(msg.content.as_str()),
                ChatRole::User => messages.push(json!({
                    "role": "user",
                    "content": msg.content,
                })),
                ChatRole::Assistant => messages.push(json!({
                    "role": "assistant",
                    "content": msg.content,
                })),
            }
        }

        let mut system_parts = Vec::new();
        if let Some(sys) = request.composed_system_prompt() {
            system_parts.push(sys);
        }
        if !inline_system.is_empty() {
            system_parts.push(inline_system.join("\n\n"));
        }

        let mut body = json!({
            "model": model,
            "max_tokens": request.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
            "stream": request.stream,
            "messages": messages,
        });
        if !system_parts.is_empty()
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert(
                "system".to_string(),
                Value::String(system_parts.join("\n\n")),
            );
        }
        if let Some(temp) = request.temperature
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("temperature".to_string(), json!(temp));
        }

        Ok(AiHttpRequest {
            method: "POST".to_string(),
            url,
            headers: vec![
                ("content-type".to_string(), "application/json".to_string()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
                ("x-api-key".to_string(), key.to_string()),
            ],
            body,
        })
    }

    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>> {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let val: Value = parse_json_payload("Anthropic", trimmed)?;
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "message_start" => {
                let input_tokens = val
                    .get("message")
                    .and_then(|m| m.get("usage"))
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64);
                if input_tokens.is_none() {
                    return Ok(None);
                }
                Ok(Some(AiStreamChunk {
                    delta_text: String::new(),
                    done: false,
                    finish_reason: None,
                    usage_tokens: None,
                    input_tokens,
                    output_tokens: None,
                    estimated_cost_usd: None,
                }))
            }
            "content_block_delta" => {
                let text = val
                    .get("delta")
                    .and_then(|d| d.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(AiStreamChunk {
                    delta_text: text.to_string(),
                    done: false,
                    finish_reason: None,
                    usage_tokens: None,
                    input_tokens: None,
                    output_tokens: None,
                    estimated_cost_usd: None,
                }))
            }
            "message_delta" => {
                let stop_reason = val
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let output_tokens = val
                    .get("usage")
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(Value::as_u64);
                Ok(Some(AiStreamChunk {
                    delta_text: String::new(),
                    done: false,
                    finish_reason: stop_reason,
                    usage_tokens: output_tokens,
                    input_tokens: None,
                    output_tokens,
                    estimated_cost_usd: None,
                }))
            }
            "message_stop" => Ok(Some(AiStreamChunk {
                delta_text: String::new(),
                done: true,
                finish_reason: None,
                usage_tokens: None,
                input_tokens: None,
                output_tokens: None,
                estimated_cost_usd: None,
            })),
            "error" => {
                let msg = val
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("Anthropic stream error");
                Err(DcError::new(
                    DcErrorCode::Internal,
                    redact_secrets_in_text(msg),
                ))
            }
            _ => Ok(None),
        }
    }
}

/// OpenAI ChatGPT / Codex Chat Completions API provider.
#[derive(Debug, Default, Clone, Copy)]
pub struct OpenAiProvider;

impl AiProvider for OpenAiProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::OpenAi
    }

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        config.validate()?;
        let key = require_api_key("OpenAI", api_key)?;
        build_openai_compatible_request(config, request, Some(key))
    }

    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>> {
        parse_openai_sse_data("OpenAI", data)
    }
}

/// Google Gemini `streamGenerateContent` API provider.
#[derive(Debug, Default, Clone, Copy)]
pub struct GeminiProvider;

impl AiProvider for GeminiProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::Gemini
    }

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        config.validate()?;
        let key = require_api_key("Gemini", api_key)?;
        let model = resolve_model(config, request);
        let action = if request.stream {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        let url = format!(
            "{}/v1beta/models/{model}:{action}",
            config.base_url.trim_end_matches('/')
        );

        let mut contents = Vec::with_capacity(request.messages.len());
        let mut inline_system = Vec::new();
        for msg in &request.messages {
            match msg.role {
                ChatRole::System => inline_system.push(msg.content.as_str()),
                ChatRole::User => contents.push(json!({
                    "role": "user",
                    "parts": [{ "text": msg.content }],
                })),
                ChatRole::Assistant => contents.push(json!({
                    "role": "model",
                    "parts": [{ "text": msg.content }],
                })),
            }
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
        if !system_parts.is_empty()
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert(
                "systemInstruction".to_string(),
                json!({
                    "parts": [{ "text": system_parts.join("\n\n") }]
                }),
            );
        }

        let mut gen_cfg = serde_json::Map::new();
        if let Some(max_tokens) = request.max_tokens {
            gen_cfg.insert("maxOutputTokens".to_string(), json!(max_tokens));
        }
        if let Some(temp) = request.temperature {
            gen_cfg.insert("temperature".to_string(), json!(temp));
        }
        if !gen_cfg.is_empty()
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("generationConfig".to_string(), Value::Object(gen_cfg));
        }

        Ok(AiHttpRequest {
            method: "POST".to_string(),
            url,
            headers: vec![
                ("content-type".to_string(), "application/json".to_string()),
                ("x-goog-api-key".to_string(), key.to_string()),
            ],
            body,
        })
    }

    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>> {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if trimmed == "[DONE]" {
            return Ok(Some(AiStreamChunk {
                delta_text: String::new(),
                done: true,
                finish_reason: Some("STOP".to_string()),
                usage_tokens: None,
                input_tokens: None,
                output_tokens: None,
                estimated_cost_usd: None,
            }));
        }
        let val: Value = parse_json_payload("Gemini", trimmed)?;
        if let Some(err_msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return Err(DcError::new(
                DcErrorCode::Internal,
                redact_secrets_in_text(err_msg),
            ));
        }

        let candidate = val
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());

        let mut delta_text = String::new();
        if let Some(parts) = candidate
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    delta_text.push_str(text);
                }
            }
        }

        let finish_reason = candidate
            .and_then(|c| c.get("finishReason"))
            .and_then(Value::as_str)
            .filter(|reason| !reason.is_empty())
            .map(ToOwned::to_owned);

        let usage_meta = val.get("usageMetadata");
        let input_tokens = usage_meta
            .and_then(|u| u.get("promptTokenCount"))
            .and_then(Value::as_u64);
        let output_tokens = usage_meta
            .and_then(|u| u.get("candidatesTokenCount"))
            .and_then(Value::as_u64);
        let usage_tokens = usage_meta
            .and_then(|u| u.get("totalTokenCount"))
            .and_then(Value::as_u64);

        let done = finish_reason.is_some();
        if delta_text.is_empty() && !done && usage_tokens.is_none() {
            return Ok(None);
        }

        Ok(Some(AiStreamChunk {
            delta_text,
            done,
            finish_reason,
            usage_tokens,
            input_tokens,
            output_tokens,
            estimated_cost_usd: None,
        }))
    }
}

/// Local / custom OpenAI-compatible provider (Ollama, LM Studio, vLLM).
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalOpenAiProvider;

impl AiProvider for LocalOpenAiProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::LocalOpenAi
    }

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        config.validate()?;
        let optional_key = api_key.filter(|k| !k.trim().is_empty());
        build_openai_compatible_request(config, request, optional_key)
    }

    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>> {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if trimmed == "[DONE]" {
            return Ok(Some(AiStreamChunk {
                delta_text: String::new(),
                done: true,
                finish_reason: Some("stop".to_string()),
                usage_tokens: None,
                input_tokens: None,
                output_tokens: None,
                estimated_cost_usd: None,
            }));
        }
        let val: Value = parse_json_payload("LocalOpenAi", trimmed)?;
        // Support OpenAI SSE shape first (`choices[0].delta.content`).
        if val.get("choices").is_some() {
            return parse_openai_value(&val);
        }
        // Fallback for native Ollama JSON-line shape (`message.content` + `done`).
        let delta_text = val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let done = val.get("done").and_then(Value::as_bool).unwrap_or(false);
        let finish_reason = val
            .get("done_reason")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| if done { Some("stop".to_string()) } else { None });
        let input_tokens = val.get("prompt_eval_count").and_then(Value::as_u64);
        let output_tokens = val.get("eval_count").and_then(Value::as_u64);
        let usage_tokens = match (input_tokens, output_tokens) {
            (Some(i), Some(o)) => Some(i.saturating_add(o)),
            (None, Some(o)) => Some(o),
            (Some(i), None) => Some(i),
            (None, None) => None,
        };

        if delta_text.is_empty() && !done && usage_tokens.is_none() {
            return Ok(None);
        }

        Ok(Some(AiStreamChunk {
            delta_text,
            done,
            finish_reason,
            usage_tokens,
            input_tokens,
            output_tokens,
            estimated_cost_usd: None,
        }))
    }
}

/// Local Claude Code CLI provider authenticated via `claude auth login` (browser OAuth).
///
/// Chat streaming runs through [`crate::claude_cli::stream_claude_cli_chat`] rather than raw HTTP;
/// this `AiProvider` implementation exposes the sanitized descriptor and NDJSON parser uniformly.
#[derive(Debug, Default, Clone, Copy)]
pub struct ClaudeCodeCliProvider;

impl AiProvider for ClaudeCodeCliProvider {
    fn kind(&self) -> AiProviderKind {
        AiProviderKind::ClaudeCodeCli
    }

    fn build_request(
        &self,
        config: &ApiProviderConfig,
        request: &AiChatRequest,
        _api_key: Option<&str>,
    ) -> DcResult<AiHttpRequest> {
        config.validate()?;
        let model = resolve_model(config, request);
        let (system_prompt, user_prompt) = build_claude_cli_prompts(request);
        Ok(AiHttpRequest {
            method: "CLI".to_string(),
            url: config.base_url.clone(),
            headers: Vec::new(),
            body: json!({
                "model": model,
                "system": system_prompt,
                "prompt": user_prompt,
                "stream": request.stream,
            }),
        })
    }

    fn parse_sse_data(&self, data: &str) -> DcResult<Option<AiStreamChunk>> {
        let Some(event) = parse_claude_stream_json_line(data) else {
            return Ok(None);
        };
        match event {
            ClaudeStreamEvent::MessageStart => Ok(None),
            ClaudeStreamEvent::Delta { text } => Ok(Some(AiStreamChunk {
                delta_text: text,
                done: false,
                finish_reason: None,
                usage_tokens: None,
                input_tokens: None,
                output_tokens: None,
                estimated_cost_usd: None,
            })),
            ClaudeStreamEvent::AssistantMessage {
                text,
                input_tokens,
                output_tokens,
            } => Ok(Some(AiStreamChunk {
                delta_text: text,
                done: false,
                finish_reason: None,
                usage_tokens: None,
                input_tokens,
                output_tokens,
                estimated_cost_usd: None,
            })),
            ClaudeStreamEvent::Result {
                text,
                is_error,
                input_tokens,
                output_tokens,
                total_cost_usd,
                stop_reason,
            } => {
                if is_error {
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        redact_secrets_in_text(
                            text.as_deref()
                                .unwrap_or("Claude Code CLI returned an error"),
                        ),
                    ));
                }
                let usage_tokens = match (input_tokens, output_tokens) {
                    (Some(i), Some(o)) => Some(i.saturating_add(o)),
                    (Some(i), None) => Some(i),
                    (None, Some(o)) => Some(o),
                    (None, None) => None,
                };
                Ok(Some(AiStreamChunk {
                    delta_text: text.unwrap_or_default(),
                    done: true,
                    finish_reason: stop_reason.or_else(|| Some("stop".to_string())),
                    usage_tokens,
                    input_tokens,
                    output_tokens,
                    estimated_cost_usd: total_cost_usd,
                }))
            }
        }
    }
}

/// Instantiates the concrete `AiProvider` implementation for a given `AiProviderKind`.
pub fn provider_for_kind(kind: AiProviderKind) -> Box<dyn AiProvider> {
    match kind {
        AiProviderKind::ClaudeCodeCli => Box::new(ClaudeCodeCliProvider),
        AiProviderKind::Anthropic => Box::new(AnthropicProvider),
        AiProviderKind::OpenAi => Box::new(OpenAiProvider),
        AiProviderKind::Gemini => Box::new(GeminiProvider),
        AiProviderKind::LocalOpenAi => Box::new(LocalOpenAiProvider),
    }
}

fn resolve_model<'a>(config: &'a ApiProviderConfig, request: &'a AiChatRequest) -> &'a str {
    if request.model.trim().is_empty() {
        config.model.as_str()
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
                format!("Missing API key for {provider_name}; configure its environment variable or OS keyring entry"),
            )
        })
}

fn build_openai_compatible_request(
    config: &ApiProviderConfig,
    request: &AiChatRequest,
    api_key: Option<&str>,
) -> DcResult<AiHttpRequest> {
    let model = resolve_model(config, request);
    let trimmed_base = config.base_url.trim_end_matches('/');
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
        let role = match msg.role {
            ChatRole::System => "system",
            ChatRole::User => "user",
            ChatRole::Assistant => "assistant",
        };
        messages.push(json!({
            "role": role,
            "content": msg.content,
        }));
    }

    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "messages": messages,
    });
    if request.stream
        && config.kind == AiProviderKind::OpenAi
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "stream_options".to_string(),
            json!({ "include_usage": true }),
        );
    }
    if let Some(max_tokens) = request.max_tokens
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("max_tokens".to_string(), json!(max_tokens));
    }
    if let Some(temp) = request.temperature
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("temperature".to_string(), json!(temp));
    }

    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if let Some(key) = api_key {
        headers.push(("authorization".to_string(), format!("Bearer {key}")));
    }

    Ok(AiHttpRequest {
        method: "POST".to_string(),
        url,
        headers,
        body,
    })
}

fn parse_json_payload(provider: &str, trimmed: &str) -> DcResult<Value> {
    serde_json::from_str(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid {provider} SSE JSON payload: {err}"),
        )
    })
}

fn parse_openai_sse_data(provider: &str, data: &str) -> DcResult<Option<AiStreamChunk>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed == "[DONE]" {
        return Ok(Some(AiStreamChunk {
            delta_text: String::new(),
            done: true,
            finish_reason: Some("stop".to_string()),
            usage_tokens: None,
            input_tokens: None,
            output_tokens: None,
            estimated_cost_usd: None,
        }));
    }
    let val: Value = parse_json_payload(provider, trimmed)?;
    parse_openai_value(&val)
}

fn parse_openai_value(val: &Value) -> DcResult<Option<AiStreamChunk>> {
    if let Some(err_msg) = val
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(DcError::new(
            DcErrorCode::Internal,
            redact_secrets_in_text(err_msg),
        ));
    }

    let choice = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first());

    let delta_text = choice
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .or_else(|| {
            choice
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string();

    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let usage = val.get("usage");
    let input_tokens = usage
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let output_tokens = usage
        .and_then(|u| u.get("completion_tokens"))
        .and_then(Value::as_u64);
    let usage_tokens = usage
        .and_then(|u| u.get("total_tokens"))
        .and_then(Value::as_u64)
        .or_else(|| match (input_tokens, output_tokens) {
            (Some(i), Some(o)) => Some(i.saturating_add(o)),
            _ => None,
        });

    if delta_text.is_empty() && finish_reason.is_none() && usage_tokens.is_none() {
        return Ok(None);
    }

    Ok(Some(AiStreamChunk {
        delta_text,
        done: false,
        finish_reason,
        usage_tokens,
        input_tokens,
        output_tokens,
        estimated_cost_usd: None,
    }))
}

/// Parses a complete non-streaming JSON response from any supported provider into a final [`AiStreamChunk`].
pub fn parse_non_stream_response(kind: AiProviderKind, val: &Value) -> DcResult<AiStreamChunk> {
    if let Some(err_msg) = val
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(DcError::new(
            DcErrorCode::Internal,
            redact_secrets_in_text(err_msg),
        ));
    }

    match kind {
        AiProviderKind::ClaudeCodeCli => {
            let text = val
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Ok(AiStreamChunk {
                delta_text: text,
                done: true,
                finish_reason: Some("stop".to_string()),
                usage_tokens: None,
                input_tokens: None,
                output_tokens: None,
                estimated_cost_usd: val.get("total_cost_usd").and_then(Value::as_f64),
            })
        }
        AiProviderKind::Anthropic => {
            let mut text = String::new();
            if let Some(blocks) = val.get("content").and_then(Value::as_array) {
                for block in blocks {
                    if let Some(t) = block.get("text").and_then(Value::as_str) {
                        text.push_str(t);
                    }
                }
            }
            let input_tokens = val
                .get("usage")
                .and_then(|u| u.get("input_tokens"))
                .and_then(Value::as_u64);
            let output_tokens = val
                .get("usage")
                .and_then(|u| u.get("output_tokens"))
                .and_then(Value::as_u64);
            let usage_tokens = match (input_tokens, output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                (_, Some(o)) => Some(o),
                (Some(i), None) => Some(i),
                _ => None,
            };
            let finish_reason = val
                .get("stop_reason")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Ok(AiStreamChunk {
                delta_text: text,
                done: true,
                finish_reason,
                usage_tokens,
                input_tokens,
                output_tokens,
                estimated_cost_usd: None,
            })
        }
        AiProviderKind::OpenAi | AiProviderKind::LocalOpenAi => {
            if let Some(chunk) = parse_openai_value(val)? {
                return Ok(AiStreamChunk {
                    done: true,
                    ..chunk
                });
            }
            // Fallback for native Ollama JSON response (`message.content`)
            let text = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let input_tokens = val.get("prompt_eval_count").and_then(Value::as_u64);
            let output_tokens = val.get("eval_count").and_then(Value::as_u64);
            let usage_tokens = match (input_tokens, output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                (_, Some(o)) => Some(o),
                (Some(i), None) => Some(i),
                _ => None,
            };
            Ok(AiStreamChunk {
                delta_text: text,
                done: true,
                finish_reason: val
                    .get("done_reason")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| Some("stop".to_string())),
                usage_tokens,
                input_tokens,
                output_tokens,
                estimated_cost_usd: None,
            })
        }
        AiProviderKind::Gemini => {
            let serialized = val.to_string();
            let provider = GeminiProvider;
            let mut chunk = provider
                .parse_sse_data(&serialized)?
                .unwrap_or(AiStreamChunk {
                    delta_text: String::new(),
                    done: true,
                    finish_reason: Some("STOP".to_string()),
                    usage_tokens: None,
                    input_tokens: None,
                    output_tokens: None,
                    estimated_cost_usd: None,
                });
            chunk.done = true;
            Ok(chunk)
        }
    }
}

/// Estimates USD cost for common provider models from input/output token counts.
pub fn estimate_cost_usd(
    model: &str,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
) -> Option<f64> {
    let lower = model.trim().to_ascii_lowercase();
    let (in_per_m, out_per_m) = if lower.contains("claude-opus") {
        (15.0, 75.0)
    } else if lower.contains("claude-sonnet") {
        (3.0, 15.0)
    } else if lower.contains("claude-haiku") {
        (0.8, 4.0)
    } else if lower.contains("gpt-5") || lower.contains("gpt-4.1") || lower.contains("gpt-4o") {
        (2.5, 10.0)
    } else if lower.contains("o4-mini") || lower.contains("mini") {
        (1.1, 4.4)
    } else if lower.contains("gemini-2.5-pro") {
        (1.25, 10.0)
    } else if lower.contains("gemini-2.5-flash") || lower.contains("flash") {
        (0.15, 0.6)
    } else {
        // Local / unknown pricing models report 0.0 for local or None for unknown
        return None;
    };

    let i = input_tokens.unwrap_or(0) as f64;
    let o = output_tokens.unwrap_or(0) as f64;
    if i == 0.0 && o == 0.0 {
        return None;
    }
    Some(((i * in_per_m) + (o * out_per_m)) / 1_000_000.0)
}

/// Incremental SSE frame assembler shared across all direct API providers.
///
/// Properly buffers incomplete multi-byte UTF-8 sequences across TCP chunk boundaries so
/// characters split mid-codepoint are never corrupted into U+FFFD replacement characters.
pub struct SseStreamAssembler {
    provider: Box<dyn AiProvider>,
    utf8_pending: Vec<u8>,
    buffer: String,
    assembled_text: String,
    done: bool,
    finish_reason: Option<String>,
    usage_tokens: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

impl SseStreamAssembler {
    pub fn new(kind: AiProviderKind) -> Self {
        Self {
            provider: provider_for_kind(kind),
            utf8_pending: Vec::new(),
            buffer: String::new(),
            assembled_text: String::new(),
            done: false,
            finish_reason: None,
            usage_tokens: None,
            input_tokens: None,
            output_tokens: None,
        }
    }

    /// Feeds raw TCP/HTTP bytes while preserving incomplete trailing multi-byte UTF-8 sequences
    /// until the remaining continuation bytes arrive in the next chunk.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> DcResult<Vec<AiStreamChunk>> {
        if bytes.is_empty() {
            return Ok(Vec::new());
        }
        self.utf8_pending.extend_from_slice(bytes);
        let mut decoded = String::new();

        loop {
            match std::str::from_utf8(&self.utf8_pending) {
                Ok(valid) => {
                    decoded.push_str(valid);
                    self.utf8_pending.clear();
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        // Safe because `valid_up_to` is guaranteed to be a valid UTF-8 boundary.
                        if let Ok(prefix) = std::str::from_utf8(&self.utf8_pending[..valid_up_to]) {
                            decoded.push_str(prefix);
                        }
                        self.utf8_pending.drain(..valid_up_to);
                    }
                    match err.error_len() {
                        Some(invalid_len) => {
                            // Truly invalid byte sequence in stream: replace only the invalid bytes.
                            decoded.push('\u{FFFD}');
                            let drop_len = invalid_len.min(self.utf8_pending.len());
                            self.utf8_pending.drain(..drop_len);
                        }
                        None => {
                            // Incomplete trailing multi-byte UTF-8 codepoint: keep bytes for next chunk!
                            break;
                        }
                    }
                }
            }
        }

        if decoded.is_empty() {
            return Ok(Vec::new());
        }
        self.push_str(&decoded)
    }

    pub fn push_str(&mut self, chunk: &str) -> DcResult<Vec<AiStreamChunk>> {
        let normalized = chunk.replace("\r\n", "\n");
        self.buffer.push_str(&normalized);

        let mut emitted = Vec::new();
        while let Some(boundary) = self.buffer.find("\n\n") {
            let frame = self.buffer[..boundary].to_string();
            self.buffer.drain(..boundary + 2);
            if let Some(parsed) = self.process_frame(&frame)? {
                emitted.push(parsed);
            }
        }
        Ok(emitted)
    }

    /// Flushes any trailing buffered bytes or frames (e.g., NDJSON or SSE frame without trailing blank line).
    pub fn finish(&mut self) -> DcResult<Vec<AiStreamChunk>> {
        let mut emitted = Vec::new();
        if !self.utf8_pending.is_empty() {
            let trailing_bytes = std::mem::take(&mut self.utf8_pending);
            let lossy = String::from_utf8_lossy(&trailing_bytes).into_owned();
            emitted.extend(self.push_str(&lossy)?);
        }
        let remaining = std::mem::take(&mut self.buffer);
        let trimmed = remaining.trim();
        if trimmed.is_empty() {
            return Ok(emitted);
        }
        if let Some(parsed) = self.process_frame(trimmed)? {
            emitted.push(parsed);
        }
        Ok(emitted)
    }

    pub fn assembled_text(&self) -> &str {
        &self.assembled_text
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn finish_reason(&self) -> Option<&str> {
        self.finish_reason.as_deref()
    }

    pub fn usage_tokens(&self) -> Option<u64> {
        self.usage_tokens
    }

    pub fn input_tokens(&self) -> Option<u64> {
        self.input_tokens
    }

    pub fn output_tokens(&self) -> Option<u64> {
        self.output_tokens
    }

    pub fn usage_metrics(&self, model: &str) -> AiUsageMetrics {
        let total = self
            .usage_tokens
            .or_else(|| match (self.input_tokens, self.output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                (_, Some(o)) => Some(o),
                (Some(i), None) => Some(i),
                _ => None,
            });
        AiUsageMetrics {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            total_tokens: total,
            estimated_cost_usd: estimate_cost_usd(model, self.input_tokens, self.output_tokens),
        }
    }

    fn process_frame(&mut self, frame: &str) -> DcResult<Option<AiStreamChunk>> {
        let mut data_lines = Vec::new();
        let mut raw_json_lines = Vec::new();

        for line in frame.lines() {
            let trimmed_line = line.trim();
            if trimmed_line.is_empty() || trimmed_line.starts_with(':') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
            } else if line.starts_with("event:")
                || line.starts_with("id:")
                || line.starts_with("retry:")
            {
                continue;
            } else if trimmed_line.starts_with('{') {
                raw_json_lines.push(trimmed_line);
            }
        }

        let payload = if !data_lines.is_empty() {
            data_lines.join("\n")
        } else if !raw_json_lines.is_empty() {
            raw_json_lines.join("\n")
        } else {
            return Ok(None);
        };

        let Some(chunk) = self.provider.parse_sse_data(&payload)? else {
            return Ok(None);
        };

        if !chunk.delta_text.is_empty() {
            self.assembled_text.push_str(&chunk.delta_text);
        }
        if chunk.done {
            self.done = true;
        }
        if let Some(reason) = &chunk.finish_reason {
            self.finish_reason = Some(reason.clone());
        }
        if let Some(tokens) = chunk.input_tokens {
            self.input_tokens = Some(tokens);
        }
        if let Some(tokens) = chunk.output_tokens {
            self.output_tokens = Some(tokens);
        }
        if let Some(tokens) = chunk.usage_tokens {
            self.usage_tokens = Some(tokens);
        }

        Ok(Some(chunk))
    }
}

/// Built-in provider descriptor for locally authenticated Claude Code CLI (`claude auth login`).
pub fn default_claude_code_cli_provider() -> ApiProviderConfig {
    ApiProviderConfig {
        id: "claude-code-cli".to_string(),
        kind: AiProviderKind::ClaudeCodeCli,
        label: "Claude Code (CLI / Login)".to_string(),
        model: "sonnet".to_string(),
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
            }
        })
        .collect()
}

/// Built-in default API provider configurations (zero raw API keys).
pub fn default_api_providers() -> Vec<ApiProviderConfig> {
    vec![
        default_claude_code_cli_provider(),
        ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic Claude".to_string(),
            model: "claude-sonnet-4-5".to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("ANTHROPIC_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "openai-gpt".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI ChatGPT / Codex".to_string(),
            model: "gpt-5-codex".to_string(),
            base_url: "https://api.openai.com".to_string(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "google-gemini".to_string(),
            kind: AiProviderKind::Gemini,
            label: "Google Gemini".to_string(),
            model: "gemini-2.5-pro".to_string(),
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            api_key_env_var: Some("GEMINI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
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
