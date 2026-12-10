//! Thin async Tauri 2 IPC commands for the Agent Client Protocol (ACP v1) host.
//!
//! All heavy protocol state, subprocess supervision, confinement, and MCP bridging
//! live inside the Tauri-free `crates/dc-acp` crate.

use crate::commands::{BackendState, app_config_dir};
use crate::editor_commands::sync_session_open_to_lsp;
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_acp::{
    AcpAgentDescriptor, AcpConfigOption, AcpEvent, AcpHost, AcpPermissionDecision,
    AcpPermissionRequestDto, AcpPromptAttachment, AcpPromptTurnResult, AcpRegistrySettings,
    AcpSessionInfo, AcpSessionLaunchConfig, AcpStartSessionRequest, HostFuture,
    IdeMcpServerEndpoint, discover_agents_with_trust, fetch_public_registry,
    load_user_registry_settings, save_user_registry_settings,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{Document, EditorSession};
use dc_lsp::LspOrchestrator;
use dc_mcp::load_mcp_servers_with_trust;
use dc_shell::PtyManager;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

pub(crate) fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Synchronizes every open `EditorSession` matching `canonical_path` with freshly written
/// disk content, marking the buffer clean (disk-synchronized) and pushing the update to LSP.
pub(crate) fn reload_open_buffers_for_path(
    editors: &dc_editor_core::EditorSessionStore,
    lsp: &LspOrchestrator,
    canonical_path: &Path,
    new_content: Option<&str>,
) {
    let disk_fallback = if new_content.is_none() && canonical_path.is_file() {
        std::fs::read_to_string(canonical_path).ok()
    } else {
        None
    };
    let Some(content) = new_content.or(disk_fallback.as_deref()) else {
        return;
    };
    editors.for_each_session(|_, session| {
        if session
            .document()
            .path()
            .is_some_and(|p| paths_match(p, canonical_path))
        {
            let existing_path = session.document().path().map(PathBuf::from);
            let lang = session.language();
            let mut doc = Document::from_text(content);
            if let Some(p) = existing_path {
                doc = doc.with_path(p);
            }
            let mut fresh = EditorSession::from_document(doc);
            fresh.set_language(lang);
            *session = fresh;
            sync_session_open_to_lsp(session, lsp);
        }
    });
}

/// Real IDE host adapter bridging `dc-acp` to `BackendState`'s open `EditorSession`s,
/// `LspOrchestrator`, `PtyManager`, and authoritative Rust Workspace Trust store.
struct IdeAcpHost {
    editors: Arc<dc_editor_core::EditorSessionStore>,
    lsp: Arc<LspOrchestrator>,
    pty: Arc<PtyManager>,
}

impl IdeAcpHost {
    fn from_state(state: &BackendState) -> Self {
        Self {
            editors: Arc::clone(&state.editors),
            lsp: Arc::clone(&state.lsp),
            pty: Arc::clone(&state.pty),
        }
    }
}

impl AcpHost for IdeAcpHost {
    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool {
        is_workspace_trusted(workspace_root)
    }

    fn read_open_buffer(&self, canonical_path: &Path) -> Option<String> {
        for (_, handle) in self.editors.snapshot_handles() {
            if let Ok(session) = handle.lock()
                && session
                    .document()
                    .path()
                    .is_some_and(|p| paths_match(p, canonical_path))
            {
                return Some(session.document().text());
            }
        }
        None
    }

    fn on_file_written(&self, canonical_path: &Path, new_content: &str) {
        reload_open_buffers_for_path(&self.editors, &self.lsp, canonical_path, Some(new_content));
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

/// Resolves the `workspace_root` bound to `session_id` (if active) so dangerous session
/// commands pass it directly to `require_trusted_workspace_or_active`.
/// For managed worktree sessions, resolves to the authoritative source workspace root.
async fn session_workspace_root(session_id: &str, state: &BackendState) -> Option<String> {
    if let Some(src_ws) = state.session_hub.source_workspace_for_session(session_id) {
        return Some(src_ws);
    }
    state
        .acp_manager
        .get(session_id)
        .await
        .ok()
        .map(|s| s.info().workspace_root)
}

fn ensure_public_registry_enabled(user_settings: &AcpRegistrySettings) -> DcResult<()> {
    if !user_settings.public_registry_enabled {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Public ACP registry is disabled in settings. Enable it first to fetch remote agents.",
        ));
    }
    Ok(())
}

pub(crate) fn resolve_agent_descriptor(
    discovered: Vec<AcpAgentDescriptor>,
    agent_id: &str,
    user_settings: &AcpRegistrySettings,
    remote_cache: &StdMutex<HashMap<String, AcpAgentDescriptor>>,
) -> DcResult<AcpAgentDescriptor> {
    if let Some(found) = discovered.into_iter().find(|a| a.id == agent_id) {
        return Ok(found);
    }
    if agent_id.starts_with("registry:") {
        ensure_public_registry_enabled(user_settings)?;
        if let Ok(guard) = remote_cache.lock()
            && let Some(cached) = guard.get(agent_id)
        {
            return Ok(cached.clone());
        }
    }
    Err(DcError::new(
        DcErrorCode::NotFound,
        format!("ACP agent `{agent_id}` not found in registry"),
    ))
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "acp.list_agents",
            serde_json::json!({}),
        )
        .await;
    }
    let cfg_dir = app_config_dir();
    let effective_ws = workspace_root
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());

    tokio::task::spawn_blocking(move || {
        let trusted = effective_ws.as_deref().is_some_and(is_workspace_trusted);
        discover_agents_with_trust(&cfg_dir, effective_ws.as_deref(), trusted)
    })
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

    ensure_public_registry_enabled(&user_settings)?;

    let effective_url = registry_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(user_settings.registry_url);

    let remote_agents = fetch_public_registry(&effective_url).await?;
    if let Ok(mut cache) = state.acp_remote_registry_cache.lock() {
        for desc in &remote_agents {
            cache.insert(desc.id.clone(), desc.clone());
        }
    }
    Ok(remote_agents)
}

#[tauri::command]
pub async fn acp_start_session(
    session_id: String,
    request: AcpStartSessionRequest,
    on_event: Channel<AcpEvent>,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_acp_start_session(
            &state,
            session_id,
            request.agent_id,
            request.resume_acp_session_id,
            request.extra_env,
            on_event,
        )
        .await;
    }
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;

    let sid = session_id.trim().to_string();
    if sid.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "ACP session_id must not be empty",
        ));
    }
    let ws_root = PathBuf::from(request.workspace_root.trim());
    let cfg_dir = app_config_dir();
    let ws_for_io = ws_root.clone();
    let agent_id = request.agent_id.clone();

    let (agents, user_settings, mcp_servers) = tokio::task::spawn_blocking(move || {
        if !ws_for_io.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "ACP workspace_root must be an existing directory",
                &ws_for_io,
            ));
        }
        let trusted = is_workspace_trusted(&ws_for_io);
        let agents = discover_agents_with_trust(&cfg_dir, Some(&ws_for_io), trusted)?;
        let user_settings = load_user_registry_settings(&cfg_dir)?;
        let mcp_servers = load_mcp_servers_with_trust(&cfg_dir, trusted).unwrap_or_default();
        Ok::<_, DcError>((agents, user_settings, mcp_servers))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))??;

    let agent = resolve_agent_descriptor(
        agents,
        &agent_id,
        &user_settings,
        &state.acp_remote_registry_cache,
    )?;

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
    let ide_mcp_endpoint = live_ide_mcp_endpoint(&state);
    let launch_cfg = AcpSessionLaunchConfig {
        session_id: sid,
        agent,
        workspace_root: ws_root,
        resume_acp_session_id: request.resume_acp_session_id,
        extra_env: request.extra_env,
        mcp_servers,
        ide_mcp_endpoint,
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
    let list = attachments.unwrap_or_default();
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_acp_send_prompt(&state, &session_id, &prompt, &list)
            .await;
    }
    let session_ws = session_workspace_root(&session_id, &state).await;
    require_trusted_workspace_or_active(session_ws.as_deref(), &state)?;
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "acp.cancel_prompt",
            serde_json::json!({ "sessionId": session_id }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        let decision = if cancelled {
            AcpPermissionDecision::Cancelled
        } else if let Some(id) = option_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            crate::remote_routing::require_trusted_remote_session(&state).await?;
            AcpPermissionDecision::Selected { option_id: id }
        } else {
            AcpPermissionDecision::Cancelled
        };
        let resolved: bool = crate::remote_routing::remote_call(
            &state,
            "acp.respond_permission",
            serde_json::json!({
                "sessionId": session_id,
                "requestId": request_id,
                "decision": decision,
            }),
        )
        .await?;
        if resolved {
            state.session_hub.mark_approval_resolved(&session_id).await;
        }
        return Ok(resolved);
    }
    let decision = if cancelled {
        AcpPermissionDecision::Cancelled
    } else if let Some(id) = option_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let session_ws = session_workspace_root(&session_id, &state).await;
        require_trusted_workspace_or_active(session_ws.as_deref(), &state)?;
        AcpPermissionDecision::Selected { option_id: id }
    } else {
        AcpPermissionDecision::Cancelled
    };
    let resolved = state
        .acp_manager
        .respond_permission(&session_id, &request_id, decision)
        .await;
    if resolved {
        state.session_hub.mark_approval_resolved(&session_id).await;
    }
    Ok(resolved)
}

#[tauri::command]
pub async fn acp_set_mode(
    session_id: String,
    mode_id: String,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "acp.set_mode",
            serde_json::json!({ "sessionId": session_id, "modeId": mode_id }),
        )
        .await;
    }
    let session_ws = session_workspace_root(&session_id, &state).await;
    require_trusted_workspace_or_active(session_ws.as_deref(), &state)?;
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "acp.set_config_option",
            serde_json::json!({
                "sessionId": session_id,
                "configId": config_id,
                "value": value,
                "isBoolean": is_boolean,
            }),
        )
        .await;
    }
    let session_ws = session_workspace_root(&session_id, &state).await;
    require_trusted_workspace_or_active(session_ws.as_deref(), &state)?;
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "acp.stop_session",
            serde_json::json!({ "sessionId": session_id }),
        )
        .await;
    }
    Ok(state.acp_manager.stop_session(&session_id).await)
}

pub(crate) fn live_ide_mcp_endpoint(state: &BackendState) -> Option<IdeMcpServerEndpoint> {
    state
        .ide_mcp_server
        .running_endpoint_and_token()
        .map(|(url, token)| {
            let mut headers = std::collections::BTreeMap::new();
            headers.insert("Authorization".to_string(), format!("Bearer {token}"));
            IdeMcpServerEndpoint::Http {
                name: "Dev Commander IDE".to_string(),
                url,
                headers,
            }
        })
}

#[tauri::command]
pub async fn acp_restart_session(
    session_id: String,
    on_event: Channel<AcpEvent>,
    state: State<'_, BackendState>,
) -> DcResult<AcpSessionInfo> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_dev_routing::remote_acp_restart_session(&state, session_id, on_event)
            .await;
    }
    let session_ws = session_workspace_root(&session_id, &state).await;
    require_trusted_workspace_or_active(session_ws.as_deref(), &state)?;
    let host: Arc<dyn AcpHost> =
        if let Some(source_ws) = state.session_hub.source_workspace_for_session(&session_id) {
            Arc::new(
                crate::session_commands::WorktreeAwareIdeAcpHost::from_state(
                    PathBuf::from(source_ws),
                    &state,
                ),
            )
        } else {
            Arc::new(IdeAcpHost::from_state(&state))
        };
    let fresh_endpoint = live_ide_mcp_endpoint(&state);
    let (info, rx) = state
        .acp_manager
        .restart_session_with_ide_mcp(&session_id, host, fresh_endpoint, true)
        .await?;
    spawn_event_relay(rx, on_event);
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_acp::{AcpAgentSource, handle_read_text_file, handle_write_text_file};
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    #[test]
    fn on_file_written_synchronizes_open_editor_buffer_and_clears_dirty_flag() {
        let dir = TempDir::new().expect("tempdir");
        let file_path = dir.path().join("math.ts");
        std::fs::write(&file_path, "export const v = 1;\n").expect("write");
        let canon = std::fs::canonicalize(&file_path).expect("canon");

        let state = BackendState::default();
        let doc = Document::from_text("export const v = 1;\n").with_path(&canon);
        let mut session = EditorSession::from_document(doc);
        session.insert_text("// unsaved\n");
        assert!(session.document().is_dirty());
        state
            .editors
            .insert("buf-1".to_string(), session)
            .expect("insert");

        struct AlwaysTrustedIdeHost(IdeAcpHost);
        impl AcpHost for AlwaysTrustedIdeHost {
            fn is_workspace_trusted(&self, _ws: &Path) -> bool {
                true
            }
            fn read_open_buffer(&self, canonical_path: &Path) -> Option<String> {
                self.0.read_open_buffer(canonical_path)
            }
            fn on_file_written(&self, canonical_path: &Path, new_content: &str) {
                self.0.on_file_written(canonical_path, new_content);
            }
            fn pty_manager(&self) -> Arc<PtyManager> {
                self.0.pty_manager()
            }
            fn request_permission<'a>(
                &'a self,
                req: AcpPermissionRequestDto,
            ) -> HostFuture<'a, AcpPermissionDecision> {
                self.0.request_permission(req)
            }
        }

        let host = AlwaysTrustedIdeHost(IdeAcpHost::from_state(&state));

        // 1. Before write: fs/read_text_file reads the unsaved buffer
        let before =
            handle_read_text_file(&host, dir.path(), &file_path, None, None).expect("read before");
        assert!(before.contains("unsaved"));

        // 2. fs/write_text_file writes disk AND updates open EditorSession cleanly
        let diff =
            handle_write_text_file(&host, dir.path(), &file_path, "export const v = 2;\n", None)
                .expect("write");
        assert!(diff.applied_to_disk);
        assert!(diff.existed_before);
        assert!(!diff.hunks.is_empty());

        // 3. Subsequent fs/read_text_file sees the NEW content, and open buffer is clean!
        let after =
            handle_read_text_file(&host, dir.path(), &file_path, None, None).expect("read after");
        assert_eq!(after, "export const v = 2;\n");
        let handle = state.editors.get("buf-1").expect("buf-1");
        let buf = handle.lock().expect("lock");
        assert_eq!(buf.document().text(), "export const v = 2;\n");
        assert!(!buf.document().is_dirty(), "reloaded buffer must be clean");
    }

    #[test]
    fn disabled_public_registry_blocks_custom_urls_and_remote_cache_resolution() {
        let mut settings = AcpRegistrySettings::default();
        assert!(!settings.public_registry_enabled);
        let err = ensure_public_registry_enabled(&settings).expect_err("must block when disabled");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        let cache = StdMutex::new(HashMap::new());
        let remote_desc = AcpAgentDescriptor {
            id: "registry:acme".to_string(),
            name: "Acme ACP".to_string(),
            description: "Remote agent".to_string(),
            version: Some("1.0.0".to_string()),
            source: AcpAgentSource::RemoteRegistry,
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@acme/acp".to_string()],
            env: BTreeMap::new(),
            installed: false,
            available: true,
            resolved_binary: Some("/usr/local/bin/npx".to_string()),
            install_hint: "npx -y @acme/acp".to_string(),
            homepage: None,
            requires_runtime: Some("npx".to_string()),
            runtime_available: true,
            requires_workspace_trust: true,
        };
        cache
            .lock()
            .expect("lock")
            .insert(remote_desc.id.clone(), remote_desc.clone());

        // Disabled -> remote cache entry is blocked
        let blocked = resolve_agent_descriptor(Vec::new(), "registry:acme", &settings, &cache)
            .expect_err("blocked when public registry disabled");
        assert_eq!(blocked.code, DcErrorCode::PermissionDenied);

        // Enabled -> remote cache entry resolves cleanly so it can be launched
        settings.public_registry_enabled = true;
        let resolved = resolve_agent_descriptor(Vec::new(), "registry:acme", &settings, &cache)
            .expect("resolved when enabled");
        assert_eq!(resolved.id, "registry:acme");
        assert_eq!(resolved.command, "npx");
    }
}
