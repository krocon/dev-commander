use crate::acp_commands::{paths_match, reload_open_buffers_for_path};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::is_workspace_trusted;
use dc_acp::{AcpHost, AcpPermissionDecision, AcpPermissionRequestDto, HostFuture};
use dc_ai::{
    AgentSessionHubEvent, AgentSessionKind, AgentTranscriptEntry, AgentTranscriptKind,
    CancellationHandle, ManagedAgentSession, ManagedSessionStatus, ManagedSessionSummary,
    MultiSessionStore, compute_session_review_diff,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::LspOrchestrator;
use dc_shell::PtyManager;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{Mutex as AsyncMutex, broadcast};

static NEXT_MANAGED_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn hub_store_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-sessions-hub")
}

pub(super) fn next_managed_session_id() -> String {
    let seq = NEXT_MANAGED_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = now_epoch_ms() % 1_000_000;
    format!("asess-{ts}-{seq}")
}

pub(super) struct ActiveManagedRun {
    pub(super) cancel: CancellationHandle,
    pub(super) agent_kind: AgentSessionKind,
    pub(super) source_workspace_root: PathBuf,
    #[allow(dead_code)]
    pub(super) effective_root: PathBuf,
}

/// RAII concurrency slot reservation guard.
///
/// Guarantees that a reserved slot in `SessionHubRuntime::reserved_slots` (and any bound
/// `active_runs` entry) is ALWAYS released on early error, panic, cancellation, or completion,
/// eliminating TOCTOU races around `max_concurrent_sessions`.
pub(super) struct SessionRunSlotGuard {
    hub: Arc<SessionHubRuntime>,
    slot_key: String,
    bound_session_id: Option<String>,
}

impl SessionRunSlotGuard {
    /// Atomically binds this pre-reserved slot to a concrete `session_id` and registers its
    /// `ActiveManagedRun` cancellation handle.
    pub(super) fn bind_active_run(&mut self, session_id: String, run: ActiveManagedRun) {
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

    pub(super) fn remove_active_run(&self, session_id: &str) -> Option<ActiveManagedRun> {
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
            dc_core::canonicalize(worktree_root).unwrap_or_else(|_| worktree_root.to_path_buf());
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
    pub(super) async fn reserve_run_slots(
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
    pub(super) source_workspace_root: PathBuf,
    pub(super) editors: Arc<dc_editor_core::EditorSessionStore>,
    pub(super) lsp: Arc<LspOrchestrator>,
    pub(super) pty: Arc<PtyManager>,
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
        Box::pin(std::future::pending())
    }
}

pub(super) fn refresh_session_diff_stats(session: &mut ManagedAgentSession) {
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

pub(super) async fn refresh_session_diff_stats_async(session: &mut ManagedAgentSession) {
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

pub(super) fn persist_and_emit(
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

pub(super) async fn persist_and_emit_async(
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

pub(super) fn append_transcript(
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
