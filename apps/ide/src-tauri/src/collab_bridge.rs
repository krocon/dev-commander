//! Direct Rust-to-Rust bridge coupling `dc-editor-core` Ropes, `EditorDerivedHub`,
//! `LspOrchestrator`, `PtyManager`, and Prompt-015 `SessionHubRuntime` with
//! `dc-collab`'s encrypted host & guest engines.
//!
//! When no Live Share session is active, every editor/PTY hot-path hook checks a single
//! `AtomicBool::load(Ordering::Relaxed)` and returns immediately (~1 ns, zero locks/allocs).

use crate::editor_commands::{EditorDerivedHub, schedule_derived_and_reparse, title_for_path};
use crate::remote_editor_mirror::{
    sync_session_close_to_lsp, sync_session_mutations_to_lsp, sync_session_open_to_lsp,
    sync_session_save_to_lsp,
};
use crate::trust::require_trusted_workspace;
use dc_collab::{
    CoalescedTextPatch, CollabEncryptedClient, CollabEncryptedHost, CollabGuestCallbacks,
    CollabHostCallbacks, DefaultHostCallbacks, ParticipantPermissions, ParticipantRole,
    normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{CollabRopePatch, EditorDerivedEvent, EditorSessionStore};
use dc_lsp::LspOrchestrator;
use dc_shell::PtyManager;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

const PRESENCE_THROTTLE_MS: u64 = 55;

#[derive(Default)]
pub(crate) struct CollabBufferMaps {
    pub(crate) buffer_to_rel: HashMap<String, String>,
    pub(crate) rel_to_buffers: HashMap<String, Vec<String>>,
    pub(crate) guest_buffers: HashSet<String>,
}

impl CollabBufferMaps {
    pub(crate) fn bind(&mut self, buffer_id: &str, rel_path: &str, is_guest: bool) {
        let norm = normalize_rel_path(rel_path);
        if let Some(prev) = self
            .buffer_to_rel
            .insert(buffer_id.to_string(), norm.clone())
            && prev != norm
            && let Some(list) = self.rel_to_buffers.get_mut(&prev)
        {
            list.retain(|b| b != buffer_id);
            if list.is_empty() {
                self.rel_to_buffers.remove(&prev);
            }
        }
        let entry = self.rel_to_buffers.entry(norm).or_default();
        if !entry.iter().any(|b| b == buffer_id) {
            entry.push(buffer_id.to_string());
        }
        if is_guest {
            self.guest_buffers.insert(buffer_id.to_string());
        } else {
            self.guest_buffers.remove(buffer_id);
        }
    }

    pub(crate) fn unbind(&mut self, buffer_id: &str) -> Option<(String, bool)> {
        let is_guest = self.guest_buffers.remove(buffer_id);
        let rel = self.buffer_to_rel.remove(buffer_id)?;
        let mut remaining = false;
        if let Some(list) = self.rel_to_buffers.get_mut(&rel) {
            list.retain(|b| b != buffer_id);
            remaining = !list.is_empty();
            if !remaining {
                self.rel_to_buffers.remove(&rel);
            }
        }
        Some((rel, !remaining && !is_guest))
    }

    pub(crate) fn rename_rel(&mut self, old_rel: &str, new_rel: &str) -> Vec<String> {
        let old_norm = normalize_rel_path(old_rel);
        let new_norm = normalize_rel_path(new_rel);
        let Some(bufs) = self.rel_to_buffers.remove(&old_norm) else {
            return Vec::new();
        };
        for b in &bufs {
            self.buffer_to_rel.insert(b.clone(), new_norm.clone());
        }
        let target = self.rel_to_buffers.entry(new_norm).or_default();
        for b in &bufs {
            if !target.iter().any(|existing| existing == b) {
                target.push(b.clone());
            }
        }
        bufs
    }

    pub(crate) fn clear(&mut self) {
        self.buffer_to_rel.clear();
        self.rel_to_buffers.clear();
        self.guest_buffers.clear();
    }
}

struct LastPresenceStamp {
    rel_path: String,
    line: u32,
    col: u32,
    sel_end_line: Option<u32>,
    sel_end_col: Option<u32>,
    sent_at: Instant,
}

pub(crate) type ActiveCollabEndpoints = (
    Option<Arc<CollabEncryptedHost>>,
    Option<Arc<CollabEncryptedClient>>,
);

#[derive(Default)]
struct CollabRegistryInner {
    host: Option<Arc<CollabEncryptedHost>>,
    guest: Option<Arc<CollabEncryptedClient>>,
    workspace_root: Option<PathBuf>,
    last_presence: Option<LastPresenceStamp>,
    shared_agent_ids: HashSet<String>,
    agent_watch_task: Option<JoinHandle<()>>,
}

/// Persistent Live Share runtime registry owned by [`BackendState`].
pub struct CollabRuntimeRegistry {
    active: AtomicBool,
    inner: Mutex<CollabRegistryInner>,
    pub(crate) maps: Arc<Mutex<CollabBufferMaps>>,
}

impl Default for CollabRuntimeRegistry {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            inner: Mutex::new(CollabRegistryInner::default()),
            maps: Arc::new(Mutex::new(CollabBufferMaps::default())),
        }
    }
}

impl CollabRuntimeRegistry {
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn current_host(&self) -> DcResult<Arc<CollabEncryptedHost>> {
        let guard = self.lock_inner()?;
        guard.host.clone().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No active Live Share host session. Start a session first.",
            )
        })
    }

    pub fn current_guest(&self) -> DcResult<Arc<CollabEncryptedClient>> {
        let guard = self.lock_inner()?;
        guard.guest.clone().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No active Live Share guest session. Join a session first.",
            )
        })
    }

    pub fn workspace_root(&self) -> Option<PathBuf> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.workspace_root.clone())
    }

    pub fn set_host(
        &self,
        host: Arc<CollabEncryptedHost>,
        workspace_root: Option<PathBuf>,
    ) -> DcResult<()> {
        let prev_host = {
            let mut guard = self.lock_inner()?;
            if let Some(task) = guard.agent_watch_task.take() {
                task.abort();
            }
            guard.shared_agent_ids.clear();
            guard.last_presence = None;
            guard.workspace_root = workspace_root;
            if let Some(prev_guest) = guard.guest.take() {
                prev_guest.disconnect();
            }
            guard.host.replace(host)
        };
        if let Some(old) = prev_host {
            old.shutdown();
        }
        if let Ok(mut maps) = self.maps.lock() {
            maps.clear();
        }
        self.active.store(true, Ordering::Release);
        Ok(())
    }

    pub fn clear_host(&self) -> DcResult<()> {
        let prev = {
            let mut guard = self.lock_inner()?;
            if let Some(task) = guard.agent_watch_task.take() {
                task.abort();
            }
            guard.shared_agent_ids.clear();
            guard.last_presence = None;
            let prev = guard.host.take();
            if guard.guest.is_none() {
                guard.workspace_root = None;
                self.active.store(false, Ordering::Release);
            }
            prev
        };
        if let Some(old) = prev {
            old.shutdown();
        }
        if let Ok(mut maps) = self.maps.lock() {
            maps.clear();
        }
        Ok(())
    }

    pub fn set_guest(&self, guest: Arc<CollabEncryptedClient>) -> DcResult<()> {
        let prev_guest = {
            let mut guard = self.lock_inner()?;
            if let Some(task) = guard.agent_watch_task.take() {
                task.abort();
            }
            guard.shared_agent_ids.clear();
            guard.last_presence = None;
            if let Some(prev_host) = guard.host.take() {
                prev_host.shutdown();
            }
            guard.workspace_root = None;
            guard.guest.replace(guest)
        };
        if let Some(old) = prev_guest {
            old.disconnect();
        }
        if let Ok(mut maps) = self.maps.lock() {
            maps.clear();
        }
        self.active.store(true, Ordering::Release);
        Ok(())
    }

    pub fn clear_guest(&self) -> DcResult<()> {
        let prev = {
            let mut guard = self.lock_inner()?;
            guard.last_presence = None;
            let prev = guard.guest.take();
            if guard.host.is_none() {
                self.active.store(false, Ordering::Release);
            }
            prev
        };
        if let Some(old) = prev {
            old.disconnect();
        }
        if let Ok(mut maps) = self.maps.lock() {
            maps.clear();
        }
        Ok(())
    }

    pub fn bind_buffer(&self, buffer_id: &str, rel_path: &str, is_guest: bool) {
        if let Ok(mut maps) = self.maps.lock() {
            maps.bind(buffer_id, rel_path, is_guest);
        }
    }

    pub fn is_guest_buffer(&self, buffer_id: &str) -> Option<String> {
        if !self.is_active() {
            return None;
        }
        let maps = self.maps.lock().ok()?;
        if maps.guest_buffers.contains(buffer_id) {
            maps.buffer_to_rel.get(buffer_id).cloned()
        } else {
            None
        }
    }

    pub fn rel_path_for_buffer(&self, buffer_id: &str) -> Option<String> {
        if !self.is_active() {
            return None;
        }
        self.maps
            .lock()
            .ok()
            .and_then(|m| m.buffer_to_rel.get(buffer_id).cloned())
    }

    pub fn resolve_host_rel_path(&self, abs_or_rel: &Path) -> Option<String> {
        let root = self.workspace_root()?;
        if !abs_or_rel.is_absolute() {
            return Some(normalize_rel_path(&abs_or_rel.to_string_lossy()));
        }
        if let Ok(stripped) = abs_or_rel.strip_prefix(&root) {
            return Some(normalize_rel_path(&stripped.to_string_lossy()));
        }
        if let (Ok(canon_root), Ok(canon_p)) = (
            std::fs::canonicalize(&root),
            std::fs::canonicalize(abs_or_rel),
        ) && let Ok(stripped) = canon_p.strip_prefix(&canon_root)
        {
            return Some(normalize_rel_path(&stripped.to_string_lossy()));
        }
        None
    }

    pub fn set_agent_shared(&self, session_id: &str, shared: bool) {
        if let Ok(mut guard) = self.inner.lock() {
            if shared {
                guard.shared_agent_ids.insert(session_id.to_string());
            } else {
                guard.shared_agent_ids.remove(session_id);
            }
        }
    }

    pub fn is_agent_session_shared(&self, session_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.shared_agent_ids.contains(session_id))
    }

    pub fn has_any_shared_agent_sessions(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| !g.shared_agent_ids.is_empty())
    }

    pub fn set_agent_watch_task(&self, handle: JoinHandle<()>) {
        if let Ok(mut guard) = self.inner.lock()
            && let Some(prev) = guard.agent_watch_task.replace(handle)
        {
            prev.abort();
        }
    }

    pub fn stop_agent_watch_task(&self) {
        if let Ok(mut guard) = self.inner.lock()
            && let Some(prev) = guard.agent_watch_task.take()
        {
            prev.abort();
        }
    }

    pub fn has_running_agent_watch_task(&self) -> bool {
        self.inner.lock().ok().is_some_and(|g| {
            g.agent_watch_task
                .as_ref()
                .is_some_and(|h| !h.is_finished())
        })
    }

    /// Fast-pathed PTY output forwarder called from `shell_spawn_session` callback.
    pub fn publish_pty_output(&self, session_id: &str, text: &str) {
        if !self.is_active() || text.is_empty() {
            return;
        }
        let host = self.inner.lock().ok().and_then(|g| g.host.clone());
        if let Some(host) = host {
            host.publish_terminal_output(session_id, text);
        }
    }

    pub(crate) fn active_endpoints(&self) -> ActiveCollabEndpoints {
        self.inner
            .lock()
            .ok()
            .map(|g| (g.host.clone(), g.guest.clone()))
            .unwrap_or((None, None))
    }

    pub(crate) fn should_send_presence(
        &self,
        rel_path: &str,
        line: u32,
        col: u32,
        sel_end_line: Option<u32>,
        sel_end_col: Option<u32>,
    ) -> Option<ActiveCollabEndpoints> {
        let mut guard = self.inner.lock().ok()?;
        let now = Instant::now();
        if let Some(ref lp) = guard.last_presence
            && lp.rel_path == rel_path
            && lp.line == line
            && lp.col == col
            && lp.sel_end_line == sel_end_line
            && lp.sel_end_col == sel_end_col
            && now.duration_since(lp.sent_at) < Duration::from_millis(PRESENCE_THROTTLE_MS)
        {
            return None;
        }
        guard.last_presence = Some(LastPresenceStamp {
            rel_path: rel_path.to_string(),
            line,
            col,
            sel_end_line,
            sel_end_col,
            sent_at: now,
        });
        Some((guard.host.clone(), guard.guest.clone()))
    }

    fn lock_inner(&self) -> DcResult<std::sync::MutexGuard<'_, CollabRegistryInner>> {
        self.inner.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })
    }
}

// ---------------------------------------------------------------------------
// Host & Guest Rust-to-Rust Callbacks
// ---------------------------------------------------------------------------

pub(crate) struct IdeCollabHostCallbacks {
    pub(crate) editors: Arc<EditorSessionStore>,
    pub(crate) derived_hub: Arc<EditorDerivedHub>,
    pub(crate) editor_titles: Arc<Mutex<HashMap<String, String>>>,
    pub(crate) lsp: Arc<LspOrchestrator>,
    pub(crate) pty: Arc<PtyManager>,
    pub(crate) maps: Arc<Mutex<CollabBufferMaps>>,
    pub(crate) workspace_root: Option<PathBuf>,
}

impl IdeCollabHostCallbacks {
    fn matching_buffer_ids(&self, rel_path: &str) -> Vec<String> {
        let norm = normalize_rel_path(rel_path);
        let mut ids = self
            .maps
            .lock()
            .ok()
            .and_then(|m| m.rel_to_buffers.get(&norm).cloned())
            .unwrap_or_default();
        if !ids.is_empty() {
            return ids;
        }
        let Some(ref root) = self.workspace_root else {
            return ids;
        };
        let target_abs = root.join(&norm);
        for (buf_id, handle) in self.editors.snapshot_handles() {
            if let Ok(session) = handle.lock()
                && let Some(p) = session.document().path()
                && (p == target_abs.as_path()
                    || p.strip_prefix(root)
                        .ok()
                        .is_some_and(|r| normalize_rel_path(&r.to_string_lossy()) == norm))
            {
                ids.push(buf_id);
            }
        }
        ids
    }
}

impl CollabHostCallbacks for IdeCollabHostCallbacks {
    fn on_remote_deltas(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>) {
        let rope_patches = to_rope_patches(patches);
        if rope_patches.is_empty() {
            return;
        }
        let ids = self.matching_buffer_ids(rel_path);
        for buf_id in ids {
            let pushed_frame = self
                .editors
                .with_session(&buf_id, |session| {
                    session.apply_collab_patches(&rope_patches, true);
                    sync_session_mutations_to_lsp(session, &self.lsp);
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed_frame {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
                schedule_derived_and_reparse(
                    Arc::clone(&self.editors),
                    Arc::clone(&self.derived_hub),
                    buf_id,
                    false,
                );
            }
        }
    }

    fn on_file_saved(&self, rel_path: &str, _saved_by: &str) {
        let ids = self.matching_buffer_ids(rel_path);
        for buf_id in ids {
            let pushed = self
                .editors
                .with_session(&buf_id, |session| {
                    session.mark_collab_saved();
                    sync_session_save_to_lsp(session, &self.lsp);
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
            }
        }
    }

    fn on_file_renamed(&self, old_path: &str, new_path: &str) {
        let new_abs = self
            .workspace_root
            .as_ref()
            .map(|r| r.join(normalize_rel_path(new_path)))
            .unwrap_or_else(|| PathBuf::from(normalize_rel_path(new_path)));
        update_host_editor_buffers_after_rename(
            old_path,
            new_path,
            &new_abs,
            &self.editors,
            &self.editor_titles,
            &self.lsp,
            &self.maps,
        );
    }

    fn read_live_or_disk_file(
        &self,
        rel_path: &str,
        confined_abs: Option<&Path>,
    ) -> DcResult<(String, bool)> {
        for buf_id in self.matching_buffer_ids(rel_path) {
            if let Ok((text, dirty)) = self
                .editors
                .with_session(&buf_id, |s| Ok((s.text(), s.is_dirty())))
            {
                return Ok((text, dirty));
            }
        }
        DefaultHostCallbacks.read_live_or_disk_file(rel_path, confined_abs)
    }

    fn save_file_authoritative(
        &self,
        _rel_path: &str,
        confined_abs: &Path,
        text: &str,
    ) -> DcResult<()> {
        require_trusted_workspace(confined_abs)?;
        dc_core::atomic_write_bytes(confined_abs, text.as_bytes())
    }

    fn rename_file_authoritative(
        &self,
        _old_rel: &str,
        old_abs: &Path,
        _new_rel: &str,
        new_abs: &Path,
    ) -> DcResult<()> {
        require_trusted_workspace(old_abs)?;
        require_trusted_workspace(new_abs)?;
        dc_core::rename_entry(old_abs, new_abs)
    }

    fn write_shared_terminal(&self, terminal_id: &str, data: &str) -> DcResult<()> {
        if let Some(ref root) = self.workspace_root {
            require_trusted_workspace(root)?;
        }
        self.pty.write_input(terminal_id, data.as_bytes())
    }
}

pub(crate) struct IdeCollabGuestCallbacks {
    pub(crate) editors: Arc<EditorSessionStore>,
    pub(crate) derived_hub: Arc<EditorDerivedHub>,
    pub(crate) editor_titles: Arc<Mutex<HashMap<String, String>>>,
    pub(crate) maps: Arc<Mutex<CollabBufferMaps>>,
}

impl CollabGuestCallbacks for IdeCollabGuestCallbacks {
    fn on_remote_deltas(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>) {
        let rope_patches = to_rope_patches(patches);
        if rope_patches.is_empty() {
            return;
        }
        let norm = normalize_rel_path(rel_path);
        let ids = self
            .maps
            .lock()
            .ok()
            .and_then(|m| m.rel_to_buffers.get(&norm).cloned())
            .unwrap_or_default();
        for buf_id in ids {
            let pushed = self
                .editors
                .with_session(&buf_id, |session| {
                    session.apply_collab_patches(&rope_patches, true);
                    let _ = session.drain_pending_changes();
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
                schedule_derived_and_reparse(
                    Arc::clone(&self.editors),
                    Arc::clone(&self.derived_hub),
                    buf_id,
                    false,
                );
            }
        }
    }

    fn on_file_saved(&self, rel_path: &str, _saved_by: &str) {
        let norm = normalize_rel_path(rel_path);
        let ids = self
            .maps
            .lock()
            .ok()
            .and_then(|m| m.rel_to_buffers.get(&norm).cloned())
            .unwrap_or_default();
        for buf_id in ids {
            let pushed = self
                .editors
                .with_session(&buf_id, |session| {
                    session.mark_collab_saved();
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
            }
        }
    }

    fn on_file_renamed(&self, old_path: &str, new_path: &str) {
        let new_norm = normalize_rel_path(new_path);
        let new_pb = PathBuf::from(&new_norm);
        let new_title = title_for_path(&new_pb);
        let ids = self
            .maps
            .lock()
            .ok()
            .map(|mut m| m.rename_rel(old_path, &new_norm))
            .unwrap_or_default();
        for buf_id in ids {
            let _ = self.editors.with_session(&buf_id, |session| {
                session.rename_path(new_pb.clone());
                Ok(())
            });
            if let Ok(mut titles) = self.editor_titles.lock() {
                titles.insert(buf_id, new_title.clone());
            }
        }
    }

    fn on_file_closed(&self, rel_path: &str) {
        let norm = normalize_rel_path(rel_path);
        let ids = self
            .maps
            .lock()
            .ok()
            .map(|mut m| {
                let ids = m.rel_to_buffers.remove(&norm).unwrap_or_default();
                for id in &ids {
                    m.buffer_to_rel.remove(id);
                    m.guest_buffers.remove(id);
                }
                ids
            })
            .unwrap_or_default();
        for buf_id in ids {
            let pushed = self
                .editors
                .with_session(&buf_id, |session| {
                    session.set_read_only(true);
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
            }
        }
    }

    fn on_role_changed(&self, role: ParticipantRole, permissions: ParticipantPermissions) {
        let ro = role == ParticipantRole::ReadOnly || !permissions.can_edit;
        let ids: Vec<String> = self
            .maps
            .lock()
            .ok()
            .map(|m| m.guest_buffers.iter().cloned().collect())
            .unwrap_or_default();
        for buf_id in ids {
            let pushed = self
                .editors
                .with_session(&buf_id, |session| {
                    session.set_read_only(ro);
                    let (fl, vr, fc, vc) = self.derived_hub.window_for(&buf_id);
                    Ok(session.viewport_frame(fl, vr, fc, vc))
                })
                .ok();
            if let Some(frame) = pushed {
                self.derived_hub.send(
                    &buf_id,
                    EditorDerivedEvent::FrameUpdated {
                        buffer_id: buf_id.clone(),
                        frame: Box::new(frame),
                    },
                );
            }
        }
    }
}

pub(crate) fn update_host_editor_buffers_after_rename(
    old_path: &str,
    new_path: &str,
    new_abs: &Path,
    editors: &EditorSessionStore,
    editor_titles: &Mutex<HashMap<String, String>>,
    lsp: &LspOrchestrator,
    maps: &Mutex<CollabBufferMaps>,
) {
    let ids = maps
        .lock()
        .ok()
        .map(|mut m| m.rename_rel(old_path, new_path))
        .unwrap_or_default();
    let new_title = title_for_path(new_abs);
    for buf_id in ids {
        let _ = editors.with_session(&buf_id, |session| {
            let old_p = session.document().path().map(Path::to_path_buf);
            sync_session_close_to_lsp(old_p.as_deref(), lsp);
            session.rename_path(new_abs.to_path_buf());
            sync_session_open_to_lsp(session, lsp);
            Ok(())
        });
        if let Ok(mut titles) = editor_titles.lock() {
            titles.insert(buf_id, new_title.clone());
        }
    }
}

pub(crate) fn to_rope_patches(patches: Vec<CoalescedTextPatch>) -> Vec<CollabRopePatch> {
    patches
        .into_iter()
        .map(|p| CollabRopePatch {
            start_char: p.start_char,
            delete_len: p.delete_len,
            insert_text: p.insert_text,
        })
        .collect()
}
