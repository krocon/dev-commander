//! Live LLM-backed workflows for Dev Commander: multi-step tool-calling Agent Loop,
//! Inline Code Generation, AI Code Review, Doc Comment Generation, Terminal AI,
//! and `dc-index`-grounded Codebase Q&A (`crates/dc-ai`).

mod inline_edit;
#[cfg(test)]
mod tests;
mod tools;
mod workflows;

pub use inline_edit::{
    InlineEditScopeMode, InlineEditStreamEvent, InlineEditTurn, generate_inline_code_live,
    generate_inline_code_live_with_rules, stream_inline_edit_live,
};
pub use tools::builtin_chat_read_tool_specs;
pub use workflows::{
    TerminalErrorFixResult, answer_codebase_question_live, explain_and_fix_terminal_output_live,
    generate_doc_comment_live, run_ai_code_review_live, run_ai_code_review_live_with_rules,
    suggest_terminal_command_live,
};

use crate::agent::{
    AgentCheckpoint, AgentEvent, AgentPlanStep, AgentSessionEngine, AgentToolKind, AiChangeSet,
    AiIgnoreRules, TokenBudgetSummary,
};
use crate::agent_loop::{AgentLoopV2Context, AgentLoopV2Request, run_agent_loop_v2};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetStatus, AgentMode, AgentPlanState, AgentTranscriptEntry,
};
use crate::catalog::embedded_model_catalog;
use crate::claude_cli::{stream_claude_cli_chat, stream_claude_cli_chat_with_options};
use crate::mcp::McpClientManager;
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiStreamChunk, AiUsageMetrics, AiWorkflow, ApiProviderConfig, ChatContentBlock, ChatMessage,
    ChatRole, ChatToolEvent, ChatToolEventStatus, ContextBundle, ContextItemKind, ResolvedAiRoute,
    ThinkingConfig,
};
use crate::providers::AiChatRequest;
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::transport::{AiHttpTransport, AiStreamResult, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use tools::{execute_chat_read_tool, finalize_usage_detailed, summarize_chat_tool_invocation};

const MAX_CHAT_TOOL_ROUNDS: usize = 6;
pub(super) const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;
pub(super) const MAX_QA_CITATIONS: usize = 8;
pub(super) const MAX_SNIPPET_CHARS: usize = 200;

/// Default system prompt used for AI Chat when the user has not provided a custom prompt.
pub const DEFAULT_CHAT_SYSTEM_PROMPT: &str = "You are Dev Commander AI, a precise, grounded software engineering assistant embedded in the Dev Commander IDE. \
Prefer concrete, accurate answers grounded in the workspace files and symbols. \
When read-only workspace tools are available (`read_file`, `search_workspace`, `list_symbols`), inspect relevant code before making claims about symbols or behavior. \
Never fabricate file contents you have not read.";

/// Async approval callback invoked whenever the agent requests a non-auto-approved tool.
pub type AsyncToolApprover = Box<
    dyn Fn(crate::agent::AgentToolCall) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync,
>;

/// Result of a real multi-step LLM agent session (Agent-Loop v2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LiveAgentSessionResult {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub mode: AgentMode,
    #[serde(default)]
    pub plan_state: AgentPlanState,
    pub plan: Vec<AgentPlanStep>,
    pub events: Vec<AgentEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub change_set: Option<AiChangeSet>,
    pub budget: TokenBudgetSummary,
    #[serde(default)]
    pub budget_status: AgentBudgetStatus,
    pub usage: AiUsageMetrics,
    pub blocked_tools: Vec<AgentToolKind>,
    pub cancelled: bool,
    pub assistant_summary: String,
    #[serde(default)]
    pub transcript: Vec<AgentTranscriptEntry>,
    #[serde(default)]
    pub checkpoints: Vec<AgentCheckpoint>,
}

/// Runs a real multi-step LLM tool-calling agent session against `provider_config`
/// by delegating to Agent-Loop v2 ([`run_agent_loop_v2`]).
#[allow(clippy::too_many_arguments)]
pub async fn run_live_agent_session<F>(
    engine: &AgentSessionEngine,
    goal: &str,
    provider_config: &ApiProviderConfig,
    api_key: Option<&str>,
    transport: &AiHttpTransport,
    mcp_manager: Option<&McpClientManager>,
    index_db_path: Option<&Path>,
    max_tokens: usize,
    cancel: &CancellationHandle,
    approver: Option<&AsyncToolApprover>,
    emit: F,
) -> DcResult<LiveAgentSessionResult>
where
    F: FnMut(AgentEvent) + Send,
{
    let mut req = AgentLoopV2Request::new("agent-session", goal);
    req.budget = AgentBudgetConfig {
        max_tokens: (max_tokens as u64).max(1),
        ..AgentBudgetConfig::default()
    };
    let ctx = AgentLoopV2Context {
        engine,
        provider_config,
        api_key,
        transport,
        mcp_manager,
        index_db_path,
        tool_host: None,
        session_store: None,
        cancel,
        tool_approver: approver,
        plan_approver: None,
        budget_approver: None,
    };
    run_agent_loop_v2(req, ctx, emit).await
}

/// Executes a streaming AI Chat turn with configurable system prompt, automatic multi-format
/// project & user rules (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursor/rules/*`, `.cursorrules`,
/// `.github/copilot-instructions.md`, `.github/instructions/*`, user rules), confirmed project
/// memories, catalog-driven output token limit, optional extended/adaptive thinking, and bounded
/// read-only workspace tools (`read_file`, `codebase_search`, `search_workspace`, `list_symbols`).
///
/// Routes via [`ResolvedAiRoute`] so CLI providers use `stream_claude_cli_chat` and HTTP
/// providers use `AiHttpTransport`.
#[allow(clippy::too_many_arguments)]
pub async fn run_streaming_chat_with_read_tools<F>(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    messages: Vec<ChatMessage>,
    context: ContextBundle,
    custom_system_prompt: Option<&str>,
    thinking: Option<ThinkingConfig>,
    enable_read_tools: bool,
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    run_streaming_chat_with_context_options(
        provider_config,
        model_override,
        api_key,
        messages,
        context,
        custom_system_prompt,
        thinking,
        enable_read_tools,
        workspace_root,
        index_db_path,
        ignore_rules,
        &[],
        None,
        None,
        transport,
        cancel,
        on_chunk,
    )
    .await
}

/// Full-featured streaming AI Chat entrypoint accepting user-wide rules and semantic embedding
/// configuration for hybrid `codebase_search`. Always resolves fresh multi-format rules and
/// replaces any legacy `ProjectRules` item so nested/glob/user rules are never bypassed.
#[allow(clippy::too_many_arguments)]
pub async fn run_streaming_chat_with_context_options<F>(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    messages: Vec<ChatMessage>,
    mut context: ContextBundle,
    custom_system_prompt: Option<&str>,
    thinking: Option<ThinkingConfig>,
    enable_read_tools: bool,
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    user_rules: &[UserRuleEntry],
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    mut on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let route = ResolvedAiRoute::for_workflow(provider_config, AiWorkflow::Chat)?;

    // ALWAYS resolve full multi-format rules (root + nested AGENTS/CLAUDE/GEMINI, .cursorrules,
    // .cursor/rules/*, .github/copilot-instructions.md, .github/instructions/*, user rules) and
    // replace any stale/legacy `ProjectRules` items so a legacy root-only item never bypasses
    // nested/glob/user rules!
    let referenced_paths: Vec<String> = context
        .items
        .iter()
        .filter(|item| item.kind != ContextItemKind::ProjectRules)
        .filter_map(|item| item.path.clone())
        .collect();
    if workspace_root.is_some_and(Path::is_dir) || !user_rules.is_empty() {
        let ws_opt = workspace_root.filter(|p| p.is_dir());
        let ws_owned = ws_opt.map(Path::to_path_buf);
        let refs_owned = referenced_paths.clone();
        let user_owned = user_rules.to_vec();
        if let Ok(Ok(report)) = tokio::task::spawn_blocking(move || {
            resolve_effective_rules(ws_owned.as_deref(), &refs_owned, &user_owned)
        })
        .await
        {
            context
                .items
                .retain(|item| item.kind != ContextItemKind::ProjectRules);
            context.recalculate_total_bytes();
            for rule_item in report.to_context_items() {
                context.add_item(rule_item);
            }
        }
    }
    let has_memory = context
        .items
        .iter()
        .any(|item| item.kind == ContextItemKind::ProjectMemory);
    if !has_memory
        && let Some(ws) = workspace_root
        && ws.is_dir()
    {
        let ws_owned = ws.to_path_buf();
        let ignore_owned = ignore_rules.cloned();
        if let Ok(Ok(notes)) = tokio::task::spawn_blocking(move || {
            list_project_memories(&ws_owned, ignore_owned.as_ref())
        })
        .await
        {
            for mem_item in memories_to_context_items(&notes) {
                context.add_item(mem_item);
            }
        }
    }

    let system_prompt = custom_system_prompt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| DEFAULT_CHAT_SYSTEM_PROMPT.to_string());

    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.as_str()
    } else {
        model_override.trim()
    };
    let catalog_max_tokens =
        embedded_model_catalog().default_max_tokens_for(provider_config.kind, effective_model);

    match route {
        ResolvedAiRoute::Cli(cli_cfg) => {
            let req = AiChatRequest {
                model: model_override.to_string(),
                system_prompt: Some(system_prompt),
                messages,
                context,
                max_tokens: Some(catalog_max_tokens),
                temperature: Some(0.2),
                thinking,
                enable_prompt_caching: true,
                stream: true,
                ..AiChatRequest::default()
            };
            if enable_read_tools {
                stream_claude_cli_chat(
                    cli_cfg.raw(),
                    &req,
                    workspace_root,
                    ignore_rules,
                    cancel,
                    on_chunk,
                )
                .await
            } else {
                stream_claude_cli_chat_with_options(
                    cli_cfg.raw(),
                    &req,
                    workspace_root,
                    ignore_rules,
                    false,
                    cancel,
                    on_chunk,
                )
                .await
            }
        }
        ResolvedAiRoute::Http(http_cfg) => {
            let tools_enabled = enable_read_tools && workspace_root.is_some_and(Path::is_dir);
            if !tools_enabled {
                let req = AiChatRequest {
                    model: model_override.to_string(),
                    system_prompt: Some(system_prompt),
                    messages,
                    context,
                    max_tokens: Some(catalog_max_tokens),
                    temperature: Some(0.2),
                    thinking,
                    enable_prompt_caching: true,
                    stream: true,
                    ..AiChatRequest::default()
                };
                return transport
                    .stream_chat(&http_cfg, &req, api_key, ignore_rules, cancel, on_chunk)
                    .await;
            }

            let ws_root = workspace_root.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidPath,
                    "Workspace root required for read-only chat tools",
                )
            })?;
            let owned_ignore = match ignore_rules {
                Some(rules) => rules.clone(),
                None => AiIgnoreRules::load_from_workspace(ws_root).unwrap_or_default(),
            };
            let chat_tools = builtin_chat_read_tool_specs();

            let mut history = messages;
            let mut assembled_text = String::new();
            let mut assembled_thinking = String::new();
            let mut all_blocks = Vec::new();
            let mut finish_reason: Option<String> = None;
            let mut total_input: u64 = 0;
            let mut total_output: u64 = 0;
            let mut total_cache_create: u64 = 0;
            let mut total_cache_read: u64 = 0;
            let mut total_thinking: u64 = 0;
            let mut total_tokens_sum: u64 = 0;
            let mut total_cost: f64 = 0.0;
            let mut has_cost = false;
            let mut all_costs_known = true;
            let mut excluded_by_ignore: usize = 0;
            let mut redacted_secrets: usize = 0;

            for round in 0..MAX_CHAT_TOOL_ROUNDS {
                if cancel.is_cancelled() {
                    let usage = finalize_usage_detailed(
                        total_input,
                        total_output,
                        total_cache_create,
                        total_cache_read,
                        total_thinking,
                        total_tokens_sum,
                        (has_cost && all_costs_known).then_some(total_cost),
                    );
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
                    return Ok(AiStreamResult {
                        text: assembled_text,
                        thinking_text: assembled_thinking,
                        content_blocks: all_blocks,
                        finish_reason: Some("cancelled".to_string()),
                        usage,
                        cancelled: true,
                        excluded_by_ignore,
                        redacted_secrets,
                    });
                }

                let req = AiChatRequest {
                    model: model_override.to_string(),
                    system_prompt: Some(system_prompt.clone()),
                    messages: history.clone(),
                    context: context.clone(),
                    tools: chat_tools.clone(),
                    max_tokens: Some(catalog_max_tokens),
                    temperature: Some(0.2),
                    thinking: thinking.clone(),
                    enable_prompt_caching: true,
                    stream: true,
                    ..AiChatRequest::default()
                };

                let mut needs_round_sep =
                    !assembled_text.is_empty() && !assembled_text.ends_with('\n');
                let turn = match transport
                    .stream_chat_with_tools(
                        &http_cfg,
                        &req,
                        &chat_tools,
                        api_key,
                        Some(&owned_ignore),
                        cancel,
                        |mut chunk| {
                            // Suppress intermediate `done = true` frames until the read-tool loop finishes.
                            if chunk.done {
                                chunk.done = false;
                            }
                            if !chunk.delta_text.is_empty() && needs_round_sep {
                                needs_round_sep = false;
                                on_chunk(AiStreamChunk {
                                    delta_text: "\n\n".to_string(),
                                    ..AiStreamChunk::default()
                                });
                            }
                            if !chunk.delta_text.is_empty()
                                || chunk.delta_thinking.is_some()
                                || chunk.thinking_signature.is_some()
                                || chunk.redacted_thinking.is_some()
                                || chunk.tool_call_delta.is_some()
                            {
                                on_chunk(chunk);
                            }
                        },
                    )
                    .await
                {
                    Ok(t) => t,
                    Err(err) if err.code == DcErrorCode::Cancelled => {
                        let usage = finalize_usage_detailed(
                            total_input,
                            total_output,
                            total_cache_create,
                            total_cache_read,
                            total_thinking,
                            total_tokens_sum,
                            (has_cost && all_costs_known).then_some(total_cost),
                        );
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
                        return Ok(AiStreamResult {
                            text: assembled_text,
                            thinking_text: assembled_thinking,
                            content_blocks: all_blocks,
                            finish_reason: Some("cancelled".to_string()),
                            usage,
                            cancelled: true,
                            excluded_by_ignore,
                            redacted_secrets,
                        });
                    }
                    Err(err) => return Err(err),
                };

                excluded_by_ignore = excluded_by_ignore.saturating_add(turn.excluded_by_ignore);
                redacted_secrets = redacted_secrets.saturating_add(turn.redacted_secrets);
                if let Some(i) = turn.usage.input_tokens {
                    total_input = total_input.saturating_add(i);
                }
                if let Some(o) = turn.usage.output_tokens {
                    total_output = total_output.saturating_add(o);
                }
                if let Some(cc) = turn.usage.cache_creation_input_tokens {
                    total_cache_create = total_cache_create.saturating_add(cc);
                }
                if let Some(cr) = turn.usage.cache_read_input_tokens {
                    total_cache_read = total_cache_read.saturating_add(cr);
                }
                if let Some(th) = turn.usage.thinking_tokens {
                    total_thinking = total_thinking.saturating_add(th);
                }
                let turn_total = embedded_model_catalog()
                    .resolve_total_tokens(Some(provider_config.kind), effective_model, &turn.usage)
                    .unwrap_or(0);
                total_tokens_sum = total_tokens_sum.saturating_add(turn_total);
                if let Some(c) = turn.usage.estimated_cost_usd {
                    total_cost += c;
                    has_cost = true;
                } else if turn.usage.total_tokens.unwrap_or(0) > 0 && !turn.usage.cost_known {
                    all_costs_known = false;
                }

                if !turn.assistant_text.is_empty() {
                    if !assembled_text.is_empty() && !assembled_text.ends_with('\n') {
                        assembled_text.push_str("\n\n");
                    }
                    assembled_text.push_str(&turn.assistant_text);
                }
                if !turn.thinking_text.is_empty() {
                    if !assembled_thinking.is_empty() {
                        assembled_thinking.push('\n');
                    }
                    assembled_thinking.push_str(&turn.thinking_text);
                }
                all_blocks.extend(turn.content_blocks.clone());
                finish_reason = turn.finish_reason.clone();

                if turn.tool_calls.is_empty() {
                    break;
                }

                history.push(ChatMessage {
                    id: format!("chat-asst-{round}"),
                    role: ChatRole::Assistant,
                    content: turn.assistant_text.clone(),
                    timestamp: String::new(),
                    blocks: turn.content_blocks.clone(),
                });

                let mut result_blocks = Vec::with_capacity(turn.tool_calls.len());
                let mut text_summaries = Vec::with_capacity(turn.tool_calls.len());

                for call in &turn.tool_calls {
                    on_chunk(AiStreamChunk {
                        tool_execution_event: Some(ChatToolEvent {
                            call_id: call.id.clone(),
                            tool_name: call.name.clone(),
                            status: ChatToolEventStatus::Running,
                            summary: summarize_chat_tool_invocation(&call.name, &call.arguments),
                        }),
                        ..AiStreamChunk::default()
                    });

                    let exec_res = execute_chat_read_tool(
                        ws_root,
                        &owned_ignore,
                        index_db_path,
                        embed_config,
                        embed_api_key,
                        &call.name,
                        &call.arguments,
                        &mut excluded_by_ignore,
                        &mut redacted_secrets,
                    )
                    .await;

                    match exec_res {
                        Ok(out) => {
                            let preview: String = out.chars().take(120).collect();
                            on_chunk(AiStreamChunk {
                                tool_execution_event: Some(ChatToolEvent {
                                    call_id: call.id.clone(),
                                    tool_name: call.name.clone(),
                                    status: ChatToolEventStatus::Completed,
                                    summary: format!(
                                        "{} ({} chars)",
                                        summarize_chat_tool_invocation(&call.name, &call.arguments),
                                        out.chars().count()
                                    ),
                                }),
                                ..AiStreamChunk::default()
                            });
                            text_summaries.push(format!("`{}`: {preview}", call.name));
                            result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call.id.clone(),
                                tool_name: Some(call.name.clone()),
                                content: out,
                                is_error: false,
                            });
                        }
                        Err(err_msg) => {
                            on_chunk(AiStreamChunk {
                                tool_execution_event: Some(ChatToolEvent {
                                    call_id: call.id.clone(),
                                    tool_name: call.name.clone(),
                                    status: ChatToolEventStatus::Error,
                                    summary: err_msg.clone(),
                                }),
                                ..AiStreamChunk::default()
                            });
                            text_summaries.push(format!("`{}` error: {err_msg}", call.name));
                            result_blocks.push(ChatContentBlock::ToolResult {
                                tool_use_id: call.id.clone(),
                                tool_name: Some(call.name.clone()),
                                content: err_msg,
                                is_error: true,
                            });
                        }
                    }
                }

                history.push(ChatMessage {
                    id: format!("chat-tool-results-{round}"),
                    role: ChatRole::User,
                    content: text_summaries.join("\n"),
                    timestamp: String::new(),
                    blocks: result_blocks,
                });
            }

            let usage = finalize_usage_detailed(
                total_input,
                total_output,
                total_cache_create,
                total_cache_read,
                total_thinking,
                total_tokens_sum,
                (has_cost && all_costs_known).then_some(total_cost),
            );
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
                text: assembled_text,
                thinking_text: assembled_thinking,
                content_blocks: all_blocks,
                finish_reason: final_reason,
                usage,
                cancelled: false,
                excluded_by_ignore,
                redacted_secrets,
            })
        }
    }
}

/// Type-safe workflow dispatch helper: routes HTTP providers to `AiHttpTransport` and CLI
/// providers to `stream_claude_cli_chat_with_options`, ensuring no CLI provider ever touches HTTP.
#[allow(clippy::too_many_arguments)]
pub(super) async fn complete_workflow_prompt(
    provider_config: &ApiProviderConfig,
    workflow: AiWorkflow,
    request: &AiChatRequest,
    api_key: Option<&str>,
    workspace_root: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<AiStreamResult> {
    match ResolvedAiRoute::for_workflow(provider_config, workflow)? {
        ResolvedAiRoute::Http(http_cfg) => {
            transport
                .complete_chat(&http_cfg, request, api_key, ignore_rules, cancel)
                .await
        }
        ResolvedAiRoute::Cli(cli_cfg) => {
            stream_claude_cli_chat_with_options(
                cli_cfg.raw(),
                request,
                workspace_root,
                ignore_rules,
                false,
                cancel,
                |_| {},
            )
            .await
        }
    }
}
