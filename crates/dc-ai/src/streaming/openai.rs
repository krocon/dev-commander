use super::{PendingReasoning, PendingToolCall, SseStreamAssembler, parse_tool_arguments};
use crate::models::{
    AiStreamChunk, AiToolCallStreamDelta, ChatContentBlock, redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};

impl SseStreamAssembler {
    pub(super) fn process_openai_responses_event(
        &mut self,
        val: &Value,
    ) -> DcResult<Vec<AiStreamChunk>> {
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

        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "response.output_item.added" => {
                let output_index = val
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(self.openai_pending_tools.len() as u64)
                    as usize;
                let Some(item) = val.get("item") else {
                    return Ok(Vec::new());
                };
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !item_id.is_empty() {
                    self.openai_item_id_to_index
                        .insert(item_id.clone(), output_index);
                }

                match item_type {
                    "function_call" => {
                        let call_id = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| format!("call-{output_index}"));
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let initial_args = item
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        self.openai_pending_tools.insert(
                            output_index,
                            PendingToolCall {
                                id: call_id.clone(),
                                name: name.clone(),
                                partial_args: initial_args.clone(),
                            },
                        );
                        Ok(vec![AiStreamChunk {
                            tool_call_delta: Some(AiToolCallStreamDelta {
                                index: output_index,
                                id: Some(call_id),
                                name: Some(name),
                                arguments_delta: (!initial_args.is_empty()).then_some(initial_args),
                                completed_arguments: None,
                            }),
                            ..AiStreamChunk::default()
                        }])
                    }
                    "reasoning" => {
                        let encrypted = item
                            .get("encrypted_content")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        self.openai_pending_reasoning.insert(
                            output_index,
                            PendingReasoning {
                                summary: String::new(),
                                encrypted_content: encrypted,
                            },
                        );
                        Ok(Vec::new())
                    }
                    _ => Ok(Vec::new()),
                }
            }
            "response.output_text.delta" => {
                let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
                if delta.is_empty() {
                    return Ok(Vec::new());
                }
                self.assembled_text.push_str(delta);
                Ok(vec![AiStreamChunk {
                    delta_text: delta.to_string(),
                    ..AiStreamChunk::default()
                }])
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
                if delta.is_empty() {
                    return Ok(Vec::new());
                }
                let idx = self.resolve_openai_output_index(val);
                self.assembled_thinking.push_str(delta);
                self.openai_pending_reasoning
                    .entry(idx)
                    .or_default()
                    .summary
                    .push_str(delta);
                Ok(vec![AiStreamChunk {
                    delta_thinking: Some(delta.to_string()),
                    ..AiStreamChunk::default()
                }])
            }
            "response.function_call_arguments.delta" => {
                let delta = val.get("delta").and_then(Value::as_str).unwrap_or("");
                if delta.is_empty() {
                    return Ok(Vec::new());
                }
                let idx = self.resolve_openai_output_index(val);
                let entry =
                    self.openai_pending_tools
                        .entry(idx)
                        .or_insert_with(|| PendingToolCall {
                            id: val
                                .get("call_id")
                                .or_else(|| val.get("item_id"))
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                                .unwrap_or_else(|| format!("call-{idx}")),
                            name: String::new(),
                            partial_args: String::new(),
                        });
                entry.partial_args.push_str(delta);
                Ok(vec![AiStreamChunk {
                    tool_call_delta: Some(AiToolCallStreamDelta {
                        index: idx,
                        id: Some(entry.id.clone()),
                        name: (!entry.name.is_empty()).then(|| entry.name.clone()),
                        arguments_delta: Some(delta.to_string()),
                        completed_arguments: None,
                    }),
                    ..AiStreamChunk::default()
                }])
            }
            "response.function_call_arguments.done" => {
                let idx = self.resolve_openai_output_index(val);
                let final_args = val
                    .get("arguments")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if let Some(entry) = self.openai_pending_tools.get_mut(&idx)
                    && let Some(args) = final_args
                {
                    entry.partial_args = args;
                }
                Ok(Vec::new())
            }
            "response.output_item.done" => {
                let idx = self.resolve_openai_output_index(val);
                let Some(item) = val.get("item") else {
                    return Ok(Vec::new());
                };
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                match item_type {
                    "function_call" => {
                        let pending = self.openai_pending_tools.remove(&idx);
                        let call_id = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .or_else(|| pending.as_ref().map(|p| p.id.clone()))
                            .unwrap_or_else(|| format!("call-{idx}"));
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .or_else(|| pending.as_ref().map(|p| p.name.clone()))
                            .unwrap_or_default();
                        let raw_args = item
                            .get("arguments")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                            .or_else(|| pending.map(|p| p.partial_args))
                            .unwrap_or_default();
                        let parsed = parse_tool_arguments(&raw_args);
                        if !name.is_empty() {
                            self.record_tool_call(
                                call_id.clone(),
                                name.clone(),
                                parsed.clone(),
                                None,
                            );
                            return Ok(vec![AiStreamChunk {
                                tool_call_delta: Some(AiToolCallStreamDelta {
                                    index: idx,
                                    id: Some(call_id),
                                    name: Some(name),
                                    arguments_delta: None,
                                    completed_arguments: Some(parsed),
                                }),
                                ..AiStreamChunk::default()
                            }]);
                        }
                        Ok(Vec::new())
                    }
                    "reasoning" => {
                        let pending = self
                            .openai_pending_reasoning
                            .remove(&idx)
                            .unwrap_or_default();
                        let mut summary = pending.summary;
                        if summary.is_empty()
                            && let Some(arr) = item.get("summary").and_then(Value::as_array)
                        {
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
                            .map(ToOwned::to_owned)
                            .or(pending.encrypted_content);
                        if !summary.is_empty() || encrypted.is_some() {
                            self.content_blocks.push(ChatContentBlock::Thinking {
                                thinking: summary,
                                signature: encrypted,
                            });
                        }
                        Ok(Vec::new())
                    }
                    "message" => {
                        let mut block_text = String::new();
                        if let Some(parts) = item.get("content").and_then(Value::as_array) {
                            for part in parts {
                                if let Some(t) = part.get("text").and_then(Value::as_str) {
                                    block_text.push_str(t);
                                }
                            }
                        }
                        if !block_text.is_empty() {
                            if self.assembled_text.is_empty() {
                                self.assembled_text.push_str(&block_text);
                            }
                            self.content_blocks
                                .push(ChatContentBlock::Text { text: block_text });
                        }
                        Ok(Vec::new())
                    }
                    _ => Ok(Vec::new()),
                }
            }
            "response.completed" | "response.incomplete" => {
                self.flush_pending_blocks();
                let resp = val.get("response").unwrap_or(val);
                if let Some(output) = resp.get("output").and_then(Value::as_array) {
                    for (idx, item) in output.iter().enumerate() {
                        if item.get("type").and_then(Value::as_str) == Some("function_call") {
                            let call_id = item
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
                                let parsed = parse_tool_arguments(raw_args);
                                self.record_tool_call(call_id, name.to_string(), parsed, None);
                            }
                        }
                    }
                }
                let usage = resp.get("usage");
                let input_tokens = usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64);
                let output_tokens = usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(Value::as_u64);
                let total_tokens = usage
                    .and_then(|u| u.get("total_tokens"))
                    .and_then(Value::as_u64);
                let cached_tokens = usage
                    .and_then(|u| u.get("input_tokens_details"))
                    .and_then(|d| d.get("cached_tokens"))
                    .and_then(Value::as_u64);
                let reasoning_tokens = usage
                    .and_then(|u| u.get("output_tokens_details"))
                    .and_then(|d| d.get("reasoning_tokens"))
                    .and_then(Value::as_u64);

                if input_tokens.is_some() {
                    self.input_tokens = input_tokens;
                }
                if output_tokens.is_some() {
                    self.output_tokens = output_tokens;
                }
                if total_tokens.is_some() {
                    self.usage_tokens = total_tokens;
                }
                if cached_tokens.is_some() {
                    self.cache_read_input_tokens = cached_tokens;
                }
                if reasoning_tokens.is_some() {
                    self.thinking_tokens = reasoning_tokens;
                }

                let status = resp
                    .get("status")
                    .and_then(Value::as_str)
                    .map(|s| {
                        if s == "completed" && !self.tool_calls.is_empty() {
                            "tool_calls".to_string()
                        } else if s == "completed" {
                            "stop".to_string()
                        } else {
                            s.to_string()
                        }
                    })
                    .or_else(|| Some("stop".to_string()));
                self.finish_reason = status.clone();
                self.done = true;

                Ok(vec![AiStreamChunk {
                    done: true,
                    finish_reason: status,
                    usage_tokens: total_tokens,
                    input_tokens,
                    output_tokens,
                    cache_read_input_tokens: cached_tokens,
                    thinking_tokens: reasoning_tokens,
                    ..AiStreamChunk::default()
                }])
            }
            "response.failed" => {
                let msg = val
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI response failed");
                Err(DcError::new(
                    DcErrorCode::Internal,
                    redact_secrets_in_text(msg),
                ))
            }
            _ => Ok(Vec::new()),
        }
    }

    fn resolve_openai_output_index(&self, val: &Value) -> usize {
        if let Some(idx) = val.get("output_index").and_then(Value::as_u64) {
            return idx as usize;
        }
        if let Some(item_id) = val.get("item_id").and_then(Value::as_str)
            && let Some(&idx) = self.openai_item_id_to_index.get(item_id)
        {
            return idx;
        }
        0
    }

    pub(super) fn process_openai_chat_completions_event(
        &mut self,
        val: &Value,
    ) -> DcResult<Vec<AiStreamChunk>> {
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

        let delta = choice.and_then(|c| c.get("delta"));
        let message = choice.and_then(|c| c.get("message"));

        let delta_text = delta
            .and_then(|d| d.get("content"))
            .and_then(Value::as_str)
            .or_else(|| {
                message
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("")
            .to_string();

        let delta_thinking = delta
            .and_then(|d| {
                d.get("reasoning_content")
                    .or_else(|| d.get("reasoning"))
                    .and_then(Value::as_str)
            })
            .or_else(|| {
                message.and_then(|m| {
                    m.get("reasoning_content")
                        .or_else(|| m.get("reasoning"))
                        .and_then(Value::as_str)
                })
            })
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        if !delta_text.is_empty() {
            self.assembled_text.push_str(&delta_text);
        }
        if let Some(ref think) = delta_thinking {
            self.assembled_thinking.push_str(think);
        }

        let mut emitted = Vec::new();
        if let Some(tcs) = delta
            .and_then(|d| d.get("tool_calls"))
            .or_else(|| message.and_then(|m| m.get("tool_calls")))
            .and_then(Value::as_array)
        {
            for (fallback_idx, tc) in tcs.iter().enumerate() {
                let idx = tc
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .unwrap_or(fallback_idx);
                let id_part = tc.get("id").and_then(Value::as_str).map(ToOwned::to_owned);
                let func = tc.get("function");
                let name_part = func
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let args_part = func
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);

                let entry =
                    self.openai_pending_tools
                        .entry(idx)
                        .or_insert_with(|| PendingToolCall {
                            id: format!("call-{idx}"),
                            name: String::new(),
                            partial_args: String::new(),
                        });
                if let Some(id) = id_part
                    && !id.is_empty()
                {
                    entry.id = id;
                }
                if let Some(name) = name_part
                    && !name.is_empty()
                {
                    entry.name.push_str(&name);
                }
                if let Some(ref args) = args_part {
                    entry.partial_args.push_str(args);
                }

                emitted.push(AiStreamChunk {
                    tool_call_delta: Some(AiToolCallStreamDelta {
                        index: idx,
                        id: Some(entry.id.clone()),
                        name: (!entry.name.is_empty()).then(|| entry.name.clone()),
                        arguments_delta: args_part,
                        completed_arguments: None,
                    }),
                    ..AiStreamChunk::default()
                });
            }
        }

        let finish_reason = choice
            .and_then(|c| c.get("finish_reason"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        if let Some(ref reason) = finish_reason {
            self.finish_reason = Some(reason.clone());
            if reason == "tool_calls" || reason == "stop" {
                let finalized = self.flush_openai_pending_tools();
                for d in finalized {
                    emitted.push(AiStreamChunk {
                        tool_call_delta: Some(d),
                        ..AiStreamChunk::default()
                    });
                }
            }
        }

        let usage = val.get("usage");
        let input_tokens = usage
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(Value::as_u64);
        let output_tokens = usage
            .and_then(|u| u.get("completion_tokens"))
            .and_then(Value::as_u64);
        let cache_read = usage
            .and_then(|u| u.get("prompt_tokens_details"))
            .and_then(|d| d.get("cached_tokens"))
            .and_then(Value::as_u64);
        let reasoning_tokens = usage
            .and_then(|u| u.get("completion_tokens_details"))
            .and_then(|d| d.get("reasoning_tokens"))
            .and_then(Value::as_u64);
        let usage_tokens = usage
            .and_then(|u| u.get("total_tokens"))
            .and_then(Value::as_u64)
            .or_else(|| match (input_tokens, output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                _ => None,
            });

        if input_tokens.is_some() {
            self.input_tokens = input_tokens;
        }
        if output_tokens.is_some() {
            self.output_tokens = output_tokens;
        }
        if usage_tokens.is_some() {
            self.usage_tokens = usage_tokens;
        }
        if cache_read.is_some() {
            self.cache_read_input_tokens = cache_read;
        }
        if reasoning_tokens.is_some() {
            self.thinking_tokens = reasoning_tokens;
        }

        if !delta_text.is_empty()
            || delta_thinking.is_some()
            || finish_reason.is_some()
            || usage_tokens.is_some()
        {
            emitted.push(AiStreamChunk {
                delta_text,
                delta_thinking,
                finish_reason,
                usage_tokens,
                input_tokens,
                output_tokens,
                cache_read_input_tokens: cache_read,
                thinking_tokens: reasoning_tokens,
                ..AiStreamChunk::default()
            });
        }

        Ok(emitted)
    }

    pub(super) fn process_ollama_native_event(
        &mut self,
        val: &Value,
    ) -> DcResult<Vec<AiStreamChunk>> {
        if let Some(err_msg) = val.get("error").and_then(Value::as_str) {
            return Err(DcError::new(
                DcErrorCode::Internal,
                redact_secrets_in_text(err_msg),
            ));
        }

        let message = val.get("message");
        let delta_text = message
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let delta_thinking = message
            .and_then(|m| m.get("thinking"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        if !delta_text.is_empty() {
            self.assembled_text.push_str(&delta_text);
        }
        if let Some(ref think) = delta_thinking {
            self.assembled_thinking.push_str(think);
        }

        let mut emitted = Vec::new();
        if let Some(tcs) = message
            .and_then(|m| m.get("tool_calls"))
            .and_then(Value::as_array)
        {
            for (idx, tc) in tcs.iter().enumerate() {
                if let Some(func) = tc.get("function")
                    && let Some(name) = func.get("name").and_then(Value::as_str)
                {
                    let id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("ollama-call-{idx}"));
                    let arguments = match func.get("arguments") {
                        Some(Value::String(raw)) => parse_tool_arguments(raw),
                        Some(other) => other.clone(),
                        None => json!({}),
                    };
                    self.record_tool_call(id.clone(), name.to_string(), arguments.clone(), None);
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

        let done = val.get("done").and_then(Value::as_bool).unwrap_or(false);
        let finish_reason = val
            .get("done_reason")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| done.then(|| "stop".to_string()));
        let input_tokens = val.get("prompt_eval_count").and_then(Value::as_u64);
        let output_tokens = val.get("eval_count").and_then(Value::as_u64);
        let usage_tokens = match (input_tokens, output_tokens) {
            (Some(i), Some(o)) => Some(i.saturating_add(o)),
            (None, Some(o)) => Some(o),
            (Some(i), None) => Some(i),
            (None, None) => None,
        };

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
        if usage_tokens.is_some() {
            self.usage_tokens = usage_tokens;
        }

        if !delta_text.is_empty() || delta_thinking.is_some() || done || usage_tokens.is_some() {
            emitted.push(AiStreamChunk {
                delta_text,
                delta_thinking,
                done,
                finish_reason,
                usage_tokens,
                input_tokens,
                output_tokens,
                ..AiStreamChunk::default()
            });
        }
        Ok(emitted)
    }
}
