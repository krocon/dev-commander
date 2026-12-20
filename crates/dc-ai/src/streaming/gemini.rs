use super::SseStreamAssembler;
use crate::models::{
    AiStreamChunk, AiToolCallStreamDelta, ChatContentBlock, redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};

impl SseStreamAssembler {
    pub(super) fn process_gemini_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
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
        let mut delta_thinking = String::new();
        let mut latest_thought_sig: Option<String> = None;
        let mut emitted = Vec::new();

        if let Some(parts) = candidate
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                let is_thought = part
                    .get("thought")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let thought_sig = part
                    .get("thoughtSignature")
                    .or_else(|| part.get("thought_signature"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);

                if let Some(ref sig) = thought_sig {
                    latest_thought_sig = Some(sig.clone());
                }

                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    if is_thought {
                        delta_thinking.push_str(text);
                        self.assembled_thinking.push_str(text);
                        self.content_blocks.push(ChatContentBlock::Thinking {
                            thinking: text.to_string(),
                            signature: thought_sig.clone(),
                        });
                    } else {
                        delta_text.push_str(text);
                        self.assembled_text.push_str(text);
                        self.content_blocks.push(ChatContentBlock::Text {
                            text: text.to_string(),
                        });
                    }
                }

                if let Some(fc) = part.get("functionCall")
                    && let Some(name) = fc.get("name").and_then(Value::as_str)
                {
                    let idx = self.tool_calls.len();
                    let id = fc
                        .get("id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("gemini-call-{idx}"));
                    let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                    self.record_tool_call(
                        id.clone(),
                        name.to_string(),
                        arguments.clone(),
                        thought_sig,
                    );
                    emitted.push(AiStreamChunk {
                        tool_call_delta: Some(AiToolCallStreamDelta {
                            index: idx,
                            id: Some(id),
                            name: Some(name.to_string()),
                            arguments_delta: None,
                            completed_arguments: Some(arguments),
                        }),
                        ..AiStreamChunk::default()
                    });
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
        let thinking_tokens = usage_meta
            .and_then(|u| u.get("thoughtsTokenCount"))
            .and_then(Value::as_u64);
        let cache_read = usage_meta
            .and_then(|u| u.get("cachedContentTokenCount"))
            .and_then(Value::as_u64);
        let usage_tokens = usage_meta
            .and_then(|u| u.get("totalTokenCount"))
            .and_then(Value::as_u64);

        let done = finish_reason.is_some();
        if done {
            self.done = true;
        }
        if let Some(ref r) = finish_reason {
            self.finish_reason = Some(r.clone());
        }
        if input_tokens.is_some() {
            self.input_tokens = input_tokens;
        }
        if output_tokens.is_some() {
            self.output_tokens = output_tokens;
        }
        if thinking_tokens.is_some() {
            self.thinking_tokens = thinking_tokens;
        }
        if cache_read.is_some() {
            self.cache_read_input_tokens = cache_read;
        }
        if usage_tokens.is_some() {
            self.usage_tokens = usage_tokens;
        }

        if !delta_text.is_empty()
            || !delta_thinking.is_empty()
            || latest_thought_sig.is_some()
            || done
            || usage_tokens.is_some()
        {
            emitted.push(AiStreamChunk {
                delta_text,
                delta_thinking: (!delta_thinking.is_empty()).then_some(delta_thinking),
                thinking_signature: latest_thought_sig,
                done,
                finish_reason,
                usage_tokens,
                input_tokens,
                output_tokens,
                cache_read_input_tokens: cache_read,
                thinking_tokens,
                ..AiStreamChunk::default()
            });
        }

        Ok(emitted)
    }
}
