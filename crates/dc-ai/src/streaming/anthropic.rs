use super::{PendingAnthropicBlock, SseStreamAssembler, parse_tool_arguments};
use crate::models::{
    AiStreamChunk, AiToolCallStreamDelta, ChatContentBlock, redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;

impl SseStreamAssembler {
    pub(super) fn process_anthropic_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "message_start" => {
                let usage = val.get("message").and_then(|m| m.get("usage"));
                let input_tokens = usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64);
                let cache_create = usage
                    .and_then(|u| u.get("cache_creation_input_tokens"))
                    .and_then(Value::as_u64);
                let cache_read = usage
                    .and_then(|u| u.get("cache_read_input_tokens"))
                    .and_then(Value::as_u64);
                if input_tokens.is_some() {
                    self.input_tokens = input_tokens;
                }
                if cache_create.is_some() {
                    self.cache_creation_input_tokens = cache_create;
                }
                if cache_read.is_some() {
                    self.cache_read_input_tokens = cache_read;
                }
                if input_tokens.is_none() && cache_create.is_none() && cache_read.is_none() {
                    return Ok(Vec::new());
                }
                Ok(vec![AiStreamChunk {
                    input_tokens,
                    cache_creation_input_tokens: cache_create,
                    cache_read_input_tokens: cache_read,
                    ..AiStreamChunk::default()
                }])
            }
            "content_block_start" => {
                let index = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let Some(block) = val.get("content_block") else {
                    return Ok(Vec::new());
                };
                let btype = block.get("type").and_then(Value::as_str).unwrap_or("");
                match btype {
                    "text" => {
                        let initial = block
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !initial.is_empty() {
                            self.assembled_text.push_str(&initial);
                        }
                        self.anthropic_blocks.insert(
                            index,
                            PendingAnthropicBlock::Text {
                                text: initial.clone(),
                            },
                        );
                        if initial.is_empty() {
                            Ok(Vec::new())
                        } else {
                            Ok(vec![AiStreamChunk {
                                delta_text: initial,
                                ..AiStreamChunk::default()
                            }])
                        }
                    }
                    "thinking" => {
                        let initial = block
                            .get("thinking")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let signature = block
                            .get("signature")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !initial.is_empty() {
                            self.assembled_thinking.push_str(&initial);
                        }
                        self.anthropic_blocks.insert(
                            index,
                            PendingAnthropicBlock::Thinking {
                                thinking: initial.clone(),
                                signature: signature.clone(),
                            },
                        );
                        if initial.is_empty() && signature.is_empty() {
                            Ok(Vec::new())
                        } else {
                            Ok(vec![AiStreamChunk {
                                delta_thinking: (!initial.is_empty()).then_some(initial),
                                thinking_signature: (!signature.is_empty()).then_some(signature),
                                ..AiStreamChunk::default()
                            }])
                        }
                    }
                    "redacted_thinking" => {
                        let data = block
                            .get("data")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        self.anthropic_blocks.insert(
                            index,
                            PendingAnthropicBlock::RedactedThinking { data: data.clone() },
                        );
                        if data.is_empty() {
                            Ok(Vec::new())
                        } else {
                            Ok(vec![AiStreamChunk {
                                redacted_thinking: Some(data),
                                ..AiStreamChunk::default()
                            }])
                        }
                    }
                    "tool_use" => {
                        let id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("tool-use")
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        self.anthropic_blocks.insert(
                            index,
                            PendingAnthropicBlock::ToolUse {
                                id: id.clone(),
                                name: name.clone(),
                                partial_json: String::new(),
                            },
                        );
                        Ok(vec![AiStreamChunk {
                            tool_call_delta: Some(AiToolCallStreamDelta {
                                index,
                                id: Some(id),
                                name: Some(name),
                                arguments_delta: None,
                                completed_arguments: None,
                            }),
                            ..AiStreamChunk::default()
                        }])
                    }
                    _ => Ok(Vec::new()),
                }
            }
            "content_block_delta" => {
                let index = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let Some(delta) = val.get("delta") else {
                    return Ok(Vec::new());
                };
                let dtype = delta.get("type").and_then(Value::as_str).unwrap_or("");
                match dtype {
                    "text_delta" => {
                        let text = delta.get("text").and_then(Value::as_str).unwrap_or("");
                        if text.is_empty() {
                            return Ok(Vec::new());
                        }
                        self.assembled_text.push_str(text);
                        if let Some(PendingAnthropicBlock::Text { text: buf }) =
                            self.anthropic_blocks.get_mut(&index)
                        {
                            buf.push_str(text);
                        }
                        Ok(vec![AiStreamChunk {
                            delta_text: text.to_string(),
                            ..AiStreamChunk::default()
                        }])
                    }
                    "thinking_delta" => {
                        let thinking = delta.get("thinking").and_then(Value::as_str).unwrap_or("");
                        if thinking.is_empty() {
                            return Ok(Vec::new());
                        }
                        self.assembled_thinking.push_str(thinking);
                        if let Some(PendingAnthropicBlock::Thinking { thinking: buf, .. }) =
                            self.anthropic_blocks.get_mut(&index)
                        {
                            buf.push_str(thinking);
                        } else {
                            self.anthropic_blocks.insert(
                                index,
                                PendingAnthropicBlock::Thinking {
                                    thinking: thinking.to_string(),
                                    signature: String::new(),
                                },
                            );
                        }
                        Ok(vec![AiStreamChunk {
                            delta_thinking: Some(thinking.to_string()),
                            ..AiStreamChunk::default()
                        }])
                    }
                    "signature_delta" => {
                        let sig = delta.get("signature").and_then(Value::as_str).unwrap_or("");
                        if sig.is_empty() {
                            return Ok(Vec::new());
                        }
                        if let Some(PendingAnthropicBlock::Thinking { signature, .. }) =
                            self.anthropic_blocks.get_mut(&index)
                        {
                            signature.push_str(sig);
                        }
                        Ok(vec![AiStreamChunk {
                            thinking_signature: Some(sig.to_string()),
                            ..AiStreamChunk::default()
                        }])
                    }
                    "input_json_delta" => {
                        let partial = delta
                            .get("partial_json")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if partial.is_empty() {
                            return Ok(Vec::new());
                        }
                        let mut id_opt = None;
                        let mut name_opt = None;
                        if let Some(PendingAnthropicBlock::ToolUse {
                            id,
                            name,
                            partial_json,
                        }) = self.anthropic_blocks.get_mut(&index)
                        {
                            partial_json.push_str(partial);
                            id_opt = Some(id.clone());
                            name_opt = Some(name.clone());
                        }
                        Ok(vec![AiStreamChunk {
                            tool_call_delta: Some(AiToolCallStreamDelta {
                                index,
                                id: id_opt,
                                name: name_opt,
                                arguments_delta: Some(partial.to_string()),
                                completed_arguments: None,
                            }),
                            ..AiStreamChunk::default()
                        }])
                    }
                    _ => Ok(Vec::new()),
                }
            }
            "content_block_stop" => {
                let index = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let Some(block) = self.anthropic_blocks.remove(&index) else {
                    return Ok(Vec::new());
                };
                if let Some(delta) = self.finalize_anthropic_block(index, block) {
                    return Ok(vec![AiStreamChunk {
                        tool_call_delta: Some(delta),
                        ..AiStreamChunk::default()
                    }]);
                }
                Ok(Vec::new())
            }
            "message_delta" => {
                let stop_reason = val
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let usage = val.get("usage");
                let output_tokens = usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(Value::as_u64);
                let input_tokens = usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64);
                let cache_create = usage
                    .and_then(|u| u.get("cache_creation_input_tokens"))
                    .and_then(Value::as_u64);
                let cache_read = usage
                    .and_then(|u| u.get("cache_read_input_tokens"))
                    .and_then(Value::as_u64);

                if let Some(ref r) = stop_reason {
                    self.finish_reason = Some(r.clone());
                }
                if let Some(i) = input_tokens {
                    self.input_tokens = Some(i);
                }
                if let Some(o) = output_tokens {
                    self.output_tokens = Some(o);
                    self.usage_tokens = Some(o);
                }
                if let Some(c) = cache_create {
                    self.cache_creation_input_tokens = Some(c);
                }
                if let Some(c) = cache_read {
                    self.cache_read_input_tokens = Some(c);
                }
                Ok(vec![AiStreamChunk {
                    finish_reason: stop_reason,
                    usage_tokens: output_tokens,
                    input_tokens,
                    output_tokens,
                    cache_creation_input_tokens: cache_create,
                    cache_read_input_tokens: cache_read,
                    ..AiStreamChunk::default()
                }])
            }
            "message_stop" => {
                self.flush_pending_blocks();
                self.done = true;
                Ok(vec![AiStreamChunk {
                    done: true,
                    finish_reason: self.finish_reason.clone(),
                    ..AiStreamChunk::default()
                }])
            }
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
            _ => Ok(Vec::new()),
        }
    }

    pub(super) fn finalize_anthropic_block(
        &mut self,
        index: usize,
        block: PendingAnthropicBlock,
    ) -> Option<AiToolCallStreamDelta> {
        match block {
            PendingAnthropicBlock::Text { text } => {
                if !text.is_empty() {
                    self.content_blocks.push(ChatContentBlock::Text { text });
                }
                None
            }
            PendingAnthropicBlock::Thinking {
                thinking,
                signature,
            } => {
                self.content_blocks.push(ChatContentBlock::Thinking {
                    thinking,
                    signature: (!signature.is_empty()).then_some(signature),
                });
                None
            }
            PendingAnthropicBlock::RedactedThinking { data } => {
                if !data.is_empty() {
                    self.content_blocks
                        .push(ChatContentBlock::RedactedThinking { data });
                }
                None
            }
            PendingAnthropicBlock::ToolUse {
                id,
                name,
                partial_json,
            } => {
                let parsed = parse_tool_arguments(&partial_json);
                self.record_tool_call(id.clone(), name.clone(), parsed.clone(), None);
                Some(AiToolCallStreamDelta {
                    index,
                    id: Some(id),
                    name: Some(name),
                    arguments_delta: None,
                    completed_arguments: Some(parsed),
                })
            }
        }
    }
}
