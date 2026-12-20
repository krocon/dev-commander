use super::helpers::{
    filter_ignored_diff_sections, filter_ignored_git_status_lines,
    filter_ignored_path_prefixed_lines,
};
use super::{AgentLoopV2Context, AgentLoopV2Request, MAX_SUBAGENT_DEPTH, run_agent_loop_v2};
use crate::agent::{AgentSessionEngine, AiFilePatch, redact_agent_secrets};
use crate::agent_session::{AgentBudgetConfig, AgentMode, DEFAULT_COMPACTION_TRIGGER_RATIO};
use crate::agent_tools::{
    AgentToolHost, execute_codebase_search, execute_get_command_output, execute_glob_in_workspace,
    execute_grep_in_workspace, execute_list_files_in_workspace, execute_read_file_in_workspace,
    execute_search_workspace, map_tool_name_to_kind, normalize_rel_path, parse_line_col_args,
    truncate_tool_output,
};
use crate::models::{AiUsageMetrics, ApiProviderConfig, ContextBundle, LlmToolCallRequest};
use crate::sandbox::BackgroundJobManager;
use crate::transport::{AiHttpTransport, CancellationHandle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct ReadToolOutcome {
    pub(crate) result: Result<String, String>,
    pub(crate) ignored: usize,
    pub(crate) redactions: usize,
    pub(crate) touched_path: Option<String>,
    pub(crate) subagent_usage: Option<AiUsageMetrics>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_read_only_tool_call(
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
    if let Some(out) = crate::remote_tools::try_execute_remote_read_tool(
        tool_host,
        &call_req.name,
        &call_req.arguments,
        staged_patches,
    )
    .await
    {
        return out;
    }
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

pub(super) fn is_parallel_read_eligible(
    call: &LlmToolCallRequest,
    workspace_trusted: bool,
) -> bool {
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
