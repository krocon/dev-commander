use super::{CLI_CHAT_TIMEOUT, resolve_cli_binary};
use crate::agent::AiIgnoreRules;
use crate::models::{
    AiStreamChunk, AiUsageMetrics, ApiProviderConfig, ChatRole, redact_secrets_in_text,
};
use crate::providers::{AiChatRequest, estimate_cost_usd};
use crate::transport::{AiStreamResult, CancellationHandle, sanitize_chat_request};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// Composes `(append_system_prompt, stdin_prompt)` from a sanitized [`AiChatRequest`].
pub fn build_claude_cli_prompts(request: &AiChatRequest) -> (Option<String>, String) {
    let mut system_parts = Vec::new();
    if let Some(sys) = request.composed_system_prompt() {
        system_parts.push(sys);
    }

    let mut conversation = Vec::new();
    for msg in &request.messages {
        match msg.role {
            ChatRole::System => {
                if !msg.content.trim().is_empty() {
                    system_parts.push(msg.content.trim().to_string());
                }
            }
            ChatRole::User | ChatRole::Assistant => {
                conversation.push(msg);
            }
        }
    }

    let append_system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };

    let user_prompt = if conversation.len() == 1 && conversation[0].role == ChatRole::User {
        conversation[0].content.clone()
    } else {
        let mut lines = Vec::new();
        for msg in conversation {
            let label = match msg.role {
                ChatRole::User => "User",
                ChatRole::Assistant => "Assistant",
                ChatRole::System => "System",
            };
            lines.push(format!("{label}:\n{}", msg.content));
        }
        lines.join("\n\n")
    };

    (append_system, user_prompt)
}

/// Parsed NDJSON event emitted by `claude -p --output-format stream-json --verbose --include-partial-messages`.
#[derive(Debug, Clone, PartialEq)]
pub enum ClaudeStreamEvent {
    MessageStart,
    Delta {
        text: String,
    },
    AssistantMessage {
        text: String,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        total_cost_usd: Option<f64>,
        stop_reason: Option<String>,
    },
}

fn extract_usage_tokens(val: &Value) -> (Option<u64>, Option<u64>) {
    let Some(usage) = val.get("usage") else {
        return (None, None);
    };
    let input = usage.get("input_tokens").and_then(Value::as_u64);
    let output = usage.get("output_tokens").and_then(Value::as_u64);
    (input, output)
}

/// Parses a single NDJSON line from Claude Code's `stream-json` stdout.
pub fn parse_claude_stream_json_line(line: &str) -> Option<ClaudeStreamEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let event_type = val.get("type").and_then(Value::as_str)?;

    match event_type {
        "stream_event" => {
            let inner = val.get("event")?;
            let inner_type = inner.get("type").and_then(Value::as_str)?;
            if inner_type == "message_start" {
                return Some(ClaudeStreamEvent::MessageStart);
            }
            if inner_type == "content_block_delta" {
                let delta = inner.get("delta")?;
                if delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                    let text = delta.get("text").and_then(Value::as_str)?;
                    if !text.is_empty() {
                        return Some(ClaudeStreamEvent::Delta {
                            text: text.to_string(),
                        });
                    }
                }
            }
            None
        }
        "assistant" => {
            let message = val.get("message")?;
            let (input_tokens, output_tokens) = extract_usage_tokens(message);
            let mut text = String::new();
            if let Some(blocks) = message.get("content").and_then(Value::as_array) {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("text")
                        && let Some(t) = block.get("text").and_then(Value::as_str)
                    {
                        text.push_str(t);
                    }
                }
            }
            if text.is_empty() && input_tokens.is_none() && output_tokens.is_none() {
                None
            } else {
                Some(ClaudeStreamEvent::AssistantMessage {
                    text,
                    input_tokens,
                    output_tokens,
                })
            }
        }
        "result" => {
            let is_error = val
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || val.get("subtype").and_then(Value::as_str) == Some("error");
            let text = val
                .get("result")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let (input_tokens, output_tokens) = extract_usage_tokens(&val);
            let total_cost_usd = val.get("total_cost_usd").and_then(Value::as_f64);
            let stop_reason = val
                .get("stop_reason")
                .or_else(|| val.get("subtype"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(ClaudeStreamEvent::Result {
                text,
                is_error,
                input_tokens,
                output_tokens,
                total_cost_usd,
                stop_reason,
            })
        }
        _ => None,
    }
}

/// Builds the CLI arguments for `claude -p` streaming invocations.
///
/// When `allow_read_tools` is `true`, Claude Code gets safe read-only workspace inspection tools
/// (`Read`, `Glob`, `Grep`) under `--permission-mode plan` so it can look up code in the repo
/// without ever editing files or prompting for permission.
/// When `allow_read_tools` is `false`, tools are disabled (`--tools ""`) and `--system-prompt`
/// replaces Claude Code's agentic prompt so the model never hallucinates `<invoke>` XML blocks.
pub fn build_claude_cli_args(
    model: &str,
    system_prompt: Option<&str>,
    allow_read_tools: bool,
) -> Vec<String> {
    let mut args = vec![
        "-p".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--include-partial-messages".to_string(),
        "--no-session-persistence".to_string(),
    ];

    if allow_read_tools {
        args.extend([
            "--tools".to_string(),
            "Read,Glob,Grep".to_string(),
            "--allowedTools".to_string(),
            "Read,Glob,Grep".to_string(),
            "--permission-mode".to_string(),
            "plan".to_string(),
        ]);
    } else {
        args.extend(["--tools".to_string(), String::new()]);
    }

    if !model.trim().is_empty() {
        args.extend(["--model".to_string(), model.trim().to_string()]);
    }

    let trimmed_sys = system_prompt.map(str::trim).filter(|s| !s.is_empty());
    if allow_read_tools {
        if let Some(sys) = trimmed_sys {
            args.extend(["--append-system-prompt".to_string(), sys.to_string()]);
        }
    } else {
        let effective_sys = trimmed_sys
            .unwrap_or("You are Dev Commander AI, a concise software engineering assistant.");
        args.extend(["--system-prompt".to_string(), effective_sys.to_string()]);
    }

    args
}

/// Streams a chat completion through the locally authenticated `claude` CLI using NDJSON output.
/// Automatically enables read-only workspace tools (`Read`, `Glob`, `Grep`) when `workspace_root`
/// is an existing directory.
pub async fn stream_claude_cli_chat<F>(
    config: &ApiProviderConfig,
    request: &AiChatRequest,
    workspace_root: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    cancel: &CancellationHandle,
    on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let allow_read_tools = workspace_root.is_some_and(Path::is_dir);
    stream_claude_cli_chat_with_options(
        config,
        request,
        workspace_root,
        ignore_rules,
        allow_read_tools,
        cancel,
        on_chunk,
    )
    .await
}

/// Streams a chat completion through the locally authenticated `claude` CLI with explicit control
/// over whether read-only workspace inspection tools (`Read`, `Glob`, `Grep`) are enabled.
pub async fn stream_claude_cli_chat_with_options<F>(
    config: &ApiProviderConfig,
    request: &AiChatRequest,
    workspace_root: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    allow_read_tools: bool,
    cancel: &CancellationHandle,
    mut on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let Some(binary) = resolve_cli_binary("claude") else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "Claude Code CLI (`claude`) was not found on PATH. Install it from https://claude.ai/code",
        ));
    };

    let (sanitized, sanitization) = sanitize_chat_request(request, ignore_rules);
    let (system_prompt, user_prompt) = build_claude_cli_prompts(&sanitized);
    if user_prompt.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Chat prompt must not be empty",
        ));
    }

    let model = if sanitized.model.trim().is_empty() {
        config.model.trim()
    } else {
        sanitized.model.trim()
    };

    let cli_args = build_claude_cli_args(model, system_prompt.as_deref(), allow_read_tools);
    let mut cmd = Command::new(&binary);
    cmd.args(&cli_args);
    if let Some(root) = workspace_root
        && root.is_dir()
    {
        cmd.current_dir(root);
    }
    cmd.env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to launch Claude Code CLI: {err}"),
        )
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(user_prompt.as_bytes())
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to pipe prompt to Claude Code CLI: {err}"),
                )
            })?;
        let _ = stdin.shutdown().await;
    }

    let stdout = child.stdout.take().ok_or_else(|| {
        DcError::new(
            DcErrorCode::Internal,
            "Claude Code CLI stdout handle missing",
        )
    })?;
    let mut stderr_pipe = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut assembled = String::new();
    let mut emitted_partial_in_turn = false;
    let mut needs_turn_separator = false;
    let mut usage = AiUsageMetrics::default();
    let mut finish_reason: Option<String> = None;
    let mut result_error: Option<String> = None;
    let mut cancelled = false;
    let deadline = tokio::time::Instant::now() + CLI_CHAT_TIMEOUT;

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                cancelled = true;
                let _ = child.kill().await;
                break;
            }
            _ = tokio::time::sleep_until(deadline) => {
                let _ = child.kill().await;
                return Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "Claude Code CLI timed out while waiting for a response",
                ));
            }
            next = lines.next_line() => {
                match next {
                    Ok(Some(line)) => {
                        if let Some(event) = parse_claude_stream_json_line(&line) {
                            match event {
                                ClaudeStreamEvent::MessageStart => {
                                    emitted_partial_in_turn = false;
                                    if !assembled.is_empty() {
                                        needs_turn_separator = true;
                                    }
                                }
                                ClaudeStreamEvent::Delta { text } => {
                                    emitted_partial_in_turn = true;
                                    let out = if needs_turn_separator && !assembled.ends_with("\n\n") {
                                        needs_turn_separator = false;
                                        if assembled.ends_with('\n') {
                                            format!("\n{text}")
                                        } else {
                                            format!("\n\n{text}")
                                        }
                                    } else {
                                        needs_turn_separator = false;
                                        text
                                    };
                                    assembled.push_str(&out);
        on_chunk(AiStreamChunk {
            delta_text: out,
            ..AiStreamChunk::default()
        });
                                }
                                ClaudeStreamEvent::AssistantMessage {
                                    text,
                                    input_tokens,
                                    output_tokens,
                                } => {
                                    if input_tokens.is_some() {
                                        usage.input_tokens = input_tokens;
                                    }
                                    if output_tokens.is_some() {
                                        usage.output_tokens = output_tokens;
                                    }
                                    if !emitted_partial_in_turn && !text.is_empty() {
                                        let out = if needs_turn_separator && !assembled.ends_with("\n\n") {
                                            needs_turn_separator = false;
                                            if assembled.ends_with('\n') {
                                                format!("\n{text}")
                                            } else {
                                                format!("\n\n{text}")
                                            }
                                        } else {
                                            needs_turn_separator = false;
                                            text
                                        };
                                        assembled.push_str(&out);
                                        on_chunk(AiStreamChunk {
                                            delta_text: out,
                                            ..AiStreamChunk::default()
                                        });
                                    }
                                }
                                ClaudeStreamEvent::Result {
                                    text,
                                    is_error,
                                    input_tokens,
                                    output_tokens,
                                    total_cost_usd,
                                    stop_reason,
                                } => {
                                    if input_tokens.is_some() {
                                        usage.input_tokens = input_tokens;
                                    }
                                    if output_tokens.is_some() {
                                        usage.output_tokens = output_tokens;
                                    }
                                    if total_cost_usd.is_some() {
                                        usage.estimated_cost_usd = total_cost_usd;
                                    }
                                    if stop_reason.is_some() {
                                        finish_reason = stop_reason;
                                    }
                                    if is_error {
                                        result_error = text.or_else(|| {
                                            Some("Claude Code returned an error".to_string())
                                        });
                                    } else if assembled.is_empty()
                                        && let Some(full) = text
                                        && !full.is_empty()
                                    {
                                        assembled.push_str(&full);
                                        on_chunk(AiStreamChunk {
                                            delta_text: full,
                                            ..AiStreamChunk::default()
                                        });
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = child.kill().await;
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!("Failed reading Claude Code stream: {err}"),
                        ));
                    }
                }
            }
        }
    }

    let exit_status = child.wait().await.ok();
    let stderr = stderr_task.await.unwrap_or_default();

    if cancelled {
        on_chunk(AiStreamChunk {
            done: true,
            finish_reason: Some("cancelled".to_string()),
            ..AiStreamChunk::default()
        });
        return Ok(AiStreamResult {
            text: assembled,
            thinking_text: String::new(),
            content_blocks: Vec::new(),
            finish_reason: Some("cancelled".to_string()),
            usage,
            excluded_by_ignore: sanitization.excluded_by_ignore,
            redacted_secrets: sanitization.redacted_secrets,
            cancelled: true,
        });
    }

    if let Some(err_text) = result_error {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            redact_secrets_in_text(&err_text),
        ));
    }

    if let Some(status) = exit_status
        && !status.success()
        && assembled.is_empty()
    {
        let err_detail = if !stderr.trim().is_empty() {
            redact_secrets_in_text(stderr.trim())
        } else {
            format!("Claude Code exited with status {status}. Run Sign in with Claude if needed.")
        };
        return Err(DcError::new(DcErrorCode::PermissionDenied, err_detail));
    }

    usage.total_tokens = match (usage.input_tokens, usage.output_tokens) {
        (Some(i), Some(o)) => Some(i.saturating_add(o)),
        (Some(i), None) => Some(i),
        (None, Some(o)) => Some(o),
        (None, None) => None,
    };
    if usage.estimated_cost_usd.is_none() {
        usage.estimated_cost_usd =
            estimate_cost_usd(model, usage.input_tokens, usage.output_tokens);
    }
    usage.cost_known = usage.estimated_cost_usd.is_some();
    let final_reason = finish_reason.or_else(|| Some("stop".to_string()));
    on_chunk(AiStreamChunk {
        done: true,
        finish_reason: final_reason.clone(),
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

    Ok(AiStreamResult {
        text: assembled,
        thinking_text: String::new(),
        content_blocks: Vec::new(),
        finish_reason: final_reason,
        usage,
        excluded_by_ignore: sanitization.excluded_by_ignore,
        redacted_secrets: sanitization.redacted_secrets,
        cancelled: false,
    })
}
