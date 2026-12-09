//! Thin async Tauri 2 IPC commands and background orchestrator for Prompt 015:
//! Parallel Agents in Git Worktrees, Agent Sessions Center, Review, Gates, Integration & PR.
//!
//! All pure Git/Worktree/Store/Limit/Sandbox logic lives Tauri-free in `crates/dc-ai`
//! and `crates/dc-git`. No command accepts a caller-supplied `config_dir`.

use crate::acp_commands::{
    live_ide_mcp_endpoint, paths_match, reload_open_buffers_for_path, resolve_agent_descriptor,
};
use crate::ai_commands::{
    ActiveAgentControl, IdeAgentToolHost, agent_sessions_dir, history_dir_for_workspace,
    resolve_provider_and_key,
};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_acp::{
    AcpEvent, AcpHost, AcpPermissionDecision, AcpPermissionRequestDto, AcpSessionLaunchConfig,
    HostFuture, discover_agents, load_user_registry_settings,
};
use dc_ai::{
    AgentBudgetDecision, AgentEvent, AgentLoopV2Context, AgentLoopV2Request, AgentPlanDecision,
    AgentSessionEngine, AgentSessionGlobalSettings, AgentSessionHubEvent, AgentSessionKind,
    AgentSessionStore, AgentTranscriptEntry, AgentTranscriptKind, AiWorkflow, AsyncBudgetApprover,
    AsyncPlanApprover, AsyncToolApprover, CancellationHandle, CreateAgentSessionRequest,
    GateCheckResult, InlineReviewCommentRequest, ManagedAgentSession, ManagedSessionStatus,
    ManagedSessionSummary, MultiSessionStore, PatchReviewStatus, PendingSessionApproval,
    SessionApprovalOption, SessionCreatePrRequest, SessionGateConfig, SessionGateKind,
    SessionGateStatus, SessionGateSuiteResult, SessionIntegrationResult,
    SessionIntegrationStrategy, SessionIsolationMode, SessionReviewDiff, StartMultiAgentRequest,
    WorktreeDeletionReport, apply_accepted_markers_to_review_diff, apply_session_review_decision,
    compute_session_review_diff, format_inline_review_prompt, integrate_session_branch,
    load_mcp_servers, prepare_session_worktree, remove_session_worktree, run_agent_loop_v2,
    run_sandboxed_gate, run_worktree_setup_command,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::EditorSession;
use dc_git::{CreatePullRequestRequest, CreatePullRequestResult, GitRepo, create_pull_request};
use dc_lsp::LspOrchestrator;
use dc_shell::PtyManager;
use dc_test::{
    TestRunEvent, TestRunRequest, TestRunScope, TestStatus, discover_workspace_tests,
    run_tests_streaming,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{Mutex as AsyncMutex, broadcast, oneshot};

static NEXT_MANAGED_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn hub_store_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-sessions-hub")
}

fn next_managed_session_id() -> String {
    let seq = NEXT_MANAGED_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = now_epoch_ms() % 1_000_000;
    format!("asess-{ts}-{seq}")
}

pub(crate) struct ActiveManagedRun {
    cancel: CancellationHandle,
    agent_kind: AgentSessionKind,
    source_workspace_root: PathBuf,
    #[allow(dead_code)]
    effective_root: PathBuf,
}

/// RAII concurrency slot reservation guard.
///
/// Guarantees that a reserved slot in `SessionHubRuntime::reserved_slots` (and any bound
/// `active_runs` entry) is ALWAYS released on early error, panic, cancellation, or completion,
/// eliminating TOCTOU races around `max_concurrent_sessions`.
pub(crate) struct SessionRunSlotGuard {
    hub: Arc<SessionHubRuntime>,
    slot_key: String,
    bound_session_id: Option<String>,
}

impl SessionRunSlotGuard {
    /// Atomically binds this pre-reserved slot to a concrete `session_id` and registers its
    /// `ActiveManagedRun` cancellation handle.
    pub(crate) fn bind_active_run(&mut self, session_id: String, run: ActiveManagedRun) {
        let old_key = std::mem::replace(&mut self.slot_key, session_id.clone());
        self.bound_session_id = Some(session_id.clone());
        if let Ok(mut reserved) = self.hub.reserved_slots.lock() {
            reserved.remove(&old_key);
            reserved.insert(session_id.clone());
        }
        if let Ok(mut runs) = self.hub.active_runs.lock() {
            runs.insert(session_id, run);
        }
    }
}

impl Drop for SessionRunSlotGuard {
    fn drop(&mut self) {
        if let Ok(mut reserved) = self.hub.reserved_slots.lock() {
            reserved.remove(&self.slot_key);
            if let Some(ref sid) = self.bound_session_id {
                reserved.remove(sid);
            }
        }
        if let Some(ref sid) = self.bound_session_id
            && let Ok(mut runs) = self.hub.active_runs.lock()
        {
            runs.remove(sid);
        }
    }
}

/// Shared runtime managing concurrent Built-in + ACP agent sessions and their broadcast event bus.
pub struct SessionHubRuntime {
    /// Held only for brief, non-await critical sections so `cancel_all_sync` can lock reliably.
    active_runs: StdMutex<HashMap<String, ActiveManagedRun>>,
    /// Atomically reserved concurrency slot keys (placeholder tokens before provisioning,
    /// swapped to `session_id` on start, released automatically by [`SessionRunSlotGuard::drop`]).
    reserved_slots: StdMutex<HashSet<String>>,
    /// Serializes limit checks + slot reservations so concurrent starts can never exceed
    /// `max_concurrent_sessions` or global budgets via TOCTOU.
    start_limit_gate: AsyncMutex<()>,
    /// Maps `session_id -> source_workspace_root` for active worktree ACP sessions so
    /// permission/mode commands check Workspace Trust against the authoritative source repo.
    session_sources: StdMutex<HashMap<String, String>>,
    /// Per-worktree async mutex serializing temporary `node_modules` symlink & gate runs
    /// so overlapping `agent_session_run_gates` calls never pull `node_modules` out from under
    /// an active test process.
    worktree_gate_locks: StdMutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
    events_tx: broadcast::Sender<AgentSessionHubEvent>,
}

impl SessionHubRuntime {
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(512);
        Self {
            active_runs: StdMutex::new(HashMap::new()),
            reserved_slots: StdMutex::new(HashSet::new()),
            start_limit_gate: AsyncMutex::new(()),
            session_sources: StdMutex::new(HashMap::new()),
            worktree_gate_locks: StdMutex::new(HashMap::new()),
            events_tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AgentSessionHubEvent> {
        self.events_tx.subscribe()
    }

    pub fn emit(&self, event: AgentSessionHubEvent) {
        let _ = self.events_tx.send(event);
    }

    pub fn active_ids(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        if let Ok(runs) = self.active_runs.lock() {
            ids.extend(runs.keys().cloned());
        }
        if let Ok(reserved) = self.reserved_slots.lock() {
            ids.extend(reserved.iter().cloned());
        }
        ids
    }

    pub fn is_session_active(&self, session_id: &str) -> bool {
        let in_runs = self
            .active_runs
            .lock()
            .map(|g| g.contains_key(session_id))
            .unwrap_or(false);
        let in_reserved = self
            .reserved_slots
            .lock()
            .map(|g| g.contains(session_id))
            .unwrap_or(false);
        in_runs || in_reserved
    }

    pub(crate) fn remove_active_run(&self, session_id: &str) -> Option<ActiveManagedRun> {
        self.active_runs
            .lock()
            .ok()
            .and_then(|mut g| g.remove(session_id))
    }

    pub fn source_workspace_for_session(&self, session_id: &str) -> Option<String> {
        if let Ok(runs) = self.active_runs.lock()
            && let Some(run) = runs.get(session_id)
        {
            return Some(run.source_workspace_root.to_string_lossy().into_owned());
        }
        self.session_sources
            .lock()
            .ok()
            .and_then(|g| g.get(session_id).cloned())
    }

    pub fn remember_session_source(&self, session_id: &str, source_ws: &str) {
        if let Ok(mut g) = self.session_sources.lock() {
            g.insert(session_id.to_string(), source_ws.to_string());
        }
    }

    pub fn worktree_gate_lock(&self, worktree_root: &Path) -> Arc<AsyncMutex<()>> {
        let key =
            std::fs::canonicalize(worktree_root).unwrap_or_else(|_| worktree_root.to_path_buf());
        let mut guard = self
            .worktree_gate_locks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }

    /// Atomically verifies `max_concurrent_sessions` and global cost/token budgets under
    /// `start_limit_gate` and reserves `count` RAII slots BEFORE worktree provisioning or spawn.
    pub(crate) async fn reserve_run_slots(
        self: &Arc<Self>,
        store: MultiSessionStore,
        workspace_root: PathBuf,
        existing_session_id: Option<&str>,
        count: usize,
    ) -> DcResult<Vec<SessionRunSlotGuard>> {
        let _gate = self.start_limit_gate.lock().await;
        if let Some(sid) = existing_session_id
            && self.is_session_active(sid)
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Session `{sid}` is already running"),
            ));
        }
        let occupied = self.active_ids();
        let store_check = store.clone();
        tokio::task::spawn_blocking(move || {
            store_check.check_start_limits(&workspace_root, &occupied, count)
        })
        .await
        .map_err(join_err)??;

        let mut guards = Vec::with_capacity(count);
        {
            let mut reserved = self
                .reserved_slots
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for i in 0..count {
                let token = if count == 1
                    && let Some(sid) = existing_session_id
                {
                    sid.to_string()
                } else {
                    let seq = NEXT_MANAGED_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
                    format!("slot-{seq}-{i}")
                };
                reserved.insert(token.clone());
                guards.push(SessionRunSlotGuard {
                    hub: Arc::clone(self),
                    slot_key: token,
                    bound_session_id: None,
                });
            }
        }
        Ok(guards)
    }

    /// Clears any persisted `pending_approval` for `session_id` and transitions `AwaitingApproval`
    /// back to `Running` immediately when an approval/permission response is submitted.
    pub async fn mark_approval_resolved(&self, session_id: &str) {
        let Some(ws_str) = self.source_workspace_for_session(session_id) else {
            return;
        };
        let store = MultiSessionStore::new(hub_store_dir(&app_config_dir()));
        let ws = PathBuf::from(ws_str);
        let sid = session_id.to_string();
        let updated = tokio::task::spawn_blocking(move || {
            let mut sess = store.load_session(&ws, &sid).ok()?;
            if sess.pending_approval.is_some()
                || sess.status == ManagedSessionStatus::AwaitingApproval
            {
                sess.pending_approval = None;
                if sess.status == ManagedSessionStatus::AwaitingApproval {
                    sess.status = ManagedSessionStatus::Running;
                    sess.status_detail = None;
                }
                sess.updated_at_ms = now_epoch_ms();
                let _ = store.save_session(&sess);
                return Some(ManagedSessionSummary::from(&sess));
            }
            None
        })
        .await
        .ok()
        .flatten();
        if let Some(summary) = updated {
            self.emit(AgentSessionHubEvent::SessionUpdated {
                session: Box::new(summary),
            });
        }
    }

    /// Synchronous teardown invoked during `RunEvent::Exit` (locks reliably via `StdMutex`).
    pub fn cancel_all_sync(&self) {
        if let Ok(mut guard) = self.active_runs.lock() {
            for (_, run) in guard.drain() {
                run.cancel.cancel();
            }
        }
        if let Ok(mut reserved) = self.reserved_slots.lock() {
            reserved.clear();
        }
    }
}

impl Default for SessionHubRuntime {
    fn default() -> Self {
        Self::new()
    }
}

/// ACP Host implementation for managed sessions that checks Workspace Trust against the
/// authoritative `source_workspace_root` while strictly confining file/terminal operations
/// inside the session's isolated `effective_root` (worktree or workspace).
pub(crate) struct WorktreeAwareIdeAcpHost {
    source_workspace_root: PathBuf,
    editors: Arc<StdMutex<HashMap<String, EditorSession>>>,
    lsp: Arc<LspOrchestrator>,
    pty: Arc<PtyManager>,
}

impl WorktreeAwareIdeAcpHost {
    pub(crate) fn from_state(source_workspace_root: PathBuf, state: &BackendState) -> Self {
        Self {
            source_workspace_root,
            editors: Arc::clone(&state.editors),
            lsp: Arc::clone(&state.lsp),
            pty: Arc::clone(&state.pty),
        }
    }
}

impl AcpHost for WorktreeAwareIdeAcpHost {
    fn is_workspace_trusted(&self, _workspace_root: &Path) -> bool {
        is_workspace_trusted(&self.source_workspace_root)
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
        Box::pin(std::future::pending())
    }
}

fn refresh_session_diff_stats(session: &mut ManagedAgentSession) {
    let eff = Path::new(&session.effective_root);
    if let Ok(diff) = compute_session_review_diff(
        &session.id,
        eff,
        session.base_commit.as_deref(),
        session.branch_name.as_deref(),
        session.change_set.as_ref(),
    ) {
        session.changed_files_count = diff.files.len();
        session.additions = diff.total_additions;
        session.deletions = diff.total_deletions;
    }
}

async fn refresh_session_diff_stats_async(session: &mut ManagedAgentSession) {
    let sid = session.id.clone();
    let eff = PathBuf::from(&session.effective_root);
    let base_commit = session.base_commit.clone();
    let branch_name = session.branch_name.clone();
    let change_set = session.change_set.clone();
    if let Ok(Ok(diff)) = tokio::task::spawn_blocking(move || {
        compute_session_review_diff(
            &sid,
            &eff,
            base_commit.as_deref(),
            branch_name.as_deref(),
            change_set.as_ref(),
        )
    })
    .await
    {
        session.changed_files_count = diff.files.len();
        session.additions = diff.total_additions;
        session.deletions = diff.total_deletions;
    }
}

fn persist_and_emit(
    store: &MultiSessionStore,
    hub: &SessionHubRuntime,
    session: &mut ManagedAgentSession,
) {
    session.updated_at_ms = now_epoch_ms();
    if let Some(started) = session.started_at_ms {
        let end = session.finished_at_ms.unwrap_or(session.updated_at_ms);
        session.duration_ms = end.saturating_sub(started);
    }
    let _ = store.save_session(session);
    hub.emit(AgentSessionHubEvent::SessionUpdated {
        session: Box::new(ManagedSessionSummary::from(&*session)),
    });
}

async fn persist_and_emit_async(
    store: &MultiSessionStore,
    hub: &SessionHubRuntime,
    session: &mut ManagedAgentSession,
) {
    session.updated_at_ms = now_epoch_ms();
    if let Some(started) = session.started_at_ms {
        let end = session.finished_at_ms.unwrap_or(session.updated_at_ms);
        session.duration_ms = end.saturating_sub(started);
    }
    let summary = ManagedSessionSummary::from(&*session);
    let snapshot = session.clone();
    let store_clone = store.clone();
    let _ = tokio::task::spawn_blocking(move || store_clone.save_session(&snapshot)).await;
    hub.emit(AgentSessionHubEvent::SessionUpdated {
        session: Box::new(summary),
    });
}

fn append_transcript(
    session: &mut ManagedAgentSession,
    hub: &SessionHubRuntime,
    kind: AgentTranscriptKind,
    text: String,
    tool_name: Option<String>,
    call_id: Option<String>,
    status: Option<String>,
) {
    let entry = AgentTranscriptEntry {
        id: format!("tr-{}-{}", now_epoch_ms(), session.transcript.len() + 1),
        kind,
        timestamp_ms: now_epoch_ms(),
        text,
        tool_name,
        call_id,
        status,
        checkpoint_id: None,
        arguments_preview: None,
        output_preview: None,
    };
    session.transcript.push(entry.clone());
    hub.emit(AgentSessionHubEvent::TranscriptAppended {
        session_id: session.id.clone(),
        entry,
    });
}

/// Provisions a new `ManagedAgentSession` (including optional worktree, stash-copy,
/// confined ignored-file copies, and sandboxed setup command) and persists it.
async fn provision_session_record(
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
async fn spawn_managed_session_turn(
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
    hub.remember_session_source(&session_id, &session.workspace_root);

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

#[allow(clippy::too_many_arguments)]
async fn spawn_builtin_background_task(
    state: &BackendState,
    store: MultiSessionStore,
    hub: Arc<SessionHubRuntime>,
    mut session: ManagedAgentSession,
    prompt_text: String,
    is_resume: bool,
    cancel: CancellationHandle,
    slot_guard: SessionRunSlotGuard,
    config_dir: PathBuf,
) {
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let transport = state.ai_registry.transport.clone();
    let mcp_manager = Arc::clone(&state.ai_registry.mcp_manager);
    let tool_host = IdeAgentToolHost::from_state(state);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    let pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>> =
        Arc::new(AsyncMutex::new(None));
    let pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>> =
        Arc::new(AsyncMutex::new(None));

    let active_agents = Arc::clone(&state.ai_registry.active_agents);
    active_agents.lock().await.insert(
        session.id.clone(),
        ActiveAgentControl {
            cancel: cancel.clone(),
            pending_approvals: Arc::clone(&pending_approvals),
            pending_plan: Arc::clone(&pending_plan),
            pending_budget: Arc::clone(&pending_budget),
        },
    );

    let session_id = session.id.clone();

    tokio::spawn(async move {
        // Owns the concurrency slot for the entire lifetime of this background turn.
        let _slot_guard = slot_guard;
        let eff_path = PathBuf::from(&session.effective_root);
        let hist_dir = history_dir_for_workspace(&config_dir);
        let v2_sessions_dir = agent_sessions_dir(&config_dir);
        let pid_clone = session.provider_id.clone();
        let policy = session.approval_policy;
        let eff_setup = eff_path.clone();
        let cfg_setup = config_dir.clone();
        let v2_dir_setup = v2_sessions_dir.clone();
        let sid_setup = session_id.clone();

        let setup_res = tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &cfg_setup,
                pid_clone.as_deref(),
                AiWorkflow::AgentLoop,
                secret_store.as_ref(),
            )?;
            let engine = AgentSessionEngine::new(&eff_setup, &hist_dir, true, policy)?;
            let resume_session = if is_resume {
                AgentSessionStore::new(&v2_dir_setup)
                    .load_session(&eff_setup, &sid_setup)
                    .ok()
            } else {
                None
            };
            let index_db =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_setup, &eff_setup);
            let user_rules = dc_ai::load_user_rules(&cfg_setup).unwrap_or_default();
            let (embed_cfg, embed_api_key) =
                crate::context_commands::load_effective_embedding_runtime_sync(
                    &cfg_setup,
                    true,
                    secret_store.as_ref(),
                );
            Ok::<_, DcError>((
                provider_cfg,
                api_key,
                engine,
                resume_session,
                index_db,
                user_rules,
                embed_cfg,
                embed_api_key,
            ))
        })
        .await;

        let (
            mut provider_cfg,
            api_key,
            engine,
            resume_session,
            index_db,
            user_rules,
            embed_cfg,
            embed_api_key,
        ) = match setup_res {
            Ok(Ok(tuple)) => tuple,
            Ok(Err(err)) => {
                session.status = ManagedSessionStatus::Error;
                session.status_detail = Some(err.message);
                session.pending_approval = None;
                session.finished_at_ms = Some(now_epoch_ms());
                persist_and_emit_async(&store, &hub, &mut session).await;
                active_agents.lock().await.remove(&session_id);
                return;
            }
            Err(err) => {
                session.status = ManagedSessionStatus::Error;
                session.status_detail = Some(err.to_string());
                session.pending_approval = None;
                session.finished_at_ms = Some(now_epoch_ms());
                persist_and_emit_async(&store, &hub, &mut session).await;
                active_agents.lock().await.remove(&session_id);
                return;
            }
        };

        if let Some(m) = session.model.as_deref().filter(|s| !s.trim().is_empty()) {
            provider_cfg.model = m.to_string();
        }

        // Serialized async persister channel so the sync `AgentEvent` callback NEVER performs
        // blocking Disk or Git I/O on a Tokio worker thread.
        let (persist_tx, mut persist_rx) =
            tokio::sync::mpsc::unbounded_channel::<(ManagedAgentSession, bool)>();
        let store_bg = store.clone();
        let hub_bg = Arc::clone(&hub);
        let persister_handle = tokio::spawn(async move {
            while let Some((mut snap, refresh_diff)) = persist_rx.recv().await {
                if refresh_diff {
                    refresh_session_diff_stats_async(&mut snap).await;
                }
                persist_and_emit_async(&store_bg, &hub_bg, &mut snap).await;
            }
        });

        let session_shared = Arc::new(StdMutex::new(session));

        let approvals_cb = Arc::clone(&pending_approvals);
        let cancel_cb = cancel.clone();
        let sess_after_tool = Arc::clone(&session_shared);
        let tx_after_tool = persist_tx.clone();
        let approver: AsyncToolApprover = Box::new(move |call| {
            let map = Arc::clone(&approvals_cb);
            let ch = cancel_cb.clone();
            let sess_ref = Arc::clone(&sess_after_tool);
            let tx_ref = tx_after_tool.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                map.lock().await.insert(call.id.clone(), tx);
                let approved = tokio::select! {
                    _ = ch.cancelled() => false,
                    res = rx => res.unwrap_or(false),
                };
                map.lock().await.remove(&call.id);
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                approved
            })
        });

        let plan_cb = Arc::clone(&pending_plan);
        let cancel_plan = cancel.clone();
        let sess_after_plan = Arc::clone(&session_shared);
        let tx_after_plan = persist_tx.clone();
        let plan_approver: AsyncPlanApprover = Box::new(move |_summary, _steps| {
            let slot = Arc::clone(&plan_cb);
            let ch = cancel_plan.clone();
            let sess_ref = Arc::clone(&sess_after_plan);
            let tx_ref = tx_after_plan.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                *slot.lock().await = Some(tx);
                let decision = tokio::select! {
                    _ = ch.cancelled() => AgentPlanDecision::Reject,
                    res = rx => res.unwrap_or(AgentPlanDecision::Reject),
                };
                *slot.lock().await = None;
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                decision
            })
        });

        let budget_cb = Arc::clone(&pending_budget);
        let cancel_budget = cancel.clone();
        let sess_after_budget = Arc::clone(&session_shared);
        let tx_after_budget = persist_tx.clone();
        let budget_approver: AsyncBudgetApprover = Box::new(move |_reason, _status| {
            let slot = Arc::clone(&budget_cb);
            let ch = cancel_budget.clone();
            let sess_ref = Arc::clone(&sess_after_budget);
            let tx_ref = tx_after_budget.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                *slot.lock().await = Some(tx);
                let decision = tokio::select! {
                    _ = ch.cancelled() => AgentBudgetDecision::Abort,
                    res = rx => res.unwrap_or(AgentBudgetDecision::Abort),
                };
                *slot.lock().await = None;
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                decision
            })
        });

        let v2_store = AgentSessionStore::new(&v2_sessions_dir);
        let (mode, budget_config) = {
            let guard = session_shared.lock().unwrap_or_else(|e| e.into_inner());
            (guard.mode, guard.budget_config.clone())
        };
        let req = AgentLoopV2Request {
            session_id: session_id.clone(),
            goal: prompt_text,
            mode,
            resume_session,
            budget: budget_config,
            thinking: None,
            subagent_depth: 0,
            read_only_subagent: false,
            user_rules,
            extra_context: dc_ai::ContextBundle::default(),
            embed_config: Some(embed_cfg),
            embed_api_key,
        };
        let ctx = AgentLoopV2Context {
            engine: &engine,
            provider_config: &provider_cfg,
            api_key: api_key.as_deref(),
            transport: &transport,
            mcp_manager: Some(&mcp_manager),
            index_db_path: Some(&index_db),
            session_store: Some(&v2_store),
            tool_host: Some(&tool_host),
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: Some(&plan_approver),
            budget_approver: Some(&budget_approver),
        };

        let hub_ev = Arc::clone(&hub);
        let tx_ev = persist_tx.clone();
        let session_for_cb = Arc::clone(&session_shared);

        let res = run_agent_loop_v2(req, ctx, move |ev| {
            let Ok(mut s) = session_for_cb.lock() else {
                return;
            };
            match ev {
                AgentEvent::MessageDelta { text } => {
                    hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                        session_id: s.id.clone(),
                        channel: "assistant".to_string(),
                        text,
                    });
                }
                AgentEvent::ThinkingDelta { text } => {
                    hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                        session_id: s.id.clone(),
                        channel: "thinking".to_string(),
                        text,
                    });
                }
                AgentEvent::ToolCallRequested { call } => {
                    let tool_name = format!("{:?}", call.tool);
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: call.id.clone(),
                        approval_kind: "tool".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: format!("Approve {tool_name}"),
                        tool_name: Some(tool_name.clone()),
                        command_or_diff_preview: call
                            .approval_preview
                            .clone()
                            .or_else(|| serde_json::to_string(&call.arguments).ok()),
                        plan_markdown: None,
                        budget_spent_usd: None,
                        budget_limit_usd: None,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(format!("Approval needed: {tool_name}"));
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::PlanApprovalRequested { summary, steps } => {
                    let mut md = format!("{summary}\n");
                    for (i, step) in steps.iter().enumerate() {
                        md.push_str(&format!("{}. {}\n", i + 1, step.title));
                    }
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: "plan".to_string(),
                        approval_kind: "plan".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: "Approve execution plan".to_string(),
                        tool_name: None,
                        command_or_diff_preview: Some(summary.clone()),
                        plan_markdown: Some(md),
                        budget_spent_usd: None,
                        budget_limit_usd: None,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(format!("Plan awaiting approval: {summary}"));
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::BudgetExceeded { reason, status } => {
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: "budget".to_string(),
                        approval_kind: "budget".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: "Budget limit reached".to_string(),
                        tool_name: None,
                        command_or_diff_preview: Some(reason.clone()),
                        plan_markdown: None,
                        budget_spent_usd: Some(status.used_cost_usd),
                        budget_limit_usd: status.max_cost_usd,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(reason);
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::BudgetUpdated { status } => {
                    s.used_tokens = status.used_tokens;
                    s.used_cost_usd = status.used_cost_usd;
                    s.cost_known = status.cost_known;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                        s.pending_approval = None;
                    }
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::ChangeSetProposed { change_set } => {
                    s.change_set = Some(change_set);
                    let _ = tx_ev.send((s.clone(), true));
                }
                _ => {}
            }
        })
        .await;

        drop(persist_tx);
        let _ = persister_handle.await;

        let mut final_session = match session_shared.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        final_session.pending_approval = None;

        match res {
            Ok(result) => {
                // Auto-apply staged edits inside an isolated worktree so the worktree working
                // tree reflects the agent's edits for git diff review & pre-integration gates!
                if final_session.isolation == SessionIsolationMode::Worktree
                    && let Some(mut cs) = result.change_set.clone()
                {
                    cs.accept_all();
                    let eff_apply = eff_path.clone();
                    let hist_apply = history_dir_for_workspace(&config_dir);
                    let applied_res = tokio::task::spawn_blocking(move || {
                        let eng = AgentSessionEngine::new(
                            &eff_apply,
                            &hist_apply,
                            true,
                            final_session.approval_policy,
                        )?;
                        eng.apply_change_set(&mut cs, Some("Agent session auto-apply in worktree"))
                    })
                    .await;
                    if let Ok(Ok(cp)) = applied_res {
                        for f in &cp.files {
                            let abs = eff_path.join(&f.relative_path);
                            reload_open_buffers_for_path(&editors, &lsp, &abs, None);
                        }
                    }
                } else if let Some(cs) = result.change_set {
                    final_session.change_set = Some(cs);
                }

                if !result.assistant_summary.trim().is_empty() {
                    append_transcript(
                        &mut final_session,
                        &hub,
                        AgentTranscriptKind::Assistant,
                        result.assistant_summary,
                        None,
                        None,
                        None,
                    );
                }
                final_session.used_tokens = result.budget_status.used_tokens;
                final_session.used_cost_usd = result.budget_status.used_cost_usd;
                final_session.cost_known = result.budget_status.cost_known;
                final_session.status = if cancel.is_cancelled() {
                    ManagedSessionStatus::Cancelled
                } else {
                    ManagedSessionStatus::Completed
                };
                final_session.status_detail = None;
                final_session.finished_at_ms = Some(now_epoch_ms());
                refresh_session_diff_stats_async(&mut final_session).await;
            }
            Err(err) => {
                final_session.status =
                    if cancel.is_cancelled() || err.code == DcErrorCode::Cancelled {
                        ManagedSessionStatus::Cancelled
                    } else {
                        ManagedSessionStatus::Error
                    };
                final_session.status_detail = Some(err.message.clone());
                final_session.finished_at_ms = Some(now_epoch_ms());
                append_transcript(
                    &mut final_session,
                    &hub,
                    AgentTranscriptKind::System,
                    format!("Error: {}", err.message),
                    None,
                    None,
                    Some("error".to_string()),
                );
            }
        }

        persist_and_emit_async(&store, &hub, &mut final_session).await;
        active_agents.lock().await.remove(&session_id);
    });
}

#[allow(clippy::too_many_arguments)]
async fn spawn_acp_background_task(
    state: &BackendState,
    store: MultiSessionStore,
    hub: Arc<SessionHubRuntime>,
    mut session: ManagedAgentSession,
    prompt_text: String,
    cancel: CancellationHandle,
    slot_guard: SessionRunSlotGuard,
    config_dir: PathBuf,
) {
    let acp_manager = Arc::clone(&state.acp_manager);
    let remote_cache = Arc::clone(&state.acp_remote_registry_cache);
    let ide_mcp_endpoint = live_ide_mcp_endpoint(state);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    let pty = Arc::clone(&state.pty);
    let session_id = session.id.clone();

    tokio::spawn(async move {
        // Owns the concurrency slot for the entire lifetime of this background turn.
        let _slot_guard = slot_guard;
        let source_ws = PathBuf::from(&session.workspace_root);
        let eff_root = PathBuf::from(&session.effective_root);

        // Ensure an ACP subprocess is running for this session (reuse & subscribe if already live!).
        let existing_session = acp_manager.get(&session_id).await.ok();
        let mut maybe_rx = existing_session.as_ref().map(|s| s.subscribe());

        if existing_session.is_none() {
            let cfg_clone = config_dir.clone();
            let ws_for_disc = source_ws.clone();
            let agent_id = session.agent_id.clone();
            let remote_cache_ref = Arc::clone(&remote_cache);

            let resolved = tokio::task::spawn_blocking(move || {
                let agents = discover_agents(&cfg_clone, Some(&ws_for_disc))?;
                let user_settings = load_user_registry_settings(&cfg_clone)?;
                let mcp_servers = load_mcp_servers(&cfg_clone).unwrap_or_default();
                let desc =
                    resolve_agent_descriptor(agents, &agent_id, &user_settings, &remote_cache_ref)?;
                if !desc.available {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!(
                            "ACP agent `{}` is not installed/available. {}",
                            desc.name, desc.install_hint
                        ),
                    ));
                }
                Ok::<_, DcError>((desc, user_settings, mcp_servers))
            })
            .await;

            let (agent_desc, user_settings, mcp_servers) = match resolved {
                Ok(Ok(t)) => t,
                Ok(Err(err)) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.message);
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
                Err(err) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.to_string());
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
            };

            let host = Arc::new(WorktreeAwareIdeAcpHost {
                source_workspace_root: source_ws.clone(),
                editors: Arc::clone(&editors),
                lsp: Arc::clone(&lsp),
                pty: Arc::clone(&pty),
            });

            let launch_cfg = AcpSessionLaunchConfig {
                session_id: session_id.clone(),
                agent: agent_desc,
                workspace_root: eff_root.clone(),
                resume_acp_session_id: session.acp_session_id.clone(),
                extra_env: BTreeMap::new(),
                mcp_servers,
                ide_mcp_endpoint,
                mcp_policy: user_settings.default_mcp_settings,
            };

            match acp_manager.start_session(launch_cfg, host).await {
                Ok((info, rx)) => {
                    session.acp_session_id = Some(info.acp_session_id);
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    maybe_rx = Some(rx);
                }
                Err(err) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.message);
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
            }
        }

        // Relay ACP events into our Session Hub broadcast & persistent store (all Disk/Git via spawn_blocking).
        let session_shared = Arc::new(AsyncMutex::new(session));
        let assistant_buf = Arc::new(AsyncMutex::new(String::new()));
        let relay_handle = if let Some(mut rx) = maybe_rx {
            let hub_ev = Arc::clone(&hub);
            let store_ev = store.clone();
            let sess_ev = Arc::clone(&session_shared);
            let asst_ev = Arc::clone(&assistant_buf);
            let done_flag = Arc::new(AtomicBool::new(false));
            let done_flag_clone = Arc::clone(&done_flag);
            let handle = tokio::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => match ev {
                            AcpEvent::MessageDelta { text, .. } => {
                                asst_ev.lock().await.push_str(&text);
                                let sid = sess_ev.lock().await.id.clone();
                                hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                                    session_id: sid,
                                    channel: "assistant".to_string(),
                                    text,
                                });
                            }
                            AcpEvent::ThoughtDelta { text, .. } => {
                                let sid = sess_ev.lock().await.id.clone();
                                hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                                    session_id: sid,
                                    channel: "thinking".to_string(),
                                    text,
                                });
                            }
                            AcpEvent::PermissionRequested { request, .. } => {
                                let mut s = sess_ev.lock().await;
                                let approval = PendingSessionApproval {
                                    session_id: s.id.clone(),
                                    approval_id: request.request_id.clone(),
                                    approval_kind: "acp_permission".to_string(),
                                    agent_kind: AgentSessionKind::Acp,
                                    title: request.title.clone(),
                                    tool_name: request.tool_name.clone(),
                                    command_or_diff_preview: request.preview.clone(),
                                    plan_markdown: None,
                                    budget_spent_usd: None,
                                    budget_limit_usd: None,
                                    acp_session_id: Some(s.id.clone()),
                                    acp_options: request
                                        .options
                                        .iter()
                                        .map(|o| SessionApprovalOption {
                                            option_id: o.option_id.clone(),
                                            name: o.name.clone(),
                                            kind: o.kind.clone(),
                                        })
                                        .collect(),
                                };
                                s.status = ManagedSessionStatus::AwaitingApproval;
                                s.status_detail = Some(request.title.clone());
                                s.pending_approval = Some(approval.clone());
                                hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                                    session_id: s.id.clone(),
                                    approval: Box::new(approval),
                                });
                                persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                            }
                            AcpEvent::UsageUpdated { usage, .. } => {
                                let mut s = sess_ev.lock().await;
                                if usage.used_tokens > 0 {
                                    s.used_tokens = usage.used_tokens;
                                }
                                if let Some(cost) = usage.cost_amount {
                                    s.used_cost_usd = cost;
                                    s.cost_known = true;
                                }
                                persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                            }
                            AcpEvent::DiffReported { .. } => {
                                let mut s = sess_ev.lock().await;
                                if s.status == ManagedSessionStatus::AwaitingApproval
                                    || s.pending_approval.is_some()
                                {
                                    s.status = ManagedSessionStatus::Running;
                                    s.status_detail = None;
                                    s.pending_approval = None;
                                }
                                refresh_session_diff_stats_async(&mut s).await;
                                persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                            }
                            AcpEvent::ToolCallUpdate { call, .. } => {
                                let mut s = sess_ev.lock().await;
                                if (s.status == ManagedSessionStatus::AwaitingApproval
                                    || s.pending_approval.is_some())
                                    && call.status != "pending"
                                {
                                    s.status = ManagedSessionStatus::Running;
                                    s.status_detail = None;
                                    s.pending_approval = None;
                                    persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                                }
                            }
                            _ => {}
                        },
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                    if done_flag_clone.load(Ordering::Relaxed) {
                        break;
                    }
                }
            });
            Some((handle, done_flag))
        } else {
            None
        };

        // Run the ACP prompt turn while also listening for cancellation.
        let acp_mgr_cancel = Arc::clone(&acp_manager);
        let sid_cancel = session_id.clone();
        let prompt_res = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = acp_mgr_cancel.cancel_prompt(&sid_cancel).await;
                Err(DcError::new(DcErrorCode::Cancelled, "Session cancelled by user"))
            }
            res = acp_manager.send_prompt(&session_id, &prompt_text, &[]) => res,
        };

        // Brief yield so final ACP notifications flush into the transcript buffer.
        tokio::time::sleep(Duration::from_millis(60)).await;
        if let Some((handle, done_flag)) = relay_handle {
            done_flag.store(true, Ordering::Relaxed);
            handle.abort();
        }

        let mut final_session = session_shared.lock().await.clone();
        final_session.pending_approval = None;
        let collected_text = assistant_buf.lock().await.clone();
        if !collected_text.trim().is_empty() {
            append_transcript(
                &mut final_session,
                &hub,
                AgentTranscriptKind::Assistant,
                collected_text,
                None,
                None,
                None,
            );
        }

        match prompt_res {
            Ok(turn) => {
                if let Some(usage) = turn.usage {
                    if usage.used_tokens > 0 {
                        final_session.used_tokens = usage.used_tokens;
                    }
                    if let Some(cost) = usage.cost_amount {
                        final_session.used_cost_usd = cost;
                        final_session.cost_known = true;
                    }
                }
                final_session.status = if cancel.is_cancelled() || turn.stop_reason == "cancelled" {
                    ManagedSessionStatus::Cancelled
                } else {
                    ManagedSessionStatus::Completed
                };
                final_session.status_detail = None;
                final_session.finished_at_ms = Some(now_epoch_ms());
                refresh_session_diff_stats_async(&mut final_session).await;
            }
            Err(err) => {
                final_session.status =
                    if cancel.is_cancelled() || err.code == DcErrorCode::Cancelled {
                        ManagedSessionStatus::Cancelled
                    } else {
                        ManagedSessionStatus::Error
                    };
                final_session.status_detail = Some(err.message.clone());
                final_session.finished_at_ms = Some(now_epoch_ms());
                append_transcript(
                    &mut final_session,
                    &hub,
                    AgentTranscriptKind::System,
                    format!("Error: {}", err.message),
                    None,
                    None,
                    Some("error".to_string()),
                );
            }
        }

        persist_and_emit_async(&store, &hub, &mut final_session).await;
    });
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands (0 `config_dir` parameters)
// ---------------------------------------------------------------------------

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

#[tauri::command]
pub async fn agent_session_get_review_diff(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<SessionReviewDiff> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let mut diff = compute_session_review_diff(
            &sess.id,
            Path::new(&sess.effective_root),
            sess.base_commit.as_deref(),
            sess.branch_name.as_deref(),
            sess.change_set.as_ref(),
        )?;
        apply_accepted_markers_to_review_diff(
            &mut diff,
            &sess.accepted_review_files,
            &sess.accepted_review_hunks,
        );
        if sess.changed_files_count != diff.files.len()
            || sess.additions != diff.total_additions
            || sess.deletions != diff.total_deletions
        {
            sess.changed_files_count = diff.files.len();
            sess.additions = diff.total_additions;
            sess.deletions = diff.total_deletions;
            persist_and_emit(&store, &hub, &mut sess);
        }
        Ok(diff)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_apply_review_decision(
    workspace_root: String,
    session_id: String,
    file_path: String,
    hunk_id: Option<String>,
    decision: String,
    state: State<'_, BackendState>,
) -> DcResult<SessionReviewDiff> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let status = match decision.trim().to_ascii_lowercase().as_str() {
        "accept" | "accepted" => PatchReviewStatus::Accepted,
        "reject" | "rejected" => PatchReviewStatus::Rejected,
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid review decision `{other}` (expected 'accept' or 'reject')"),
            ));
        }
    };
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let eff = PathBuf::from(&sess.effective_root);
        let normalized_path = file_path.trim().replace('\\', "/");
        apply_session_review_decision(
            &eff,
            sess.base_commit.as_deref(),
            &normalized_path,
            hunk_id.as_deref(),
            status,
            sess.change_set.as_mut(),
        )?;
        let abs = eff.join(&normalized_path);
        reload_open_buffers_for_path(&editors, &lsp, &abs, None);

        // Update persisted file-/hunk-level accept markers for visible review progress.
        match (status, hunk_id.as_deref()) {
            (PatchReviewStatus::Accepted, None) => {
                if !sess
                    .accepted_review_files
                    .iter()
                    .any(|f| f == &normalized_path)
                {
                    sess.accepted_review_files.push(normalized_path.clone());
                }
            }
            (PatchReviewStatus::Accepted, Some(hid)) => {
                let key = format!("{normalized_path}::{hid}");
                if !sess.accepted_review_hunks.iter().any(|h| h == &key) {
                    sess.accepted_review_hunks.push(key);
                }
            }
            (PatchReviewStatus::Rejected, None) => {
                sess.accepted_review_files.retain(|f| f != &normalized_path);
                let prefix = format!("{normalized_path}::");
                sess.accepted_review_hunks
                    .retain(|h| !h.starts_with(&prefix));
            }
            (PatchReviewStatus::Rejected, Some(hid)) => {
                sess.accepted_review_files.retain(|f| f != &normalized_path);
                let key = format!("{normalized_path}::{hid}");
                sess.accepted_review_hunks.retain(|h| h != &key && h != hid);
            }
            _ => {}
        }

        let mut diff = compute_session_review_diff(
            &sess.id,
            &eff,
            sess.base_commit.as_deref(),
            sess.branch_name.as_deref(),
            sess.change_set.as_ref(),
        )?;
        apply_accepted_markers_to_review_diff(
            &mut diff,
            &sess.accepted_review_files,
            &sess.accepted_review_hunks,
        );
        sess.accepted_review_files = diff.accepted_files.clone();
        sess.accepted_review_hunks = diff.accepted_hunks.clone();
        sess.changed_files_count = diff.files.len();
        sess.additions = diff.total_additions;
        sess.deletions = diff.total_deletions;
        persist_and_emit(&store, &hub, &mut sess);
        Ok(diff)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_send_inline_comment(
    request: InlineReviewCommentRequest,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;
    if request.comment.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Inline review comment must not be empty",
        ));
    }
    let prompt = format_inline_review_prompt(&request);
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&request.workspace_root);
    let sid = request.session_id.clone();
    let session =
        tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).load_session(&ws, &sid))
            .await
            .map_err(join_err)??;

    spawn_managed_session_turn(&state, session, prompt, true, None).await
}

struct TempWorktreeNodeModulesGuard {
    link_path: Option<PathBuf>,
}

impl TempWorktreeNodeModulesGuard {
    fn link_if_needed(effective_root: &Path, source_workspace_root: &Path) -> Self {
        if paths_match(effective_root, source_workspace_root) {
            return Self { link_path: None };
        }
        let target_nm = effective_root.join("node_modules");
        if target_nm.exists() || std::fs::symlink_metadata(&target_nm).is_ok() {
            return Self { link_path: None };
        }
        let source_nm = source_workspace_root.join("node_modules");
        if !source_nm.exists() {
            return Self { link_path: None };
        }
        let resolved_source = std::fs::canonicalize(&source_nm).unwrap_or(source_nm);
        if create_dir_symlink(&resolved_source, &target_nm).is_ok() {
            Self {
                link_path: Some(target_nm),
            }
        } else {
            Self { link_path: None }
        }
    }
}

impl Drop for TempWorktreeNodeModulesGuard {
    fn drop(&mut self) {
        if let Some(ref link) = self.link_path {
            #[cfg(windows)]
            let _ = std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link));
            #[cfg(unix)]
            let _ = std::fs::remove_file(link);
        }
    }
}

#[cfg(unix)]
fn create_dir_symlink(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(windows)]
fn create_dir_symlink(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(src, dst)
}

async fn run_dc_test_gate(effective_root: &Path, source_workspace_root: &Path) -> GateCheckResult {
    let started = Instant::now();
    let now_ms = now_epoch_ms();
    let root_buf = effective_root.to_path_buf();
    let discovery = tokio::task::spawn_blocking(move || discover_workspace_tests(&root_buf)).await;

    let disc = match discovery {
        Ok(Ok(d)) => d,
        Ok(Err(err)) => {
            return GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status: SessionGateStatus::Failed,
                duration_ms: started.elapsed().as_millis() as u64,
                summary: format!("Test discovery failed: {}", err.message),
                output_tail: err.message,
                ran_at_ms: Some(now_ms),
            };
        }
        Err(err) => {
            return GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status: SessionGateStatus::Failed,
                duration_ms: started.elapsed().as_millis() as u64,
                summary: err.to_string(),
                output_tail: err.to_string(),
                ran_at_ms: Some(now_ms),
            };
        }
    };

    // Prefer a detected framework that actually has discovered tests in the worktree.
    let framework_with_tests = disc
        .roots
        .iter()
        .find(|n| n.count_tests() > 0)
        .map(|n| n.framework);

    let framework = framework_with_tests.or_else(|| disc.frameworks.first().map(|f| f.framework));

    let framework = match framework {
        Some(fw) => fw,
        None => {
            return GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: started.elapsed().as_millis() as u64,
                summary: "No supported test framework detected in worktree".to_string(),
                output_tail: String::new(),
                ran_at_ms: Some(now_ms),
            };
        }
    };

    // If running a JS/TS test runner in an isolated worktree without its own `node_modules`,
    // temporarily link the trusted source workspace's `node_modules` and clean it up via RAII.
    let _nm_guard = if framework.is_js_ts() {
        TempWorktreeNodeModulesGuard::link_if_needed(effective_root, source_workspace_root)
    } else {
        TempWorktreeNodeModulesGuard { link_path: None }
    };

    let req = TestRunRequest {
        run_id: format!("gate-test-{now_ms}"),
        workspace_root: effective_root.to_string_lossy().into_owned(),
        framework,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let mut output_lines = Vec::new();
    let mut passed_count = 0usize;
    let mut failed_count = 0usize;

    let exec_res = run_tests_streaming(&req, cancel, |ev| match ev {
        TestRunEvent::Output { line, .. } => {
            if output_lines.len() < 400 {
                output_lines.push(line);
            }
        }
        TestRunEvent::TestFinished { status, .. } => match status {
            TestStatus::Passed => passed_count += 1,
            TestStatus::Failed | TestStatus::Error => failed_count += 1,
            _ => {}
        },
        _ => {}
    })
    .await;

    let duration_ms = started.elapsed().as_millis() as u64;
    match exec_res {
        Ok(exec) => {
            let effective_passed = exec.passed.max(passed_count);
            let effective_failed = exec.failed.max(failed_count);
            let passed = effective_failed == 0
                && !exec.cancelled
                && (effective_passed > 0 || exec.total > 0);
            GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status: if passed {
                    SessionGateStatus::Passed
                } else {
                    SessionGateStatus::Failed
                },
                duration_ms,
                summary: format!(
                    "{:?}: {} passed, {} failed (total {})",
                    framework, effective_passed, effective_failed, exec.total
                ),
                output_tail: output_lines.join("\n"),
                ran_at_ms: Some(now_ms),
            }
        }
        Err(err) => GateCheckResult {
            kind: SessionGateKind::Tests,
            enabled: true,
            status: SessionGateStatus::Failed,
            duration_ms,
            summary: format!("Test runner error: {}", err.message),
            output_tail: err.message,
            ran_at_ms: Some(now_ms),
        },
    }
}

fn detect_default_gate_command(root: &Path, kind: SessionGateKind) -> Option<String> {
    if root.join("package.json").is_file() {
        let raw = std::fs::read_to_string(root.join("package.json")).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let scripts = val.get("scripts")?.as_object()?;
        let runner = if root.join("pnpm-lock.yaml").is_file() {
            "pnpm"
        } else {
            "npm run"
        };
        match kind {
            SessionGateKind::Lint => {
                if scripts.contains_key("lint") {
                    return Some(format!("{runner} lint"));
                }
                if scripts.contains_key("format:check") {
                    return Some(format!("{runner} format:check"));
                }
            }
            SessionGateKind::Build => {
                if scripts.contains_key("build") {
                    return Some(format!("{runner} build"));
                }
                if scripts.contains_key("typecheck") {
                    return Some(format!("{runner} typecheck"));
                }
            }
            SessionGateKind::Tests => {}
        }
    }
    if root.join("Cargo.toml").is_file() {
        match kind {
            SessionGateKind::Lint => {
                return Some("cargo clippy --all-targets -- -D warnings".to_string());
            }
            SessionGateKind::Build => return Some("cargo check --all-targets".to_string()),
            SessionGateKind::Tests => {}
        }
    }
    None
}

#[tauri::command]
pub async fn agent_session_run_gates(
    workspace_root: String,
    session_id: String,
    gates: SessionGateConfig,
    state: State<'_, BackendState>,
) -> DcResult<SessionGateSuiteResult> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let sid_load = session_id.clone();
    let dir_load = dir.clone();
    let ws_load = ws.clone();
    let mut session = tokio::task::spawn_blocking(move || {
        MultiSessionStore::new(dir_load).load_session(&ws_load, &sid_load)
    })
    .await
    .map_err(join_err)??;

    let eff_root = PathBuf::from(&session.effective_root);
    // Serialize gate execution & temporary `node_modules` symlink management per worktree
    // so overlapping `agent_session_run_gates` calls never delete the symlink under a live run.
    let wt_lock = state.session_hub.worktree_gate_lock(&eff_root);
    let _wt_guard = wt_lock.lock().await;

    let mut suite = SessionGateSuiteResult::from_config(&gates);

    // Emit initial Running states for enabled gates.
    if gates.run_tests {
        suite.tests.status = SessionGateStatus::Running;
        suite.tests.summary = "Running tests...".to_string();
    }
    if gates.run_lint {
        suite.lint.status = SessionGateStatus::Running;
        suite.lint.summary = "Running lint...".to_string();
    }
    if gates.run_build {
        suite.build.status = SessionGateStatus::Running;
        suite.build.summary = "Running build...".to_string();
    }
    state.session_hub.emit(AgentSessionHubEvent::GatesUpdated {
        session_id: session_id.clone(),
        gates: suite.clone(),
    });

    // 1. Tests Gate (`dc-test` or custom sandboxed command)
    if gates.run_tests {
        suite.tests = if let Some(cmd) = gates
            .tests_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            run_sandboxed_gate(
                SessionGateKind::Tests,
                &eff_root,
                cmd,
                Duration::from_secs(180),
            )
            .await
        } else {
            run_dc_test_gate(&eff_root, &ws).await
        };
    }

    // 2. Lint / Format Gate (OS-sandboxed)
    if gates.run_lint {
        let eff_for_detect = eff_root.clone();
        let cmd = match gates
            .lint_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
        {
            Some(c) => Some(c),
            None => tokio::task::spawn_blocking(move || {
                detect_default_gate_command(&eff_for_detect, SessionGateKind::Lint)
            })
            .await
            .ok()
            .flatten(),
        };
        suite.lint = match cmd {
            Some(c) => {
                run_sandboxed_gate(
                    SessionGateKind::Lint,
                    &eff_root,
                    &c,
                    Duration::from_secs(180),
                )
                .await
            }
            None => GateCheckResult {
                kind: SessionGateKind::Lint,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: 0,
                summary: "No lint command configured or detected".to_string(),
                output_tail: String::new(),
                ran_at_ms: Some(now_epoch_ms()),
            },
        };
    }

    // 3. Build Gate (OS-sandboxed)
    if gates.run_build {
        let eff_for_detect = eff_root.clone();
        let cmd = match gates
            .build_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
        {
            Some(c) => Some(c),
            None => tokio::task::spawn_blocking(move || {
                detect_default_gate_command(&eff_for_detect, SessionGateKind::Build)
            })
            .await
            .ok()
            .flatten(),
        };
        suite.build = match cmd {
            Some(c) => {
                run_sandboxed_gate(
                    SessionGateKind::Build,
                    &eff_root,
                    &c,
                    Duration::from_secs(240),
                )
                .await
            }
            None => GateCheckResult {
                kind: SessionGateKind::Build,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: 0,
                summary: "No build command configured or detected".to_string(),
                output_tail: String::new(),
                ran_at_ms: Some(now_epoch_ms()),
            },
        };
    }

    suite.recompute_passed();
    session.gate_config = gates;
    session.gates = suite.clone();

    let hub = Arc::clone(&state.session_hub);
    let suite_out = suite.clone();
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        persist_and_emit(&store, &hub, &mut session);
        hub.emit(AgentSessionHubEvent::GatesUpdated {
            session_id,
            gates: suite,
        });
    })
    .await
    .map_err(join_err)?;

    Ok(suite_out)
}

#[tauri::command]
pub async fn agent_session_integrate(
    workspace_root: String,
    session_id: String,
    strategy: SessionIntegrationStrategy,
    commit_message: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SessionIntegrationResult> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let Some(wt_path) = sess.worktree_path.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Cannot merge/rebase/cherry-pick a workspace-mode session without a worktree branch",
            ));
        };
        let Some(branch) = sess.branch_name.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Session has no associated Git branch",
            ));
        };
        let base_commit = sess
            .base_commit
            .clone()
            .unwrap_or_else(|| "HEAD".to_string());

        let result = integrate_session_branch(
            &ws,
            Path::new(&wt_path),
            &branch,
            &base_commit,
            strategy,
            commit_message.as_deref(),
        )?;

        if result.integrated {
            sess.integrated_at_ms = Some(now_epoch_ms());
            sess.integration_strategy = Some(strategy);
            sess.status_detail = Some(format!("Integrated via {:?}", strategy));
            persist_and_emit(&store, &hub, &mut sess);

            // Refresh open editor buffers in the main workspace that were touched by the merge.
            if let Ok(changed) = GitRepo::new(&ws).list_changed_paths_against_rev(&base_commit) {
                for rel in changed {
                    reload_open_buffers_for_path(&editors, &lsp, &ws.join(&rel), None);
                }
            }
        }

        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_create_pr(
    request: SessionCreatePrRequest,
    state: State<'_, BackendState>,
) -> DcResult<CreatePullRequestResult> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&request.workspace_root);
    let hub = Arc::clone(&state.session_hub);

    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &request.session_id)?;
        let Some(branch) = sess.branch_name.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Session has no associated Git branch for Pull Request creation",
            ));
        };
        if let Some(wt_path) = sess.worktree_path.as_deref() {
            let wt_repo = GitRepo::new(wt_path);
            let _ = wt_repo.stage_all_and_commit(&format!("feat(agent): {}", sess.title))?;
        }

        let pr_req = CreatePullRequestRequest {
            title: request.title,
            body: request.body,
            head_branch: branch,
            base_branch: request.base_branch.or_else(|| sess.base_branch.clone()),
            draft: request.draft,
            push_branch: request.push_branch,
        };
        let pr_res = create_pull_request(&ws, &pr_req)?;
        sess.pull_request_url = Some(pr_res.url.clone());
        sess.status_detail = Some(format!("PR created: {}", pr_res.url));
        persist_and_emit(&store, &hub, &mut sess);
        Ok(pr_res)
    })
    .await
    .map_err(join_err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn atomic_slot_reservation_blocks_concurrent_overflow_and_releases_on_drop() {
        let ws = TempDir::new().expect("ws");
        let cfg = TempDir::new().expect("cfg");
        let store = MultiSessionStore::new(cfg.path());
        store
            .save_settings(&AgentSessionGlobalSettings {
                max_concurrent_sessions: 1,
                ..AgentSessionGlobalSettings::default()
            })
            .expect("save settings");

        let hub = Arc::new(SessionHubRuntime::new());
        // Fire two concurrent slot reservations against max_concurrent_sessions = 1.
        let (r1, r2) = tokio::join!(
            hub.reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1),
            hub.reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1),
        );
        let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        assert_eq!(
            ok_count, 1,
            "exactly one caller may acquire the single slot"
        );
        assert_eq!(hub.active_ids().len(), 1);

        // Drop the acquired guard -> slot is immediately released for the next caller.
        drop(r1);
        drop(r2);
        assert!(hub.active_ids().is_empty());

        let r3 = hub
            .reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1)
            .await
            .expect("slot must be reusable after RAII drop");
        assert_eq!(r3.len(), 1);
    }
}
