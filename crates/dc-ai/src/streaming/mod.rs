//! Stateful streaming SSE/NDJSON assembler and non-streaming JSON parsers for
//! Anthropic Messages, OpenAI Responses, OpenAI Chat Completions / Ollama, and Google Gemini
//! (`crates/dc-ai`).

mod anthropic;
mod gemini;
mod non_stream;
mod openai;

pub use non_stream::{parse_non_stream_response, parse_non_stream_turn_response};

use crate::catalog::embedded_model_catalog;
use crate::models::{
    AiProviderKind, AiStreamChunk, AiToolCallStreamDelta, AiUsageMetrics, ChatContentBlock,
    HttpProviderKind, LlmToolCallRequest,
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

pub(super) fn parse_tool_arguments(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    serde_json::from_str(trimmed).unwrap_or_else(|_| json!({ "raw": raw }))
}
