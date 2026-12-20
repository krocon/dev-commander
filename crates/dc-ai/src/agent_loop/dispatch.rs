use super::helpers::{build_change_set, truncate_inline};
use super::plan_budget::{handle_propose_memory_tool, handle_submit_plan_tool};
use super::read_tools::execute_read_only_tool_call;
use super::state::AgentLoopState;
use super::{AgentLoopV2Context, AgentLoopV2Request, next_transcript_id};
use crate::agent::{
    AgentEvent, AgentToolCall, AgentToolKind, AiFilePatch, estimate_tokens, redact_agent_secrets,
};
use crate::agent_session::{AgentMode, AgentTranscriptEntry, AgentTranscriptKind, now_epoch_ms};
use crate::agent_tools::{
    AgentToolHost, format_command_approval_preview, format_unified_diff_preview,
    map_tool_name_to_kind, normalize_rel_path, parse_line_col_args, truncate_tool_output,
};
use crate::models::{ChatContentBlock, LlmToolCallRequest};
use crate::sandbox::BackgroundJobManager;
use futures_util::future::join_all;
use serde_json::Value;

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_parallel_read_batch<F>(
    state: &mut AgentLoopState,
    req: &AgentLoopV2Request,
    ctx: &AgentLoopV2Context<'_>,
    tool_host: &dyn AgentToolHost,
    bg_jobs: &BackgroundJobManager,
    batch: &[LlmToolCallRequest],
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) where
    F: FnMut(AgentEvent) + Send,
{
    // Emit ToolCallStarted for every call in the parallel batch.
    for call_req in batch {
        let tool_kind = map_tool_name_to_kind(&call_req.name);
        state.emit(
            AgentEvent::ToolCallStarted {
                call: AgentToolCall {
                    id: call_req.id.clone(),
                    tool: tool_kind,
                    arguments: call_req.arguments.clone(),
                    approved: true,
                    blocked_reason: None,
                    output_preview: None,
                    approval_preview: None,
                },
            },
            emit,
        );
    }

    // Execute all read calls in this batch concurrently!
    let staged_snapshot = state.staged_patches.clone();
    let remaining_budget_tokens = state
        .budget_cfg
        .max_tokens
        .saturating_sub(state.total_tokens_sum);
    let remaining_budget_cost = state
        .budget_cfg
        .max_cost_usd
        .map(|max_c| (max_c - state.total_cost).max(0.0));

    // Emit SubagentStarted immediately BEFORE launching concurrent futures so the UI
    // reflects active child subagents in real time rather than only after completion.
    for call_req in batch {
        if call_req.name == "task" {
            let sub_prompt = call_req
                .arguments
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            state.emit(
                AgentEvent::SubagentStarted {
                    call_id: call_req.id.clone(),
                    prompt: sub_prompt,
                },
                emit,
            );
        }
    }

    let futs = batch.iter().map(|call_req| {
        execute_read_only_tool_call(
            call_req,
            ctx.engine,
            &staged_snapshot,
            ctx.index_db_path,
            req.embed_config.as_ref(),
            req.embed_api_key.as_deref(),
            tool_host,
            bg_jobs,
            ctx.provider_config,
            ctx.api_key,
            ctx.transport,
            ctx.cancel,
            req.subagent_depth,
            remaining_budget_tokens,
            remaining_budget_cost,
        )
    });

    let batch_outcomes = join_all(futs).await;

    for (call_req, outcome) in batch.iter().zip(batch_outcomes) {
        let tool_kind = map_tool_name_to_kind(&call_req.name);
        state.excluded_by_ignore = state.excluded_by_ignore.saturating_add(outcome.ignored);
        state.redacted_secrets = state.redacted_secrets.saturating_add(outcome.redactions);
        if let Some(rel) = outcome.touched_path {
            state.touched_files.insert(rel);
        }
        if let Some(sub_usage) = outcome.subagent_usage {
            state.total_input = state
                .total_input
                .saturating_add(sub_usage.input_tokens.unwrap_or(0));
            state.total_output = state
                .total_output
                .saturating_add(sub_usage.output_tokens.unwrap_or(0));
            state.total_tokens_sum = state
                .total_tokens_sum
                .saturating_add(sub_usage.total_tokens.unwrap_or(0));
            if let Some(c) = sub_usage.estimated_cost_usd {
                state.total_cost += c;
                state.has_cost = true;
            }
        }

        match outcome.result {
            Ok(out) => {
                let preview: String = out.chars().take(240).collect();
                if call_req.name == "task" {
                    state.emit(
                        AgentEvent::SubagentCompleted {
                            call_id: call_req.id.clone(),
                            summary: preview.clone(),
                        },
                        emit,
                    );
                }
                let record = AgentToolCall {
                    id: call_req.id.clone(),
                    tool: tool_kind,
                    arguments: call_req.arguments.clone(),
                    approved: true,
                    blocked_reason: None,
                    output_preview: Some(preview.clone()),
                    approval_preview: None,
                };
                state.all_tool_calls.push(record.clone());
                state.emit(AgentEvent::ToolCallCompleted { call: record }, emit);
                state.transcript.push(AgentTranscriptEntry {
                    id: next_transcript_id("tool"),
                    kind: if call_req.name == "task" {
                        AgentTranscriptKind::Subagent
                    } else {
                        AgentTranscriptKind::ToolCall
                    },
                    timestamp_ms: now_epoch_ms(),
                    text: format!("Executed {}", call_req.name),
                    tool_name: Some(call_req.name.clone()),
                    call_id: Some(call_req.id.clone()),
                    status: Some("completed".to_string()),
                    checkpoint_id: None,
                    arguments_preview: Some(truncate_inline(&call_req.arguments.to_string(), 220)),
                    output_preview: Some(preview),
                });
                state.estimated_used_tokens = state
                    .estimated_used_tokens
                    .saturating_add(estimate_tokens(&out));
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: out,
                    is_error: false,
                });
            }
            Err(err_msg) => {
                let record = AgentToolCall {
                    id: call_req.id.clone(),
                    tool: tool_kind,
                    arguments: call_req.arguments.clone(),
                    approved: true,
                    blocked_reason: Some(err_msg.clone()),
                    output_preview: Some(err_msg.clone()),
                    approval_preview: None,
                };
                state.all_tool_calls.push(record);
                state.emit(
                    AgentEvent::ToolCallBlocked {
                        call_id: call_req.id.clone(),
                        tool: tool_kind,
                        reason: err_msg.clone(),
                    },
                    emit,
                );
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: err_msg,
                    is_error: true,
                });
            }
        }
    }
}

/// Executes a single serial tool call. Returns `true` if the user rejected a submitted plan.
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_serial_tool_call<F>(
    state: &mut AgentLoopState,
    req: &AgentLoopV2Request,
    ctx: &AgentLoopV2Context<'_>,
    tool_host: &dyn AgentToolHost,
    bg_jobs: &BackgroundJobManager,
    mcp_tool_map: &[(String, String, String)],
    call_req: &LlmToolCallRequest,
    system_tokens: usize,
    tool_tokens: usize,
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) -> bool
where
    F: FnMut(AgentEvent) + Send,
{
    let tool_kind = map_tool_name_to_kind(&call_req.name);

    // Plan-Mode / Read-only subagent HARD BLOCK on any mutating or exec tool!
    if (state.current_mode == AgentMode::Plan || req.read_only_subagent)
        && tool_kind.is_mutating_or_exec()
    {
        let reason = format!(
            "Tool '{}' is blocked in Plan Mode (read-only). Submit a plan via submit_plan and wait for user approval before modifying files or running commands.",
            call_req.name
        );
        state.blocked_tools.push(tool_kind);
        state.emit(
            AgentEvent::ToolCallBlocked {
                call_id: call_req.id.clone(),
                tool: tool_kind,
                reason: reason.clone(),
            },
            emit,
        );
        tool_result_blocks.push(ChatContentBlock::ToolResult {
            tool_use_id: call_req.id.clone(),
            tool_name: Some(call_req.name.clone()),
            content: reason,
            is_error: true,
        });
        return false;
    }

    // Special non-writing control tool: `propose_memory` (NEVER writes to disk; requires user confirmation!)
    if call_req.name == "propose_memory" {
        handle_propose_memory_tool(state, call_req, tool_result_blocks, emit);
        return false;
    }

    // Special control tool: `submit_plan`
    if call_req.name == "submit_plan" {
        return handle_submit_plan_tool(
            state,
            req,
            ctx,
            call_req,
            system_tokens,
            tool_tokens,
            tool_result_blocks,
            emit,
        )
        .await;
    }

    // 2a. Unconditional Workspace Trust gate.
    if !ctx.engine.workspace_trusted() && tool_kind.requires_workspace_trust() {
        let reason = format!(
            "Tool '{}' is blocked in Restricted Mode because the workspace is untrusted.",
            call_req.name
        );
        state.blocked_tools.push(tool_kind);
        state.emit(
            AgentEvent::ToolCallBlocked {
                call_id: call_req.id.clone(),
                tool: tool_kind,
                reason: reason.clone(),
            },
            emit,
        );
        tool_result_blocks.push(ChatContentBlock::ToolResult {
            tool_use_id: call_req.id.clone(),
            tool_name: Some(call_req.name.clone()),
            content: reason,
            is_error: true,
        });
        return false;
    }

    // 2b. Pre-compute concrete diff/command preview BEFORE approval gate.
    let (approval_preview, prepared_edit_patches) = match prepare_serial_tool_preview(
        state,
        ctx,
        tool_host,
        call_req,
        tool_kind,
        tool_result_blocks,
        emit,
    )
    .await
    {
        Some(res) => res,
        None => return false,
    };

    let mut call_record = AgentToolCall {
        id: call_req.id.clone(),
        tool: tool_kind,
        arguments: call_req.arguments.clone(),
        approved: false,
        blocked_reason: None,
        output_preview: None,
        approval_preview: approval_preview.clone(),
    };

    // 2c. Approval Policy Gate (`ask` / `allowlist` / `auto` + OS sandbox invariant from 009).
    let auth_check = if call_req.name == "run_command" {
        let program = call_req
            .arguments
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let args: Vec<String> = call_req
            .arguments
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        ctx.engine.authorize_command(program, &args, false)
    } else {
        ctx.engine.authorize_tool(tool_kind, false)
    };

    let approved = match auth_check {
        Ok(()) => {
            state.emit(
                AgentEvent::ToolCallStarted {
                    call: call_record.clone(),
                },
                emit,
            );
            true
        }
        Err(_) => {
            state.emit(
                AgentEvent::ToolCallRequested {
                    call: call_record.clone(),
                },
                emit,
            );
            if let Some(cb) = ctx.tool_approver {
                tokio::select! {
                    biased;
                    _ = ctx.cancel.cancelled() => false,
                    ans = cb(call_record.clone()) => ans,
                }
            } else {
                false
            }
        }
    };

    if !approved {
        let reason = format!("Tool '{}' was not approved by user.", call_req.name);
        state.blocked_tools.push(tool_kind);
        call_record.blocked_reason = Some(reason.clone());
        state.all_tool_calls.push(call_record);
        state.emit(
            AgentEvent::ToolCallBlocked {
                call_id: call_req.id.clone(),
                tool: tool_kind,
                reason: reason.clone(),
            },
            emit,
        );
        tool_result_blocks.push(ChatContentBlock::ToolResult {
            tool_use_id: call_req.id.clone(),
            tool_name: Some(call_req.name.clone()),
            content: reason,
            is_error: true,
        });
        return false;
    }

    call_record.approved = true;

    // 2d. Execute approved serial tool!
    let tool_output: Result<String, String> =
        if let Some((patches_vec, summary_msg)) = prepared_edit_patches {
            for patch in patches_vec {
                state.touched_files.insert(patch.file_path.clone());
                state.staged_patches.insert(patch.file_path.clone(), patch);
            }
            let cs = build_change_set(
                &state.session_title,
                state.turns_completed,
                &state.staged_patches,
            );
            state.emit(AgentEvent::ChangeSetProposed { change_set: cs }, emit);
            Ok(summary_msg)
        } else {
            match call_req.name.as_str() {
                "run_command" | "stop_command" => {
                    crate::remote_tools::execute_command_or_remote(
                        tool_host,
                        ctx.engine,
                        bg_jobs,
                        &call_req.name,
                        &call_req.arguments,
                    )
                    .await
                }
                "run_tests" => {
                    let parsed = crate::agent_test_args::parse_run_tests_tool_args(
                        &call_req.arguments,
                        &state.touched_files,
                    );
                    tool_host
                        .run_tests(
                            ctx.engine.workspace_root(),
                            &parsed.as_borrowed(),
                            ctx.cancel,
                        )
                        .await
                        .map(|s| truncate_tool_output(&redact_agent_secrets(&s).0))
                }
                other => {
                    if let (Some(mgr), Some((_, server_id, tool_name))) = (
                        ctx.mcp_manager,
                        mcp_tool_map.iter().find(|(exposed, _, _)| exposed == other),
                    ) {
                        match mgr
                            .call_tool(server_id, tool_name, call_req.arguments.clone())
                            .await
                        {
                            Ok(res) => Ok(truncate_tool_output(
                                &redact_agent_secrets(&res.content_text).0,
                            )),
                            Err(e) => Err(e.message),
                        }
                    } else {
                        Err(format!("Unknown agent tool: {other}"))
                    }
                }
            }
        };

    match tool_output {
        Ok(out) => {
            let preview: String = out.chars().take(240).collect();
            call_record.output_preview = Some(preview.clone());
            state.all_tool_calls.push(call_record.clone());
            state.emit(AgentEvent::ToolCallCompleted { call: call_record }, emit);
            state.transcript.push(AgentTranscriptEntry {
                id: next_transcript_id("tool"),
                kind: AgentTranscriptKind::ToolCall,
                timestamp_ms: now_epoch_ms(),
                text: format!("Executed {}", call_req.name),
                tool_name: Some(call_req.name.clone()),
                call_id: Some(call_req.id.clone()),
                status: Some("completed".to_string()),
                checkpoint_id: None,
                arguments_preview: approval_preview
                    .or_else(|| Some(truncate_inline(&call_req.arguments.to_string(), 220))),
                output_preview: Some(preview),
            });
            state.estimated_used_tokens = state
                .estimated_used_tokens
                .saturating_add(estimate_tokens(&out));
            tool_result_blocks.push(ChatContentBlock::ToolResult {
                tool_use_id: call_req.id.clone(),
                tool_name: Some(call_req.name.clone()),
                content: out,
                is_error: false,
            });
        }
        Err(err_msg) => {
            call_record.blocked_reason = Some(err_msg.clone());
            state.all_tool_calls.push(call_record);
            state.emit(
                AgentEvent::ToolCallBlocked {
                    call_id: call_req.id.clone(),
                    tool: tool_kind,
                    reason: err_msg.clone(),
                },
                emit,
            );
            tool_result_blocks.push(ChatContentBlock::ToolResult {
                tool_use_id: call_req.id.clone(),
                tool_name: Some(call_req.name.clone()),
                content: err_msg,
                is_error: true,
            });
        }
    }

    false
}

type PreparedPreview = (Option<String>, Option<(Vec<AiFilePatch>, String)>);

async fn prepare_serial_tool_preview<F>(
    state: &mut AgentLoopState,
    ctx: &AgentLoopV2Context<'_>,
    tool_host: &dyn AgentToolHost,
    call_req: &LlmToolCallRequest,
    tool_kind: AgentToolKind,
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) -> Option<PreparedPreview>
where
    F: FnMut(AgentEvent) + Send,
{
    let mut prepared_edit_patches: Option<(Vec<AiFilePatch>, String)> = None;
    let approval_preview: Option<String> = match call_req.name.as_str() {
        "edit_file" => {
            match crate::remote_tools::prepare_edit_file_or_remote(
                tool_host,
                ctx.engine,
                &state.staged_patches,
                &call_req.arguments,
            )
            .await
            {
                Ok(prep) => {
                    let preview = prep.diff_preview.clone();
                    prepared_edit_patches = Some((vec![prep.patch], prep.summary_msg));
                    Some(preview)
                }
                Err(err_msg) => {
                    record_prepare_error(
                        state,
                        call_req,
                        tool_kind,
                        err_msg,
                        false,
                        tool_result_blocks,
                        emit,
                    );
                    return None;
                }
            }
        }
        "write_file" => {
            match crate::remote_tools::prepare_write_file_or_remote(
                tool_host,
                ctx.engine,
                &state.staged_patches,
                &call_req.arguments,
            )
            .await
            {
                Ok(prep) => {
                    let preview = prep.diff_preview.clone();
                    prepared_edit_patches = Some((vec![prep.patch], prep.summary_msg));
                    Some(preview)
                }
                Err(err_msg) => {
                    record_prepare_error(
                        state,
                        call_req,
                        tool_kind,
                        err_msg,
                        false,
                        tool_result_blocks,
                        emit,
                    );
                    return None;
                }
            }
        }
        "propose_edit" => match crate::remote_tools::prepare_legacy_propose_edit_or_remote(
            ctx.tool_host,
            ctx.engine,
            &call_req.arguments,
        )
        .await
        {
            Ok((patch, diff_preview, summary_msg)) => {
                prepared_edit_patches = Some((vec![patch], summary_msg));
                Some(diff_preview)
            }
            Err(err_msg) => {
                record_prepare_error(
                    state,
                    call_req,
                    tool_kind,
                    err_msg,
                    false,
                    tool_result_blocks,
                    emit,
                );
                return None;
            }
        },
        "rename_symbol" => {
            let parsed = parse_line_col_args(&call_req.arguments);
            let new_name = call_req
                .arguments
                .get("new_name")
                .or_else(|| call_req.arguments.get("newName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            match parsed {
                Ok((rel_path, line, col)) if !new_name.is_empty() => {
                    if ctx.engine.is_path_ignored(&rel_path) {
                        state.excluded_by_ignore = state.excluded_by_ignore.saturating_add(1);
                        let msg = format!(
                            "Refusing rename_symbol on file excluded by .dcaiignore / .aiignore: {rel_path}"
                        );
                        record_prepare_error(
                            state,
                            call_req,
                            tool_kind,
                            msg,
                            true,
                            tool_result_blocks,
                            emit,
                        );
                        return None;
                    }
                    match tool_host
                        .rename_symbol(ctx.engine.workspace_root(), &rel_path, line, col, new_name)
                        .await
                    {
                        Ok(edits) if !edits.is_empty() => {
                            let mut patches_vec = Vec::with_capacity(edits.len());
                            let mut previews = Vec::with_capacity(edits.len());
                            for edit in edits {
                                let norm = normalize_rel_path(&edit.file_path);
                                if ctx.engine.is_path_ignored(&norm) {
                                    state.excluded_by_ignore =
                                        state.excluded_by_ignore.saturating_add(1);
                                    continue;
                                }
                                let patch = AiFilePatch::from_contents(
                                    norm,
                                    edit.original_content,
                                    edit.proposed_content,
                                );
                                previews.push(format_unified_diff_preview(&patch));
                                patches_vec.push(patch);
                            }
                            if patches_vec.is_empty() {
                                let msg =
                                    "rename_symbol produced no editable non-ignored file changes."
                                        .to_string();
                                record_prepare_error(
                                    state,
                                    call_req,
                                    tool_kind,
                                    msg,
                                    true,
                                    tool_result_blocks,
                                    emit,
                                );
                                return None;
                            }
                            let summary_msg = format!(
                                "Staged LSP rename to '{new_name}' across {} file(s) in Diff Review queue",
                                patches_vec.len()
                            );
                            let combined_preview = previews.join("\n");
                            prepared_edit_patches = Some((patches_vec, summary_msg));
                            Some(combined_preview)
                        }
                        Ok(_) => {
                            let msg = "rename_symbol returned no workspace edits.".to_string();
                            record_prepare_error(
                                state,
                                call_req,
                                tool_kind,
                                msg,
                                true,
                                tool_result_blocks,
                                emit,
                            );
                            return None;
                        }
                        Err(err_msg) => {
                            record_prepare_error(
                                state,
                                call_req,
                                tool_kind,
                                err_msg,
                                true,
                                tool_result_blocks,
                                emit,
                            );
                            return None;
                        }
                    }
                }
                Ok(_) => {
                    let msg = "rename_symbol requires a non-empty new_name".to_string();
                    record_prepare_error(
                        state,
                        call_req,
                        tool_kind,
                        msg,
                        true,
                        tool_result_blocks,
                        emit,
                    );
                    return None;
                }
                Err(err_msg) => {
                    record_prepare_error(
                        state,
                        call_req,
                        tool_kind,
                        err_msg,
                        true,
                        tool_result_blocks,
                        emit,
                    );
                    return None;
                }
            }
        }
        "run_command" => {
            let program = call_req
                .arguments
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let args: Vec<String> = call_req
                .arguments
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let background = call_req
                .arguments
                .get("background")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(format_command_approval_preview(
                program,
                &args,
                background,
                &ctx.engine.sandbox_status().label,
            ))
        }
        "run_tests" => {
            let filter = call_req
                .arguments
                .get("filter")
                .and_then(Value::as_str)
                .unwrap_or("*");
            let file_p = call_req
                .arguments
                .get("file_path")
                .or_else(|| call_req.arguments.get("filePath"))
                .and_then(Value::as_str)
                .unwrap_or("(workspace)");
            Some(format!("dc-test run: file={file_p} filter={filter}"))
        }
        _ => Some(truncate_inline(&call_req.arguments.to_string(), 500)),
    };

    Some((approval_preview, prepared_edit_patches))
}

fn record_prepare_error<F>(
    state: &mut AgentLoopState,
    call_req: &LlmToolCallRequest,
    tool_kind: AgentToolKind,
    err_msg: String,
    push_tool_call: bool,
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) where
    F: FnMut(AgentEvent) + Send,
{
    state.emit(
        AgentEvent::ToolCallBlocked {
            call_id: call_req.id.clone(),
            tool: tool_kind,
            reason: err_msg.clone(),
        },
        emit,
    );
    if push_tool_call {
        state.all_tool_calls.push(AgentToolCall {
            id: call_req.id.clone(),
            tool: tool_kind,
            arguments: call_req.arguments.clone(),
            approved: false,
            blocked_reason: Some(err_msg.clone()),
            output_preview: None,
            approval_preview: None,
        });
    }
    tool_result_blocks.push(ChatContentBlock::ToolResult {
        tool_use_id: call_req.id.clone(),
        tool_name: Some(call_req.name.clone()),
        content: err_msg,
        is_error: true,
    });
}
