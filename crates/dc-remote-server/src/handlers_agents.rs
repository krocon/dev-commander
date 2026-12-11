//! Remote RPC handlers for built-in AI Agent tool execution (`agent_tool.execute`) and
//! remote ACP v1 agent sessions (`acp.*`).
//!
//! Security invariants:
//! - LLM API keys NEVER touch `dc-server`; LLM HTTP calls stay on the local client.
//! - Every file/search/command tool enforces confinement, `.dcaiignore`, secret redaction,
//!   OS sandbox, and Workspace Trust.
//! - ACP agent processes run directly on the target host and tunnel events over the single
//!   multiplexed remote channel.

use crate::handlers_fs_editor::required_str;
use crate::state::RemoteServerState;
use dc_acp::{
    AcpAgentDescriptor, AcpDefaultMcpSettings, AcpEvent, AcpHost, AcpPermissionDecision,
    AcpPermissionRequestDto, AcpPromptAttachment, AcpSessionLaunchConfig, HostFuture,
    discover_agents,
};
use dc_ai::agent_tools::{
    execute_codebase_search, execute_get_command_output, execute_glob_in_workspace,
    execute_grep_in_workspace, execute_list_files_in_workspace, execute_read_file_in_workspace,
    execute_sandboxed_command_v2, execute_search_workspace, execute_stop_command,
    format_unified_diff_preview, prepare_edit_file, prepare_write_file,
};
use dc_ai::{
    AgentApprovalPolicy, AgentSessionEngine, AiFilePatch, AiIgnoreRules, redact_agent_secrets,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{Document, EditorSession};
use dc_git::GitRepo;
use dc_lsp::{
    LocationQueryKind, LspDocumentChangeStep, LspPosition, apply_editor_text_edits,
    effective_ordered_steps, file_uri_to_path, path_to_file_uri,
};
use dc_shell::PtyManager;
use dc_test::{StructuredTestRunRequest, execute_structured_test_run};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::broadcast;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote agent worker task failed: {err}"),
    )
}

/// Real [`AcpHost`] backed by `dc-server`'s remote editors, LSP, PTY, and trust state.
struct RemoteServerAcpHost {
    state: Arc<RemoteServerState>,
}

impl AcpHost for RemoteServerAcpHost {
    fn is_workspace_trusted(&self, _workspace_root: &Path) -> bool {
        self.state.is_trusted()
    }

    fn read_open_buffer(&self, canonical_path: &Path) -> Option<String> {
        for (_, handle) in self.state.editors.snapshot_handles() {
            if let Ok(session) = handle.lock()
                && session
                    .document()
                    .path()
                    .is_some_and(|p| p == canonical_path)
            {
                return Some(session.document().text());
            }
        }
        None
    }

    fn on_file_written(&self, canonical_path: &Path, new_content: &str) {
        self.state.editors.for_each_session(|_, session| {
            if session
                .document()
                .path()
                .is_some_and(|p| p == canonical_path)
            {
                let lang = session.language();
                let doc = Document::from_text(new_content).with_path(canonical_path.to_path_buf());
                let mut fresh = EditorSession::from_document(doc);
                fresh.set_language(lang);
                *session = fresh;
                self.state.sync_session_open_to_lsp(session);
            }
        });
    }

    fn pty_manager(&self) -> Arc<PtyManager> {
        Arc::clone(&self.state.pty)
    }

    fn request_permission<'a>(
        &'a self,
        _request: AcpPermissionRequestDto,
    ) -> HostFuture<'a, AcpPermissionDecision> {
        Box::pin(std::future::pending())
    }
}

pub async fn dispatch_agents(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "agent_tool.execute" => Ok(Some(handle_agent_tool_execute(state, params).await?)),
        "acp.list_agents" => Ok(Some(handle_acp_list_agents(state).await?)),
        "acp.start_session" => Ok(Some(handle_acp_start_session(state, params).await?)),
        "acp.send_prompt" => Ok(Some(handle_acp_send_prompt(state, params).await?)),
        "acp.cancel_prompt" => Ok(Some(handle_acp_cancel_prompt(state, params).await?)),
        "acp.respond_permission" => Ok(Some(handle_acp_respond_permission(state, params).await?)),
        "acp.set_mode" => Ok(Some(handle_acp_set_mode(state, params).await?)),
        "acp.set_config_option" => Ok(Some(handle_acp_set_config_option(state, params).await?)),
        "acp.stop_session" => Ok(Some(handle_acp_stop_session(state, params).await?)),
        "acp.restart_session" => Ok(Some(handle_acp_restart_session(state, params).await?)),
        "acp.list_sessions" => Ok(Some(handle_acp_list_sessions(state).await?)),
        _ => Ok(None),
    }
}

fn extract_tool_path_arg(arguments: &Value) -> String {
    arguments
        .get("file_path")
        .or_else(|| arguments.get("filePath"))
        .or_else(|| arguments.get("path"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Resolves `raw_path` strictly inside the workspace (blocking `..` and external symlinks)
/// AND validates both the raw input and the post-symlink canonical workspace-relative path
/// against `.dcaiignore` / `.aiignore`.
fn resolve_confined_not_ignored(
    state: &RemoteServerState,
    ws: &Path,
    ignore_rules: &AiIgnoreRules,
    raw_path: &str,
) -> Result<(std::path::PathBuf, String), String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("Tool requires a non-empty file path".to_string());
    }
    let raw_rel = trimmed
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string();
    if ignore_rules.is_ignored(&raw_rel) {
        return Err("Refusing to access file excluded by .dcaiignore / .aiignore".to_string());
    }
    let abs = state.resolve_confined(trimmed).map_err(|e| e.message)?;
    let root_canon = dc_core::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
    let rel_canon = abs
        .strip_prefix(&root_canon)
        .or_else(|_| abs.strip_prefix(ws))
        .map_err(|_| "Refusing to access path outside workspace root".to_string())?
        .to_string_lossy()
        .replace('\\', "/");
    if ignore_rules.is_ignored(&rel_canon) {
        return Err("Refusing to access file excluded by .dcaiignore / .aiignore".to_string());
    }
    Ok((abs, rel_canon))
}

fn rewrite_tool_path_args(mut arguments: Value, canonical_rel: &str) -> Value {
    if let Some(obj) = arguments.as_object_mut() {
        if obj.contains_key("file_path") {
            obj.insert(
                "file_path".to_string(),
                Value::String(canonical_rel.to_string()),
            );
        }
        if obj.contains_key("filePath") {
            obj.insert(
                "filePath".to_string(),
                Value::String(canonical_rel.to_string()),
            );
        }
        if obj.contains_key("path")
            || (!obj.contains_key("file_path") && !obj.contains_key("filePath"))
        {
            obj.insert("path".to_string(), Value::String(canonical_rel.to_string()));
        }
    }
    arguments
}

fn is_uri_ignored_with_canon(
    ws: &Path,
    root_canon: &Path,
    uri: &str,
    ignore_rules: &AiIgnoreRules,
) -> bool {
    let Some(target) = file_uri_to_path(uri) else {
        return false;
    };
    let target_canon = dc_core::canonicalize(&target).unwrap_or(target);
    let rel = target_canon
        .strip_prefix(root_canon)
        .or_else(|_| target_canon.strip_prefix(ws))
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    !rel.is_empty() && ignore_rules.is_ignored(&rel)
}

/// Executes a single built-in Agent-Loop v2 tool on the remote workspace.
///
/// No LLM credentials or HTTP calls ever occur here: only workspace inspection, staged
/// patch preparation, sandboxed shell execution, Git, LSP, and test execution.
async fn handle_agent_tool_execute(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let tool_name = required_str(&params, "toolName")?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let staged_patches: BTreeMap<String, AiFilePatch> = params
        .get("stagedPatches")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let ws = state.workspace_root();
    let ws_for_rules = ws.clone();
    let ignore_rules =
        tokio::task::spawn_blocking(move || AiIgnoreRules::load_from_workspace(&ws_for_rules))
            .await
            .map_err(join_err)??;

    match tool_name.as_str() {
        "read_file" => {
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                let raw_path = extract_tool_path_arg(&arguments);
                let (_, rel_canon) =
                    resolve_confined_not_ignored(&st, &ws, &ignore_rules, &raw_path)?;
                let clean_args = rewrite_tool_path_args(arguments, &rel_canon);
                execute_read_file_in_workspace(&ws, &ignore_rules, &staged_patches, &clean_args)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|(out, ignored, red, touched)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": red,
                    "touchedPath": touched,
                })
            }))
        }
        "grep" => {
            let res = tokio::task::spawn_blocking(move || {
                execute_grep_in_workspace(&ws, &ignore_rules, &arguments)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|(out, ignored, red)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": red,
                })
            }))
        }
        "glob" => {
            let res = tokio::task::spawn_blocking(move || {
                execute_glob_in_workspace(&ws, &ignore_rules, &arguments)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|(out, ignored)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": 0,
                })
            }))
        }
        "list_files" | "list_symbols" => {
            let res = tokio::task::spawn_blocking(move || {
                execute_list_files_in_workspace(&ws, &ignore_rules, &arguments)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|(out, ignored)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": 0,
                })
            }))
        }
        "search_workspace" => {
            let res = tokio::task::spawn_blocking(move || {
                execute_search_workspace(&ws, &ignore_rules, None, &arguments)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|(out, ignored, red)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": red,
                })
            }))
        }
        "codebase_search" => {
            let res =
                execute_codebase_search(&ws, &ignore_rules, None, None, None, &arguments).await;
            format_tool_result(res.map(|(out, ignored, red)| {
                json!({
                    "output": out,
                    "ignoredCount": ignored,
                    "redactions": red,
                })
            }))
        }
        "edit_file" => {
            state.require_trusted("agent_tool.edit_file")?;
            let cfg_dir = state.config_dir.clone();
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                let raw_path = extract_tool_path_arg(&arguments);
                let (_, rel_canon) =
                    resolve_confined_not_ignored(&st, &ws, &ignore_rules, &raw_path)?;
                let clean_args = rewrite_tool_path_args(arguments, &rel_canon);
                let engine =
                    AgentSessionEngine::new(ws, cfg_dir, true, AgentApprovalPolicy::default())
                        .map_err(|e| e.message)?;
                prepare_edit_file(&engine, &staged_patches, &clean_args)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|prep| {
                let (clean_diff, redactions) = redact_agent_secrets(&prep.diff_preview);
                json!({
                    "output": prep.summary_msg,
                    "patch": prep.patch,
                    "diffPreview": clean_diff,
                    "redactions": redactions,
                    "ignoredCount": 0,
                })
            }))
        }
        "write_file" => {
            state.require_trusted("agent_tool.write_file")?;
            let cfg_dir = state.config_dir.clone();
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || {
                let raw_path = extract_tool_path_arg(&arguments);
                let (_, rel_canon) =
                    resolve_confined_not_ignored(&st, &ws, &ignore_rules, &raw_path)?;
                let clean_args = rewrite_tool_path_args(arguments, &rel_canon);
                let engine =
                    AgentSessionEngine::new(ws, cfg_dir, true, AgentApprovalPolicy::default())
                        .map_err(|e| e.message)?;
                prepare_write_file(&engine, &staged_patches, &clean_args)
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res.map(|prep| {
                let (clean_diff, redactions) = redact_agent_secrets(&prep.diff_preview);
                json!({
                    "output": prep.summary_msg,
                    "patch": prep.patch,
                    "diffPreview": clean_diff,
                    "redactions": redactions,
                    "ignoredCount": 0,
                })
            }))
        }
        "run_command" => {
            state.require_trusted("agent_tool.run_command")?;
            let cfg_dir = state.config_dir.clone();
            let engine = tokio::task::spawn_blocking(move || {
                AgentSessionEngine::new(ws, cfg_dir, true, AgentApprovalPolicy::default())
            })
            .await
            .map_err(join_err)??;
            let res = execute_sandboxed_command_v2(&engine, &state.bg_jobs, &arguments).await;
            format_tool_result(res.map(|out| {
                let (clean, red) = redact_agent_secrets(&out);
                json!({
                    "output": clean,
                    "redactions": red,
                    "ignoredCount": 0,
                })
            }))
        }
        "get_command_output" => {
            state.require_trusted("agent_tool.get_command_output")?;
            let res = execute_get_command_output(&state.bg_jobs, &arguments).await;
            format_tool_result(res.map(|out| {
                let (clean, red) = redact_agent_secrets(&out);
                json!({
                    "output": clean,
                    "redactions": red,
                    "ignoredCount": 0,
                })
            }))
        }
        "stop_command" => {
            state.require_trusted("agent_tool.stop_command")?;
            let res = execute_stop_command(&state.bg_jobs, &arguments).await;
            format_tool_result(res.map(|out| {
                json!({
                    "output": out,
                    "redactions": 0,
                    "ignoredCount": 0,
                })
            }))
        }
        "git_status" => {
            state.require_trusted("agent_tool.git_status")?;
            let status = tokio::task::spawn_blocking(move || GitRepo::new(ws).status())
                .await
                .map_err(join_err)??;
            let text = serde_json::to_string_pretty(&status).unwrap_or_default();
            let (redacted, red_count) = redact_agent_secrets(&text);
            Ok(json!({
                "ok": true,
                "output": redacted,
                "redactions": red_count,
                "ignoredCount": 0,
            }))
        }
        "git_diff" => {
            state.require_trusted("agent_tool.git_diff")?;
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .map(String::from);
            let staged = arguments
                .get("staged")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let st = Arc::clone(state);
            let diff_res = tokio::task::spawn_blocking(move || -> Result<String, String> {
                let repo = GitRepo::new(&ws);
                match path {
                    Some(ref p) => {
                        let (_, rel_canon) =
                            resolve_confined_not_ignored(&st, &ws, &ignore_rules, p)?;
                        repo.diff_file_unified(&rel_canon, staged)
                            .map_err(|e| e.message)
                    }
                    None => repo.create_patch(None).map_err(|e| e.message),
                }
            })
            .await
            .map_err(join_err)?;
            format_tool_result(diff_res.map(|diff| {
                let (redacted, red_count) = redact_agent_secrets(&diff);
                json!({
                    "output": redacted,
                    "redactions": red_count,
                    "ignoredCount": 0,
                })
            }))
        }
        "get_diagnostics" => {
            let path = arguments.get("path").and_then(Value::as_str);
            let diags = match path {
                Some(p) => {
                    let st = Arc::clone(state);
                    let raw = p.to_string();
                    let ws_c = ws.clone();
                    let rules = ignore_rules.clone();
                    let resolved = tokio::task::spawn_blocking(move || {
                        resolve_confined_not_ignored(&st, &ws_c, &rules, &raw)
                    })
                    .await
                    .map_err(join_err)?;
                    let (abs, _) = match resolved {
                        Ok(pair) => pair,
                        Err(msg) => return Ok(json!({ "ok": false, "error": msg })),
                    };
                    state.lsp.diagnostics_for_uri(&path_to_file_uri(&abs))
                }
                None => {
                    let all_diags = state.lsp.all_diagnostics();
                    tokio::task::spawn_blocking(move || {
                        let root_canon = dc_core::canonicalize(&ws).unwrap_or_else(|_| ws.clone());
                        all_diags
                            .into_iter()
                            .filter(|d| {
                                !is_uri_ignored_with_canon(&ws, &root_canon, &d.uri, &ignore_rules)
                            })
                            .collect()
                    })
                    .await
                    .map_err(join_err)?
                }
            };
            let text = serde_json::to_string_pretty(&diags).unwrap_or_else(|_| "[]".to_string());
            let (redacted, red_count) = redact_agent_secrets(&text);
            Ok(
                json!({ "ok": true, "output": redacted, "redactions": red_count, "ignoredCount": 0 }),
            )
        }
        "go_to_definition" | "find_references" => {
            let rel_path = required_str(&arguments, "path")?;
            let st = Arc::clone(state);
            let ws_c = ws.clone();
            let rules = ignore_rules.clone();
            let resolved = tokio::task::spawn_blocking(move || {
                resolve_confined_not_ignored(&st, &ws_c, &rules, &rel_path)
            })
            .await
            .map_err(join_err)?;
            let (abs, _) = match resolved {
                Ok(pair) => pair,
                Err(msg) => return Ok(json!({ "ok": false, "error": msg })),
            };
            let uri = path_to_file_uri(&abs);
            let line = arguments
                .get("line")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            let col = arguments
                .get("column")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            let kind = if tool_name == "go_to_definition" {
                LocationQueryKind::Definition
            } else {
                LocationQueryKind::References {
                    include_declaration: true,
                }
            };
            let raw_locs = state
                .lsp
                .merged_locations(&uri, None, kind, LspPosition { line, column: col })
                .await?;
            let locs = tokio::task::spawn_blocking(move || {
                let root_canon = dc_core::canonicalize(&ws).unwrap_or_else(|_| ws.clone());
                raw_locs
                    .into_iter()
                    .filter(|loc| {
                        !is_uri_ignored_with_canon(&ws, &root_canon, &loc.uri, &ignore_rules)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .map_err(join_err)?;
            let text = serde_json::to_string_pretty(&locs).unwrap_or_else(|_| "[]".to_string());
            let (redacted, red_count) = redact_agent_secrets(&text);
            Ok(
                json!({ "ok": true, "output": redacted, "redactions": red_count, "ignoredCount": 0 }),
            )
        }
        "rename_symbol" => {
            state.require_trusted("agent_tool.rename_symbol")?;
            let rel_path = required_str(&arguments, "path")?;
            let new_name = arguments
                .get("new_name")
                .or_else(|| arguments.get("newName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        "Missing 'new_name' for rename_symbol",
                    )
                })?
                .to_string();
            let line = arguments
                .get("line")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            let col = arguments
                .get("column")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            let st = Arc::clone(state);
            let ws_c = ws.clone();
            let rules_c = ignore_rules.clone();
            let resolved = tokio::task::spawn_blocking(move || {
                resolve_confined_not_ignored(&st, &ws_c, &rules_c, &rel_path)
            })
            .await
            .map_err(join_err)?;
            let (abs, _) = match resolved {
                Ok(pair) => pair,
                Err(msg) => return Ok(json!({ "ok": false, "error": msg })),
            };
            let uri = path_to_file_uri(&abs);
            state.lsp.ensure_document_synced(&uri, None);
            let Some(ws_edit) = state
                .lsp
                .rename(&uri, None, LspPosition { line, column: col }, &new_name)
                .await?
            else {
                return Ok(
                    json!({ "ok": true, "edits": [], "output": "[]", "redactions": 0, "ignoredCount": 0 }),
                );
            };
            let st_for_read = Arc::clone(state);
            let edits = tokio::task::spawn_blocking(move || -> DcResult<Vec<Value>> {
                let root = st_for_read.workspace_root();
                let mut per_file: BTreeMap<String, (String, String)> = BTreeMap::new();
                for step in effective_ordered_steps(&ws_edit) {
                    if let LspDocumentChangeStep::TextEdits {
                        uri: edit_uri,
                        edits,
                    } = step
                    {
                        let Some(target) = file_uri_to_path(&edit_uri) else {
                            continue;
                        };
                        let Ok((confined, rel_key)) = resolve_confined_not_ignored(
                            &st_for_read,
                            &root,
                            &ignore_rules,
                            &target.to_string_lossy(),
                        ) else {
                            continue;
                        };
                        let (orig, cur) = if let Some((o, c)) = per_file.get(&rel_key) {
                            (o.clone(), c.clone())
                        } else {
                            let initial = st_for_read
                                .lsp
                                .ropes()
                                .get_open(&edit_uri)
                                .map(|r| r.to_string())
                                .or_else(|| std::fs::read_to_string(&confined).ok())
                                .unwrap_or_default();
                            (initial.clone(), initial)
                        };
                        let updated = apply_editor_text_edits(&cur, &edits);
                        per_file.insert(rel_key, (orig, updated));
                    }
                }
                Ok(per_file
                    .into_iter()
                    .filter(|(_, (orig, proposed))| orig != proposed)
                    .map(|(file_path, (original_content, proposed_content))| {
                        json!({
                            "filePath": file_path,
                            "originalContent": original_content,
                            "proposedContent": proposed_content,
                        })
                    })
                    .collect())
            })
            .await
            .map_err(join_err)??;
            let text = serde_json::to_string_pretty(&edits).unwrap_or_else(|_| "[]".to_string());
            let (redacted, red_count) = redact_agent_secrets(&text);
            Ok(
                json!({ "ok": true, "edits": edits, "output": redacted, "redactions": red_count, "ignoredCount": 0 }),
            )
        }
        "propose_edit" => {
            state.require_trusted("agent_tool.propose_edit")?;
            let file_path = extract_tool_path_arg(&arguments);
            let proposed = arguments
                .get("proposed_content")
                .or_else(|| arguments.get("proposedContent"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if file_path.is_empty() {
                return Ok(
                    json!({ "ok": false, "error": "propose_edit requires a non-empty file_path" }),
                );
            }
            let st = Arc::clone(state);
            let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
                let (abs, rel_canon) =
                    resolve_confined_not_ignored(&st, &ws, &ignore_rules, &file_path)?;
                let original = if abs.is_file() {
                    std::fs::read_to_string(&abs).unwrap_or_default()
                } else {
                    String::new()
                };
                let patch = AiFilePatch::from_contents(rel_canon, original, proposed);
                let raw_diff = format_unified_diff_preview(&patch);
                let (diff_preview, redactions) = redact_agent_secrets(&raw_diff);
                let msg = format!(
                    "Staged patch for {} (+{} / -{}, {} hunk(s))",
                    patch.file_path,
                    patch.added_lines,
                    patch.removed_lines,
                    patch.hunks.len()
                );
                Ok(json!({
                    "output": msg,
                    "patch": patch,
                    "diffPreview": diff_preview,
                    "redactions": redactions,
                    "ignoredCount": 0,
                }))
            })
            .await
            .map_err(join_err)?;
            format_tool_result(res)
        }
        "run_tests" => {
            state.require_trusted("agent_tool.run_tests")?;
            let mut req = StructuredTestRunRequest::new(ws.clone());
            req.file_path = arguments
                .get("file_path")
                .or_else(|| arguments.get("filePath"))
                .and_then(Value::as_str)
                .map(String::from);
            req.filter = arguments
                .get("filter")
                .and_then(Value::as_str)
                .map(String::from);
            req.workspace_trusted = state.is_trusted();
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let report = execute_structured_test_run(&req, cancel).await?;
            let text = serde_json::to_string_pretty(&report).unwrap_or_default();
            let (redacted, red_count) = redact_agent_secrets(&text);
            Ok(json!({
                "ok": true,
                "output": redacted,
                "redactions": red_count,
                "ignoredCount": 0,
            }))
        }
        other => Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported remote agent tool '{other}'"),
        )),
    }
}

fn format_tool_result(res: Result<Value, String>) -> DcResult<Value> {
    match res {
        Ok(mut val) => {
            if let Some(obj) = val.as_object_mut() {
                obj.insert("ok".to_string(), Value::Bool(true));
            }
            Ok(val)
        }
        Err(err_msg) => Ok(json!({
            "ok": false,
            "error": err_msg,
        })),
    }
}

// ---------------------------------------------------------------------------
// Remote ACP v1 Host Tunneling (`acp.*`)
// ---------------------------------------------------------------------------

async fn handle_acp_list_agents(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let cfg = state.config_dir.clone();
    let ws = state.workspace_root();
    let agents = tokio::task::spawn_blocking(move || discover_agents(&cfg, Some(&ws)))
        .await
        .map_err(join_err)??;
    serde_json::to_value(agents).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

fn spawn_acp_event_relay(
    state: &Arc<RemoteServerState>,
    session_id: String,
    mut rx: broadcast::Receiver<AcpEvent>,
) {
    let st = Arc::clone(state);
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(val) = serde_json::to_value(&ev) {
                        st.emit_event("acp", &session_id, val);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

async fn handle_acp_start_session(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("acp.start_session")?;
    let session_id = required_str(&params, "sessionId")?;
    let agent: AcpAgentDescriptor = if let Some(desc) = params.get("agent") {
        serde_json::from_value(desc.clone())
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?
    } else {
        let agent_id = required_str(&params, "agentId")?;
        let cfg = state.config_dir.clone();
        let ws = state.workspace_root();
        let discovered = tokio::task::spawn_blocking(move || discover_agents(&cfg, Some(&ws)))
            .await
            .map_err(join_err)??;
        discovered
            .into_iter()
            .find(|a| a.id == agent_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("ACP agent '{agent_id}' not found on remote host"),
                )
            })?
    };

    let extra_env: BTreeMap<String, String> = params
        .get("extraEnv")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let resume_id = params
        .get("resumeAcpSessionId")
        .and_then(Value::as_str)
        .map(String::from);

    let launch_cfg = AcpSessionLaunchConfig {
        session_id: session_id.clone(),
        agent,
        workspace_root: state.workspace_root(),
        resume_acp_session_id: resume_id,
        extra_env,
        mcp_servers: Vec::new(),
        ide_mcp_endpoint: None,
        mcp_policy: AcpDefaultMcpSettings::default(),
    };
    let host = Arc::new(RemoteServerAcpHost {
        state: Arc::clone(state),
    });
    let (info, rx) = state.acp_manager.start_session(launch_cfg, host).await?;
    spawn_acp_event_relay(state, session_id, rx);
    serde_json::to_value(info).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_acp_send_prompt(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("acp.send_prompt")?;
    let session_id = required_str(&params, "sessionId")?;
    let prompt = params
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let attachments: Vec<AcpPromptAttachment> = params
        .get("attachments")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let res = state
        .acp_manager
        .send_prompt(&session_id, &prompt, &attachments)
        .await?;
    serde_json::to_value(res).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_acp_cancel_prompt(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let session_id = required_str(&params, "sessionId")?;
    let ok = state.acp_manager.cancel_prompt(&session_id).await?;
    Ok(Value::Bool(ok))
}

async fn handle_acp_respond_permission(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let session_id = required_str(&params, "sessionId")?;
    let request_id = required_str(&params, "requestId")?;
    let decision: AcpPermissionDecision =
        serde_json::from_value(params.get("decision").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    // Niedrig-C: Always allow cancelling a pending permission prompt even after trust revocation.
    if !matches!(decision, AcpPermissionDecision::Cancelled) {
        state.require_trusted("acp.respond_permission")?;
    }
    let ok = state
        .acp_manager
        .respond_permission(&session_id, &request_id, decision)
        .await;
    Ok(Value::Bool(ok))
}

async fn handle_acp_set_mode(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("acp.set_mode")?;
    let session_id = required_str(&params, "sessionId")?;
    let mode_id = required_str(&params, "modeId")?;
    let info = state.acp_manager.set_mode(&session_id, mode_id).await?;
    serde_json::to_value(info).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_acp_set_config_option(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("acp.set_config_option")?;
    let session_id = required_str(&params, "sessionId")?;
    let config_id = required_str(&params, "configId")?;
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_boolean = params.get("isBoolean").and_then(Value::as_bool);
    let opts = state
        .acp_manager
        .set_config_option(&session_id, config_id, value, is_boolean)
        .await?;
    serde_json::to_value(opts).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_acp_stop_session(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let session_id = required_str(&params, "sessionId")?;
    let stopped = state.acp_manager.stop_session(&session_id).await;
    Ok(Value::Bool(stopped))
}

async fn handle_acp_restart_session(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("acp.restart_session")?;
    let session_id = required_str(&params, "sessionId")?;
    let host = Arc::new(RemoteServerAcpHost {
        state: Arc::clone(state),
    });
    let (info, rx) = state
        .acp_manager
        .restart_session_with_ide_mcp(&session_id, host, None, true)
        .await?;
    spawn_acp_event_relay(state, session_id, rx);
    serde_json::to_value(info).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_acp_list_sessions(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let sessions = state.acp_manager.list_sessions().await;
    serde_json::to_value(sessions).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
