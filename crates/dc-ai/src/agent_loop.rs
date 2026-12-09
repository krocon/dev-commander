//! Agent-Loop v2: protocol-faithful streamed multi-turn execution across Anthropic, OpenAI
//! (Responses + Chat Completions), and Gemini; parallel read / serial write tool dispatch;
//! configurable token/cost/duration budgets with pause & extend; cache-preserving context
//! compaction; explicit read-only Plan Mode state machine; persistent sessions & checkpoints;
//! and isolated `task` subagent loops (`crates/dc-ai`).

use crate::agent::{
    AgentCheckpoint, AgentEvent, AgentPlanStep, AgentSessionEngine, AgentStepStatus, AgentToolCall,
    AgentToolKind, AiChangeSet, AiFilePatch, TokenBudgetSummary, estimate_tokens,
    redact_agent_secrets,
};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetDecision, AgentBudgetStatus, AgentMode, AgentPlanDecision,
    AgentPlanState, AgentSessionStatus, AgentSessionStore, AgentTranscriptEntry,
    AgentTranscriptKind, DEFAULT_COMPACTION_TRIGGER_RATIO, PersistedAgentSession, now_epoch_ms,
};
use crate::agent_tools::{
    AgentToolHost, NoopAgentToolHost, builtin_agent_tool_specs_v2, execute_codebase_search,
    execute_get_command_output, execute_glob_in_workspace, execute_grep_in_workspace,
    execute_list_files_in_workspace, execute_read_file_in_workspace, execute_sandboxed_command_v2,
    execute_search_workspace, execute_stop_command, format_command_approval_preview,
    format_unified_diff_preview, map_tool_name_to_kind, normalize_rel_path, parse_line_col_args,
    prepare_edit_file, prepare_write_file, truncate_tool_output,
};
use crate::catalog::embedded_model_catalog;
use crate::live_workflows::{AsyncToolApprover, LiveAgentSessionResult};
use crate::mcp::McpClientManager;
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiUsageMetrics, AiWorkflow, ApiProviderConfig, ChatContentBlock, ChatMessage, ChatRole,
    ContextBundle, HttpProviderConfig, LlmToolCallRequest, LlmToolSpec, ThinkingConfig,
};
use crate::providers::AiChatRequest;
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::sandbox::BackgroundJobManager;
use crate::transport::{AiHttpTransport, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::future::join_all;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Maximum nesting depth for `task` subagent calls (prevents infinite recursion).
pub const MAX_SUBAGENT_DEPTH: u8 = 2;

const MAX_SAFETY_TURNS: usize = 200;
const COMPACTION_KEEP_RECENT_MESSAGES: usize = 4;
const COMPACTION_MIN_TOOL_RESULT_CHARS: usize = 400;
const COMPACTION_HEAD_CHARS: usize = 160;
const COMPACTION_TAIL_CHARS: usize = 80;

static TRANSCRIPT_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_transcript_id(prefix: &str) -> String {
    let seq = TRANSCRIPT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{seq}")
}

/// Async decision callback invoked when Plan Mode submits a plan for user confirmation.
pub type AsyncPlanApprover = Box<
    dyn Fn(String, Vec<AgentPlanStep>) -> Pin<Box<dyn Future<Output = AgentPlanDecision> + Send>>
        + Send
        + Sync,
>;

/// Async decision callback invoked when the agent reaches a configured token, cost, or runtime budget.
pub type AsyncBudgetApprover = Box<
    dyn Fn(String, AgentBudgetStatus) -> Pin<Box<dyn Future<Output = AgentBudgetDecision> + Send>>
        + Send
        + Sync,
>;

/// Configuration and inputs for a single Agent-Loop v2 invocation (fresh or resumed).
#[derive(Debug, Clone)]
pub struct AgentLoopV2Request {
    pub session_id: String,
    pub goal: String,
    pub mode: AgentMode,
    pub resume_session: Option<PersistedAgentSession>,
    pub budget: AgentBudgetConfig,
    pub thinking: Option<ThinkingConfig>,
    pub subagent_depth: u8,
    pub read_only_subagent: bool,
    pub user_rules: Vec<UserRuleEntry>,
    pub extra_context: ContextBundle,
    pub embed_config: Option<dc_index::EmbeddingConfig>,
    pub embed_api_key: Option<String>,
}

impl AgentLoopV2Request {
    pub fn new(session_id: impl Into<String>, goal: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            goal: goal.into(),
            mode: AgentMode::Execute,
            resume_session: None,
            budget: AgentBudgetConfig::default(),
            thinking: None,
            subagent_depth: 0,
            read_only_subagent: false,
            user_rules: Vec::new(),
            extra_context: ContextBundle::default(),
            embed_config: None,
            embed_api_key: None,
        }
    }
}

/// Optional runtime dependencies injected into [`run_agent_loop_v2`].
pub struct AgentLoopV2Context<'a> {
    pub engine: &'a AgentSessionEngine,
    pub provider_config: &'a ApiProviderConfig,
    pub api_key: Option<&'a str>,
    pub transport: &'a AiHttpTransport,
    pub mcp_manager: Option<&'a McpClientManager>,
    pub index_db_path: Option<&'a Path>,
    pub tool_host: Option<&'a dyn AgentToolHost>,
    pub session_store: Option<&'a AgentSessionStore>,
    pub cancel: &'a CancellationHandle,
    pub tool_approver: Option<&'a AsyncToolApprover>,
    pub plan_approver: Option<&'a AsyncPlanApprover>,
    pub budget_approver: Option<&'a AsyncBudgetApprover>,
}

/// Executes Agent-Loop v2 with protocol-faithful history, parallel read / serial write tool
/// execution, live text/thinking/tool-argument streaming, configurable budget pauses, context
/// compaction, Plan Mode state machine, persistent sessions/checkpoints, and `task` subagents.
pub async fn run_agent_loop_v2<F>(
    req: AgentLoopV2Request,
    ctx: AgentLoopV2Context<'_>,
    mut emit: F,
) -> DcResult<LiveAgentSessionResult>
where
    F: FnMut(AgentEvent) + Send,
{
    let (clean_goal, goal_redactions) = redact_agent_secrets(req.goal.trim());
    if clean_goal.is_empty() && req.resume_session.is_none() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Agent goal must not be empty",
        ));
    }

    // Type-safe capability gate: CLI providers (e.g. ClaudeCodeCli) can never enter the HTTP agent loop.
    let http_cfg =
        HttpProviderConfig::try_from_for_workflow(ctx.provider_config, AiWorkflow::AgentLoop)?;

    let catalog = embedded_model_catalog();
    let catalog_entry =
        catalog.find_model(http_cfg.http_kind().as_provider_kind(), http_cfg.model());
    let catalog_max_tokens =
        catalog.default_max_tokens_for(http_cfg.http_kind().as_provider_kind(), http_cfg.model());
    let context_window = req.budget.context_window_override.unwrap_or_else(|| {
        catalog_entry
            .map(|e| u64::from(e.context_window))
            .unwrap_or(128_000)
    });
    let compaction_ratio = req
        .budget
        .compaction_trigger_ratio
        .unwrap_or(DEFAULT_COMPACTION_TRIGGER_RATIO)
        .clamp(0.25, 0.95);

    let agent_thinking = req.thinking.clone().or_else(|| {
        catalog_entry
            .filter(|e| e.thinking_mode != crate::catalog::ModelThinkingMode::None)
            .map(|_| ThinkingConfig {
                enabled: true,
                effort: crate::models::ThinkingEffort::Medium,
                budget_tokens: None,
            })
    });

    let started_at = Instant::now();
    let bg_jobs = BackgroundJobManager::new();
    let noop_host = NoopAgentToolHost;
    let tool_host: &dyn AgentToolHost = ctx.tool_host.unwrap_or(&noop_host);

    // Hydrate from resumed session or start fresh.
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

    let mut current_mode = if req.read_only_subagent {
        AgentMode::Execute
    } else if req.mode == AgentMode::Plan {
        AgentMode::Plan
    } else if let Some(prev) = &req.resume_session {
        prev.mode
    } else {
        req.mode
    };
    let mut plan_state = if req.read_only_subagent {
        AgentPlanState::None
    } else if current_mode == AgentMode::Plan {
        AgentPlanState::Planning
    } else if let Some(prev) = &req.resume_session {
        prev.plan_state
    } else {
        AgentPlanState::None
    };

    let mut messages: Vec<ChatMessage> = req
        .resume_session
        .as_ref()
        .map(|s| s.messages.clone())
        .unwrap_or_default();
    let mut transcript: Vec<AgentTranscriptEntry> = req
        .resume_session
        .as_ref()
        .map(|s| s.transcript.clone())
        .unwrap_or_default();
    let mut plan: Vec<AgentPlanStep> = req
        .resume_session
        .as_ref()
        .map(|s| s.plan.clone())
        .unwrap_or_default();
    let mut proposed_plan_summary: Option<String> = req
        .resume_session
        .as_ref()
        .and_then(|s| s.proposed_plan_summary.clone());
    let mut all_tool_calls: Vec<AgentToolCall> = req
        .resume_session
        .as_ref()
        .map(|s| s.tool_calls.clone())
        .unwrap_or_default();
    let mut staged_patches: BTreeMap<String, AiFilePatch> = BTreeMap::new();
    if let Some(prev) = &req.resume_session
        && let Some(cs) = &prev.change_set
    {
        for p in &cs.files {
            staged_patches.insert(normalize_rel_path(&p.file_path), p.clone());
        }
    }
    let mut checkpoints: Vec<AgentCheckpoint> = req
        .resume_session
        .as_ref()
        .map(|s| s.checkpoints.clone())
        .unwrap_or_default();
    let mut blocked_tools: Vec<AgentToolKind> = req
        .resume_session
        .as_ref()
        .map(|s| s.blocked_tools.clone())
        .unwrap_or_default();
    let mut touched_files: BTreeSet<String> = req
        .resume_session
        .as_ref()
        .map(|s| s.touched_files.iter().cloned().collect())
        .unwrap_or_default();

    let mut total_input: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.input_tokens)
        .unwrap_or(0);
    let mut total_output: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.output_tokens)
        .unwrap_or(0);
    let mut total_cache_create: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.cache_creation_input_tokens)
        .unwrap_or(0);
    let mut total_cache_read: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.cache_read_input_tokens)
        .unwrap_or(0);
    let mut total_thinking: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.thinking_tokens)
        .unwrap_or(0);
    let mut total_tokens_sum: u64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.total_tokens)
        .unwrap_or(0);
    let mut total_cost: f64 = req
        .resume_session
        .as_ref()
        .and_then(|s| s.usage.estimated_cost_usd)
        .unwrap_or(0.0);
    let mut has_cost = req
        .resume_session
        .as_ref()
        .is_some_and(|s| s.usage.estimated_cost_usd.is_some());
    let mut all_costs_known = req
        .resume_session
        .as_ref()
        .map(|s| s.usage.cost_known || s.usage.total_tokens.unwrap_or(0) == 0)
        .unwrap_or(true);
    let mut compactions_count: usize = req
        .resume_session
        .as_ref()
        .map(|s| s.budget_status.compactions_count)
        .unwrap_or(0);
    let mut turns_completed: usize = req
        .resume_session
        .as_ref()
        .map(|s| s.budget_status.turns)
        .unwrap_or(0);
    let mut excluded_by_ignore: usize = 0;
    let mut redacted_secrets: usize = goal_redactions;
    let mut estimated_used_tokens: usize = estimate_tokens(&clean_goal);

    let mut budget_cfg = req.budget.clone();
    if budget_cfg.max_tokens == 0 {
        budget_cfg.max_tokens = crate::agent_session::DEFAULT_AGENT_BUDGET_MAX_TOKENS;
    }

    let mut events: Vec<AgentEvent> = Vec::new();
    let mut emit_ev = |ev: AgentEvent| {
        events.push(ev.clone());
        emit(ev);
    };

    // Append new user message if provided (for fresh runs and resumed follow-ups).
    if !clean_goal.is_empty() {
        let user_msg_id = next_transcript_id("user-msg");
        let ts_ms = now_epoch_ms();
        let pre_history_len = messages.len();
        let pre_transcript_len = transcript.len();

        // Always create a per-message anchor checkpoint (including on Message 1) when session
        // persistence is enabled so rolling back to any user message cleanly rewinds both disk
        // files (via reverse unwind across subsequent apply checkpoints) AND transcript/history.
        let mut msg_checkpoint_id = None;
        if !req.read_only_subagent && ctx.session_store.is_some() {
            let touched_vec: Vec<String> = touched_files.iter().cloned().collect();
            if let Ok(cp) = ctx.engine.create_message_checkpoint(
                format!("Before message: {}", session_title),
                &touched_vec,
                Some(req.session_id.clone()),
                Some(user_msg_id.clone()),
                Some(pre_history_len),
                Some(pre_transcript_len),
            ) {
                msg_checkpoint_id = Some(cp.id.clone());
                checkpoints.push(cp.clone());
                emit_ev(AgentEvent::CheckpointCreated { checkpoint: cp });
            }
        }

        messages.push(ChatMessage {
            id: user_msg_id.clone(),
            role: ChatRole::User,
            content: clean_goal.clone(),
            timestamp: ts_ms.to_string(),
            blocks: vec![ChatContentBlock::Text {
                text: clean_goal.clone(),
            }],
        });
        transcript.push(AgentTranscriptEntry {
            id: user_msg_id,
            kind: AgentTranscriptKind::User,
            timestamp_ms: ts_ms,
            text: clean_goal.clone(),
            tool_name: None,
            call_id: None,
            status: None,
            checkpoint_id: msg_checkpoint_id,
            arguments_preview: None,
            output_preview: None,
        });
    }

    // Load confirmed project memory notes ONCE (transparent, user-confirmed `.dc/memory/*.md`).
    let confirmed_memories =
        list_project_memories(ctx.engine.workspace_root(), Some(ctx.engine.ignore_rules()))
            .unwrap_or_default();
    let memory_context_items = memories_to_context_items(&confirmed_memories);

    // Seed touched_files with any paths attached via @-mentions so glob/nested rules apply on Turn 1.
    let mut initial_referenced_paths: Vec<String> = Vec::new();
    for item in req.extra_context.included_items() {
        if let Some(p) = item
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            initial_referenced_paths.push(p.to_string());
        }
    }

    // Pre-fetch active MCP server tools once for stable tool list prefix.
    let mut mcp_specs: Vec<LlmToolSpec> = Vec::new();
    let mut mcp_tool_map: Vec<(String, String, String)> = Vec::new();
    if !req.read_only_subagent
        && let Some(mgr) = ctx.mcp_manager
    {
        let mut cached = mgr.list_all_cached_tools().await;
        cached.sort_by(|a, b| (&a.server_id, &a.name).cmp(&(&b.server_id, &b.name)));
        for mcp_tool in cached {
            let exposed_name = format!("mcp__{}__{}", mcp_tool.server_id, mcp_tool.name);
            mcp_specs.push(LlmToolSpec {
                name: exposed_name.clone(),
                description: format!("[MCP {}] {}", mcp_tool.server_id, mcp_tool.description),
                input_schema: mcp_tool.input_schema,
            });
            mcp_tool_map.push((exposed_name, mcp_tool.server_id, mcp_tool.name));
        }
    }

    let build_budget_status = |turns: usize,
                               total_tok: u64,
                               used_cost: f64,
                               cost_known_flag: bool,
                               ctx_est: u64,
                               compactions: usize,
                               cache_read: u64,
                               cache_create: u64,
                               thinking_tok: u64,
                               cfg: &AgentBudgetConfig|
     -> AgentBudgetStatus {
        AgentBudgetStatus {
            used_tokens: total_tok,
            max_tokens: cfg.max_tokens,
            used_cost_usd: used_cost,
            max_cost_usd: cfg.max_cost_usd,
            cost_known: cost_known_flag,
            elapsed_secs: started_at.elapsed().as_secs(),
            max_duration_secs: cfg.max_duration_secs,
            turns,
            context_tokens_estimate: ctx_est,
            context_window,
            compactions_count: compactions,
            cache_read_tokens: cache_read,
            cache_creation_tokens: cache_create,
            thinking_tokens: thinking_tok,
        }
    };

    let mut final_summary = String::new();
    let mut cancelled = false;
    let mut cancel_reason = String::new();
    let allow_subagents = !req.read_only_subagent && req.subagent_depth < MAX_SUBAGENT_DEPTH;

    // Persist initial state before first turn.
    if !req.read_only_subagent
        && let Some(store) = ctx.session_store
    {
        let init_status = build_budget_status(
            turns_completed,
            total_tokens_sum,
            total_cost,
            has_cost && all_costs_known,
            estimate_messages_tokens(&messages) as u64,
            compactions_count,
            total_cache_read,
            total_cache_create,
            total_thinking,
            &budget_cfg,
        );
        let snap = build_persisted_session(
            &req.session_id,
            ctx.engine.workspace_root(),
            &session_title,
            created_at_ms,
            ctx.provider_config,
            current_mode,
            plan_state,
            if current_mode == AgentMode::Plan {
                AgentSessionStatus::Planning
            } else {
                AgentSessionStatus::Running
            },
            &messages,
            &transcript,
            &plan,
            &proposed_plan_summary,
            &all_tool_calls,
            &staged_patches,
            finalize_usage_detailed(
                total_input,
                total_output,
                total_cache_create,
                total_cache_read,
                total_thinking,
                total_tokens_sum,
                (has_cost && all_costs_known).then_some(total_cost),
            ),
            &budget_cfg,
            &init_status,
            &checkpoints,
            &blocked_tools,
            &touched_files,
        );
        let _ = store.save_session(&snap);
        emit_ev(AgentEvent::SessionPersisted {
            session_id: req.session_id.clone(),
        });
    }

    for _step_guard in 0..MAX_SAFETY_TURNS {
        if ctx.cancel.is_cancelled() || ctx.engine.is_cancelled() {
            cancelled = true;
            cancel_reason = "Agent cancelled by user".to_string();
            break;
        }

        // Build deterministic tool list for the current mode.
        let mut tools = if req.read_only_subagent {
            let mut ro = builtin_agent_tool_specs_v2(AgentMode::Plan, allow_subagents);
            ro.retain(|t| t.name != "submit_plan" && t.name != "propose_memory");
            ro
        } else {
            let mut list = builtin_agent_tool_specs_v2(current_mode, allow_subagents);
            if current_mode == AgentMode::Execute {
                list.extend(mcp_specs.clone());
            }
            list
        };
        tools.sort_by(|a, b| a.name.cmp(&b.name));

        let system_prompt = build_agent_v2_system_prompt(
            ctx.engine.workspace_root(),
            ctx.engine.workspace_trusted(),
            current_mode,
            req.read_only_subagent,
        );

        // Combine unified multi-format rules (root + nested AGENTS/CLAUDE/GEMINI + .cursorrules +
        // .cursor/rules/* + .github/copilot-instructions.md + .github/instructions/* + user rules),
        // confirmed project memories, and user-attached @-mentions (deterministic order for caching).
        let mut ref_paths = initial_referenced_paths.clone();
        ref_paths.extend(touched_files.iter().cloned());
        let mut turn_context = resolve_effective_rules(
            Some(ctx.engine.workspace_root()),
            &ref_paths,
            &req.user_rules,
        )
        .map(|r| r.to_context_bundle())
        .unwrap_or_default();
        for mem_item in &memory_context_items {
            turn_context.add_item(mem_item.clone());
        }
        for attached in req.extra_context.included_items() {
            turn_context.add_item(attached.clone());
        }

        // Context-window monitoring & cache-preserving compaction of older tool results.
        let system_tokens = estimate_tokens(&system_prompt)
            + estimate_tokens(&turn_context.render_prompt_section());
        let tool_tokens = tools
            .iter()
            .map(|t| {
                estimate_tokens(&t.name)
                    + estimate_tokens(&t.description)
                    + estimate_tokens(&t.input_schema.to_string())
            })
            .sum::<usize>();
        if let Some((compacted_blocks, saved_tokens)) = compact_history_if_needed(
            &mut messages,
            system_tokens,
            tool_tokens,
            context_window as usize,
            compaction_ratio,
        ) {
            compactions_count = compactions_count.saturating_add(1);
            emit_ev(AgentEvent::ContextCompacted {
                compacted_blocks,
                saved_tokens,
            });
        }

        let chat_req = AiChatRequest {
            model: String::new(),
            system_prompt: Some(system_prompt),
            messages: messages.clone(),
            context: turn_context,
            tools: tools.clone(),
            max_tokens: Some(catalog_max_tokens),
            temperature: Some(0.1),
            thinking: agent_thinking.clone(),
            enable_prompt_caching: true,
            gemini_cached_content: None,
            stream: true,
        };

        let mut streamed_text_delta = false;
        let mut streamed_thinking_delta = false;
        let turn_output = match ctx
            .transport
            .stream_chat_with_tools(
                &http_cfg,
                &chat_req,
                &tools,
                ctx.api_key,
                Some(ctx.engine.ignore_rules()),
                ctx.cancel,
                |chunk| {
                    if let Some(think) = chunk.delta_thinking
                        && !think.is_empty()
                    {
                        streamed_thinking_delta = true;
                        emit_ev(AgentEvent::ThinkingDelta { text: think });
                    }
                    if !chunk.delta_text.is_empty() {
                        streamed_text_delta = true;
                        emit_ev(AgentEvent::MessageDelta {
                            text: chunk.delta_text,
                        });
                    }
                    if let Some(tc_delta) = chunk.tool_call_delta {
                        let call_id = tc_delta
                            .id
                            .unwrap_or_else(|| format!("call-idx-{}", tc_delta.index));
                        let tool_name = tc_delta.name.unwrap_or_default();
                        if let Some(arg_delta) = tc_delta.arguments_delta
                            && !arg_delta.is_empty()
                        {
                            emit_ev(AgentEvent::ToolCallArgumentsDelta {
                                call_id,
                                tool_name,
                                arguments_delta: arg_delta,
                            });
                        }
                    }
                },
            )
            .await
        {
            Ok(out) => out,
            Err(err) if err.code == DcErrorCode::Cancelled => {
                cancelled = true;
                cancel_reason = err.message;
                break;
            }
            Err(err) => {
                bg_jobs.kill_all();
                emit_ev(AgentEvent::Error {
                    message: err.message.clone(),
                });
                return Err(err);
            }
        };

        turns_completed = turns_completed.saturating_add(1);
        excluded_by_ignore = excluded_by_ignore.saturating_add(turn_output.excluded_by_ignore);
        redacted_secrets = redacted_secrets.saturating_add(turn_output.redacted_secrets);

        if let Some(i) = turn_output.usage.input_tokens {
            total_input = total_input.saturating_add(i);
        }
        if let Some(o) = turn_output.usage.output_tokens {
            total_output = total_output.saturating_add(o);
        }
        if let Some(cc) = turn_output.usage.cache_creation_input_tokens {
            total_cache_create = total_cache_create.saturating_add(cc);
        }
        if let Some(cr) = turn_output.usage.cache_read_input_tokens {
            total_cache_read = total_cache_read.saturating_add(cr);
        }
        if let Some(th) = turn_output.usage.thinking_tokens {
            total_thinking = total_thinking.saturating_add(th);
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
        total_tokens_sum = total_tokens_sum.saturating_add(turn_total);
        if let Some(c) = turn_output.usage.estimated_cost_usd {
            total_cost += c;
            has_cost = true;
        } else if turn_output.usage.total_tokens.unwrap_or(0) > 0 && !turn_output.usage.cost_known {
            all_costs_known = false;
        }

        if !turn_output.thinking_text.trim().is_empty() {
            if !streamed_thinking_delta {
                emit_ev(AgentEvent::ThinkingDelta {
                    text: turn_output.thinking_text.clone(),
                });
            }
            transcript.push(AgentTranscriptEntry {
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
            final_summary = turn_output.assistant_text.clone();
            estimated_used_tokens =
                estimated_used_tokens.saturating_add(estimate_tokens(&turn_output.assistant_text));
            if !streamed_text_delta {
                emit_ev(AgentEvent::MessageDelta {
                    text: turn_output.assistant_text.clone(),
                });
            }
            transcript.push(AgentTranscriptEntry {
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
            messages.push(ChatMessage {
                id: format!("agent-asst-{turns_completed}"),
                role: ChatRole::Assistant,
                content: turn_output.assistant_text.clone(),
                timestamp: now_epoch_ms().to_string(),
                blocks: assistant_blocks,
            });
        }

        let live_budget = build_budget_status(
            turns_completed,
            total_tokens_sum,
            total_cost,
            has_cost && all_costs_known,
            (system_tokens + tool_tokens + estimate_messages_tokens(&messages)) as u64,
            compactions_count,
            total_cache_read,
            total_cache_create,
            total_thinking,
            &budget_cfg,
        );
        emit_ev(AgentEvent::BudgetUpdated {
            status: live_budget.clone(),
        });

        // No tool calls in this turn.
        if turn_output.tool_calls.is_empty() {
            if current_mode == AgentMode::Plan
                && plan_state == AgentPlanState::Planning
                && !req.read_only_subagent
            {
                // Model emitted a textual plan without invoking `submit_plan` -> still gate on explicit user confirmation!
                let derived_steps = derive_plan_steps_from_text(&turn_output.assistant_text);
                let plan_summary = if turn_output.assistant_text.trim().is_empty() {
                    "Proposed implementation plan".to_string()
                } else {
                    turn_output.assistant_text.trim().to_string()
                };
                plan = derived_steps.clone();
                proposed_plan_summary = Some(plan_summary.clone());
                plan_state = AgentPlanState::AwaitingApproval;
                emit_ev(AgentEvent::PlanUpdated {
                    steps: plan.clone(),
                });
                emit_ev(AgentEvent::PlanApprovalRequested {
                    summary: plan_summary.clone(),
                    steps: plan.clone(),
                });
                if let Some(store) = ctx.session_store {
                    let snap = build_persisted_session(
                        &req.session_id,
                        ctx.engine.workspace_root(),
                        &session_title,
                        created_at_ms,
                        ctx.provider_config,
                        current_mode,
                        plan_state,
                        AgentSessionStatus::AwaitingPlanApproval,
                        &messages,
                        &transcript,
                        &plan,
                        &proposed_plan_summary,
                        &all_tool_calls,
                        &staged_patches,
                        finalize_usage_detailed(
                            total_input,
                            total_output,
                            total_cache_create,
                            total_cache_read,
                            total_thinking,
                            total_tokens_sum,
                            (has_cost && all_costs_known).then_some(total_cost),
                        ),
                        &budget_cfg,
                        &live_budget,
                        &checkpoints,
                        &blocked_tools,
                        &touched_files,
                    );
                    let _ = store.save_session(&snap);
                }

                let decision = if let Some(cb) = ctx.plan_approver {
                    tokio::select! {
                        biased;
                        _ = ctx.cancel.cancelled() => AgentPlanDecision::Reject,
                        dec = cb(plan_summary, plan.clone()) => dec,
                    }
                } else {
                    // Without an interactive approver, stop cleanly after presenting the plan (never write unapproved!).
                    break;
                };

                match decision {
                    AgentPlanDecision::Approve { modified_steps } => {
                        if let Some(steps) = modified_steps
                            && !steps.is_empty()
                        {
                            plan = steps;
                        }
                        current_mode = AgentMode::Execute;
                        plan_state = AgentPlanState::Approved;
                        emit_ev(AgentEvent::PlanUpdated {
                            steps: plan.clone(),
                        });
                        emit_ev(AgentEvent::PlanApproved {
                            steps: plan.clone(),
                        });
                        let approval_text = format_plan_approval_message(&plan);
                        messages.push(ChatMessage {
                            id: next_transcript_id("plan-approved"),
                            role: ChatRole::User,
                            content: approval_text.clone(),
                            timestamp: now_epoch_ms().to_string(),
                            blocks: vec![ChatContentBlock::Text {
                                text: approval_text.clone(),
                            }],
                        });
                        transcript.push(AgentTranscriptEntry {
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
                        continue;
                    }
                    AgentPlanDecision::Revise { feedback } => {
                        plan_state = AgentPlanState::Planning;
                        let revise_text = format!(
                            "Please revise the plan based on user feedback (remain in Plan mode with read-only tools): {feedback}"
                        );
                        messages.push(ChatMessage {
                            id: next_transcript_id("plan-revise"),
                            role: ChatRole::User,
                            content: revise_text.clone(),
                            timestamp: now_epoch_ms().to_string(),
                            blocks: vec![ChatContentBlock::Text { text: revise_text }],
                        });
                        continue;
                    }
                    AgentPlanDecision::Reject => {
                        plan_state = AgentPlanState::Rejected;
                        cancelled = true;
                        cancel_reason = "Plan rejected by user".to_string();
                        break;
                    }
                }
            }
            break;
        }

        // Execute tool calls: consecutive read-only calls run IN PARALLEL; mutating/exec/plan calls run SERIALLY.
        let mut tool_result_blocks: Vec<ChatContentBlock> =
            Vec::with_capacity(turn_output.tool_calls.len());
        let mut plan_rejected = false;
        let mut idx = 0usize;

        while idx < turn_output.tool_calls.len() {
            // 1. Check if we can batch consecutive parallel-safe read-only calls.
            let batch_start = idx;
            while idx < turn_output.tool_calls.len()
                && is_parallel_read_eligible(
                    &turn_output.tool_calls[idx],
                    ctx.engine.workspace_trusted(),
                )
            {
                idx += 1;
            }

            if idx > batch_start {
                let batch = &turn_output.tool_calls[batch_start..idx];
                // Emit ToolCallStarted for every call in the parallel batch.
                for call_req in batch {
                    let tool_kind = map_tool_name_to_kind(&call_req.name);
                    emit_ev(AgentEvent::ToolCallStarted {
                        call: AgentToolCall {
                            id: call_req.id.clone(),
                            tool: tool_kind,
                            arguments: call_req.arguments.clone(),
                            approved: true,
                            blocked_reason: None,
                            output_preview: None,
                            approval_preview: None,
                        },
                    });
                }

                // Execute all read calls in this batch concurrently!
                let staged_snapshot = staged_patches.clone();
                let remaining_budget_tokens =
                    budget_cfg.max_tokens.saturating_sub(total_tokens_sum);
                let remaining_budget_cost = budget_cfg
                    .max_cost_usd
                    .map(|max_c| (max_c - total_cost).max(0.0));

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
                        emit_ev(AgentEvent::SubagentStarted {
                            call_id: call_req.id.clone(),
                            prompt: sub_prompt,
                        });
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
                        &bg_jobs,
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
                    excluded_by_ignore = excluded_by_ignore.saturating_add(outcome.ignored);
                    redacted_secrets = redacted_secrets.saturating_add(outcome.redactions);
                    if let Some(rel) = outcome.touched_path {
                        touched_files.insert(rel);
                    }
                    if let Some(sub_usage) = outcome.subagent_usage {
                        total_input =
                            total_input.saturating_add(sub_usage.input_tokens.unwrap_or(0));
                        total_output =
                            total_output.saturating_add(sub_usage.output_tokens.unwrap_or(0));
                        total_tokens_sum =
                            total_tokens_sum.saturating_add(sub_usage.total_tokens.unwrap_or(0));
                        if let Some(c) = sub_usage.estimated_cost_usd {
                            total_cost += c;
                            has_cost = true;
                        }
                    }

                    match outcome.result {
                        Ok(out) => {
                            let preview: String = out.chars().take(240).collect();
                            if call_req.name == "task" {
                                emit_ev(AgentEvent::SubagentCompleted {
                                    call_id: call_req.id.clone(),
                                    summary: preview.clone(),
                                });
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
                            all_tool_calls.push(record.clone());
                            emit_ev(AgentEvent::ToolCallCompleted { call: record });
                            transcript.push(AgentTranscriptEntry {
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
                                arguments_preview: Some(truncate_inline(
                                    &call_req.arguments.to_string(),
                                    220,
                                )),
                                output_preview: Some(preview),
                            });
                            estimated_used_tokens =
                                estimated_used_tokens.saturating_add(estimate_tokens(&out));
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
                            all_tool_calls.push(record);
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: err_msg.clone(),
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                        }
                    }
                }
                continue;
            }

            // 2. Serial execution for mutating, command, plan-control, MCP, or restricted calls.
            let call_req = &turn_output.tool_calls[idx];
            idx += 1;
            let tool_kind = map_tool_name_to_kind(&call_req.name);

            // Plan-Mode / Read-only subagent HARD BLOCK on any mutating or exec tool!
            if (current_mode == AgentMode::Plan || req.read_only_subagent)
                && tool_kind.is_mutating_or_exec()
            {
                let reason = format!(
                    "Tool '{}' is blocked in Plan Mode (read-only). Submit a plan via submit_plan and wait for user approval before modifying files or running commands.",
                    call_req.name
                );
                blocked_tools.push(tool_kind);
                emit_ev(AgentEvent::ToolCallBlocked {
                    call_id: call_req.id.clone(),
                    tool: tool_kind,
                    reason: reason.clone(),
                });
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: reason,
                    is_error: true,
                });
                continue;
            }

            // Special non-writing control tool: `propose_memory` (NEVER writes to disk; requires user confirmation!)
            if call_req.name == "propose_memory" {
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
                    emit_ev(AgentEvent::ToolCallBlocked {
                        call_id: call_req.id.clone(),
                        tool: AgentToolKind::ProposeMemory,
                        reason: err_msg.clone(),
                    });
                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                        tool_use_id: call_req.id.clone(),
                        tool_name: Some(call_req.name.clone()),
                        content: err_msg,
                        is_error: true,
                    });
                    continue;
                }

                let (clean_title, red1) = redact_agent_secrets(raw_title);
                let (clean_content, red2) = redact_agent_secrets(raw_content);
                let (clean_reason, red3) = redact_agent_secrets(raw_reason);
                redacted_secrets = redacted_secrets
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
                emit_ev(AgentEvent::MemoryProposed {
                    proposal: proposal.clone(),
                });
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
                all_tool_calls.push(record.clone());
                emit_ev(AgentEvent::ToolCallCompleted { call: record });
                transcript.push(AgentTranscriptEntry {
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
                continue;
            }

            // Special control tool: `submit_plan`
            if call_req.name == "submit_plan" {
                let (plan_summary, submitted_steps) = parse_submitted_plan(&call_req.arguments);
                plan = submitted_steps;
                proposed_plan_summary = Some(plan_summary.clone());
                plan_state = AgentPlanState::AwaitingApproval;
                emit_ev(AgentEvent::PlanUpdated {
                    steps: plan.clone(),
                });
                emit_ev(AgentEvent::PlanApprovalRequested {
                    summary: plan_summary.clone(),
                    steps: plan.clone(),
                });
                if let Some(store) = ctx.session_store {
                    let cur_budget = build_budget_status(
                        turns_completed,
                        total_tokens_sum,
                        total_cost,
                        has_cost && all_costs_known,
                        (system_tokens + tool_tokens + estimate_messages_tokens(&messages)) as u64,
                        compactions_count,
                        total_cache_read,
                        total_cache_create,
                        total_thinking,
                        &budget_cfg,
                    );
                    let snap = build_persisted_session(
                        &req.session_id,
                        ctx.engine.workspace_root(),
                        &session_title,
                        created_at_ms,
                        ctx.provider_config,
                        current_mode,
                        plan_state,
                        AgentSessionStatus::AwaitingPlanApproval,
                        &messages,
                        &transcript,
                        &plan,
                        &proposed_plan_summary,
                        &all_tool_calls,
                        &staged_patches,
                        finalize_usage_detailed(
                            total_input,
                            total_output,
                            total_cache_create,
                            total_cache_read,
                            total_thinking,
                            total_tokens_sum,
                            (has_cost && all_costs_known).then_some(total_cost),
                        ),
                        &budget_cfg,
                        &cur_budget,
                        &checkpoints,
                        &blocked_tools,
                        &touched_files,
                    );
                    let _ = store.save_session(&snap);
                }

                let decision = if let Some(cb) = ctx.plan_approver {
                    tokio::select! {
                        biased;
                        _ = ctx.cancel.cancelled() => AgentPlanDecision::Reject,
                        dec = cb(plan_summary.clone(), plan.clone()) => dec,
                    }
                } else {
                    AgentPlanDecision::Reject
                };

                let (result_msg, is_error) = match decision {
                    AgentPlanDecision::Approve { modified_steps } => {
                        if let Some(steps) = modified_steps
                            && !steps.is_empty()
                        {
                            plan = steps;
                        }
                        current_mode = AgentMode::Execute;
                        plan_state = AgentPlanState::Approved;
                        emit_ev(AgentEvent::PlanUpdated {
                            steps: plan.clone(),
                        });
                        emit_ev(AgentEvent::PlanApproved {
                            steps: plan.clone(),
                        });
                        transcript.push(AgentTranscriptEntry {
                            id: next_transcript_id("plan"),
                            kind: AgentTranscriptKind::Plan,
                            timestamp_ms: now_epoch_ms(),
                            text: format!("Plan approved: {plan_summary}"),
                            tool_name: Some("submit_plan".to_string()),
                            call_id: Some(call_req.id.clone()),
                            status: Some("approved".to_string()),
                            checkpoint_id: None,
                            arguments_preview: None,
                            output_preview: Some(format!("{} step(s)", plan.len())),
                        });
                        (format_plan_approval_message(&plan), false)
                    }
                    AgentPlanDecision::Revise { feedback } => {
                        plan_state = AgentPlanState::Planning;
                        (
                            format!(
                                "User requested plan revision (remain in Plan Mode with read-only tools): {feedback}"
                            ),
                            false,
                        )
                    }
                    AgentPlanDecision::Reject => {
                        plan_state = AgentPlanState::Rejected;
                        plan_rejected = true;
                        cancelled = true;
                        cancel_reason = "Plan rejected by user".to_string();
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
                all_tool_calls.push(call_record.clone());
                emit_ev(AgentEvent::ToolCallCompleted { call: call_record });
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: result_msg,
                    is_error,
                });
                continue;
            }

            // 2a. Unconditional Workspace Trust gate.
            if !ctx.engine.workspace_trusted() && tool_kind.requires_workspace_trust() {
                let reason = format!(
                    "Tool '{}' is blocked in Restricted Mode because the workspace is untrusted.",
                    call_req.name
                );
                blocked_tools.push(tool_kind);
                emit_ev(AgentEvent::ToolCallBlocked {
                    call_id: call_req.id.clone(),
                    tool: tool_kind,
                    reason: reason.clone(),
                });
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: reason,
                    is_error: true,
                });
                continue;
            }

            // 2b. Pre-compute concrete diff/command preview BEFORE approval gate.
            let mut prepared_edit_patches: Option<(Vec<AiFilePatch>, String)> = None;
            let approval_preview: Option<String> = match call_req.name.as_str() {
                "edit_file" => {
                    match prepare_edit_file(ctx.engine, &staged_patches, &call_req.arguments) {
                        Ok(prep) => {
                            let preview = prep.diff_preview.clone();
                            prepared_edit_patches = Some((vec![prep.patch], prep.summary_msg));
                            Some(preview)
                        }
                        Err(err_msg) => {
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: err_msg.clone(),
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                            continue;
                        }
                    }
                }
                "write_file" => {
                    match prepare_write_file(ctx.engine, &staged_patches, &call_req.arguments) {
                        Ok(prep) => {
                            let preview = prep.diff_preview.clone();
                            prepared_edit_patches = Some((vec![prep.patch], prep.summary_msg));
                            Some(preview)
                        }
                        Err(err_msg) => {
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: err_msg.clone(),
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                            continue;
                        }
                    }
                }
                "propose_edit" => {
                    match prepare_legacy_propose_edit(ctx.engine, &call_req.arguments) {
                        Ok((patch, diff_preview, summary_msg)) => {
                            prepared_edit_patches = Some((vec![patch], summary_msg));
                            Some(diff_preview)
                        }
                        Err(err_msg) => {
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: err_msg.clone(),
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                            continue;
                        }
                    }
                }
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
                                excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                                let msg = format!(
                                    "Refusing rename_symbol on file excluded by .dcaiignore / .aiignore: {rel_path}"
                                );
                                emit_ev(AgentEvent::ToolCallBlocked {
                                    call_id: call_req.id.clone(),
                                    tool: tool_kind,
                                    reason: msg.clone(),
                                });
                                all_tool_calls.push(AgentToolCall {
                                    id: call_req.id.clone(),
                                    tool: tool_kind,
                                    arguments: call_req.arguments.clone(),
                                    approved: false,
                                    blocked_reason: Some(msg.clone()),
                                    output_preview: None,
                                    approval_preview: None,
                                });
                                tool_result_blocks.push(ChatContentBlock::ToolResult {
                                    tool_use_id: call_req.id.clone(),
                                    tool_name: Some(call_req.name.clone()),
                                    content: msg,
                                    is_error: true,
                                });
                                continue;
                            }
                            match tool_host
                                .rename_symbol(
                                    ctx.engine.workspace_root(),
                                    &rel_path,
                                    line,
                                    col,
                                    new_name,
                                )
                                .await
                            {
                                Ok(edits) if !edits.is_empty() => {
                                    let mut patches_vec = Vec::with_capacity(edits.len());
                                    let mut previews = Vec::with_capacity(edits.len());
                                    for edit in edits {
                                        let norm = normalize_rel_path(&edit.file_path);
                                        if ctx.engine.is_path_ignored(&norm) {
                                            excluded_by_ignore =
                                                excluded_by_ignore.saturating_add(1);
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
                                        let msg = "rename_symbol produced no editable non-ignored file changes.".to_string();
                                        emit_ev(AgentEvent::ToolCallBlocked {
                                            call_id: call_req.id.clone(),
                                            tool: tool_kind,
                                            reason: msg.clone(),
                                        });
                                        all_tool_calls.push(AgentToolCall {
                                            id: call_req.id.clone(),
                                            tool: tool_kind,
                                            arguments: call_req.arguments.clone(),
                                            approved: false,
                                            blocked_reason: Some(msg.clone()),
                                            output_preview: None,
                                            approval_preview: None,
                                        });
                                        tool_result_blocks.push(ChatContentBlock::ToolResult {
                                            tool_use_id: call_req.id.clone(),
                                            tool_name: Some(call_req.name.clone()),
                                            content: msg,
                                            is_error: true,
                                        });
                                        continue;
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
                                    let msg =
                                        "rename_symbol returned no workspace edits.".to_string();
                                    emit_ev(AgentEvent::ToolCallBlocked {
                                        call_id: call_req.id.clone(),
                                        tool: tool_kind,
                                        reason: msg.clone(),
                                    });
                                    all_tool_calls.push(AgentToolCall {
                                        id: call_req.id.clone(),
                                        tool: tool_kind,
                                        arguments: call_req.arguments.clone(),
                                        approved: false,
                                        blocked_reason: Some(msg.clone()),
                                        output_preview: None,
                                        approval_preview: None,
                                    });
                                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                                        tool_use_id: call_req.id.clone(),
                                        tool_name: Some(call_req.name.clone()),
                                        content: msg,
                                        is_error: true,
                                    });
                                    continue;
                                }
                                Err(err_msg) => {
                                    emit_ev(AgentEvent::ToolCallBlocked {
                                        call_id: call_req.id.clone(),
                                        tool: tool_kind,
                                        reason: err_msg.clone(),
                                    });
                                    all_tool_calls.push(AgentToolCall {
                                        id: call_req.id.clone(),
                                        tool: tool_kind,
                                        arguments: call_req.arguments.clone(),
                                        approved: false,
                                        blocked_reason: Some(err_msg.clone()),
                                        output_preview: None,
                                        approval_preview: None,
                                    });
                                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                                        tool_use_id: call_req.id.clone(),
                                        tool_name: Some(call_req.name.clone()),
                                        content: err_msg,
                                        is_error: true,
                                    });
                                    continue;
                                }
                            }
                        }
                        Ok(_) => {
                            let msg = "rename_symbol requires a non-empty new_name".to_string();
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: msg.clone(),
                            });
                            all_tool_calls.push(AgentToolCall {
                                id: call_req.id.clone(),
                                tool: tool_kind,
                                arguments: call_req.arguments.clone(),
                                approved: false,
                                blocked_reason: Some(msg.clone()),
                                output_preview: None,
                                approval_preview: None,
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: msg,
                                is_error: true,
                            });
                            continue;
                        }
                        Err(err_msg) => {
                            emit_ev(AgentEvent::ToolCallBlocked {
                                call_id: call_req.id.clone(),
                                tool: tool_kind,
                                reason: err_msg.clone(),
                            });
                            all_tool_calls.push(AgentToolCall {
                                id: call_req.id.clone(),
                                tool: tool_kind,
                                arguments: call_req.arguments.clone(),
                                approved: false,
                                blocked_reason: Some(err_msg.clone()),
                                output_preview: None,
                                approval_preview: None,
                            });
                            tool_result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call_req.id.clone(),
                                tool_name: Some(call_req.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                            continue;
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
                    emit_ev(AgentEvent::ToolCallStarted {
                        call: call_record.clone(),
                    });
                    true
                }
                Err(_) => {
                    emit_ev(AgentEvent::ToolCallRequested {
                        call: call_record.clone(),
                    });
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
                blocked_tools.push(tool_kind);
                call_record.blocked_reason = Some(reason.clone());
                all_tool_calls.push(call_record);
                emit_ev(AgentEvent::ToolCallBlocked {
                    call_id: call_req.id.clone(),
                    tool: tool_kind,
                    reason: reason.clone(),
                });
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: reason,
                    is_error: true,
                });
                continue;
            }

            call_record.approved = true;

            // 2d. Execute approved serial tool!
            let tool_output: Result<String, String> = if let Some((patches_vec, summary_msg)) =
                prepared_edit_patches
            {
                for patch in patches_vec {
                    touched_files.insert(patch.file_path.clone());
                    staged_patches.insert(patch.file_path.clone(), patch);
                }
                let cs = build_change_set(&session_title, turns_completed, &staged_patches);
                emit_ev(AgentEvent::ChangeSetProposed { change_set: cs });
                Ok(summary_msg)
            } else {
                match call_req.name.as_str() {
                    "run_command" => {
                        execute_sandboxed_command_v2(ctx.engine, &bg_jobs, &call_req.arguments)
                            .await
                    }
                    "stop_command" => execute_stop_command(&bg_jobs, &call_req.arguments).await,
                    "run_tests" => {
                        let filter = call_req.arguments.get("filter").and_then(Value::as_str);
                        let file_path = call_req
                            .arguments
                            .get("file_path")
                            .or_else(|| call_req.arguments.get("filePath"))
                            .and_then(Value::as_str);
                        let framework = call_req.arguments.get("framework").and_then(Value::as_str);
                        tool_host
                            .run_tests(
                                ctx.engine.workspace_root(),
                                filter,
                                file_path,
                                framework,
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
                    all_tool_calls.push(call_record.clone());
                    emit_ev(AgentEvent::ToolCallCompleted { call: call_record });
                    transcript.push(AgentTranscriptEntry {
                        id: next_transcript_id("tool"),
                        kind: AgentTranscriptKind::ToolCall,
                        timestamp_ms: now_epoch_ms(),
                        text: format!("Executed {}", call_req.name),
                        tool_name: Some(call_req.name.clone()),
                        call_id: Some(call_req.id.clone()),
                        status: Some("completed".to_string()),
                        checkpoint_id: None,
                        arguments_preview: approval_preview.or_else(|| {
                            Some(truncate_inline(&call_req.arguments.to_string(), 220))
                        }),
                        output_preview: Some(preview),
                    });
                    estimated_used_tokens =
                        estimated_used_tokens.saturating_add(estimate_tokens(&out));
                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                        tool_use_id: call_req.id.clone(),
                        tool_name: Some(call_req.name.clone()),
                        content: out,
                        is_error: false,
                    });
                }
                Err(err_msg) => {
                    call_record.blocked_reason = Some(err_msg.clone());
                    all_tool_calls.push(call_record);
                    emit_ev(AgentEvent::ToolCallBlocked {
                        call_id: call_req.id.clone(),
                        tool: tool_kind,
                        reason: err_msg.clone(),
                    });
                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                        tool_use_id: call_req.id.clone(),
                        tool_name: Some(call_req.name.clone()),
                        content: err_msg,
                        is_error: true,
                    });
                }
            }
        }

        // Protocol-faithful ToolResult message: empty `content`, structured `ChatContentBlock::ToolResult` blocks ONLY.
        messages.push(ChatMessage {
            id: format!("agent-tool-results-{turns_completed}"),
            role: ChatRole::User,
            content: String::new(),
            timestamp: now_epoch_ms().to_string(),
            blocks: tool_result_blocks,
        });

        let post_turn_budget = build_budget_status(
            turns_completed,
            total_tokens_sum,
            total_cost,
            has_cost && all_costs_known,
            (system_tokens + tool_tokens + estimate_messages_tokens(&messages)) as u64,
            compactions_count,
            total_cache_read,
            total_cache_create,
            total_thinking,
            &budget_cfg,
        );
        emit_ev(AgentEvent::BudgetUpdated {
            status: post_turn_budget.clone(),
        });

        // Persist session snapshot after every turn.
        if !req.read_only_subagent
            && let Some(store) = ctx.session_store
        {
            let snap = build_persisted_session(
                &req.session_id,
                ctx.engine.workspace_root(),
                &session_title,
                created_at_ms,
                ctx.provider_config,
                current_mode,
                plan_state,
                if current_mode == AgentMode::Plan {
                    AgentSessionStatus::Planning
                } else {
                    AgentSessionStatus::Running
                },
                &messages,
                &transcript,
                &plan,
                &proposed_plan_summary,
                &all_tool_calls,
                &staged_patches,
                finalize_usage_detailed(
                    total_input,
                    total_output,
                    total_cache_create,
                    total_cache_read,
                    total_thinking,
                    total_tokens_sum,
                    (has_cost && all_costs_known).then_some(total_cost),
                ),
                &budget_cfg,
                &post_turn_budget,
                &checkpoints,
                &blocked_tools,
                &touched_files,
            );
            let _ = store.save_session(&snap);
            emit_ev(AgentEvent::SessionPersisted {
                session_id: req.session_id.clone(),
            });
        }

        if plan_rejected {
            break;
        }

        // Check configurable budget (tokens, cost, runtime) before launching the next LLM turn!
        if let Some(exceeded_reason) = post_turn_budget.exceeded_reason() {
            emit_ev(AgentEvent::BudgetExceeded {
                reason: exceeded_reason.clone(),
                status: post_turn_budget.clone(),
            });
            if !req.read_only_subagent
                && let Some(store) = ctx.session_store
            {
                let snap = build_persisted_session(
                    &req.session_id,
                    ctx.engine.workspace_root(),
                    &session_title,
                    created_at_ms,
                    ctx.provider_config,
                    current_mode,
                    plan_state,
                    AgentSessionStatus::BudgetPaused,
                    &messages,
                    &transcript,
                    &plan,
                    &proposed_plan_summary,
                    &all_tool_calls,
                    &staged_patches,
                    finalize_usage_detailed(
                        total_input,
                        total_output,
                        total_cache_create,
                        total_cache_read,
                        total_thinking,
                        total_tokens_sum,
                        (has_cost && all_costs_known).then_some(total_cost),
                    ),
                    &budget_cfg,
                    &post_turn_budget,
                    &checkpoints,
                    &blocked_tools,
                    &touched_files,
                );
                let _ = store.save_session(&snap);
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
                        budget_cfg.max_tokens = budget_cfg.max_tokens.saturating_add(add_tokens);
                    } else if post_turn_budget.used_tokens >= budget_cfg.max_tokens {
                        budget_cfg.max_tokens = budget_cfg.max_tokens.saturating_add(50_000);
                    }
                    if let Some(add_c) = add_cost_usd
                        && add_c > 0.0
                    {
                        budget_cfg.max_cost_usd =
                            Some(budget_cfg.max_cost_usd.unwrap_or(0.0) + add_c);
                    }
                    if let Some(add_d) = add_duration_secs
                        && add_d > 0
                    {
                        budget_cfg.max_duration_secs = Some(
                            budget_cfg
                                .max_duration_secs
                                .unwrap_or(0)
                                .saturating_add(add_d),
                        );
                    }
                    let extended_status = build_budget_status(
                        turns_completed,
                        total_tokens_sum,
                        total_cost,
                        has_cost && all_costs_known,
                        post_turn_budget.context_tokens_estimate,
                        compactions_count,
                        total_cache_read,
                        total_cache_create,
                        total_thinking,
                        &budget_cfg,
                    );
                    emit_ev(AgentEvent::BudgetUpdated {
                        status: extended_status,
                    });
                }
                AgentBudgetDecision::Abort => {
                    cancelled = true;
                    cancel_reason = format!("Stopped after budget limit: {exceeded_reason}");
                    break;
                }
            }
        }
    }

    // Ensure all background sandbox jobs are stopped cleanly when loop ends or cancels.
    bg_jobs.kill_all();

    let change_set = (!staged_patches.is_empty())
        .then(|| build_change_set(&session_title, turns_completed, &staged_patches));

    let final_budget_status = build_budget_status(
        turns_completed,
        total_tokens_sum,
        total_cost,
        has_cost && all_costs_known,
        estimate_messages_tokens(&messages) as u64,
        compactions_count,
        total_cache_read,
        total_cache_create,
        total_thinking,
        &budget_cfg,
    );
    let final_usage = finalize_usage_detailed(
        total_input,
        total_output,
        total_cache_create,
        total_cache_read,
        total_thinking,
        total_tokens_sum,
        (has_cost && all_costs_known).then_some(total_cost),
    );

    if cancelled {
        for step in &mut plan {
            if matches!(
                step.status,
                AgentStepStatus::Pending | AgentStepStatus::InProgress
            ) {
                step.status = AgentStepStatus::Cancelled;
            }
        }
        emit_ev(AgentEvent::Cancelled {
            reason: cancel_reason.clone(),
        });
        if final_summary.trim().is_empty() {
            final_summary = cancel_reason;
        }
    } else {
        for step in &mut plan {
            if matches!(
                step.status,
                AgentStepStatus::Pending | AgentStepStatus::InProgress
            ) {
                step.status = AgentStepStatus::Completed;
            }
        }
        if !plan.is_empty() {
            emit_ev(AgentEvent::PlanUpdated {
                steps: plan.clone(),
            });
        }
        if final_summary.trim().is_empty() {
            final_summary = format!(
                "Completed agent run for \"{}\" ({} file patch(es) staged across {} turn(s)).",
                session_title,
                change_set.as_ref().map_or(0, |cs| cs.files.len()),
                turns_completed
            );
        }
        emit_ev(AgentEvent::Completed {
            summary: final_summary.clone(),
        });
    }

    // Persist final session state to disk.
    if !req.read_only_subagent
        && let Some(store) = ctx.session_store
    {
        let final_status = if cancelled {
            AgentSessionStatus::Cancelled
        } else if plan_state == AgentPlanState::AwaitingApproval {
            AgentSessionStatus::AwaitingPlanApproval
        } else {
            AgentSessionStatus::Completed
        };
        let snap = build_persisted_session(
            &req.session_id,
            ctx.engine.workspace_root(),
            &session_title,
            created_at_ms,
            ctx.provider_config,
            current_mode,
            plan_state,
            final_status,
            &messages,
            &transcript,
            &plan,
            &proposed_plan_summary,
            &all_tool_calls,
            &staged_patches,
            final_usage.clone(),
            &budget_cfg,
            &final_budget_status,
            &checkpoints,
            &blocked_tools,
            &touched_files,
        );
        let _ = store.save_session(&snap);
        emit_ev(AgentEvent::SessionPersisted {
            session_id: req.session_id.clone(),
        });
    }

    Ok(LiveAgentSessionResult {
        session_id: req.session_id,
        mode: current_mode,
        plan_state,
        plan,
        events,
        change_set,
        budget: TokenBudgetSummary {
            used_tokens: final_budget_status.used_tokens as usize,
            max_tokens: budget_cfg.max_tokens as usize,
            excluded_by_ignore,
            redacted_secrets,
        },
        budget_status: final_budget_status,
        usage: final_usage,
        blocked_tools,
        cancelled,
        assistant_summary: final_summary,
        transcript,
        checkpoints,
    })
}

struct ReadToolOutcome {
    result: Result<String, String>,
    ignored: usize,
    redactions: usize,
    touched_path: Option<String>,
    subagent_usage: Option<AiUsageMetrics>,
}

#[allow(clippy::too_many_arguments)]
async fn execute_read_only_tool_call(
    call_req: &LlmToolCallRequest,
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    index_db_path: Option<&Path>,
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    tool_host: &dyn AgentToolHost,
    bg_jobs: &BackgroundJobManager,
    provider_config: &ApiProviderConfig,
    api_key: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    parent_depth: u8,
    remaining_budget_tokens: u64,
    remaining_budget_cost: Option<f64>,
) -> ReadToolOutcome {
    match call_req.name.as_str() {
        "read_file" => {
            let ws = engine.workspace_root().to_path_buf();
            let rules = engine.ignore_rules().clone();
            let staged = staged_patches.clone();
            let args = call_req.arguments.clone();
            let joined = tokio::task::spawn_blocking(move || {
                execute_read_file_in_workspace(&ws, &rules, &staged, &args)
            })
            .await
            .map_err(|err| format!("read_file task join error: {err}"))
            .and_then(|inner| inner);
            match joined {
                Ok((out, ignored, red, touched)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: red,
                    touched_path: touched,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "grep" => {
            let ws = engine.workspace_root().to_path_buf();
            let rules = engine.ignore_rules().clone();
            let args = call_req.arguments.clone();
            let joined =
                tokio::task::spawn_blocking(move || execute_grep_in_workspace(&ws, &rules, &args))
                    .await
                    .map_err(|err| format!("grep task join error: {err}"))
                    .and_then(|inner| inner);
            match joined {
                Ok((out, ignored, red)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: red,
                    touched_path: None,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "glob" => {
            let ws = engine.workspace_root().to_path_buf();
            let rules = engine.ignore_rules().clone();
            let args = call_req.arguments.clone();
            let joined =
                tokio::task::spawn_blocking(move || execute_glob_in_workspace(&ws, &rules, &args))
                    .await
                    .map_err(|err| format!("glob task join error: {err}"))
                    .and_then(|inner| inner);
            match joined {
                Ok((out, ignored)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "codebase_search" => {
            let ws = engine.workspace_root();
            let rules = engine.ignore_rules();
            let outcome = execute_codebase_search(
                ws,
                rules,
                index_db_path,
                embed_config,
                embed_api_key,
                &call_req.arguments,
            )
            .await;
            match outcome {
                Ok((out, ignored, red)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: red,
                    touched_path: None,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "search_workspace" => {
            let ws = engine.workspace_root().to_path_buf();
            let rules = engine.ignore_rules().clone();
            let db = index_db_path.map(Path::to_path_buf);
            let args = call_req.arguments.clone();
            let joined = tokio::task::spawn_blocking(move || {
                execute_search_workspace(&ws, &rules, db.as_deref(), &args)
            })
            .await
            .map_err(|err| format!("search_workspace task join error: {err}"))
            .and_then(|inner| inner);
            match joined {
                Ok((out, ignored, red)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: red,
                    touched_path: None,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "list_files" => {
            let ws = engine.workspace_root().to_path_buf();
            let rules = engine.ignore_rules().clone();
            let args = call_req.arguments.clone();
            let joined = tokio::task::spawn_blocking(move || {
                execute_list_files_in_workspace(&ws, &rules, &args)
            })
            .await
            .map_err(|err| format!("list_files task join error: {err}"))
            .and_then(|inner| inner);
            match joined {
                Ok((out, ignored)) => ReadToolOutcome {
                    result: Ok(out),
                    ignored,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
                Err(e) => ReadToolOutcome {
                    result: Err(e),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        "get_diagnostics" => {
            let rel = call_req
                .arguments
                .get("path")
                .or_else(|| call_req.arguments.get("file_path"))
                .and_then(Value::as_str)
                .map(normalize_rel_path)
                .filter(|s| !s.is_empty());
            if let Some(ref p) = rel
                && engine.is_path_ignored(p)
            {
                return ReadToolOutcome {
                    result: Err(format!("File excluded by .dcaiignore / .aiignore: {p}")),
                    ignored: 1,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                };
            }
            let mut ignored = 0usize;
            let mut redactions = 0usize;
            let res = tool_host
                .get_diagnostics(engine.workspace_root(), rel.as_deref())
                .await
                .map(|s| {
                    let (filtered, ign) = filter_ignored_path_prefixed_lines(&s, engine);
                    ignored = ign;
                    let (clean, red) = redact_agent_secrets(&filtered);
                    redactions = red;
                    truncate_tool_output(&clean)
                });
            ReadToolOutcome {
                result: res,
                ignored,
                redactions,
                touched_path: rel,
                subagent_usage: None,
            }
        }
        "find_references" => match parse_line_col_args(&call_req.arguments) {
            Ok((rel, line, col)) => {
                if engine.is_path_ignored(&rel) {
                    return ReadToolOutcome {
                        result: Err(format!("File excluded by .dcaiignore / .aiignore: {rel}")),
                        ignored: 1,
                        redactions: 0,
                        touched_path: None,
                        subagent_usage: None,
                    };
                }
                let inc_decl = call_req
                    .arguments
                    .get("include_declaration")
                    .or_else(|| call_req.arguments.get("includeDeclaration"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let mut ignored = 0usize;
                let mut redactions = 0usize;
                let res = tool_host
                    .find_references(engine.workspace_root(), &rel, line, col, inc_decl)
                    .await
                    .map(|s| {
                        let (filtered, ign) = filter_ignored_path_prefixed_lines(&s, engine);
                        ignored = ign;
                        let (clean, red) = redact_agent_secrets(&filtered);
                        redactions = red;
                        truncate_tool_output(&clean)
                    });
                ReadToolOutcome {
                    result: res,
                    ignored,
                    redactions,
                    touched_path: Some(rel),
                    subagent_usage: None,
                }
            }
            Err(e) => ReadToolOutcome {
                result: Err(e),
                ignored: 0,
                redactions: 0,
                touched_path: None,
                subagent_usage: None,
            },
        },
        "go_to_definition" => match parse_line_col_args(&call_req.arguments) {
            Ok((rel, line, col)) => {
                if engine.is_path_ignored(&rel) {
                    return ReadToolOutcome {
                        result: Err(format!("File excluded by .dcaiignore / .aiignore: {rel}")),
                        ignored: 1,
                        redactions: 0,
                        touched_path: None,
                        subagent_usage: None,
                    };
                }
                let mut ignored = 0usize;
                let mut redactions = 0usize;
                let res = tool_host
                    .go_to_definition(engine.workspace_root(), &rel, line, col)
                    .await
                    .map(|s| {
                        let (filtered, ign) = filter_ignored_path_prefixed_lines(&s, engine);
                        ignored = ign;
                        let (clean, red) = redact_agent_secrets(&filtered);
                        redactions = red;
                        truncate_tool_output(&clean)
                    });
                ReadToolOutcome {
                    result: res,
                    ignored,
                    redactions,
                    touched_path: Some(rel),
                    subagent_usage: None,
                }
            }
            Err(e) => ReadToolOutcome {
                result: Err(e),
                ignored: 0,
                redactions: 0,
                touched_path: None,
                subagent_usage: None,
            },
        },
        "git_status" => {
            let mut ignored = 0usize;
            let mut redactions = 0usize;
            let res = tool_host
                .git_status(engine.workspace_root())
                .await
                .map(|s| {
                    let (filtered, ign) = filter_ignored_git_status_lines(&s, engine);
                    ignored = ign;
                    let (clean, red) = redact_agent_secrets(&filtered);
                    redactions = red;
                    truncate_tool_output(&clean)
                });
            ReadToolOutcome {
                result: res,
                ignored,
                redactions,
                touched_path: None,
                subagent_usage: None,
            }
        }
        "git_diff" => {
            let rel = call_req
                .arguments
                .get("path")
                .or_else(|| call_req.arguments.get("file_path"))
                .and_then(Value::as_str)
                .map(normalize_rel_path)
                .filter(|s| !s.is_empty());
            if let Some(ref p) = rel
                && engine.is_path_ignored(p)
            {
                return ReadToolOutcome {
                    result: Err(format!("File excluded by .dcaiignore / .aiignore: {p}")),
                    ignored: 1,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                };
            }
            let staged = call_req
                .arguments
                .get("staged")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut ignored = 0usize;
            let mut redactions = 0usize;
            let res = tool_host
                .git_diff(engine.workspace_root(), rel.as_deref(), staged)
                .await
                .map(|s| {
                    let (filtered, ign) = filter_ignored_diff_sections(&s, engine);
                    ignored = ign;
                    let (clean, red) = redact_agent_secrets(&filtered);
                    redactions = red;
                    truncate_tool_output(&clean)
                });
            ReadToolOutcome {
                result: res,
                ignored,
                redactions,
                touched_path: rel,
                subagent_usage: None,
            }
        }
        "get_command_output" => {
            let res = execute_get_command_output(bg_jobs, &call_req.arguments).await;
            ReadToolOutcome {
                result: res,
                ignored: 0,
                redactions: 0,
                touched_path: None,
                subagent_usage: None,
            }
        }
        "task" => {
            if parent_depth >= MAX_SUBAGENT_DEPTH {
                return ReadToolOutcome {
                    result: Err(format!(
                        "Subagent recursion depth limit ({MAX_SUBAGENT_DEPTH}) reached."
                    )),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                };
            }
            let sub_prompt = call_req
                .arguments
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if sub_prompt.is_empty() {
                return ReadToolOutcome {
                    result: Err("task subagent requires a non-empty prompt".to_string()),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                };
            }
            let requested_tokens = call_req
                .arguments
                .get("max_tokens")
                .or_else(|| call_req.arguments.get("maxTokens"))
                .and_then(Value::as_u64)
                .unwrap_or(32_000);
            let sub_max_tokens = requested_tokens
                .min((remaining_budget_tokens / 2).max(4_000))
                .max(2_000);
            let sub_req = AgentLoopV2Request {
                session_id: format!("subagent-{}", call_req.id),
                goal: sub_prompt.to_string(),
                mode: AgentMode::Execute,
                resume_session: None,
                budget: AgentBudgetConfig {
                    max_tokens: sub_max_tokens,
                    max_cost_usd: remaining_budget_cost.map(|c| (c / 2.0).max(0.05)),
                    max_duration_secs: Some(120),
                    context_window_override: None,
                    compaction_trigger_ratio: Some(DEFAULT_COMPACTION_TRIGGER_RATIO),
                },
                thinking: None,
                subagent_depth: parent_depth + 1,
                read_only_subagent: true,
                user_rules: Vec::new(),
                extra_context: ContextBundle::default(),
                embed_config: embed_config.cloned(),
                embed_api_key: embed_api_key.map(ToOwned::to_owned),
            };
            let sub_ctx = AgentLoopV2Context {
                engine,
                provider_config,
                api_key,
                transport,
                mcp_manager: None,
                index_db_path,
                tool_host: Some(tool_host),
                session_store: None,
                cancel,
                tool_approver: None,
                plan_approver: None,
                budget_approver: None,
            };
            match Box::pin(run_agent_loop_v2(sub_req, sub_ctx, |_| {})).await {
                Ok(sub_res) => {
                    let compact = format!(
                        "[Subagent result ({} turn(s), {} tokens)]:\n{}",
                        sub_res.budget_status.turns,
                        sub_res.budget_status.used_tokens,
                        sub_res.assistant_summary
                    );
                    ReadToolOutcome {
                        result: Ok(truncate_tool_output(&compact)),
                        ignored: sub_res.budget.excluded_by_ignore,
                        redactions: sub_res.budget.redacted_secrets,
                        touched_path: None,
                        subagent_usage: Some(sub_res.usage),
                    }
                }
                Err(e) => ReadToolOutcome {
                    result: Err(format!("Subagent failed: {}", e.message)),
                    ignored: 0,
                    redactions: 0,
                    touched_path: None,
                    subagent_usage: None,
                },
            }
        }
        other => ReadToolOutcome {
            result: Err(format!("Unsupported read-only tool '{other}'")),
            ignored: 0,
            redactions: 0,
            touched_path: None,
            subagent_usage: None,
        },
    }
}

fn is_parallel_read_eligible(call: &LlmToolCallRequest, workspace_trusted: bool) -> bool {
    if call.name == "submit_plan" || call.name == "propose_memory" {
        return false;
    }
    let kind = map_tool_name_to_kind(&call.name);
    if !kind.is_read_only() {
        return false;
    }
    if !workspace_trusted && kind.requires_workspace_trust() {
        return false;
    }
    true
}

/// Ensures every Assistant message appended to `messages` has protocol-valid structured blocks:
/// preserves Thinking / RedactedThinking / Text / ToolUse verbatim and guarantees 1:1 presence
/// of every emitted [`LlmToolCallRequest`].
pub(crate) fn ensure_protocol_valid_assistant_blocks(
    raw_blocks: &[ChatContentBlock],
    assistant_text: &str,
    tool_calls: &[LlmToolCallRequest],
) -> Vec<ChatContentBlock> {
    let mut blocks = raw_blocks.to_vec();
    let existing_tool_ids: BTreeSet<String> = blocks
        .iter()
        .filter_map(|b| match b {
            ChatContentBlock::ToolUse { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    for call in tool_calls {
        if !existing_tool_ids.contains(&call.id) {
            blocks.push(ChatContentBlock::ToolUse {
                id: call.id.clone(),
                name: call.name.clone(),
                input: call.arguments.clone(),
                thought_signature: call.thought_signature.clone(),
            });
        }
    }
    if blocks.is_empty() && !assistant_text.is_empty() {
        blocks.push(ChatContentBlock::Text {
            text: assistant_text.to_string(),
        });
    }
    blocks
}

/// Compacts older large `ToolResult` blocks when the estimated prompt approaches the model
/// context window, while preserving:
/// - the stable system/rules/tools prefix (untouched for prompt caching),
/// - message 0 (original user goal),
/// - the most recent turns verbatim, and
/// - exact 1:1 `ToolUse` / `ToolResult` ID pairing and `Thinking` / `RedactedThinking` blocks.
pub fn compact_history_if_needed(
    messages: &mut [ChatMessage],
    system_tokens: usize,
    tool_tokens: usize,
    context_window: usize,
    trigger_ratio: f64,
) -> Option<(usize, usize)> {
    if context_window == 0 || messages.len() <= COMPACTION_KEEP_RECENT_MESSAGES + 1 {
        return None;
    }
    let threshold = ((context_window as f64) * trigger_ratio).round() as usize;
    let before_total = system_tokens
        .saturating_add(tool_tokens)
        .saturating_add(estimate_messages_tokens(messages));
    if before_total <= threshold {
        return None;
    }

    let compact_end = messages
        .len()
        .saturating_sub(COMPACTION_KEEP_RECENT_MESSAGES);
    let mut compacted_blocks = 0usize;
    let mut saved_tokens = 0usize;

    for msg in &mut messages[1..compact_end] {
        for block in &mut msg.blocks {
            if let ChatContentBlock::ToolResult {
                tool_name, content, ..
            } = block
                && content.chars().count() > COMPACTION_MIN_TOOL_RESULT_CHARS
                && !content.starts_with("[compacted tool output:")
            {
                let old_tokens = estimate_tokens(content);
                let orig_chars = content.chars().count();
                let head: String = content.chars().take(COMPACTION_HEAD_CHARS).collect();
                let tail: String = content
                    .chars()
                    .rev()
                    .take(COMPACTION_TAIL_CHARS)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                let name_label = tool_name.as_deref().unwrap_or("tool");
                *content = format!(
                    "[compacted tool output: {name_label}, original {orig_chars} chars]\n{head}\n...\n{tail}"
                );
                let new_tokens = estimate_tokens(content);
                saved_tokens = saved_tokens.saturating_add(old_tokens.saturating_sub(new_tokens));
                compacted_blocks = compacted_blocks.saturating_add(1);
            }
        }
    }

    if compacted_blocks > 0 {
        Some((compacted_blocks, saved_tokens))
    } else {
        None
    }
}

fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    let mut total = 0usize;
    for msg in messages {
        if msg.blocks.is_empty() {
            total = total.saturating_add(estimate_tokens(&msg.content));
        } else {
            for blk in &msg.blocks {
                match blk {
                    ChatContentBlock::Text { text } => {
                        total = total.saturating_add(estimate_tokens(text));
                    }
                    ChatContentBlock::Thinking { thinking, .. } => {
                        total = total.saturating_add(estimate_tokens(thinking));
                    }
                    ChatContentBlock::RedactedThinking { data } => {
                        total = total.saturating_add(estimate_tokens(data));
                    }
                    ChatContentBlock::ToolUse { name, input, .. } => {
                        total = total
                            .saturating_add(estimate_tokens(name))
                            .saturating_add(estimate_tokens(&input.to_string()));
                    }
                    ChatContentBlock::ToolResult { content, .. } => {
                        total = total.saturating_add(estimate_tokens(content));
                    }
                }
            }
        }
    }
    total
}

fn build_agent_v2_system_prompt(
    workspace_root: &Path,
    workspace_trusted: bool,
    mode: AgentMode,
    read_only_subagent: bool,
) -> String {
    if read_only_subagent {
        return format!(
            "You are a focused, read-only research subagent inside Dev Commander for workspace `{}`. \
             Inspect files and symbols using read-only tools (`read_file`, `grep`, `glob`, `search_workspace`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`). \
             Return a concise, accurate summary grounded strictly in what you read. Do not fabricate code or attempt modifications.",
            workspace_root.display()
        );
    }

    match mode {
        AgentMode::Plan => format!(
            "You are Dev Commander's autonomous IDE coding agent operating in PLAN MODE (strictly read-only) on workspace `{}` (trusted: {}). \
             Inspect the codebase with read-only tools (`read_file`, `grep`, `glob`, `search_workspace`, `list_files`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`, `task`). \
             Do NOT attempt to edit files or run commands while in Plan Mode. \
             Once you understand the task, call `submit_plan` with a clear summary and concrete numbered steps for user approval before execution.",
            workspace_root.display(),
            workspace_trusted
        ),
        AgentMode::Execute => format!(
            "You are Dev Commander's autonomous IDE coding agent operating in EXECUTE MODE on workspace `{}` (trusted: {}). \
             Use `read_file` (with `start_line`/`end_line` for large files), `grep`, `glob`, `search_workspace`, and IDE LSP/Git tools to inspect code accurately. \
             Use `edit_file` (exact unique `old_string`/`new_string` replacement, or `replace_all: true`) to modify existing files and `write_file` to create new files; all edits are staged cleanly in the IDE Diff Review queue for user review. \
             Use `rename_symbol` for semantic cross-file renames, `run_tests` for structured workspace test runs, `run_command` (sandboxed, foreground or `background: true` + `get_command_output`/`stop_command`) for verification, and `task` to delegate isolated read-only research. \
             Never invent file contents you have not read. Follow all workspace project rules (`AGENTS.md`/`CLAUDE.md`/`GEMINI.md`).",
            workspace_root.display(),
            workspace_trusted
        ),
    }
}

fn parse_submitted_plan(args: &Value) -> (String, Vec<AgentPlanStep>) {
    let summary = args
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Proposed implementation plan")
        .to_string();

    let mut steps = Vec::new();
    if let Some(arr) = args.get("steps").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Implementation step")
                .to_string();
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let tool = item
                .get("tool")
                .and_then(Value::as_str)
                .map(map_tool_name_to_kind);
            steps.push(AgentPlanStep {
                id: format!("plan-step-{}", idx + 1),
                title,
                status: AgentStepStatus::Pending,
                tool,
                detail,
            });
        }
    }
    if steps.is_empty() {
        steps.push(AgentPlanStep {
            id: "plan-step-1".to_string(),
            title: summary.clone(),
            status: AgentStepStatus::Pending,
            tool: None,
            detail: None,
        });
    }
    (summary, steps)
}

fn derive_plan_steps_from_text(text: &str) -> Vec<AgentPlanStep> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let cleaned = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| {
                let (num, rest) = trimmed.split_once(". ")?;
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    Some(rest)
                } else {
                    None
                }
            });
        if let Some(item) = cleaned {
            let title = item.trim();
            if !title.is_empty() {
                steps.push(AgentPlanStep {
                    id: format!("plan-step-{}", steps.len() + 1),
                    title: title.chars().take(160).collect(),
                    status: AgentStepStatus::Pending,
                    tool: None,
                    detail: None,
                });
            }
        }
        if steps.len() >= 12 {
            break;
        }
    }
    if steps.is_empty() {
        steps.push(AgentPlanStep {
            id: "plan-step-1".to_string(),
            title: text
                .trim()
                .lines()
                .next()
                .unwrap_or("Execute approved plan")
                .chars()
                .take(140)
                .collect(),
            status: AgentStepStatus::Pending,
            tool: None,
            detail: Some(text.trim().to_string()),
        });
    }
    steps
}

fn format_plan_approval_message(plan: &[AgentPlanStep]) -> String {
    let list = plan
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {}", i + 1, s.title))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Plan approved by user. You are now in Execute mode with write and command tools enabled. Proceed to execute the approved plan:\n{list}"
    )
}

fn prepare_legacy_propose_edit(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(AiFilePatch, String, String), String> {
    let file_path = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let proposed = args
        .get("proposed_content")
        .or_else(|| args.get("proposedContent"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if file_path.is_empty() {
        return Err("propose_edit requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to edit file excluded by .dcaiignore / .aiignore".to_string());
    }
    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let original = if abs.is_file() {
        fs::read_to_string(&abs).unwrap_or_default()
    } else {
        String::new()
    };
    let patch = AiFilePatch::from_contents(rel, original, proposed.to_string());
    let diff_preview = format_unified_diff_preview(&patch);
    let msg = format!(
        "Staged patch for {} (+{} / -{}, {} hunk(s))",
        patch.file_path,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );
    Ok((patch, diff_preview, msg))
}

fn build_change_set(
    title: &str,
    turns: usize,
    staged_patches: &BTreeMap<String, AiFilePatch>,
) -> AiChangeSet {
    let files: Vec<AiFilePatch> = staged_patches.values().cloned().collect();
    AiChangeSet::new(
        title.to_string(),
        format!(
            "Proposed {} file edit(s) across {turns} turn(s)",
            files.len()
        ),
        files,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_persisted_session(
    session_id: &str,
    workspace_root: &Path,
    title: &str,
    created_at_ms: u64,
    provider_config: &ApiProviderConfig,
    mode: AgentMode,
    plan_state: AgentPlanState,
    status: AgentSessionStatus,
    messages: &[ChatMessage],
    transcript: &[AgentTranscriptEntry],
    plan: &[AgentPlanStep],
    proposed_plan_summary: &Option<String>,
    tool_calls: &[AgentToolCall],
    staged_patches: &BTreeMap<String, AiFilePatch>,
    usage: AiUsageMetrics,
    budget_config: &AgentBudgetConfig,
    budget_status: &AgentBudgetStatus,
    checkpoints: &[AgentCheckpoint],
    blocked_tools: &[AgentToolKind],
    touched_files: &BTreeSet<String>,
) -> PersistedAgentSession {
    PersistedAgentSession {
        id: session_id.to_string(),
        workspace_root: workspace_root.to_string_lossy().into_owned(),
        title: title.to_string(),
        created_at_ms,
        updated_at_ms: now_epoch_ms(),
        provider_id: Some(provider_config.id.clone()),
        model: Some(provider_config.model.clone()),
        mode,
        plan_state,
        status,
        messages: messages.to_vec(),
        transcript: transcript.to_vec(),
        plan: plan.to_vec(),
        proposed_plan_summary: proposed_plan_summary.clone(),
        tool_calls: tool_calls.to_vec(),
        change_set: (!staged_patches.is_empty())
            .then(|| build_change_set(title, budget_status.turns, staged_patches)),
        usage,
        budget_config: budget_config.clone(),
        budget_status: budget_status.clone(),
        checkpoints: checkpoints.to_vec(),
        blocked_tools: blocked_tools.to_vec(),
        touched_files: touched_files.iter().cloned().collect(),
    }
}

fn truncate_inline(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push_str("...");
        s
    }
}

fn finalize_usage_detailed(
    input: u64,
    output: u64,
    cache_create: u64,
    cache_read: u64,
    thinking: u64,
    total_sum: u64,
    cost: Option<f64>,
) -> AiUsageMetrics {
    let total = if total_sum > 0 {
        Some(total_sum)
    } else if input > 0 || output > 0 || cache_create > 0 || cache_read > 0 {
        Some(
            input
                .saturating_add(output)
                .saturating_add(cache_create)
                .saturating_add(cache_read),
        )
    } else {
        None
    };
    AiUsageMetrics {
        input_tokens: (input > 0).then_some(input),
        output_tokens: (output > 0).then_some(output),
        total_tokens: total,
        cache_creation_input_tokens: (cache_create > 0).then_some(cache_create),
        cache_read_input_tokens: (cache_read > 0).then_some(cache_read),
        thinking_tokens: (thinking > 0).then_some(thinking),
        estimated_cost_usd: cost,
        cost_known: cost.is_some(),
    }
}

/// Filters `<rel_path>:<line>:<col>...` lines (diagnostics, references, definitions)
/// removing any entry whose workspace-relative path matches `.dcaiignore` / `.aiignore`.
fn filter_ignored_path_prefixed_lines(raw: &str, engine: &AgentSessionEngine) -> (String, usize) {
    let mut kept = Vec::new();
    let mut ignored = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        let path_candidate = trimmed
            .split_once(':')
            .map(|(p, _)| normalize_rel_path(p))
            .filter(|p| !p.is_empty());
        if let Some(ref p) = path_candidate
            && engine.is_path_ignored(p)
        {
            ignored = ignored.saturating_add(1);
            continue;
        }
        kept.push(line);
    }
    if ignored > 0 {
        kept.push("[filtered ignored file entries per .dcaiignore]");
    }
    (kept.join("\n"), ignored)
}

/// Filters `git_status` lines of the form `<Status> [staged=..., unstaged=...] <path>`
/// or porcelain `<XY> <path>` removing ignored workspace files.
fn filter_ignored_git_status_lines(raw: &str, engine: &AgentSessionEngine) -> (String, usize) {
    let mut kept = Vec::new();
    let mut ignored = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        let path_candidate = if let Some((_, after_bracket)) = trimmed.split_once("] ") {
            Some(normalize_rel_path(after_bracket))
        } else if trimmed.starts_with("Branch:") || trimmed.starts_with("Working tree") {
            None
        } else {
            trimmed
                .split_whitespace()
                .last()
                .map(normalize_rel_path)
                .filter(|p| !p.is_empty())
        };
        if let Some(ref p) = path_candidate
            && engine.is_path_ignored(p)
        {
            ignored = ignored.saturating_add(1);
            continue;
        }
        kept.push(line);
    }
    if ignored > 0 {
        kept.push("[filtered ignored file entries per .dcaiignore]");
    }
    (kept.join("\n"), ignored)
}

/// Parses a `diff --git a/<p1> b/<p2>` header line and returns `(p1, p2)` normalized.
fn parse_git_diff_header_paths(header_line: &str) -> Option<(String, String)> {
    let rest = header_line.strip_prefix("diff --git ")?;
    let (a_part, b_part) = rest.split_once(" b/")?;
    let a_path = a_part
        .strip_prefix("a/")
        .unwrap_or(a_part)
        .trim_matches('"');
    let b_path = b_part.trim_matches('"');
    Some((normalize_rel_path(a_path), normalize_rel_path(b_path)))
}

/// Filters unified `git diff` output per `diff --git` file section so files excluded by
/// `.dcaiignore` / `.aiignore` can never leak into the LLM context.
fn filter_ignored_diff_sections(raw: &str, engine: &AgentSessionEngine) -> (String, usize) {
    if !raw.contains("diff --git ") {
        return (raw.to_string(), 0);
    }
    let mut kept_lines = Vec::new();
    let mut current_ignored = false;
    let mut ignored_files = 0usize;

    for line in raw.lines() {
        if line.starts_with("diff --git ") {
            if let Some((a_path, b_path)) = parse_git_diff_header_paths(line) {
                current_ignored =
                    engine.is_path_ignored(&a_path) || engine.is_path_ignored(&b_path);
                if current_ignored {
                    ignored_files = ignored_files.saturating_add(1);
                    continue;
                }
            } else {
                current_ignored = false;
            }
        }
        if !current_ignored {
            kept_lines.push(line);
        }
    }

    if ignored_files > 0 {
        kept_lines.push("[filtered ignored file diff(s) per .dcaiignore]");
    }
    let out = kept_lines.join("\n");
    if out.trim().is_empty() && ignored_files > 0 {
        (
            "No diff output (all modified files are excluded by .dcaiignore).".to_string(),
            ignored_files,
        )
    } else {
        (out, ignored_files)
    }
}
