//! Live streaming HTTP LLM transport (`reqwest` + `rustls`) with type-level HTTP-only
//! provider routing, cooperative cancellation, `Retry-After` handling, `.dcaiignore`/`.aiignore`
//! enforcement, secret redaction, prompt caching & thinking metrics, and streamed tool-calling
//! (`crates/dc-ai`).

mod client;
#[cfg(test)]
mod tests;

pub use crate::models::{LlmToolCallRequest, LlmToolSpec};
pub use client::AiHttpTransport;

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{AiUsageMetrics, ChatContentBlock, ChatMessage, ContextBundle};
use crate::providers::AiChatRequest;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

pub(super) const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 120;
pub(super) const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 15;
pub(super) const DEFAULT_MAX_RETRIES: u32 = 2;
pub(super) const MAX_RETRY_AFTER_SECS: u64 = 30;
pub(super) const MAX_ERROR_BODY_BYTES: usize = 4096;

/// Cooperative cancellation handle that interrupts in-flight HTTP streaming and agent loops immediately.
#[derive(Debug, Clone, Default)]
pub struct CancellationHandle {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancellationHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self {
            flag,
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        loop {
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
            if self.is_cancelled() {
                return;
            }
        }
    }
}

/// Transport configuration for outbound LLM HTTP requests.
#[derive(Debug, Clone)]
pub struct AiTransportConfig {
    pub request_timeout: Duration,
    pub connect_timeout: Duration,
    pub max_retries: u32,
    pub max_retry_after: Duration,
}

impl Default for AiTransportConfig {
    fn default() -> Self {
        Self {
            request_timeout: Duration::from_secs(DEFAULT_REQUEST_TIMEOUT_SECS),
            connect_timeout: Duration::from_secs(DEFAULT_CONNECT_TIMEOUT_SECS),
            max_retries: DEFAULT_MAX_RETRIES,
            max_retry_after: Duration::from_secs(MAX_RETRY_AFTER_SECS),
        }
    }
}

/// Completed outcome of an outbound streaming or non-streaming LLM request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamResult {
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking_text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_blocks: Vec<ChatContentBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    pub usage: AiUsageMetrics,
    pub cancelled: bool,
    pub excluded_by_ignore: usize,
    pub redacted_secrets: usize,
}

/// Sanitization statistics returned before sending an outbound LLM payload.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SanitizationStats {
    pub excluded_by_ignore: usize,
    pub redacted_secrets: usize,
}

/// Result of a single provider-native tool-calling LLM turn (streamed or non-streamed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTurnOutput {
    pub assistant_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking_text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_blocks: Vec<ChatContentBlock>,
    pub tool_calls: Vec<LlmToolCallRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    pub usage: AiUsageMetrics,
    #[serde(default)]
    pub cancelled: bool,
    pub excluded_by_ignore: usize,
    pub redacted_secrets: usize,
}

/// Enforces `.dcaiignore`/`.aiignore` exclusions and scrubs secrets from all outbound chat fields
/// prior to HTTP serialization so ignored files and credentials never leave the machine.
///
/// Cryptographically signed assistant `Thinking` and `RedactedThinking` blocks are preserved
/// verbatim so provider signature verification never fails on multi-turn continuations.
pub fn sanitize_chat_request(
    request: &AiChatRequest,
    ignore_rules: Option<&AiIgnoreRules>,
) -> (AiChatRequest, SanitizationStats) {
    let mut stats = SanitizationStats::default();

    let system_prompt = request.system_prompt.as_deref().map(|sys| {
        let (clean, count) = redact_agent_secrets(sys);
        stats.redacted_secrets = stats.redacted_secrets.saturating_add(count);
        clean
    });

    let messages = request
        .messages
        .iter()
        .map(|msg| {
            let (clean, count) = redact_agent_secrets(&msg.content);
            stats.redacted_secrets = stats.redacted_secrets.saturating_add(count);
            let blocks = msg
                .blocks
                .iter()
                .map(|blk| match blk {
                    ChatContentBlock::Text { text } => {
                        let (clean_t, c) = redact_agent_secrets(text);
                        stats.redacted_secrets = stats.redacted_secrets.saturating_add(c);
                        ChatContentBlock::Text { text: clean_t }
                    }
                    ChatContentBlock::ToolResult {
                        tool_use_id,
                        tool_name,
                        content,
                        is_error,
                    } => {
                        let (clean_c, c) = redact_agent_secrets(content);
                        stats.redacted_secrets = stats.redacted_secrets.saturating_add(c);
                        ChatContentBlock::ToolResult {
                            tool_use_id: tool_use_id.clone(),
                            tool_name: tool_name.clone(),
                            content: clean_c,
                            is_error: *is_error,
                        }
                    }
                    // Preserve signed thinking / redacted thinking / tool_use blocks verbatim.
                    ChatContentBlock::Thinking { .. }
                    | ChatContentBlock::RedactedThinking { .. }
                    | ChatContentBlock::ToolUse { .. } => blk.clone(),
                })
                .collect();
            ChatMessage {
                id: msg.id.clone(),
                role: msg.role,
                content: clean,
                timestamp: msg.timestamp.clone(),
                blocks,
            }
        })
        .collect();

    let mut clean_items = Vec::with_capacity(request.context.items.len());
    for item in &request.context.items {
        if !item.included {
            continue;
        }
        if let (Some(rules), Some(path)) = (ignore_rules, item.path.as_deref())
            && rules.is_ignored(path)
        {
            stats.excluded_by_ignore = stats.excluded_by_ignore.saturating_add(1);
            continue;
        }
        let (clean_content, count) = redact_agent_secrets(&item.content);
        stats.redacted_secrets = stats.redacted_secrets.saturating_add(count);
        let mut clean_item = item.clone();
        clean_item.byte_len = clean_content.len();
        clean_item.content = clean_content;
        clean_items.push(clean_item);
    }

    let sanitized = AiChatRequest {
        model: request.model.clone(),
        system_prompt,
        messages,
        context: ContextBundle::new(clean_items),
        tools: request.tools.clone(),
        max_tokens: request.max_tokens,
        temperature: request.temperature,
        thinking: request.thinking.clone(),
        enable_prompt_caching: request.enable_prompt_caching,
        gemini_cached_content: request.gemini_cached_content.clone(),
        stream: request.stream,
    };

    (sanitized, stats)
}

/// Maximum response body size accepted from local JSON/FIM/Next-Edit endpoints (4 MiB).
pub(crate) const MAX_LOCAL_JSON_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// Streams an HTTP response body into memory with an upfront `Content-Length` check and
/// incremental `chunk().await` byte-limit enforcement. Returns `Ok(None)` if cancelled.
pub(crate) async fn read_bounded_response_bytes(
    mut resp: reqwest::Response,
    max_bytes: usize,
    cancel: Option<&CancellationHandle>,
    context_label: &str,
) -> DcResult<Option<Vec<u8>>> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{context_label} response exceeds {max_bytes} byte safety limit ({len} bytes)"),
        ));
    }

    let initial_cap = resp
        .content_length()
        .map(|l| (l as usize).min(max_bytes))
        .unwrap_or(4096)
        .min(64 * 1024);
    let mut buf = Vec::with_capacity(initial_cap);

    loop {
        let next_chunk = if let Some(handle) = cancel {
            tokio::select! {
                biased;
                _ = handle.cancelled() => return Ok(None),
                res = resp.chunk() => res,
            }
        } else {
            resp.chunk().await
        };

        let chunk_opt = next_chunk.map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("{context_label} response read error: {err}"),
            )
        })?;

        let Some(chunk) = chunk_opt else {
            break;
        };
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("{context_label} response exceeds {max_bytes} byte safety limit"),
            ));
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(Some(buf))
}
