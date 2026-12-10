//! Guest WebSocket/Relay transport I/O loop and encrypted frame dispatcher.

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::{CollabCipher, CollabInviteMode, EncryptedFrameEnvelope};
use crate::delta::{CoalescedTextPatch, coalesce_deltas};
use crate::guest_engine::{CollabGuestCallbacks, CollabGuestJoinConfig};
use crate::host_transport::{RelayEnvelopeMsg, connect_ws_endpoint};
use crate::protocol::{
    CollabSearchHitDto, CollabSessionEvent, CollabSharedAgentSession, CollabSharedFileInfo,
    CollabSharedTerminalInfo, CollabWireV2,
};
use crate::security_guard::normalize_rel_path;
use crate::session::{
    CollabParticipant, CollabSessionSnapshot, ParticipantPermissions, ParticipantRole,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

pub(crate) enum PendingRpcReply {
    OpenFile(oneshot::Sender<DcResult<(String, bool)>>),
    ListFiles(oneshot::Sender<DcResult<Vec<String>>>),
    Save(oneshot::Sender<DcResult<()>>),
    Rename(oneshot::Sender<DcResult<()>>),
    Search(oneshot::Sender<DcResult<Vec<CollabSearchHitDto>>>),
    TerminalWrite(oneshot::Sender<DcResult<()>>),
    AgentApproval(oneshot::Sender<DcResult<()>>),
}

pub(crate) struct GuestSharedState {
    pub(crate) config: CollabGuestJoinConfig,
    pub(crate) ephemeral_sender_id: String,
    pub(crate) participant: Option<CollabParticipant>,
    pub(crate) resume_token: Option<String>,
    pub(crate) snapshot: Option<CollabSessionSnapshot>,
    pub(crate) shared_files: Vec<CollabSharedFileInfo>,
    pub(crate) shared_terminals: Vec<CollabSharedTerminalInfo>,
    pub(crate) shared_agents: Vec<CollabSharedAgentSession>,
    pub(crate) docs: BTreeMap<String, RgaDocument>,
    pub(crate) offline_pending_ops: BTreeMap<String, Vec<CrdtOp>>,
    pub(crate) connected: bool,
    pub(crate) cipher: CollabCipher,
    pub(crate) pending_rpcs: HashMap<String, PendingRpcReply>,
    pub(crate) last_error: Option<String>,
    pub(crate) ended_reason: Option<String>,
    pub(crate) events_tx: broadcast::Sender<CollabSessionEvent>,
    pub(crate) callbacks: Arc<dyn CollabGuestCallbacks>,
}

pub(crate) type WsWriteHalf = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;
pub(crate) type WsReadHalf = futures_util::stream::SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
>;

pub(crate) async fn open_transport_and_register_if_relay(
    config: &CollabGuestJoinConfig,
) -> DcResult<(WsWriteHalf, WsReadHalf)> {
    let ws_stream = connect_ws_endpoint(&config.endpoint_url, &config.tls_config).await?;
    let (mut ws_write, mut ws_read) = ws_stream.split();

    if config.mode == CollabInviteMode::Relay {
        let reg = RelayEnvelopeMsg::RegisterGuest {
            room_id: config.room_id.clone(),
            auth_token: config.relay_auth_token.clone(),
        };
        let json = serde_json::to_string(&reg).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Relay serialize error: {err}"),
            )
        })?;
        ws_write
            .send(Message::Text(json.into()))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to register guest on relay: {err}"),
                )
            })?;
        loop {
            match tokio::time::timeout(Duration::from_secs(10), ws_read.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    let parsed: RelayEnvelopeMsg = serde_json::from_str(&t).map_err(|err| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Invalid relay response: {err}"),
                        )
                    })?;
                    match parsed {
                        RelayEnvelopeMsg::Registered { .. } => break,
                        RelayEnvelopeMsg::RelayError { message, .. } => {
                            return Err(DcError::new(DcErrorCode::PermissionDenied, message));
                        }
                        _ => {}
                    }
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                _ => {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        "Relay closed connection before confirming guest registration",
                    ));
                }
            }
        }
    }

    Ok((ws_write, ws_read))
}

pub(crate) async fn send_wire_envelope(
    ws_write: &mut WsWriteHalf,
    config: &CollabGuestJoinConfig,
    envelope: &EncryptedFrameEnvelope,
) -> DcResult<()> {
    let payload = serde_json::to_string(envelope)
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Envelope serialize: {err}")))?;
    let frame_text = match config.mode {
        CollabInviteMode::Direct => payload,
        CollabInviteMode::Relay => serde_json::to_string(&RelayEnvelopeMsg::Forward {
            room_id: config.room_id.clone(),
            target_conn_id: None,
            payload,
        })
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Relay wrap: {err}")))?,
    };
    ws_write
        .send(Message::Text(frame_text.into()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("WebSocket send error: {err}")))
}

pub(crate) async fn read_wire_envelope(
    ws_read: &mut WsReadHalf,
    mode: CollabInviteMode,
) -> DcResult<EncryptedFrameEnvelope> {
    loop {
        match tokio::time::timeout(Duration::from_secs(15), ws_read.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => match mode {
                CollabInviteMode::Direct => {
                    return serde_json::from_str::<EncryptedFrameEnvelope>(&text).map_err(|err| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Invalid encrypted envelope: {err}"),
                        )
                    });
                }
                CollabInviteMode::Relay => {
                    let msg: RelayEnvelopeMsg = serde_json::from_str(&text).map_err(|err| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Invalid relay frame: {err}"),
                        )
                    })?;
                    match msg {
                        RelayEnvelopeMsg::Delivered { payload, .. } => {
                            return serde_json::from_str::<EncryptedFrameEnvelope>(&payload)
                                .map_err(|err| {
                                    DcError::new(
                                        DcErrorCode::InvalidInput,
                                        format!("Invalid relayed encrypted envelope: {err}"),
                                    )
                                });
                        }
                        RelayEnvelopeMsg::RoomClosed { reason, .. } => {
                            return Err(DcError::new(DcErrorCode::IoError, reason));
                        }
                        RelayEnvelopeMsg::RelayError { message, .. } => {
                            return Err(DcError::new(DcErrorCode::PermissionDenied, message));
                        }
                        _ => continue,
                    }
                }
            },
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Live Share connection closed during handshake",
                ));
            }
        }
    }
}

pub(crate) async fn run_guest_io_loop(
    mut ws_write: WsWriteHalf,
    mut ws_read: WsReadHalf,
    mut outbound_rx: mpsc::UnboundedReceiver<CollabWireV2>,
    shared: Arc<Mutex<GuestSharedState>>,
) {
    let (mode, config_snapshot) = {
        let Ok(guard) = shared.lock() else { return };
        (guard.config.mode, guard.config.clone())
    };

    loop {
        tokio::select! {
            maybe_out = outbound_rx.recv() => {
                let Some(msg) = maybe_out else { break; };
                let sealed = {
                    let Ok(mut guard) = shared.lock() else { break; };
                    let sender_id = guard
                        .participant
                        .as_ref()
                        .map(|p| p.id.clone())
                        .unwrap_or_else(|| guard.ephemeral_sender_id.clone());
                    guard.cipher.seal_json(&sender_id, Some("host"), &msg).ok()
                };
                if let Some(env) = sealed
                    && send_wire_envelope(&mut ws_write, &config_snapshot, &env).await.is_err()
                {
                    break;
                }
            }
            maybe_in = ws_read.next() => {
                let Some(Ok(frame)) = maybe_in else { break; };
                let text = match frame {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => continue,
                    _ => continue,
                };
                let envelope = match mode {
                    CollabInviteMode::Direct => match serde_json::from_str::<EncryptedFrameEnvelope>(&text) {
                        Ok(env) => env,
                        Err(_) => continue,
                    },
                    CollabInviteMode::Relay => match serde_json::from_str::<RelayEnvelopeMsg>(&text) {
                        Ok(RelayEnvelopeMsg::Delivered { payload, .. }) => {
                            match serde_json::from_str::<EncryptedFrameEnvelope>(&payload) {
                                Ok(env) => env,
                                Err(_) => continue,
                            }
                        }
                        Ok(RelayEnvelopeMsg::RoomClosed { reason, .. }) => {
                            if let Ok(mut guard) = shared.lock() {
                                guard.ended_reason = Some(reason.clone());
                                let _ = guard.events_tx.send(CollabSessionEvent::Ended { reason });
                            }
                            break;
                        }
                        _ => continue,
                    },
                };

                let wire = {
                    let Ok(mut guard) = shared.lock() else { break; };
                    if let Some(ref target_id) = envelope.target_id
                        && let Some(ref own_p) = guard.participant
                        && own_p.id != *target_id
                        && guard.ephemeral_sender_id != *target_id
                    {
                        continue;
                    }
                    let decrypted = match guard
                        .cipher
                        .open_json::<CollabWireV2>(Some("host"), &envelope)
                    {
                        Ok(w) => w,
                        Err(err) => {
                            guard.last_error = Some(err.message.clone());
                            let _ = guard.events_tx.send(CollabSessionEvent::Error {
                                message: err.message,
                            });
                            continue;
                        }
                    };
                    if let Some(ref target_id) = envelope.target_id
                        && guard.participant.is_none()
                    {
                        let matches_pending = guard.ephemeral_sender_id == *target_id;
                        let matches_approved = matches!(
                            &decrypted,
                            CollabWireV2::JoinApproved { participant, .. }
                                if participant.id == *target_id
                        );
                        if !matches_pending && !matches_approved {
                            continue;
                        }
                    }
                    decrypted
                };
                if !handle_guest_wire_message(&shared, wire) {
                    break;
                }
            }
        }
    }

    if let Ok(mut guard) = shared.lock() {
        guard.connected = false;
    }
}

fn handle_guest_wire_message(shared: &Arc<Mutex<GuestSharedState>>, wire: CollabWireV2) -> bool {
    let mut delta_cb: Option<(
        Arc<dyn CollabGuestCallbacks>,
        String,
        Vec<CoalescedTextPatch>,
    )> = None;
    let mut saved_cb: Option<(Arc<dyn CollabGuestCallbacks>, String, String)> = None;
    let mut renamed_cb: Option<(Arc<dyn CollabGuestCallbacks>, String, String)> = None;
    let mut closed_cb: Option<(Arc<dyn CollabGuestCallbacks>, String)> = None;
    let mut role_cb: Option<(
        Arc<dyn CollabGuestCallbacks>,
        ParticipantRole,
        ParticipantPermissions,
    )> = None;
    let mut keep_running = true;

    {
        let Ok(mut guard) = shared.lock() else {
            return false;
        };
        match wire {
            CollabWireV2::JoinApproved {
                participant,
                resume_token,
                snapshot,
                shared_files,
                documents,
                shared_terminals,
                shared_agents,
            } => {
                let site_id = participant.site_id;
                let local_id = participant.id.clone();
                role_cb = Some((
                    Arc::clone(&guard.callbacks),
                    participant.role,
                    participant.permissions,
                ));
                guard.participant = Some(participant);
                if !resume_token.is_empty() {
                    guard.resume_token = Some(resume_token);
                }
                guard.snapshot = Some(snapshot.clone());
                guard.shared_files = shared_files.clone();
                guard.shared_terminals = shared_terminals.clone();
                guard.shared_agents = shared_agents.clone();
                for doc in guard.docs.values_mut() {
                    doc.set_site_id(site_id);
                }
                for (path, ops) in documents {
                    let mut doc = RgaDocument::new(site_id);
                    let _ = doc.apply_remote_batch_with_deltas(&ops);
                    guard.docs.insert(path, doc);
                }
                let _ = guard.events_tx.send(CollabSessionEvent::Snapshot {
                    snapshot: Box::new(snapshot),
                    shared_files,
                    shared_terminals,
                    shared_agents,
                    local_participant_id: local_id,
                });
            }
            CollabWireV2::JoinRejected { reason } | CollabWireV2::SessionEnded { reason } => {
                guard.ended_reason = Some(reason.clone());
                let _ = guard.events_tx.send(CollabSessionEvent::Ended { reason });
                keep_running = false;
            }
            CollabWireV2::OpsBroadcast { file_path, ops, .. } => {
                let norm = normalize_rel_path(&file_path);
                let site_id = guard.participant.as_ref().map_or(0, |p| p.site_id);
                let doc = guard
                    .docs
                    .entry(norm.clone())
                    .or_insert_with(|| RgaDocument::new(site_id));
                let deltas = doc.apply_remote_batch_with_deltas(&ops);
                let patches = coalesce_deltas(&deltas);
                if !patches.is_empty() {
                    delta_cb = Some((Arc::clone(&guard.callbacks), norm, patches));
                }
            }
            CollabWireV2::FileOpened {
                file_path,
                ops,
                dirty,
            } => {
                let norm = normalize_rel_path(&file_path);
                let site_id = guard.participant.as_ref().map_or(0, |p| p.site_id);
                let doc = guard
                    .docs
                    .entry(norm.clone())
                    .or_insert_with(|| RgaDocument::new(site_id));
                let deltas = doc.apply_remote_batch_with_deltas(&ops);
                let patches = coalesce_deltas(&deltas);
                if !patches.is_empty() {
                    delta_cb = Some((Arc::clone(&guard.callbacks), norm.clone(), patches));
                }
                let _ = guard.events_tx.send(CollabSessionEvent::FileOpened {
                    file_path: norm,
                    dirty,
                });
            }
            CollabWireV2::FileClosed { file_path } => {
                let norm = normalize_rel_path(&file_path);
                guard.docs.remove(&norm);
                guard.shared_files.retain(|f| f.rel_path != norm);
                closed_cb = Some((Arc::clone(&guard.callbacks), norm.clone()));
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::FileClosed { file_path: norm });
            }
            CollabWireV2::FileSaved {
                file_path,
                saved_by,
            } => {
                let norm = normalize_rel_path(&file_path);
                saved_cb = Some((Arc::clone(&guard.callbacks), norm.clone(), saved_by.clone()));
                let _ = guard.events_tx.send(CollabSessionEvent::FileSaved {
                    file_path: norm,
                    saved_by,
                });
            }
            CollabWireV2::FileRenamed { old_path, new_path } => {
                let old_n = normalize_rel_path(&old_path);
                let new_n = normalize_rel_path(&new_path);
                if let Some(doc) = guard.docs.remove(&old_n) {
                    guard.docs.insert(new_n.clone(), doc);
                }
                renamed_cb = Some((Arc::clone(&guard.callbacks), old_n.clone(), new_n.clone()));
                let _ = guard.events_tx.send(CollabSessionEvent::FileRenamed {
                    old_path: old_n,
                    new_path: new_n,
                });
            }
            CollabWireV2::OpenFileResponse {
                request_id,
                file_path,
                ok,
                dirty,
                ops,
                error,
            } => {
                let norm = normalize_rel_path(&file_path);
                let res = if ok {
                    let site_id = guard.participant.as_ref().map_or(0, |p| p.site_id);
                    let mut doc = RgaDocument::new(site_id);
                    let _ = doc.apply_remote_batch_with_deltas(&ops);
                    let text = doc.text();
                    guard.docs.insert(norm, doc);
                    Ok((text, dirty))
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        error.unwrap_or_else(|| "Host denied opening file".to_string()),
                    ))
                };
                if let Some(PendingRpcReply::OpenFile(tx)) = guard.pending_rpcs.remove(&request_id)
                {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::ListFilesResponse { request_id, files } => {
                if let Some(PendingRpcReply::ListFiles(tx)) = guard.pending_rpcs.remove(&request_id)
                {
                    let _ = tx.send(Ok(files));
                }
            }
            CollabWireV2::SaveResult {
                request_id,
                ok,
                error,
                ..
            } => {
                let res = if ok {
                    Ok(())
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        error.unwrap_or_else(|| "Host rejected file save".to_string()),
                    ))
                };
                if let Some(PendingRpcReply::Save(tx)) = guard.pending_rpcs.remove(&request_id) {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::RenameResult {
                request_id,
                ok,
                error,
                ..
            } => {
                let res = if ok {
                    Ok(())
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        error.unwrap_or_else(|| "Host rejected file rename".to_string()),
                    ))
                };
                if let Some(PendingRpcReply::Rename(tx)) = guard.pending_rpcs.remove(&request_id) {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::SearchResult {
                request_id,
                hits,
                error,
            } => {
                let res = match error {
                    Some(msg) => Err(DcError::new(DcErrorCode::PermissionDenied, msg)),
                    None => Ok(hits),
                };
                if let Some(PendingRpcReply::Search(tx)) = guard.pending_rpcs.remove(&request_id) {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::TerminalWriteResult {
                request_id,
                ok,
                error,
                ..
            } => {
                let res = if ok {
                    Ok(())
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        error.unwrap_or_else(|| "Host rejected terminal write".to_string()),
                    ))
                };
                if let Some(PendingRpcReply::TerminalWrite(tx)) =
                    guard.pending_rpcs.remove(&request_id)
                {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::AgentApprovalResult {
                request_id,
                ok,
                error,
            } => {
                let res = if ok {
                    Ok(())
                } else {
                    Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        error.unwrap_or_else(|| "Host rejected agent approval".to_string()),
                    ))
                };
                if let Some(PendingRpcReply::AgentApproval(tx)) =
                    guard.pending_rpcs.remove(&request_id)
                {
                    let _ = tx.send(res);
                }
            }
            CollabWireV2::PresenceBroadcast { presence } => {
                if let Some(ref mut snap) = guard.snapshot {
                    if let Some(existing) = snap
                        .presences
                        .iter_mut()
                        .find(|p| p.participant_id == presence.participant_id)
                    {
                        *existing = presence.clone();
                    } else {
                        snap.presences.push(presence.clone());
                    }
                }
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::Presence { presence });
            }
            CollabWireV2::ChatBroadcast { message } => {
                if let Some(ref mut snap) = guard.snapshot {
                    snap.chat.push(message.clone());
                }
                let _ = guard.events_tx.send(CollabSessionEvent::Chat { message });
            }
            CollabWireV2::SnapshotUpdate {
                snapshot,
                shared_files,
                shared_terminals,
            } => {
                let local_id = guard
                    .participant
                    .as_ref()
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                if let Some(updated_self) = snapshot
                    .participants
                    .iter()
                    .find(|p| p.id == local_id)
                    .cloned()
                {
                    role_cb = Some((
                        Arc::clone(&guard.callbacks),
                        updated_self.role,
                        updated_self.permissions,
                    ));
                    guard.participant = Some(updated_self);
                }
                guard.snapshot = Some(snapshot.clone());
                guard.shared_files = shared_files.clone();
                guard.shared_terminals = shared_terminals.clone();
                let shared_agents = guard.shared_agents.clone();
                let _ = guard.events_tx.send(CollabSessionEvent::Snapshot {
                    snapshot: Box::new(snapshot),
                    shared_files,
                    shared_terminals,
                    shared_agents,
                    local_participant_id: local_id,
                });
            }
            CollabWireV2::Spotlight { target } => {
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::Spotlight { target });
            }
            CollabWireV2::TerminalShared { terminals } => {
                guard.shared_terminals = terminals;
            }
            CollabWireV2::TerminalOutput { terminal_id, chunk } => {
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::TerminalOutput { terminal_id, chunk });
            }
            CollabWireV2::AgentSessionUpdate { sessions } => {
                guard.shared_agents = sessions.clone();
                let _ = guard
                    .events_tx
                    .send(CollabSessionEvent::AgentSessionsUpdated { sessions });
            }
            CollabWireV2::Error { message, .. } => {
                guard.last_error = Some(message.clone());
                let _ = guard.events_tx.send(CollabSessionEvent::Error { message });
            }
            _ => {}
        }
    }

    if let Some((cb, path, patches)) = delta_cb {
        cb.on_remote_deltas(&path, patches);
    }
    if let Some((cb, path, by)) = saved_cb {
        cb.on_file_saved(&path, &by);
    }
    if let Some((cb, old_p, new_p)) = renamed_cb {
        cb.on_file_renamed(&old_p, &new_p);
    }
    if let Some((cb, path)) = closed_cb {
        cb.on_file_closed(&path);
    }
    if let Some((cb, role, perms)) = role_cb {
        cb.on_role_changed(role, perms);
    }
    keep_running
}
