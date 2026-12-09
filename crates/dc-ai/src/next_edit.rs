//! Next-Edit Prediction (NEP) engine for Dev Commander (`crates/dc-ai`).
//!
//! Uses recent per-buffer edit history (diffs anchored to monotonic document versions) plus
//! surrounding code and open files to predict the developer's next edit either near the caret
//! or in another open file. Proposals are strictly anchored to `(target_buffer_id, expected_version)`
//! and rejected if stale or out-of-bounds.
//!
//! Supports an abstract model interface with two concrete backends:
//! - [`NextEditMode::LocalEditModel`] (specialized local edit model on loopback Ollama / OpenAI-compatible)
//! - [`NextEditMode::CloudFastModel`] (fast configured cloud HTTP model with structured edit prompt)

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::inline_completion::{
    DEFAULT_LOCAL_FIM_BASE_URL, DEFAULT_LOCAL_FIM_MODEL, is_inline_path_excluded,
    validate_local_fim_url,
};
use crate::models::{
    AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle, HttpProviderConfig,
    redact_secrets_in_text,
};
use crate::providers::AiChatRequest;
use crate::transport::{
    AiHttpTransport, CancellationHandle, MAX_LOCAL_JSON_RESPONSE_BYTES, read_bounded_response_bytes,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

const NEXT_EDIT_LOCAL_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HISTORY_ENTRIES: usize = 8;
const MAX_WINDOW_CHARS: usize = 6_000;
const MAX_OPEN_FILE_WINDOWS: usize = 3;
const MAX_OPEN_FILE_CHARS: usize = 2_000;

/// Model backend selection for Next-Edit Prediction (configurable in Settings).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum NextEditMode {
    #[default]
    Disabled,
    LocalEditModel,
    CloudFastModel,
}

/// Single recent edit diff in a buffer's edit history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NextEditHistoryEntry {
    pub file_path: String,
    pub version: u64,
    pub start_line: usize,
    pub end_line: usize,
    pub old_text: String,
    pub new_text: String,
}

/// Bounded snippet of another open buffer so Next-Edit can predict cross-file follow-up edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NextEditOpenFileWindow {
    pub buffer_id: String,
    pub file_path: String,
    pub language: String,
    pub document_version: u64,
    pub start_line: usize,
    pub content: String,
}

/// Request payload for Next-Edit Prediction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NextEditRequest {
    pub request_id: String,
    pub buffer_id: String,
    pub file_path: String,
    pub language: String,
    pub document_version: u64,
    pub caret_line: usize,
    pub caret_column: usize,
    /// 1-based start line of `document_window` in the active buffer.
    #[serde(default = "default_one")]
    pub window_start_line: usize,
    /// Bounded window of the active buffer around the caret.
    pub document_window: String,
    #[serde(default)]
    pub recent_edits: Vec<NextEditHistoryEntry>,
    #[serde(default)]
    pub open_files: Vec<NextEditOpenFileWindow>,
    #[serde(default)]
    pub mode: NextEditMode,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub base_url: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
}

fn default_one() -> usize {
    1
}

/// Version-anchored Next-Edit proposal returned to the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NextEditProposal {
    pub proposal_id: String,
    pub target_buffer_id: String,
    pub target_file_path: String,
    pub expected_version: u64,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub original_text: String,
    pub replacement_text: String,
    pub rationale: String,
    pub provider_label: String,
    pub model: String,
    pub latency_ms: u64,
}

/// Response returned by [`NextEditCoordinator::predict`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NextEditResponse {
    pub request_id: String,
    #[ts(optional = nullable)]
    pub proposal: Option<NextEditProposal>,
    pub cancelled: bool,
    pub stale: bool,
    pub excluded_by_ignore: bool,
    pub redacted_secrets: usize,
    pub latency_ms: u64,
}

/// Reason why a Next-Edit proposal was rejected during validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextEditRejectReason {
    BufferMismatch,
    VersionMismatch,
    RangeOutOfBounds,
    OriginalTextMismatch,
    NoOp,
}

#[derive(Debug, Clone)]
struct SanitizedNextEditContext {
    window_numbered: String,
    history_block: String,
    open_files_block: String,
    redacted_secrets: usize,
}

/// Validates a [`NextEditProposal`] against the live target buffer version and lines.
/// Guarantees stale proposals (after any newer edit) are strictly discarded.
pub fn validate_next_edit_proposal(
    proposal: &NextEditProposal,
    current_buffer_id: &str,
    current_version: u64,
    current_lines: &[&str],
) -> Result<(), NextEditRejectReason> {
    if proposal.target_buffer_id != current_buffer_id {
        return Err(NextEditRejectReason::BufferMismatch);
    }
    if proposal.expected_version != current_version {
        return Err(NextEditRejectReason::VersionMismatch);
    }
    if proposal.original_text == proposal.replacement_text {
        return Err(NextEditRejectReason::NoOp);
    }
    if proposal.start_line == 0
        || proposal.end_line < proposal.start_line
        || proposal.end_line > current_lines.len()
    {
        return Err(NextEditRejectReason::RangeOutOfBounds);
    }
    let slice = extract_lines_slice(
        current_lines,
        proposal.start_line,
        proposal.start_column,
        proposal.end_line,
        proposal.end_column,
    )
    .ok_or(NextEditRejectReason::RangeOutOfBounds)?;
    if slice != proposal.original_text {
        return Err(NextEditRejectReason::OriginalTextMismatch);
    }
    Ok(())
}

fn extract_lines_slice(
    lines: &[&str],
    start_line: usize,
    start_col: usize,
    end_line: usize,
    end_col: usize,
) -> Option<String> {
    if start_line == 0 || end_line < start_line || end_line > lines.len() {
        return None;
    }
    if start_line == end_line {
        let line = lines[start_line - 1];
        let chars: Vec<char> = line.chars().collect();
        let s = start_col.saturating_sub(1).min(chars.len());
        let e = end_col.saturating_sub(1).clamp(s, chars.len());
        return Some(chars[s..e].iter().collect());
    }
    let mut out = String::new();
    for ln in start_line..=end_line {
        let line = lines[ln - 1];
        let chars: Vec<char> = line.chars().collect();
        if ln == start_line {
            let s = start_col.saturating_sub(1).min(chars.len());
            out.extend(&chars[s..]);
            out.push('\n');
        } else if ln == end_line {
            let e = end_col.saturating_sub(1).min(chars.len());
            out.extend(&chars[..e]);
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    Some(out)
}

fn number_lines(content: &str, start_line: usize, max_chars: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for (idx, line) in content.lines().enumerate() {
        let ln = start_line.max(1) + idx;
        let formatted = format!("{ln:>4} | {line}\n");
        if used + formatted.len() > max_chars {
            break;
        }
        out.push_str(&formatted);
        used += formatted.len();
    }
    out
}

fn build_sanitized_next_edit_context(
    request: &NextEditRequest,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Option<SanitizedNextEditContext> {
    if is_inline_path_excluded(&request.file_path, ignore_rules) {
        return None;
    }

    let mut redacted_secrets = 0usize;
    let (clean_window, w_red) = redact_agent_secrets(&request.document_window);
    redacted_secrets = redacted_secrets.saturating_add(w_red);
    let window_numbered = number_lines(&clean_window, request.window_start_line, MAX_WINDOW_CHARS);

    let mut history_block = String::new();
    for entry in request
        .recent_edits
        .iter()
        .rev()
        .take(MAX_HISTORY_ENTRIES)
        .rev()
    {
        if is_inline_path_excluded(&entry.file_path, ignore_rules) {
            continue;
        }
        let (clean_old, r1) = redact_agent_secrets(&entry.old_text);
        let (clean_new, r2) = redact_agent_secrets(&entry.new_text);
        redacted_secrets = redacted_secrets.saturating_add(r1).saturating_add(r2);
        history_block.push_str(&format!(
            "--- {} (v{}, lines {}-{})\n- {}\n+ {}\n",
            entry.file_path,
            entry.version,
            entry.start_line,
            entry.end_line,
            clean_old.replace('\n', "\\n"),
            clean_new.replace('\n', "\\n"),
        ));
    }

    let mut open_files_block = String::new();
    let mut included_open = 0usize;
    for open in &request.open_files {
        if included_open >= MAX_OPEN_FILE_WINDOWS {
            break;
        }
        if open.file_path.trim().is_empty()
            || open.file_path == request.file_path
            || is_inline_path_excluded(&open.file_path, ignore_rules)
        {
            continue;
        }
        let (clean_open, r_open) = redact_agent_secrets(&open.content);
        redacted_secrets = redacted_secrets.saturating_add(r_open);
        let numbered = number_lines(&clean_open, open.start_line, MAX_OPEN_FILE_CHARS);
        if numbered.trim().is_empty() {
            continue;
        }
        open_files_block.push_str(&format!(
            "<OPEN_FILE path=\"{}\" language=\"{}\" version=\"{}\">\n{}</OPEN_FILE>\n",
            open.file_path, open.language, open.document_version, numbered
        ));
        included_open += 1;
    }

    Some(SanitizedNextEditContext {
        window_numbered,
        history_block,
        open_files_block,
        redacted_secrets,
    })
}

/// Builds the structured system and user prompts for Next-Edit Prediction from recent edit
/// history, active buffer window, and optional other open files.
pub fn build_next_edit_prompt(
    request: &NextEditRequest,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Option<(String, String, usize)> {
    let ctx = build_sanitized_next_edit_context(request, ignore_rules)?;
    let system_prompt = "You are a precise Next-Edit Prediction (NEP) engine embedded in an IDE. \
        Based on the developer's recent edits, predict the SINGLE most likely next code edit \
        (either near the caret in the active file or a matching update in another open file). \
        If no clear follow-up edit is warranted, respond with {\"noEdit\": true}. \
        Otherwise respond ONLY with a valid JSON object:\n\
        {\"targetFilePath\": \"...\", \"startLine\": <1-based int>, \"startColumn\": <1-based int>, \
         \"endLine\": <1-based int>, \"endColumn\": <1-based int>, \"originalText\": \"...\", \
         \"replacementText\": \"...\", \"rationale\": \"short reason\"}. \
        Line and column numbers MUST match the exact numbered lines provided, and originalText MUST \
        exactly match the existing text in that span. Do NOT wrap in markdown prose."
        .to_string();

    let mut user_prompt = format!(
        "<ACTIVE_FILE path=\"{}\" language=\"{}\" version=\"{}\" caret=\"{}:{}\">\n{}</ACTIVE_FILE>\n",
        request.file_path,
        request.language,
        request.document_version,
        request.caret_line,
        request.caret_column,
        ctx.window_numbered,
    );
    if !ctx.history_block.is_empty() {
        user_prompt.push_str(&format!(
            "\n<RECENT_EDITS>\n{}</RECENT_EDITS>\n",
            ctx.history_block
        ));
    }
    if !ctx.open_files_block.is_empty() {
        user_prompt.push_str(&format!(
            "\n<OTHER_OPEN_FILES>\n{}</OTHER_OPEN_FILES>\n",
            ctx.open_files_block
        ));
    }

    Some((system_prompt, user_prompt, ctx.redacted_secrets))
}

/// Parses and validates a raw LLM JSON response into a version-anchored [`NextEditProposal`].
pub fn parse_next_edit_proposal(
    raw_text: &str,
    request: &NextEditRequest,
    provider_label: &str,
    model: &str,
    latency_ms: u64,
) -> Option<NextEditProposal> {
    let json_str = extract_json_object(raw_text)?;
    let val: Value = serde_json::from_str(&json_str).ok()?;
    if val.get("noEdit").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }

    let target_file_path = val
        .get("targetFilePath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&request.file_path)
        .to_string();

    // Resolve target buffer id, expected version, window start line, and window text.
    let (target_buffer_id, expected_version, window_start, window_content) =
        if target_file_path == request.file_path {
            (
                request.buffer_id.clone(),
                request.document_version,
                request.window_start_line.max(1),
                request.document_window.as_str(),
            )
        } else {
            let matched = request
                .open_files
                .iter()
                .find(|f| f.file_path == target_file_path)?;
            (
                matched.buffer_id.clone(),
                matched.document_version,
                matched.start_line.max(1),
                matched.content.as_str(),
            )
        };

    let start_line = val.get("startLine").and_then(Value::as_u64)? as usize;
    let end_line = val
        .get("endLine")
        .and_then(Value::as_u64)
        .unwrap_or(start_line as u64) as usize;
    if start_line == 0 || end_line < start_line {
        return None;
    }

    let lines: Vec<&str> = window_content.lines().collect();
    if start_line < window_start {
        return None;
    }
    let rel_start = start_line - window_start;
    let rel_end = end_line - window_start;
    if rel_end >= lines.len() {
        return None;
    }

    let start_column = val
        .get("startColumn")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).max(1))
        .unwrap_or(1);
    let default_end_col = lines[rel_end].chars().count() + 1;
    let end_column = val
        .get("endColumn")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).max(1))
        .unwrap_or(default_end_col);

    let replacement_text = val
        .get("replacementText")
        .and_then(Value::as_str)?
        .to_string();
    let actual_original =
        extract_lines_slice(&lines, rel_start + 1, start_column, rel_end + 1, end_column)?;

    if let Some(claimed_original) = val.get("originalText").and_then(Value::as_str)
        && !claimed_original.is_empty()
        && claimed_original != actual_original
    {
        return None;
    }

    if actual_original == replacement_text {
        return None;
    }

    let rationale = val
        .get("rationale")
        .and_then(Value::as_str)
        .unwrap_or("Predicted next edit")
        .trim()
        .to_string();

    Some(NextEditProposal {
        proposal_id: format!("ne-{}-v{}", request.request_id, expected_version),
        target_buffer_id,
        target_file_path,
        expected_version,
        start_line,
        start_column,
        end_line,
        end_column,
        original_text: actual_original,
        replacement_text,
        rationale,
        provider_label: provider_label.to_string(),
        model: model.to_string(),
        latency_ms,
    })
}

fn extract_json_object(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let body = if let Some(after_fence) = trimmed.strip_prefix("```") {
        let after_nl = after_fence
            .find('\n')
            .map(|i| &after_fence[i + 1..])
            .unwrap_or(after_fence);
        match after_nl.rfind("```") {
            Some(end) => &after_nl[..end],
            None => after_nl,
        }
    } else {
        trimmed
    };
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end < start {
        return None;
    }
    Some(body[start..=end].to_string())
}

#[derive(Default)]
struct NextEditCoordinatorState {
    in_flight_by_buffer: HashMap<String, (String, CancellationHandle)>,
}

/// Coordinates per-buffer cooperative cancellation for Next-Edit predictions.
#[derive(Default)]
pub struct NextEditCoordinator {
    state: Arc<StdMutex<NextEditCoordinatorState>>,
}

impl NextEditCoordinator {
    pub fn cancel_for_buffer(&self, buffer_id: &str) -> bool {
        if let Ok(mut guard) = self.state.lock()
            && let Some((_, handle)) = guard.in_flight_by_buffer.remove(buffer_id)
        {
            handle.cancel();
            return true;
        }
        false
    }

    /// Runs a Next-Edit prediction against either a specialized local edit model or a fast
    /// cloud HTTP provider, and verifies `current_version_check` afterwards so any edit made
    /// while the request was in flight strictly discards the stale proposal.
    pub async fn predict<V>(
        &self,
        request: &NextEditRequest,
        cloud_provider: Option<(&ApiProviderConfig, Option<&str>)>,
        transport: &AiHttpTransport,
        current_version_check: V,
    ) -> DcResult<NextEditResponse>
    where
        V: Fn(&str) -> Option<u64>,
    {
        let started = Instant::now();
        if request.mode == NextEditMode::Disabled {
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: false,
                stale: false,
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

        let cancel = CancellationHandle::new();
        {
            let mut guard = self.state.lock().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "Next-Edit coordinator lock poisoned")
            })?;
            if let Some((_, prev)) = guard.in_flight_by_buffer.insert(
                buffer_key.clone(),
                (request.request_id.clone(), cancel.clone()),
            ) {
                prev.cancel();
            }
        }
        let _cleanup = NextEditCleanupGuard {
            state: Arc::clone(&self.state),
            buffer_key,
            request_id: request.request_id.clone(),
        };

        let ignore_rules = match request
            .workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
        {
            Some(root) => {
                tokio::task::spawn_blocking(move || AiIgnoreRules::load_from_workspace(&root).ok())
                    .await
                    .ok()
                    .flatten()
            }
            None => None,
        };

        let Some((system_prompt, user_prompt, redacted_secrets)) =
            build_next_edit_prompt(request, ignore_rules.as_ref())
        else {
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: false,
                stale: false,
                excluded_by_ignore: true,
                redacted_secrets: 0,
                latency_ms: started.elapsed().as_millis() as u64,
            });
        };

        let raw_opt = match request.mode {
            NextEditMode::Disabled => None,
            NextEditMode::LocalEditModel => {
                execute_local_next_edit(request, &system_prompt, &user_prompt, transport, &cancel)
                    .await?
            }
            NextEditMode::CloudFastModel => {
                let Some((provider_cfg, api_key)) = cloud_provider else {
                    return Ok(NextEditResponse {
                        request_id: request.request_id.clone(),
                        proposal: None,
                        cancelled: false,
                        stale: false,
                        excluded_by_ignore: false,
                        redacted_secrets,
                        latency_ms: started.elapsed().as_millis() as u64,
                    });
                };
                execute_cloud_next_edit(
                    request,
                    &system_prompt,
                    &user_prompt,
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
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: true,
                stale: false,
                excluded_by_ignore: false,
                redacted_secrets,
                latency_ms: started.elapsed().as_millis() as u64,
            });
        }

        let latency_ms = started.elapsed().as_millis() as u64;
        let Some((raw_text, provider_label, model_name)) = raw_opt else {
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: false,
                stale: false,
                excluded_by_ignore: false,
                redacted_secrets,
                latency_ms,
            });
        };

        let Some(proposal) =
            parse_next_edit_proposal(&raw_text, request, &provider_label, &model_name, latency_ms)
        else {
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: false,
                stale: false,
                excluded_by_ignore: false,
                redacted_secrets,
                latency_ms,
            });
        };

        // Strictly discard stale proposal if the target buffer changed while prediction was running.
        if let Some(live_ver) = current_version_check(&proposal.target_buffer_id)
            && live_ver != proposal.expected_version
        {
            return Ok(NextEditResponse {
                request_id: request.request_id.clone(),
                proposal: None,
                cancelled: false,
                stale: true,
                excluded_by_ignore: false,
                redacted_secrets,
                latency_ms,
            });
        }

        Ok(NextEditResponse {
            request_id: request.request_id.clone(),
            proposal: Some(proposal),
            cancelled: false,
            stale: false,
            excluded_by_ignore: false,
            redacted_secrets,
            latency_ms,
        })
    }
}

struct NextEditCleanupGuard {
    state: Arc<StdMutex<NextEditCoordinatorState>>,
    buffer_key: String,
    request_id: String,
}

impl Drop for NextEditCleanupGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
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

async fn execute_local_next_edit(
    request: &NextEditRequest,
    system_prompt: &str,
    user_prompt: &str,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Option<(String, String, String)>> {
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

    let trimmed = base_url.trim_end_matches('/');
    let is_openai = trimmed.ends_with("/v1") || trimmed.ends_with("/v1/chat/completions");
    let (endpoint, body, provider_label) = if is_openai {
        let ep = if trimmed.ends_with("/v1/chat/completions") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/chat/completions")
        };
        let payload = json!({
            "model": model,
            "temperature": 0.0,
            "max_tokens": 512,
            "stream": false,
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_prompt }
            ]
        });
        (ep, payload, "Local Edit Model (OpenAI-Compatible)")
    } else {
        let ep = format!("{trimmed}/api/chat");
        let payload = json!({
            "model": model,
            "stream": false,
            "options": { "temperature": 0.0, "num_predict": 512 },
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_prompt }
            ]
        });
        (ep, payload, "Local Edit Model (Ollama)")
    };

    let req = transport
        .client()
        .post(&endpoint)
        .timeout(NEXT_EDIT_LOCAL_TIMEOUT)
        .json(&body);

    let send_res = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(None),
        res = req.send() => res,
    };

    let resp = match send_res {
        Ok(r) if r.status().is_redirection() => {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refusing HTTP redirect on local Next-Edit endpoint",
            ));
        }
        Ok(r) if r.status().is_success() => r,
        Ok(_) => return Ok(None),
        Err(err) if err.is_connect() || err.is_timeout() => return Ok(None),
        Err(err) => {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!(
                    "Local Next-Edit HTTP error: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            ));
        }
    };

    let Some(bytes) = read_bounded_response_bytes(
        resp,
        MAX_LOCAL_JSON_RESPONSE_BYTES,
        Some(cancel),
        "Local Next-Edit",
    )
    .await?
    else {
        return Ok(None);
    };
    let val: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Invalid JSON from local Next-Edit server: {err}"),
        )
    })?;

    let text = val
        .pointer("/message/content")
        .or_else(|| val.pointer("/choices/0/message/content"))
        .or_else(|| val.get("response"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some((text, provider_label.to_string(), model)))
}

#[allow(clippy::too_many_arguments)]
async fn execute_cloud_next_edit(
    request: &NextEditRequest,
    system_prompt: &str,
    user_prompt: &str,
    provider_cfg: &ApiProviderConfig,
    api_key: Option<&str>,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Option<(String, String, String)>> {
    let http_cfg = HttpProviderConfig::try_from_for_workflow(provider_cfg, AiWorkflow::NextEdit)?;
    let model = request
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| http_cfg.model());

    let chat_req = AiChatRequest {
        model: model.to_string(),
        system_prompt: Some(system_prompt.to_string()),
        messages: vec![ChatMessage::text(
            "next-edit-1",
            ChatRole::User,
            user_prompt.to_string(),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(512),
        temperature: Some(0.0),
        enable_prompt_caching: false,
        stream: false,
        ..AiChatRequest::default()
    };

    let result = transport
        .complete_chat(&http_cfg, &chat_req, api_key, ignore_rules, cancel)
        .await?;
    if result.cancelled || result.text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some((
        result.text,
        provider_cfg.label.clone(),
        model.to_string(),
    )))
}
