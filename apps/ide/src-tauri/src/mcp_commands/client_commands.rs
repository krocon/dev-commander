use super::join_err;
use crate::commands::{BackendState, app_config_dir};
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_mcp::{
    ExternalMcpImportCandidate, McpClientEvent, McpElicitationResponse, McpOAuthStartResult,
    McpPromptGetResult, McpPromptInfo, McpServerConfig, ProjectMcpServerEntry,
    approve_project_mcp_server, discover_project_mcp_servers, load_mcp_servers, save_mcp_servers,
    scan_external_mcp_imports,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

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
        let trusted = active_ws.as_deref().is_some_and(is_workspace_trusted);
        let mut servers = dc_mcp::load_mcp_servers_with_trust(&dir, trusted)?;
        if let Some(ws) = active_ws
            && ws.is_dir()
            && let Ok(proj) = discover_project_mcp_servers(&dir, &ws, trusted)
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
