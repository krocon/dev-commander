//! Tauri IPC commands for Prompt 028 Live Share:
//! - Encrypted multi-mode Host & Guest sessions (`Localhost`, `Lan` + TLS, self-hosted `Relay`)
//! - Rust-to-Rust CRDT <-> `dc-editor-core` Rope sync (NO `collab_send_ops` IPC!)
//! - Host-authoritative roles, `.dccollabignore`, shared terminal, and read-only shared Agent sessions
//! - `ts-rs` type declarations & golden IPC contract fixtures

use crate::collab_bridge::{
    IdeCollabGuestCallbacks, IdeCollabHostCallbacks, update_host_editor_buffers_after_rename,
};
use crate::collab_hooks::{
    build_shared_agent_snapshot, ensure_agent_hub_watcher, share_all_open_host_buffers,
};
use crate::commands::BackendState;
use crate::editor_commands::{
    BufferSummaryDto, schedule_derived_and_reparse, summarize_session, title_for_path,
};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_collab::{
    CollabConnectionMode, CollabEncryptedClient, CollabEncryptedHost, CollabGuestJoinConfig,
    CollabHostStartConfig, CollabParticipant, CollabSearchHitDto, CollabSessionEvent,
    CollabSessionSnapshot, CollabSharedAgentSession, CollabSharedFileInfo,
    CollabSharedTerminalInfo, CollabTlsClientConfig, NetworkInterfaceInfo, ParticipantPermissions,
    ParticipantRole, SpotlightTarget, is_loopback_host, list_network_interfaces,
    normalize_rel_path, validate_collab_ws_url,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, SearchScope, WorkspaceSearchOptions, list_workspace_files,
    search_workspace,
};
use dc_editor_core::{Document, EditorSession, LanguageId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Background collab task failed: {err}"),
    )
}

fn lock_err() -> DcError {
    DcError::new(DcErrorCode::Internal, "Backend editor lock poisoned")
}

// ---------------------------------------------------------------------------
// Typed IPC Request / Response DTOs (ts-rs exported)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabHostStartRequest {
    pub host_name: String,
    #[serde(default)]
    pub mode: CollabConnectionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bind_interface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub relay_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub relay_auth_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_cert_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_key_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_ca_cert_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pinned_relay_cert_sha256: Option<String>,
    #[serde(default)]
    pub enable_ephemeral_lan_tls: Option<bool>,
    #[serde(default)]
    pub ignore_patterns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabHostStartResult {
    pub mode: CollabConnectionMode,
    pub endpoint_url: String,
    pub room_id: String,
    pub invite_link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_fingerprint: Option<String>,
    pub snapshot: CollabSessionSnapshot,
    pub shared_files: Vec<CollabSharedFileInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabGuestJoinRequest {
    pub invite_link: String,
    pub guest_name: String,
    pub fingerprint: String,
    pub requested_role: ParticipantRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub relay_auth_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_ca_cert_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabGuestJoinResult {
    pub request_id: String,
    pub room_id: String,
    pub mode: CollabConnectionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSessionStateDto {
    pub role: String,
    pub local_participant_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mode: Option<CollabConnectionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub endpoint_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub invite_link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tls_fingerprint: Option<String>,
    pub snapshot: CollabSessionSnapshot,
    pub shared_files: Vec<CollabSharedFileInfo>,
    pub shared_terminals: Vec<CollabSharedTerminalInfo>,
    pub shared_agents: Vec<CollabSharedAgentSession>,
}

// ---------------------------------------------------------------------------
// Network Interface Discovery & Host Lifecycle
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_list_network_interfaces() -> DcResult<Vec<NetworkInterfaceInfo>> {
    tokio::task::spawn_blocking(list_network_interfaces)
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn collab_host_start(
    request: CollabHostStartRequest,
    on_event: Channel<CollabSessionEvent>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabHostStartResult> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;

    let resolved_root = request
        .workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());

    let callbacks = Arc::new(IdeCollabHostCallbacks {
        editors: Arc::clone(&state.editors),
        derived_hub: Arc::clone(&state.derived_hub),
        editor_titles: Arc::clone(&state.editor_titles),
        lsp: Arc::clone(&state.lsp),
        pty: Arc::clone(&state.pty),
        maps: Arc::clone(&state.collab_registry.maps),
        workspace_root: resolved_root.clone(),
    });

    if request.mode == CollabConnectionMode::Relay
        && let Some(ref url) = request.relay_url
        && !url.trim().is_empty()
    {
        validate_collab_ws_url(url)?;
    }
    let has_explicit_tls = request
        .tls_cert_path
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        && request
            .tls_key_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let lan_non_loopback = request.mode == CollabConnectionMode::Lan
        && request
            .bind_interface
            .as_deref()
            .is_some_and(|ip| !is_loopback_host(ip));
    if lan_non_loopback && !has_explicit_tls && request.enable_ephemeral_lan_tls == Some(false) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Unencrypted LAN mode is forbidden on non-loopback interfaces; TLS is mandatory",
        ));
    }

    let cfg = CollabHostStartConfig {
        host_name: request.host_name,
        mode: request.mode,
        bind_interface: request.bind_interface,
        relay_url: request.relay_url,
        relay_auth_token: request.relay_auth_token,
        tls_cert_path: request
            .tls_cert_path
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from),
        tls_key_path: request
            .tls_key_path
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from),
        enable_ephemeral_lan_tls: if lan_non_loopback {
            true
        } else {
            request.enable_ephemeral_lan_tls.unwrap_or(true)
        },
        relay_tls_config: CollabTlsClientConfig {
            ca_cert_path: request
                .tls_ca_cert_path
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from),
            pinned_cert_sha256: request.pinned_relay_cert_sha256,
        },
        workspace_root: resolved_root.clone(),
        extra_ignore_patterns: request.ignore_patterns,
    };

    let host = Arc::new(CollabEncryptedHost::start(cfg, callbacks).await?);
    let mut rx = host.subscribe_events();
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

    state
        .collab_registry
        .set_host(Arc::clone(&host), resolved_root)?;
    share_all_open_host_buffers(&state, Arc::clone(&host)).await;

    let snapshot = host.snapshot()?;
    let shared_files = host.shared_files()?;
    Ok(CollabHostStartResult {
        mode: host.mode(),
        endpoint_url: host.endpoint_url().to_string(),
        room_id: host.room_id().to_string(),
        invite_link: host.invite_link().to_string(),
        tls_fingerprint: host.tls_fingerprint().map(str::to_string),
        snapshot,
        shared_files,
    })
}

#[tauri::command]
pub async fn collab_host_stop(state: tauri::State<'_, BackendState>) -> DcResult<()> {
    state.collab_registry.clear_host()
}

#[tauri::command]
pub async fn collab_get_snapshot(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Option<CollabSessionStateDto>> {
    if let Ok(host) = state.collab_registry.current_host() {
        return Ok(Some(CollabSessionStateDto {
            role: "host".to_string(),
            local_participant_id: "host".to_string(),
            mode: Some(host.mode()),
            endpoint_url: Some(host.endpoint_url().to_string()),
            invite_link: Some(host.invite_link().to_string()),
            tls_fingerprint: host.tls_fingerprint().map(str::to_string),
            snapshot: host.snapshot()?,
            shared_files: host.shared_files()?,
            shared_terminals: host.shared_terminals()?,
            shared_agents: host.shared_agents()?,
        }));
    }
    if let Ok(guest) = state.collab_registry.current_guest()
        && let Some(snapshot) = guest.snapshot()
    {
        let local_id = guest
            .participant()
            .map(|p| p.id)
            .unwrap_or_else(|| "pending".to_string());
        return Ok(Some(CollabSessionStateDto {
            role: "guest".to_string(),
            local_participant_id: local_id,
            mode: None,
            endpoint_url: None,
            invite_link: None,
            tls_fingerprint: None,
            snapshot,
            shared_files: guest.shared_files(),
            shared_terminals: guest.shared_terminals(),
            shared_agents: guest.shared_agents(),
        }));
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Host Moderation, Roles, Chat, Presence & Ignore Policy
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_share_file(
    file_path: String,
    initial_text: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    let collab = Arc::clone(&state.collab_registry);
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let rel = collab
            .resolve_host_rel_path(Path::new(&file_path))
            .unwrap_or_else(|| normalize_rel_path(&file_path));
        let (text, dirty) = if let Some(explicit) = initial_text {
            (explicit, false)
        } else {
            let (_, confined_opt) = host.path_guard()?.validate_read_path(&rel)?;
            let root_opt = collab.workspace_root();
            let mut open_found = None;
            for (_, handle) in editors.snapshot_handles() {
                if let Ok(s) = handle.lock()
                    && let Some(p) = s.document().path()
                {
                    let matches = root_opt
                        .as_ref()
                        .and_then(|r| p.strip_prefix(r).ok())
                        .is_some_and(|sub| normalize_rel_path(&sub.to_string_lossy()) == rel);
                    if matches {
                        open_found = Some((s.text(), s.is_dirty()));
                        break;
                    }
                }
            }
            if let Some(found) = open_found {
                found
            } else {
                let Some(abs) = confined_opt else {
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "File not open and no host workspace root configured",
                        &rel,
                    ));
                };
                let content =
                    std::fs::read_to_string(&abs).map_err(|err| DcError::from_io(err, &abs))?;
                (content, false)
            }
        };
        host.share_file_from_rope(&rel, &text, dirty)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_approve_guest(
    request_id: String,
    role: ParticipantRole,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    tokio::task::spawn_blocking(move || host.approve_guest(&request_id, role, None))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_reject_guest(
    request_id: String,
    reason: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    host.reject_guest(
        &request_id,
        reason.as_deref().unwrap_or("Join request rejected by host"),
    )
}

#[tauri::command]
pub async fn collab_set_participant_role(
    participant_id: String,
    role: ParticipantRole,
    can_run_terminal: Option<bool>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    let custom = can_run_terminal.map(|allow_term| {
        let mut perms = ParticipantPermissions::for_role(role);
        perms.can_run_terminal = allow_term;
        perms
    });
    host.set_participant_role(&participant_id, role, custom)
}

#[tauri::command]
pub async fn collab_kick_participant(
    participant_id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    host.kick_participant(&participant_id)
}

#[tauri::command]
pub async fn collab_send_chat(
    text: String,
    code_ref: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    if let Ok(host) = state.collab_registry.current_host() {
        let _ = host.host_send_chat(text, code_ref)?;
        return Ok(());
    }
    let guest = state.collab_registry.current_guest()?;
    guest.send_chat(text, code_ref)
}

#[tauri::command]
pub async fn collab_update_presence(
    file_path: String,
    line: u32,
    column: u32,
    selection_end_line: Option<u32>,
    selection_end_col: Option<u32>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    if let Ok(host) = state.collab_registry.current_host() {
        let collab = Arc::clone(&state.collab_registry);
        return tokio::task::spawn_blocking(move || {
            let rel = collab
                .resolve_host_rel_path(Path::new(&file_path))
                .unwrap_or_else(|| normalize_rel_path(&file_path));
            host.host_update_presence(rel, line, column, selection_end_line, selection_end_col)
        })
        .await
        .map_err(join_err)?;
    }
    let guest = state.collab_registry.current_guest()?;
    guest.send_presence(
        normalize_rel_path(&file_path),
        line,
        column,
        selection_end_line,
        selection_end_col,
    )
}

#[tauri::command]
pub async fn collab_spotlight_all(
    file_path: String,
    line: u32,
    column: u32,
    state: tauri::State<'_, BackendState>,
) -> DcResult<SpotlightTarget> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    let collab = Arc::clone(&state.collab_registry);
    tokio::task::spawn_blocking(move || {
        let rel = collab
            .resolve_host_rel_path(Path::new(&file_path))
            .unwrap_or_else(|| normalize_rel_path(&file_path));
        host.host_spotlight(&rel, line, column)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_update_ignore_pattern(
    pattern: String,
    remove: bool,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    tokio::task::spawn_blocking(move || {
        if remove {
            host.remove_ignore_pattern(&pattern)
        } else {
            host.add_ignore_pattern(pattern)
        }
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Guest Join / Leave
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_guest_join(
    request: CollabGuestJoinRequest,
    on_event: Channel<CollabSessionEvent>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabGuestJoinResult> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;

    let cfg = CollabGuestJoinConfig::from_invite_link(
        &request.invite_link,
        request.guest_name,
        request.fingerprint,
        request.requested_role,
        request.relay_auth_token,
        request
            .tls_ca_cert_path
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from),
    )?;
    let room_id = cfg.room_id.clone();
    let conn_mode = match cfg.mode {
        dc_collab::CollabInviteMode::Direct => CollabConnectionMode::Lan,
        dc_collab::CollabInviteMode::Relay => CollabConnectionMode::Relay,
    };

    let callbacks = Arc::new(IdeCollabGuestCallbacks {
        editors: Arc::clone(&state.editors),
        derived_hub: Arc::clone(&state.derived_hub),
        editor_titles: Arc::clone(&state.editor_titles),
        maps: Arc::clone(&state.collab_registry.maps),
    });

    let (client, request_id) =
        CollabEncryptedClient::connect_and_request_join(cfg, callbacks).await?;
    let client = Arc::new(client);
    let mut rx = client.subscribe_events();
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

    state.collab_registry.set_guest(client)?;
    Ok(CollabGuestJoinResult {
        request_id,
        room_id,
        mode: conn_mode,
    })
}

#[tauri::command]
pub async fn collab_guest_leave(state: tauri::State<'_, BackendState>) -> DcResult<()> {
    state.collab_registry.clear_guest()
}

// ---------------------------------------------------------------------------
// Shared Workspace Files, Search & Rename (Host-Authoritative!)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_open_shared_file(
    file_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    require_trusted_workspace_or_active(None, &state)?;
    let norm = normalize_rel_path(&file_path);

    if let Ok(guest) = state.collab_registry.current_guest() {
        let existing_id = state
            .collab_registry
            .maps
            .lock()
            .ok()
            .and_then(|m| m.rel_to_buffers.get(&norm).and_then(|v| v.first().cloned()));
        if let Some(buf_id) = existing_id
            && state.editors.get(&buf_id).is_some()
        {
            let title = state
                .editor_titles
                .lock()
                .ok()
                .and_then(|t| t.get(&buf_id).cloned())
                .unwrap_or_else(|| title_for_path(Path::new(&norm)));
            return state
                .editors
                .with_session(&buf_id, |s| Ok(summarize_session(&buf_id, &title, s)));
        }

        let (text, _dirty) = guest.request_open_file(&norm).await?;
        let read_only = guest
            .participant()
            .map(|p| p.role == ParticipantRole::ReadOnly || !p.permissions.can_edit)
            .unwrap_or(true);
        let buffer_id = state.next_buffer_id();
        let editors = Arc::clone(&state.editors);
        let order = Arc::clone(&state.editor_order);
        let titles = Arc::clone(&state.editor_titles);
        let derived_hub = Arc::clone(&state.derived_hub);
        let norm_for_task = norm.clone();
        let buf_for_task = buffer_id.clone();

        let summary = tokio::task::spawn_blocking(move || {
            let pb = PathBuf::from(&norm_for_task);
            let doc = Document::from_text(&text).with_path(pb.clone());
            let mut session = EditorSession::from_document(doc);
            session.set_language(LanguageId::from_path(&pb));
            session.set_read_only(read_only);
            let _ = session.drain_pending_changes();
            let title = title_for_path(&pb);
            let summary = summarize_session(&buf_for_task, &title, &session);
            editors.insert(buf_for_task.clone(), session)?;
            order
                .lock()
                .map_err(|_| lock_err())?
                .push(buf_for_task.clone());
            titles
                .lock()
                .map_err(|_| lock_err())?
                .insert(buf_for_task, title);
            Ok::<_, DcError>(summary)
        })
        .await
        .map_err(join_err)??;

        state.collab_registry.bind_buffer(&buffer_id, &norm, true);
        schedule_derived_and_reparse(Arc::clone(&state.editors), derived_hub, buffer_id, true);
        return Ok(summary);
    }

    let host = state.collab_registry.current_host()?;
    let guard = host.path_guard()?;
    let norm_for_val = norm.clone();
    let (validated_rel, confined_opt) =
        tokio::task::spawn_blocking(move || guard.validate_read_path(&norm_for_val))
            .await
            .map_err(join_err)??;
    let Some(abs_path) = confined_opt else {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Host has no workspace root bound",
            &validated_rel,
        ));
    };
    let summary = crate::editor_commands::editor_open_file(
        abs_path.to_string_lossy().into_owned(),
        None,
        Some(true),
        state.clone(),
    )
    .await?;
    state
        .collab_registry
        .bind_buffer(&summary.id, &validated_rel, false);
    Ok(summary)
}

#[tauri::command]
pub async fn collab_list_shared_workspace_files(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(None, &state)?;
    if let Ok(guest) = state.collab_registry.current_guest() {
        return guest.request_list_files().await;
    }
    let host = state.collab_registry.current_host()?;
    let guard = host.path_guard()?;
    let Some(root) = guard.workspace_root().map(Path::to_path_buf) else {
        return Ok(host
            .shared_files()?
            .into_iter()
            .map(|f| f.rel_path)
            .collect());
    };
    tokio::task::spawn_blocking(move || {
        let entries = list_workspace_files(&root, "", 2000)?;
        let mut out: Vec<String> = entries
            .into_iter()
            .filter_map(|e| guard.validate_read_path(&e.rel_path).ok().map(|(n, _)| n))
            .collect();
        out.sort();
        out.dedup();
        Ok(out)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_search_shared_workspace(
    query: String,
    case_sensitive: Option<bool>,
    regex: Option<bool>,
    max_results: Option<usize>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<CollabSearchHitDto>> {
    require_trusted_workspace_or_active(None, &state)?;
    let cs = case_sensitive.unwrap_or(false);
    let rx = regex.unwrap_or(false);
    let max_res = max_results.unwrap_or(100).clamp(1, 500);
    if let Ok(guest) = state.collab_registry.current_guest() {
        return guest.request_search(&query, cs, rx, max_res).await;
    }
    let host = state.collab_registry.current_host()?;
    let guard = host.path_guard()?;
    let Some(root) = guard.workspace_root().map(Path::to_path_buf) else {
        return Ok(Vec::new());
    };
    tokio::task::spawn_blocking(move || {
        let opts = WorkspaceSearchOptions {
            query,
            case_sensitive: cs,
            whole_word: false,
            regex: rx,
            file_masks: Vec::new(),
            scope: SearchScope::Project,
            max_results: max_res,
        };
        let hits = std::sync::Mutex::new(Vec::new());
        search_workspace(&root, &opts, None, |hit| {
            if guard.validate_read_path(&hit.rel_path).is_ok()
                && let Ok(mut g) = hits.lock()
            {
                g.push(CollabSearchHitDto {
                    file_path: normalize_rel_path(&hit.rel_path),
                    line_number: hit.line_number,
                    column: hit.column,
                    line_text: hit.line_text,
                });
            }
        })?;
        Ok(hits.into_inner().unwrap_or_default())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_rename_shared_file(
    old_path: String,
    new_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    if let Ok(guest) = state.collab_registry.current_guest() {
        return guest.request_rename_file(&old_path, &new_path).await;
    }
    let host = state.collab_registry.current_host()?;
    let guard = host.path_guard()?;
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let maps = Arc::clone(&state.collab_registry.maps);
    tokio::task::spawn_blocking(move || {
        let (old_norm, old_abs_opt) = guard.validate_read_path(&old_path)?;
        let (new_norm, new_abs_opt) = guard.validate_read_path(&new_path)?;
        let (Some(old_abs), Some(new_abs)) = (old_abs_opt, new_abs_opt) else {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Host has no workspace root bound",
            ));
        };
        require_trusted_workspace(&old_abs)?;
        require_trusted_workspace(&new_abs)?;
        dc_core::rename_entry(&old_abs, &new_abs)?;
        host.host_notify_file_renamed(&old_norm, &new_norm)?;
        update_host_editor_buffers_after_rename(
            &old_norm, &new_norm, &new_abs, &editors, &titles, &lsp, &maps,
        );
        Ok(())
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Shared Terminal & Shared Agent Sessions (Host-Authoritative!)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_share_terminal(
    terminal_id: String,
    title: String,
    shared: bool,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    host.share_terminal(&terminal_id, &title, shared)
}

#[tauri::command]
pub async fn collab_set_terminal_write(
    participant_id: String,
    can_write: bool,
    terminal_id: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    require_trusted_workspace_or_active(None, &state)?;
    let host = state.collab_registry.current_host()?;
    if let Some(tid) = terminal_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        host.set_terminal_write_access(&participant_id, tid, can_write)
    } else {
        host.set_terminal_write(&participant_id, can_write)
    }
}

#[tauri::command]
pub async fn collab_terminal_write(
    terminal_id: String,
    data: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    if let Ok(guest) = state.collab_registry.current_guest() {
        return guest.send_terminal_write(&terminal_id, &data).await;
    }
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.write_input(&terminal_id, data.as_bytes()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn collab_share_agent_session(
    session_id: String,
    shared: bool,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<CollabSharedAgentSession>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let host = state.collab_registry.current_host()?;
    let root = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.collab_registry.workspace_root())
        .or_else(|| state.active_workspace_root())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidPath,
                "No workspace root available to share Agent Session",
            )
        })?;

    state.collab_registry.set_agent_shared(&session_id, shared);
    if shared {
        let root_clone = root.clone();
        let sid_clone = session_id.clone();
        let host_clone = Arc::clone(&host);
        let collab_clone = Arc::clone(&state.collab_registry);
        tokio::task::spawn_blocking(move || {
            let snap = build_shared_agent_snapshot(&root_clone, &sid_clone)?;
            if collab_clone.is_agent_session_shared(&sid_clone) {
                host_clone.upsert_shared_agent_session(snap, true)?;
            }
            Ok::<(), DcError>(())
        })
        .await
        .map_err(join_err)??;
        ensure_agent_hub_watcher(&state, root, Arc::clone(&host));
    } else {
        host.upsert_shared_agent_session(
            CollabSharedAgentSession {
                session_id,
                title: String::new(),
                engine: String::new(),
                status: String::new(),
                pending_approvals_count: 0,
                host_approval_only: true,
                transcript: Vec::new(),
                diffs: Vec::new(),
                updated_at_ms: 0,
            },
            false,
        )?;
        if !state.collab_registry.has_any_shared_agent_sessions() {
            state.collab_registry.stop_agent_watch_task();
        }
    }
    host.shared_agents()
}

#[tauri::command]
pub async fn collab_list_shared_agent_sessions(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<CollabSharedAgentSession>> {
    if let Ok(host) = state.collab_registry.current_host() {
        return host.shared_agents();
    }
    if let Ok(guest) = state.collab_registry.current_guest() {
        return Ok(guest.shared_agents());
    }
    Ok(Vec::new())
}
