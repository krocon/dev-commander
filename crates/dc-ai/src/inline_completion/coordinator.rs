use super::cache_post::{
    InlineCompletionCacheKey, InlineCompletionLruCache, build_cloud_fim_chat_request,
    build_ollama_fim_payload, build_openai_fim_payload, is_openai_completions_url,
    post_process_completion,
};
use super::context::{SanitizedFimContext, build_sanitized_context, validate_local_fim_url};
use super::{
    DEFAULT_LOCAL_FIM_BASE_URL, DEFAULT_LOCAL_FIM_MODEL, INLINE_COMPLETION_CACHE_CAPACITY,
    InlineCompletionCandidate, InlineCompletionMode, InlineCompletionRequest,
    InlineCompletionResponse, InlineCompletionTelemetry, LOCAL_FIM_TIMEOUT, MAX_LATENCY_SAMPLES,
    TARGET_CLOUD_INLINE_LATENCY_MS, TARGET_LOCAL_INLINE_LATENCY_MS,
};
use crate::agent::AiIgnoreRules;
use crate::models::{AiWorkflow, ApiProviderConfig, HttpProviderConfig, redact_secrets_in_text};
use crate::transport::{
    AiHttpTransport, CancellationHandle, MAX_LOCAL_JSON_RESPONSE_BYTES, read_bounded_response_bytes,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

#[derive(Default)]
struct CoordinatorState {
    in_flight_by_buffer: HashMap<String, (String, CancellationHandle)>,
    in_flight_by_request: HashMap<String, CancellationHandle>,
}

#[derive(Default)]
struct LatencyMetrics {
    samples: VecDeque<u64>,
    sample_count: u64,
    cache_hits: u64,
    last_latency_ms: Option<u64>,
}

impl LatencyMetrics {
    fn record(&mut self, latency_ms: u64, from_cache: bool) {
        self.sample_count = self.sample_count.saturating_add(1);
        if from_cache {
            self.cache_hits = self.cache_hits.saturating_add(1);
        }
        self.last_latency_ms = Some(latency_ms);
        if self.samples.len() >= MAX_LATENCY_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(latency_ms);
    }

    fn snapshot(&self) -> InlineCompletionTelemetry {
        let mut sorted: Vec<u64> = self.samples.iter().copied().collect();
        sorted.sort_unstable();
        let p50 = percentile(&sorted, 50);
        let p95 = percentile(&sorted, 95);
        InlineCompletionTelemetry {
            sample_count: self.sample_count,
            cache_hits: self.cache_hits,
            last_latency_ms: self.last_latency_ms,
            p50_latency_ms: p50,
            p95_latency_ms: p95,
            target_local_ms: TARGET_LOCAL_INLINE_LATENCY_MS,
            target_cloud_ms: TARGET_CLOUD_INLINE_LATENCY_MS,
        }
    }
}

fn percentile(sorted: &[u64], pct: usize) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len().saturating_sub(1)) * pct) / 100;
    sorted.get(idx).copied()
}

/// Coordinates per-buffer request cancellation, latency telemetry, and the 128-entry LRU
/// continuation cache across concurrent Tauri inline-completion invocations.
pub struct InlineCompletionCoordinator {
    cache: StdMutex<InlineCompletionLruCache>,
    state: Arc<StdMutex<CoordinatorState>>,
    metrics: StdMutex<LatencyMetrics>,
}

impl Default for InlineCompletionCoordinator {
    fn default() -> Self {
        Self::new(INLINE_COMPLETION_CACHE_CAPACITY)
    }
}

impl InlineCompletionCoordinator {
    pub fn new(cache_capacity: usize) -> Self {
        Self {
            cache: StdMutex::new(InlineCompletionLruCache::new(cache_capacity)),
            state: Arc::new(StdMutex::new(CoordinatorState::default())),
            metrics: StdMutex::new(LatencyMetrics::default()),
        }
    }

    /// Returns a snapshot of measured Time-to-First-Ghost-Text latency telemetry.
    pub fn telemetry_snapshot(&self) -> InlineCompletionTelemetry {
        self.metrics
            .lock()
            .map(|m| m.snapshot())
            .unwrap_or_default()
    }

    fn record_latency(&self, latency_ms: u64, from_cache: bool) {
        if let Ok(mut m) = self.metrics.lock() {
            m.record(latency_ms, from_cache);
        }
    }

    /// Cancels an active inline-completion request by `request_id` (or buffer key).
    pub fn cancel_request(&self, request_id: &str) -> bool {
        let mut cancelled = false;
        if let Ok(mut guard) = self.state.lock() {
            if let Some(handle) = guard.in_flight_by_request.remove(request_id) {
                handle.cancel();
                cancelled = true;
            }
            if let Some((_, handle)) = guard.in_flight_by_buffer.remove(request_id) {
                handle.cancel();
                cancelled = true;
            }
        }
        cancelled
    }

    /// Clears the in-memory LRU prefix cache.
    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    /// Executes an inline-completion request with privacy checks, 0 ms LRU continuation cache,
    /// per-buffer cancellation of older in-flight calls, and FIM post-processing.
    pub async fn complete(
        &self,
        request: &InlineCompletionRequest,
        cloud_provider: Option<(&ApiProviderConfig, Option<&str>)>,
        transport: &AiHttpTransport,
    ) -> DcResult<InlineCompletionResponse> {
        let started = Instant::now();

        if request.mode == InlineCompletionMode::Disabled {
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: Vec::new(),
                cancelled: false,
                from_cache: false,
                excluded_by_ignore: false,
                redacted_secrets: 0,
                latency_ms: 0,
            });
        }

        let buffer_key = if request.buffer_id.trim().is_empty() {
            request.file_path.clone()
        } else {
            request.buffer_id.clone()
        };

        // Immediately abort any previous in-flight request for this buffer.
        let cancel = CancellationHandle::new();
        {
            let mut guard = self.state.lock().map_err(|_| {
                DcError::new(
                    DcErrorCode::Internal,
                    "Inline completion coordinator lock poisoned",
                )
            })?;
            if let Some((prev_req_id, prev_handle)) = guard.in_flight_by_buffer.insert(
                buffer_key.clone(),
                (request.request_id.clone(), cancel.clone()),
            ) {
                prev_handle.cancel();
                guard.in_flight_by_request.remove(&prev_req_id);
            }
            guard
                .in_flight_by_request
                .insert(request.request_id.clone(), cancel.clone());
        }
        let _cleanup = InFlightCleanupGuard {
            state: Arc::clone(&self.state),
            buffer_key,
            request_id: request.request_id.clone(),
        };

        // Load workspace `.dcaiignore` / `.aiignore` rules off the async runtime thread.
        let ignore_rules = match request
            .workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            Some(root) => {
                tokio::task::spawn_blocking(move || AiIgnoreRules::load_from_workspace(&root).ok())
                    .await
                    .ok()
                    .flatten()
            }
            None => None,
        };

        // Enforce sensitive-file blocking + `.dcaiignore` + secret redaction BEFORE cache or network.
        let Some(sanitized) = build_sanitized_context(request, ignore_rules.as_ref()) else {
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: Vec::new(),
                cancelled: false,
                from_cache: false,
                excluded_by_ignore: true,
                redacted_secrets: 0,
                latency_ms: started.elapsed().as_millis() as u64,
            });
        };

        // 0 ms LRU prefix cache & continuation slicing lookup.
        let cache_key = InlineCompletionCacheKey {
            file_path: &request.file_path,
            language: &request.language,
            mode: request.mode,
            multiline: request.multiline,
            prefix: &sanitized.raw_prefix,
            suffix: &sanitized.suffix,
        };
        if let Ok(mut cache) = self.cache.lock()
            && let Some(cached) = cache.lookup_or_continue(cache_key)
        {
            self.record_latency(0, true);
            return Ok(InlineCompletionResponse {
                request_id: request.request_id.clone(),
                candidates: cached,
                cancelled: false,
                from_cache: true,
                excluded_by_ignore: false,
                redacted_secrets: sanitized.redacted_secrets,
                latency_ms: 0,
            });
        }

        if cancel.is_cancelled() {
            return Ok(cancelled_response(
                &request.request_id,
                sanitized.redacted_secrets,
                started,
            ));
        }

        let max_candidates = request.max_candidates.clamp(1, 3);
        let raw_results = match request.mode {
            InlineCompletionMode::Disabled => Vec::new(),
            InlineCompletionMode::LocalFim => {
                self.execute_local_fim(request, &sanitized, max_candidates, transport, &cancel)
                    .await?
            }
            InlineCompletionMode::CloudFim => {
                let Some((provider_cfg, api_key)) = cloud_provider else {
                    return Ok(InlineCompletionResponse {
                        request_id: request.request_id.clone(),
                        candidates: Vec::new(),
                        cancelled: false,
                        from_cache: false,
                        excluded_by_ignore: false,
                        redacted_secrets: sanitized.redacted_secrets,
                        latency_ms: started.elapsed().as_millis() as u64,
                    });
                };
                self.execute_cloud_fim(
                    request,
                    &sanitized,
                    provider_cfg,
                    api_key,
                    ignore_rules.as_ref(),
                    transport,
                    &cancel,
                )
                .await?
            }
        };

        if cancel.is_cancelled() {
            return Ok(cancelled_response(
                &request.request_id,
                sanitized.redacted_secrets,
                started,
            ));
        }

        let mut candidates = Vec::new();
        for (raw_text, provider_label, model_name) in raw_results {
            if let Some(processed) = post_process_completion(
                &raw_text,
                &sanitized.raw_prefix,
                &sanitized.suffix,
                request.multiline,
            ) && !candidates
                .iter()
                .any(|c: &InlineCompletionCandidate| c.text == processed)
            {
                candidates.push(InlineCompletionCandidate {
                    display_text: processed.clone(),
                    text: processed,
                    provider_label,
                    model: model_name,
                    from_cache: false,
                });
            }
        }

        if !candidates.is_empty()
            && let Ok(mut cache) = self.cache.lock()
        {
            cache.insert(cache_key, candidates.clone());
        }

        let elapsed_ms = started.elapsed().as_millis() as u64;
        if !candidates.is_empty() {
            self.record_latency(elapsed_ms, false);
        }

        Ok(InlineCompletionResponse {
            request_id: request.request_id.clone(),
            candidates,
            cancelled: false,
            from_cache: false,
            excluded_by_ignore: false,
            redacted_secrets: sanitized.redacted_secrets,
            latency_ms: elapsed_ms,
        })
    }

    async fn execute_local_fim(
        &self,
        request: &InlineCompletionRequest,
        sanitized: &SanitizedFimContext,
        max_candidates: u8,
        transport: &AiHttpTransport,
        cancel: &CancellationHandle,
    ) -> DcResult<Vec<(String, String, String)>> {
        let raw_base = request
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOCAL_FIM_BASE_URL);
        let base_url = validate_local_fim_url(raw_base)?;
        let model = request
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOCAL_FIM_MODEL)
            .to_string();

        if is_openai_completions_url(&base_url) {
            let endpoint = if base_url.ends_with("/v1/completions") {
                base_url
            } else {
                format!("{base_url}/completions")
            };
            let body = build_openai_fim_payload(
                &model,
                &sanitized.prefix_with_tabs,
                &sanitized.suffix,
                request.multiline,
                max_candidates,
            );
            let Some(val) = send_local_json_post(transport, &endpoint, &body, cancel).await? else {
                return Ok(Vec::new());
            };
            let mut results = Vec::new();
            if let Some(choices) = val.get("choices").and_then(Value::as_array) {
                for choice in choices {
                    if let Some(text) = choice.get("text").and_then(Value::as_str) {
                        results.push((
                            text.to_string(),
                            "Local FIM (OpenAI-Compatible)".to_string(),
                            model.clone(),
                        ));
                    }
                }
            }
            return Ok(results);
        }

        // Default: Ollama native `/api/generate` with `prompt` + `suffix`.
        let endpoint = format!("{base_url}/api/generate");
        let body = build_ollama_fim_payload(
            &model,
            &sanitized.prefix_with_tabs,
            &sanitized.suffix,
            request.multiline,
        );
        let Some(val) = send_local_json_post(transport, &endpoint, &body, cancel).await? else {
            return Ok(Vec::new());
        };
        let mut results = Vec::new();
        if let Some(text) = val.get("response").and_then(Value::as_str) {
            results.push((text.to_string(), "Local FIM (Ollama)".to_string(), model));
        }
        Ok(results)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_cloud_fim(
        &self,
        request: &InlineCompletionRequest,
        sanitized: &SanitizedFimContext,
        provider_cfg: &ApiProviderConfig,
        api_key: Option<&str>,
        ignore_rules: Option<&AiIgnoreRules>,
        transport: &AiHttpTransport,
        cancel: &CancellationHandle,
    ) -> DcResult<Vec<(String, String, String)>> {
        let http_cfg =
            HttpProviderConfig::try_from_for_workflow(provider_cfg, AiWorkflow::InlineFim)?;
        let model = request
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| http_cfg.model());
        let chat_req = build_cloud_fim_chat_request(
            model,
            &request.file_path,
            &request.language,
            &sanitized.prefix_with_tabs,
            &sanitized.suffix,
            request.multiline,
        );
        let result = transport
            .complete_chat(&http_cfg, &chat_req, api_key, ignore_rules, cancel)
            .await?;
        if result.cancelled || result.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![(
            result.text,
            provider_cfg.label.clone(),
            model.to_string(),
        )])
    }
}

struct InFlightCleanupGuard {
    state: Arc<StdMutex<CoordinatorState>>,
    buffer_key: String,
    request_id: String,
}

impl Drop for InFlightCleanupGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.in_flight_by_request.remove(&self.request_id);
            let matches_current = guard
                .in_flight_by_buffer
                .get(&self.buffer_key)
                .is_some_and(|(id, _)| id == &self.request_id);
            if matches_current {
                guard.in_flight_by_buffer.remove(&self.buffer_key);
            }
        }
    }
}

fn cancelled_response(
    request_id: &str,
    redacted_secrets: usize,
    started: Instant,
) -> InlineCompletionResponse {
    InlineCompletionResponse {
        request_id: request_id.to_string(),
        candidates: Vec::new(),
        cancelled: true,
        from_cache: false,
        excluded_by_ignore: false,
        redacted_secrets,
        latency_ms: started.elapsed().as_millis() as u64,
    }
}

async fn send_local_json_post(
    transport: &AiHttpTransport,
    url: &str,
    body: &Value,
    cancel: &CancellationHandle,
) -> DcResult<Option<Value>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let req = transport
        .client()
        .post(url)
        .timeout(LOCAL_FIM_TIMEOUT)
        .json(body);

    let send_res = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(None),
        res = req.send() => res,
    };

    let response = match send_res {
        Ok(resp) => resp,
        Err(err) => {
            // Local FIM servers (Ollama / LM Studio) may simply not be running; fail honestly
            // without crashing the editor when connection is refused.
            if err.is_connect() || err.is_timeout() {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!(
                    "Local FIM HTTP error: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            ));
        }
    };

    if response.status().is_redirection() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Refusing HTTP redirect on local FIM endpoint",
        ));
    }
    if !response.status().is_success() {
        return Ok(None);
    }

    let Some(bytes) = read_bounded_response_bytes(
        response,
        MAX_LOCAL_JSON_RESPONSE_BYTES,
        Some(cancel),
        "Local FIM",
    )
    .await?
    else {
        return Ok(None);
    };

    let parsed: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Invalid JSON from local FIM server: {err}"),
        )
    })?;
    Ok(Some(parsed))
}
