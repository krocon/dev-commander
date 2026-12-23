use super::{
    ActiveAgentControl, IdeAgentToolHost, agent_sessions_dir, ai_join_err, ai_no_active_ws,
    current_epoch_ms, history_dir_for_workspace, resolve_provider_and_key,
};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace;
use dc_ai::{
    AgentApprovalPolicy, AgentBudgetConfig, AgentBudgetDecision, AgentCheckpoint, AgentEvent,
    AgentLoopV2Context, AgentLoopV2Request, AgentMode, AgentPlanDecision, AgentPlanStep,
    AgentRollbackResult, AgentSessionEngine, AgentSessionStore, AgentSessionSummary, AiChangeSet,
    AiWorkflow, AsyncBudgetApprover, AsyncPlanApprover, AsyncToolApprover, CancellationHandle,
    ContextBundle, LiveAgentSessionResult, PersistedAgentSession, ThinkingConfig,
    run_agent_loop_v2,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

fn parse_approval_policy(raw: &str) -> AgentApprovalPolicy {
    match raw.trim() {
        "allowlist" | "autoSafeAskCommands" | "autoApproveSafeAskCommands" => {
            AgentApprovalPolicy::Allowlist
        }
        "auto" | "supervisedWorkspace" | "supervisedWorkspaceOnly" => AgentApprovalPolicy::Auto,
        _ => AgentApprovalPolicy::Ask,
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_agent_run(
    session_id: String,
    workspace_root: String,
    goal: String,
    provider_id: Option<String>,
    model: Option<String>,
    approval_policy: String,
    command_allowlist: Option<Vec<String>>,
    max_tokens: Option<usize>,
    mode: Option<String>,
    resume_session_id: Option<String>,
    budget: Option<AgentBudgetConfig>,
    thinking: Option<ThinkingConfig>,
    extra_context: Option<ContextBundle>,
    on_event: Channel<AgentEvent>,
    state: State<'_, BackendState>,
) -> DcResult<LiveAgentSessionResult> {
    let ws_path = PathBuf::from(&workspace_root);
    let access = crate::remote_routing::resolve_trusted_ai_workspace_access(
        Some(&workspace_root),
        false,
        &state,
    )
    .await?;
    let is_remote_target = access.is_remote_target;
    if !is_remote_target {
        let ws_check = ws_path.clone();
        tokio::task::spawn_blocking(move || require_trusted_workspace(&ws_check))
            .await
            .map_err(ai_join_err)??;
    }

    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let dir_clone = dir.clone();
    let pid_clone = provider_id.clone();
    let policy = parse_approval_policy(&approval_policy);
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let ws_for_setup = ws_path.clone();
    let allowlist_for_setup = command_allowlist.filter(|p| !p.is_empty());
    let resume_id_for_setup = resume_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let (mut provider_cfg, api_key, engine, resume_session) =
        tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &dir_clone,
                pid_clone.as_deref(),
                AiWorkflow::AgentLoop,
                secret_store.as_ref(),
            )?;
            // Niedrig-3: Never read local disk under a remote workspace path (may collide with an untrusted local dir).
            let mut engine = if is_remote_target {
                AgentSessionEngine::new_remote(&ws_for_setup, &hist_dir, true, policy)?
            } else {
                AgentSessionEngine::new(&ws_for_setup, &hist_dir, true, policy)?
            };
            if let Some(prefixes) = allowlist_for_setup {
                engine = engine.with_command_allowlist(prefixes);
            }
            let resume_session = if let Some(rid) = resume_id_for_setup {
                Some(AgentSessionStore::new(&sessions_dir).load_session(&ws_for_setup, &rid)?)
            } else {
                None
            };
            Ok::<_, DcError>((provider_cfg, api_key, engine, resume_session))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        provider_cfg.model = m.to_string();
    }

    let cancel = CancellationHandle::new();
    let pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>> =
        Arc::new(AsyncMutex::new(None));
    let pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>> =
        Arc::new(AsyncMutex::new(None));

    state.ai_registry.active_agents.lock().await.insert(
        session_id.clone(),
        ActiveAgentControl {
            cancel: cancel.clone(),
            pending_approvals: Arc::clone(&pending_approvals),
            pending_plan: Arc::clone(&pending_plan),
            pending_budget: Arc::clone(&pending_budget),
        },
    );

    let approvals_for_cb = Arc::clone(&pending_approvals);
    let cancel_for_cb = cancel.clone();
    let approver: AsyncToolApprover = Box::new(move |call| {
        let map = Arc::clone(&approvals_for_cb);
        let cancel_handle = cancel_for_cb.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            map.lock().await.insert(call.id.clone(), tx);
            let approved = tokio::select! {
                _ = cancel_handle.cancelled() => false,
                res = rx => res.unwrap_or(false),
            };
            map.lock().await.remove(&call.id);
            approved
        })
    });

    let plan_slot_for_cb = Arc::clone(&pending_plan);
    let cancel_for_plan = cancel.clone();
    let plan_approver: AsyncPlanApprover = Box::new(move |_summary, _steps| {
        let slot = Arc::clone(&plan_slot_for_cb);
        let cancel_handle = cancel_for_plan.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            *slot.lock().await = Some(tx);
            let decision = tokio::select! {
                _ = cancel_handle.cancelled() => AgentPlanDecision::Reject,
                res = rx => res.unwrap_or(AgentPlanDecision::Reject),
            };
            *slot.lock().await = None;
            decision
        })
    });

    let budget_slot_for_cb = Arc::clone(&pending_budget);
    let cancel_for_budget = cancel.clone();
    let budget_approver: AsyncBudgetApprover = Box::new(move |_reason, _status| {
        let slot = Arc::clone(&budget_slot_for_cb);
        let cancel_handle = cancel_for_budget.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            *slot.lock().await = Some(tx);
            let decision = tokio::select! {
                _ = cancel_handle.cancelled() => AgentBudgetDecision::Abort,
                res = rx => res.unwrap_or(AgentBudgetDecision::Abort),
            };
            *slot.lock().await = None;
            decision
        })
    });

    let dir_setup = dir.clone();
    let local_ws_for_index = access.local_workspace_path.clone();
    let secret_store_embed = Arc::clone(&state.ai_registry.secret_store);
    let trusted_agent = engine.workspace_trusted();
    let (index_db, user_rules, embed_cfg, embed_api_key) = tokio::task::spawn_blocking(move || {
        let index_db = local_ws_for_index
            .as_deref()
            .map(|ws| crate::indexer_arch_commands::workspace_index_db_path(&dir_setup, ws));
        let user_rules = dc_ai::load_user_rules(&dir_setup).unwrap_or_default();
        let (embed_cfg, embed_api_key) =
            crate::context_commands::load_effective_embedding_runtime_sync(
                &dir_setup,
                trusted_agent,
                secret_store_embed.as_ref(),
            );
        (index_db, user_rules, embed_cfg, embed_api_key)
    })
    .await
    .map_err(ai_join_err)?;
    let session_store = AgentSessionStore::new(agent_sessions_dir(&dir));
    let tool_host = IdeAgentToolHost::from_state(&state);

    let parsed_mode = match mode.as_deref().map(str::trim) {
        Some("plan") => AgentMode::Plan,
        _ => AgentMode::Execute,
    };

    let mut effective_budget = budget.unwrap_or_default();
    if let Some(limit) = max_tokens {
        effective_budget.max_tokens = limit as u64;
    }

    let request = AgentLoopV2Request {
        session_id: session_id.clone(),
        goal: goal.clone(),
        mode: parsed_mode,
        resume_session,
        budget: effective_budget,
        thinking,
        subagent_depth: 0,
        read_only_subagent: false,
        user_rules,
        extra_context: extra_context.unwrap_or_default(),
        embed_config: Some(embed_cfg),
        embed_api_key,
    };

    let ctx = AgentLoopV2Context {
        engine: &engine,
        provider_config: &provider_cfg,
        api_key: api_key.as_deref(),
        transport: &state.ai_registry.transport,
        mcp_manager: Some(&state.ai_registry.mcp_manager),
        index_db_path: index_db.as_deref(),
        session_store: Some(&session_store),
        tool_host: Some(&tool_host),
        cancel: &cancel,
        tool_approver: Some(&approver),
        plan_approver: Some(&plan_approver),
        budget_approver: Some(&budget_approver),
    };

    let res = run_agent_loop_v2(request, ctx, |ev| {
        let _ = on_event.send(ev);
    })
    .await;

    state
        .ai_registry
        .active_agents
        .lock()
        .await
        .remove(&session_id);
    res
}

#[tauri::command]
pub async fn ai_agent_respond_approval(
    session_id: String,
    call_id: String,
    approved: bool,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
    } else {
        let root = state.active_workspace_root().ok_or_else(ai_no_active_ws)?;
        tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
            .await
            .map_err(ai_join_err)??;
    }
    let maybe_map = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_approvals));
    let Some(map) = maybe_map else {
        return Ok(false);
    };
    let sender = map.lock().await.remove(&call_id);
    if let Some(tx) = sender {
        let _ = tx.send(approved);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_respond_plan(
    session_id: String,
    action: String,
    feedback: Option<String>,
    modified_steps: Option<Vec<AgentPlanStep>>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
    } else {
        let root = state.active_workspace_root().ok_or_else(ai_no_active_ws)?;
        tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
            .await
            .map_err(ai_join_err)??;
    }
    let maybe_slot = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_plan));
    let Some(slot) = maybe_slot else {
        return Ok(false);
    };
    let decision = match action.trim() {
        "approve" => AgentPlanDecision::Approve { modified_steps },
        "revise" => AgentPlanDecision::Revise {
            feedback: feedback.unwrap_or_default(),
        },
        _ => AgentPlanDecision::Reject,
    };
    if let Some(tx) = slot.lock().await.take() {
        let _ = tx.send(decision);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_respond_budget(
    session_id: String,
    continue_run: bool,
    add_tokens: Option<u64>,
    add_cost_usd: Option<f64>,
    add_duration_secs: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
    } else {
        let root = state.active_workspace_root().ok_or_else(ai_no_active_ws)?;
        tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
            .await
            .map_err(ai_join_err)??;
    }
    let maybe_slot = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_budget));
    let Some(slot) = maybe_slot else {
        return Ok(false);
    };
    let decision = if continue_run {
        AgentBudgetDecision::Extend {
            add_tokens: add_tokens.unwrap_or(100_000),
            add_cost_usd: Some(add_cost_usd.unwrap_or(2.0)),
            add_duration_secs: Some(add_duration_secs.unwrap_or(300)),
        }
    } else {
        AgentBudgetDecision::Abort
    };
    if let Some(tx) = slot.lock().await.take() {
        let _ = tx.send(decision);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_cancel(session_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if let Some(ctrl) = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
    {
        ctrl.cancel.cancel();
        let mut pending = ctrl.pending_approvals.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(false);
        }
        if let Some(tx) = ctrl.pending_plan.lock().await.take() {
            let _ = tx.send(AgentPlanDecision::Reject);
        }
        if let Some(tx) = ctrl.pending_budget.lock().await.take() {
            let _ = tx.send(AgentBudgetDecision::Abort);
        }
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_apply_changeset(
    workspace_root: String,
    mut change_set: AiChangeSet,
    checkpoint_label: Option<String>,
    session_id: Option<String>,
    message_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentCheckpoint> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
        return crate::remote_dev_routing::remote_agent_apply_changeset(
            &state,
            change_set,
            checkpoint_label,
            session_id,
            message_id,
        )
        .await;
    }
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&ws_path)?;
        let (history_len, transcript_len) = if let Some(ref sid) = session_id {
            let store = AgentSessionStore::new(&sessions_dir);
            if let Ok(sess) = store.load_session(&ws_path, sid) {
                (Some(sess.messages.len()), Some(sess.transcript.len()))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let checkpoint = {
            let mut guard = engines.lock().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
            })?;
            let engine = match guard.entry(workspace_root.clone()) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                    &ws_path,
                    &hist_dir,
                    true,
                    AgentApprovalPolicy::Ask,
                )?),
            };
            engine.apply_change_set_with_metadata(
                &mut change_set,
                checkpoint_label.as_deref(),
                session_id.clone(),
                message_id.clone(),
                history_len,
                transcript_len,
            )?
        };

        if let Some(ref sid) = session_id {
            let store = AgentSessionStore::new(&sessions_dir);
            if let Ok(mut sess) = store.load_session(&ws_path, sid) {
                sess.checkpoints.push(checkpoint.clone());
                if let Some(ref mid) = message_id
                    && let Some(entry) = sess.transcript.iter_mut().rev().find(|e| e.id == *mid)
                {
                    entry.checkpoint_id = Some(checkpoint.id.clone());
                } else if let Some(last) = sess.transcript.last_mut()
                    && last.checkpoint_id.is_none()
                {
                    last.checkpoint_id = Some(checkpoint.id.clone());
                }
                sess.updated_at_ms = current_epoch_ms();
                let _ = store.save_session(&sess);
            }
        }

        for entry in &checkpoint.files {
            let abs = ws_path.join(&entry.relative_path);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }

        Ok(checkpoint)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_restore_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    state: State<'_, BackendState>,
) -> DcResult<usize> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
        return crate::remote_dev_routing::remote_agent_restore_checkpoint(&state, &checkpoint_id)
            .await;
    }
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&ws_path)?;
        let mut guard = engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
        let engine = match guard.entry(workspace_root.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                &ws_path,
                &hist_dir,
                true,
                AgentApprovalPolicy::Ask,
            )?),
        };
        let cp_files = engine
            .get_checkpoint(&checkpoint_id)
            .map(|cp| cp.files)
            .unwrap_or_default();
        let restored = engine.restore_checkpoint(&checkpoint_id)?;
        for entry in &cp_files {
            let abs = ws_path.join(&entry.relative_path);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }
        Ok(restored)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_list_sessions(
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AgentSessionSummary>> {
    let is_remote = state.connection.is_remote();
    if is_remote {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
    }
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        if !is_remote {
            require_trusted_workspace(&ws_path)?;
        }
        AgentSessionStore::new(sessions_dir).list_sessions(&ws_path)
    })
    .await
    .map_err(ai_join_err)?
}

#[tauri::command]
pub async fn ai_agent_load_session(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<PersistedAgentSession> {
    let is_remote = state.connection.is_remote();
    if is_remote {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
    }
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        if !is_remote {
            require_trusted_workspace(&ws_path)?;
        }
        AgentSessionStore::new(sessions_dir).load_session(&ws_path, &session_id)
    })
    .await
    .map_err(ai_join_err)?
}

#[tauri::command]
pub async fn ai_agent_delete_session(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let is_remote = state.connection.is_remote();
    if is_remote {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
    }
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        if !is_remote {
            require_trusted_workspace(&ws_path)?;
        }
        AgentSessionStore::new(sessions_dir).delete_session(&ws_path, &session_id)
    })
    .await
    .map_err(ai_join_err)?
}

#[tauri::command]
pub async fn ai_agent_rollback_to_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    session_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentRollbackResult> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_agent_target(Some(&workspace_root), &state)
            .await?;
        return crate::remote_dev_routing::remote_agent_rollback_to_checkpoint(
            &state,
            &checkpoint_id,
            session_id.as_deref(),
        )
        .await;
    }
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&ws_path)?;
        let mut guard = engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
        let engine = match guard.entry(workspace_root.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                &ws_path,
                &hist_dir,
                true,
                AgentApprovalPolicy::Ask,
            )?),
        };
        let reload_paths =
            engine.affected_paths_from_checkpoint(&checkpoint_id, session_id.as_deref());
        let store = AgentSessionStore::new(&sessions_dir);
        let res = store.rollback_to_checkpoint(engine, session_id.as_deref(), &checkpoint_id)?;
        for rel in &reload_paths {
            let abs = ws_path.join(rel);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }
        Ok(res)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}
