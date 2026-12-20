use super::{
    ANTHROPIC_API_VERSION, AiChatRequest, AiHttpRequest, HttpAiProvider, HttpMethod,
    MIN_ANTHROPIC_THINKING_BUDGET, require_api_key, resolve_model,
};
use crate::catalog::{ModelThinkingMode, embedded_model_catalog};
use crate::models::{
    AiProviderKind, ChatContentBlock, ChatMessage, ChatRole, HttpProviderConfig, HttpProviderKind,
    ThinkingEffort,
};
use dc_core::DcResult;
use serde_json::{Value, json};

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
