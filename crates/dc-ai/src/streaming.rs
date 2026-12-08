//! Stateful streaming SSE/NDJSON assembler and non-streaming JSON parsers for
//! Anthropic Messages, OpenAI Responses, OpenAI Chat Completions / Ollama, and Google Gemini
//! (`crates/dc-ai`).

use crate::catalog::embedded_model_catalog;
use crate::models::{
    AiProviderKind, AiStreamChunk, AiToolCallStreamDelta, AiUsageMetrics, ChatContentBlock,
    HttpProviderKind, LlmToolCallRequest, redact_secrets_in_text,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

/// Parsed output of a non-streaming or completed streaming provider turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedTurnOutput {
    pub assistant_text: String,
    pub thinking_text: String,
    pub content_blocks: Vec<ChatContentBlock>,
    pub tool_calls: Vec<LlmToolCallRequest>,
    pub finish_reason: Option<String>,
    pub usage: AiUsageMetrics,
}

#[derive(Debug, Clone)]
enum PendingAnthropicBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        signature: String,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        partial_json: String,
    },
}

#[derive(Debug, Clone)]
struct PendingToolCall {
    id: String,
    name: String,
    partial_args: String,
}

#[derive(Debug, Clone, Default)]
struct PendingReasoning {
    summary: String,
    encrypted_content: Option<String>,
}

/// Incremental SSE / NDJSON stream assembler shared across all HTTP AI providers.
///
/// Handles:
/// - Multi-byte UTF-8 characters split across arbitrary TCP chunk boundaries
/// - Anthropic Messages (`text_delta`, `thinking_delta`, `signature_delta`, `redacted_thinking`, `input_json_delta`, cache usage)
/// - OpenAI Responses API (`response.output_text.delta`, `response.reasoning_summary_text.delta`, `response.function_call_arguments.delta`, `response.completed`)
/// - OpenAI Chat Completions & Local Ollama (`delta.content`, `delta.reasoning_content`, `delta.tool_calls`, native Ollama `message.thinking`/`message.tool_calls`)
/// - Google Gemini (`thought: true`, `thoughtSignature`, `functionCall`, `cachedContentTokenCount`, `thoughtsTokenCount`)
pub struct SseStreamAssembler {
    kind: HttpProviderKind,
    utf8_pending: Vec<u8>,
    buffer: String,
    assembled_text: String,
    assembled_thinking: String,
    content_blocks: Vec<ChatContentBlock>,
    tool_calls: Vec<LlmToolCallRequest>,
    finalized_tool_ids: HashSet<String>,
    anthropic_blocks: BTreeMap<usize, PendingAnthropicBlock>,
    openai_pending_tools: BTreeMap<usize, PendingToolCall>,
    openai_item_id_to_index: BTreeMap<String, usize>,
    openai_pending_reasoning: BTreeMap<usize, PendingReasoning>,
    done: bool,
    finish_reason: Option<String>,
    usage_tokens: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    thinking_tokens: Option<u64>,
}

impl SseStreamAssembler {
    pub fn new(kind: HttpProviderKind) -> Self {
        Self {
            kind,
            utf8_pending: Vec::new(),
            buffer: String::new(),
            assembled_text: String::new(),
            assembled_thinking: String::new(),
            content_blocks: Vec::new(),
            tool_calls: Vec::new(),
            finalized_tool_ids: HashSet::new(),
            anthropic_blocks: BTreeMap::new(),
            openai_pending_tools: BTreeMap::new(),
            openai_item_id_to_index: BTreeMap::new(),
            openai_pending_reasoning: BTreeMap::new(),
            done: false,
            finish_reason: None,
            usage_tokens: None,
            input_tokens: None,
            output_tokens: None,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: None,
            thinking_tokens: None,
        }
    }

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
                        if let Ok(prefix) = std::str::from_utf8(&self.utf8_pending[..valid_up_to]) {
                            decoded.push_str(prefix);
                        }
                        self.utf8_pending.drain(..valid_up_to);
                    }
                    match err.error_len() {
                        Some(invalid_len) => {
                            decoded.push('\u{FFFD}');
                            let drop_len = invalid_len.min(self.utf8_pending.len());
                            self.utf8_pending.drain(..drop_len);
                        }
                        None => break,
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
            emitted.extend(self.process_frame(&frame)?);
        }
        Ok(emitted)
    }

    /// Flushes any trailing buffered UTF-8 bytes, partial SSE/NDJSON frames, and open tool calls.
    pub fn finish(&mut self) -> DcResult<Vec<AiStreamChunk>> {
        let mut emitted = Vec::new();
        if !self.utf8_pending.is_empty() {
            let trailing_bytes = std::mem::take(&mut self.utf8_pending);
            let lossy = String::from_utf8_lossy(&trailing_bytes).into_owned();
            emitted.extend(self.push_str(&lossy)?);
        }
        let remaining = std::mem::take(&mut self.buffer);
        let trimmed = remaining.trim();
        if !trimmed.is_empty() {
            emitted.extend(self.process_frame(trimmed)?);
        }
        self.flush_pending_blocks();
        Ok(emitted)
    }

    pub fn assembled_text(&self) -> &str {
        &self.assembled_text
    }

    pub fn assembled_thinking(&self) -> &str {
        &self.assembled_thinking
    }

    pub fn content_blocks(&self) -> &[ChatContentBlock] {
        &self.content_blocks
    }

    pub fn tool_calls(&self) -> &[LlmToolCallRequest] {
        &self.tool_calls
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

    pub fn cache_creation_input_tokens(&self) -> Option<u64> {
        self.cache_creation_input_tokens
    }

    pub fn cache_read_input_tokens(&self) -> Option<u64> {
        self.cache_read_input_tokens
    }

    pub fn thinking_tokens(&self) -> Option<u64> {
        self.thinking_tokens
    }

    pub fn usage_metrics(&self, model: &str) -> AiUsageMetrics {
        // Anthropic SSE `message_delta` only reports `output_tokens` (stored in `self.usage_tokens`
        // for backwards-compatible `assembler.usage_tokens()` callers), never an explicit total.
        // Passing `None` lets `resolve_total_tokens` compute `input + output + cache_create + cache_read`.
        let explicit_total = match self.kind {
            HttpProviderKind::Anthropic => None,
            _ => self.usage_tokens,
        };
        let mut metrics = AiUsageMetrics {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            total_tokens: explicit_total,
            cache_creation_input_tokens: self.cache_creation_input_tokens,
            cache_read_input_tokens: self.cache_read_input_tokens,
            thinking_tokens: self.thinking_tokens,
            estimated_cost_usd: None,
            cost_known: false,
        };
        let catalog = embedded_model_catalog();
        metrics.total_tokens =
            catalog.resolve_total_tokens(Some(self.kind.as_provider_kind()), model, &metrics);
        let cost =
            catalog.estimate_cost_for_usage(Some(self.kind.as_provider_kind()), model, &metrics);
        metrics.cost_known = cost.is_some();
        metrics.estimated_cost_usd = cost;
        metrics
    }

    fn process_frame(&mut self, frame: &str) -> DcResult<Vec<AiStreamChunk>> {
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

        if !data_lines.is_empty() {
            let payload = data_lines.join("\n");
            return self.process_payload(&payload);
        }

        let mut out = Vec::new();
        for json_line in raw_json_lines {
            out.extend(self.process_payload(json_line)?);
        }
        Ok(out)
    }

    fn process_payload(&mut self, payload: &str) -> DcResult<Vec<AiStreamChunk>> {
        let trimmed = payload.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if trimmed == "[DONE]" {
            self.flush_pending_blocks();
            self.done = true;
            let default_reason = match self.kind {
                HttpProviderKind::Gemini => "STOP",
                _ => "stop",
            };
            if self.finish_reason.is_none() {
                self.finish_reason = Some(default_reason.to_string());
            }
            return Ok(vec![AiStreamChunk {
                done: true,
                finish_reason: self.finish_reason.clone(),
                ..AiStreamChunk::default()
            }]);
        }

        let val: Value = serde_json::from_str(trimmed).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid {:?} SSE JSON payload: {err}", self.kind),
            )
        })?;

        match self.kind {
            HttpProviderKind::Anthropic => self.process_anthropic_event(&val),
            HttpProviderKind::OpenAi => {
                if val.get("choices").is_some() {
                    self.process_openai_chat_completions_event(&val)
                } else {
                    self.process_openai_responses_event(&val)
                }
            }
            HttpProviderKind::LocalOpenAi => {
                if val.get("choices").is_some() {
                    self.process_openai_chat_completions_event(&val)
                } else {
                    self.process_ollama_native_event(&val)
                }
            }
            HttpProviderKind::Gemini => self.process_gemini_event(&val),
        }
    }

    fn process_anthropic_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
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

    fn finalize_anthropic_block(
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

    fn process_openai_responses_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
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

    fn process_openai_chat_completions_event(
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

    fn process_ollama_native_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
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

    fn process_gemini_event(&mut self, val: &Value) -> DcResult<Vec<AiStreamChunk>> {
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

    fn flush_pending_blocks(&mut self) {
        let pending_ant = std::mem::take(&mut self.anthropic_blocks);
        for (idx, block) in pending_ant {
            let _ = self.finalize_anthropic_block(idx, block);
        }
        let _ = self.flush_openai_pending_tools();
        let pending_reasoning = std::mem::take(&mut self.openai_pending_reasoning);
        for (_, r) in pending_reasoning {
            if !r.summary.is_empty() || r.encrypted_content.is_some() {
                self.content_blocks.push(ChatContentBlock::Thinking {
                    thinking: r.summary,
                    signature: r.encrypted_content,
                });
            }
        }
        // Ensure assistant text is represented in `content_blocks` when providers only emitted text deltas.
        if !self.assembled_text.is_empty()
            && !self
                .content_blocks
                .iter()
                .any(|b| matches!(b, ChatContentBlock::Text { .. }))
        {
            self.content_blocks.push(ChatContentBlock::Text {
                text: self.assembled_text.clone(),
            });
        }
        if !self.assembled_thinking.is_empty()
            && !self
                .content_blocks
                .iter()
                .any(|b| matches!(b, ChatContentBlock::Thinking { .. }))
        {
            self.content_blocks.insert(
                0,
                ChatContentBlock::Thinking {
                    thinking: self.assembled_thinking.clone(),
                    signature: None,
                },
            );
        }
    }

    fn flush_openai_pending_tools(&mut self) -> Vec<AiToolCallStreamDelta> {
        let pending = std::mem::take(&mut self.openai_pending_tools);
        let mut deltas = Vec::new();
        for (idx, tc) in pending {
            if tc.name.is_empty() {
                continue;
            }
            let parsed = parse_tool_arguments(&tc.partial_args);
            self.record_tool_call(tc.id.clone(), tc.name.clone(), parsed.clone(), None);
            deltas.push(AiToolCallStreamDelta {
                index: idx,
                id: Some(tc.id),
                name: Some(tc.name),
                arguments_delta: None,
                completed_arguments: Some(parsed),
            });
        }
        deltas
    }

    fn record_tool_call(
        &mut self,
        id: String,
        name: String,
        arguments: Value,
        thought_signature: Option<String>,
    ) {
        if !self.finalized_tool_ids.insert(id.clone()) {
            return;
        }
        self.content_blocks.push(ChatContentBlock::ToolUse {
            id: id.clone(),
            name: name.clone(),
            input: arguments.clone(),
            thought_signature: thought_signature.clone(),
        });
        self.tool_calls.push(LlmToolCallRequest {
            id,
            name,
            arguments,
            thought_signature,
        });
    }
}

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

/// Convenience helper for parsing a single provider SSE payload string in unit tests or diagnostics.
pub fn parse_provider_sse_data(
    kind: AiProviderKind,
    data: &str,
) -> DcResult<Option<AiStreamChunk>> {
    let http_kind = HttpProviderKind::try_from(kind)?;
    let mut assembler = SseStreamAssembler::new(http_kind);
    let chunks = assembler.process_payload(data)?;
    Ok(chunks.into_iter().last())
}

fn parse_tool_arguments(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    serde_json::from_str(trimmed).unwrap_or_else(|_| json!({ "raw": raw }))
}
