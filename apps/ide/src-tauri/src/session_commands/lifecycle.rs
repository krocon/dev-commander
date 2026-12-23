use super::provisioning::{provision_session_record, spawn_managed_session_turn};
use super::runtime::{
    hub_store_dir, join_err, now_epoch_ms, persist_and_emit, refresh_session_diff_stats,
};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_ai::{
    AgentSessionGlobalSettings, AgentSessionHubEvent, AgentSessionKind, CreateAgentSessionRequest,
    ManagedAgentSession, ManagedSessionStatus, ManagedSessionSummary, MultiSessionStore,
    SessionIsolationMode, StartMultiAgentRequest, WorktreeDeletionReport, remove_session_worktree,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

#[tauri::command]
pub async fn agent_session_get_settings() -> DcResult<AgentSessionGlobalSettings> {
    let dir = hub_store_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).load_settings())
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_save_settings(
    settings: AgentSessionGlobalSettings,
    state: State<'_, BackendState>,
) -> DcResult<AgentSessionGlobalSettings> {
    require_trusted_workspace_or_active(None, &state)?;
    let dir = hub_store_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).save_settings(&settings))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_list(
    workspace_root: String,
    include_archived: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ManagedSessionSummary>> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let active_ids = state.session_hub.active_ids();
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(workspace_root);
    let inc = include_archived.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        MultiSessionStore::new(dir).list_sessions(&ws, inc, &active_ids)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_get(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let active_ids = state.session_hub.active_ids();
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let _ = store.recover_interrupted_sessions(&ws, &active_ids);
        let mut sess = store.load_session(&ws, &session_id)?;
        refresh_session_diff_stats(&mut sess);
        Ok(sess)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_subscribe_events(
    on_event: Channel<AgentSessionHubEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let mut rx = state.session_hub.subscribe();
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
pub async fn agent_session_create_and_start(
    request: CreateAgentSessionRequest,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;

    // Atomically check limits & reserve a concurrency slot BEFORE provisioning a worktree
    // so concurrent starts cannot race past `max_concurrent_sessions` or leave orphan worktrees.
    let config_dir = app_config_dir();
    let should_start = request.auto_start && !request.prompt.trim().is_empty();
    let reserved_slot = if should_start {
        let store = MultiSessionStore::new(hub_store_dir(&config_dir));
        let mut guards = state
            .session_hub
            .reserve_run_slots(store, PathBuf::from(&request.workspace_root), None, 1)
            .await?;
        guards.pop()
    } else {
        None
    };

    let initial_prompt = request.prompt.clone();
    let session = provision_session_record(request, config_dir).await?;
    state
        .session_hub
        .emit(AgentSessionHubEvent::SessionUpdated {
            session: Box::new(ManagedSessionSummary::from(&session)),
        });

    if should_start {
        spawn_managed_session_turn(&state, session, initial_prompt, false, reserved_slot).await
    } else {
        Ok(session)
    }
}

#[tauri::command]
pub async fn agent_session_start_multi(
    request: StartMultiAgentRequest,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ManagedAgentSession>> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;
    if request.targets.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "At least one agent target is required for multi-agent execution",
        ));
    }

    let config_dir = app_config_dir();
    let count = request.targets.len();
    let store = MultiSessionStore::new(hub_store_dir(&config_dir));
    let mut reserved_slots = state
        .session_hub
        .reserve_run_slots(store, PathBuf::from(&request.workspace_root), None, count)
        .await?;

    let group_id = format!("cmp-{}", now_epoch_ms());
    let mut created = Vec::with_capacity(count);

    for (idx, target) in request.targets.into_iter().enumerate() {
        let slot = reserved_slots.pop();
        let target_label = target
            .agent_label
            .clone()
            .unwrap_or_else(|| target.agent_id.clone());
        let create_req = CreateAgentSessionRequest {
            workspace_root: request.workspace_root.clone(),
            title: format!("{} [{} #{}]", request.title.trim(), target_label, idx + 1),
            prompt: request.prompt.clone(),
            agent_kind: target.agent_kind,
            agent_id: target.agent_id,
            agent_label: Some(target_label),
            provider_id: target.provider_id,
            model: target.model,
            isolation: SessionIsolationMode::Worktree,
            worktree_base_policy: request.worktree_base_policy,
            mode: request.mode,
            approval_policy: request.approval_policy,
            budget: None,
            setup_command_override: None,
            copy_ignored_files_override: None,
            gate_config: request.gate_config.clone(),
            comparison_group_id: Some(group_id.clone()),
            entry_source: request.entry_source.clone(),
            auto_start: true,
        };
        let sess = provision_session_record(create_req, config_dir.clone()).await?;
        let started =
            spawn_managed_session_turn(&state, sess, request.prompt.clone(), false, slot).await?;
        created.push(started);
    }

    Ok(created)
}

#[tauri::command]
pub async fn agent_session_send_prompt(
    workspace_root: String,
    session_id: String,
    prompt: String,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let trimmed = prompt.trim().to_string();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Prompt must not be empty",
        ));
    }
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let sid = session_id.clone();
    let session =
        tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).load_session(&ws, &sid))
            .await
            .map_err(join_err)??;

    spawn_managed_session_turn(&state, session, trimmed, true, None).await
}

#[tauri::command]
pub async fn agent_session_stop(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    if let Some(run) = state.session_hub.remove_active_run(&session_id) {
        run.cancel.cancel();
        if run.agent_kind == AgentSessionKind::Acp {
            let _ = state.acp_manager.cancel_prompt(&session_id).await;
        }
    }
    if let Some(ctrl) = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
    {
        ctrl.cancel.cancel();
    }

    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        if sess.status.is_active_run() || sess.pending_approval.is_some() {
            sess.status = ManagedSessionStatus::Cancelled;
            sess.status_detail = Some("Stopped by user".to_string());
            sess.pending_approval = None;
            sess.finished_at_ms = Some(now_epoch_ms());
            persist_and_emit(&store, &hub, &mut sess);
        }
        Ok(sess)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_resume(
    workspace_root: String,
    session_id: String,
    prompt: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let sid = session_id.clone();
    let session =
        tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).load_session(&ws, &sid))
            .await
            .map_err(join_err)??;

    let follow_up = prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            format!(
                "Resume the interrupted task and complete any remaining work: {}",
                session.initial_prompt
            )
        });

    spawn_managed_session_turn(&state, session, follow_up, true, None).await
}

#[tauri::command]
pub async fn agent_session_duplicate(
    workspace_root: String,
    session_id: String,
    auto_start: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let config_dir = app_config_dir();
    let dir = hub_store_dir(&config_dir);
    let ws = PathBuf::from(&workspace_root);
    let sid = session_id.clone();
    let dir_load = dir.clone();
    let ws_load = ws.clone();
    let orig = tokio::task::spawn_blocking(move || {
        MultiSessionStore::new(dir_load).load_session(&ws_load, &sid)
    })
    .await
    .map_err(join_err)??;

    let should_start = auto_start.unwrap_or(false) && !orig.initial_prompt.trim().is_empty();
    let reserved_slot = if should_start {
        let mut guards = state
            .session_hub
            .reserve_run_slots(
                MultiSessionStore::new(dir),
                PathBuf::from(&orig.workspace_root),
                None,
                1,
            )
            .await?;
        guards.pop()
    } else {
        None
    };

    let req = CreateAgentSessionRequest {
        workspace_root: orig.workspace_root,
        title: format!("{} (Copy)", orig.title),
        prompt: orig.initial_prompt.clone(),
        agent_kind: orig.agent_kind,
        agent_id: orig.agent_id,
        agent_label: Some(orig.agent_label),
        provider_id: orig.provider_id,
        model: orig.model,
        isolation: orig.isolation,
        worktree_base_policy: orig.worktree_base_policy,
        mode: orig.mode,
        approval_policy: orig.approval_policy,
        budget: Some(orig.budget_config),
        setup_command_override: None,
        copy_ignored_files_override: None,
        gate_config: Some(orig.gate_config),
        comparison_group_id: orig.comparison_group_id,
        entry_source: Some("duplicate".to_string()),
        auto_start: should_start,
    };
    let prompt = req.prompt.clone();
    let dup = provision_session_record(req, config_dir).await?;
    state
        .session_hub
        .emit(AgentSessionHubEvent::SessionUpdated {
            session: Box::new(ManagedSessionSummary::from(&dup)),
        });
    if should_start {
        spawn_managed_session_turn(&state, dup, prompt, false, reserved_slot).await
    } else {
        Ok(dup)
    }
}

#[tauri::command]
pub async fn agent_session_archive(
    workspace_root: String,
    session_id: String,
    archived: bool,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        sess.archived = archived;
        if archived {
            sess.status = ManagedSessionStatus::Archived;
        } else if sess.status == ManagedSessionStatus::Archived {
            sess.status = ManagedSessionStatus::Completed;
        }
        persist_and_emit(&store, &hub, &mut sess);
        Ok(sess)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_delete_worktree(
    workspace_root: String,
    session_id: String,
    delete_branch: bool,
    force: bool,
    state: State<'_, BackendState>,
) -> DcResult<WorktreeDeletionReport> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;

    // Stop any running process inside this worktree before removal (only if force or clean).
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let sid_load = session_id.clone();
    let dir_load = dir.clone();
    let ws_load = ws.clone();
    let session = tokio::task::spawn_blocking(move || {
        MultiSessionStore::new(dir_load).load_session(&ws_load, &sid_load)
    })
    .await
    .map_err(join_err)??;

    let Some(wt_path_str) = session.worktree_path.clone() else {
        return Ok(WorktreeDeletionReport {
            removed: false,
            requires_force: false,
            unmerged_commits: 0,
            dirty_files: 0,
            branch_deleted: false,
            worktree_path: None,
            message: "Session does not have an isolated worktree.".to_string(),
        });
    };

    let is_active =
        state.session_hub.is_session_active(&session_id) || session.status.is_active_run();
    if is_active && !force {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Worktree deletion blocked: session is still running/awaiting approval. Stop the session first or confirm with force=true.",
            Path::new(&wt_path_str),
        ));
    }

    // Stop any running background task / built-in agent / ACP subprocess before removing the worktree.
    if is_active || force {
        if let Some(run) = state.session_hub.remove_active_run(&session_id) {
            run.cancel.cancel();
        }
        if let Some(ctrl) = state
            .ai_registry
            .active_agents
            .lock()
            .await
            .get(&session_id)
        {
            ctrl.cancel.cancel();
        }
        let _ = state.acp_manager.stop_session(&session_id).await;
    }

    let hub = Arc::clone(&state.session_hub);
    let report = tokio::task::spawn_blocking(move || {
        let report = remove_session_worktree(
            &ws,
            Path::new(&wt_path_str),
            session.branch_name.as_deref(),
            session.base_branch.as_deref(),
            delete_branch,
            force,
        )?;
        let store = MultiSessionStore::new(dir);
        if let Ok(mut updated) = store.load_session(&ws, &session_id) {
            updated.worktree_path = None;
            if report.branch_deleted {
                updated.branch_name = None;
            }
            if updated.status.is_active_run() {
                updated.status = ManagedSessionStatus::Cancelled;
                updated.pending_approval = None;
                updated.finished_at_ms = Some(now_epoch_ms());
            }
            updated.status_detail = Some(report.message.clone());
            persist_and_emit(&store, &hub, &mut updated);
        }
        Ok::<_, DcError>(report)
    })
    .await
    .map_err(join_err)??;

    Ok(report)
}
