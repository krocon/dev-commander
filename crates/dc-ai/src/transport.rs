//! Live streaming HTTP LLM transport (`reqwest` + `rustls`) with type-level HTTP-only
//! provider routing, cooperative cancellation, `Retry-After` handling, `.dcaiignore`/`.aiignore`
//! enforcement, secret redaction, prompt caching & thinking metrics, and streamed tool-calling
//! (`crates/dc-ai`).

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{
    AiStreamChunk, AiUsageMetrics, ChatContentBlock, ChatMessage, ContextBundle,
    HttpProviderConfig, redact_secrets_in_text,
};
pub use crate::models::{LlmToolCallRequest, LlmToolSpec};
use crate::providers::{AiChatRequest, HttpMethod, SseStreamAssembler, http_provider_for_kind};
use crate::streaming::parse_non_stream_turn_response;
use dc_core::{DcError, DcErrorCode, DcResult};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 120;
const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 15;
const DEFAULT_MAX_RETRIES: u32 = 2;
const MAX_RETRY_AFTER_SECS: u64 = 30;
const MAX_ERROR_BODY_BYTES: usize = 4096;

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

/// Real async HTTP transport executing streaming and tool-calling requests against
/// Anthropic, OpenAI, Gemini, and Local OpenAI-compatible (Ollama/LM Studio/vLLM) APIs.
///
/// Every method accepts [`HttpProviderConfig`] so CLI providers (`ClaudeCodeCli`) cannot
/// reach HTTP transport at compile time.
#[derive(Clone)]
pub struct AiHttpTransport {
    client: Client,
    config: AiTransportConfig,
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

impl Default for AiHttpTransport {
    fn default() -> Self {
        Self::new(AiTransportConfig::default()).unwrap_or_else(|_| Self {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_else(|_| Client::new()),
            config: AiTransportConfig::default(),
        })
    }
}

impl AiHttpTransport {
    pub fn new(config: AiTransportConfig) -> DcResult<Self> {
        let client = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("dev-commander-ai/0.1")
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to initialize AI HTTP client: {err}"),
                )
            })?;
        Ok(Self { client, config })
    }

    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// Streams a chat completion from a validated HTTP provider, invoking `on_chunk` as tokens arrive.
    pub async fn stream_chat<F>(
        &self,
        provider_config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        cancel: &CancellationHandle,
        on_chunk: F,
    ) -> DcResult<AiStreamResult>
    where
        F: FnMut(AiStreamChunk),
    {
        let turn = self
            .execute_turn(
                provider_config,
                request,
                api_key,
                ignore_rules,
                cancel,
                on_chunk,
            )
            .await?;
        Ok(AiStreamResult {
            text: turn.assistant_text,
            thinking_text: turn.thinking_text,
            content_blocks: turn.content_blocks,
            finish_reason: turn.finish_reason,
            usage: turn.usage,
            cancelled: turn.cancelled,
            excluded_by_ignore: turn.excluded_by_ignore,
            redacted_secrets: turn.redacted_secrets,
        })
    }

    /// Executes a non-streaming completion against an HTTP provider and collects response + usage.
    pub async fn complete_chat(
        &self,
        provider_config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        cancel: &CancellationHandle,
    ) -> DcResult<AiStreamResult> {
        let mut non_stream = request.clone();
        non_stream.stream = false;
        self.stream_chat(
            provider_config,
            &non_stream,
            api_key,
            ignore_rules,
            cancel,
            |_| {},
        )
        .await
    }

    /// Executes a streamed provider-native tool-calling turn (Anthropic, OpenAI Responses, Gemini,
    /// Local OpenAI/Ollama), emitting live text/thinking/tool deltas via `on_chunk` and returning
    /// finalized tool calls, verbatim content blocks, and full usage/cache metrics.
    #[allow(clippy::too_many_arguments)]
    pub async fn stream_chat_with_tools<F>(
        &self,
        provider_config: &HttpProviderConfig,
        request: &AiChatRequest,
        tools: &[LlmToolSpec],
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        cancel: &CancellationHandle,
        on_chunk: F,
    ) -> DcResult<LlmTurnOutput>
    where
        F: FnMut(AiStreamChunk),
    {
        let mut req_with_tools = request.clone();
        req_with_tools.stream = true;
        if !tools.is_empty() {
            req_with_tools.tools = tools.to_vec();
        }
        let turn = self
            .execute_turn(
                provider_config,
                &req_with_tools,
                api_key,
                ignore_rules,
                cancel,
                on_chunk,
            )
            .await?;
        if turn.cancelled {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                "Streaming tool turn cancelled",
            ));
        }
        Ok(turn)
    }

    /// Executes a non-streaming provider-native tool-calling turn.
    pub async fn chat_with_tools(
        &self,
        provider_config: &HttpProviderConfig,
        request: &AiChatRequest,
        tools: &[LlmToolSpec],
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        cancel: &CancellationHandle,
    ) -> DcResult<LlmTurnOutput> {
        let mut req_with_tools = request.clone();
        req_with_tools.stream = false;
        if !tools.is_empty() {
            req_with_tools.tools = tools.to_vec();
        }
        let turn = self
            .execute_turn(
                provider_config,
                &req_with_tools,
                api_key,
                ignore_rules,
                cancel,
                |_| {},
            )
            .await?;
        if turn.cancelled {
            return Err(DcError::new(DcErrorCode::Cancelled, "Agent turn cancelled"));
        }
        Ok(turn)
    }

    async fn execute_turn<F>(
        &self,
        provider_config: &HttpProviderConfig,
        request: &AiChatRequest,
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        cancel: &CancellationHandle,
        mut on_chunk: F,
    ) -> DcResult<LlmTurnOutput>
    where
        F: FnMut(AiStreamChunk),
    {
        if cancel.is_cancelled() {
            return Ok(LlmTurnOutput {
                assistant_text: String::new(),
                thinking_text: String::new(),
                content_blocks: Vec::new(),
                tool_calls: Vec::new(),
                finish_reason: Some("cancelled".to_string()),
                usage: AiUsageMetrics::default(),
                cancelled: true,
                excluded_by_ignore: 0,
                redacted_secrets: 0,
            });
        }

        let (sanitized_req, stats) = sanitize_chat_request(request, ignore_rules);
        let http_kind = provider_config.http_kind();
        let provider = http_provider_for_kind(http_kind);
        let http_req = provider.build_request(provider_config, &sanitized_req, api_key)?;
        let model = if sanitized_req.model.trim().is_empty() {
            provider_config.model()
        } else {
            sanitized_req.model.as_str()
        };

        let response = self
            .send_with_retry(
                http_req.method,
                &http_req.url,
                &http_req.headers,
                &http_req.body,
                cancel,
            )
            .await?;

        let Some(mut response) = response else {
            on_chunk(AiStreamChunk {
                done: true,
                finish_reason: Some("cancelled".to_string()),
                ..AiStreamChunk::default()
            });
            return Ok(LlmTurnOutput {
                assistant_text: String::new(),
                thinking_text: String::new(),
                content_blocks: Vec::new(),
                tool_calls: Vec::new(),
                finish_reason: Some("cancelled".to_string()),
                usage: AiUsageMetrics::default(),
                cancelled: true,
                excluded_by_ignore: stats.excluded_by_ignore,
                redacted_secrets: stats.redacted_secrets,
            });
        };

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Handle non-streaming JSON responses cleanly (e.g., stream=false or JSON-returning server).
        if !sanitized_req.stream
            || (content_type.contains("application/json")
                && !content_type.contains("event-stream")
                && !content_type.contains("ndjson"))
        {
            let body_bytes = tokio::select! {
                _ = cancel.cancelled() => {
                    return Ok(LlmTurnOutput {
                        assistant_text: String::new(),
                        thinking_text: String::new(),
                        content_blocks: Vec::new(),
                        tool_calls: Vec::new(),
                        finish_reason: Some("cancelled".to_string()),
                        usage: AiUsageMetrics::default(),
                        cancelled: true,
                        excluded_by_ignore: stats.excluded_by_ignore,
                        redacted_secrets: stats.redacted_secrets,
                    });
                }
                bytes = response.bytes() => bytes.map_err(|err| map_reqwest_err("AI response read", err))?,
            };
            let val: Value = serde_json::from_slice(&body_bytes).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Invalid JSON response from AI provider: {err}"),
                )
            })?;
            let parsed = parse_non_stream_turn_response(http_kind, model, &val)?;
            on_chunk(AiStreamChunk {
                delta_text: parsed.assistant_text.clone(),
                delta_thinking: (!parsed.thinking_text.is_empty())
                    .then(|| parsed.thinking_text.clone()),
                done: true,
                finish_reason: parsed.finish_reason.clone(),
                usage_tokens: parsed.usage.total_tokens,
                input_tokens: parsed.usage.input_tokens,
                output_tokens: parsed.usage.output_tokens,
                cache_creation_input_tokens: parsed.usage.cache_creation_input_tokens,
                cache_read_input_tokens: parsed.usage.cache_read_input_tokens,
                thinking_tokens: parsed.usage.thinking_tokens,
                estimated_cost_usd: parsed.usage.estimated_cost_usd,
                cost_known: Some(parsed.usage.cost_known),
                ..AiStreamChunk::default()
            });
            return Ok(LlmTurnOutput {
                assistant_text: parsed.assistant_text,
                thinking_text: parsed.thinking_text,
                content_blocks: parsed.content_blocks,
                tool_calls: parsed.tool_calls,
                finish_reason: parsed.finish_reason,
                usage: parsed.usage,
                cancelled: false,
                excluded_by_ignore: stats.excluded_by_ignore,
                redacted_secrets: stats.redacted_secrets,
            });
        }

        let mut assembler = SseStreamAssembler::new(http_kind);
        let mut saw_done = false;

        loop {
            let next_chunk = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let usage = assembler.usage_metrics(model);
                    on_chunk(AiStreamChunk {
                        done: true,
                        finish_reason: Some("cancelled".to_string()),
                        usage_tokens: usage.total_tokens,
                        input_tokens: usage.input_tokens,
                        output_tokens: usage.output_tokens,
                        cache_creation_input_tokens: usage.cache_creation_input_tokens,
                        cache_read_input_tokens: usage.cache_read_input_tokens,
                        thinking_tokens: usage.thinking_tokens,
                        estimated_cost_usd: usage.estimated_cost_usd,
                        cost_known: Some(usage.cost_known),
                        ..AiStreamChunk::default()
                    });
                    return Ok(LlmTurnOutput {
                        assistant_text: assembler.assembled_text().to_string(),
                        thinking_text: assembler.assembled_thinking().to_string(),
                        content_blocks: assembler.content_blocks().to_vec(),
                        tool_calls: assembler.tool_calls().to_vec(),
                        finish_reason: Some("cancelled".to_string()),
                        usage,
                        cancelled: true,
                        excluded_by_ignore: stats.excluded_by_ignore,
                        redacted_secrets: stats.redacted_secrets,
                    });
                }
                chunk = response.chunk() => {
                    chunk.map_err(|err| map_reqwest_err("AI stream read", err))?
                }
            };

            let Some(bytes) = next_chunk else {
                break;
            };

            for mut chunk in assembler.push_bytes(&bytes)? {
                if chunk.done {
                    saw_done = true;
                    let usage = assembler.usage_metrics(model);
                    apply_final_usage_to_chunk(&mut chunk, &usage);
                }
                on_chunk(chunk);
            }
        }

        for mut chunk in assembler.finish()? {
            if chunk.done {
                saw_done = true;
                let usage = assembler.usage_metrics(model);
                apply_final_usage_to_chunk(&mut chunk, &usage);
            }
            on_chunk(chunk);
        }

        let usage = assembler.usage_metrics(model);
        if !saw_done {
            let mut final_chunk = AiStreamChunk {
                done: true,
                finish_reason: assembler
                    .finish_reason()
                    .map(ToOwned::to_owned)
                    .or_else(|| Some("stop".to_string())),
                ..AiStreamChunk::default()
            };
            apply_final_usage_to_chunk(&mut final_chunk, &usage);
            on_chunk(final_chunk);
        }

        Ok(LlmTurnOutput {
            assistant_text: assembler.assembled_text().to_string(),
            thinking_text: assembler.assembled_thinking().to_string(),
            content_blocks: assembler.content_blocks().to_vec(),
            tool_calls: assembler.tool_calls().to_vec(),
            finish_reason: assembler.finish_reason().map(ToOwned::to_owned),
            usage,
            cancelled: false,
            excluded_by_ignore: stats.excluded_by_ignore,
            redacted_secrets: stats.redacted_secrets,
        })
    }

    async fn send_with_retry(
        &self,
        method: HttpMethod,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
        cancel: &CancellationHandle,
    ) -> DcResult<Option<reqwest::Response>> {
        let http_method = method.to_reqwest();

        let mut header_map = HeaderMap::new();
        for (k, v) in headers {
            let name = HeaderName::from_bytes(k.as_bytes()).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid HTTP header name '{k}': {err}"),
                )
            })?;
            let value = HeaderValue::from_str(v).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid HTTP header value for '{k}': {err}"),
                )
            })?;
            header_map.insert(name, value);
        }

        let mut attempt: u32 = 0;
        loop {
            if cancel.is_cancelled() {
                return Ok(None);
            }

            let req = self
                .client
                .request(http_method.clone(), url)
                .headers(header_map.clone())
                .json(body);

            let send_res = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Ok(None),
                res = req.send() => res,
            };

            let response = match send_res {
                Ok(resp) => resp,
                Err(err) => {
                    if attempt < self.config.max_retries && (err.is_timeout() || err.is_connect()) {
                        attempt += 1;
                        let backoff = Duration::from_millis(250 * u64::from(attempt));
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => return Ok(None),
                            _ = tokio::time::sleep(backoff) => continue,
                        }
                    }
                    return Err(map_reqwest_err("AI HTTP request", err));
                }
            };

            let status = response.status();
            if status.is_success() {
                return Ok(Some(response));
            }

            let retry_after = parse_retry_after_header(response.headers());
            let body_text = response.text().await.unwrap_or_default();
            let safe_body: String = redact_secrets_in_text(&body_text)
                .chars()
                .take(MAX_ERROR_BODY_BYTES)
                .collect();

            if (status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::SERVICE_UNAVAILABLE)
                && attempt < self.config.max_retries
            {
                attempt += 1;
                let wait = retry_after
                    .unwrap_or_else(|| Duration::from_millis(400 * u64::from(attempt)))
                    .min(self.config.max_retry_after);
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Ok(None),
                    _ = tokio::time::sleep(wait) => continue,
                }
            }

            let code = match status {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => DcErrorCode::PermissionDenied,
                StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
                    DcErrorCode::InvalidInput
                }
                StatusCode::NOT_FOUND => DcErrorCode::NotFound,
                _ => DcErrorCode::Internal,
            };
            let detail = extract_error_message(&safe_body).unwrap_or(safe_body);
            return Err(DcError::new(
                code,
                format!("AI provider returned HTTP {}: {detail}", status.as_u16()),
            ));
        }
    }
}

fn apply_final_usage_to_chunk(chunk: &mut AiStreamChunk, usage: &AiUsageMetrics) {
    if chunk.usage_tokens.is_none() {
        chunk.usage_tokens = usage.total_tokens;
    }
    if chunk.input_tokens.is_none() {
        chunk.input_tokens = usage.input_tokens;
    }
    if chunk.output_tokens.is_none() {
        chunk.output_tokens = usage.output_tokens;
    }
    if chunk.cache_creation_input_tokens.is_none() {
        chunk.cache_creation_input_tokens = usage.cache_creation_input_tokens;
    }
    if chunk.cache_read_input_tokens.is_none() {
        chunk.cache_read_input_tokens = usage.cache_read_input_tokens;
    }
    if chunk.thinking_tokens.is_none() {
        chunk.thinking_tokens = usage.thinking_tokens;
    }
    chunk.estimated_cost_usd = usage.estimated_cost_usd;
    chunk.cost_known = Some(usage.cost_known);
}

fn parse_retry_after_header(headers: &HeaderMap) -> Option<Duration> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    let secs = raw.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs))
}

fn extract_error_message(safe_body: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(safe_body).ok()?;
    parsed
        .get("error")
        .and_then(|e| e.get("message").or_else(|| e.as_str().map(|_| e)))
        .and_then(Value::as_str)
        .or_else(|| parsed.get("message").and_then(Value::as_str))
        .map(redact_secrets_in_text)
}

fn map_reqwest_err(context: &str, err: reqwest::Error) -> DcError {
    let clean = redact_secrets_in_text(&err.to_string());
    let code = if err.is_timeout() {
        DcErrorCode::Internal
    } else {
        DcErrorCode::IoError
    };
    DcError::new(code, format!("{context} failed: {clean}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AiProviderKind, ApiProviderConfig, ChatRole, ContextItem, ContextItemKind,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut content_len: Option<usize> = None;
        let mut header_end: Option<usize> = None;

        loop {
            let n = socket.read(&mut tmp).await.expect("read socket");
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none()
                && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let headers_str = String::from_utf8_lossy(&buf[..pos]);
                for line in headers_str.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse::<usize>().ok();
                    }
                }
            }
            if let Some(h_end) = header_end {
                let target = h_end + content_len.unwrap_or(0);
                if buf.len() >= target {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn base_chat_request(prompt: &str) -> AiChatRequest {
        AiChatRequest {
            model: String::new(),
            system_prompt: Some("You are Dev Commander AI.".to_string()),
            messages: vec![ChatMessage::text(
                "m1",
                ChatRole::User,
                prompt,
                "2026-12-08T10:00:00Z",
            )],
            context: ContextBundle::default(),
            max_tokens: Some(256),
            temperature: Some(0.1),
            stream: true,
            ..AiChatRequest::default()
        }
    }

    #[tokio::test]
    async fn streams_all_four_providers_and_preserves_multibyte_utf8_boundaries() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            for _ in 0..4 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let raw_req = read_http_request(&mut socket).await;
                let first_line = raw_req.lines().next().unwrap_or("");

                if first_line.contains("/v1/messages") {
                    assert!(
                        raw_req
                            .to_ascii_lowercase()
                            .contains("x-api-key: test-ant-key")
                    );
                    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                    socket
                        .write_all(header.as_bytes())
                        .await
                        .expect("write hdr");
                    let full_sse = concat!(
                        "event: message_start\n",
                        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":5}}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Grüezi 🚀 Claude\"}}\n\n",
                        "event: message_delta\n",
                        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":25}}\n\n",
                        "event: message_stop\n",
                        "data: {\"type\":\"message_stop\"}\n\n"
                    );
                    let bytes = full_sse.as_bytes();
                    let rocket_pos = bytes
                        .windows(4)
                        .position(|w| w == "🚀".as_bytes())
                        .expect("rocket bytes");
                    let split_at = rocket_pos + 2;
                    socket.write_all(&bytes[..split_at]).await.expect("part 1");
                    socket.flush().await.expect("flush 1");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    socket.write_all(&bytes[split_at..]).await.expect("part 2");
                } else if first_line.contains(":streamGenerateContent") {
                    assert!(
                        raw_req
                            .to_ascii_lowercase()
                            .contains("x-goog-api-key: test-gem-key")
                    );
                    let body = concat!(
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hallo \"}]}}]}\n\n",
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini ✓\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":12,\"candidatesTokenCount\":8,\"totalTokenCount\":20}}\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await.expect("write gem");
                } else if first_line.contains("/v1/responses") {
                    assert!(
                        raw_req
                            .to_ascii_lowercase()
                            .contains("authorization: bearer test-oai-key")
                    );
                    let body = concat!(
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"OpenAI \"}\n\n",
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"GPT-6.2\"}\n\n",
                        "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":15,\"output_tokens\":10,\"total_tokens\":25,\"input_tokens_details\":{\"cached_tokens\":5}}}}\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await.expect("write oai");
                } else {
                    let body = concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Local \"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Ollama\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket
                        .write_all(resp.as_bytes())
                        .await
                        .expect("write local");
                }
                let _ = socket.shutdown().await;
            }
        });

        let transport = AiHttpTransport::default();
        let cancel = CancellationHandle::new();

        // 1. Anthropic + multi-byte UTF-8 boundary check
        let ant_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
            id: "ant".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic".to_string(),
            model: "claude-sonnet-5-5".to_string(),
            base_url: base_url.clone(),
            api_key_env_var: Some("anthropic_key_lower".to_string()),
            enabled: true,
        })
        .expect("http ant");
        let mut ant_chunks = Vec::new();
        let ant_res = transport
            .stream_chat(
                &ant_cfg,
                &base_chat_request("hi"),
                Some("test-ant-key"),
                None,
                &cancel,
                |c| ant_chunks.push(c),
            )
            .await
            .expect("anthropic stream");
        assert_eq!(ant_res.text, "Grüezi 🚀 Claude");
        assert!(!ant_res.text.contains('\u{FFFD}'));
        assert_eq!(ant_res.usage.input_tokens, Some(10));
        assert_eq!(ant_res.usage.output_tokens, Some(25));
        assert_eq!(ant_res.usage.cache_read_input_tokens, Some(5));
        assert!(ant_res.usage.cost_known);
        assert!(ant_res.usage.estimated_cost_usd.is_some());

        // 2. OpenAI Responses API
        let oai_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
            id: "oai".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI".to_string(),
            model: "gpt-6.2-sol".to_string(),
            base_url: base_url.clone(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        })
        .expect("http oai");
        let oai_res = transport
            .stream_chat(
                &oai_cfg,
                &base_chat_request("hi"),
                Some("test-oai-key"),
                None,
                &cancel,
                |_| {},
            )
            .await
            .expect("openai stream");
        assert_eq!(oai_res.text, "OpenAI GPT-6.2");
        assert_eq!(oai_res.usage.total_tokens, Some(25));
        assert_eq!(oai_res.usage.cache_read_input_tokens, Some(5));
        assert!(oai_res.usage.cost_known);

        // 3. Gemini
        let gem_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
            id: "gem".to_string(),
            kind: AiProviderKind::Gemini,
            label: "Gemini".to_string(),
            model: "gemini-4-neon".to_string(),
            base_url: base_url.clone(),
            api_key_env_var: Some("GEMINI_API_KEY".to_string()),
            enabled: true,
        })
        .expect("http gem");
        let gem_res = transport
            .stream_chat(
                &gem_cfg,
                &base_chat_request("hi"),
                Some("test-gem-key"),
                None,
                &cancel,
                |_| {},
            )
            .await
            .expect("gemini stream");
        assert_eq!(gem_res.text, "Hallo Gemini ✓");
        assert_eq!(gem_res.usage.total_tokens, Some(20));
        assert!(gem_res.usage.cost_known);

        // 4. Local OpenAI (Ollama)
        let loc_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
            id: "loc".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Ollama".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url: base_url.clone(),
            api_key_env_var: None,
            enabled: true,
        })
        .expect("http loc");
        let loc_res = transport
            .stream_chat(
                &loc_cfg,
                &base_chat_request("hi"),
                None,
                None,
                &cancel,
                |_| {},
            )
            .await
            .expect("local stream");
        assert_eq!(loc_res.text, "Local Ollama");

        server.await.expect("server join");
    }

    #[tokio::test]
    async fn enforces_dcaiignore_and_secret_redaction_before_http_send_and_supports_cancellation() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let captured = Arc::new(tokio::sync::Mutex::new(String::new()));
        let captured_clone = Arc::clone(&captured);

        let server = tokio::spawn(async move {
            {
                let (mut socket, _) = listener.accept().await.expect("accept 1");
                let raw_req = read_http_request(&mut socket).await;
                *captured_clone.lock().await = raw_req;
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"safe\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.expect("write 1");
                let _ = socket.shutdown().await;
            }
            {
                let (mut socket, _) = listener.accept().await.expect("accept 2");
                let _ = read_http_request(&mut socket).await;
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket
                    .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"part1 \"}}]}\n\n")
                    .await;
                let _ = socket.flush().await;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });

        let transport = AiHttpTransport::default();
        let cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
            id: "loc".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url,
            api_key_env_var: None,
            enabled: true,
        })
        .expect("http local");

        let mut req = base_chat_request("Inspect token sk-proj-SecretValue987654321");
        req.context.add_item(ContextItem::new(
            "secret-env",
            ContextItemKind::OpenFile,
            ".env",
            Some(".env".to_string()),
            "DB_PASSWORD=top-secret-never-send",
            true,
        ));
        req.context.add_item(ContextItem::new(
            "safe-rs",
            ContextItemKind::OpenFile,
            "src/app.rs",
            Some("src/app.rs".to_string()),
            "const AWS: &str = \"AKIAIOSFODNN7EXAMPLE\";\npub fn ok() {}",
            true,
        ));

        let ignore_rules = AiIgnoreRules::parse(".env\nsecrets/\n");
        let cancel = CancellationHandle::new();
        let res = transport
            .stream_chat(&cfg, &req, None, Some(&ignore_rules), &cancel, |_| {})
            .await
            .expect("sanitized stream");
        assert_eq!(res.excluded_by_ignore, 1);
        assert!(res.redacted_secrets >= 2);

        let sent_http = captured.lock().await.clone();
        assert!(!sent_http.contains("top-secret-never-send"));
        assert!(!sent_http.contains("sk-proj-SecretValue987654321"));
        assert!(!sent_http.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(sent_http.contains("pub fn ok() {}"));

        let cancel2 = CancellationHandle::new();
        let cancel2_trigger = cancel2.clone();
        let started = std::time::Instant::now();
        let res2 = transport
            .stream_chat(
                &cfg,
                &base_chat_request("stream slowly"),
                None,
                None,
                &cancel2,
                move |chunk| {
                    if chunk.delta_text.contains("part1") {
                        cancel2_trigger.cancel();
                    }
                },
            )
            .await
            .expect("cancelled stream");
        assert!(res2.cancelled);
        assert_eq!(res2.text, "part1 ");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancellation took too long: {:?}",
            started.elapsed()
        );

        server.abort();
    }

    #[test]
    fn validates_provider_urls_and_allows_lowercase_env_var_names() {
        let valid_lower = ApiProviderConfig {
            id: "p1".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "Custom".to_string(),
            model: "gpt-6.2-sol".to_string(),
            base_url: "https://api.openai.com".to_string(),
            api_key_env_var: Some("my_openai_key_1".to_string()),
            enabled: true,
        };
        assert!(valid_lower.validate().is_ok());

        let insecure_remote = ApiProviderConfig {
            id: "p2".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "Insecure".to_string(),
            model: "gpt-6.2-sol".to_string(),
            base_url: "http://api.example.com".to_string(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        };
        assert!(insecure_remote.validate().is_err());

        let file_scheme = ApiProviderConfig {
            id: "p3".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Bad".to_string(),
            model: "qwen".to_string(),
            base_url: "file:///etc/passwd".to_string(),
            api_key_env_var: None,
            enabled: true,
        };
        assert!(file_scheme.validate().is_err());
    }
}
