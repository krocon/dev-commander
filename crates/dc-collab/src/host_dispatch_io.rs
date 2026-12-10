//! Blocking disk/search/terminal callbacks and async file/search/terminal dispatchers for
//! [`crate::host_engine::CollabEncryptedHost`].
//!
//! Every `validate_read_path` / `validate_guest_write_path` check (which performs canonical
//! filesystem symlink resolution) executes inside `tokio::task::spawn_blocking` with ZERO
//! `std::sync::Mutex` held across `.await`.

use crate::crdt::RgaDocument;
use crate::host_engine::{HostSharedState, OutboundWireTx, enqueue_wire};
use crate::protocol::{CollabSearchHitDto, CollabSessionEvent, CollabSharedFileInfo, CollabWireV2};
use crate::security_guard::sanitize_collab_stream_output;
use crate::session::ParticipantRole;
use dc_core::{
    DcError, DcErrorCode, DcResult, SearchScope, WorkspaceSearchOptions, search_workspace,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Host-side callbacks coupling [`crate::host_engine::CollabEncryptedHost`] directly to the IDE's
/// Rust Rope, FS, PTY, and Workspace Trust checks without any Tauri dependency in `dc-collab`.
pub trait CollabHostCallbacks: Send + Sync + 'static {
    fn on_remote_deltas(&self, _rel_path: &str, _patches: Vec<crate::delta::CoalescedTextPatch>) {}
    fn on_file_saved(&self, _rel_path: &str, _saved_by: &str) {}
    fn on_file_renamed(&self, _old_path: &str, _new_path: &str) {}

    fn read_live_or_disk_file(
        &self,
        _rel_path: &str,
        confined_abs: Option<&Path>,
    ) -> DcResult<(String, bool)> {
        let Some(path) = confined_abs else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                "No workspace root configured on host",
            ));
        };
        let text = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
        Ok((text, false))
    }

    fn save_file_authoritative(
        &self,
        _rel_path: &str,
        confined_abs: &Path,
        text: &str,
    ) -> DcResult<()> {
        dc_core::atomic_write_bytes(confined_abs, text.as_bytes())
    }

    fn rename_file_authoritative(
        &self,
        _old_rel: &str,
        old_abs: &Path,
        _new_rel: &str,
        new_abs: &Path,
    ) -> DcResult<()> {
        std::fs::rename(old_abs, new_abs).map_err(|err| DcError::from_io(err, old_abs))
    }

    fn list_workspace_files(&self, root: &Path) -> DcResult<Vec<String>> {
        let entries = dc_core::list_workspace_files(root, "", 2000)?;
        Ok(entries.into_iter().map(|e| e.rel_path).collect())
    }

    fn search_workspace(
        &self,
        root: &Path,
        query: &str,
        case_sensitive: bool,
        regex: bool,
        max_results: usize,
    ) -> DcResult<Vec<CollabSearchHitDto>> {
        let opts = WorkspaceSearchOptions {
            query: query.to_string(),
            case_sensitive,
            whole_word: false,
            regex,
            file_masks: Vec::new(),
            scope: SearchScope::Project,
            max_results: max_results.clamp(1, 500),
        };
        let hits = Mutex::new(Vec::new());
        search_workspace(root, &opts, None, |hit| {
            if let Ok(mut guard) = hits.lock() {
                guard.push(CollabSearchHitDto {
                    file_path: hit.rel_path,
                    line_number: hit.line_number,
                    column: hit.column,
                    line_text: hit.line_text,
                });
            }
        })?;
        Ok(hits.into_inner().unwrap_or_default())
    }

    fn write_shared_terminal(&self, _terminal_id: &str, _data: &str) -> DcResult<()> {
        Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "No terminal backend attached to Live Share host",
        ))
    }
}

/// Default pure-Rust filesystem callbacks used by standalone hosts and tests.
#[derive(Debug, Default)]
pub struct DefaultHostCallbacks;

impl CollabHostCallbacks for DefaultHostCallbacks {}

pub(crate) async fn handle_open_file(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    file_path: String,
) {
    let (path_guard, cb) = {
        let Ok(guard) = shared.lock() else { return };
        (guard.path_guard.clone(), Arc::clone(&guard.callbacks))
    };
    let fp_for_val = file_path.clone();
    let validated =
        tokio::task::spawn_blocking(move || path_guard.validate_read_path(&fp_for_val)).await;
    let (norm, abs) = match validated {
        Ok(Ok(v)) => v,
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path,
                    ok: false,
                    dirty: false,
                    ops: Vec::new(),
                    error: Some(err.message),
                },
            );
            return;
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path,
                    ok: false,
                    dirty: false,
                    ops: Vec::new(),
                    error: Some(format!("Path validation task failed: {err}")),
                },
            );
            return;
        }
    };

    {
        let Ok(guard) = shared.lock() else { return };
        if let Some(existing) = guard.docs.get(&norm) {
            let dirty = guard.file_meta.get(&norm).is_some_and(|m| m.dirty);
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path: norm,
                    ok: true,
                    dirty,
                    ops: existing.history_ops().to_vec(),
                    error: None,
                },
            );
            return;
        }
    }

    let norm_clone = norm.clone();
    let loaded =
        tokio::task::spawn_blocking(move || cb.read_live_or_disk_file(&norm_clone, abs.as_deref()))
            .await;
    match loaded {
        Ok(Ok((text, dirty))) => {
            let Ok(mut guard) = shared.lock() else { return };
            // Re-check in case another peer opened the same file while we were reading disk.
            if let Some(existing) = guard.docs.get(&norm) {
                let live_dirty = guard.file_meta.get(&norm).is_some_and(|m| m.dirty);
                enqueue_wire(
                    out_tx,
                    CollabWireV2::OpenFileResponse {
                        request_id,
                        file_path: norm,
                        ok: true,
                        dirty: live_dirty,
                        ops: existing.history_ops().to_vec(),
                        error: None,
                    },
                );
                return;
            }
            let doc = RgaDocument::from_initial_text(1, &text);
            let ops = doc.snapshot_ops();
            guard.docs.insert(norm.clone(), doc);
            guard.file_meta.insert(
                norm.clone(),
                CollabSharedFileInfo {
                    rel_path: norm.clone(),
                    dirty,
                    open_on_host: false,
                },
            );
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path: norm.clone(),
                    ok: true,
                    dirty,
                    ops: ops.clone(),
                    error: None,
                },
            );
            guard.broadcast_to_admitted(
                Some(peer_id),
                CollabWireV2::FileOpened {
                    file_path: norm,
                    ops,
                    dirty,
                },
            );
            guard.emit_snapshot();
        }
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path: norm,
                    ok: false,
                    dirty: false,
                    ops: Vec::new(),
                    error: Some(err.message),
                },
            );
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::OpenFileResponse {
                    request_id,
                    file_path: norm,
                    ok: false,
                    dirty: false,
                    ops: Vec::new(),
                    error: Some(format!("Host open task failed: {err}")),
                },
            );
        }
    }
}

pub(crate) async fn handle_save_request(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    file_path: String,
) {
    let auth_and_guard: DcResult<(
        crate::security_guard::CollabPathGuard,
        Arc<dyn CollabHostCallbacks>,
    )> = {
        let Ok(guard) = shared.lock() else { return };
        (|| {
            let participant = guard.participant_by_id(peer_id).ok_or_else(|| {
                DcError::new(DcErrorCode::PermissionDenied, "Participant not admitted")
            })?;
            if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host rejected save: participant is read-only",
                ));
            }
            Ok((guard.path_guard.clone(), Arc::clone(&guard.callbacks)))
        })()
    };

    let (path_guard, cb) = match auth_and_guard {
        Ok(v) => v,
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path,
                    ok: false,
                    error: Some(err.message),
                },
            );
            return;
        }
    };

    let fp_for_val = file_path.clone();
    let validated =
        tokio::task::spawn_blocking(move || path_guard.validate_guest_write_path(&fp_for_val))
            .await;
    let (norm, abs) = match validated {
        Ok(Ok((norm, Some(abs)))) => (norm, abs),
        Ok(Ok((_, None))) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path,
                    ok: false,
                    error: Some("Host has no workspace root bound for saving files".to_string()),
                },
            );
            return;
        }
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path,
                    ok: false,
                    error: Some(err.message),
                },
            );
            return;
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path,
                    ok: false,
                    error: Some(format!("Save validation task failed: {err}")),
                },
            );
            return;
        }
    };

    let text: DcResult<String> = {
        let Ok(guard) = shared.lock() else { return };
        (|| {
            let participant = guard.participant_by_id(peer_id).ok_or_else(|| {
                DcError::new(DcErrorCode::PermissionDenied, "Participant not admitted")
            })?;
            if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host rejected save: participant is read-only",
                ));
            }
            guard.docs.get(&norm).map(RgaDocument::text).ok_or_else(|| {
                DcError::with_path(
                    DcErrorCode::NotFound,
                    "Shared file is not loaded on host",
                    &norm,
                )
            })
        })()
    };
    let text = match text {
        Ok(t) => t,
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path: norm,
                    ok: false,
                    error: Some(err.message),
                },
            );
            return;
        }
    };

    let norm_c = norm.clone();
    let cb_save = Arc::clone(&cb);
    let save_res =
        tokio::task::spawn_blocking(move || cb_save.save_file_authoritative(&norm_c, &abs, &text))
            .await;
    match save_res {
        Ok(Ok(())) => {
            {
                let Ok(mut guard) = shared.lock() else { return };
                if let Some(meta) = guard.file_meta.get_mut(&norm) {
                    meta.dirty = false;
                }
                guard.broadcast_to_admitted(
                    None,
                    CollabWireV2::FileSaved {
                        file_path: norm.clone(),
                        saved_by: peer_id.to_string(),
                    },
                );
                let _ = guard.events_tx.send(CollabSessionEvent::FileSaved {
                    file_path: norm.clone(),
                    saved_by: peer_id.to_string(),
                });
                guard.emit_snapshot();
            }
            cb.on_file_saved(&norm, peer_id);
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path: norm,
                    ok: true,
                    error: None,
                },
            );
        }
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path: norm,
                    ok: false,
                    error: Some(err.message),
                },
            );
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SaveResult {
                    request_id,
                    file_path: norm,
                    ok: false,
                    error: Some(format!("Host save task failed: {err}")),
                },
            );
        }
    }
}

pub(crate) async fn handle_rename_request(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    old_path: String,
    new_path: String,
) {
    let auth: DcResult<(
        crate::security_guard::CollabPathGuard,
        Arc<dyn CollabHostCallbacks>,
    )> = {
        let Ok(guard) = shared.lock() else { return };
        (|| {
            let participant = guard.participant_by_id(peer_id).ok_or_else(|| {
                DcError::new(DcErrorCode::PermissionDenied, "Participant not admitted")
            })?;
            if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host rejected rename: participant is read-only",
                ));
            }
            Ok((guard.path_guard.clone(), Arc::clone(&guard.callbacks)))
        })()
    };

    let (path_guard, cb) = match auth {
        Ok(v) => v,
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path,
                    new_path,
                    ok: false,
                    error: Some(err.message),
                },
            );
            return;
        }
    };

    let old_for_val = old_path.clone();
    let new_for_val = new_path.clone();
    let validated = tokio::task::spawn_blocking(move || {
        let (old_norm, old_abs_opt) = path_guard.validate_guest_write_path(&old_for_val)?;
        let (new_norm, new_abs_opt) = path_guard.validate_guest_write_path(&new_for_val)?;
        let (Some(old_abs), Some(new_abs)) = (old_abs_opt, new_abs_opt) else {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Host has no workspace root bound for renaming files",
            ));
        };
        Ok::<(String, PathBuf, String, PathBuf), DcError>((old_norm, old_abs, new_norm, new_abs))
    })
    .await;

    let (old_norm, old_abs, new_norm, new_abs) = match validated {
        Ok(Ok(v)) => v,
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path,
                    new_path,
                    ok: false,
                    error: Some(err.message),
                },
            );
            return;
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path,
                    new_path,
                    ok: false,
                    error: Some(format!("Rename validation task failed: {err}")),
                },
            );
            return;
        }
    };

    let old_c = old_norm.clone();
    let new_c = new_norm.clone();
    let cb_ren = Arc::clone(&cb);
    let ren_res = tokio::task::spawn_blocking(move || {
        cb_ren.rename_file_authoritative(&old_c, &old_abs, &new_c, &new_abs)
    })
    .await;
    match ren_res {
        Ok(Ok(())) => {
            {
                let Ok(mut guard) = shared.lock() else { return };
                if let Some(doc) = guard.docs.remove(&old_norm) {
                    guard.docs.insert(new_norm.clone(), doc);
                }
                if let Some(mut meta) = guard.file_meta.remove(&old_norm) {
                    meta.rel_path = new_norm.clone();
                    guard.file_meta.insert(new_norm.clone(), meta);
                }
                guard.broadcast_to_admitted(
                    None,
                    CollabWireV2::FileRenamed {
                        old_path: old_norm.clone(),
                        new_path: new_norm.clone(),
                    },
                );
                let _ = guard.events_tx.send(CollabSessionEvent::FileRenamed {
                    old_path: old_norm.clone(),
                    new_path: new_norm.clone(),
                });
                guard.emit_snapshot();
            }
            cb.on_file_renamed(&old_norm, &new_norm);
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path: old_norm,
                    new_path: new_norm,
                    ok: true,
                    error: None,
                },
            );
        }
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path: old_norm,
                    new_path: new_norm,
                    ok: false,
                    error: Some(err.message),
                },
            );
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::RenameResult {
                    request_id,
                    old_path: old_norm,
                    new_path: new_norm,
                    ok: false,
                    error: Some(format!("Host rename task failed: {err}")),
                },
            );
        }
    }
}

pub(crate) async fn handle_search_request(
    shared: &Arc<Mutex<HostSharedState>>,
    out_tx: &OutboundWireTx,
    request_id: String,
    query: String,
    case_sensitive: bool,
    regex: bool,
    max_results: usize,
) {
    let (guard_clone, cb) = {
        let Ok(guard) = shared.lock() else { return };
        (guard.path_guard.clone(), Arc::clone(&guard.callbacks))
    };
    let res = tokio::task::spawn_blocking(move || {
        let Some(root) = guard_clone.workspace_root() else {
            return Ok(Vec::new());
        };
        let raw = cb.search_workspace(root, &query, case_sensitive, regex, max_results)?;
        let filtered = raw
            .into_iter()
            .filter(|hit| guard_clone.validate_read_path(&hit.file_path).is_ok())
            .map(|mut hit| {
                hit.line_text = sanitize_collab_stream_output(&hit.line_text);
                hit
            })
            .collect();
        Ok::<Vec<CollabSearchHitDto>, DcError>(filtered)
    })
    .await;
    match res {
        Ok(Ok(hits)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SearchResult {
                    request_id,
                    hits,
                    error: None,
                },
            );
        }
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SearchResult {
                    request_id,
                    hits: Vec::new(),
                    error: Some(err.message),
                },
            );
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::SearchResult {
                    request_id,
                    hits: Vec::new(),
                    error: Some(format!("Search task failed: {err}")),
                },
            );
        }
    }
}

pub(crate) async fn handle_terminal_write(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    terminal_id: String,
    data: String,
) {
    let check: DcResult<Arc<dyn CollabHostCallbacks>> = {
        let Ok(guard) = shared.lock() else { return };
        (|| {
            let _participant = guard.participant_by_id(peer_id).ok_or_else(|| {
                DcError::new(DcErrorCode::PermissionDenied, "Participant not admitted")
            })?;
            if !guard
                .shared_terminals
                .get(&terminal_id)
                .is_some_and(|t| t.shared)
            {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host rejected terminal write: terminal session is not shared",
                ));
            }
            if !guard.has_terminal_write_access(peer_id, &terminal_id) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Host rejected terminal write: shared terminal '{terminal_id}' is read-only for this guest"
                    ),
                ));
            }
            Ok(Arc::clone(&guard.callbacks))
        })()
    };

    match check {
        Ok(cb) => {
            let tid = terminal_id.clone();
            let res =
                tokio::task::spawn_blocking(move || cb.write_shared_terminal(&tid, &data)).await;
            match res {
                Ok(Ok(())) => {
                    enqueue_wire(
                        out_tx,
                        CollabWireV2::TerminalWriteResult {
                            request_id,
                            terminal_id,
                            ok: true,
                            error: None,
                        },
                    );
                }
                Ok(Err(err)) => {
                    enqueue_wire(
                        out_tx,
                        CollabWireV2::TerminalWriteResult {
                            request_id,
                            terminal_id,
                            ok: false,
                            error: Some(err.message),
                        },
                    );
                }
                Err(err) => {
                    enqueue_wire(
                        out_tx,
                        CollabWireV2::TerminalWriteResult {
                            request_id,
                            terminal_id,
                            ok: false,
                            error: Some(format!("Terminal write task failed: {err}")),
                        },
                    );
                }
            }
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::TerminalWriteResult {
                    request_id,
                    terminal_id,
                    ok: false,
                    error: Some(err.message),
                },
            );
        }
    }
}
