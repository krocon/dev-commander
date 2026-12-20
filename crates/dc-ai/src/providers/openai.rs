use super::{
    AiChatRequest, AiHttpRequest, HttpAiProvider, HttpMethod, require_api_key, resolve_model,
};
use crate::catalog::{ModelApiMode, ModelThinkingMode, embedded_model_catalog};
use crate::models::{
    AiProviderKind, ChatContentBlock, ChatRole, HttpProviderConfig, HttpProviderKind,
    ThinkingEffort,
};
use dc_core::DcResult;
use serde_json::{Value, json};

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
