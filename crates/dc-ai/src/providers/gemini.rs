use super::{
    AiChatRequest, AiHttpRequest, HttpAiProvider, HttpMethod, require_api_key, resolve_model,
};
use crate::catalog::{ModelThinkingMode, embedded_model_catalog};
use crate::models::{
    AiProviderKind, ChatContentBlock, ChatMessage, ChatRole, HttpProviderConfig, HttpProviderKind,
    ThinkingEffort,
};
use dc_core::DcResult;
use serde_json::{Value, json};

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
