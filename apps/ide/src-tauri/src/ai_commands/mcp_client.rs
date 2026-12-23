use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace;
use dc_ai::{
    McpResourceContent, McpResourceInfo, McpServerStatus, McpToolCallResult, McpToolInfo,
    load_mcp_servers,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::State;

#[tauri::command]
pub async fn mcp_start_server(
    server_id: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpServerStatus> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    let dir_for_io = dir.clone();
    let ws_for_io = ws_path.clone();
    let sid = server_id.clone();
    let cfg = tokio::task::spawn_blocking(move || -> DcResult<dc_ai::McpServerConfig> {
        let mut servers = load_mcp_servers(&dir_for_io)?;
        if ws_for_io.is_dir()
            && let Ok(project_entries) =
                dc_mcp::discover_project_mcp_servers(&dir_for_io, &ws_for_io, true)
        {
            servers.extend(project_entries.into_iter().map(|entry| entry.config));
        }
        servers.into_iter().find(|s| s.id == sid).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("MCP server configuration not found: {sid}"),
            )
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    state
        .ai_registry
        .mcp_manager
        .start_server_with_policy(&cfg, &ws_path, true, Some(&dir))
        .await
}

#[tauri::command]
pub async fn mcp_stop_server(server_id: String, state: State<'_, BackendState>) -> DcResult<()> {
    state.ai_registry.mcp_manager.stop_server(&server_id).await
}

#[tauri::command]
pub async fn mcp_server_statuses(state: State<'_, BackendState>) -> DcResult<Vec<McpServerStatus>> {
    Ok(state.ai_registry.mcp_manager.list_all_statuses().await)
}

#[tauri::command]
pub async fn mcp_list_tools(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpToolInfo>> {
    state.ai_registry.mcp_manager.list_tools(&server_id).await
}

#[tauri::command]
pub async fn mcp_call_tool(
    server_id: String,
    tool_name: String,
    arguments: Value,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpToolCallResult> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .call_tool(&server_id, &tool_name, arguments)
        .await
}

#[tauri::command]
pub async fn mcp_list_resources(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpResourceInfo>> {
    state
        .ai_registry
        .mcp_manager
        .list_resources(&server_id)
        .await
}

#[tauri::command]
pub async fn mcp_read_resource(
    server_id: String,
    uri: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpResourceContent> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .read_resource(&server_id, &uri)
        .await
}
