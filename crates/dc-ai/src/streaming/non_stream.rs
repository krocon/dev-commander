use super::{ParsedTurnOutput, parse_tool_arguments};
use crate::catalog::embedded_model_catalog;
use crate::models::{
    AiStreamChunk, AiUsageMetrics, ChatContentBlock, HttpProviderKind, LlmToolCallRequest,
    redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};

/// Parses a complete non-streaming JSON response from an HTTP provider into a [`ParsedTurnOutput`].
pub fn parse_non_stream_turn_response(
    kind: HttpProviderKind,
    model: &str,
    val: &Value,
) -> DcResult<ParsedTurnOutput> {
    if let Some(err_msg) = val
        .get("error")
        .and_then(|e| e.get("message").or_else(|| e.as_str().map(|_| e)))
        .and_then(Value::as_str)
    {
        return Err(DcError::new(
            DcErrorCode::Internal,
            redact_secrets_in_text(err_msg),
        ));
    }

    let mut assistant_text = String::new();
    let mut thinking_text = String::new();
    let mut content_blocks = Vec::new();
    let mut tool_calls = Vec::new();
    let finish_reason;
    let input_tokens;
    let output_tokens;
    let mut cache_creation_input_tokens = None;
    let cache_read_input_tokens;
    let mut thinking_tokens = None;
    let mut total_tokens = None;

    match kind {
        HttpProviderKind::Anthropic => {
            if let Some(blocks) = val.get("content").and_then(Value::as_array) {
                for block in blocks {
                    match block.get("type").and_then(Value::as_str).unwrap_or("") {
                        "text" => {
                            if let Some(text) = block.get("text").and_then(Value::as_str) {
                                assistant_text.push_str(text);
                                content_blocks.push(ChatContentBlock::Text {
                                    text: text.to_string(),
                                });
                            }
                        }
                        "thinking" => {
                            let thinking = block
                                .get("thinking")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let signature = block
                                .get("signature")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned);
                            thinking_text.push_str(&thinking);
                            content_blocks.push(ChatContentBlock::Thinking {
                                thinking,
                                signature,
                            });
                        }
                        "redacted_thinking" => {
                            if let Some(data) = block.get("data").and_then(Value::as_str) {
                                content_blocks.push(ChatContentBlock::RedactedThinking {
                                    data: data.to_string(),
                                });
                            }
                        }
                        "tool_use" => {
                            let id = block
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("tool-call")
                                .to_string();
                            if let Some(name) = block.get("name").and_then(Value::as_str) {
                                let arguments =
                                    block.get("input").cloned().unwrap_or_else(|| json!({}));
                                content_blocks.push(ChatContentBlock::ToolUse {
                                    id: id.clone(),
                                    name: name.to_string(),
                                    input: arguments.clone(),
                                    thought_signature: None,
                                });
                                tool_calls.push(LlmToolCallRequest {
                                    id,
                                    name: name.to_string(),
                                    arguments,
                                    thought_signature: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            finish_reason = val
                .get("stop_reason")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let usage = val.get("usage");
            input_tokens = usage
                .and_then(|u| u.get("input_tokens"))
                .and_then(Value::as_u64);
            output_tokens = usage
                .and_then(|u| u.get("output_tokens"))
                .and_then(Value::as_u64);
            cache_creation_input_tokens = usage
                .and_then(|u| u.get("cache_creation_input_tokens"))
                .and_then(Value::as_u64);
            cache_read_input_tokens = usage
                .and_then(|u| u.get("cache_read_input_tokens"))
                .and_then(Value::as_u64);
        }
        HttpProviderKind::OpenAi if val.get("choices").is_none() => {
            // OpenAI Responses API JSON body
            if let Some(output) = val.get("output").and_then(Value::as_array) {
                for (idx, item) in output.iter().enumerate() {
                    match item.get("type").and_then(Value::as_str).unwrap_or("") {
                        "message" => {
                            if let Some(parts) = item.get("content").and_then(Value::as_array) {
                                for part in parts {
                                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                                        assistant_text.push_str(text);
                                        content_blocks.push(ChatContentBlock::Text {
                                            text: text.to_string(),
                                        });
                                    }
                                }
                            }
                        }
                        "reasoning" => {
                            let mut summary = String::new();
                            if let Some(arr) = item.get("summary").and_then(Value::as_array) {
                                for s in arr {
                                    if let Some(t) = s.get("text").and_then(Value::as_str) {
                                        if !summary.is_empty() {
                                            summary.push('\n');
                                        }
                                        summary.push_str(t);
                                    }
                                }
                            }
                            let encrypted = item
                                .get("encrypted_content")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned);
                            thinking_text.push_str(&summary);
                            if !summary.is_empty() || encrypted.is_some() {
                                content_blocks.push(ChatContentBlock::Thinking {
                                    thinking: summary,
                                    signature: encrypted,
                                });
                            }
                        }
                        "function_call" => {
                            let id = item
                                .get("call_id")
                                .or_else(|| item.get("id"))
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                                .unwrap_or_else(|| format!("call-{idx}"));
                            if let Some(name) = item.get("name").and_then(Value::as_str) {
                                let raw_args = item
                                    .get("arguments")
                                    .and_then(Value::as_str)
                                    .unwrap_or("{}");
                                let arguments = parse_tool_arguments(raw_args);
                                content_blocks.push(ChatContentBlock::ToolUse {
                                    id: id.clone(),
                                    name: name.to_string(),
                                    input: arguments.clone(),
                                    thought_signature: None,
                                });
                                tool_calls.push(LlmToolCallRequest {
                                    id,
                                    name: name.to_string(),
                                    arguments,
                                    thought_signature: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            if assistant_text.is_empty()
                && let Some(ot) = val.get("output_text").and_then(Value::as_str)
            {
                assistant_text.push_str(ot);
                content_blocks.push(ChatContentBlock::Text {
                    text: ot.to_string(),
                });
            }
            finish_reason = val.get("status").and_then(Value::as_str).map(|s| {
                if s == "completed" && !tool_calls.is_empty() {
                    "tool_calls".to_string()
                } else if s == "completed" {
                    "stop".to_string()
                } else {
                    s.to_string()
                }
            });
            let usage = val.get("usage");
            input_tokens = usage
                .and_then(|u| u.get("input_tokens"))
                .and_then(Value::as_u64);
            output_tokens = usage
                .and_then(|u| u.get("output_tokens"))
                .and_then(Value::as_u64);
            total_tokens = usage
                .and_then(|u| u.get("total_tokens"))
                .and_then(Value::as_u64);
            cache_read_input_tokens = usage
                .and_then(|u| u.get("input_tokens_details"))
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_u64);
            thinking_tokens = usage
                .and_then(|u| u.get("output_tokens_details"))
                .and_then(|d| d.get("reasoning_tokens"))
                .and_then(Value::as_u64);
        }
        HttpProviderKind::OpenAi | HttpProviderKind::LocalOpenAi => {
            let choice = val
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|a| a.first());
            if let Some(msg) = choice.and_then(|c| c.get("message")) {
                if let Some(think) = msg
                    .get("reasoning_content")
                    .or_else(|| msg.get("reasoning"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    thinking_text.push_str(think);
                    content_blocks.push(ChatContentBlock::Thinking {
                        thinking: think.to_string(),
                        signature: None,
                    });
                }
                if let Some(text) = msg.get("content").and_then(Value::as_str) {
                    assistant_text.push_str(text);
                    if !text.is_empty() {
                        content_blocks.push(ChatContentBlock::Text {
                            text: text.to_string(),
                        });
                    }
                }
                if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                    for (idx, tc) in calls.iter().enumerate() {
                        let id = tc
                            .get("id")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| format!("call-{idx}"));
                        if let Some(func) = tc.get("function")
                            && let Some(name) = func.get("name").and_then(Value::as_str)
                        {
                            let arguments = match func.get("arguments") {
                                Some(Value::String(raw)) => parse_tool_arguments(raw),
                                Some(other) => other.clone(),
                                None => json!({}),
                            };
                            content_blocks.push(ChatContentBlock::ToolUse {
                                id: id.clone(),
                                name: name.to_string(),
                                input: arguments.clone(),
                                thought_signature: None,
                            });
                            tool_calls.push(LlmToolCallRequest {
                                id,
                                name: name.to_string(),
                                arguments,
                                thought_signature: None,
                            });
                        }
                    }
                }
            } else if let Some(msg) = val.get("message") {
                if let Some(think) = msg.get("thinking").and_then(Value::as_str) {
                    thinking_text.push_str(think);
                }
                if let Some(text) = msg.get("content").and_then(Value::as_str) {
                    assistant_text.push_str(text);
                }
                if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                    for (idx, tc) in calls.iter().enumerate() {
                        if let Some(func) = tc.get("function")
                            && let Some(name) = func.get("name").and_then(Value::as_str)
                        {
                            let id = format!("ollama-call-{idx}");
                            let arguments = match func.get("arguments") {
                                Some(Value::String(raw)) => parse_tool_arguments(raw),
                                Some(other) => other.clone(),
                                None => json!({}),
                            };
                            tool_calls.push(LlmToolCallRequest {
                                id,
                                name: name.to_string(),
                                arguments,
                                thought_signature: None,
                            });
                        }
                    }
                }
            }
            finish_reason = choice
                .and_then(|c| c.get("finish_reason"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| {
                    val.get("done_reason")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                });
            let usage = val.get("usage");
            input_tokens = usage
                .and_then(|u| u.get("prompt_tokens"))
                .and_then(Value::as_u64)
                .or_else(|| val.get("prompt_eval_count").and_then(Value::as_u64));
            output_tokens = usage
                .and_then(|u| u.get("completion_tokens"))
                .and_then(Value::as_u64)
                .or_else(|| val.get("eval_count").and_then(Value::as_u64));
            total_tokens = usage
                .and_then(|u| u.get("total_tokens"))
                .and_then(Value::as_u64);
            cache_read_input_tokens = usage
                .and_then(|u| u.get("prompt_tokens_details"))
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_u64);
            thinking_tokens = usage
                .and_then(|u| u.get("completion_tokens_details"))
                .and_then(|d| d.get("reasoning_tokens"))
                .and_then(Value::as_u64);
        }
        HttpProviderKind::Gemini => {
            let candidate = val
                .get("candidates")
                .and_then(Value::as_array)
                .and_then(|a| a.first());
            if let Some(parts) = candidate
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(Value::as_array)
            {
                for (idx, part) in parts.iter().enumerate() {
                    let is_thought = part
                        .get("thought")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let thought_sig = part
                        .get("thoughtSignature")
                        .or_else(|| part.get("thought_signature"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        if is_thought {
                            thinking_text.push_str(text);
                            content_blocks.push(ChatContentBlock::Thinking {
                                thinking: text.to_string(),
                                signature: thought_sig.clone(),
                            });
                        } else {
                            assistant_text.push_str(text);
                            content_blocks.push(ChatContentBlock::Text {
                                text: text.to_string(),
                            });
                        }
                    }
                    if let Some(fc) = part.get("functionCall")
                        && let Some(name) = fc.get("name").and_then(Value::as_str)
                    {
                        let id = fc
                            .get("id")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| format!("gemini-call-{idx}"));
                        let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                        content_blocks.push(ChatContentBlock::ToolUse {
                            id: id.clone(),
                            name: name.to_string(),
                            input: arguments.clone(),
                            thought_signature: thought_sig.clone(),
                        });
                        tool_calls.push(LlmToolCallRequest {
                            id,
                            name: name.to_string(),
                            arguments,
                            thought_signature: thought_sig,
                        });
                    }
                }
            }
            finish_reason = candidate
                .and_then(|c| c.get("finishReason"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let meta = val.get("usageMetadata");
            input_tokens = meta
                .and_then(|m| m.get("promptTokenCount"))
                .and_then(Value::as_u64);
            output_tokens = meta
                .and_then(|m| m.get("candidatesTokenCount"))
                .and_then(Value::as_u64);
            thinking_tokens = meta
                .and_then(|m| m.get("thoughtsTokenCount"))
                .and_then(Value::as_u64);
            cache_read_input_tokens = meta
                .and_then(|m| m.get("cachedContentTokenCount"))
                .and_then(Value::as_u64);
            total_tokens = meta
                .and_then(|m| m.get("totalTokenCount"))
                .and_then(Value::as_u64);
        }
    }

    let mut usage = AiUsageMetrics {
        input_tokens,
        output_tokens,
        total_tokens,
        cache_creation_input_tokens,
        cache_read_input_tokens,
        thinking_tokens,
        estimated_cost_usd: None,
        cost_known: false,
    };
    let catalog = embedded_model_catalog();
    usage.total_tokens = catalog.resolve_total_tokens(Some(kind.as_provider_kind()), model, &usage);
    let cost = catalog.estimate_cost_for_usage(Some(kind.as_provider_kind()), model, &usage);
    usage.cost_known = cost.is_some();
    usage.estimated_cost_usd = cost;

    Ok(ParsedTurnOutput {
        assistant_text,
        thinking_text,
        content_blocks,
        tool_calls,
        finish_reason,
        usage,
    })
}

/// Parses a complete non-streaming JSON response from any supported HTTP provider into a final [`AiStreamChunk`].
pub fn parse_non_stream_response(kind: HttpProviderKind, val: &Value) -> DcResult<AiStreamChunk> {
    let parsed = parse_non_stream_turn_response(kind, "", val)?;
    Ok(AiStreamChunk {
        delta_text: parsed.assistant_text,
        delta_thinking: (!parsed.thinking_text.is_empty()).then_some(parsed.thinking_text),
        done: true,
        finish_reason: parsed.finish_reason.or_else(|| {
            Some(
                match kind {
                    HttpProviderKind::Gemini => "STOP",
                    _ => "stop",
                }
                .to_string(),
            )
        }),
        usage_tokens: parsed.usage.total_tokens,
        input_tokens: parsed.usage.input_tokens,
        output_tokens: parsed.usage.output_tokens,
        cache_creation_input_tokens: parsed.usage.cache_creation_input_tokens,
        cache_read_input_tokens: parsed.usage.cache_read_input_tokens,
        thinking_tokens: parsed.usage.thinking_tokens,
        estimated_cost_usd: parsed.usage.estimated_cost_usd,
        cost_known: Some(parsed.usage.cost_known),
        ..AiStreamChunk::default()
    })
}
