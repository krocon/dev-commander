//! Live LLM-backed workflows for Dev Commander: multi-step tool-calling Agent Loop,
//! Inline Code Generation, AI Code Review, Doc Comment Generation, Terminal AI,
//! and `dc-index`-grounded Codebase Q&A (`crates/dc-ai`).

use crate::agent::{
    AgentEvent, AgentPlanStep, AgentSessionEngine, AgentStepStatus, AgentToolCall, AgentToolKind,
    AiChangeSet, AiCodeReviewFinding, AiFilePatch, AiIgnoreRules, CodeCitation, CodebaseQaAnswer,
    ReviewCategory, ReviewSeverity, TerminalAiSuggestion, TokenBudgetSummary,
    classify_terminal_command_risk, estimate_tokens, redact_agent_secrets,
};
use crate::catalog::embedded_model_catalog;
use crate::claude_cli::{stream_claude_cli_chat, stream_claude_cli_chat_with_options};
use crate::mcp::McpClientManager;
use crate::models::{
    AiStreamChunk, AiUsageMetrics, AiWorkflow, ApiProviderConfig, ChatContentBlock, ChatMessage,
    ChatRole, ChatToolEvent, ChatToolEventStatus, ContextBundle, ContextItem, ContextItemKind,
    HttpProviderConfig, InlineCodeResult, QuickAiActionKind, ResolvedAiRoute, ThinkingConfig,
};
use crate::providers::{AiChatRequest, build_quick_action_prompt, collect_project_rule_files};
use crate::sandbox::{SandboxBackendKind, SandboxPolicy, execute_in_sandbox};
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
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const MAX_AGENT_TURNS: usize = 8;
const MAX_CHAT_TOOL_ROUNDS: usize = 6;
const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;
const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 30;
const MAX_COMMAND_TIMEOUT_SECS: u64 = 120;
const MAX_LIST_FILES: usize = 200;
const MAX_QA_CITATIONS: usize = 8;
const MAX_SNIPPET_CHARS: usize = 200;

/// Default system prompt used for AI Chat when the user has not provided a custom prompt.
pub const DEFAULT_CHAT_SYSTEM_PROMPT: &str = "You are Dev Commander AI, a precise, grounded software engineering assistant embedded in the Dev Commander IDE. \
Prefer concrete, accurate answers grounded in the workspace files and symbols. \
When read-only workspace tools are available (`read_file`, `search_workspace`, `list_symbols`), inspect relevant code before making claims about symbols or behavior. \
Never fabricate file contents you have not read.";

/// Async approval callback invoked whenever the agent requests a non-auto-approved tool.
pub type AsyncToolApprover =
    Box<dyn Fn(AgentToolCall) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// Result of a real multi-step LLM agent session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveAgentSessionResult {
    pub plan: Vec<AgentPlanStep>,
    pub events: Vec<AgentEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_set: Option<AiChangeSet>,
    pub budget: TokenBudgetSummary,
    pub usage: AiUsageMetrics,
    pub blocked_tools: Vec<AgentToolKind>,
    pub cancelled: bool,
    pub assistant_summary: String,
}

/// Runs a real multi-step LLM tool-calling agent session against `provider_config`.
///
/// Built-in tools: `read_file`, `search_workspace` (`dc-index` FTS5 + symbols), `list_files`,
/// `propose_edit` (staged into Diff Review queue), `run_command` (strictly gated on Workspace
/// Trust + approval + bounded timeout), plus any active tools discovered on `mcp_manager`.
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
    mut emit: F,
) -> DcResult<LiveAgentSessionResult>
where
    F: FnMut(AgentEvent),
{
    let (clean_goal, goal_redactions) = redact_agent_secrets(goal.trim());
    if clean_goal.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Agent goal must not be empty",
        ));
    }

    // Type-safe capability gate: CLI providers (e.g. ClaudeCodeCli) can never enter the HTTP agent loop.
    let http_cfg =
        HttpProviderConfig::try_from_for_workflow(provider_config, AiWorkflow::AgentLoop)?;

    let mut events: Vec<AgentEvent> = Vec::new();
    let mut blocked_tools: Vec<AgentToolKind> = Vec::new();
    let mut patches: Vec<AiFilePatch> = Vec::new();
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
    let mut redacted_secrets: usize = goal_redactions;
    let mut estimated_used_tokens: usize = estimate_tokens(&clean_goal);

    let mut plan = vec![
        AgentPlanStep {
            id: "step-1".to_string(),
            title: "Inspect workspace & gather context".to_string(),
            status: AgentStepStatus::InProgress,
            tool: Some(AgentToolKind::SearchWorkspace),
            detail: Some(clean_goal.clone()),
        },
        AgentPlanStep {
            id: "step-2".to_string(),
            title: "Propose targeted edits for review".to_string(),
            status: AgentStepStatus::Pending,
            tool: Some(AgentToolKind::ProposeEdit),
            detail: None,
        },
        AgentPlanStep {
            id: "step-3".to_string(),
            title: "Verify & summarize changes".to_string(),
            status: AgentStepStatus::Pending,
            tool: Some(AgentToolKind::RunShellCommand),
            detail: None,
        },
    ];

    let mut push_event = |ev: AgentEvent| {
        events.push(ev.clone());
        emit(ev);
    };

    push_event(AgentEvent::PlanUpdated {
        steps: plan.clone(),
    });

    // Build tool catalog (built-in IDE tools + active MCP server tools).
    let mut tools = builtin_agent_tool_specs();
    let mut mcp_tool_map: Vec<(String, String, String)> = Vec::new();
    if let Some(mgr) = mcp_manager {
        for mcp_tool in mgr.list_all_cached_tools().await {
            let exposed_name = format!("mcp__{}__{}", mcp_tool.server_id, mcp_tool.name);
            tools.push(LlmToolSpec {
                name: exposed_name.clone(),
                description: format!("[MCP {}] {}", mcp_tool.server_id, mcp_tool.description),
                input_schema: mcp_tool.input_schema,
            });
            mcp_tool_map.push((exposed_name, mcp_tool.server_id, mcp_tool.name));
        }
    }

    let system_prompt = format!(
        "You are Dev Commander's autonomous IDE coding agent operating on workspace `{}`. \
         Workspace trusted: {}. \
         Use tools to inspect files (`read_file`, `search_workspace`, `list_files`), propose \
         multi-file edits via `propose_edit` (providing full proposed file content so the IDE \
         can compute reviewable hunks), and optionally run verification commands via `run_command`. \
         Never invent file contents you have not read. Keep responses concise and grounded.",
        engine.workspace_root().display(),
        engine.workspace_trusted()
    );

    let mut messages = vec![ChatMessage::text(
        "agent-user-0",
        ChatRole::User,
        clean_goal.clone(),
        "",
    )];

    let catalog_entry = embedded_model_catalog()
        .find_model(http_cfg.http_kind().as_provider_kind(), http_cfg.model());
    let catalog_max_tokens = embedded_model_catalog()
        .default_max_tokens_for(http_cfg.http_kind().as_provider_kind(), http_cfg.model());
    let agent_thinking = catalog_entry
        .filter(|e| e.thinking_mode != crate::catalog::ModelThinkingMode::None)
        .map(|_| ThinkingConfig {
            enabled: true,
            effort: crate::models::ThinkingEffort::Medium,
            budget_tokens: None,
        });

    let mut final_summary = String::new();
    let mut turn_counter: usize = 0;

    for turn in 0..MAX_AGENT_TURNS {
        turn_counter = turn + 1;
        if cancel.is_cancelled() || engine.is_cancelled() {
            for step in &mut plan {
                if matches!(
                    step.status,
                    AgentStepStatus::Pending | AgentStepStatus::InProgress
                ) {
                    step.status = AgentStepStatus::Cancelled;
                }
            }
            push_event(AgentEvent::Cancelled {
                reason: "Agent cancelled by user".to_string(),
            });
            return Ok(LiveAgentSessionResult {
                plan,
                events,
                change_set: (!patches.is_empty())
                    .then(|| AiChangeSet::new(clean_goal.clone(), "Partial agent edits", patches)),
                budget: TokenBudgetSummary {
                    used_tokens: estimated_used_tokens,
                    max_tokens,
                    excluded_by_ignore,
                    redacted_secrets,
                },
                usage: finalize_usage_detailed(
                    total_input,
                    total_output,
                    total_cache_create,
                    total_cache_read,
                    total_thinking,
                    total_tokens_sum,
                    (has_cost && all_costs_known).then_some(total_cost),
                ),
                blocked_tools,
                cancelled: true,
                assistant_summary: "Cancelled by user.".to_string(),
            });
        }

        let chat_req = AiChatRequest {
            model: String::new(),
            system_prompt: Some(system_prompt.clone()),
            messages: messages.clone(),
            context: ContextBundle::default(),
            tools: tools.clone(),
            max_tokens: Some(catalog_max_tokens),
            temperature: Some(0.1),
            thinking: agent_thinking.clone(),
            enable_prompt_caching: true,
            gemini_cached_content: None,
            stream: true,
        };

        let mut streamed_any_delta = false;
        let turn_output = match transport
            .stream_chat_with_tools(
                &http_cfg,
                &chat_req,
                &tools,
                api_key,
                Some(engine.ignore_rules()),
                cancel,
                |chunk| {
                    if !chunk.delta_text.is_empty() {
                        streamed_any_delta = true;
                        push_event(AgentEvent::MessageDelta {
                            text: chunk.delta_text,
                        });
                    }
                },
            )
            .await
        {
            Ok(out) => out,
            Err(err) if err.code == DcErrorCode::Cancelled => {
                push_event(AgentEvent::Cancelled {
                    reason: err.message,
                });
                return Ok(LiveAgentSessionResult {
                    plan,
                    events,
                    change_set: (!patches.is_empty()).then(|| {
                        AiChangeSet::new(clean_goal.clone(), "Partial agent edits", patches)
                    }),
                    budget: TokenBudgetSummary {
                        used_tokens: estimated_used_tokens,
                        max_tokens,
                        excluded_by_ignore,
                        redacted_secrets,
                    },
                    usage: finalize_usage_detailed(
                        total_input,
                        total_output,
                        total_cache_create,
                        total_cache_read,
                        total_thinking,
                        total_tokens_sum,
                        (has_cost && all_costs_known).then_some(total_cost),
                    ),
                    blocked_tools,
                    cancelled: true,
                    assistant_summary: "Cancelled.".to_string(),
                });
            }
            Err(err) => {
                push_event(AgentEvent::Error {
                    message: err.message.clone(),
                });
                return Err(err);
            }
        };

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
        let turn_total = embedded_model_catalog()
            .resolve_total_tokens(
                Some(http_cfg.http_kind().as_provider_kind()),
                http_cfg.model(),
                &turn_output.usage,
            )
            .unwrap_or(0);
        total_tokens_sum = total_tokens_sum.saturating_add(turn_total);
        if let Some(c) = turn_output.usage.estimated_cost_usd {
            total_cost += c;
            has_cost = true;
        } else if turn_output.usage.total_tokens.unwrap_or(0) > 0 && !turn_output.usage.cost_known {
            all_costs_known = false;
        }

        if !turn_output.assistant_text.trim().is_empty() {
            final_summary = turn_output.assistant_text.clone();
            estimated_used_tokens =
                estimated_used_tokens.saturating_add(estimate_tokens(&turn_output.assistant_text));
            if !streamed_any_delta {
                push_event(AgentEvent::MessageDelta {
                    text: turn_output.assistant_text.clone(),
                });
            }
        }

        if !turn_output.assistant_text.is_empty() || !turn_output.content_blocks.is_empty() {
            messages.push(ChatMessage {
                id: format!("agent-asst-{turn}"),
                role: ChatRole::Assistant,
                content: turn_output.assistant_text.clone(),
                timestamp: String::new(),
                blocks: turn_output.content_blocks.clone(),
            });
        }

        if turn_output.tool_calls.is_empty() {
            break;
        }

        let mut tool_results_summary = Vec::new();
        let mut tool_result_blocks = Vec::new();

        for call_req in turn_output.tool_calls {
            let tool_kind = map_tool_name_to_kind(&call_req.name);
            let mut call_record = AgentToolCall {
                id: call_req.id.clone(),
                tool: tool_kind,
                arguments: call_req.arguments.clone(),
                approved: false,
                blocked_reason: None,
                output_preview: None,
            };

            // 1. Check Workspace Trust unconditionally first.
            if !engine.workspace_trusted() && tool_kind.requires_workspace_trust() {
                let reason = format!(
                    "Tool '{}' is blocked in Restricted Mode because the workspace is untrusted.",
                    call_req.name
                );
                blocked_tools.push(tool_kind);
                push_event(AgentEvent::ToolCallBlocked {
                    call_id: call_record.id.clone(),
                    tool: tool_kind,
                    reason: reason.clone(),
                });
                let msg = format!("Tool `{}` BLOCKED: {reason}", call_req.name);
                tool_results_summary.push(msg.clone());
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: msg,
                    is_error: true,
                });
                continue;
            }

            // 2. Check Approval Policy (including command allowlist & sandbox availability)
            // and invoke interactive approver if required.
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
                engine.authorize_command(program, &args, false)
            } else {
                engine.authorize_tool(tool_kind, false)
            };
            let approved = match auth_check {
                Ok(()) => true,
                Err(_) => {
                    push_event(AgentEvent::ToolCallRequested {
                        call: call_record.clone(),
                    });
                    if let Some(cb) = approver {
                        cb(call_record.clone()).await
                    } else {
                        false
                    }
                }
            };

            if !approved {
                let reason = format!("Tool '{}' was not approved by user.", call_req.name);
                blocked_tools.push(tool_kind);
                push_event(AgentEvent::ToolCallBlocked {
                    call_id: call_record.id.clone(),
                    tool: tool_kind,
                    reason: reason.clone(),
                });
                let msg = format!("Tool `{}` REJECTED: {reason}", call_req.name);
                tool_results_summary.push(msg.clone());
                tool_result_blocks.push(ChatContentBlock::ToolResult {
                    tool_use_id: call_req.id.clone(),
                    tool_name: Some(call_req.name.clone()),
                    content: msg,
                    is_error: true,
                });
                continue;
            }

            call_record.approved = true;

            // Execute the requested real tool!
            let tool_output = match call_req.name.as_str() {
                "read_file" => {
                    let path = call_req
                        .arguments
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if engine.is_path_ignored(path) {
                        excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                        Err("File excluded by .dcaiignore / .aiignore".to_string())
                    } else {
                        match engine.read_workspace_file_sanitized(path) {
                            Ok((content, redactions)) => {
                                redacted_secrets = redacted_secrets.saturating_add(redactions);
                                Ok(truncate_tool_output(&content))
                            }
                            Err(e) => Err(e.message),
                        }
                    }
                }
                "search_workspace" => {
                    let query = call_req
                        .arguments
                        .get("query")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let limit = call_req
                        .arguments
                        .get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(15) as usize;
                    match search_workspace_with_index(
                        engine.workspace_root(),
                        engine.ignore_rules(),
                        index_db_path,
                        query,
                        limit.clamp(1, 50),
                    ) {
                        Ok((hits_text, ignored_cnt, redactions)) => {
                            excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                            redacted_secrets = redacted_secrets.saturating_add(redactions);
                            Ok(truncate_tool_output(&hits_text))
                        }
                        Err(e) => Err(e.message),
                    }
                }
                "list_files" => {
                    let subpath = call_req
                        .arguments
                        .get("path")
                        .or_else(|| call_req.arguments.get("subpath"))
                        .and_then(Value::as_str)
                        .unwrap_or(".");
                    let limit = call_req
                        .arguments
                        .get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(100) as usize;
                    match list_workspace_files_sanitized(
                        engine,
                        subpath,
                        limit.clamp(1, MAX_LIST_FILES),
                    ) {
                        Ok((listing, ignored_cnt)) => {
                            excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                            Ok(listing)
                        }
                        Err(e) => Err(e.message),
                    }
                }
                "propose_edit" => {
                    plan[0].status = AgentStepStatus::Completed;
                    plan[1].status = AgentStepStatus::InProgress;
                    let file_path = call_req
                        .arguments
                        .get("file_path")
                        .or_else(|| call_req.arguments.get("filePath"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let proposed = call_req
                        .arguments
                        .get("proposed_content")
                        .or_else(|| call_req.arguments.get("proposedContent"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if file_path.trim().is_empty() {
                        Err("propose_edit requires a non-empty file_path".to_string())
                    } else if engine.is_path_ignored(file_path) {
                        excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                        Err("Refusing to edit file excluded by .dcaiignore / .aiignore".to_string())
                    } else {
                        match engine.resolve_confined_path(file_path) {
                            Ok(abs) => {
                                let original = if abs.is_file() {
                                    fs::read_to_string(&abs).unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                let patch = AiFilePatch::from_contents(
                                    file_path.to_string(),
                                    original,
                                    proposed.to_string(),
                                );
                                let msg = format!(
                                    "Staged patch for {} (+{} / -{}, {} hunk(s))",
                                    patch.file_path,
                                    patch.added_lines,
                                    patch.removed_lines,
                                    patch.hunks.len()
                                );
                                patches.push(patch);
                                plan[1].status = AgentStepStatus::Completed;
                                Ok(msg)
                            }
                            Err(e) => Err(e.message),
                        }
                    }
                }
                "run_command" => {
                    plan[2].status = AgentStepStatus::InProgress;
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
                    let timeout_secs = call_req
                        .arguments
                        .get("timeout_secs")
                        .and_then(Value::as_u64)
                        .unwrap_or(DEFAULT_COMMAND_TIMEOUT_SECS)
                        .clamp(1, MAX_COMMAND_TIMEOUT_SECS);
                    match execute_sandboxed_agent_command(
                        engine,
                        program,
                        &args,
                        Duration::from_secs(timeout_secs),
                    )
                    .await
                    {
                        Ok(out) => {
                            plan[2].status = AgentStepStatus::Completed;
                            Ok(truncate_tool_output(&out))
                        }
                        Err(err_msg) => {
                            plan[2].status = AgentStepStatus::Failed;
                            Err(err_msg)
                        }
                    }
                }
                other => {
                    if let (Some(mgr), Some((_, server_id, tool_name))) = (
                        mcp_manager,
                        mcp_tool_map.iter().find(|(exposed, _, _)| exposed == other),
                    ) {
                        match mgr
                            .call_tool(server_id, tool_name, call_req.arguments.clone())
                            .await
                        {
                            Ok(res) => Ok(truncate_tool_output(&res.content_text)),
                            Err(e) => Err(e.message),
                        }
                    } else {
                        Err(format!("Unknown agent tool: {other}"))
                    }
                }
            };

            match tool_output {
                Ok(out) => {
                    let preview: String = out.chars().take(240).collect();
                    call_record.output_preview = Some(preview);
                    push_event(AgentEvent::ToolCallCompleted { call: call_record });
                    estimated_used_tokens =
                        estimated_used_tokens.saturating_add(estimate_tokens(&out));
                    tool_results_summary.push(format!("Tool `{}` result:\n{out}", call_req.name));
                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                        tool_use_id: call_req.id.clone(),
                        tool_name: Some(call_req.name.clone()),
                        content: out,
                        is_error: false,
                    });
                }
                Err(err_msg) => {
                    call_record.blocked_reason = Some(err_msg.clone());
                    push_event(AgentEvent::ToolCallBlocked {
                        call_id: call_record.id,
                        tool: tool_kind,
                        reason: err_msg.clone(),
                    });
                    tool_results_summary.push(format!("Tool `{}` error: {err_msg}", call_req.name));
                    tool_result_blocks.push(ChatContentBlock::ToolResult {
                        tool_use_id: call_req.id.clone(),
                        tool_name: Some(call_req.name.clone()),
                        content: err_msg,
                        is_error: true,
                    });
                }
            }
        }

        messages.push(ChatMessage {
            id: format!("agent-tool-results-{turn}"),
            role: ChatRole::User,
            content: format!(
                "Tool execution results (turn {}):\n\n{}",
                turn + 1,
                tool_results_summary.join("\n\n---\n\n")
            ),
            timestamp: String::new(),
            blocks: tool_result_blocks,
        });
    }

    // Finalize plan states.
    if plan[0].status == AgentStepStatus::InProgress {
        plan[0].status = AgentStepStatus::Completed;
    }
    if plan[1].status == AgentStepStatus::Pending {
        plan[1].status = if patches.is_empty() {
            AgentStepStatus::Skipped
        } else {
            AgentStepStatus::Completed
        };
    }
    if plan[2].status == AgentStepStatus::Pending {
        plan[2].status = AgentStepStatus::Completed;
    }
    push_event(AgentEvent::PlanUpdated {
        steps: plan.clone(),
    });

    let change_set = if patches.is_empty() {
        None
    } else {
        let cs = AiChangeSet::new(
            clean_goal.clone(),
            format!(
                "Proposed {} file edit(s) across {turn_counter} turn(s)",
                patches.len()
            ),
            patches,
        );
        push_event(AgentEvent::ChangeSetProposed {
            change_set: cs.clone(),
        });
        Some(cs)
    };

    if final_summary.trim().is_empty() {
        final_summary = format!(
            "Completed agent run for \"{}\" ({} file patch(es) staged).",
            clean_goal,
            change_set.as_ref().map_or(0, |cs| cs.files.len())
        );
    }
    push_event(AgentEvent::Completed {
        summary: final_summary.clone(),
    });

    Ok(LiveAgentSessionResult {
        plan,
        events,
        change_set,
        budget: TokenBudgetSummary {
            used_tokens: estimated_used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        },
        usage: finalize_usage_detailed(
            total_input,
            total_output,
            total_cache_create,
            total_cache_read,
            total_thinking,
            total_tokens_sum,
            (has_cost && all_costs_known).then_some(total_cost),
        ),
        blocked_tools,
        cancelled: false,
        assistant_summary: final_summary,
    })
}

/// Executes a streaming AI Chat turn with configurable system prompt, automatic workspace
/// project rules (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`), catalog-driven output token limit,
/// optional extended/adaptive thinking, and bounded read-only workspace tools
/// (`read_file`, `search_workspace`, `list_symbols`).
///
/// Routes via [`ResolvedAiRoute`] so CLI providers use `stream_claude_cli_chat` and HTTP
/// providers use `AiHttpTransport`.
#[allow(clippy::too_many_arguments)]
pub async fn run_streaming_chat_with_read_tools<F>(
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
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    mut on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let route = ResolvedAiRoute::for_workflow(provider_config, AiWorkflow::Chat)?;

    // Merge workspace project rules (AGENTS.md / CLAUDE.md / GEMINI.md) when not already attached.
    let has_rules = context
        .items
        .iter()
        .any(|item| item.kind == ContextItemKind::ProjectRules);
    if !has_rules
        && let Some(ws) = workspace_root
        && ws.is_dir()
        && let Ok(rules_bundle) = collect_project_rule_files(ws)
    {
        for rule_item in rules_bundle.items {
            context.add_item(rule_item);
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
                        &call.name,
                        &call.arguments,
                        &mut excluded_by_ignore,
                        &mut redacted_secrets,
                    );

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
    if let Some(rules) = ignore_rules
        && rules.is_ignored(file_path)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / .aiignore",
            file_path,
        ));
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
             Return ONLY the updated code block without extra prose."
        )),
        messages: vec![ChatMessage::text(
            "inline-1",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: ContextBundle::default(),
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
        None,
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

    // Defense-in-depth: detect raw secrets locally BEFORE redacting & sending to LLM.
    let mut guaranteed_secret_findings = detect_secret_findings(diff_or_code, file_path);

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(
            "You are a senior code reviewer. Inspect the provided diff/code for bugs, security \
             vulnerabilities, performance issues, maintainability problems, and missing tests. \
             Respond ONLY with a valid JSON array of objects with keys: \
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
        context: ContextBundle::default(),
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
        None,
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

fn execute_chat_read_tool(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    name: &str,
    args: &Value,
    excluded_by_ignore: &mut usize,
    redacted_secrets: &mut usize,
) -> Result<String, String> {
    match name {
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
            "Tool '{other}' is not allowed in read-only AI Chat mode (only read_file, search_workspace, list_symbols are permitted)."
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

fn builtin_agent_tool_specs() -> Vec<LlmToolSpec> {
    vec![
        LlmToolSpec {
            name: "read_file".to_string(),
            description: "Reads a workspace-relative file (respects .dcaiignore/.aiignore and redacts secrets).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Workspace-relative file path" } },
                "required": ["path"]
            }),
        },
        LlmToolSpec {
            name: "search_workspace".to_string(),
            description: "Searches workspace files and symbols via dc-index FTS5 & symbol index.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "list_files".to_string(),
            description: "Lists non-ignored files inside a workspace-relative directory.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
        },
        LlmToolSpec {
            name: "propose_edit".to_string(),
            description: "Stages a file edit in the IDE Diff Review queue with unified diff hunks.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "proposed_content": { "type": "string" },
                    "summary": { "type": "string" }
                },
                "required": ["file_path", "proposed_content"]
            }),
        },
        LlmToolSpec {
            name: "run_command".to_string(),
            description: "Executes a verification command inside the workspace (requires Workspace Trust + user approval).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "args": { "type": "array", "items": { "type": "string" } },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 120 }
                },
                "required": ["command"]
            }),
        },
    ]
}

fn map_tool_name_to_kind(name: &str) -> AgentToolKind {
    match name {
        "read_file" => AgentToolKind::ReadFile,
        "search_workspace" => AgentToolKind::SearchWorkspace,
        "list_files" => AgentToolKind::ListSymbols,
        "propose_edit" => AgentToolKind::ProposeEdit,
        "run_command" => AgentToolKind::RunShellCommand,
        _ if name.starts_with("mcp__") => AgentToolKind::McpTool,
        _ => AgentToolKind::RunShellCommand,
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

fn list_workspace_files_sanitized(
    engine: &AgentSessionEngine,
    subpath: &str,
    limit: usize,
) -> DcResult<(String, usize)> {
    let base = if subpath.trim().is_empty() || subpath.trim() == "." {
        engine.workspace_root().to_path_buf()
    } else {
        engine.resolve_confined_path(subpath)?
    };
    if !base.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Target directory does not exist",
            &base,
        ));
    }

    let mut out = Vec::new();
    let mut ignored = 0usize;
    let mut stack = vec![base];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if out.len() >= limit {
                break;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Ok(rel) = child.strip_prefix(engine.workspace_root()) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if engine.is_path_ignored(&rel_str) {
                ignored = ignored.saturating_add(1);
                continue;
            }
            if meta.is_dir() {
                stack.push(child);
            } else if meta.is_file() {
                out.push(rel_str);
            }
        }
    }
    Ok((out.join("\n"), ignored))
}

async fn execute_sandboxed_agent_command(
    engine: &AgentSessionEngine,
    program: &str,
    args: &[String],
    timeout: Duration,
) -> Result<String, String> {
    if program.is_empty() || program.contains('\0') {
        return Err("Command program must not be empty".to_string());
    }
    let workspace_root = engine.workspace_root();
    let sandbox_status = engine.sandbox_status();

    // When a sandbox or OS containment backend exists (macOS Seatbelt, Linux bwrap/Landlock,
    // or Windows Job Object + Restricted Token), ALWAYS execute through it and NEVER fall back
    // silently to an unsandboxed raw Command::new if sandbox execution fails.
    if sandbox_status.backend != SandboxBackendKind::Unavailable {
        let policy = SandboxPolicy::new(workspace_root, timeout);
        let result = execute_in_sandbox(&policy, program, args).await?;
        let combined = if result.stderr.trim().is_empty() {
            format!("exit_code={}\n{}", result.exit_code, result.stdout)
        } else {
            format!(
                "exit_code={}\nstdout:\n{}\nstderr:\n{}",
                result.exit_code, result.stdout, result.stderr
            )
        };
        let (clean, _) = redact_agent_secrets(&combined);
        return Ok(clean);
    }

    // Reached ONLY when no OS sandbox primitive exists on the host AND the user explicitly
    // confirmed execution under the automatically downgraded 'ask' policy.
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(workspace_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| format!("Command '{program}' timed out after {}s", timeout.as_secs()))?
        .map_err(|err| format!("Failed to spawn '{program}': {err}"))?;

    let exit_code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let warning = "[WARNING: OS sandbox unavailable on this host; executed after explicit user approval under downgraded 'ask' policy]";
    let combined = if stderr.trim().is_empty() {
        format!("{warning}\nexit_code={exit_code}\n{stdout}")
    } else {
        format!("{warning}\nexit_code={exit_code}\nstdout:\n{stdout}\nstderr:\n{stderr}")
    };
    let (clean, _) = redact_agent_secrets(&combined);
    Ok(clean)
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
