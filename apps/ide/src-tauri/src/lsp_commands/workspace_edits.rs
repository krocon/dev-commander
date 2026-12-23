use crate::commands::BackendState;
use crate::editor_commands::apply_workspace_edit_with_open_buffers;
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::{
    JavaEnvironmentInfo, LspServerKind, LspWorkspaceEdit, LspWorkspaceEditPreview,
    PythonEnvDiscoveryResult, clean_java_workspace_cache, detect_java_environment,
    detect_python_environment, preview_workspace_edit,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn lsp_detect_python_env(
    workspace_root: String,
    explicit_python_path: Option<String>,
) -> DcResult<PythonEnvDiscoveryResult> {
    tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&workspace_root);
        let trusted = is_workspace_trusted(root_path);
        let explicit = explicit_python_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Ok(detect_python_environment(
            root_path,
            explicit.as_deref(),
            trusted,
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_detect_java_env(workspace_root: String) -> DcResult<JavaEnvironmentInfo> {
    tokio::task::spawn_blocking(move || {
        let root_path = PathBuf::from(&workspace_root);
        let trusted = is_workspace_trusted(&root_path);
        Ok(detect_java_environment(&root_path, trusted))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_clean_java_workspace_cache(
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    tokio::task::spawn_blocking(move || clean_java_workspace_cache(&root_path, None))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_java_classfile_contents(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<String>> {
    if !uri.trim().starts_with("jdt://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("lsp_java_classfile_contents requires a jdt:// URI, got '{uri}'"),
        ));
    }
    let Ok(client) = state.lsp.ensure_client_alive(LspServerKind::Java).await else {
        return Ok(None);
    };
    client.request_java_classfile_contents(&uri).await
}

/// Validates Workspace Trust + path confinement and returns a before/after diff & resource-op
/// preview for an [`LspWorkspaceEdit`] without modifying disk.
#[tauri::command]
pub async fn lsp_preview_workspace_edit(
    workspace_root: String,
    edit: LspWorkspaceEdit,
    label: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<LspWorkspaceEditPreview> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "lsp.preview_workspace_edit",
            serde_json::json!({ "edit": edit, "label": label }),
        )
        .await;
    }
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    let ropes = state.lsp.ropes();
    tokio::task::spawn_blocking(move || preview_workspace_edit(&root_path, &edit, label, &ropes))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Applies an LSP [`LspWorkspaceEdit`] (including `CreateFile` / `RenameFile` / `DeleteFile`
/// resource operations and 1-based Unicode scalar text edits) in exact `documentChanges` order
/// inside a trusted, confined workspace. Open dirty buffers are edited strictly in-memory via
/// `EditorSession::apply_batch_edits` without losing unsaved edits; closed files are written
/// atomically to disk.
#[tauri::command]
pub async fn lsp_apply_workspace_edit(
    workspace_root: String,
    edit: LspWorkspaceEdit,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "lsp.apply_workspace_edit",
            serde_json::json!({ "edit": edit }),
        )
        .await;
    }
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let applied = tokio::task::spawn_blocking(move || {
        apply_workspace_edit_with_open_buffers(&root_path, &edit, &editors, &titles, &lsp)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let touched = applied.all_touched_paths();
    state
        .lsp
        .did_change_watched_files_all(&applied.watched_file_events);
    Ok(touched)
}

/// Completes a pending server-initiated `workspace/applyEdit` request after the user reviews
/// the preview dialog, replying `{ applied: false }` immediately on rejection and enforcing
/// Workspace Trust and confinement before applying approved edits.
#[tauri::command]
pub async fn lsp_respond_apply_edit(
    workspace_root: String,
    edit_id: String,
    approved: bool,
    edit: Option<LspWorkspaceEdit>,
    failure_reason: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    if !approved {
        let reason = failure_reason.unwrap_or_else(|| "Rejected by user".to_owned());
        let _ = state
            .lsp
            .respond_apply_edit(&edit_id, false, Some(reason))
            .await;
        return Ok(Vec::new());
    }

    if let Err(err) = require_trusted_workspace_or_active(Some(&workspace_root), &state) {
        let _ = state
            .lsp
            .respond_apply_edit(&edit_id, false, Some(err.message.clone()))
            .await;
        return Err(err);
    }
    let root_path = PathBuf::from(&workspace_root);

    let Some(ws_edit) = edit else {
        let _ = state
            .lsp
            .respond_apply_edit(
                &edit_id,
                false,
                Some("Missing workspace edit payload".to_owned()),
            )
            .await;
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Missing workspace edit payload for approval",
        ));
    };

    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let apply_res = tokio::task::spawn_blocking(move || {
        apply_workspace_edit_with_open_buffers(&root_path, &ws_edit, &editors, &titles, &lsp)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?;

    match apply_res {
        Ok(applied) => {
            let touched = applied.all_touched_paths();
            state
                .lsp
                .did_change_watched_files_all(&applied.watched_file_events);
            let _ = state.lsp.respond_apply_edit(&edit_id, true, None).await;
            Ok(touched)
        }
        Err(err) => {
            let _ = state
                .lsp
                .respond_apply_edit(&edit_id, false, Some(err.message.clone()))
                .await;
            Err(err)
        }
    }
}

#[cfg(test)]
pub(crate) fn apply_workspace_edit_to_disk(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
) -> DcResult<Vec<String>> {
    crate::trust::require_trusted_workspace(workspace_root)?;
    let applied = dc_lsp::apply_workspace_edit_confined(workspace_root, edit)?;
    Ok(applied.all_touched_paths())
}
