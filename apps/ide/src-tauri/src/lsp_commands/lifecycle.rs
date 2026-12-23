use crate::commands::BackendState;
use crate::editor_commands::ensure_uri_synced_from_editors;
use crate::trust::require_trusted_workspace_or_active;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::{
    LspDiagnostic, LspEvent, LspPullDiagnosticsResult, LspServerKind, LspServerStatus,
    LspWorkspaceDiagnosticsResult,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn lsp_list_statuses(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspServerStatus>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.list_statuses",
            serde_json::json!({}),
        )
        .await;
    }
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
        Ok(crate::remote_dev_routing::build_local_lsp_statuses(
            &lsp,
            workspace_root.as_deref(),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_start_server(
    workspace_root: String,
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "lsp.start_server",
            serde_json::json!({ "kind": kind }),
        )
        .await;
    }
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    state
        .lsp
        .start_server_with_trust(&root_path, kind, true)
        .await
}

#[tauri::command]
pub async fn lsp_stop_server(kind: LspServerKind, state: State<'_, BackendState>) -> DcResult<()> {
    if state.connection.is_remote() {
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "lsp.stop_server",
            serde_json::json!({ "kind": kind }),
        )
        .await?;
        return Ok(());
    }
    state.lsp.stop_server(kind).await
}

#[tauri::command]
pub async fn lsp_restart_server(
    workspace_root: String,
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "lsp.restart_server",
            serde_json::json!({ "kind": kind }),
        )
        .await;
    }
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    state
        .lsp
        .restart_server_with_trust(&root_path, kind, true)
        .await
}

#[tauri::command]
pub async fn lsp_subscribe_events(
    on_event: Channel<LspEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        return crate::remote_dev_routing::remote_lsp_subscribe_events(&state, on_event).await;
    }
    let mut rx = state.lsp.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if on_event.send(ev).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn lsp_get_diagnostics(
    uri: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDiagnostic>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.diagnostics",
            serde_json::json!({ "uri": uri }),
        )
        .await;
    }
    Ok(match uri.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(target_uri) => state.lsp.diagnostics_for_uri(target_uri),
        None => state.lsp.all_diagnostics(),
    })
}

#[tauri::command]
pub async fn lsp_pull_diagnostics(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<LspPullDiagnosticsResult> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.pull_document_diagnostics(&uri, lang).await
}

#[tauri::command]
pub async fn lsp_pull_workspace_diagnostics(
    state: State<'_, BackendState>,
) -> DcResult<LspWorkspaceDiagnosticsResult> {
    state.lsp.pull_workspace_diagnostics().await
}

#[tauri::command]
pub async fn lsp_get_logs(
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    Ok(state.lsp.recent_logs(kind))
}

#[tauri::command]
pub async fn lsp_update_workspace_folders(
    folders: Vec<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let paths: Vec<PathBuf> = folders
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    state.lsp.update_workspace_folders(paths);
    Ok(())
}

#[tauri::command]
pub async fn lsp_set_formatting_priority(
    language_id: String,
    order: Vec<LspServerKind>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    state.lsp.set_formatting_priority(language_id, order);
    Ok(())
}
