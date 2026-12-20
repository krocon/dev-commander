use super::helpers::{
    derive_plan_steps_from_text, estimate_messages_tokens, format_plan_approval_message,
    parse_submitted_plan, truncate_inline,
};
use super::state::AgentLoopState;
use super::{AgentLoopV2Context, AgentLoopV2Request, next_transcript_id};
use crate::agent::{AgentEvent, AgentToolCall, AgentToolKind, redact_agent_secrets};
use crate::agent_session::{
    AgentBudgetDecision, AgentBudgetStatus, AgentMode, AgentPlanDecision, AgentPlanState,
    AgentSessionStatus, AgentTranscriptEntry, AgentTranscriptKind, now_epoch_ms,
};
use crate::models::{ChatContentBlock, ChatMessage, ChatRole, LlmToolCallRequest};
use serde_json::Value;

pub(super) enum NoToolOutcome {
    Continue,
    Break,
}

pub(super) async fn handle_no_tool_calls_plan_gate<F>(
    state: &mut AgentLoopState,
    req: &AgentLoopV2Request,
    ctx: &AgentLoopV2Context<'_>,
    assistant_text: &str,
    live_budget: &AgentBudgetStatus,
    emit: &mut F,
) -> NoToolOutcome
where
    F: FnMut(AgentEvent) + Send,
{
    if state.current_mode == AgentMode::Plan
        && state.plan_state == AgentPlanState::Planning
        && !req.read_only_subagent
    {
        // Model emitted a textual plan without invoking `submit_plan` -> still gate on explicit user confirmation!
        let derived_steps = derive_plan_steps_from_text(assistant_text);
        let plan_summary = if assistant_text.trim().is_empty() {
            "Proposed implementation plan".to_string()
        } else {
            assistant_text.trim().to_string()
        };
        state.plan = derived_steps;
        state.proposed_plan_summary = Some(plan_summary.clone());
        state.plan_state = AgentPlanState::AwaitingApproval;
        state.emit(
            AgentEvent::PlanUpdated {
                steps: state.plan.clone(),
            },
            emit,
        );
        state.emit(
            AgentEvent::PlanApprovalRequested {
                summary: plan_summary.clone(),
                steps: state.plan.clone(),
            },
            emit,
        );
        state.persist_snapshot(
            req,
            ctx,
            AgentSessionStatus::AwaitingPlanApproval,
            live_budget,
            false,
            emit,
        );

        let decision = if let Some(cb) = ctx.plan_approver {
            tokio::select! {
                biased;
                _ = ctx.cancel.cancelled() => AgentPlanDecision::Reject,
                dec = cb(plan_summary, state.plan.clone()) => dec,
            }
        } else {
            // Without an interactive approver, stop cleanly after presenting the plan (never write unapproved!).
            return NoToolOutcome::Break;
        };

        match decision {
            AgentPlanDecision::Approve { modified_steps } => {
                if let Some(steps) = modified_steps
                    && !steps.is_empty()
                {
                    state.plan = steps;
                }
                state.current_mode = AgentMode::Execute;
                state.plan_state = AgentPlanState::Approved;
                state.emit(
                    AgentEvent::PlanUpdated {
                        steps: state.plan.clone(),
                    },
                    emit,
                );
                state.emit(
                    AgentEvent::PlanApproved {
                        steps: state.plan.clone(),
                    },
                    emit,
                );
                let approval_text = format_plan_approval_message(&state.plan);
                state.messages.push(ChatMessage {
                    id: next_transcript_id("plan-approved"),
                    role: ChatRole::User,
                    content: approval_text.clone(),
                    timestamp: now_epoch_ms().to_string(),
                    blocks: vec![ChatContentBlock::Text {
                        text: approval_text,
                    }],
                });
                state.transcript.push(AgentTranscriptEntry {
                    id: next_transcript_id("plan"),
                    kind: AgentTranscriptKind::Plan,
                    timestamp_ms: now_epoch_ms(),
                    text: "Plan approved by user; switching to Execute mode.".to_string(),
                    tool_name: None,
                    call_id: None,
                    status: Some("approved".to_string()),
                    checkpoint_id: None,
                    arguments_preview: None,
                    output_preview: None,
                });
                return NoToolOutcome::Continue;
            }
            AgentPlanDecision::Revise { feedback } => {
                state.plan_state = AgentPlanState::Planning;
                let revise_text = format!(
                    "Please revise the plan based on user feedback (remain in Plan mode with read-only tools): {feedback}"
                );
                state.messages.push(ChatMessage {
                    id: next_transcript_id("plan-revise"),
                    role: ChatRole::User,
                    content: revise_text.clone(),
                    timestamp: now_epoch_ms().to_string(),
                    blocks: vec![ChatContentBlock::Text { text: revise_text }],
                });
                return NoToolOutcome::Continue;
            }
            AgentPlanDecision::Reject => {
                state.plan_state = AgentPlanState::Rejected;
                state.cancelled = true;
                state.cancel_reason = "Plan rejected by user".to_string();
                return NoToolOutcome::Break;
            }
        }
    }
    NoToolOutcome::Break
}

pub(super) fn handle_propose_memory_tool<F>(
    state: &mut AgentLoopState,
    call_req: &LlmToolCallRequest,
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) where
    F: FnMut(AgentEvent) + Send,
{
    let raw_title = call_req
        .arguments
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let raw_content = call_req
        .arguments
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let raw_reason = call_req
        .arguments
        .get("reason")
        .or_else(|| call_req.arguments.get("rationale"))
        .and_then(Value::as_str)
        .unwrap_or("Proposed by AI Agent for future sessions")
        .trim();
    let tags: Vec<String> = call_req
        .arguments
        .get("tags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    if raw_title.is_empty() || raw_content.is_empty() {
        let err_msg = "propose_memory requires non-empty title and content".to_string();
        state.emit(
            AgentEvent::ToolCallBlocked {
                call_id: call_req.id.clone(),
                tool: AgentToolKind::ProposeMemory,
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
        return;
    }

    let (clean_title, red1) = redact_agent_secrets(raw_title);
    let (clean_content, red2) = redact_agent_secrets(raw_content);
    let (clean_reason, red3) = redact_agent_secrets(raw_reason);
    state.redacted_secrets = state
        .redacted_secrets
        .saturating_add(red1)
        .saturating_add(red2)
        .saturating_add(red3);

    let suggested_slug = crate::memory::sanitize_memory_slug(&clean_title);
    let proposal = crate::memory::MemoryProposal {
        id: format!("memprop-{}-{}", call_req.id, now_epoch_ms()),
        suggested_slug: suggested_slug.clone(),
        title: clean_title.clone(),
        content: clean_content,
        tags,
        rationale: clean_reason,
    };
    state.emit(AgentEvent::MemoryProposed { proposal }, emit);
    let reply = format!(
        "Memory proposal queued for user confirmation (slug='{suggested_slug}'; NOT written to .dc/memory/ until explicitly confirmed by the user)."
    );
    let record = AgentToolCall {
        id: call_req.id.clone(),
        tool: AgentToolKind::ProposeMemory,
        arguments: call_req.arguments.clone(),
        approved: true,
        blocked_reason: None,
        output_preview: Some(reply.clone()),
        approval_preview: None,
    };
    state.all_tool_calls.push(record.clone());
    state.emit(AgentEvent::ToolCallCompleted { call: record }, emit);
    state.transcript.push(AgentTranscriptEntry {
        id: next_transcript_id("memprop"),
        kind: AgentTranscriptKind::ToolCall,
        timestamp_ms: now_epoch_ms(),
        text: format!("Proposed project memory: {clean_title}"),
        tool_name: Some("propose_memory".to_string()),
        call_id: Some(call_req.id.clone()),
        status: Some("queued".to_string()),
        checkpoint_id: None,
        arguments_preview: Some(truncate_inline(&call_req.arguments.to_string(), 220)),
        output_preview: Some(reply.clone()),
    });
    tool_result_blocks.push(ChatContentBlock::ToolResult {
        tool_use_id: call_req.id.clone(),
        tool_name: Some(call_req.name.clone()),
        content: reply,
        is_error: false,
    });
}

/// Handles `submit_plan`. Returns `true` if the user rejected the plan.
#[allow(clippy::too_many_arguments)]
pub(super) async fn handle_submit_plan_tool<F>(
    state: &mut AgentLoopState,
    req: &AgentLoopV2Request,
    ctx: &AgentLoopV2Context<'_>,
    call_req: &LlmToolCallRequest,
    system_tokens: usize,
    tool_tokens: usize,
    tool_result_blocks: &mut Vec<ChatContentBlock>,
    emit: &mut F,
) -> bool
where
    F: FnMut(AgentEvent) + Send,
{
    let (plan_summary, submitted_steps) = parse_submitted_plan(&call_req.arguments);
    state.plan = submitted_steps;
    state.proposed_plan_summary = Some(plan_summary.clone());
    state.plan_state = AgentPlanState::AwaitingApproval;
    state.emit(
        AgentEvent::PlanUpdated {
            steps: state.plan.clone(),
        },
        emit,
    );
    state.emit(
        AgentEvent::PlanApprovalRequested {
            summary: plan_summary.clone(),
            steps: state.plan.clone(),
        },
        emit,
    );
    if ctx.session_store.is_some() {
        let cur_budget = state.build_budget_status(
            (system_tokens + tool_tokens + estimate_messages_tokens(&state.messages)) as u64,
        );
        state.persist_snapshot(
            req,
            ctx,
            AgentSessionStatus::AwaitingPlanApproval,
            &cur_budget,
            false,
            emit,
        );
    }

    let decision = if let Some(cb) = ctx.plan_approver {
        tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => AgentPlanDecision::Reject,
            dec = cb(plan_summary.clone(), state.plan.clone()) => dec,
        }
    } else {
        AgentPlanDecision::Reject
    };

    let mut plan_rejected = false;
    let (result_msg, is_error) = match decision {
        AgentPlanDecision::Approve { modified_steps } => {
            if let Some(steps) = modified_steps
                && !steps.is_empty()
            {
                state.plan = steps;
            }
            state.current_mode = AgentMode::Execute;
            state.plan_state = AgentPlanState::Approved;
            state.emit(
                AgentEvent::PlanUpdated {
                    steps: state.plan.clone(),
                },
                emit,
            );
            state.emit(
                AgentEvent::PlanApproved {
                    steps: state.plan.clone(),
                },
                emit,
            );
            state.transcript.push(AgentTranscriptEntry {
                id: next_transcript_id("plan"),
                kind: AgentTranscriptKind::Plan,
                timestamp_ms: now_epoch_ms(),
                text: format!("Plan approved: {plan_summary}"),
                tool_name: Some("submit_plan".to_string()),
                call_id: Some(call_req.id.clone()),
                status: Some("approved".to_string()),
                checkpoint_id: None,
                arguments_preview: None,
                output_preview: Some(format!("{} step(s)", state.plan.len())),
            });
            (format_plan_approval_message(&state.plan), false)
        }
        AgentPlanDecision::Revise { feedback } => {
            state.plan_state = AgentPlanState::Planning;
            (
                format!(
                    "User requested plan revision (remain in Plan Mode with read-only tools): {feedback}"
                ),
                false,
            )
        }
        AgentPlanDecision::Reject => {
            state.plan_state = AgentPlanState::Rejected;
            plan_rejected = true;
            state.cancelled = true;
            state.cancel_reason = "Plan rejected by user".to_string();
            (
                "Plan rejected by user. Stopping without modifications.".to_string(),
                true,
            )
        }
    };

    let call_record = AgentToolCall {
        id: call_req.id.clone(),
        tool: AgentToolKind::SubmitPlan,
        arguments: call_req.arguments.clone(),
        approved: !is_error,
        blocked_reason: is_error.then(|| result_msg.clone()),
        output_preview: Some(result_msg.chars().take(240).collect()),
        approval_preview: Some(plan_summary),
    };
    state.all_tool_calls.push(call_record.clone());
    state.emit(AgentEvent::ToolCallCompleted { call: call_record }, emit);
    tool_result_blocks.push(ChatContentBlock::ToolResult {
        tool_use_id: call_req.id.clone(),
        tool_name: Some(call_req.name.clone()),
        content: result_msg,
        is_error,
    });
    plan_rejected
}

/// Checks configurable budget limits. Returns `true` if the loop should break.
pub(super) async fn handle_budget_gate<F>(
    state: &mut AgentLoopState,
    req: &AgentLoopV2Request,
    ctx: &AgentLoopV2Context<'_>,
    post_turn_budget: &AgentBudgetStatus,
    emit: &mut F,
) -> bool
where
    F: FnMut(AgentEvent) + Send,
{
    let Some(exceeded_reason) = post_turn_budget.exceeded_reason() else {
        return false;
    };

    state.emit(
        AgentEvent::BudgetExceeded {
            reason: exceeded_reason.clone(),
            status: post_turn_budget.clone(),
        },
        emit,
    );
    if !req.read_only_subagent {
        state.persist_snapshot(
            req,
            ctx,
            AgentSessionStatus::BudgetPaused,
            post_turn_budget,
            false,
            emit,
        );
    }

    let decision = if let Some(cb) = ctx.budget_approver {
        tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => AgentBudgetDecision::Abort,
            dec = cb(exceeded_reason.clone(), post_turn_budget.clone()) => dec,
        }
    } else {
        AgentBudgetDecision::Abort
    };

    match decision {
        AgentBudgetDecision::Extend {
            add_tokens,
            add_cost_usd,
            add_duration_secs,
        } => {
            if add_tokens > 0 {
                state.budget_cfg.max_tokens =
                    state.budget_cfg.max_tokens.saturating_add(add_tokens);
            } else if post_turn_budget.used_tokens >= state.budget_cfg.max_tokens {
                state.budget_cfg.max_tokens = state.budget_cfg.max_tokens.saturating_add(50_000);
            }
            if let Some(add_c) = add_cost_usd
                && add_c > 0.0
            {
                state.budget_cfg.max_cost_usd =
                    Some(state.budget_cfg.max_cost_usd.unwrap_or(0.0) + add_c);
            }
            if let Some(add_d) = add_duration_secs
                && add_d > 0
            {
                state.budget_cfg.max_duration_secs = Some(
                    state
                        .budget_cfg
                        .max_duration_secs
                        .unwrap_or(0)
                        .saturating_add(add_d),
                );
            }
            let extended_status =
                state.build_budget_status(post_turn_budget.context_tokens_estimate);
            state.emit(
                AgentEvent::BudgetUpdated {
                    status: extended_status,
                },
                emit,
            );
            false
        }
        AgentBudgetDecision::Abort => {
            state.cancelled = true;
            state.cancel_reason = format!("Stopped after budget limit: {exceeded_reason}");
            true
        }
    }
}
