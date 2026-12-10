//! Editor, filesystem, and Agent Session hooks bridging `BackendState` to
//! [`crate::collab_bridge::CollabRuntimeRegistry`].
//!
//! When no Live Share session is active, every editor hot-path hook checks a single
//! `AtomicBool::load(Ordering::Relaxed)` and returns immediately (~1 ns, zero locks).

use crate::collab_bridge::{CollabRuntimeRegistry, to_rope_patches};
use crate::collab_commands::{
    CollabGuestJoinRequest, CollabGuestJoinResult, CollabHostStartRequest, CollabHostStartResult,
    CollabSessionStateDto,
};
use crate::commands::{BackendState, app_config_dir};
use crate::editor_commands::{BufferSummaryDto, summarize_session, title_for_path};
use crate::remote_editor_mirror::{sync_events_to_lsp, sync_session_mutations_to_lsp};
use dc_ai::MultiSessionStore;
use dc_collab::{
    CollabConnectionMode, CollabEncryptedHost, CollabSearchHitDto, CollabSessionEvent,
    CollabSharedAgentDiffFile, CollabSharedAgentSession, CollabSharedAgentTranscriptItem,
    CollabSharedFileInfo, CollabSharedTerminalInfo, LocalCharEdit, NetworkInterfaceInfo,
};
use dc_core::DcResult;
use dc_editor_core::{DocumentMutationEvent, EditorSession};
use dc_lsp::LspOrchestrator;
use serde_json::{Value, json};
use std::path::Path;

fn extract_local_edits(events: &[DocumentMutationEvent]) -> (Vec<LocalCharEdit>, bool) {
    let mut edits = Vec::new();
    let mut had_full_reset = false;
    for ev in events {
        match ev {
            DocumentMutationEvent::Incremental { changes } => {
                for c in changes {
                    edits.push(LocalCharEdit {
                        start_char: c.start_char,
                        delete_len: c.end_char.saturating_sub(c.start_char),
                        insert_text: c.new_text.clone(),
                    });
                }
            }
            DocumentMutationEvent::FullReset => {
                had_full_reset = true;
            }
        }
    }
    (edits, had_full_reset)
}

/// Shared mutation drain called from every mutating editor command.
/// Fast-paths straight to LSP with 0 overhead when no Live Share session is active.
pub(crate) fn sync_session_mutations_lsp_and_collab(
    buffer_id: &str,
    session: &mut EditorSession,
    lsp: &LspOrchestrator,
    collab: &CollabRuntimeRegistry,
) {
    if !collab.is_active() {
        sync_session_mutations_to_lsp(session, lsp);
        return;
    }

    let events = session.drain_pending_changes();
    let (edits, had_full_reset) = extract_local_edits(&events);

    if let Some(rel_path) = ensure_buffer_rel_path(buffer_id, session, collab) {
        let (host_opt, guest_opt) = collab.active_endpoints();
        if let Some(host) = host_opt {
            if had_full_reset {
                let _ = host.share_file_from_rope(&rel_path, &session.text(), session.is_dirty());
            } else if !edits.is_empty() {
                let _ = host.host_apply_local_edits(&rel_path, &edits);
            }
        } else if let Some(guest) = guest_opt
            && !edits.is_empty()
        {
            let _ = guest.guest_apply_local_edits(&rel_path, &edits);
        }
        push_throttled_caret_presence(&rel_path, session, collab);
    }

    sync_events_to_lsp(session, lsp, events);
}

/// Handles per-site CRDT Undo/Redo directly in Rust for collab-bound buffers so local Undo/Redo
/// NEVER reverts a remote participant's edits. Returns `true` if handled via CRDT.
pub(crate) fn try_collab_undo_or_redo(
    buffer_id: &str,
    is_undo: bool,
    session: &mut EditorSession,
    lsp: &LspOrchestrator,
    collab: &CollabRuntimeRegistry,
) -> bool {
    if !collab.is_active() {
        return false;
    }
    let Some(rel_path) = ensure_buffer_rel_path(buffer_id, session, collab) else {
        return false;
    };
    let (host_opt, guest_opt) = collab.active_endpoints();
    let patches = if let Some(host) = host_opt {
        if is_undo {
            host.host_local_undo(&rel_path).ok()
        } else {
            host.host_local_redo(&rel_path).ok()
        }
    } else if let Some(guest) = guest_opt {
        if session.is_read_only() {
            return true;
        }
        if is_undo {
            guest.guest_local_undo(&rel_path).ok()
        } else {
            guest.guest_local_redo(&rel_path).ok()
        }
    } else {
        return false;
    };

    if let Some(patches) = patches {
        let rope_patches = to_rope_patches(patches);
        if !rope_patches.is_empty() {
            session.apply_collab_patches(&rope_patches, false);
            sync_session_mutations_to_lsp(session, lsp);
        }
        push_throttled_caret_presence(&rel_path, session, collab);
        return true;
    }
    false
}

/// Pushes throttled Rust-side caret/selection presence when the user moves the cursor.
pub(crate) fn on_editor_caret_moved(
    buffer_id: &str,
    session: &EditorSession,
    collab: &CollabRuntimeRegistry,
) {
    if !collab.is_active() {
        return;
    }
    if let Some(rel_path) = ensure_buffer_rel_path(buffer_id, session, collab) {
        push_throttled_caret_presence(&rel_path, session, collab);
    }
}

fn ensure_buffer_rel_path(
    buffer_id: &str,
    session: &EditorSession,
    collab: &CollabRuntimeRegistry,
) -> Option<String> {
    if let Some(existing) = collab.rel_path_for_buffer(buffer_id) {
        return Some(existing);
    }
    let host = collab.current_host().ok()?;
    let doc_path = session.document().path()?;
    let rel = collab.resolve_host_rel_path(doc_path)?;
    if host.path_guard().ok()?.validate_read_path(&rel).is_err() {
        return None;
    }
    let _ = host.share_file_from_rope(&rel, &session.text(), session.is_dirty());
    collab.bind_buffer(buffer_id, &rel, false);
    Some(rel)
}

fn push_throttled_caret_presence(
    rel_path: &str,
    session: &EditorSession,
    collab: &CollabRuntimeRegistry,
) {
    let caret = session.primary_caret();
    let line = u32::try_from(caret.head.line).unwrap_or(u32::MAX);
    let col = u32::try_from(caret.head.column).unwrap_or(u32::MAX);
    let (sel_end_line, sel_end_col) = if caret.is_empty() {
        (None, None)
    } else {
        (
            Some(u32::try_from(caret.anchor.line).unwrap_or(u32::MAX)),
            Some(u32::try_from(caret.anchor.column).unwrap_or(u32::MAX)),
        )
    };

    let Some((host_opt, guest_opt)) =
        collab.should_send_presence(rel_path, line, col, sel_end_line, sel_end_col)
    else {
        return;
    };

    if let Some(host) = host_opt {
        let _ =
            host.host_update_presence(rel_path.to_string(), line, col, sel_end_line, sel_end_col);
    } else if let Some(guest) = guest_opt {
        let _ = guest.send_presence(rel_path.to_string(), line, col, sel_end_line, sel_end_col);
    }
}

/// Auto-shares an opened Host buffer into the active Live Share session (respecting `.dccollabignore`).
pub(crate) fn on_editor_opened_for_collab(buffer_id: &str, state: &BackendState) {
    if !state.collab_registry.is_active() {
        return;
    }
    let Ok(host) = state.collab_registry.current_host() else {
        return;
    };
    let info = state
        .editors
        .with_session(buffer_id, |s| {
            Ok((
                s.document().path().map(Path::to_path_buf),
                s.text(),
                s.is_dirty(),
            ))
        })
        .ok();
    if let Some((Some(path), text, dirty)) = info
        && let Some(rel) = state.collab_registry.resolve_host_rel_path(&path)
        && host.share_file_from_rope(&rel, &text, dirty).is_ok()
    {
        state.collab_registry.bind_buffer(buffer_id, &rel, false);
    }
}

/// Shares all currently open allowed Host buffers when a Live Share host session starts.
pub(crate) fn share_all_open_host_buffers(state: &BackendState, host: &CollabEncryptedHost) {
    for (buf_id, handle) in state.editors.snapshot_handles() {
        let info = handle.lock().ok().and_then(|s| {
            let path = s.document().path()?.to_path_buf();
            Some((path, s.text(), s.is_dirty()))
        });
        if let Some((path, text, dirty)) = info
            && let Some(rel) = state.collab_registry.resolve_host_rel_path(&path)
            && host.share_file_from_rope(&rel, &text, dirty).is_ok()
        {
            state.collab_registry.bind_buffer(&buf_id, &rel, false);
        }
    }
}

/// Unbinds a closed buffer and notifies guests when the Host closes its last view of a file.
pub(crate) fn on_editor_closed_for_collab(buffer_id: &str, state: &BackendState) {
    if !state.collab_registry.is_active() {
        return;
    }
    let unbound = state
        .collab_registry
        .maps
        .lock()
        .ok()
        .and_then(|mut m| m.unbind(buffer_id));
    if let Some((rel_path, should_notify_host_close)) = unbound
        && should_notify_host_close
        && let Ok(host) = state.collab_registry.current_host()
    {
        let _ = host.host_notify_file_closed(&rel_path);
    }
}

/// Routes `editor_save_file` for Guest collab buffers through the Host (`RequestSave`),
/// enforcing Host-side RBAC, confinement, `.dccollabignore`, and Workspace Trust!
pub(crate) async fn try_guest_save_collab_buffer(
    buffer_id: &str,
    state: &BackendState,
) -> Option<DcResult<BufferSummaryDto>> {
    let rel_path = state.collab_registry.is_guest_buffer(buffer_id)?;
    let guest = match state.collab_registry.current_guest() {
        Ok(g) => g,
        Err(err) => return Some(Err(err)),
    };
    if let Err(err) = guest.request_save_file(&rel_path).await {
        return Some(Err(err));
    }
    let title = state
        .editor_titles
        .lock()
        .ok()
        .and_then(|t| t.get(buffer_id).cloned())
        .unwrap_or_else(|| title_for_path(Path::new(&rel_path)));
    let res = state.editors.with_session(buffer_id, |session| {
        session.mark_collab_saved();
        Ok(summarize_session(buffer_id, &title, session))
    });
    Some(res)
}

/// Broadcasts `FileSaved` from Host to all guests when the Host saves a shared file.
pub(crate) fn on_host_saved_file(saved_path: &Path, state: &BackendState) {
    if !state.collab_registry.is_active() {
        return;
    }
    if let Ok(host) = state.collab_registry.current_host()
        && let Some(rel) = state.collab_registry.resolve_host_rel_path(saved_path)
    {
        let _ = host.host_notify_file_saved(&rel);
    }
}

/// Broadcasts `FileRenamed` from Host to all guests when `rename_fs_entry`/`move_fs_entry` runs.
pub(crate) fn on_host_fs_renamed(old_path: &Path, new_path: &Path, state: &BackendState) {
    if !state.collab_registry.is_active() {
        return;
    }
    if let Ok(host) = state.collab_registry.current_host()
        && let (Some(old_rel), Some(new_rel)) = (
            state.collab_registry.resolve_host_rel_path(old_path),
            state.collab_registry.resolve_host_rel_path(new_path),
        )
    {
        let _ = host.host_notify_file_renamed(&old_rel, &new_rel);
        if let Ok(mut maps) = state.collab_registry.maps.lock() {
            let _ = maps.rename_rel(&old_rel, &new_rel);
        }
    }
}

/// Builds a sanitized read-only [`CollabSharedAgentSession`] from Prompt 015's [`MultiSessionStore`].
pub(crate) fn build_shared_agent_snapshot(
    workspace_root: &Path,
    session_id: &str,
) -> DcResult<CollabSharedAgentSession> {
    let store = MultiSessionStore::new(app_config_dir().join("agent-sessions-hub"));
    let session = store.load_session(workspace_root, session_id)?;
    let transcript = session
        .transcript
        .iter()
        .rev()
        .take(80)
        .rev()
        .map(|entry| CollabSharedAgentTranscriptItem {
            id: entry.id.clone(),
            kind: format!("{:?}", entry.kind).to_ascii_lowercase(),
            text: entry.text.clone(),
            timestamp_ms: entry.timestamp_ms,
        })
        .collect();
    let diffs = session
        .change_set
        .as_ref()
        .map(|cs| {
            cs.files
                .iter()
                .map(|f| {
                    let mut preview = String::new();
                    for h in &f.hunks {
                        preview.push_str(&format!(
                            "@@ -{},{} +{},{} @@\n",
                            h.old_start, h.old_lines, h.new_start, h.new_lines
                        ));
                        for l in h.old_text.lines() {
                            preview.push('-');
                            preview.push_str(l);
                            preview.push('\n');
                        }
                        for l in h.new_text.lines() {
                            preview.push('+');
                            preview.push_str(l);
                            preview.push('\n');
                        }
                    }
                    if preview.is_empty() {
                        preview = format!("+{} / -{} lines", f.added_lines, f.removed_lines);
                    }
                    CollabSharedAgentDiffFile {
                        path: f.file_path.clone(),
                        status: format!("{:?}", f.status).to_ascii_lowercase(),
                        unified_diff: preview,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(CollabSharedAgentSession {
        session_id: session.id,
        title: session.title,
        engine: session.agent_label,
        status: format!("{:?}", session.status).to_ascii_lowercase(),
        pending_approvals_count: usize::from(session.pending_approval.is_some()),
        host_approval_only: true,
        transcript,
        diffs,
        updated_at_ms: session.updated_at_ms,
    })
}

pub fn collab_ipc_ts_declarations() -> Vec<(String, String)> {
    use ts_rs::TS;
    let cfg = ts_rs::Config::default();
    vec![
        (
            "CollabConnectionMode".to_string(),
            CollabConnectionMode::decl(&cfg),
        ),
        (
            "NetworkInterfaceInfo".to_string(),
            NetworkInterfaceInfo::decl(&cfg),
        ),
        (
            "CollabSharedFileInfo".to_string(),
            CollabSharedFileInfo::decl(&cfg),
        ),
        (
            "CollabSearchHitDto".to_string(),
            CollabSearchHitDto::decl(&cfg),
        ),
        (
            "CollabSharedTerminalInfo".to_string(),
            CollabSharedTerminalInfo::decl(&cfg),
        ),
        (
            "CollabSharedAgentDiffFile".to_string(),
            CollabSharedAgentDiffFile::decl(&cfg),
        ),
        (
            "CollabSharedAgentTranscriptItem".to_string(),
            CollabSharedAgentTranscriptItem::decl(&cfg),
        ),
        (
            "CollabSharedAgentSession".to_string(),
            CollabSharedAgentSession::decl(&cfg),
        ),
        (
            "CollabSessionEvent".to_string(),
            CollabSessionEvent::decl(&cfg),
        ),
        (
            "CollabHostStartRequest".to_string(),
            CollabHostStartRequest::decl(&cfg),
        ),
        (
            "CollabHostStartResult".to_string(),
            CollabHostStartResult::decl(&cfg),
        ),
        (
            "CollabGuestJoinRequest".to_string(),
            CollabGuestJoinRequest::decl(&cfg),
        ),
        (
            "CollabGuestJoinResult".to_string(),
            CollabGuestJoinResult::decl(&cfg),
        ),
        (
            "CollabSessionStateDto".to_string(),
            CollabSessionStateDto::decl(&cfg),
        ),
    ]
}

pub fn collab_ipc_golden_fixtures() -> Value {
    json!({
        "networkInterface": NetworkInterfaceInfo {
            name: "en0".to_string(),
            ip: "192.168.1.42".to_string(),
            is_loopback: false,
            is_ipv6: false,
        },
        "sharedFile": CollabSharedFileInfo {
            rel_path: "src/main.ts".to_string(),
            dirty: false,
            open_on_host: true,
        },
        "sharedTerminal": CollabSharedTerminalInfo {
            terminal_id: "term-1".to_string(),
            title: "zsh".to_string(),
            shared: true,
            read_only_by_default: true,
        },
        "sharedAgent": CollabSharedAgentSession {
            session_id: "agent-1".to_string(),
            title: "Code Review".to_string(),
            engine: "Claude Code".to_string(),
            status: "running".to_string(),
            pending_approvals_count: 1,
            host_approval_only: true,
            transcript: vec![CollabSharedAgentTranscriptItem {
                id: "t1".to_string(),
                kind: "assistant".to_string(),
                text: "Reviewing src/main.ts".to_string(),
                timestamp_ms: 1_700_000_000_000,
            }],
            diffs: vec![CollabSharedAgentDiffFile {
                path: "src/main.ts".to_string(),
                status: "pending".to_string(),
                unified_diff: "+export const ok = true;\n".to_string(),
            }],
            updated_at_ms: 1_700_000_000_000,
        },
        "guestJoinResult": CollabGuestJoinResult {
            request_id: "req-1".to_string(),
            room_id: "dc-room-001".to_string(),
            mode: CollabConnectionMode::Relay,
        },
    })
}
