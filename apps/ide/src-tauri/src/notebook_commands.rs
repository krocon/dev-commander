//! Tauri 2 IPC commands for Jupyter Notebooks (`.ipynb`) & interactive kernel sessions
//! (Follow-up 037 / Design 038).
//!
//! Security & Trust invariants:
//! - `notebook_load` is read-only (bounded to 32 MiB) so notebooks can be inspected safely in
//!   Restricted Mode without executing code.
//! - `notebook_discover_kernels` checks `is_workspace_trusted` and hides workspace-local `.venv`
//!   interpreters in Restricted Mode.
//! - All mutating or code-executing commands (`notebook_save`, `notebook_start_kernel`,
//!   `notebook_execute_cell`, `notebook_interrupt_kernel`, `notebook_restart_kernel`,
//!   `notebook_shutdown_kernel`) fail closed via `require_trusted_workspace` /
//!   `require_trusted_workspace_or_active` and are audited in `DANGEROUS_COMMANDS`.

use crate::commands::BackendState;
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_notebook::{
    NotebookDocument, NotebookExecutionResult, NotebookKernelSpec, NotebookSaveResult,
    NotebookSessionInfo, NotebookStreamEvent, discover_kernels, load_notebook_file,
    save_notebook_file,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Notebook task join error: {err}"),
    )
}

#[tauri::command]
pub async fn notebook_load(path: String) -> DcResult<NotebookDocument> {
    let target = PathBuf::from(path.trim());
    if target.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Notebook path must not be empty",
        ));
    }
    tokio::task::spawn_blocking(move || load_notebook_file(&target))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn notebook_save(
    path: String,
    document: NotebookDocument,
    expected_revision: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<NotebookSaveResult> {
    let target = PathBuf::from(path.trim());
    if target.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Notebook path must not be empty",
        ));
    }
    let parent_str = target.parent().map(|p| p.to_string_lossy().into_owned());
    require_trusted_workspace_or_active(parent_str.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || {
        save_notebook_file(&target, &document, expected_revision.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn notebook_discover_kernels(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<NotebookKernelSpec>> {
    let ws = workspace_root
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());
    tokio::task::spawn_blocking(move || {
        let trusted = ws.as_deref().is_some_and(is_workspace_trusted);
        Ok(discover_kernels(ws.as_deref(), trusted))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn notebook_start_kernel(
    workspace_root: String,
    kernel_id: String,
    notebook_path: String,
    state: State<'_, BackendState>,
) -> DcResult<NotebookSessionInfo> {
    let ws = PathBuf::from(workspace_root.trim());
    let nb = PathBuf::from(notebook_path.trim());
    let ws_for_trust = ws.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(&ws_for_trust))
        .await
        .map_err(join_err)??;

    let mgr = Arc::clone(&state.notebooks);
    mgr.start_kernel_by_id(&ws, kernel_id.trim(), &nb, true)
        .await
}

#[tauri::command]
pub async fn notebook_execute_cell(
    session_id: String,
    cell_id: String,
    code: String,
    on_event: Channel<NotebookStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<NotebookExecutionResult> {
    let sess_ws = state
        .notebooks
        .session_status(session_id.trim())
        .await
        .map(|s| s.workspace_root);
    require_trusted_workspace_or_active(sess_ws.as_deref(), &state)?;

    let mgr = Arc::clone(&state.notebooks);
    mgr.execute_cell(session_id.trim(), cell_id.trim(), &code, |ev| {
        let _ = on_event.send(ev);
    })
    .await
}

#[tauri::command]
pub async fn notebook_interrupt_kernel(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let sess_ws = state
        .notebooks
        .session_status(session_id.trim())
        .await
        .map(|s| s.workspace_root);
    require_trusted_workspace_or_active(sess_ws.as_deref(), &state)?;

    state.notebooks.interrupt_kernel(session_id.trim()).await
}

#[tauri::command]
pub async fn notebook_restart_kernel(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<NotebookSessionInfo> {
    let sess_ws = state
        .notebooks
        .session_status(session_id.trim())
        .await
        .map(|s| s.workspace_root);
    require_trusted_workspace_or_active(sess_ws.as_deref(), &state)?;

    state.notebooks.restart_kernel(session_id.trim()).await
}

#[tauri::command]
pub async fn notebook_shutdown_kernel(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let sess_ws = state
        .notebooks
        .session_status(session_id.trim())
        .await
        .map(|s| s.workspace_root);
    require_trusted_workspace_or_active(sess_ws.as_deref(), &state)?;

    state.notebooks.shutdown_kernel(session_id.trim()).await
}

#[tauri::command]
pub async fn notebook_session_status(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<NotebookSessionInfo>> {
    Ok(state.notebooks.session_status(session_id.trim()).await)
}

/// Exports TypeScript declarations (`ts-rs`) for all Jupyter Notebook IPC DTOs.
pub fn notebook_ipc_ts_declarations() -> Vec<(String, String)> {
    use dc_notebook::{
        NotebookCell, NotebookCellType, NotebookExecutionState, NotebookKernelSource,
        NotebookOutput, NotebookOutputKind,
    };
    use ts_rs::TS;
    let cfg = ts_rs::Config::new().with_large_int("number");
    vec![
        ("NotebookCellType".to_string(), NotebookCellType::decl(&cfg)),
        (
            "NotebookOutputKind".to_string(),
            NotebookOutputKind::decl(&cfg),
        ),
        ("NotebookOutput".to_string(), NotebookOutput::decl(&cfg)),
        ("NotebookCell".to_string(), NotebookCell::decl(&cfg)),
        ("NotebookDocument".to_string(), NotebookDocument::decl(&cfg)),
        (
            "NotebookSaveResult".to_string(),
            NotebookSaveResult::decl(&cfg),
        ),
        (
            "NotebookKernelSource".to_string(),
            NotebookKernelSource::decl(&cfg),
        ),
        (
            "NotebookKernelSpec".to_string(),
            NotebookKernelSpec::decl(&cfg),
        ),
        (
            "NotebookExecutionState".to_string(),
            NotebookExecutionState::decl(&cfg),
        ),
        (
            "NotebookSessionInfo".to_string(),
            NotebookSessionInfo::decl(&cfg),
        ),
        (
            "NotebookExecutionResult".to_string(),
            NotebookExecutionResult::decl(&cfg),
        ),
        (
            "NotebookStreamEvent".to_string(),
            NotebookStreamEvent::decl(&cfg),
        ),
    ]
}
