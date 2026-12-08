//! Thin async Tauri 2 IPC commands for the Agent Client Protocol (ACP v1) host.
//!
//! All heavy protocol state, subprocess supervision, confinement, and MCP bridging
//! live inside the Tauri-free `crates/dc-acp` crate.

use crate::commands::{BackendState, app_config_dir};
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_acp::{
    AcpAgentDescriptor, AcpConfigOption, AcpEvent, AcpHost, AcpPermissionDecision,
    AcpPermissionRequestDto, AcpPromptAttachment, AcpPromptTurnResult, AcpRegistrySettings,
    AcpSessionInfo, AcpSessionLaunchConfig, AcpStartSessionRequest, HostFuture, discover_agents,
    fetch_public_registry, load_user_registry_settings, save_user_registry_settings,
};
use dc_ai::load_mcp_servers;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::EditorSession;
use dc_shell::PtyManager;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Real IDE host adapter bridging `dc-acp` to `BackendState`'s open `EditorSession`s,
/// `PtyManager`, and authoritative Rust Workspace Trust store.
struct IdeAcpHost {
    editors: Arc<StdMutex<HashMap<String, EditorSession>>>,
    pty: Arc<PtyManager>,
}

impl IdeAcpHost {
    fn from_state(state: &BackendState) -> Self {
        Self {
            editors: Arc::clone(&state.editors),
            pty: Arc::clone(&state.pty),
        }
    }
}

impl AcpHost for IdeAcpHost {
    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool {
        is_workspace_trusted(workspace_root)
    }

    fn read_open_buffer(&self, canonical_path: &Path) -> Option<String> {
        let guard = self.editors.lock().ok()?;
        for session in guard.values() {
            if session
                .document()
                .path()
                .is_some_and(|p| paths_match(p, canonical_path))
            {
                return Some(session.document().text());
            }
        }
        None
    }

    fn pty_manager(&self) -> Arc<PtyManager> {
        Arc::clone(&self.pty)
    }

    fn request_permission<'a>(
        &'a self,
        _request: AcpPermissionRequestDto,
    ) -> HostFuture<'a, AcpPermissionDecision> {
        // Permission decisions arrive asynchronously from the UI via `acp_respond_permission`.
        Box::pin(std::future::pending())
    }
}

fn spawn_event_relay(mut rx: broadcast::Receiver<AcpEvent>, on_event: Channel<AcpEvent>) {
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
}

#[tauri::command]
pub async fn acp_list_agents(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AcpAgentDescriptor>> {
    let cfg_dir = app_config_dir();
    let effective_ws = workspace_root
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());

    tokio::task::spawn_blocking(move || discover_agents(&cfg_dir, effective_ws.as_deref()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
}

#[tauri::command]
pub async fn acp_load_registry_settings() -> DcResult<AcpRegistrySettings> {
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_user_registry_settings(&cfg_dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
}

#[tauri::command]
pub async fn acp_save_registry_settings(
    settings: AcpRegistrySettings,
    state: State<'_, BackendState>,
) -> DcResult<AcpRegistrySettings> {
    require_trusted_workspace_or_active(None, &state)?;
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_user_registry_settings(&cfg_dir, &settings))
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
}

#[tauri::command]
pub async fn acp_fetch_public_registry(
    registry_url: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AcpAgentDescriptor>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let cfg_dir = app_config_dir();
    let user_settings = tokio::task::spawn_blocking(move || load_user_registry_settings(&cfg_dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))??;

    let effective_url = registry_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(user_settings.registry_url);

    if !user_settings.public_registry_enabled
        && effective_url == dc_acp::DEFAULT_PUBLIC_ACP_REGISTRY_URL
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Public ACP registry is disabled in settings. Enable it first to fetch remote agents.",
        ));
    }

    fetch_public_registry(&effective_url).await
}

#[tauri::command]
pub async fn acp_start_session(
    session_id: String,
    request: AcpStartSessionRequest,
    on_event: Channel<AcpEvent>,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;

    let sid = session_id.trim().to_string();
    if sid.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "ACP session_id must not be empty",
        ));
    }
    let ws_root = PathBuf::from(request.workspace_root.trim());
    if !ws_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "ACP workspace_root must be an existing directory",
            &ws_root,
        ));
    }

    let cfg_dir = app_config_dir();
    let ws_for_io = ws_root.clone();
    let agent_id = request.agent_id.clone();

    let (agents, user_settings, mcp_servers) = tokio::task::spawn_blocking(move || {
        let agents = discover_agents(&cfg_dir, Some(&ws_for_io))?;
        let user_settings = load_user_registry_settings(&cfg_dir)?;
        let mcp_servers = load_mcp_servers(&cfg_dir).unwrap_or_default();
        Ok::<_, DcError>((agents, user_settings, mcp_servers))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))??;

    let agent = agents
        .into_iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("ACP agent `{agent_id}` not found in registry"),
            )
        })?;

    if !agent.available {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!(
                "ACP agent `{}` is not installed/available. {}",
                agent.name, agent.install_hint
            ),
        ));
    }

    let host = Arc::new(IdeAcpHost::from_state(&state));
    let launch_cfg = AcpSessionLaunchConfig {
        session_id: sid,
        agent,
        workspace_root: ws_root,
        resume_acp_session_id: request.resume_acp_session_id,
        extra_env: request.extra_env,
        mcp_servers,
        // Hook reserved for Prompt 014's live IDE MCP server endpoint.
        ide_mcp_endpoint: None,
        mcp_policy: user_settings.default_mcp_settings,
    };

    let (info, rx) = state.acp_manager.start_session(launch_cfg, host).await?;
    spawn_event_relay(rx, on_event);
    Ok(info)
}

#[tauri::command]
pub async fn acp_send_prompt(
    session_id: String,
    prompt: String,
    attachments: Option<Vec<AcpPromptAttachment>>,
    state: State<'_, BackendState>,
) -> DcResult<AcpPromptTurnResult> {
    require_trusted_workspace_or_active(None, &state)?;
    let list = attachments.unwrap_or_default();
    state
        .acp_manager
        .send_prompt(&session_id, &prompt, &list)
        .await
}

#[tauri::command]
pub async fn acp_cancel_prompt(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    state.acp_manager.cancel_prompt(&session_id).await
}

#[tauri::command]
pub async fn acp_respond_permission(
    session_id: String,
    request_id: String,
    option_id: Option<String>,
    cancelled: bool,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let decision = if cancelled {
        AcpPermissionDecision::Cancelled
    } else if let Some(id) = option_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        require_trusted_workspace_or_active(None, &state)?;
        AcpPermissionDecision::Selected { option_id: id }
    } else {
        AcpPermissionDecision::Cancelled
    };
    Ok(state
        .acp_manager
        .respond_permission(&session_id, &request_id, decision)
        .await)
}

#[tauri::command]
pub async fn acp_set_mode(
    session_id: String,
    mode_id: String,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    require_trusted_workspace_or_active(None, &state)?;
    state.acp_manager.set_mode(&session_id, mode_id).await
}

#[tauri::command]
pub async fn acp_set_config_option(
    session_id: String,
    config_id: String,
    value: String,
    is_boolean: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AcpConfigOption>> {
    require_trusted_workspace_or_active(None, &state)?;
    state
        .acp_manager
        .set_config_option(&session_id, config_id, value, is_boolean)
        .await
}

#[tauri::command]
pub async fn acp_stop_session(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    Ok(state.acp_manager.stop_session(&session_id).await)
}

#[tauri::command]
pub async fn acp_restart_session(
    session_id: String,
    on_event: Channel<AcpEvent>,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = Arc::new(IdeAcpHost::from_state(&state));
    let (info, rx) = state.acp_manager.restart_session(&session_id, host).await?;
    spawn_event_relay(rx, on_event);
    Ok(info)
}
