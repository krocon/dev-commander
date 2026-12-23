use crate::commands::BackendState;
use crate::editor_commands::{lsp_language_id_for, sync_session_mutations_to_lsp};
use crate::trust::is_workspace_trusted;
use dc_ai::AiIgnoreRules;
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use dc_debug::DebugSessionManager;
use dc_lsp::{LspOrchestrator, path_to_file_uri};
use dc_mcp::{IdeMcpHost, IdeMcpHostFuture, IdeMcpServerEvent};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::broadcast;

pub(super) fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (dc_core::canonicalize(a), dc_core::canonicalize(b)) {
        return ca == cb;
    }
    false
}

pub(super) fn rel_display_path(workspace_root: &Path, target: &Path) -> String {
    let root_canon =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let target_canon = dc_core::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    target_canon
        .strip_prefix(&root_canon)
        .unwrap_or(&target_canon)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(super) fn load_ai_ignore(workspace_root: &Path) -> AiIgnoreRules {
    AiIgnoreRules::load_from_workspace(workspace_root).unwrap_or_default()
}

pub(super) fn ensure_not_ai_ignored(workspace_root: &Path, target: &Path) -> DcResult<()> {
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
    pub(super) editors: Arc<dc_editor_core::EditorSessionStore>,
    pub(super) editor_order: Arc<StdMutex<Vec<String>>>,
    pub(super) editor_titles: Arc<StdMutex<HashMap<String, String>>>,
    pub(super) lsp: Arc<LspOrchestrator>,
    pub(super) debug_manager: Arc<DebugSessionManager>,
    pub(super) active_workspace_root: Arc<StdMutex<Option<PathBuf>>>,
    pub(super) secret_store:
        Arc<dc_ai::credentials::CachedSecretStore<dc_ai::credentials::OsKeyringStore>>,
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

    pub(super) fn require_workspace(&self) -> DcResult<PathBuf> {
        self.active_workspace_root().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No active workspace is currently open in Dev Commander",
            )
        })
    }

    pub(super) fn resolve_confined_allowed(
        &self,
        workspace_root: &Path,
        raw_path: &str,
    ) -> DcResult<PathBuf> {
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

    pub(super) fn sync_abs_path_to_lsp(&self, abs_path: &Path) -> (String, Option<&'static str>) {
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

    pub(super) fn active_buffer_id(&self) -> Option<String> {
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

    pub(super) fn parse_location_args(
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
