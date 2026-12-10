//! Host-authoritative encrypted message dispatcher, RBAC enforcement, reconnect catch-up,
//! and blocking disk/search/terminal delegation for [`crate::host_engine::CollabEncryptedHost`].

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::EncryptedFrameEnvelope;
use crate::delta::{CoalescedTextPatch, coalesce_deltas};
use crate::host_engine::{HostSharedState, OutboundWireTx, PeerSlot};
use crate::protocol::{CollabSearchHitDto, CollabSessionEvent, CollabSharedFileInfo, CollabWireV2};
use crate::security_guard::{normalize_rel_path, sanitize_collab_stream_output};
use crate::session::{ParticipantRole, RemotePresence};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(crate) async fn dispatch_incoming_envelope(
    shared: &Arc<Mutex<HostSharedState>>,
    conn_id: &str,
    out_tx: &OutboundWireTx,
    envelope: EncryptedFrameEnvelope,
) {
    let (decoded, participant_id_opt) = {
        let Ok(mut guard) = shared.lock() else { return };
        if envelope.sender_id == "host" {
            let _ = out_tx.send(CollabWireV2::Error {
                code: "permissionDenied".to_string(),
                message: "Guest cannot impersonate host sender_id".to_string(),
            });
            return;
        }
        let pid_opt = guard
            .slots
            .get(conn_id)
            .and_then(|s| s.participant_id.clone());
        let expected_sender = guard.slots.get(conn_id).map(|slot| {
            slot.participant_id
                .clone()
                .unwrap_or_else(|| slot.ephemeral_sender_id.clone())
        });
        let verified_expected = pid_opt.as_deref().or(expected_sender.as_deref());
        match guard
            .cipher
            .open_json::<CollabWireV2>(verified_expected, &envelope)
        {
            Ok(msg) => (msg, pid_opt),
            Err(err) => {
                let _ = out_tx.send(CollabWireV2::Error {
                    code: format!("{:?}", err.code),
                    message: err.message,
                });
                return;
            }
        }
    };

    if participant_id_opt.is_none() {
        match decoded {
            CollabWireV2::JoinRequest {
                invite_token,
                guest_name,
                fingerprint,
                requested_role,
            } => {
                let Ok(mut guard) = shared.lock() else { return };
                match guard.host.request_join(
                    &invite_token,
                    guest_name,
                    fingerprint,
                    requested_role,
                    now_epoch_ms(),
                ) {
                    Ok(pending) => {
                        let req_id = pending.request_id.clone();
                        let session_id = guard.host.session_id().to_string();
                        guard.slots.insert(
                            conn_id.to_string(),
                            PeerSlot {
                                ephemeral_sender_id: envelope.sender_id,
                                participant_id: None,
                                pending_request_id: Some(req_id.clone()),
                                tx: out_tx.clone(),
                            },
                        );
                        guard
                            .request_to_conn
                            .insert(req_id.clone(), conn_id.to_string());
                        let _ = out_tx.send(CollabWireV2::JoinPending {
                            request_id: req_id,
                            session_id,
                        });
                        guard.emit_snapshot();
                    }
                    Err(err) => {
                        let _ = out_tx.send(CollabWireV2::JoinRejected {
                            reason: err.message,
                        });
                    }
                }
            }
            CollabWireV2::ResumeSession {
                invite_token,
                participant_id,
                guest_name,
                fingerprint,
                pending_ops,
            } => {
                handle_resume_session(
                    shared,
                    conn_id,
                    out_tx,
                    &invite_token,
                    &participant_id,
                    &guest_name,
                    &fingerprint,
                    pending_ops,
                );
            }
            _ => {
                let _ = out_tx.send(CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "Guest must complete approved JoinRequest before sending frames"
                        .to_string(),
                });
            }
        }
        return;
    }

    let peer_id = participant_id_opt.unwrap_or_default();
    handle_authenticated_guest_message(shared, &peer_id, out_tx, decoded).await;
}

#[allow(clippy::too_many_arguments)]
fn handle_resume_session(
    shared: &Arc<Mutex<HostSharedState>>,
    conn_id: &str,
    out_tx: &OutboundWireTx,
    invite_token: &str,
    participant_id: &str,
    guest_name: &str,
    fingerprint: &str,
    pending_ops: BTreeMap<String, Vec<CrdtOp>>,
) {
    let (cb, remote_callbacks) = {
        let Ok(mut guard) = shared.lock() else { return };
        if invite_token != guard.host.invite_token() {
            let _ = out_tx.send(CollabWireV2::JoinRejected {
                reason: "Invalid invite token on reconnect".to_string(),
            });
            return;
        }
        let Some(prev) = guard.disconnected_participants.remove(participant_id) else {
            let _ = out_tx.send(CollabWireV2::JoinRejected {
                reason: "Participant session cannot be resumed; submit a fresh join request"
                    .to_string(),
            });
            return;
        };
        if prev.fingerprint != fingerprint || prev.name != guest_name {
            guard
                .disconnected_participants
                .insert(participant_id.to_string(), prev);
            let _ = out_tx.send(CollabWireV2::JoinRejected {
                reason: "Reconnect identity mismatch".to_string(),
            });
            return;
        }

        let req = match guard.host.request_join(
            invite_token,
            prev.name.clone(),
            prev.fingerprint.clone(),
            prev.role,
            now_epoch_ms(),
        ) {
            Ok(r) => r,
            Err(err) => {
                let _ = out_tx.send(CollabWireV2::JoinRejected {
                    reason: err.message,
                });
                return;
            }
        };
        let Ok(admitted) =
            guard
                .host
                .approve_guest(&req.request_id, prev.role, Some(prev.permissions))
        else {
            return;
        };

        let mut remote_callbacks: Vec<(String, Vec<CoalescedTextPatch>)> = Vec::new();
        if prev.role != ParticipantRole::ReadOnly && prev.permissions.can_edit {
            for (file_path, ops) in pending_ops {
                let Ok((norm, _)) = guard.path_guard.validate_guest_write_path(&file_path) else {
                    continue;
                };
                let mut accepted = Vec::new();
                let mut all_deltas = Vec::new();
                if let Some(doc) = guard.docs.get_mut(&norm) {
                    for op in ops {
                        if op.author_site() == prev.site_id || op.author_site() == admitted.site_id
                        {
                            all_deltas.extend(doc.apply_remote_with_deltas(op.clone()));
                            accepted.push(op);
                        }
                    }
                }
                if !accepted.is_empty() {
                    if let Some(meta) = guard.file_meta.get_mut(&norm) {
                        meta.dirty = true;
                    }
                    guard.broadcast_to_admitted(
                        Some(&admitted.id),
                        CollabWireV2::OpsBroadcast {
                            file_path: norm.clone(),
                            sender_id: admitted.id.clone(),
                            ops: accepted,
                        },
                    );
                    let patches = coalesce_deltas(&all_deltas);
                    if !patches.is_empty() {
                        remote_callbacks.push((norm, patches));
                    }
                }
            }
        }

        guard.slots.insert(
            conn_id.to_string(),
            PeerSlot {
                ephemeral_sender_id: admitted.id.clone(),
                participant_id: Some(admitted.id.clone()),
                pending_request_id: None,
                tx: out_tx.clone(),
            },
        );
        guard
            .participant_to_conn
            .insert(admitted.id.clone(), conn_id.to_string());

        let snapshot = guard.host.snapshot();
        let shared_files = guard.shared_files_vec();
        let documents = guard.all_doc_histories();
        let _ = out_tx.send(CollabWireV2::ResumeAccepted {
            participant: admitted,
            snapshot,
            shared_files,
            documents,
        });
        guard.emit_snapshot();
        (Arc::clone(&guard.callbacks), remote_callbacks)
    };

    for (path, patches) in remote_callbacks {
        cb.on_remote_deltas(&path, patches);
    }
}

async fn handle_authenticated_guest_message(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    msg: CollabWireV2,
) {
    match msg {
        CollabWireV2::SubmitOps { file_path, ops } => {
            handle_submit_ops(shared, peer_id, out_tx, &file_path, ops);
        }
        CollabWireV2::OpenFileRequest {
            request_id,
            file_path,
        } => {
            handle_open_file(shared, peer_id, out_tx, request_id, file_path).await;
        }
        CollabWireV2::ListFilesRequest { request_id } => {
            let (guard_clone, cb) = {
                let Ok(guard) = shared.lock() else { return };
                (guard.path_guard.clone(), Arc::clone(&guard.callbacks))
            };
            let files = tokio::task::spawn_blocking(move || {
                let Some(root) = guard_clone.workspace_root() else {
                    return Vec::new();
                };
                let raw = cb.list_workspace_files(root).unwrap_or_default();
                guard_clone.filter_allowed_paths(raw)
            })
            .await
            .unwrap_or_default();
            let _ = out_tx.send(CollabWireV2::ListFilesResponse { request_id, files });
        }
        CollabWireV2::RequestSave {
            request_id,
            file_path,
        } => {
            handle_save_request(shared, peer_id, out_tx, request_id, file_path).await;
        }
        CollabWireV2::RequestRename {
            request_id,
            old_path,
            new_path,
        } => {
            handle_rename_request(shared, peer_id, out_tx, request_id, old_path, new_path).await;
        }
        CollabWireV2::RequestSearch {
            request_id,
            query,
            case_sensitive,
            regex,
            max_results,
        } => {
            handle_search_request(
                shared,
                out_tx,
                request_id,
                query,
                case_sensitive,
                regex,
                max_results,
            )
            .await;
        }
        CollabWireV2::UpdatePresence {
            file_path,
            line,
            column,
            selection_end_line,
            selection_end_col,
        } => {
            let Ok(mut guard) = shared.lock() else { return };
            if !file_path.trim().is_empty()
                && guard.path_guard.validate_read_path(&file_path).is_err()
            {
                let _ = out_tx.send(CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "Presence cannot reference a security-excluded file".to_string(),
                });
                return;
            }
            let presence = RemotePresence {
                participant_id: peer_id.to_string(),
                name: String::new(),
                color_token: String::new(),
                file_path: normalize_rel_path(&file_path),
                line,
                column,
                selection_end_line,
                selection_end_col,
                following_id: None,
            };
            if guard.host.update_presence(presence).is_ok()
                && let Some(updated) = guard
                    .host
                    .snapshot()
                    .presences
                    .into_iter()
                    .find(|p| p.participant_id == peer_id)
            {
                guard.broadcast_to_admitted(
                    Some(peer_id),
                    CollabWireV2::PresenceBroadcast {
                        presence: updated.clone(),
                    },
                );
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::Presence { presence: updated });
            }
        }
        CollabWireV2::SendChat { text, code_ref } => {
            let Ok(mut guard) = shared.lock() else { return };
            if let Ok(msg) = guard
                .host
                .post_chat_message(peer_id, text, code_ref, now_epoch_ms())
            {
                guard.broadcast_to_admitted(
                    None,
                    CollabWireV2::ChatBroadcast {
                        message: msg.clone(),
                    },
                );
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::Chat { message: msg });
            }
        }
        CollabWireV2::TerminalWrite {
            request_id,
            terminal_id,
            data,
        } => {
            handle_terminal_write(shared, peer_id, out_tx, request_id, terminal_id, data).await;
        }
        CollabWireV2::AgentApprovalAttempt { request_id, .. } => {
            // Unconditionally rejected: ONLY the session host may approve/apply/merge agent actions!
            let _ = out_tx.send(CollabWireV2::AgentApprovalResult {
                request_id,
                ok: false,
                error: Some(
                    "Host rejected agent approval: only the session host may approve, apply, or merge agent actions"
                        .to_string(),
                ),
            });
        }
        _ => {}
    }
}

fn handle_submit_ops(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    file_path: &str,
    ops: Vec<CrdtOp>,
) {
    let result = {
        let Ok(mut guard) = shared.lock() else { return };
        let Some(participant) = guard.participant_by_id(peer_id) else {
            let _ = out_tx.send(CollabWireV2::Error {
                code: "permissionDenied".to_string(),
                message: "Participant is no longer admitted".to_string(),
            });
            return;
        };
        if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
            let _ = out_tx.send(CollabWireV2::Error {
                code: "permissionDenied".to_string(),
                message: format!(
                    "Host rejected edit: participant '{}' is read-only",
                    participant.name
                ),
            });
            return;
        }
        let (norm, _) = match guard.path_guard.validate_guest_write_path(file_path) {
            Ok(v) => v,
            Err(err) => {
                let _ = out_tx.send(CollabWireV2::Error {
                    code: format!("{:?}", err.code),
                    message: err.message,
                });
                return;
            }
        };
        let mut accepted = Vec::with_capacity(ops.len());
        let mut deltas = Vec::new();
        for op in ops {
            if op.author_site() != participant.site_id {
                let _ = out_tx.send(CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "CRDT operation site_id does not match authenticated guest"
                        .to_string(),
                });
                break;
            }
            let doc = guard
                .docs
                .entry(norm.clone())
                .or_insert_with(|| RgaDocument::new(1));
            deltas.extend(doc.apply_remote_with_deltas(op.clone()));
            accepted.push(op);
        }
        if !accepted.is_empty() {
            if let Some(meta) = guard.file_meta.get_mut(&norm) {
                meta.dirty = true;
            }
            guard.broadcast_to_admitted(
                Some(peer_id),
                CollabWireV2::OpsBroadcast {
                    file_path: norm.clone(),
                    sender_id: peer_id.to_string(),
                    ops: accepted,
                },
            );
        }
        (Arc::clone(&guard.callbacks), norm, coalesce_deltas(&deltas))
    };
    if !result.2.is_empty() {
        result.0.on_remote_deltas(&result.1, result.2);
    }
}

async fn handle_open_file(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    file_path: String,
) {
    let prep = {
        let Ok(guard) = shared.lock() else { return };
        match guard.path_guard.validate_read_path(&file_path) {
            Ok((norm, abs)) => {
                if let Some(existing) = guard.docs.get(&norm) {
                    let dirty = guard.file_meta.get(&norm).is_some_and(|m| m.dirty);
                    let _ = out_tx.send(CollabWireV2::OpenFileResponse {
                        request_id,
                        file_path: norm,
                        ok: true,
                        dirty,
                        ops: existing.history_ops().to_vec(),
                        error: None,
                    });
                    return;
                }
                Ok((norm, abs, Arc::clone(&guard.callbacks)))
            }
            Err(err) => Err(err),
        }
    };
    let (norm, abs, cb) = match prep {
        Ok(v) => v,
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::OpenFileResponse {
                request_id,
                file_path,
                ok: false,
                dirty: false,
                ops: Vec::new(),
                error: Some(err.message),
            });
            return;
        }
    };
    let norm_clone = norm.clone();
    let loaded =
        tokio::task::spawn_blocking(move || cb.read_live_or_disk_file(&norm_clone, abs.as_deref()))
            .await;
    match loaded {
        Ok(Ok((text, dirty))) => {
            let Ok(mut guard) = shared.lock() else { return };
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
            let _ = out_tx.send(CollabWireV2::OpenFileResponse {
                request_id,
                file_path: norm.clone(),
                ok: true,
                dirty,
                ops: ops.clone(),
                error: None,
            });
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
            let _ = out_tx.send(CollabWireV2::OpenFileResponse {
                request_id,
                file_path: norm,
                ok: false,
                dirty: false,
                ops: Vec::new(),
                error: Some(err.message),
            });
        }
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::OpenFileResponse {
                request_id,
                file_path: norm,
                ok: false,
                dirty: false,
                ops: Vec::new(),
                error: Some(format!("Host open task failed: {err}")),
            });
        }
    }
}

async fn handle_save_request(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    file_path: String,
) {
    let prep: DcResult<(
        String,
        PathBuf,
        String,
        Arc<dyn crate::host_engine::CollabHostCallbacks>,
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
            let (norm, abs_opt) = guard.path_guard.validate_guest_write_path(&file_path)?;
            let abs = abs_opt.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host has no workspace root bound for saving files",
                )
            })?;
            let text = guard
                .docs
                .get(&norm)
                .map(RgaDocument::text)
                .ok_or_else(|| {
                    DcError::with_path(
                        DcErrorCode::NotFound,
                        "Shared file is not loaded on host",
                        &norm,
                    )
                })?;
            Ok((norm, abs, text, Arc::clone(&guard.callbacks)))
        })()
    };

    let (norm, abs, text, cb) = match prep {
        Ok(v) => v,
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::SaveResult {
                request_id,
                file_path,
                ok: false,
                error: Some(err.message),
            });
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
            let _ = out_tx.send(CollabWireV2::SaveResult {
                request_id,
                file_path: norm,
                ok: true,
                error: None,
            });
        }
        Ok(Err(err)) => {
            let _ = out_tx.send(CollabWireV2::SaveResult {
                request_id,
                file_path: norm,
                ok: false,
                error: Some(err.message),
            });
        }
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::SaveResult {
                request_id,
                file_path: norm,
                ok: false,
                error: Some(format!("Host save task failed: {err}")),
            });
        }
    }
}

async fn handle_rename_request(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    old_path: String,
    new_path: String,
) {
    struct RenamePrep {
        old_norm: String,
        old_abs: PathBuf,
        new_norm: String,
        new_abs: PathBuf,
        cb: Arc<dyn crate::host_engine::CollabHostCallbacks>,
    }

    let prep: DcResult<RenamePrep> = {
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
            let (old_norm, old_abs_opt) = guard.path_guard.validate_guest_write_path(&old_path)?;
            let (new_norm, new_abs_opt) = guard.path_guard.validate_guest_write_path(&new_path)?;
            let (Some(old_abs), Some(new_abs)) = (old_abs_opt, new_abs_opt) else {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host has no workspace root bound for renaming files",
                ));
            };
            Ok(RenamePrep {
                old_norm,
                old_abs,
                new_norm,
                new_abs,
                cb: Arc::clone(&guard.callbacks),
            })
        })()
    };

    let RenamePrep {
        old_norm,
        old_abs,
        new_norm,
        new_abs,
        cb,
    } = match prep {
        Ok(v) => v,
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::RenameResult {
                request_id,
                old_path,
                new_path,
                ok: false,
                error: Some(err.message),
            });
            return;
        }
    };
    let o_c = old_norm.clone();
    let n_c = new_norm.clone();
    let cb_r = Arc::clone(&cb);
    let res = tokio::task::spawn_blocking(move || {
        cb_r.rename_file_authoritative(&o_c, &old_abs, &n_c, &new_abs)
    })
    .await;
    match res {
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
            let _ = out_tx.send(CollabWireV2::RenameResult {
                request_id,
                old_path: old_norm,
                new_path: new_norm,
                ok: true,
                error: None,
            });
        }
        Ok(Err(err)) => {
            let _ = out_tx.send(CollabWireV2::RenameResult {
                request_id,
                old_path: old_norm,
                new_path: new_norm,
                ok: false,
                error: Some(err.message),
            });
        }
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::RenameResult {
                request_id,
                old_path: old_norm,
                new_path: new_norm,
                ok: false,
                error: Some(format!("Host rename task failed: {err}")),
            });
        }
    }
}

async fn handle_search_request(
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
            let _ = out_tx.send(CollabWireV2::SearchResult {
                request_id,
                hits,
                error: None,
            });
        }
        Ok(Err(err)) => {
            let _ = out_tx.send(CollabWireV2::SearchResult {
                request_id,
                hits: Vec::new(),
                error: Some(err.message),
            });
        }
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::SearchResult {
                request_id,
                hits: Vec::new(),
                error: Some(format!("Search task failed: {err}")),
            });
        }
    }
}

async fn handle_terminal_write(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    request_id: String,
    terminal_id: String,
    data: String,
) {
    let check: DcResult<Arc<dyn crate::host_engine::CollabHostCallbacks>> = {
        let Ok(guard) = shared.lock() else { return };
        (|| {
            let participant = guard.participant_by_id(peer_id).ok_or_else(|| {
                DcError::new(DcErrorCode::PermissionDenied, "Participant not admitted")
            })?;
            if !participant.permissions.can_run_terminal {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Host rejected terminal write: shared terminal is read-only for this guest",
                ));
            }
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
                    let _ = out_tx.send(CollabWireV2::TerminalWriteResult {
                        request_id,
                        terminal_id,
                        ok: true,
                        error: None,
                    });
                }
                Ok(Err(err)) => {
                    let _ = out_tx.send(CollabWireV2::TerminalWriteResult {
                        request_id,
                        terminal_id,
                        ok: false,
                        error: Some(err.message),
                    });
                }
                Err(err) => {
                    let _ = out_tx.send(CollabWireV2::TerminalWriteResult {
                        request_id,
                        terminal_id,
                        ok: false,
                        error: Some(format!("Terminal write task failed: {err}")),
                    });
                }
            }
        }
        Err(err) => {
            let _ = out_tx.send(CollabWireV2::TerminalWriteResult {
                request_id,
                terminal_id,
                ok: false,
                error: Some(err.message),
            });
        }
    }
}

pub(crate) fn handle_peer_disconnect(shared: &Arc<Mutex<HostSharedState>>, conn_id: &str) {
    let Ok(mut guard) = shared.lock() else { return };
    let Some(slot) = guard.slots.remove(conn_id) else {
        return;
    };
    if let Some(req_id) = slot.pending_request_id {
        guard.request_to_conn.remove(&req_id);
        let _ = guard.host.reject_guest(&req_id);
    }
    if let Some(pid) = slot.participant_id {
        guard.participant_to_conn.remove(&pid);
        if let Ok(removed) = guard.host.kick_participant(&pid) {
            guard
                .disconnected_participants
                .insert(removed.id.clone(), removed);
        }
    }
    guard.emit_snapshot();
}
