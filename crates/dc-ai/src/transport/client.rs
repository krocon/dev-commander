use super::{
    AiStreamResult, AiTransportConfig, CancellationHandle, LlmToolSpec, LlmTurnOutput,
    MAX_ERROR_BODY_BYTES, sanitize_chat_request,
};
use crate::agent::AiIgnoreRules;
use crate::models::{AiStreamChunk, AiUsageMetrics, HttpProviderConfig, redact_secrets_in_text};
use crate::providers::{AiChatRequest, HttpMethod, SseStreamAssembler, http_provider_for_kind};
use crate::streaming::parse_non_stream_turn_response;
use dc_core::{DcError, DcErrorCode, DcResult};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::time::Duration;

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
