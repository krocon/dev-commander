//! Live IDE MCP Server host implementation (`IdeMcpHostImpl`) and thin async Tauri 2 IPC commands
//! for both the local Streamable HTTP IDE MCP Server and the upgraded MCP Client (`crates/dc-mcp`).

use crate::acp_commands::reload_open_buffers_for_path;
use crate::commands::{BackendState, app_config_dir};
use crate::editor_commands::{lsp_language_id_for, sync_session_mutations_to_lsp};
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_ai::AiIgnoreRules;
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, load_run_configurations,
    resolve_confined_path, scan_workspace_packages,
};
use dc_debug::{DebugEvaluateContext, DebugSessionManager};
use dc_editor_core::extract_structure_outline;
use dc_git::{CommitFilter, GitRepo};
use dc_index::WorkspaceIndexStore;
use dc_lsp::{
    LocationQueryKind, LspDocumentChangeStep, LspOrchestrator, LspPosition,
    apply_editor_text_edits, effective_ordered_steps, file_uri_to_path, path_to_file_uri,
};
use dc_mcp::{
    ExternalMcpImportCandidate, IdeMcpCallLogEntry, IdeMcpClientConfigSnippet, IdeMcpHost,
    IdeMcpHostFuture, IdeMcpServerConfig, IdeMcpServerEvent, IdeMcpServerStatus, McpClientEvent,
    McpClientSnippetKind, McpElicitationResponse, McpOAuthStartResult, McpPromptGetResult,
    McpPromptInfo, McpServerConfig, ProjectMcpServerEntry, approve_project_mcp_server,
    discover_project_mcp_servers, load_mcp_servers, save_mcp_servers, scan_external_mcp_imports,
};
use dc_test::{
    TestFramework, TestRunEvent, TestRunRequest, TestRunScope, TestStatus,
    discover_workspace_tests, run_tests_streaming,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

const MAX_BUFFER_TOOL_BYTES: usize = 256 * 1024;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    false
}

fn rel_display_path(workspace_root: &Path, target: &Path) -> String {
    let root_canon =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let target_canon = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    target_canon
        .strip_prefix(&root_canon)
        .unwrap_or(&target_canon)
        .to_string_lossy()
        .replace('\\', "/")
}

fn load_ai_ignore(workspace_root: &Path) -> AiIgnoreRules {
    AiIgnoreRules::load_from_workspace(workspace_root).unwrap_or_default()
}

fn ensure_not_ai_ignored(workspace_root: &Path, target: &Path) -> DcResult<()> {
    let rules = load_ai_ignore(workspace_root);
    let rel = rel_display_path(workspace_root, target);
    if rules.is_ignored(&rel) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Path '{rel}' is excluded by .dcaiignore / .aiignore"),
        ));
    }
    Ok(())
}

/// Real IDE subsystem host bridging `dc-mcp`'s local Streamable HTTP server directly to live
/// Super-Editor buffers, LSP, Indexer, Test Runner, Git, and DAP Debugger inside `BackendState`.
pub(crate) struct IdeMcpHostImpl {
    editors: Arc<dc_editor_core::EditorSessionStore>,
    editor_order: Arc<StdMutex<Vec<String>>>,
    editor_titles: Arc<StdMutex<HashMap<String, String>>>,
    lsp: Arc<LspOrchestrator>,
    debug_manager: Arc<DebugSessionManager>,
    active_workspace_root: Arc<StdMutex<Option<PathBuf>>>,
    secret_store: Arc<dc_ai::credentials::CachedSecretStore<dc_ai::credentials::OsKeyringStore>>,
}

impl IdeMcpHostImpl {
    pub(crate) fn from_state(state: &BackendState) -> Self {
        Self {
            editors: Arc::clone(&state.editors),
            editor_order: Arc::clone(&state.editor_order),
            editor_titles: Arc::clone(&state.editor_titles),
            lsp: Arc::clone(&state.lsp),
            debug_manager: Arc::clone(&state.debug_registry.manager),
            active_workspace_root: state.active_workspace_root_handle(),
            secret_store: Arc::clone(&state.ai_registry.secret_store),
        }
    }

    fn require_workspace(&self) -> DcResult<PathBuf> {
        self.active_workspace_root().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No active workspace is currently open in Dev Commander",
            )
        })
    }

    fn resolve_confined_allowed(&self, workspace_root: &Path, raw_path: &str) -> DcResult<PathBuf> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "path argument must not be empty",
            ));
        }
        let confined = resolve_confined_path(workspace_root, Path::new(trimmed))?;
        ensure_not_ai_ignored(workspace_root, &confined)?;
        Ok(confined)
    }

    fn sync_abs_path_to_lsp(&self, abs_path: &Path) -> (String, Option<&'static str>) {
        let uri = path_to_file_uri(abs_path);
        let mut detected_lang: Option<&'static str> = None;

        for (_, handle) in self.editors.snapshot_handles() {
            if let Ok(mut session) = handle.lock()
                && session
                    .document()
                    .path()
                    .is_some_and(|p| paths_match(p, abs_path))
            {
                let lang = lsp_language_id_for(session.language(), Some(abs_path));
                detected_lang = Some(lang);
                sync_session_mutations_to_lsp(&mut session, &self.lsp);
                if !session.large_file_profile().disable_lsp_sync
                    && self.lsp.ropes().get_open(&uri).is_none()
                {
                    let _ =
                        self.lsp
                            .sync_open_document(&uri, lang, session.document().rope().clone());
                }
                break;
            }
        }

        self.lsp.ensure_document_synced(&uri, detected_lang);
        (uri, detected_lang)
    }

    fn active_buffer_id(&self) -> Option<String> {
        if let Ok(order) = self.editor_order.lock()
            && let Some(last) = order.last()
        {
            return Some(last.clone());
        }
        self.editors
            .snapshot_handles()
            .into_iter()
            .next()
            .map(|(k, _)| k)
    }
}

impl IdeMcpHost for IdeMcpHostImpl {
    fn active_workspace_root(&self) -> Option<PathBuf> {
        self.active_workspace_root
            .lock()
            .ok()
            .and_then(|g| g.clone())
    }

    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool {
        is_workspace_trusted(workspace_root)
    }

    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: Value,
        event_tx: &'a broadcast::Sender<IdeMcpServerEvent>,
    ) -> IdeMcpHostFuture<'a, DcResult<Value>> {
        Box::pin(async move {
            match tool_name {
                "ide_get_open_files" => self.tool_get_open_files(),
                "ide_get_active_file" => self.tool_get_active_file(),
                "ide_get_selection" => self.tool_get_selection(),
                "ide_get_buffer_content" => self.tool_get_buffer_content(&arguments).await,
                "ide_open_file" => self.tool_open_file(&arguments, event_tx),
                "ide_show_diff" => self.tool_show_diff(&arguments, event_tx).await,
                "ide_get_diagnostics" => self.tool_get_diagnostics(&arguments).await,
                "ide_go_to_definition" => self.tool_go_to_definition(&arguments).await,
                "ide_find_references" => self.tool_find_references(&arguments).await,
                "ide_get_symbols" => self.tool_get_symbols(&arguments).await,
                "ide_get_hover" => self.tool_get_hover(&arguments).await,
                "ide_search_workspace" => self.tool_search_workspace(&arguments).await,
                "codebase_search" => self.tool_codebase_search(&arguments).await,
                "ide_list_run_configs" => self.tool_list_run_configs().await,
                "ide_git_status" => self.tool_git_status().await,
                "ide_git_diff" => self.tool_git_diff(&arguments).await,
                "ide_git_log" => self.tool_git_log(&arguments).await,
                "ide_git_blame" => self.tool_git_blame(&arguments).await,
                "ide_debug_get_state" => self.tool_debug_get_state(&arguments).await,
                "ide_rename_symbol" => self.tool_rename_symbol(&arguments).await,
                "ide_format_document" => self.tool_format_document(&arguments).await,
                "ide_run_tests" => self.tool_run_tests(&arguments).await,
                "ide_git_stage" => self.tool_git_stage(&arguments).await,
                "ide_git_commit" => self.tool_git_commit(&arguments).await,
                "ide_debug_evaluate" => self.tool_debug_evaluate(&arguments).await,
                other => Err(DcError::new(
                    DcErrorCode::NotFound,
                    format!("Unknown IDE MCP tool: {other}"),
                )),
            }
        })
    }
}

impl IdeMcpHostImpl {
    fn tool_get_open_files(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let rules = ws.as_deref().map(load_ai_ignore);
        let active_id = self.active_buffer_id();
        let order: Vec<String> = self
            .editor_order
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let titles: HashMap<String, String> = self
            .editor_titles
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let handles: HashMap<String, _> = self.editors.snapshot_handles().into_iter().collect();

        let mut ids = order;
        for k in handles.keys() {
            if !ids.contains(k) {
                ids.push(k.clone());
            }
        }

        let mut files = Vec::new();
        for id in ids {
            let Some(handle) = handles.get(&id) else {
                continue;
            };
            let Ok(session) = handle.lock() else {
                continue;
            };
            let abs_path = session.document().path().map(Path::to_path_buf);
            if let (Some(ws_root), Some(p), Some(r)) = (&ws, &abs_path, &rules) {
                let rel = rel_display_path(ws_root, p);
                if r.is_ignored(&rel) {
                    continue;
                }
            }
            let display_path = match (&ws, &abs_path) {
                (Some(ws_root), Some(p)) => Some(rel_display_path(ws_root, p)),
                (_, Some(p)) => Some(p.to_string_lossy().into_owned()),
                _ => None,
            };
            files.push(json!({
                "bufferId": id,
                "title": titles.get(&id).cloned().unwrap_or_else(|| id.clone()),
                "path": display_path,
                "language": format!("{:?}", session.language()),
                "dirty": session.is_dirty(),
                "lineCount": session.line_count(),
                "active": active_id.as_deref() == Some(id.as_str()),
            }));
        }

        Ok(json!({
            "workspaceRoot": ws.map(|p| p.to_string_lossy().into_owned()),
            "openFiles": files
        }))
    }

    fn tool_get_active_file(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let Some(active_id) = self.active_buffer_id() else {
            return Ok(json!({ "active": null }));
        };
        let title = self
            .editor_titles
            .lock()
            .ok()
            .and_then(|t| t.get(&active_id).cloned())
            .unwrap_or_else(|| active_id.clone());
        let Some(handle) = self.editors.get(&active_id) else {
            return Ok(json!({ "active": null }));
        };
        let session = handle
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let path_str = if let Some(p) = session.document().path() {
            if let Some(ref ws_root) = ws {
                ensure_not_ai_ignored(ws_root, p)?;
                Some(rel_display_path(ws_root, p))
            } else {
                Some(p.to_string_lossy().into_owned())
            }
        } else {
            None
        };
        let caret = session.primary_caret();
        Ok(json!({
            "bufferId": active_id,
            "title": title,
            "path": path_str,
            "language": format!("{:?}", session.language()),
            "dirty": session.is_dirty(),
            "lineCount": session.line_count(),
            "caret": { "line": caret.head.line + 1, "column": caret.head.column + 1 },
            "anchor": { "line": caret.anchor.line + 1, "column": caret.anchor.column + 1 },
            "hasSelection": caret.head != caret.anchor,
        }))
    }

    fn tool_get_selection(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let Some(active_id) = self.active_buffer_id() else {
            return Ok(json!({ "selection": "", "hasSelection": false }));
        };
        let Some(handle) = self.editors.get(&active_id) else {
            return Ok(json!({ "selection": "", "hasSelection": false }));
        };
        let session = handle
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let path_str = if let Some(p) = session.document().path() {
            if let Some(ref ws_root) = ws {
                ensure_not_ai_ignored(ws_root, p)?;
                Some(rel_display_path(ws_root, p))
            } else {
                Some(p.to_string_lossy().into_owned())
            }
        } else {
            None
        };
        let caret = session.primary_caret();
        let selected = session.get_selected_texts().join("\n");
        let (start, end) =
            if (caret.anchor.line, caret.anchor.column) <= (caret.head.line, caret.head.column) {
                (caret.anchor, caret.head)
            } else {
                (caret.head, caret.anchor)
            };
        Ok(json!({
            "bufferId": active_id,
            "path": path_str,
            "hasSelection": !selected.is_empty(),
            "startLine": start.line + 1,
            "startColumn": start.column + 1,
            "endLine": end.line + 1,
            "endColumn": end.column + 1,
            "text": selected,
        }))
    }

    async fn tool_get_buffer_content(&self, arguments: &Value) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let start_line = arguments
            .get("startLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);
        let end_line = arguments
            .get("endLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);

        let (display_path, dirty, from_open_buffer, full_text) = if let Some(p_str) = req_path {
            let ws_root = self.require_workspace()?;
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let open_hit = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    if s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                    {
                        Some((s.is_dirty(), s.text()))
                    } else {
                        None
                    }
                });
            if let Some((is_dirty, text)) = open_hit {
                (rel, is_dirty, true, text)
            } else {
                let disk_path = confined.clone();
                let disk_text = tokio::task::spawn_blocking(move || {
                    let meta = std::fs::metadata(&disk_path)
                        .map_err(|e| DcError::from_io(e, &disk_path))?;
                    if meta.len() > 8 * 1024 * 1024 {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "File exceeds 8 MiB MCP buffer read cap",
                        ));
                    }
                    std::fs::read_to_string(&disk_path).map_err(|e| DcError::from_io(e, &disk_path))
                })
                .await
                .map_err(join_err)??;
                (rel, false, false, disk_text)
            }
        } else {
            let active_id = self.active_buffer_id().ok_or_else(|| {
                DcError::new(DcErrorCode::NotFound, "No active editor buffer open")
            })?;
            let handle = self.editors.get(&active_id).ok_or_else(|| {
                DcError::new(DcErrorCode::NotFound, "Active editor buffer not found")
            })?;
            let session = handle
                .lock()
                .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
            let rel = if let Some(p) = session.document().path() {
                if let Some(ref ws_root) = ws {
                    ensure_not_ai_ignored(ws_root, p)?;
                    rel_display_path(ws_root, p)
                } else {
                    p.to_string_lossy().into_owned()
                }
            } else {
                active_id.clone()
            };
            (rel, session.is_dirty(), true, session.text())
        };

        let all_lines: Vec<&str> = full_text.lines().collect();
        let total_lines = all_lines.len();
        let s_idx = start_line.unwrap_or(1).saturating_sub(1).min(total_lines);
        let e_idx = end_line.unwrap_or(total_lines).min(total_lines);
        let mut sliced = if s_idx < e_idx {
            all_lines[s_idx..e_idx].join("\n")
        } else {
            String::new()
        };
        let mut truncated = false;
        if sliced.len() > MAX_BUFFER_TOOL_BYTES {
            let mut cut = MAX_BUFFER_TOOL_BYTES;
            while cut > 0 && !sliced.is_char_boundary(cut) {
                cut -= 1;
            }
            sliced.truncate(cut);
            truncated = true;
        }

        Ok(json!({
            "path": display_path,
            "dirty": dirty,
            "fromOpenBuffer": from_open_buffer,
            "totalLines": total_lines,
            "startLine": s_idx + 1,
            "endLine": e_idx,
            "truncated": truncated,
            "content": sliced,
        }))
    }

    fn tool_open_file(
        &self,
        arguments: &Value,
        event_tx: &broadcast::Sender<IdeMcpServerEvent>,
    ) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        if !confined.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Target file does not exist",
                &confined,
            ));
        }
        let line = arguments
            .get("line")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as u32);
        let column = arguments
            .get("column")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as u32);
        let abs_str = confined.to_string_lossy().into_owned();
        let rel = rel_display_path(&ws_root, &confined);
        let _ = self.sync_abs_path_to_lsp(&confined);
        let _ = event_tx.send(IdeMcpServerEvent::OpenFileRequested {
            path: abs_str.clone(),
            line,
            column,
        });
        Ok(json!({
            "opened": rel,
            "absolutePath": abs_str,
            "line": line,
            "column": column,
        }))
    }

    async fn tool_show_diff(
        &self,
        arguments: &Value,
        event_tx: &broadcast::Sender<IdeMcpServerEvent>,
    ) -> DcResult<Value> {
        let right_content = arguments
            .get("rightContent")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "Missing required 'rightContent'")
            })?
            .to_string();

        let explicit_left = arguments
            .get("leftContent")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (left_content, display_path) = if let Some(left) = explicit_left {
            (left, req_path.map(ToOwned::to_owned))
        } else if let Some(p_str) = req_path {
            let ws_root = self.require_workspace()?;
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let open_text = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                        .then(|| s.text())
                });
            let left = if let Some(t) = open_text {
                t
            } else {
                let p_owned = confined.clone();
                tokio::task::spawn_blocking(move || std::fs::read_to_string(&p_owned))
                    .await
                    .map_err(join_err)?
                    .unwrap_or_default()
            };
            (left, Some(rel))
        } else {
            (String::new(), None)
        };

        let title = arguments
            .get("title")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                display_path
                    .as_deref()
                    .map(|p| format!("MCP Diff Preview: {p}"))
                    .unwrap_or_else(|| "MCP Diff Preview".to_string())
            });
        let left_label = arguments
            .get("leftLabel")
            .and_then(Value::as_str)
            .unwrap_or("Current")
            .to_string();
        let right_label = arguments
            .get("rightLabel")
            .and_then(Value::as_str)
            .unwrap_or("Proposed")
            .to_string();

        let _ = event_tx.send(IdeMcpServerEvent::ShowDiffRequested {
            title: title.clone(),
            left_label,
            right_label,
            left_content,
            right_content,
            file_path: display_path.clone(),
        });

        Ok(json!({
            "diffOpened": true,
            "title": title,
            "path": display_path,
        }))
    }

    async fn tool_get_diagnostics(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let rules = load_ai_ignore(&ws_root);
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut diagnostics = if let Some(rel) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, rel)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let mut diags = self.lsp.diagnostics_for_uri(&uri);
            if diags.is_empty()
                && let Ok(pulled) = self.lsp.pull_document_diagnostics(&uri, lang).await
            {
                diags = pulled.diagnostics;
            }
            diags
        } else {
            let root_canon = std::fs::canonicalize(&ws_root).unwrap_or_else(|_| ws_root.clone());
            self.lsp
                .all_diagnostics()
                .into_iter()
                .filter(|d| {
                    file_uri_to_path(&d.uri).is_some_and(|p| {
                        let canon = std::fs::canonicalize(&p).unwrap_or(p);
                        if !canon.starts_with(&root_canon) {
                            return false;
                        }
                        let rel = rel_display_path(&ws_root, &canon);
                        !rules.is_ignored(&rel)
                    })
                })
                .collect()
        };

        diagnostics.sort_by(|a, b| {
            a.uri
                .cmp(&b.uri)
                .then_with(|| a.range.start.line.cmp(&b.range.start.line))
                .then_with(|| a.range.start.column.cmp(&b.range.start.column))
        });

        let items: Vec<Value> = diagnostics
            .iter()
            .take(200)
            .map(|d| {
                let path_str = file_uri_to_path(&d.uri)
                    .map(|p| rel_display_path(&ws_root, &p))
                    .unwrap_or_else(|| d.uri.clone());
                json!({
                    "path": path_str,
                    "line": d.range.start.line,
                    "column": d.range.start.column,
                    "endLine": d.range.end.line,
                    "endColumn": d.range.end.column,
                    "severity": format!("{:?}", d.severity),
                    "code": d.code,
                    "source": d.source,
                    "message": d.message,
                })
            })
            .collect();

        Ok(json!({
            "total": diagnostics.len(),
            "diagnostics": items,
        }))
    }

    async fn tool_go_to_definition(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let locs = self
            .lsp
            .merged_locations(
                &uri,
                lang,
                LocationQueryKind::Definition,
                LspPosition { line, column },
            )
            .await?;
        let rules = load_ai_ignore(&ws_root);
        let items: Vec<Value> = locs
            .into_iter()
            .filter_map(|loc| {
                let p = file_uri_to_path(&loc.uri)?;
                let rel = rel_display_path(&ws_root, &p);
                if rules.is_ignored(&rel) {
                    return None;
                }
                Some(json!({
                    "path": rel,
                    "line": loc.range.start.line,
                    "column": loc.range.start.column,
                }))
            })
            .collect();
        Ok(json!({ "definitions": items }))
    }

    async fn tool_find_references(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let include_declaration = arguments
            .get("includeDeclaration")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let locs = self
            .lsp
            .merged_locations(
                &uri,
                lang,
                LocationQueryKind::References {
                    include_declaration,
                },
                LspPosition { line, column },
            )
            .await?;
        let rules = load_ai_ignore(&ws_root);
        let items: Vec<Value> = locs
            .into_iter()
            .filter_map(|loc| {
                let p = file_uri_to_path(&loc.uri)?;
                let rel = rel_display_path(&ws_root, &p);
                if rules.is_ignored(&rel) {
                    return None;
                }
                Some(json!({
                    "path": rel,
                    "line": loc.range.start.line,
                    "column": loc.range.start.column,
                }))
            })
            .collect();
        Ok(json!({ "references": items }))
    }

    async fn tool_get_symbols(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(p_str) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            if let Ok(doc_syms) = self.lsp.document_symbols(&uri, lang).await
                && !doc_syms.is_empty()
            {
                return Ok(json!({
                    "path": rel_display_path(&ws_root, &confined),
                    "source": "lsp",
                    "symbols": doc_syms,
                }));
            }
            // Fallback to Tree-sitter outline directly on the live buffer/file
            let open_info = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                        .then(|| (s.text(), s.language()))
                });
            let (text, editor_lang) = if let Some(pair) = open_info {
                pair
            } else {
                let p_owned = confined.clone();
                let content =
                    tokio::task::spawn_blocking(move || std::fs::read_to_string(&p_owned))
                        .await
                        .map_err(join_err)?
                        .map_err(|e| DcError::from_io(e, &confined))?;
                let lang_id = dc_editor_core::LanguageId::from_path(&confined);
                (content, lang_id)
            };
            let outline = extract_structure_outline(&text, editor_lang);
            return Ok(json!({
                "path": rel_display_path(&ws_root, &confined),
                "source": "treesitter",
                "symbols": outline,
            }));
        }

        let q = query.unwrap_or("").to_string();
        let rules = load_ai_ignore(&ws_root);
        let lsp_syms: Vec<_> = self
            .lsp
            .merged_workspace_symbols(&q)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|sym| {
                let Some(path) = file_uri_to_path(&sym.location.uri) else {
                    return false;
                };
                if resolve_confined_path(&ws_root, &path).is_err() {
                    return false;
                }
                let rel = rel_display_path(&ws_root, &path);
                !rules.is_ignored(&rel)
            })
            .collect();
        if !lsp_syms.is_empty() {
            return Ok(json!({ "source": "lsp", "symbols": lsp_syms }));
        }

        let cfg_dir = app_config_dir();
        let ws_clone = ws_root.clone();
        let indexed = tokio::task::spawn_blocking(move || {
            let db_path =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_clone);
            let store = WorkspaceIndexStore::open(&db_path)?;
            store.search_symbols(&q, 50)
        })
        .await
        .map_err(join_err)??;
        let filtered: Vec<_> = indexed
            .into_iter()
            .filter(|s| !rules.is_ignored(&s.rel_path))
            .collect();
        Ok(json!({ "source": "index", "symbols": filtered }))
    }

    async fn tool_get_hover(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let hover = self
            .lsp
            .merged_hover(&uri, lang, LspPosition { line, column })
            .await?;
        Ok(json!({
            "path": rel_display_path(&ws_root, &confined),
            "line": line,
            "column": column,
            "hover": hover,
        }))
    }

    async fn tool_search_workspace(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'query'"))?
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(1, 100) as usize;

        let cfg_dir = app_config_dir();
        let ws_clone = ws_root.clone();
        let (fts_hits, sym_hits) = tokio::task::spawn_blocking(move || -> DcResult<_> {
            let db_path =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_clone);
            let mut store = WorkspaceIndexStore::open(&db_path)?;
            if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
                let _ = store.index_workspace(&ws_clone, None);
            }
            let fts = store.search_fulltext(&query, limit).unwrap_or_default();
            let syms = store.search_symbols(&query, limit).unwrap_or_default();
            Ok((fts, syms))
        })
        .await
        .map_err(join_err)??;

        let rules = load_ai_ignore(&ws_root);
        let fts_filtered: Vec<_> = fts_hits
            .into_iter()
            .filter(|h| !rules.is_ignored(&h.rel_path))
            .collect();
        let sym_filtered: Vec<_> = sym_hits
            .into_iter()
            .filter(|s| !rules.is_ignored(&s.rel_path))
            .collect();
        Ok(json!({
            "fulltextHits": fts_filtered,
            "symbolHits": sym_filtered,
        }))
    }

    async fn tool_codebase_search(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'query'"))?
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(10)
            .clamp(1, 30) as usize;
        let path_prefix = arguments
            .get("pathPrefix")
            .or_else(|| arguments.get("path_prefix"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let context_files: Vec<String> = arguments
            .get("contextFiles")
            .or_else(|| arguments.get("context_files"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();

        let cfg_dir = app_config_dir();
        let ws_init = ws_root.clone();
        let secret_store = Arc::clone(&self.secret_store);
        let (db_path, embed_cfg, embed_api_key, rules) =
            tokio::task::spawn_blocking(move || -> DcResult<_> {
                let db = crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_init);
                let mut store = WorkspaceIndexStore::open(&db)?;
                if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
                    let _ = store.index_workspace(&ws_init, None);
                }
                let trusted = crate::trust::is_workspace_trusted(&ws_init);
                let (embed_cfg, embed_api_key) =
                    crate::context_commands::load_effective_embedding_runtime_sync(
                        &cfg_dir,
                        trusted,
                        secret_store.as_ref(),
                    );
                let rules = load_ai_ignore(&ws_init);
                Ok((db, embed_cfg, embed_api_key, rules))
            })
            .await
            .map_err(join_err)??;

        let mut res = dc_index::hybrid_search_async(
            &db_path,
            &query,
            &embed_cfg,
            embed_api_key.as_deref(),
            dc_index::HybridSearchOptions {
                limit,
                context_files,
                path_prefix,
            },
            move |rel| rules.is_ignored(rel),
        )
        .await?;
        for hit in &mut res.hits {
            let (clean, _) = dc_ai::redact_agent_secrets(&hit.snippet);
            hit.snippet = clean;
        }
        serde_json::to_value(&res).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize codebase_search result: {err}"),
            )
        })
    }

    async fn tool_list_run_configs(&self) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let ws_clone = ws_root.clone();
        let (configs, packages) = tokio::task::spawn_blocking(move || -> DcResult<_> {
            let run_cfgs = load_run_configurations(&ws_clone).unwrap_or_default();
            let pkgs = scan_workspace_packages(&ws_clone).ok();
            Ok((run_cfgs, pkgs))
        })
        .await
        .map_err(join_err)??;
        Ok(json!({
            "runConfigurations": configs,
            "workspacePackages": packages,
        }))
    }

    async fn tool_git_status(&self) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let ws_clone = ws_root.clone();
        let mut status = tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).status())
            .await
            .map_err(join_err)??;
        let rules = load_ai_ignore(&ws_root);
        status.files.retain(|e| !rules.is_ignored(&e.path));
        Ok(serde_json::to_value(status).unwrap_or(Value::Null))
    }

    async fn tool_git_diff(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let staged = arguments
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if let Some(p_str) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let ws_clone = ws_root.clone();
            let rel_clone = rel.clone();
            let diff = tokio::task::spawn_blocking(move || {
                GitRepo::new(ws_clone).diff_file_unified(&rel_clone, staged)
            })
            .await
            .map_err(join_err)??;
            return Ok(json!({ "path": rel, "staged": staged, "diff": diff }));
        }

        let ws_clone = ws_root.clone();
        let patch = tokio::task::spawn_blocking(move || {
            let repo = GitRepo::new(ws_clone.clone());
            let status = repo.status()?;
            let rules = load_ai_ignore(&ws_clone);
            let mut combined = String::new();
            for entry in status.files.iter().take(40) {
                if rules.is_ignored(&entry.path) {
                    continue;
                }
                if let Ok(d) = repo.diff_file_unified(&entry.path, staged)
                    && !d.trim().is_empty()
                {
                    combined.push_str(&d);
                    if !combined.ends_with('\n') {
                        combined.push('\n');
                    }
                }
            }
            Ok::<String, DcError>(combined)
        })
        .await
        .map_err(join_err)??;
        Ok(json!({ "staged": staged, "diff": patch }))
    }

    async fn tool_git_log(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 100) as usize;
        let ws_clone = ws_root.clone();
        let rows = tokio::task::spawn_blocking(move || {
            let filter = CommitFilter {
                limit: Some(limit),
                ..CommitFilter::default()
            };
            GitRepo::new(ws_clone).log_commits(&filter)
        })
        .await
        .map_err(join_err)??;
        Ok(json!({ "commits": rows }))
    }

    async fn tool_git_blame(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let rel = rel_display_path(&ws_root, &confined);
        let start_line = arguments
            .get("startLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);
        let end_line = arguments
            .get("endLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);

        let ws_clone = ws_root.clone();
        let rel_clone = rel.clone();
        let lines = tokio::task::spawn_blocking(move || {
            GitRepo::new(ws_clone).blame_file(&rel_clone, None)
        })
        .await
        .map_err(join_err)??;

        let filtered: Vec<_> = lines
            .into_iter()
            .filter(|b| {
                let ln = b.line_number;
                start_line.is_none_or(|s| ln >= s) && end_line.is_none_or(|e| ln <= e)
            })
            .take(500)
            .collect();
        Ok(json!({ "path": rel, "blame": filtered }))
    }

    async fn tool_debug_get_state(&self, arguments: &Value) -> DcResult<Value> {
        let requested_sid = arguments
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let requested_frame = arguments.get("frameId").and_then(Value::as_u64);

        let sessions = self.debug_manager.list_sessions().await;
        let target_sid = requested_sid
            .map(ToOwned::to_owned)
            .or_else(|| sessions.first().map(|s| s.session_id.clone()));

        let mut scopes_json = Vec::new();
        if let Some(ref sid) = target_sid
            && let Ok(client) = self.debug_manager.get_client(sid).await
        {
            let snap = client.snapshot();
            let frame_id = requested_frame.or_else(|| snap.stack_frames.first().map(|f| f.id));
            if let Some(fid) = frame_id
                && let Ok(scopes) = client.scopes(fid).await
            {
                for scope in scopes {
                    let vars = if scope.variables_reference > 0 {
                        client
                            .variables(scope.variables_reference)
                            .await
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    scopes_json.push(json!({
                        "name": scope.name,
                        "variablesReference": scope.variables_reference,
                        "variables": vars,
                    }));
                }
            }
        }

        Ok(json!({
            "sessions": sessions,
            "activeSessionId": target_sid,
            "scopes": scopes_json,
        }))
    }

    async fn tool_rename_symbol(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let new_name = arguments
            .get("newName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'newName'"))?;

        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let Some(ws_edit) = self
            .lsp
            .rename(&uri, lang, LspPosition { line, column }, new_name)
            .await?
        else {
            return Ok(json!({ "renamed": false, "filesChanged": [] }));
        };

        let steps = effective_ordered_steps(&ws_edit);
        let mut updated_files: BTreeMap<PathBuf, String> = BTreeMap::new();
        for step in steps {
            if let LspDocumentChangeStep::TextEdits {
                uri: edit_uri,
                edits,
            } = step
            {
                let Some(target) = file_uri_to_path(&edit_uri) else {
                    continue;
                };
                let confined_target = resolve_confined_path(&ws_root, &target)?;
                ensure_not_ai_ignored(&ws_root, &confined_target)?;
                let current = if let Some(existing) = updated_files.get(&confined_target) {
                    existing.clone()
                } else if let Some(rope) = self.lsp.ropes().get_open(&edit_uri) {
                    rope.to_string()
                } else {
                    let read_path = confined_target.clone();
                    tokio::task::spawn_blocking(move || std::fs::read_to_string(&read_path).ok())
                        .await
                        .map_err(join_err)?
                        .unwrap_or_default()
                };
                let next = apply_editor_text_edits(&current, &edits);
                updated_files.insert(confined_target, next);
            }
        }

        let mut changed_rel = Vec::new();
        for (abs_path, new_content) in updated_files {
            let p_write = abs_path.clone();
            let bytes = new_content.as_bytes().to_vec();
            tokio::task::spawn_blocking(move || atomic_write_bytes(&p_write, &bytes))
                .await
                .map_err(join_err)??;
            reload_open_buffers_for_path(&self.editors, &self.lsp, &abs_path, Some(&new_content));
            changed_rel.push(rel_display_path(&ws_root, &abs_path));
        }

        Ok(json!({
            "renamed": true,
            "newName": new_name,
            "filesChanged": changed_rel,
        }))
    }

    async fn tool_format_document(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let lang_id = lang.unwrap_or("plaintext");
        let edits = self.lsp.formatted_edits(&uri, lang_id, 2, true).await?;
        if edits.is_empty() {
            return Ok(json!({
                "path": rel_display_path(&ws_root, &confined),
                "formatted": false,
                "editsApplied": 0,
            }));
        }
        let current = if let Some(rope) = self.lsp.ropes().get_open(&uri) {
            rope.to_string()
        } else {
            let read_path = confined.clone();
            tokio::task::spawn_blocking(move || std::fs::read_to_string(&read_path).ok())
                .await
                .map_err(join_err)?
                .unwrap_or_default()
        };
        let next = apply_editor_text_edits(&current, &edits);
        let p_write = confined.clone();
        let bytes = next.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || atomic_write_bytes(&p_write, &bytes))
            .await
            .map_err(join_err)??;
        reload_open_buffers_for_path(&self.editors, &self.lsp, &confined, Some(&next));
        Ok(json!({
            "path": rel_display_path(&ws_root, &confined),
            "formatted": true,
            "editsApplied": edits.len(),
        }))
    }

    async fn tool_run_tests(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let filter = arguments
            .get("filter")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let file_path = arguments
            .get("filePath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let framework_hint = arguments
            .get("framework")
            .and_then(Value::as_str)
            .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
                "vitest" => Some(TestFramework::Vitest),
                "jest" => Some(TestFramework::Jest),
                "playwright" => Some(TestFramework::Playwright),
                "node" | "node-test" => Some(TestFramework::Node),
                "cargo" | "rust" => Some(TestFramework::Cargo),
                "nextest" => Some(TestFramework::Nextest),
                _ => None,
            });

        let chosen_framework = if let Some(fw) = framework_hint {
            fw
        } else {
            let ws_disc = ws_root.clone();
            let disc = tokio::task::spawn_blocking(move || discover_workspace_tests(&ws_disc))
                .await
                .map_err(join_err)??;
            disc.frameworks
                .first()
                .map(|f| f.framework)
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::NotFound,
                        "No supported test framework detected in workspace",
                    )
                })?
        };

        let mut target_files = Vec::new();
        if let Some(ref rel) = file_path {
            let confined = self.resolve_confined_allowed(&ws_root, rel)?;
            target_files.push(confined.to_string_lossy().into_owned());
        }
        let scope = if !target_files.is_empty() {
            TestRunScope::File
        } else {
            TestRunScope::All
        };

        let request = TestRunRequest {
            run_id: format!("mcp-test-{}", dc_mcp::current_epoch_ms()),
            framework: chosen_framework,
            workspace_root: ws_root.to_string_lossy().into_owned(),
            scope,
            target_files,
            test_name_pattern: filter,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let failures = Arc::new(StdMutex::new(Vec::<Value>::new()));
        let failures_cb = Arc::clone(&failures);

        let summary = run_tests_streaming(&request, cancel_flag, move |ev| {
            if let TestRunEvent::TestFinished {
                full_name,
                file_path,
                status,
                failure,
                ..
            } = ev
                && status == TestStatus::Failed
                && let Ok(mut g) = failures_cb.lock()
                && g.len() < 40
            {
                g.push(json!({
                    "name": full_name,
                    "file": file_path,
                    "message": failure.map(|f| f.message),
                }));
            }
        })
        .await?;

        let failed_list = failures.lock().map(|g| g.clone()).unwrap_or_default();
        Ok(json!({
            "summary": summary,
            "failures": failed_list,
        }))
    }

    async fn tool_git_stage(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let rel = rel_display_path(&ws_root, &confined);
        let ws_clone = ws_root.clone();
        let rel_clone = rel.clone();
        tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).stage_file(&rel_clone))
            .await
            .map_err(join_err)??;
        Ok(json!({ "staged": true, "path": rel }))
    }

    async fn tool_git_commit(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let message = arguments
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'message'"))?
            .to_string();
        let ws_clone = ws_root.clone();
        let commit_hash =
            tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).commit(&message, false))
                .await
                .map_err(join_err)??;
        Ok(json!({ "committed": true, "hash": commit_hash }))
    }

    async fn tool_debug_evaluate(&self, arguments: &Value) -> DcResult<Value> {
        let expression = arguments
            .get("expression")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "Missing required 'expression'")
            })?;
        let requested_sid = arguments
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let requested_frame = arguments.get("frameId").and_then(Value::as_u64);

        let sessions = self.debug_manager.list_sessions().await;
        let sid = requested_sid
            .map(ToOwned::to_owned)
            .or_else(|| sessions.first().map(|s| s.session_id.clone()))
            .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No active debug session"))?;
        let client = self.debug_manager.get_client(&sid).await?;
        let frame_id =
            requested_frame.or_else(|| client.snapshot().stack_frames.first().map(|f| f.id));
        let eval = client
            .evaluate(expression, frame_id, DebugEvaluateContext::Repl)
            .await?;
        Ok(json!({
            "sessionId": sid,
            "expression": expression,
            "result": eval,
        }))
    }

    fn parse_location_args(
        &self,
        workspace_root: &Path,
        arguments: &Value,
    ) -> DcResult<(PathBuf, u32, u32)> {
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(workspace_root, raw_path)?;
        let line = arguments
            .get("line")
            .and_then(Value::as_u64)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'line'"))?
            .max(1) as u32;
        let column = arguments
            .get("column")
            .and_then(Value::as_u64)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'column'"))?
            .max(1) as u32;
        Ok((confined, line, column))
    }
}

// ---------------------------------------------------------------------------
// Thin Async Tauri 2 IPC Commands: IDE MCP Server
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mcp_ide_server_status(state: State<'_, BackendState>) -> DcResult<IdeMcpServerStatus> {
    Ok(state.ide_mcp_server.status().await)
}

#[tauri::command]
pub async fn mcp_ide_server_start(
    config: Option<IdeMcpServerConfig>,
    state: State<'_, BackendState>,
) -> DcResult<IdeMcpServerStatus> {
    let cfg = config.unwrap_or_default();
    if cfg.allow_write_tools {
        require_trusted_workspace_or_active(None, &state)?;
    }
    let dir = app_config_dir();
    let host = Arc::new(IdeMcpHostImpl::from_state(&state));
    state.ide_mcp_server.start(&dir, cfg, host).await
}

#[tauri::command]
pub async fn mcp_ide_server_stop(state: State<'_, BackendState>) -> DcResult<IdeMcpServerStatus> {
    Ok(state.ide_mcp_server.stop().await)
}

#[tauri::command]
pub async fn mcp_ide_server_set_write_tools(
    enabled: bool,
    state: State<'_, BackendState>,
) -> DcResult<IdeMcpServerStatus> {
    if enabled {
        require_trusted_workspace_or_active(None, &state)?;
    }
    Ok(state.ide_mcp_server.set_allow_write_tools(enabled).await)
}

#[tauri::command]
pub async fn mcp_ide_server_subscribe(
    on_event: Channel<IdeMcpServerEvent>,
    state: State<'_, BackendState>,
) -> DcResult<IdeMcpServerStatus> {
    let mut rx = state.ide_mcp_server.subscribe_events();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if on_event.send(ev).is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(state.ide_mcp_server.status().await)
}

#[tauri::command]
pub async fn mcp_ide_server_call_log(
    state: State<'_, BackendState>,
) -> DcResult<Vec<IdeMcpCallLogEntry>> {
    Ok(state.ide_mcp_server.call_log().await)
}

#[tauri::command]
pub async fn mcp_ide_server_respond_approval(
    request_id: String,
    approved: bool,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    if approved {
        require_trusted_workspace_or_active(None, &state)?;
    }
    Ok(state
        .ide_mcp_server
        .respond_approval(&request_id, approved)
        .await)
}

#[tauri::command]
pub async fn mcp_ide_server_client_config(
    client_kind: McpClientSnippetKind,
    state: State<'_, BackendState>,
) -> DcResult<IdeMcpClientConfigSnippet> {
    Ok(state
        .ide_mcp_server
        .build_client_config_snippet(client_kind)
        .await)
}

// ---------------------------------------------------------------------------
// Thin Async Tauri 2 IPC Commands: Upgraded MCP Client
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mcp_subscribe_client_events(
    on_event: Channel<McpClientEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let mut rx = state.ai_registry.mcp_manager.subscribe_events();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if on_event.send(ev).is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn mcp_list_prompts(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpPromptInfo>> {
    state.ai_registry.mcp_manager.list_prompts(&server_id).await
}

#[tauri::command]
pub async fn mcp_get_prompt(
    server_id: String,
    name: String,
    arguments: Value,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpPromptGetResult> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .get_prompt(&server_id, &name, arguments)
        .await
}

#[tauri::command]
pub async fn mcp_respond_elicitation(
    request_id: String,
    response: McpElicitationResponse,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    Ok(state
        .ai_registry
        .mcp_manager
        .respond_elicitation(&request_id, response)
        .await)
}

#[tauri::command]
pub async fn mcp_oauth_start(
    server_id: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpOAuthStartResult> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    let sid = server_id.clone();
    let cfg = tokio::task::spawn_blocking(move || -> DcResult<McpServerConfig> {
        let mut servers = load_mcp_servers(&dir)?;
        if ws_path.is_dir()
            && let Ok(proj) = discover_project_mcp_servers(&dir, &ws_path, true)
        {
            servers.extend(proj.into_iter().map(|e| e.config));
        }
        servers.into_iter().find(|s| s.id == sid).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("MCP server configuration not found: {sid}"),
            )
        })
    })
    .await
    .map_err(join_err)??;

    let pending = state
        .ai_registry
        .mcp_manager
        .start_oauth_flow(&cfg, None)
        .await?;
    let start_result = pending.start_result.clone();
    let mcp_manager = Arc::clone(&state.ai_registry.mcp_manager);
    let sid_for_task = server_id.clone();
    tokio::spawn(async move {
        let outcome = pending.wait_for_completion().await.map(|_| ());
        mcp_manager
            .notify_oauth_outcome(&sid_for_task, outcome)
            .await;
    });
    Ok(start_result)
}

#[tauri::command]
pub async fn mcp_oauth_logout(server_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    let dir = app_config_dir();
    let active_ws = state
        .active_workspace_root_handle()
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let sid = server_id.clone();
    let cfg = tokio::task::spawn_blocking(move || -> DcResult<Option<McpServerConfig>> {
        let mut servers = load_mcp_servers(&dir)?;
        if let Some(ws) = active_ws
            && ws.is_dir()
            && let Ok(proj) = discover_project_mcp_servers(&dir, &ws, is_workspace_trusted(&ws))
        {
            servers.extend(proj.into_iter().map(|e| e.config));
        }
        Ok(servers.into_iter().find(|s| s.id == sid))
    })
    .await
    .map_err(join_err)??;
    let Some(cfg) = cfg else {
        return Ok(false);
    };
    let mcp_manager = Arc::clone(&state.ai_registry.mcp_manager);
    let removed = tokio::task::spawn_blocking(move || mcp_manager.logout_oauth(&cfg))
        .await
        .map_err(join_err)??;
    state
        .ai_registry
        .mcp_manager
        .notify_oauth_logged_out(&server_id)
        .await;
    Ok(removed)
}

#[tauri::command]
pub async fn mcp_discover_project_servers(
    workspace_root: String,
) -> DcResult<Vec<ProjectMcpServerEntry>> {
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let trusted = is_workspace_trusted(&ws_path);
        discover_project_mcp_servers(&dir, &ws_path, trusted)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn mcp_approve_project_server(
    workspace_root: String,
    server_id: String,
    signature_sha256: String,
) -> DcResult<bool> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        approve_project_mcp_server(&dir, &ws_path, &server_id, &signature_sha256)?;
        Ok(true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn mcp_scan_external_imports() -> DcResult<Vec<ExternalMcpImportCandidate>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let existing = load_mcp_servers(&dir).unwrap_or_default();
        Ok(scan_external_mcp_imports(&existing))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn mcp_import_external_servers(
    candidates: Vec<McpServerConfig>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpServerConfig>> {
    require_trusted_workspace_or_active(None, &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut servers = load_mcp_servers(&dir)?;
        for cand in candidates {
            if !servers.iter().any(|s| s.id == cand.id) {
                servers.push(cand);
            }
        }
        save_mcp_servers(&dir, &servers)?;
        Ok(servers)
    })
    .await
    .map_err(join_err)?
}
