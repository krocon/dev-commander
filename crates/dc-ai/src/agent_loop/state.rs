use super::helpers::{
    build_change_set, build_persisted_session, ensure_protocol_valid_assistant_blocks,
    estimate_messages_tokens, finalize_usage_detailed,
};
use super::{AgentLoopV2Context, AgentLoopV2Request, next_transcript_id};
use crate::agent::{
    AgentCheckpoint, AgentEvent, AgentPlanStep, AgentStepStatus, AgentToolCall, AgentToolKind,
    AiFilePatch, TokenBudgetSummary, estimate_tokens,
};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetStatus, AgentMode, AgentPlanState, AgentSessionStatus,
    AgentTranscriptEntry, AgentTranscriptKind, now_epoch_ms,
};
use crate::agent_tools::normalize_rel_path;
use crate::catalog::embedded_model_catalog;
use crate::live_workflows::LiveAgentSessionResult;
use crate::models::{AiUsageMetrics, ChatContentBlock, ChatMessage, ChatRole, HttpProviderConfig};
use crate::transport::LlmTurnOutput;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

pub(super) struct AgentLoopState {
    pub(super) started_at: Instant,
    pub(super) context_window: u64,
    pub(super) created_at_ms: u64,
    pub(super) session_title: String,
    pub(super) current_mode: AgentMode,
    pub(super) plan_state: AgentPlanState,
    pub(super) messages: Vec<ChatMessage>,
    pub(super) transcript: Vec<AgentTranscriptEntry>,
    pub(super) plan: Vec<AgentPlanStep>,
    pub(super) proposed_plan_summary: Option<String>,
    pub(super) all_tool_calls: Vec<AgentToolCall>,
    pub(super) staged_patches: BTreeMap<String, AiFilePatch>,
    pub(super) checkpoints: Vec<AgentCheckpoint>,
    pub(super) blocked_tools: Vec<AgentToolKind>,
    pub(super) touched_files: BTreeSet<String>,
    pub(super) total_input: u64,
    pub(super) total_output: u64,
    pub(super) total_cache_create: u64,
    pub(super) total_cache_read: u64,
    pub(super) total_thinking: u64,
    pub(super) total_tokens_sum: u64,
    pub(super) total_cost: f64,
    pub(super) has_cost: bool,
    pub(super) all_costs_known: bool,
    pub(super) compactions_count: usize,
    pub(super) turns_completed: usize,
    pub(super) excluded_by_ignore: usize,
    pub(super) redacted_secrets: usize,
    pub(super) estimated_used_tokens: usize,
    pub(super) budget_cfg: AgentBudgetConfig,
    pub(super) events: Vec<AgentEvent>,
    pub(super) final_summary: String,
    pub(super) cancelled: bool,
    pub(super) cancel_reason: String,
}

impl AgentLoopState {
    pub(super) fn new<F>(
        req: &AgentLoopV2Request,
        ctx: &AgentLoopV2Context<'_>,
        clean_goal: &str,
        goal_redactions: usize,
        context_window: u64,
        emit: &mut F,
    ) -> Self
    where
        F: FnMut(AgentEvent) + Send,
    {
        let created_at_ms = req
            .resume_session
            .as_ref()
            .map(|s| s.created_at_ms)
            .unwrap_or_else(now_epoch_ms);
        let session_title = req
            .resume_session
            .as_ref()
            .map(|s| s.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                let trimmed: String = clean_goal.chars().take(72).collect();
                if trimmed.is_empty() {
                    "Agent Session".to_string()
                } else {
                    trimmed
                }
            });

        let current_mode = if req.read_only_subagent {
            AgentMode::Execute
        } else if req.mode == AgentMode::Plan {
            AgentMode::Plan
        } else if let Some(prev) = &req.resume_session {
            prev.mode
        } else {
            req.mode
        };
        let plan_state = if req.read_only_subagent {
            AgentPlanState::None
        } else if current_mode == AgentMode::Plan {
            AgentPlanState::Planning
        } else if let Some(prev) = &req.resume_session {
            prev.plan_state
        } else {
            AgentPlanState::None
        };

        let mut staged_patches: BTreeMap<String, AiFilePatch> = BTreeMap::new();
        if let Some(prev) = &req.resume_session
            && let Some(cs) = &prev.change_set
        {
            for p in &cs.files {
                staged_patches.insert(normalize_rel_path(&p.file_path), p.clone());
            }
        }

        let mut budget_cfg = req.budget.clone();
        if budget_cfg.max_tokens == 0 {
            budget_cfg.max_tokens = crate::agent_session::DEFAULT_AGENT_BUDGET_MAX_TOKENS;
        }

        let mut state = Self {
            started_at: Instant::now(),
            context_window,
            created_at_ms,
            session_title,
            current_mode,
            plan_state,
            messages: req
                .resume_session
                .as_ref()
                .map(|s| s.messages.clone())
                .unwrap_or_default(),
            transcript: req
                .resume_session
                .as_ref()
                .map(|s| s.transcript.clone())
                .unwrap_or_default(),
            plan: req
                .resume_session
                .as_ref()
                .map(|s| s.plan.clone())
                .unwrap_or_default(),
            proposed_plan_summary: req
                .resume_session
                .as_ref()
                .and_then(|s| s.proposed_plan_summary.clone()),
            all_tool_calls: req
                .resume_session
                .as_ref()
                .map(|s| s.tool_calls.clone())
                .unwrap_or_default(),
            staged_patches,
            checkpoints: req
                .resume_session
                .as_ref()
                .map(|s| s.checkpoints.clone())
                .unwrap_or_default(),
            blocked_tools: req
                .resume_session
                .as_ref()
                .map(|s| s.blocked_tools.clone())
                .unwrap_or_default(),
            touched_files: req
                .resume_session
                .as_ref()
                .map(|s| s.touched_files.iter().cloned().collect())
                .unwrap_or_default(),
            total_input: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.input_tokens)
                .unwrap_or(0),
            total_output: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.output_tokens)
                .unwrap_or(0),
            total_cache_create: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.cache_creation_input_tokens)
                .unwrap_or(0),
            total_cache_read: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.cache_read_input_tokens)
                .unwrap_or(0),
            total_thinking: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.thinking_tokens)
                .unwrap_or(0),
            total_tokens_sum: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.total_tokens)
                .unwrap_or(0),
            total_cost: req
                .resume_session
                .as_ref()
                .and_then(|s| s.usage.estimated_cost_usd)
                .unwrap_or(0.0),
            has_cost: req
                .resume_session
                .as_ref()
                .is_some_and(|s| s.usage.estimated_cost_usd.is_some()),
            all_costs_known: req
                .resume_session
                .as_ref()
                .map(|s| s.usage.cost_known || s.usage.total_tokens.unwrap_or(0) == 0)
                .unwrap_or(true),
            compactions_count: req
                .resume_session
                .as_ref()
                .map(|s| s.budget_status.compactions_count)
                .unwrap_or(0),
            turns_completed: req
                .resume_session
                .as_ref()
                .map(|s| s.budget_status.turns)
                .unwrap_or(0),
            excluded_by_ignore: 0,
            redacted_secrets: goal_redactions,
            estimated_used_tokens: estimate_tokens(clean_goal),
            budget_cfg,
            events: Vec::new(),
            final_summary: String::new(),
            cancelled: false,
            cancel_reason: String::new(),
        };

        // Append new user message if provided (for fresh runs and resumed follow-ups).
        if !clean_goal.is_empty() {
            let user_msg_id = next_transcript_id("user-msg");
            let ts_ms = now_epoch_ms();
            let pre_history_len = state.messages.len();
            let pre_transcript_len = state.transcript.len();

            // Always create a per-message anchor checkpoint (including on Message 1) when session
            // persistence is enabled so rolling back to any user message cleanly rewinds both disk
            // files (via reverse unwind across subsequent apply checkpoints) AND transcript/history.
            let mut msg_checkpoint_id = None;
            if !req.read_only_subagent && ctx.session_store.is_some() {
                let touched_vec: Vec<String> = state.touched_files.iter().cloned().collect();
                if let Ok(cp) = ctx.engine.create_message_checkpoint(
                    format!("Before message: {}", state.session_title),
                    &touched_vec,
                    Some(req.session_id.clone()),
                    Some(user_msg_id.clone()),
                    Some(pre_history_len),
                    Some(pre_transcript_len),
                ) {
                    msg_checkpoint_id = Some(cp.id.clone());
                    state.checkpoints.push(cp.clone());
                    state.emit(AgentEvent::CheckpointCreated { checkpoint: cp }, emit);
                }
            }

            state.messages.push(ChatMessage {
                id: user_msg_id.clone(),
                role: ChatRole::User,
                content: clean_goal.to_string(),
                timestamp: ts_ms.to_string(),
                blocks: vec![ChatContentBlock::Text {
                    text: clean_goal.to_string(),
                }],
            });
            state.transcript.push(AgentTranscriptEntry {
                id: user_msg_id,
                kind: AgentTranscriptKind::User,
                timestamp_ms: ts_ms,
                text: clean_goal.to_string(),
                tool_name: None,
                call_id: None,
                status: None,
                checkpoint_id: msg_checkpoint_id,
                arguments_preview: None,
                output_preview: None,
            });
        }

        state
    }

    pub(super) fn emit<F>(&mut self, ev: AgentEvent, emit: &mut F)
    where
        F: FnMut(AgentEvent) + Send,
    {
        self.events.push(ev.clone());
        emit(ev);
    }

    pub(super) fn build_budget_status(&self, context_tokens_estimate: u64) -> AgentBudgetStatus {
        AgentBudgetStatus {
            used_tokens: self.total_tokens_sum,
            max_tokens: self.budget_cfg.max_tokens,
            used_cost_usd: self.total_cost,
            max_cost_usd: self.budget_cfg.max_cost_usd,
            cost_known: self.has_cost && self.all_costs_known,
            elapsed_secs: self.started_at.elapsed().as_secs(),
            max_duration_secs: self.budget_cfg.max_duration_secs,
            turns: self.turns_completed,
            context_tokens_estimate,
            context_window: self.context_window,
            compactions_count: self.compactions_count,
            cache_read_tokens: self.total_cache_read,
            cache_creation_tokens: self.total_cache_create,
            thinking_tokens: self.total_thinking,
        }
    }

    pub(super) fn build_usage(&self) -> AiUsageMetrics {
        finalize_usage_detailed(
            self.total_input,
            self.total_output,
            self.total_cache_create,
            self.total_cache_read,
            self.total_thinking,
            self.total_tokens_sum,
            (self.has_cost && self.all_costs_known).then_some(self.total_cost),
        )
    }

    pub(super) fn persist_snapshot<F>(
        &mut self,
        req: &AgentLoopV2Request,
        ctx: &AgentLoopV2Context<'_>,
        status: AgentSessionStatus,
        budget_status: &AgentBudgetStatus,
        emit_event: bool,
        emit: &mut F,
    ) where
        F: FnMut(AgentEvent) + Send,
    {
        if let Some(store) = ctx.session_store {
            let snap = build_persisted_session(
                &req.session_id,
                ctx.engine.workspace_root(),
                &self.session_title,
                self.created_at_ms,
                ctx.provider_config,
                self.current_mode,
                self.plan_state,
                status,
                &self.messages,
                &self.transcript,
                &self.plan,
                &self.proposed_plan_summary,
                &self.all_tool_calls,
                &self.staged_patches,
                self.build_usage(),
                &self.budget_cfg,
                budget_status,
                &self.checkpoints,
                &self.blocked_tools,
                &self.touched_files,
            );
            let _ = store.save_session(&snap);
            if emit_event {
                self.emit(
                    AgentEvent::SessionPersisted {
                        session_id: req.session_id.clone(),
                    },
                    emit,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_turn_output<F>(
        &mut self,
        http_cfg: &HttpProviderConfig,
        turn_output: &LlmTurnOutput,
        streamed_text_delta: bool,
        streamed_thinking_delta: bool,
        system_tokens: usize,
        tool_tokens: usize,
        emit: &mut F,
    ) -> AgentBudgetStatus
    where
        F: FnMut(AgentEvent) + Send,
    {
        let catalog = embedded_model_catalog();
        self.turns_completed = self.turns_completed.saturating_add(1);
        self.excluded_by_ignore = self
            .excluded_by_ignore
            .saturating_add(turn_output.excluded_by_ignore);
        self.redacted_secrets = self
            .redacted_secrets
            .saturating_add(turn_output.redacted_secrets);

        if let Some(i) = turn_output.usage.input_tokens {
            self.total_input = self.total_input.saturating_add(i);
        }
        if let Some(o) = turn_output.usage.output_tokens {
            self.total_output = self.total_output.saturating_add(o);
        }
        if let Some(cc) = turn_output.usage.cache_creation_input_tokens {
            self.total_cache_create = self.total_cache_create.saturating_add(cc);
        }
        if let Some(cr) = turn_output.usage.cache_read_input_tokens {
            self.total_cache_read = self.total_cache_read.saturating_add(cr);
        }
        if let Some(th) = turn_output.usage.thinking_tokens {
            self.total_thinking = self.total_thinking.saturating_add(th);
        }
        let turn_total = catalog
            .resolve_total_tokens(
                Some(http_cfg.http_kind().as_provider_kind()),
                http_cfg.model(),
                &turn_output.usage,
            )
            .unwrap_or_else(|| {
                (estimate_tokens(&turn_output.assistant_text)
                    + estimate_tokens(&turn_output.thinking_text)) as u64
            });
        self.total_tokens_sum = self.total_tokens_sum.saturating_add(turn_total);
        if let Some(c) = turn_output.usage.estimated_cost_usd {
            self.total_cost += c;
            self.has_cost = true;
        } else if turn_output.usage.total_tokens.unwrap_or(0) > 0 && !turn_output.usage.cost_known {
            self.all_costs_known = false;
        }

        if !turn_output.thinking_text.trim().is_empty() {
            if !streamed_thinking_delta {
                self.emit(
                    AgentEvent::ThinkingDelta {
                        text: turn_output.thinking_text.clone(),
                    },
                    emit,
                );
            }
            self.transcript.push(AgentTranscriptEntry {
                id: next_transcript_id("think"),
                kind: AgentTranscriptKind::Thinking,
                timestamp_ms: now_epoch_ms(),
                text: turn_output.thinking_text.clone(),
                tool_name: None,
                call_id: None,
                status: None,
                checkpoint_id: None,
                arguments_preview: None,
                output_preview: None,
            });
        }

        if !turn_output.assistant_text.trim().is_empty() {
            self.final_summary = turn_output.assistant_text.clone();
            self.estimated_used_tokens = self
                .estimated_used_tokens
                .saturating_add(estimate_tokens(&turn_output.assistant_text));
            if !streamed_text_delta {
                self.emit(
                    AgentEvent::MessageDelta {
                        text: turn_output.assistant_text.clone(),
                    },
                    emit,
                );
            }
            self.transcript.push(AgentTranscriptEntry {
                id: next_transcript_id("asst"),
                kind: AgentTranscriptKind::Assistant,
                timestamp_ms: now_epoch_ms(),
                text: turn_output.assistant_text.clone(),
                tool_name: None,
                call_id: None,
                status: None,
                checkpoint_id: None,
                arguments_preview: None,
                output_preview: None,
            });
        }

        // Build protocol-faithful Assistant message preserving Thinking, RedactedThinking, Text, and ToolUse blocks.
        let assistant_blocks = ensure_protocol_valid_assistant_blocks(
            &turn_output.content_blocks,
            &turn_output.assistant_text,
            &turn_output.tool_calls,
        );
        if !assistant_blocks.is_empty() || !turn_output.assistant_text.is_empty() {
            self.messages.push(ChatMessage {
                id: format!("agent-asst-{}", self.turns_completed),
                role: ChatRole::Assistant,
                content: turn_output.assistant_text.clone(),
                timestamp: now_epoch_ms().to_string(),
                blocks: assistant_blocks,
            });
        }

        let live_budget = self.build_budget_status(
            (system_tokens + tool_tokens + estimate_messages_tokens(&self.messages)) as u64,
        );
        self.emit(
            AgentEvent::BudgetUpdated {
                status: live_budget.clone(),
            },
            emit,
        );
        live_budget
    }

    pub(super) fn finalize<F>(
        mut self,
        req: AgentLoopV2Request,
        ctx: &AgentLoopV2Context<'_>,
        emit: &mut F,
    ) -> LiveAgentSessionResult
    where
        F: FnMut(AgentEvent) + Send,
    {
        let change_set = (!self.staged_patches.is_empty()).then(|| {
            build_change_set(
                &self.session_title,
                self.turns_completed,
                &self.staged_patches,
            )
        });

        let final_budget_status =
            self.build_budget_status(estimate_messages_tokens(&self.messages) as u64);
        let final_usage = self.build_usage();

        if self.cancelled {
            for step in &mut self.plan {
                if matches!(
                    step.status,
                    AgentStepStatus::Pending | AgentStepStatus::InProgress
                ) {
                    step.status = AgentStepStatus::Cancelled;
                }
            }
            self.emit(
                AgentEvent::Cancelled {
                    reason: self.cancel_reason.clone(),
                },
                emit,
            );
            if self.final_summary.trim().is_empty() {
                self.final_summary = self.cancel_reason.clone();
            }
        } else {
            for step in &mut self.plan {
                if matches!(
                    step.status,
                    AgentStepStatus::Pending | AgentStepStatus::InProgress
                ) {
                    step.status = AgentStepStatus::Completed;
                }
            }
            if !self.plan.is_empty() {
                self.emit(
                    AgentEvent::PlanUpdated {
                        steps: self.plan.clone(),
                    },
                    emit,
                );
            }
            if self.final_summary.trim().is_empty() {
                self.final_summary = format!(
                    "Completed agent run for \"{}\" ({} file patch(es) staged across {} turn(s)).",
                    self.session_title,
                    change_set.as_ref().map_or(0, |cs| cs.files.len()),
                    self.turns_completed
                );
            }
            self.emit(
                AgentEvent::Completed {
                    summary: self.final_summary.clone(),
                },
                emit,
            );
        }

        // Persist final session state to disk.
        if !req.read_only_subagent {
            let final_status = if self.cancelled {
                AgentSessionStatus::Cancelled
            } else if self.plan_state == AgentPlanState::AwaitingApproval {
                AgentSessionStatus::AwaitingPlanApproval
            } else {
                AgentSessionStatus::Completed
            };
            self.persist_snapshot(&req, ctx, final_status, &final_budget_status, true, emit);
        }

        LiveAgentSessionResult {
            session_id: req.session_id,
            mode: self.current_mode,
            plan_state: self.plan_state,
            plan: self.plan,
            events: self.events,
            change_set,
            budget: TokenBudgetSummary {
                used_tokens: final_budget_status.used_tokens as usize,
                max_tokens: self.budget_cfg.max_tokens as usize,
                excluded_by_ignore: self.excluded_by_ignore,
                redacted_secrets: self.redacted_secrets,
            },
            budget_status: final_budget_status,
            usage: final_usage,
            blocked_tools: self.blocked_tools,
            cancelled: self.cancelled,
            assistant_summary: self.final_summary,
            transcript: self.transcript,
            checkpoints: self.checkpoints,
        }
    }
}
