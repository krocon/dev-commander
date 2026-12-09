//! Live LLM-backed workflows for Dev Commander: multi-step tool-calling Agent Loop,
//! Inline Code Generation, AI Code Review, Doc Comment Generation, Terminal AI,
//! and `dc-index`-grounded Codebase Q&A (`crates/dc-ai`).

use crate::agent::{
    AgentCheckpoint, AgentEvent, AgentPlanStep, AgentSessionEngine, AgentToolKind, AiChangeSet,
    AiCodeReviewFinding, AiIgnoreRules, CodeCitation, CodebaseQaAnswer, CommandRiskLevel,
    ReviewCategory, ReviewSeverity, TerminalAiSuggestion, TokenBudgetSummary,
    classify_terminal_command_risk, estimate_tokens, redact_agent_secrets,
};
use crate::agent_loop::{AgentLoopV2Context, AgentLoopV2Request, run_agent_loop_v2};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetStatus, AgentMode, AgentPlanState, AgentTranscriptEntry,
};
use crate::agent_tools::execute_codebase_search;
use crate::catalog::embedded_model_catalog;
use crate::claude_cli::{stream_claude_cli_chat, stream_claude_cli_chat_with_options};
use crate::mcp::McpClientManager;
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiStreamChunk, AiUsageMetrics, AiWorkflow, ApiProviderConfig, ChatContentBlock, ChatMessage,
    ChatRole, ChatToolEvent, ChatToolEventStatus, ContextBundle, ContextItem, ContextItemKind,
    InlineCodeResult, QuickAiActionKind, ResolvedAiRoute, ThinkingConfig,
};
use crate::providers::{AiChatRequest, build_quick_action_prompt};
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::transport::{AiHttpTransport, AiStreamResult, CancellationHandle, LlmToolSpec};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::WorkspaceIndexStore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

const MAX_CHAT_TOOL_ROUNDS: usize = 6;
const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;
const MAX_QA_CITATIONS: usize = 8;
const MAX_SNIPPET_CHARS: usize = 200;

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
async fn complete_workflow_prompt(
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

/// Generates inline code edits (`Cmd+#`) using the configured live LLM provider.
#[allow(clippy::too_many_arguments)]
pub async fn generate_inline_code_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    previous_proposal: Option<&str>,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<InlineCodeResult> {
    generate_inline_code_live_with_rules(
        provider_config,
        model_override,
        api_key,
        file_path,
        language,
        original_code,
        prompt,
        previous_proposal,
        None,
        &[],
        ignore_rules,
        transport,
        cancel,
    )
    .await
}

/// Generates inline code edits with full multi-format workspace rules and confirmed project memory.
#[allow(clippy::too_many_arguments)]
pub async fn generate_inline_code_live_with_rules(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    previous_proposal: Option<&str>,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<InlineCodeResult> {
    if let Some(rules) = ignore_rules
        && rules.is_ignored(file_path)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / .aiignore",
            file_path,
        ));
    }

    let mut rule_context = resolve_effective_rules(
        workspace_root.filter(|w| w.is_dir()),
        &[file_path.to_string()],
        user_rules,
    )
    .map(|r| r.to_context_bundle())
    .unwrap_or_default();
    if let Some(ws) = workspace_root.filter(|w| w.is_dir())
        && let Ok(notes) = list_project_memories(ws, ignore_rules)
    {
        for item in memories_to_context_items(&notes) {
            rule_context.add_item(item);
        }
    }

    let base_code = previous_proposal.unwrap_or(original_code);
    let user_prompt = build_quick_action_prompt(
        QuickAiActionKind::GenerateInlineCode,
        base_code,
        Some(language),
        Some(prompt),
    );
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You are Dev Commander's inline code editor for file `{file_path}` ({language}). \
             Follow all attached project rules and return ONLY the updated code block without extra prose."
        )),
        messages: vec![ChatMessage::text(
            "inline-1",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: rule_context,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let result = complete_workflow_prompt(
        provider_config,
        AiWorkflow::InlineCode,
        &req,
        api_key,
        workspace_root,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;
    let proposed_code = extract_code_from_markdown(&result.text);
    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.to_string()
    };

    Ok(InlineCodeResult {
        original_code: original_code.to_string(),
        proposed_code,
        summary: format!(
            "Generated inline edit for {file_path} via {} ({effective_model})",
            provider_config.label
        ),
        provider_label: provider_config.label.clone(),
        model: effective_model,
        usage: result.usage,
    })
}

/// Scope mode for streamed Inline-Edit requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum InlineEditScopeMode {
    #[default]
    Selection,
    EnclosingBlock,
    InsertAtCaret,
}

/// Previous turn in an interactive Inline-Edit popup session (for follow-up instructions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineEditTurn {
    pub instruction: String,
    pub proposed_code: String,
}

/// Streaming event emitted on `Channel<InlineEditStreamEvent>` during `ai_stream_inline_edit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineEditStreamEvent {
    pub stream_id: String,
    pub delta_text: String,
    pub full_text: String,
    pub done: bool,
    #[ts(optional = nullable)]
    pub error: Option<String>,
    #[ts(optional = nullable)]
    pub provider_label: Option<String>,
    #[ts(optional = nullable)]
    pub model: Option<String>,
    pub active_rules_count: usize,
    #[ts(optional = nullable)]
    pub usage: Option<AiUsageMetrics>,
}

/// Streams an Inline-Edit response directly into an inline editor diff with full multi-format
/// workspace rules (`resolve_effective_rules`), confirmed project memories, `@`-mention context
/// items (`extra_context`), Tree-sitter enclosing block / insert-at-caret scope, and multi-turn
/// follow-up instructions.
#[allow(clippy::too_many_arguments)]
pub async fn stream_inline_edit_live<F>(
    stream_id: &str,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    scope_mode: InlineEditScopeMode,
    enclosing_node_kind: Option<&str>,
    surrounding_prefix: Option<&str>,
    surrounding_suffix: Option<&str>,
    conversation_history: &[InlineEditTurn],
    extra_context: Option<ContextBundle>,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    mut on_event: F,
) -> DcResult<InlineCodeResult>
where
    F: FnMut(InlineEditStreamEvent),
{
    if crate::inline_completion::is_inline_path_excluded(file_path, ignore_rules) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / sensitive file rules",
            file_path,
        ));
    }

    let mut rule_context = ContextBundle::default();
    let mut ref_paths: Vec<String> = vec![file_path.to_string()];
    if let Some(extra) = extra_context {
        for item in extra.items {
            if let Some(ref p) = item.path {
                if crate::inline_completion::is_inline_path_excluded(p, ignore_rules) {
                    continue;
                }
                ref_paths.push(p.clone());
            }
            let (clean_content, _) = redact_agent_secrets(&item.content);
            rule_context.add_item(ContextItem {
                content: clean_content,
                ..item
            });
        }
    }

    let mut active_rules_count = 0usize;
    if workspace_root.is_some_and(Path::is_dir) || !user_rules.is_empty() {
        let ws_owned = workspace_root.filter(|w| w.is_dir()).map(Path::to_path_buf);
        let refs_owned = ref_paths;
        let user_owned = user_rules.to_vec();
        if let Ok(Ok(report)) = tokio::task::spawn_blocking(move || {
            resolve_effective_rules(ws_owned.as_deref(), &refs_owned, &user_owned)
        })
        .await
        {
            active_rules_count = report.rules.len();
            for item in report.to_context_items() {
                rule_context.add_item(item);
            }
        }
    }
    if let Some(ws) = workspace_root.filter(|w| w.is_dir()) {
        let ws_owned = ws.to_path_buf();
        let ignore_owned = ignore_rules.cloned();
        if let Ok(Ok(notes)) = tokio::task::spawn_blocking(move || {
            list_project_memories(&ws_owned, ignore_owned.as_ref())
        })
        .await
        {
            for item in memories_to_context_items(&notes) {
                rule_context.add_item(item);
            }
        }
    }

    let (clean_orig, _) = redact_agent_secrets(original_code);
    let scope_desc = match scope_mode {
        InlineEditScopeMode::Selection => {
            "Replace ONLY the selected code block below, preserving indentation and surrounding style."
                .to_string()
        }
        InlineEditScopeMode::EnclosingBlock => {
            let kind = enclosing_node_kind.unwrap_or("block");
            format!(
                "Update ONLY the enclosing `{kind}` block below, preserving its surrounding indentation and API contract."
            )
        }
        InlineEditScopeMode::InsertAtCaret => {
            "Generate ONLY the code to INSERT directly at the caret between <BEFORE_CARET> and <AFTER_CARET>. Do NOT repeat surrounding lines."
                .to_string()
        }
    };

    let system_prompt = format!(
        "You are Dev Commander's streaming inline code editor for `{file_path}` ({language}). \
         {scope_desc} Follow all attached workspace/user rules and @-mention context. \
         Output ONLY the raw target code without explanations or markdown prose."
    );

    let mut messages = Vec::new();
    let initial_target_block = match scope_mode {
        InlineEditScopeMode::InsertAtCaret => {
            let (clean_pre, _) = redact_agent_secrets(surrounding_prefix.unwrap_or(""));
            let (clean_suf, _) = redact_agent_secrets(surrounding_suffix.unwrap_or(""));
            format!(
                "<BEFORE_CARET>\n{clean_pre}\n</BEFORE_CARET>\n<AFTER_CARET>\n{clean_suf}\n</AFTER_CARET>"
            )
        }
        InlineEditScopeMode::Selection | InlineEditScopeMode::EnclosingBlock => {
            format!("```{language}\n{clean_orig}\n```")
        }
    };

    if conversation_history.is_empty() {
        messages.push(ChatMessage::text(
            "inline-u-0",
            ChatRole::User,
            format!(
                "Instruction: {}\n\nTarget:\n{initial_target_block}",
                prompt.trim()
            ),
            "",
        ));
    } else {
        for (idx, turn) in conversation_history.iter().enumerate() {
            let user_text = if idx == 0 {
                format!(
                    "Instruction: {}\n\nTarget:\n{initial_target_block}",
                    turn.instruction.trim()
                )
            } else {
                format!("Follow-up instruction: {}", turn.instruction.trim())
            };
            messages.push(ChatMessage::text(
                format!("inline-u-{idx}"),
                ChatRole::User,
                user_text,
                "",
            ));
            let (clean_prop, _) = redact_agent_secrets(&turn.proposed_code);
            messages.push(ChatMessage::text(
                format!("inline-a-{idx}"),
                ChatRole::Assistant,
                clean_prop,
                "",
            ));
        }
        messages.push(ChatMessage::text(
            format!("inline-u-{}", conversation_history.len()),
            ChatRole::User,
            format!(
                "Follow-up instruction: {}\nReturn ONLY the complete updated target code.",
                prompt.trim()
            ),
            "",
        ));
    }

    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };
    let catalog_max = embedded_model_catalog()
        .default_max_tokens_for(provider_config.kind, &effective_model)
        .min(4_096);

    let req = AiChatRequest {
        model: effective_model.clone(),
        system_prompt: Some(system_prompt),
        messages,
        context: rule_context,
        max_tokens: Some(catalog_max),
        temperature: Some(0.1),
        enable_prompt_caching: true,
        stream: true,
        ..AiChatRequest::default()
    };

    let mut accumulated = String::new();
    let stream_id_owned = stream_id.to_string();
    let provider_label = provider_config.label.clone();
    let model_for_ev = effective_model.clone();

    let result = match ResolvedAiRoute::for_workflow(provider_config, AiWorkflow::InlineCode)? {
        ResolvedAiRoute::Http(http_cfg) => {
            transport
                .stream_chat(&http_cfg, &req, api_key, ignore_rules, cancel, |chunk| {
                    if !chunk.delta_text.is_empty() {
                        accumulated.push_str(&chunk.delta_text);
                        let cleaned_so_far = extract_code_from_markdown_streaming(&accumulated);
                        on_event(InlineEditStreamEvent {
                            stream_id: stream_id_owned.clone(),
                            delta_text: chunk.delta_text,
                            full_text: cleaned_so_far,
                            done: false,
                            error: None,
                            provider_label: Some(provider_label.clone()),
                            model: Some(model_for_ev.clone()),
                            active_rules_count,
                            usage: None,
                        });
                    }
                })
                .await?
        }
        ResolvedAiRoute::Cli(cli_cfg) => {
            stream_claude_cli_chat_with_options(
                cli_cfg.raw(),
                &req,
                workspace_root,
                ignore_rules,
                false,
                cancel,
                |chunk| {
                    if !chunk.delta_text.is_empty() {
                        accumulated.push_str(&chunk.delta_text);
                        let cleaned_so_far = extract_code_from_markdown_streaming(&accumulated);
                        on_event(InlineEditStreamEvent {
                            stream_id: stream_id_owned.clone(),
                            delta_text: chunk.delta_text,
                            full_text: cleaned_so_far,
                            done: false,
                            error: None,
                            provider_label: Some(provider_label.clone()),
                            model: Some(model_for_ev.clone()),
                            active_rules_count,
                            usage: None,
                        });
                    }
                },
            )
            .await?
        }
    };

    let proposed_code = extract_code_from_markdown(&result.text);
    on_event(InlineEditStreamEvent {
        stream_id: stream_id.to_string(),
        delta_text: String::new(),
        full_text: proposed_code.clone(),
        done: true,
        error: None,
        provider_label: Some(provider_config.label.clone()),
        model: Some(effective_model.clone()),
        active_rules_count,
        usage: Some(result.usage.clone()),
    });

    Ok(InlineCodeResult {
        original_code: original_code.to_string(),
        proposed_code,
        summary: format!(
            "Streamed inline edit for {file_path} via {} ({effective_model})",
            provider_config.label
        ),
        provider_label: provider_config.label.clone(),
        model: effective_model,
        usage: result.usage,
    })
}

fn extract_code_from_markdown_streaming(text: &str) -> String {
    let trimmed = text.trim_start_matches(['\r', '\n']);
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let Some(nl) = after_open.find('\n') else {
            return String::new();
        };
        let body = &after_open[nl + 1..];
        if let Some(close) = body.rfind("```") {
            return body[..close].trim_end_matches('\n').to_string();
        }
        return body.to_string();
    }
    text.to_string()
}

/// Runs a live LLM-backed code review on a unified git diff or source snippet, returning
/// structured findings plus guaranteed defense-in-depth secret leak detection.
#[allow(clippy::too_many_arguments)]
pub async fn run_ai_code_review_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    diff_or_code: &str,
    file_path: &str,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    run_ai_code_review_live_with_rules(
        provider_config,
        model_override,
        api_key,
        diff_or_code,
        file_path,
        None,
        &[],
        ignore_rules,
        transport,
        cancel,
    )
    .await
}

/// Runs a live LLM-backed code review with full multi-format workspace rules and project memory.
#[allow(clippy::too_many_arguments)]
pub async fn run_ai_code_review_live_with_rules(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    diff_or_code: &str,
    file_path: &str,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    if let Some(rules) = ignore_rules
        && !file_path.is_empty()
        && rules.is_ignored(file_path)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Target file is excluded from AI Code Review by .dcaiignore / .aiignore",
            file_path,
        ));
    }

    let review_ref_paths: Vec<String> = if file_path.is_empty() {
        Vec::new()
    } else {
        vec![file_path.to_string()]
    };
    let mut rule_context = resolve_effective_rules(
        workspace_root.filter(|w| w.is_dir()),
        &review_ref_paths,
        user_rules,
    )
    .map(|r| r.to_context_bundle())
    .unwrap_or_default();
    if let Some(ws) = workspace_root.filter(|w| w.is_dir())
        && let Ok(notes) = list_project_memories(ws, ignore_rules)
    {
        for item in memories_to_context_items(&notes) {
            rule_context.add_item(item);
        }
    }

    // Defense-in-depth: detect raw secrets locally BEFORE redacting & sending to LLM.
    let mut guaranteed_secret_findings = detect_secret_findings(diff_or_code, file_path);

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(
            "You are a senior code reviewer. Inspect the provided diff/code against all attached \
             project rules for bugs, security vulnerabilities, performance issues, maintainability \
             problems, and missing tests. Respond ONLY with a valid JSON array of objects with keys: \
             filePath (string), line (integer >= 1), category (\"bug\"|\"security\"|\"performance\"|\"maintainability\"|\"missingTest\"), \
             severity (\"critical\"|\"high\"|\"medium\"|\"low\"), title (string), message (string), suggestedFix (string or null)."
                .to_string(),
        ),
        messages: vec![ChatMessage::text(
            "review-1",
            ChatRole::User,
            format!("File / scope: {file_path}\n\n```diff\n{diff_or_code}\n```"),
            "",
        )],
        context: rule_context,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::CodeReview,
        &req,
        api_key,
        workspace_root,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;

    let mut llm_findings = parse_llm_review_findings(&res.text, file_path);
    guaranteed_secret_findings.append(&mut llm_findings);
    Ok(guaranteed_secret_findings)
}

/// Generates idiomatic Rustdoc / TSDoc / JSDoc documentation using the live LLM provider.
#[allow(clippy::too_many_arguments)]
pub async fn generate_doc_comment_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    code: &str,
    language: &str,
    symbol_name: &str,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<String> {
    let style = match language.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => "Rustdoc (`///` with # Arguments, # Returns, # Errors, # Examples)",
        "js" | "javascript" | "jsx" => "JSDoc (`/** ... */` with @param, @returns, @throws)",
        _ => "TSDoc (`/** ... */` with @param, @returns, @example)",
    };

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "Write a concise, accurate {style} doc comment for `{symbol_name}`. \
             Return ONLY the doc comment block without repeating the function body."
        )),
        messages: vec![ChatMessage::text(
            "doc-1",
            ChatRole::User,
            format!("```{language}\n{code}\n```"),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(2048),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::DocGeneration,
        &req,
        api_key,
        None,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;
    Ok(extract_code_from_markdown(&res.text))
}

/// Generates an OS- and shell-aware terminal command using the live LLM provider.
///
/// Safety invariant: ALWAYS classifies risk locally via [`classify_terminal_command_risk`]
/// and ALWAYS sets `requires_confirmation = true`.
#[allow(clippy::too_many_arguments)]
pub async fn suggest_terminal_command_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    goal: &str,
    shell: &str,
    os: &str,
    cwd: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<TerminalAiSuggestion> {
    let cwd_hint = cwd.unwrap_or(".");
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You translate developer goals into a single precise shell command for shell `{shell}` on OS `{os}` (cwd `{cwd_hint}`). \
             Respond ONLY with a JSON object: {{\"command\": \"...\", \"explanation\": \"...\"}}."
        )),
        messages: vec![ChatMessage::text(
            "term-1",
            ChatRole::User,
            goal.trim().to_string(),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(1024),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::TerminalSuggest,
        &req,
        api_key,
        cwd.map(Path::new),
        None,
        transport,
        cancel,
    )
    .await?;

    let (command, explanation) = parse_terminal_command_json(&res.text, goal);
    let risk = classify_terminal_command_risk(&command);

    Ok(TerminalAiSuggestion {
        command,
        explanation,
        risk,
        requires_confirmation: true,
        shell: shell.to_string(),
        os: os.to_string(),
    })
}

/// Structured result of LLM-based "Explain / Fix Error" on selected terminal output.
/// Safety invariant: `requires_confirmation` is ALWAYS `true` and `risk` is classified locally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalErrorFixResult {
    pub explanation: String,
    pub root_cause: String,
    #[ts(optional = nullable)]
    pub suggested_command: Option<String>,
    pub risk: CommandRiskLevel,
    pub requires_confirmation: bool,
    pub shell: String,
    pub redacted_secrets: usize,
    pub provider_label: String,
    pub model: String,
}

/// Explains selected terminal output / error trace via the live LLM provider and optionally
/// proposes a single safe shell fix command (always requiring explicit user confirmation).
#[allow(clippy::too_many_arguments)]
pub async fn explain_and_fix_terminal_output_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    selected_output: &str,
    last_command: Option<&str>,
    exit_code: Option<i32>,
    shell: &str,
    os: &str,
    cwd: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<TerminalErrorFixResult> {
    if selected_output.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Select terminal output or provide error text before requesting an AI explanation.",
        ));
    }

    let (clean_output, mut redacted_secrets) = redact_agent_secrets(selected_output);
    let clean_cmd = last_command.map(|c| {
        let (clean, r) = redact_agent_secrets(c);
        redacted_secrets = redacted_secrets.saturating_add(r);
        clean
    });
    let cwd_hint = cwd.unwrap_or(".");
    let exit_hint = exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let bounded_output: String = clean_output.chars().take(8_000).collect();
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You are a senior developer diagnosing terminal output in shell `{shell}` on `{os}` (cwd `{cwd_hint}`). \
             Explain the error clearly and, if a shell command fixes or verifies it, suggest ONE concise command. \
             Respond ONLY with a valid JSON object: \
             {{\"explanation\": \"...\", \"rootCause\": \"...\", \"suggestedCommand\": \"...\" or null}}."
        )),
        messages: vec![ChatMessage::text(
            "term-fix-1",
            ChatRole::User,
            format!(
                "Last command: {}\nExit code: {exit_hint}\n\nSelected terminal output:\n```\n{bounded_output}\n```",
                clean_cmd.as_deref().unwrap_or("(unknown)"),
            ),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(1_024),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::TerminalSuggest,
        &req,
        api_key,
        cwd.map(Path::new),
        None,
        transport,
        cancel,
    )
    .await?;

    let (explanation, root_cause, suggested_command) = parse_terminal_error_fix_json(&res.text);
    let risk = suggested_command
        .as_deref()
        .map(classify_terminal_command_risk)
        .unwrap_or(CommandRiskLevel::ReadOnly);
    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };

    Ok(TerminalErrorFixResult {
        explanation,
        root_cause,
        suggested_command,
        risk,
        requires_confirmation: true,
        shell: shell.to_string(),
        redacted_secrets,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

fn parse_terminal_error_fix_json(raw: &str) -> (String, String, Option<String>) {
    let trimmed = raw.trim();
    let body = if let Some(after) = trimmed.strip_prefix("```") {
        let b = after.find('\n').map(|i| &after[i + 1..]).unwrap_or(after);
        b.rfind("```").map(|end| &b[..end]).unwrap_or(b)
    } else {
        trimmed
    };
    if let (Some(start), Some(end)) = (body.find('{'), body.rfind('}'))
        && end >= start
        && let Ok(val) = serde_json::from_str::<Value>(&body[start..=end])
    {
        let explanation = val
            .get("explanation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let root_cause = val
            .get("rootCause")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let suggested_command = val
            .get("suggestedCommand")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        if !explanation.is_empty() {
            return (explanation, root_cause, suggested_command);
        }
    }
    (trimmed.to_string(), String::new(), None)
}

/// Answers a codebase architecture question by retrieving matching files and symbols via
/// `dc-index` FTS5 + symbol index (strictly enforcing `.dcaiignore`/`.aiignore` and secret
/// redaction), verifying every `file:line` citation, and synthesizing the answer with the LLM.
#[allow(clippy::too_many_arguments)]
pub async fn answer_codebase_question_live(
    workspace_root: &Path,
    question: &str,
    max_tokens: usize,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    index_db_path: Option<&Path>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<CodebaseQaAnswer> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let ignore_rules = AiIgnoreRules::load_from_workspace(workspace_root)?;
    let (clean_question, question_redactions) = redact_agent_secrets(question.trim());
    let (citations, mut excluded_by_ignore, mut redacted_secrets) = retrieve_verified_citations(
        workspace_root,
        &ignore_rules,
        index_db_path,
        &clean_question,
    )?;
    redacted_secrets = redacted_secrets.saturating_add(question_redactions);

    let mut context_bundle = ContextBundle::default();
    for (idx, cit) in citations.iter().enumerate() {
        context_bundle.add_item(ContextItem::new(
            format!("qa-cit-{idx}"),
            ContextItemKind::OpenFile,
            format!("{}:{}", cit.file_path, cit.line),
            Some(cit.file_path.clone()),
            cit.snippet.clone(),
            true,
        ));
    }

    let citations_summary = if citations.is_empty() {
        "No direct indexed file matches found.".to_string()
    } else {
        citations
            .iter()
            .map(|c| format!("- {}:{} -> {}", c.file_path, c.line, c.snippet))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(
            "You are Dev Commander's Codebase Q&A assistant. Answer the developer's question \
             concisely using ONLY the verified workspace excerpts provided. Cite relevant \
             `file:line` references from the excerpts."
                .to_string(),
        ),
        messages: vec![ChatMessage::text(
            "qa-1",
            ChatRole::User,
            format!(
                "Question: {clean_question}\n\nVerified indexed excerpts:\n{citations_summary}"
            ),
            "",
        )],
        context: context_bundle,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::CodebaseQa,
        &req,
        api_key,
        Some(workspace_root),
        Some(&ignore_rules),
        transport,
        cancel,
    )
    .await?;

    excluded_by_ignore = excluded_by_ignore.saturating_add(res.excluded_by_ignore);
    redacted_secrets = redacted_secrets.saturating_add(res.redacted_secrets);

    let used_tokens = res
        .usage
        .total_tokens
        .map(|t| t as usize)
        .unwrap_or_else(|| estimate_tokens(&clean_question) + estimate_tokens(&res.text));

    Ok(CodebaseQaAnswer {
        question: clean_question,
        answer: res.text.trim().to_string(),
        citations,
        budget: TokenBudgetSummary {
            used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        },
    })
}

// ---------------------------------------------------------------------------
// Internal Tool & Retrieval Helpers
// ---------------------------------------------------------------------------

/// Read-only workspace inspection tools exposed to AI Chat (strictly zero file writes or shell execution).
pub fn builtin_chat_read_tool_specs() -> Vec<LlmToolSpec> {
    vec![
        LlmToolSpec {
            name: "read_file".to_string(),
            description: "Reads a workspace-relative file (respects .dcaiignore/.aiignore and redacts secrets). Supports optional 1-based start_line and end_line.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative file path" },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        },
        LlmToolSpec {
            name: "codebase_search".to_string(),
            description: "Hybrid semantic + FTS5 + import-graph code search across Tree-sitter chunks (respects .dcaiignore/.aiignore and redacts secrets).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Natural-language or symbol query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30 },
                    "path_prefix": { "type": "string" },
                    "context_files": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "search_workspace".to_string(),
            description: "Searches workspace files and code symbols via dc-index FTS5 & symbol index.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query text or symbol name" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "list_symbols".to_string(),
            description: "Lists indexed code symbols (functions, structs, classes, interfaces) matching an optional query or workspace-relative file_path.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional symbol name filter" },
                    "file_path": { "type": "string", "description": "Optional workspace-relative file path filter" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }),
        },
    ]
}

fn summarize_chat_tool_invocation(name: &str, args: &Value) -> String {
    match name {
        "read_file" => {
            let p = args.get("path").and_then(Value::as_str).unwrap_or("");
            format!("read_file({p})")
        }
        "codebase_search" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            format!("codebase_search(\"{q}\")")
        }
        "search_workspace" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            format!("search_workspace(\"{q}\")")
        }
        "list_symbols" => {
            let q = args
                .get("query")
                .or_else(|| args.get("file_path"))
                .or_else(|| args.get("filePath"))
                .and_then(Value::as_str)
                .unwrap_or("*");
            format!("list_symbols({q})")
        }
        other => other.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_chat_read_tool(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    name: &str,
    args: &Value,
    excluded_by_ignore: &mut usize,
    redacted_secrets: &mut usize,
) -> Result<String, String> {
    match name {
        "codebase_search" => {
            match execute_codebase_search(
                workspace_root,
                ignore_rules,
                index_db_path,
                embed_config,
                embed_api_key,
                args,
            )
            .await
            {
                Ok((out, ignored_cnt, red)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    *redacted_secrets = redacted_secrets.saturating_add(red);
                    Ok(out)
                }
                Err(e) => Err(e),
            }
        }
        "read_file" => {
            let rel_path = args
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if rel_path.is_empty() {
                return Err("read_file requires a non-empty path".to_string());
            }
            if ignore_rules.is_ignored(rel_path) {
                *excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                return Err("File excluded by .dcaiignore / .aiignore".to_string());
            }
            let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let raw = fs::read_to_string(&abs)
                .map_err(|err| format!("Failed to read '{rel_path}': {err}"))?;
            let start_line = args
                .get("start_line")
                .or_else(|| args.get("startLine"))
                .and_then(Value::as_u64)
                .map(|v| v.max(1) as usize);
            let end_line = args
                .get("end_line")
                .or_else(|| args.get("endLine"))
                .and_then(Value::as_u64)
                .map(|v| v.max(1) as usize);

            let sliced = if start_line.is_some() || end_line.is_some() {
                let start = start_line.unwrap_or(1);
                let end = end_line.unwrap_or(usize::MAX);
                raw.lines()
                    .enumerate()
                    .filter_map(|(idx, line)| {
                        let line_no = idx + 1;
                        (line_no >= start && line_no <= end).then(|| format!("{line_no}: {line}"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                raw
            };
            let (clean, red) = redact_agent_secrets(&sliced);
            *redacted_secrets = redacted_secrets.saturating_add(red);
            Ok(truncate_tool_output(&clean))
        }
        "search_workspace" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;
            match search_workspace_with_index(
                workspace_root,
                ignore_rules,
                index_db_path,
                query,
                limit.clamp(1, 50),
            ) {
                Ok((hits_text, ignored_cnt, red)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    *redacted_secrets = redacted_secrets.saturating_add(red);
                    Ok(truncate_tool_output(&hits_text))
                }
                Err(e) => Err(e.message),
            }
        }
        "list_symbols" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let file_filter = args
                .get("file_path")
                .or_else(|| args.get("filePath"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(40) as usize;
            match list_workspace_symbols(
                workspace_root,
                ignore_rules,
                index_db_path,
                query,
                file_filter,
                limit.clamp(1, 100),
            ) {
                Ok((sym_text, ignored_cnt)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    Ok(truncate_tool_output(&sym_text))
                }
                Err(e) => Err(e.message),
            }
        }
        other => Err(format!(
            "Tool '{other}' is not allowed in read-only AI Chat mode (only read_file, codebase_search, search_workspace, list_symbols are permitted)."
        )),
    }
}

fn list_workspace_symbols(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    query: &str,
    file_filter: Option<&str>,
    limit: usize,
) -> DcResult<(String, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
    let normalized_filter = file_filter.map(|f| f.replace('\\', "/"));
    let syms = store.search_symbols(query, limit.saturating_mul(2).max(limit))?;
    let mut excluded = 0usize;
    let mut lines = Vec::new();
    for sym in syms {
        if ignore_rules.is_ignored(&sym.rel_path) {
            excluded = excluded.saturating_add(1);
            continue;
        }
        if let Some(ref f) = normalized_filter
            && !sym.rel_path.replace('\\', "/").ends_with(f.as_str())
        {
            continue;
        }
        lines.push(format!(
            "{}:{} {} ({:?})",
            sym.rel_path, sym.line, sym.name, sym.kind
        ));
        if lines.len() >= limit {
            break;
        }
    }
    if lines.is_empty() {
        Ok(("No matching workspace symbols found.".to_string(), excluded))
    } else {
        Ok((lines.join("\n"), excluded))
    }
}

fn open_or_build_index(
    workspace_root: &Path,
    index_db_path: Option<&Path>,
) -> DcResult<WorkspaceIndexStore> {
    let mut store = match index_db_path {
        Some(path) => WorkspaceIndexStore::open(path)?,
        None => WorkspaceIndexStore::open_in_memory()?,
    };
    let stats = store.stats()?;
    if stats.indexed_files == 0 {
        let _ = store.index_workspace(workspace_root, None)?;
    }
    Ok(store)
}

fn retrieve_verified_citations(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    question: &str,
) -> DcResult<(Vec<CodeCitation>, usize, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
    let keywords = extract_keywords(question);
    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;
    let mut seen_keys: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut citations: Vec<CodeCitation> = Vec::new();

    // Count ignored files present in the index so token budget accounting stays transparent.
    if let Ok(indexed_files) = store.list_files() {
        for f in &indexed_files {
            if ignore_rules.is_ignored(&f.rel_path) {
                excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            }
        }
    }

    for kw in &keywords {
        if let Ok(sym_hits) = store.search_symbols(kw, 12) {
            for hit in sym_hits {
                if ignore_rules.is_ignored(&hit.rel_path) {
                    continue;
                }
                if seen_keys.insert((hit.rel_path.clone(), hit.line))
                    && let Some((line_text, red)) =
                        read_verified_line(workspace_root, &hit.rel_path, hit.line)
                {
                    redacted_secrets = redacted_secrets.saturating_add(red);
                    citations.push(CodeCitation {
                        file_path: hit.rel_path,
                        line: hit.line,
                        snippet: line_text,
                    });
                }
            }
        }
        if let Ok(ft_hits) = store.search_fulltext(kw, 12) {
            for hit in ft_hits {
                if ignore_rules.is_ignored(&hit.rel_path) {
                    continue;
                }
                if let Some((line_no, snippet, red)) =
                    find_keyword_line(workspace_root, &hit.rel_path, kw)
                    && seen_keys.insert((hit.rel_path.clone(), line_no))
                {
                    redacted_secrets = redacted_secrets.saturating_add(red);
                    citations.push(CodeCitation {
                        file_path: hit.rel_path,
                        line: line_no,
                        snippet,
                    });
                }
            }
        }
    }

    citations.truncate(MAX_QA_CITATIONS);
    Ok((citations, excluded_by_ignore, redacted_secrets))
}

fn search_workspace_with_index(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    query: &str,
    limit: usize,
) -> DcResult<(String, usize, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
    let mut excluded = 0usize;
    let mut redactions = 0usize;
    let mut lines = Vec::new();

    if let Ok(syms) = store.search_symbols(query, limit) {
        for sym in syms {
            if ignore_rules.is_ignored(&sym.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            lines.push(format!(
                "[symbol] {}:{} {} ({:?})",
                sym.rel_path, sym.line, sym.name, sym.kind
            ));
        }
    }

    if let Ok(hits) = store.search_fulltext(query, limit) {
        for hit in hits {
            if ignore_rules.is_ignored(&hit.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            let (clean_snip, red) = redact_agent_secrets(&hit.snippet);
            redactions = redactions.saturating_add(red);
            lines.push(format!("[match] {}: {}", hit.rel_path, clean_snip));
        }
    }

    if lines.is_empty() {
        Ok((
            format!("No workspace index matches for '{query}'."),
            excluded,
            redactions,
        ))
    } else {
        Ok((lines.join("\n"), excluded, redactions))
    }
}

fn read_verified_line(workspace_root: &Path, rel_path: &str, line: u32) -> Option<(String, usize)> {
    let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path)).ok()?;
    let raw = fs::read_to_string(&abs).ok()?;
    let idx = line.saturating_sub(1) as usize;
    let found = raw.lines().nth(idx)?;
    let (clean, red) = redact_agent_secrets(found.trim());
    Some((clean.chars().take(MAX_SNIPPET_CHARS).collect(), red))
}

fn find_keyword_line(
    workspace_root: &Path,
    rel_path: &str,
    keyword: &str,
) -> Option<(u32, String, usize)> {
    let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path)).ok()?;
    let raw = fs::read_to_string(&abs).ok()?;
    let kw_lower = keyword.to_ascii_lowercase();
    for (idx, line) in raw.lines().enumerate() {
        if line.to_ascii_lowercase().contains(&kw_lower) {
            let (clean, red) = redact_agent_secrets(line.trim());
            return Some((
                (idx + 1) as u32,
                clean.chars().take(MAX_SNIPPET_CHARS).collect(),
                red,
            ));
        }
    }
    None
}

fn extract_keywords(question: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "where", "what", "when", "which", "does", "from", "into", "with", "this", "that", "have",
        "about", "how", "the", "and", "for", "are", "was", "were", "can", "you",
    ];
    let mut kws: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && !STOP.contains(&s.as_str()))
        .collect();
    kws.sort();
    kws.dedup();
    kws
}

fn extract_code_from_markdown(text: &str) -> String {
    let trimmed = text.trim();
    if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after[body_start..];
        if let Some(end) = body.rfind("```") {
            return body[..end].trim_end_matches('\n').to_string();
        }
    }
    trimmed.to_string()
}

fn detect_secret_findings(diff_or_code: &str, file_path: &str) -> Vec<AiCodeReviewFinding> {
    let mut findings = Vec::new();
    for (idx, line) in diff_or_code.lines().enumerate() {
        let (_, hits) = redact_agent_secrets(line);
        if hits > 0 {
            findings.push(AiCodeReviewFinding {
                id: format!("rev-sec-{}", idx + 1),
                file_path: file_path.to_string(),
                line: (idx + 1) as u32,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Hardcoded secret or private key detected".to_string(),
                message: "Credential or private key literal detected; move secrets to environment variables or OS keyring.".to_string(),
                suggested_fix: Some("Load credential from environment variable or OS keyring".to_string()),
                dismissed: false,
            });
        }
    }
    findings
}

fn parse_llm_review_findings(raw: &str, default_file: &str) -> Vec<AiCodeReviewFinding> {
    let json_text = extract_code_from_markdown(raw);
    let parsed: Option<Vec<Value>> = serde_json::from_str(&json_text).ok().or_else(|| {
        let start = json_text.find('[')?;
        let end = json_text.rfind(']')?;
        serde_json::from_str(&json_text[start..=end]).ok()
    });
    let Some(items) = parsed else {
        return Vec::new();
    };

    items
        .into_iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let title = item.get("title")?.as_str()?.trim().to_string();
            let (clean_title, _) = redact_agent_secrets(&title);
            let message_raw = item
                .get("message")
                .or_else(|| item.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let (clean_message, _) = redact_agent_secrets(message_raw);
            let file = item
                .get("filePath")
                .or_else(|| item.get("file_path"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_file)
                .to_string();
            let line = item.get("line").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
            let category = match item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("maintainability")
                .to_ascii_lowercase()
                .as_str()
            {
                "bug" => ReviewCategory::Bug,
                "security" => ReviewCategory::Security,
                "performance" => ReviewCategory::Performance,
                "missingtest" | "missing_test" => ReviewCategory::MissingTest,
                _ => ReviewCategory::Maintainability,
            };
            let severity = match item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_ascii_lowercase()
                .as_str()
            {
                "critical" => ReviewSeverity::Critical,
                "high" => ReviewSeverity::High,
                "low" => ReviewSeverity::Low,
                _ => ReviewSeverity::Medium,
            };
            let suggested_fix = item
                .get("suggestedFix")
                .or_else(|| item.get("suggested_fix"))
                .and_then(Value::as_str)
                .map(|s| redact_agent_secrets(s.trim()).0)
                .filter(|s| !s.is_empty());

            Some(AiCodeReviewFinding {
                id: format!("rev-llm-{}", idx + 1),
                file_path: file,
                line,
                category,
                severity,
                title: clean_title,
                message: clean_message,
                suggested_fix,
                dismissed: false,
            })
        })
        .collect()
}

fn parse_terminal_command_json(raw: &str, goal: &str) -> (String, String) {
    let cleaned = extract_code_from_markdown(raw);
    let parsed: Option<Value> = serde_json::from_str(&cleaned).ok().or_else(|| {
        let start = cleaned.find('{')?;
        let end = cleaned.rfind('}')?;
        serde_json::from_str(&cleaned[start..=end]).ok()
    });
    if let Some(val) = parsed
        && let Some(cmd) = val
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        let explanation = val
            .get("explanation")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("AI-generated shell command for your goal.")
            .to_string();
        return (cmd.to_string(), explanation);
    }
    let first_line = cleaned
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    (
        first_line,
        format!("AI-generated command for goal: {}", goal.trim()),
    )
}

fn truncate_tool_output(text: &str) -> String {
    if text.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        format!("{truncated}\n... [truncated]")
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_usage_detailed(
    input: u64,
    output: u64,
    cache_create: u64,
    cache_read: u64,
    thinking: u64,
    total: u64,
    cost: Option<f64>,
) -> AiUsageMetrics {
    AiUsageMetrics {
        input_tokens: (input > 0).then_some(input),
        output_tokens: (output > 0).then_some(output),
        total_tokens: (total > 0).then_some(total),
        cache_creation_input_tokens: (cache_create > 0).then_some(cache_create),
        cache_read_input_tokens: (cache_read > 0).then_some(cache_read),
        thinking_tokens: (thinking > 0).then_some(thinking),
        estimated_cost_usd: cost,
        cost_known: cost.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentApprovalPolicy, CommandRiskLevel, DCAIIGNORE_FILE_NAME};
    use crate::models::AiProviderKind;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut content_len = None;
        let mut header_end = None;
        loop {
            let n = socket.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none()
                && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let hdrs = String::from_utf8_lossy(&buf[..pos]);
                for line in hdrs.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse::<usize>().ok();
                    }
                }
            }
            if let Some(h_end) = header_end
                && buf.len() >= h_end + content_len.unwrap_or(0)
            {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn live_agent_loop_executes_tools_stages_real_diff_and_respects_restricted_mode() {
        let ws = TempDir::new().expect("ws");
        let hist = TempDir::new().expect("hist");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(
            ws.path().join("src/math.rs"),
            "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
        )
        .expect("write math.rs");
        fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), ".env\n").expect("write ignore");
        fs::write(ws.path().join(".env"), "SECRET=never-expose").expect("write .env");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());
        let turn_num = Arc::new(AtomicUsize::new(0));
        let turn_num_srv = Arc::clone(&turn_num);

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let _raw = read_request(&mut socket).await;
                let n = turn_num_srv.fetch_add(1, Ordering::SeqCst);
                let body = match n {
                    0 => json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Reading src/math.rs first.",
                                "tool_calls": [
                                    { "id": "c1", "type": "function", "function": { "name": "read_file", "arguments": "{\"path\":\"src/math.rs\"}" } },
                                    { "id": "c2", "type": "function", "function": { "name": "run_command", "arguments": "{\"command\":\"echo\",\"args\":[\"hi\"]}" } }
                                ]
                            },
                            "finish_reason": "tool_calls"
                        }],
                        "usage": { "prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70 }
                    }),
                    1 => json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Staging doc comment edit.",
                                "tool_calls": [
                                    {
                                        "id": "c3",
                                        "type": "function",
                                        "function": {
                                            "name": "propose_edit",
                                            "arguments": serde_json::to_string(&json!({
                                                "file_path": "src/math.rs",
                                                "proposed_content": "/// Adds two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\n"
                                            })).expect("json")
                                        }
                                    }
                                ]
                            },
                            "finish_reason": "tool_calls"
                        }],
                        "usage": { "prompt_tokens": 80, "completion_tokens": 30, "total_tokens": 110 }
                    }),
                    _ => json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Staged documentation patch for src/math.rs."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 90, "completion_tokens": 15, "total_tokens": 105 }
                    }),
                };
                let body_str = body.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body_str.len(),
                    body_str
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        // Untrusted workspace: read_file & propose_edit succeed, run_command MUST be blocked!
        let engine = AgentSessionEngine::new(
            ws.path(),
            hist.path(),
            false,
            AgentApprovalPolicy::Allowlist,
        )
        .expect("engine");
        let cfg = ApiProviderConfig {
            id: "local".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url,
            api_key_env_var: None,
            enabled: true,
        };
        let transport = AiHttpTransport::default();
        let cancel = CancellationHandle::new();

        let res = run_live_agent_session(
            &engine,
            "Add doc comment to math.rs",
            &cfg,
            None,
            &transport,
            None,
            None,
            16_000,
            &cancel,
            None,
            |_| {},
        )
        .await
        .expect("run live agent");

        assert!(!res.cancelled);
        assert!(res.blocked_tools.contains(&AgentToolKind::RunShellCommand));
        let cs = res.change_set.expect("proposed change set");
        assert_eq!(cs.files.len(), 1);
        assert_eq!(cs.files[0].file_path, "src/math.rs");
        assert!(
            cs.files[0]
                .proposed_content
                .contains("/// Adds two numbers.")
        );
        assert_eq!(res.usage.total_tokens, Some(285));
        assert!(res.assistant_summary.contains("src/math.rs"));

        server.abort();
    }

    #[tokio::test]
    async fn live_codebase_qa_review_docs_and_terminal_ai_use_http_and_dc_index() {
        let ws = TempDir::new().expect("ws");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(
            ws.path().join("src/auth.rs"),
            "pub fn verify_session_token(tok: &str) -> bool { !tok.is_empty() }\n",
        )
        .expect("write auth.rs");
        fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), "secret.env\n").expect("write ignore");
        fs::write(
            ws.path().join("secret.env"),
            "verify_session_token=sk-ant-api03-never-leak",
        )
        .expect("write secret");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let raw = read_request(&mut socket).await;
                let reply = if raw.contains("Codebase Q&A") {
                    assert!(!raw.contains("sk-ant-api03-never-leak"));
                    "Session verification is handled in src/auth.rs:1 (`verify_session_token`)."
                } else if raw.contains("senior code reviewer") {
                    r#"[{"filePath":"src/auth.rs","line":1,"category":"security","severity":"high","title":"Use constant-time comparison","message":"Avoid timing attacks on tokens.","suggestedFix":"Use subtle::ConstantTimeEq"}]"#
                } else if raw.contains("shell command") {
                    r#"{"command":"rm -rf ./dist","explanation":"Deletes dist recursively"}"#
                } else {
                    "```rust\n/// Verifies a session token.\n```"
                };
                let body = json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": reply },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 30, "completion_tokens": 20, "total_tokens": 50 }
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let cfg = ApiProviderConfig {
            id: "local".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url,
            api_key_env_var: None,
            enabled: true,
        };
        let transport = AiHttpTransport::default();
        let cancel = CancellationHandle::new();

        // 1. Live Codebase Q&A via dc-index FTS5 + LLM
        let qa = answer_codebase_question_live(
            ws.path(),
            "Where is verify_session_token defined?",
            8_000,
            &cfg,
            "",
            None,
            None,
            &transport,
            &cancel,
        )
        .await
        .expect("live qa");
        assert!(qa.answer.contains("src/auth.rs:1"));
        assert!(!qa.citations.is_empty());
        assert_eq!(qa.citations[0].file_path, "src/auth.rs");
        assert_eq!(qa.budget.excluded_by_ignore, 1);

        // 2. Live Code Review
        let findings = run_ai_code_review_live(
            &cfg,
            "",
            None,
            "+pub fn verify_session_token(tok: &str) -> bool { tok == \"AKIAIOSFODNN7EXAMPLE\" }",
            "src/auth.rs",
            None,
            &transport,
            &cancel,
        )
        .await
        .expect("live review");
        assert!(
            findings
                .iter()
                .any(|f| f.severity == ReviewSeverity::Critical)
        );
        assert!(findings.iter().any(|f| f.title.contains("constant-time")));

        // 3. Live Terminal AI always classifies destructive commands locally & requires confirmation
        let suggestion = suggest_terminal_command_live(
            &cfg,
            "",
            None,
            "wipe dist folder",
            "zsh",
            "macos",
            Some("/tmp"),
            &transport,
            &cancel,
        )
        .await
        .expect("live terminal ai");
        assert_eq!(suggestion.command, "rm -rf ./dist");
        assert_eq!(suggestion.risk, CommandRiskLevel::Destructive);
        assert!(suggestion.requires_confirmation);

        // 4. Live Doc Gen
        let doc = generate_doc_comment_live(
            &cfg,
            "",
            None,
            "pub fn verify_session_token(tok: &str) -> bool { !tok.is_empty() }",
            "rust",
            "verify_session_token",
            None,
            &transport,
            &cancel,
        )
        .await
        .expect("live docs");
        assert_eq!(doc, "/// Verifies a session token.");

        server.abort();
    }
}
