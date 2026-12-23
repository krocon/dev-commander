use super::host::IdeMcpHostImpl;
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_core::DcResult;
use dc_mcp::{
    IdeMcpCallLogEntry, IdeMcpClientConfigSnippet, IdeMcpServerConfig, IdeMcpServerEvent,
    IdeMcpServerStatus, McpClientSnippetKind,
};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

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
