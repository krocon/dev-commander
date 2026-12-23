use super::acp_runner::spawn_acp_background_task;
use super::builtin_runner::spawn_builtin_background_task;
use super::runtime::{
    ActiveManagedRun, SessionRunSlotGuard, append_transcript, hub_store_dir, join_err,
    next_managed_session_id, now_epoch_ms, persist_and_emit_async,
};
use crate::commands::{BackendState, app_config_dir};
use dc_ai::{
    AgentSessionKind, AgentTranscriptKind, CancellationHandle, CreateAgentSessionRequest,
    ManagedAgentSession, ManagedSessionStatus, MultiSessionStore, SessionGateSuiteResult,
    SessionIsolationMode, prepare_session_worktree, remove_session_worktree,
    run_worktree_setup_command,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::GitRepo;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Provisions a new `ManagedAgentSession` (including optional worktree, stash-copy,
/// confined ignored-file copies, and sandboxed setup command) and persists it.
pub(super) async fn provision_session_record(
    req: CreateAgentSessionRequest,
    config_dir: PathBuf,
) -> DcResult<ManagedAgentSession> {
    let ws_root = PathBuf::from(req.workspace_root.trim());
    if !ws_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root must be an existing directory",
            &ws_root,
        ));
    }

    let session_id = next_managed_session_id();
    let store = MultiSessionStore::new(hub_store_dir(&config_dir));
    let settings = {
        let s = store.clone();
        tokio::task::spawn_blocking(move || s.load_settings())
            .await
            .map_err(join_err)??
    };

    let title = if req.title.trim().is_empty() {
        req.prompt
            .trim()
            .lines()
            .next()
            .unwrap_or("Agent Task")
            .chars()
            .take(64)
            .collect::<String>()
    } else {
        req.title.trim().to_string()
    };

    let copy_list = req
        .copy_ignored_files_override
        .clone()
        .unwrap_or_else(|| settings.copy_ignored_files.clone());
    let setup_cmd = req
        .setup_command_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| settings.setup_command.clone());
    let gate_cfg = req
        .gate_config
        .clone()
        .unwrap_or_else(|| settings.default_gates.clone());

    let (effective_root, worktree_path, branch_name, base_commit, base_branch, copied_ignored) =
        if req.isolation == SessionIsolationMode::Worktree {
            let cfg_clone = config_dir.clone();
            let custom_base = settings.worktree_base_dir.clone();
            let ws_clone = ws_root.clone();
            let sid_clone = session_id.clone();
            let title_clone = title.clone();
            let base_policy = req.worktree_base_policy;
            let outcome = tokio::task::spawn_blocking(move || {
                prepare_session_worktree(
                    &cfg_clone,
                    custom_base.as_deref(),
                    &ws_clone,
                    &sid_clone,
                    &title_clone,
                    base_policy,
                    &copy_list,
                )
            })
            .await
            .map_err(join_err)??;
            (
                outcome.worktree_path.clone(),
                Some(outcome.worktree_path),
                Some(outcome.branch_name),
                Some(outcome.base_commit),
                outcome.base_branch,
                outcome.copied_ignored_files,
            )
        } else {
            let ws_clone = ws_root.clone();
            let (base_commit, base_branch) = tokio::task::spawn_blocking(move || {
                let repo = GitRepo::new(&ws_clone);
                (
                    repo.head_commit().ok(),
                    repo.current_branch().ok().flatten(),
                )
            })
            .await
            .map_err(join_err)?;
            (
                ws_root.to_string_lossy().into_owned(),
                None,
                base_branch.clone(),
                base_commit,
                base_branch,
                Vec::new(),
            )
        };

    // Execute optional worktree setup command strictly inside OS sandbox.
    // On failure, immediately clean up the freshly provisioned worktree + branch so no orphan remains.
    let setup_output =
        if let (Some(wt), Some(cmd)) = (worktree_path.as_deref(), setup_cmd.as_deref()) {
            match run_worktree_setup_command(Path::new(wt), cmd, Duration::from_secs(180)).await {
                Ok(out) => Some(out),
                Err(err) => {
                    let ws_cleanup = ws_root.clone();
                    let wt_cleanup = PathBuf::from(wt);
                    let branch_cleanup = branch_name.clone();
                    let base_cleanup = base_branch.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = remove_session_worktree(
                            &ws_cleanup,
                            &wt_cleanup,
                            branch_cleanup.as_deref(),
                            base_cleanup.as_deref(),
                            true,
                            true,
                        );
                    })
                    .await;
                    return Err(err);
                }
            }
        } else {
            None
        };

    let now = now_epoch_ms();
    let agent_label = req
        .agent_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| match req.agent_kind {
            AgentSessionKind::BuiltIn => {
                if let Some(m) = req.model.as_deref().filter(|s| !s.is_empty()) {
                    format!("Built-in ({m})")
                } else {
                    "Built-in Agent".to_string()
                }
            }
            AgentSessionKind::Acp => req.agent_id.clone(),
        });

    let session = ManagedAgentSession {
        id: session_id,
        workspace_root: ws_root.to_string_lossy().into_owned(),
        effective_root,
        title,
        agent_kind: req.agent_kind,
        agent_id: req.agent_id,
        agent_label,
        provider_id: req.provider_id,
        model: req.model,
        acp_session_id: None,
        isolation: req.isolation,
        worktree_base_policy: req.worktree_base_policy,
        worktree_path,
        branch_name,
        base_commit,
        base_branch,
        status: ManagedSessionStatus::Idle,
        status_detail: None,
        mode: req.mode,
        approval_policy: req.approval_policy,
        created_at_ms: now,
        updated_at_ms: now,
        started_at_ms: None,
        finished_at_ms: None,
        duration_ms: 0,
        used_tokens: 0,
        used_cost_usd: 0.0,
        cost_known: false,
        budget_config: req.budget.unwrap_or_default(),
        changed_files_count: 0,
        additions: 0,
        deletions: 0,
        gates: SessionGateSuiteResult::from_config(&gate_cfg),
        gate_config: gate_cfg,
        comparison_group_id: req.comparison_group_id,
        entry_source: req.entry_source,
        initial_prompt: req.prompt,
        transcript: Vec::new(),
        change_set: None,
        setup_output,
        copied_ignored_files: copied_ignored,
        archived: false,
        integrated_at_ms: None,
        integration_strategy: None,
        pull_request_url: None,
        pending_approval: None,
        accepted_review_files: Vec::new(),
        accepted_review_hunks: Vec::new(),
    };

    let s_clone = session.clone();
    let store_save = store.clone();
    tokio::task::spawn_blocking(move || store_save.save_session(&s_clone))
        .await
        .map_err(join_err)??;

    Ok(session)
}

/// Spawns a non-blocking background execution turn for `session` (Built-in OR ACP)
/// so multiple sessions execute in parallel and survive panel switching/closing.
pub(super) async fn spawn_managed_session_turn(
    state: &BackendState,
    mut session: ManagedAgentSession,
    prompt_text: String,
    is_resume: bool,
    pre_reserved_slot: Option<SessionRunSlotGuard>,
) -> DcResult<ManagedAgentSession> {
    let config_dir = app_config_dir();
    let store = MultiSessionStore::new(hub_store_dir(&config_dir));
    let hub = Arc::clone(&state.session_hub);
    let session_id = session.id.clone();

    // Use a pre-reserved RAII slot (eliminating TOCTOU) or reserve one atomically now.
    let mut slot_guard = match pre_reserved_slot {
        Some(g) => g,
        None => {
            let mut guards = hub
                .reserve_run_slots(
                    store.clone(),
                    PathBuf::from(&session.workspace_root),
                    Some(&session_id),
                    1,
                )
                .await?;
            guards.pop().ok_or_else(|| {
                DcError::new(
                    DcErrorCode::Internal,
                    "Failed to acquire concurrency slot guard",
                )
            })?
        }
    };

    let now = now_epoch_ms();
    session.status = ManagedSessionStatus::Running;
    session.status_detail = None;
    session.pending_approval = None;
    if session.started_at_ms.is_none() {
        session.started_at_ms = Some(now);
    }
    session.finished_at_ms = None;

    let cancel = CancellationHandle::new();
    slot_guard.bind_active_run(
        session_id.clone(),
        ActiveManagedRun {
            cancel: cancel.clone(),
            agent_kind: session.agent_kind,
            source_workspace_root: PathBuf::from(&session.workspace_root),
            effective_root: PathBuf::from(&session.effective_root),
        },
    );
    hub.remember_session_source(&session_id, &session.workspace_root);

    append_transcript(
        &mut session,
        &hub,
        AgentTranscriptKind::User,
        prompt_text.clone(),
        None,
        None,
        None,
    );
    persist_and_emit_async(&store, &hub, &mut session).await;

    match session.agent_kind {
        AgentSessionKind::BuiltIn => {
            spawn_builtin_background_task(
                state,
                store,
                hub,
                session.clone(),
                prompt_text,
                is_resume,
                cancel,
                slot_guard,
                config_dir,
            )
            .await;
        }
        AgentSessionKind::Acp => {
            spawn_acp_background_task(
                state,
                store,
                hub,
                session.clone(),
                prompt_text,
                cancel,
                slot_guard,
                config_dir,
            )
            .await;
        }
    }

    Ok(session)
}
