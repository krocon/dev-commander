//! Host-authoritative encrypted message dispatcher, RBAC enforcement, and reconnect catch-up
//! for [`crate::host_engine::CollabEncryptedHost`].

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::{EncryptedFrameEnvelope, constant_time_eq};
use crate::delta::{CoalescedTextPatch, coalesce_deltas};
use crate::host_dispatch_io::{
    handle_open_file, handle_rename_request, handle_save_request, handle_search_request,
    handle_terminal_write,
};
use crate::host_engine::{HostSharedState, OutboundWireTx, PeerSlot, enqueue_wire};
use crate::protocol::{CollabSessionEvent, CollabWireV2};
use crate::security_guard::normalize_rel_path;
use crate::session::{ParticipantRole, RemotePresence};
use std::collections::BTreeMap;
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
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "Guest cannot impersonate host sender_id".to_string(),
                },
            );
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
                enqueue_wire(
                    out_tx,
                    CollabWireV2::Error {
                        code: format!("{:?}", err.code),
                        message: err.message,
                    },
                );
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
                        enqueue_wire(
                            out_tx,
                            CollabWireV2::JoinPending {
                                request_id: req_id,
                                session_id,
                            },
                        );
                        guard.emit_snapshot();
                    }
                    Err(err) => {
                        enqueue_wire(
                            out_tx,
                            CollabWireV2::JoinRejected {
                                reason: err.message,
                            },
                        );
                    }
                }
            }
            CollabWireV2::ResumeSession {
                invite_token,
                resume_token,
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
                    &resume_token,
                    &participant_id,
                    &guest_name,
                    &fingerprint,
                    pending_ops,
                )
                .await;
            }
            _ => {
                enqueue_wire(
                    out_tx,
                    CollabWireV2::Error {
                        code: "permissionDenied".to_string(),
                        message: "Guest must complete approved JoinRequest before sending frames"
                            .to_string(),
                    },
                );
            }
        }
        return;
    }

    let peer_id = participant_id_opt.unwrap_or_default();
    handle_authenticated_guest_message(shared, &peer_id, out_tx, decoded).await;
}

#[allow(clippy::too_many_arguments)]
async fn handle_resume_session(
    shared: &Arc<Mutex<HostSharedState>>,
    conn_id: &str,
    out_tx: &OutboundWireTx,
    _invite_token: &str,
    resume_token: &str,
    participant_id: &str,
    guest_name: &str,
    fingerprint: &str,
    pending_ops: BTreeMap<String, Vec<CrdtOp>>,
) {
    // Pre-validate pending op paths on the blocking pool before mutating host state.
    let path_guard = {
        let Ok(guard) = shared.lock() else { return };
        guard.path_guard.clone()
    };
    let validated_pending: Vec<(String, Vec<CrdtOp>)> = if pending_ops.is_empty() {
        Vec::new()
    } else {
        tokio::task::spawn_blocking(move || {
            pending_ops
                .into_iter()
                .filter_map(|(fp, ops)| {
                    path_guard
                        .validate_guest_write_path(&fp)
                        .ok()
                        .map(|(norm, _)| (norm, ops))
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    };

    let resume_context = {
        let Ok(mut guard) = shared.lock() else { return };
        // Authenticate previously admitted guest EXCLUSIVELY via per-guest `resume_token` using
        // constant-time comparison (independent of the 15-minute `invite_token` TTL, with NO
        // invite-token fallback that could let another room peer hijack a disconnected guest!).
        let expected_resume = guard.resume_tokens.get(participant_id).cloned();
        let token_ok = match expected_resume {
            Some(ref expected) if !resume_token.is_empty() && !expected.is_empty() => {
                constant_time_eq(resume_token.as_bytes(), expected.as_bytes())
            }
            _ => false,
        };
        if !token_ok {
            enqueue_wire(
                out_tx,
                CollabWireV2::JoinRejected {
                    reason: "Invalid resume token on reconnect".to_string(),
                },
            );
            return;
        }
        let Some(prev) = guard.disconnected_participants.remove(participant_id) else {
            enqueue_wire(
                out_tx,
                CollabWireV2::JoinRejected {
                    reason: "Participant session cannot be resumed; submit a fresh join request"
                        .to_string(),
                },
            );
            return;
        };
        if prev.fingerprint != fingerprint || prev.name != guest_name {
            guard
                .disconnected_participants
                .insert(participant_id.to_string(), prev);
            enqueue_wire(
                out_tx,
                CollabWireV2::JoinRejected {
                    reason: "Reconnect identity mismatch".to_string(),
                },
            );
            return;
        }

        // Preserve exact original participant `id`, `site_id`, `role`, `permissions`, and
        // per-terminal write grants regardless of whether the initial invite TTL expired.
        let Ok(admitted) = guard.host.resume_admitted_guest(prev.clone()) else {
            enqueue_wire(
                out_tx,
                CollabWireV2::JoinRejected {
                    reason: "Collaboration session is no longer active".to_string(),
                },
            );
            return;
        };

        let mut remote_callbacks: Vec<(String, Vec<CoalescedTextPatch>)> = Vec::new();
        if admitted.role != ParticipantRole::ReadOnly && admitted.permissions.can_edit {
            for (norm, ops) in validated_pending {
                let mut accepted = Vec::new();
                let mut all_deltas = Vec::new();
                if let Some(doc) = guard.docs.get_mut(&norm) {
                    for op in ops {
                        if op.author_site() == admitted.site_id {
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

        let doc_paths: Vec<String> = guard.docs.keys().cloned().collect();
        let doc_path_guard = guard.path_guard.clone();
        (
            admitted,
            doc_paths,
            doc_path_guard,
            Arc::clone(&guard.callbacks),
            remote_callbacks,
        )
    };

    let (admitted, doc_paths, doc_path_guard, cb, remote_callbacks) = resume_context;

    // Validate shared document paths against `.dccollabignore` & symlink confinement off the async
    // worker thread before assembling `ResumeAccepted`.
    let allowed_paths: std::collections::HashSet<String> = if doc_paths.is_empty() {
        std::collections::HashSet::new()
    } else {
        tokio::task::spawn_blocking(move || {
            doc_paths
                .into_iter()
                .filter(|p| doc_path_guard.validate_read_path(p).is_ok())
                .collect()
        })
        .await
        .unwrap_or_default()
    };

    {
        let Ok(guard) = shared.lock() else { return };
        let snapshot = guard.host.snapshot();
        let shared_files = guard.shared_files_vec();
        let shared_terminals = guard.shared_terminals_vec();
        let shared_agents = guard.shared_agents_vec();
        let documents: BTreeMap<String, Vec<CrdtOp>> = guard
            .docs
            .iter()
            .filter(|(p, _)| allowed_paths.contains(*p))
            .map(|(p, d)| (p.clone(), d.history_ops().to_vec()))
            .collect();
        enqueue_wire(
            out_tx,
            CollabWireV2::ResumeAccepted {
                participant: admitted,
                snapshot,
                shared_files,
                documents,
                shared_terminals,
                shared_agents,
            },
        );
        guard.emit_snapshot();
    }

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
            handle_submit_ops(shared, peer_id, out_tx, &file_path, ops).await;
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
                match cb.list_workspace_files(root) {
                    Ok(raw) => guard_clone.filter_allowed_paths(raw),
                    Err(_) => Vec::new(),
                }
            })
            .await
            .unwrap_or_default();
            enqueue_wire(
                out_tx,
                CollabWireV2::ListFilesResponse { request_id, files },
            );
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
            let validated_path = if file_path.trim().is_empty() {
                Ok(String::new())
            } else {
                let path_guard = {
                    let Ok(guard) = shared.lock() else { return };
                    guard.path_guard.clone()
                };
                let fp = file_path.clone();
                match tokio::task::spawn_blocking(move || path_guard.validate_read_path(&fp)).await
                {
                    Ok(Ok((norm, _))) => Ok(norm),
                    _ => Err(()),
                }
            };
            let Ok(norm_path) = validated_path else {
                enqueue_wire(
                    out_tx,
                    CollabWireV2::Error {
                        code: "permissionDenied".to_string(),
                        message: "Presence cannot reference a security-excluded file".to_string(),
                    },
                );
                return;
            };
            let Ok(mut guard) = shared.lock() else { return };
            let presence = RemotePresence {
                participant_id: peer_id.to_string(),
                name: String::new(),
                color_token: String::new(),
                file_path: normalize_rel_path(&norm_path),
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
            enqueue_wire(
                out_tx,
                CollabWireV2::AgentApprovalResult {
                    request_id,
                    ok: false,
                    error: Some(
                        "Host rejected agent approval: only the session host may approve, apply, or merge agent actions"
                            .to_string(),
                    ),
                },
            );
        }
        _ => {}
    }
}

async fn handle_submit_ops(
    shared: &Arc<Mutex<HostSharedState>>,
    peer_id: &str,
    out_tx: &OutboundWireTx,
    file_path: &str,
    ops: Vec<CrdtOp>,
) {
    let path_guard = {
        let Ok(guard) = shared.lock() else { return };
        let Some(participant) = guard.participant_by_id(peer_id) else {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "Participant is no longer admitted".to_string(),
                },
            );
            return;
        };
        if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: format!(
                        "Host rejected edit: participant '{}' is read-only",
                        participant.name
                    ),
                },
            );
            return;
        }
        guard.path_guard.clone()
    };

    let fp = file_path.to_string();
    let validated =
        tokio::task::spawn_blocking(move || path_guard.validate_guest_write_path(&fp)).await;
    let norm = match validated {
        Ok(Ok((norm, _))) => norm,
        Ok(Err(err)) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: format!("{:?}", err.code),
                    message: err.message,
                },
            );
            return;
        }
        Err(err) => {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "Internal".to_string(),
                    message: format!("Edit path validation failed: {err}"),
                },
            );
            return;
        }
    };

    let result = {
        let Ok(mut guard) = shared.lock() else { return };
        let Some(participant) = guard.participant_by_id(peer_id) else {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: "Participant is no longer admitted".to_string(),
                },
            );
            return;
        };
        if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
            enqueue_wire(
                out_tx,
                CollabWireV2::Error {
                    code: "permissionDenied".to_string(),
                    message: format!(
                        "Host rejected edit: participant '{}' is read-only",
                        participant.name
                    ),
                },
            );
            return;
        }
        let mut accepted = Vec::with_capacity(ops.len());
        let mut deltas = Vec::new();
        for op in ops {
            if op.author_site() != participant.site_id {
                enqueue_wire(
                    out_tx,
                    CollabWireV2::Error {
                        code: "permissionDenied".to_string(),
                        message: "CRDT operation site_id does not match authenticated guest"
                            .to_string(),
                    },
                );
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
