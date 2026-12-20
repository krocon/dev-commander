//! Agent-Loop v2: protocol-faithful streamed multi-turn execution across Anthropic, OpenAI
//! (Responses + Chat Completions), and Gemini; parallel read / serial write tool dispatch;
//! configurable token/cost/duration budgets with pause & extend; cache-preserving context
//! compaction; explicit read-only Plan Mode state machine; persistent sessions & checkpoints;
//! and isolated `task` subagent loops (`crates/dc-ai`).

mod dispatch;
mod helpers;
mod plan_budget;
mod read_tools;
mod state;

pub use helpers::compact_history_if_needed;
pub(crate) use read_tools::ReadToolOutcome;

use crate::agent::{
    AgentEvent, AgentPlanStep, AgentSessionEngine, estimate_tokens, redact_agent_secrets,
};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetDecision, AgentBudgetStatus, AgentMode, AgentPlanDecision,
    AgentSessionStatus, AgentSessionStore, DEFAULT_COMPACTION_TRIGGER_RATIO, PersistedAgentSession,
    now_epoch_ms,
};
use crate::agent_tools::{AgentToolHost, NoopAgentToolHost, builtin_agent_tool_specs_v2};
use crate::catalog::embedded_model_catalog;
use crate::live_workflows::{AsyncToolApprover, LiveAgentSessionResult};
use crate::mcp::McpClientManager;
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle, HttpProviderConfig,
    LlmToolSpec, ThinkingConfig,
};
use crate::providers::AiChatRequest;
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::sandbox::BackgroundJobManager;
use crate::transport::{AiHttpTransport, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use dispatch::{execute_parallel_read_batch, execute_serial_tool_call};
use helpers::{build_agent_v2_system_prompt, estimate_messages_tokens};
use plan_budget::{NoToolOutcome, handle_budget_gate, handle_no_tool_calls_plan_gate};
use read_tools::is_parallel_read_eligible;
use state::AgentLoopState;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum nesting depth for `task` subagent calls (prevents infinite recursion).
pub const MAX_SUBAGENT_DEPTH: u8 = 2;

const MAX_SAFETY_TURNS: usize = 200;

static TRANSCRIPT_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_transcript_id(prefix: &str) -> String {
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

    let bg_jobs = BackgroundJobManager::new();
    let noop_host = NoopAgentToolHost;
    let tool_host: &dyn AgentToolHost = ctx.tool_host.unwrap_or(&noop_host);

    let mut state = AgentLoopState::new(
        &req,
        &ctx,
        &clean_goal,
        goal_redactions,
        context_window,
        &mut emit,
    );

    // Load confirmed project memory notes ONCE (transparent, user-confirmed `.dc/memory/*.md`).
    // Never touch local disk when backing a remote workspace (`workspace_root` belongs to the remote host!).
    let confirmed_memories = if ctx.engine.is_remote_workspace() {
        Vec::new()
    } else {
        list_project_memories(ctx.engine.workspace_root(), Some(ctx.engine.ignore_rules()))
            .unwrap_or_default()
    };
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

    let allow_subagents = !req.read_only_subagent && req.subagent_depth < MAX_SUBAGENT_DEPTH;

    // Persist initial state before first turn.
    if !req.read_only_subagent {
        let init_status =
            state.build_budget_status(estimate_messages_tokens(&state.messages) as u64);
        let init_session_status = if state.current_mode == AgentMode::Plan {
            AgentSessionStatus::Planning
        } else {
            AgentSessionStatus::Running
        };
        state.persist_snapshot(
            &req,
            &ctx,
            init_session_status,
            &init_status,
            true,
            &mut emit,
        );
    }

    for _step_guard in 0..MAX_SAFETY_TURNS {
        if ctx.cancel.is_cancelled() || ctx.engine.is_cancelled() {
            state.cancelled = true;
            state.cancel_reason = "Agent cancelled by user".to_string();
            break;
        }

        // Build deterministic tool list for the current mode.
        let mut tools = if req.read_only_subagent {
            let mut ro = builtin_agent_tool_specs_v2(AgentMode::Plan, allow_subagents);
            ro.retain(|t| t.name != "submit_plan" && t.name != "propose_memory");
            ro
        } else {
            let mut list = builtin_agent_tool_specs_v2(state.current_mode, allow_subagents);
            if state.current_mode == AgentMode::Execute {
                list.extend(mcp_specs.clone());
            }
            list
        };
        tools.sort_by(|a, b| a.name.cmp(&b.name));

        let system_prompt = build_agent_v2_system_prompt(
            ctx.engine.workspace_root(),
            ctx.engine.workspace_trusted(),
            state.current_mode,
            req.read_only_subagent,
        );

        // Combine unified multi-format rules, confirmed project memories, and user-attached @-mentions.
        let mut ref_paths = initial_referenced_paths.clone();
        ref_paths.extend(state.touched_files.iter().cloned());
        let ws_for_local_rules = if ctx.engine.is_remote_workspace() {
            None
        } else {
            Some(ctx.engine.workspace_root())
        };
        let mut turn_context =
            resolve_effective_rules(ws_for_local_rules, &ref_paths, &req.user_rules)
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
            &mut state.messages,
            system_tokens,
            tool_tokens,
            context_window as usize,
            compaction_ratio,
        ) {
            state.compactions_count = state.compactions_count.saturating_add(1);
            state.emit(
                AgentEvent::ContextCompacted {
                    compacted_blocks,
                    saved_tokens,
                },
                &mut emit,
            );
        }

        let chat_req = AiChatRequest {
            model: String::new(),
            system_prompt: Some(system_prompt),
            messages: state.messages.clone(),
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
                        state.emit(AgentEvent::ThinkingDelta { text: think }, &mut emit);
                    }
                    if !chunk.delta_text.is_empty() {
                        streamed_text_delta = true;
                        state.emit(
                            AgentEvent::MessageDelta {
                                text: chunk.delta_text,
                            },
                            &mut emit,
                        );
                    }
                    if let Some(tc_delta) = chunk.tool_call_delta {
                        let call_id = tc_delta
                            .id
                            .unwrap_or_else(|| format!("call-idx-{}", tc_delta.index));
                        let tool_name = tc_delta.name.unwrap_or_default();
                        if let Some(arg_delta) = tc_delta.arguments_delta
                            && !arg_delta.is_empty()
                        {
                            state.emit(
                                AgentEvent::ToolCallArgumentsDelta {
                                    call_id,
                                    tool_name,
                                    arguments_delta: arg_delta,
                                },
                                &mut emit,
                            );
                        }
                    }
                },
            )
            .await
        {
            Ok(out) => out,
            Err(err) if err.code == DcErrorCode::Cancelled => {
                state.cancelled = true;
                state.cancel_reason = err.message;
                break;
            }
            Err(err) => {
                bg_jobs.kill_all();
                state.emit(
                    AgentEvent::Error {
                        message: err.message.clone(),
                    },
                    &mut emit,
                );
                return Err(err);
            }
        };

        let live_budget = state.record_turn_output(
            &http_cfg,
            &turn_output,
            streamed_text_delta,
            streamed_thinking_delta,
            system_tokens,
            tool_tokens,
            &mut emit,
        );

        // No tool calls in this turn.
        if turn_output.tool_calls.is_empty() {
            match handle_no_tool_calls_plan_gate(
                &mut state,
                &req,
                &ctx,
                &turn_output.assistant_text,
                &live_budget,
                &mut emit,
            )
            .await
            {
                NoToolOutcome::Continue => continue,
                NoToolOutcome::Break => break,
            }
        }

        // Execute tool calls: consecutive read-only calls run IN PARALLEL; mutating/exec/plan calls run SERIALLY.
        let mut tool_result_blocks = Vec::with_capacity(turn_output.tool_calls.len());
        let mut plan_rejected = false;
        let mut idx = 0usize;

        while idx < turn_output.tool_calls.len() {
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
                execute_parallel_read_batch(
                    &mut state,
                    &req,
                    &ctx,
                    tool_host,
                    &bg_jobs,
                    batch,
                    &mut tool_result_blocks,
                    &mut emit,
                )
                .await;
                continue;
            }

            let call_req = &turn_output.tool_calls[idx];
            idx += 1;
            if execute_serial_tool_call(
                &mut state,
                &req,
                &ctx,
                tool_host,
                &bg_jobs,
                &mcp_tool_map,
                call_req,
                system_tokens,
                tool_tokens,
                &mut tool_result_blocks,
                &mut emit,
            )
            .await
            {
                plan_rejected = true;
            }
        }

        // Protocol-faithful ToolResult message: empty `content`, structured `ChatContentBlock::ToolResult` blocks ONLY.
        state.messages.push(ChatMessage {
            id: format!("agent-tool-results-{}", state.turns_completed),
            role: ChatRole::User,
            content: String::new(),
            timestamp: now_epoch_ms().to_string(),
            blocks: tool_result_blocks,
        });

        let post_turn_budget = state.build_budget_status(
            (system_tokens + tool_tokens + estimate_messages_tokens(&state.messages)) as u64,
        );
        state.emit(
            AgentEvent::BudgetUpdated {
                status: post_turn_budget.clone(),
            },
            &mut emit,
        );

        // Persist session snapshot after every turn.
        if !req.read_only_subagent {
            let turn_status = if state.current_mode == AgentMode::Plan {
                AgentSessionStatus::Planning
            } else {
                AgentSessionStatus::Running
            };
            state.persist_snapshot(&req, &ctx, turn_status, &post_turn_budget, true, &mut emit);
        }

        if plan_rejected {
            break;
        }

        // Check configurable budget (tokens, cost, runtime) before launching the next LLM turn!
        if handle_budget_gate(&mut state, &req, &ctx, &post_turn_budget, &mut emit).await {
            break;
        }
    }

    // Ensure all background sandbox jobs are stopped cleanly when loop ends or cancels.
    bg_jobs.kill_all();

    Ok(state.finalize(req, &ctx, &mut emit))
}
