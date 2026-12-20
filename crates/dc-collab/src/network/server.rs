use super::{CollabLiveEvent, CollabWireMessage, now_epoch_ms};
use crate::crdt::CrdtOp;
use crate::session::{
    CollabChatMessage, CollabParticipant, CollabSecurityPolicy, CollabSessionHost,
    CollabSessionSnapshot, ParticipantPermissions, ParticipantRole, RemotePresence,
    SpotlightTarget,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

type PeerSender = mpsc::UnboundedSender<CollabWireMessage>;

struct PendingWaiter {
    tx: PeerSender,
    approval_tx: mpsc::UnboundedSender<Result<CollabParticipant, String>>,
}

struct ServerSharedState {
    host: CollabSessionHost,
    pending_waiters: HashMap<String, PendingWaiter>,
    admitted_peers: HashMap<String, PeerSender>,
    events_tx: broadcast::Sender<CollabLiveEvent>,
}

/// Live WebSocket Live Share host server persisting session state across Tauri IPC calls.
pub struct CollabWsServer {
    local_addr: SocketAddr,
    shared: Arc<Mutex<ServerSharedState>>,
    accept_task: JoinHandle<()>,
}

impl CollabWsServer {
    /// Starts a live WebSocket Live Share server bound to `bind_addr` (e.g. `"127.0.0.1:0"`).
    pub async fn start(
        bind_addr: &str,
        host_name: impl Into<String>,
        security_policy: CollabSecurityPolicy,
    ) -> DcResult<Self> {
        let listener = TcpListener::bind(bind_addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind Live Share WebSocket server on '{bind_addr}': {err}"),
            )
        })?;
        let local_addr = listener.local_addr().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to query Live Share listener address: {err}"),
            )
        })?;

        let (events_tx, _) = broadcast::channel(256);
        let shared = Arc::new(Mutex::new(ServerSharedState {
            host: CollabSessionHost::new(host_name, security_policy),
            pending_waiters: HashMap::new(),
            admitted_peers: HashMap::new(),
            events_tx,
        }));

        let shared_accept = Arc::clone(&shared);
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((stream, _peer_addr)) = listener.accept().await else {
                    break;
                };
                let state = Arc::clone(&shared_accept);
                tokio::spawn(async move {
                    handle_peer_connection(stream, state).await;
                });
            }
        });

        Ok(Self {
            local_addr,
            shared,
            accept_task,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}", self.local_addr)
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CollabLiveEvent> {
        self.shared
            .lock()
            .map(|g| g.events_tx.subscribe())
            .unwrap_or_else(|_| broadcast::channel(1).1)
    }

    pub fn snapshot(&self) -> DcResult<CollabSessionSnapshot> {
        let guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        Ok(guard.host.snapshot())
    }

    pub fn share_file(&self, rel_path: &str, initial_content: &str) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        guard.host.share_file(rel_path, initial_content)?;
        let snapshot = guard.host.snapshot();
        broadcast_snapshot(&guard, snapshot);
        Ok(())
    }

    pub fn read_shared_file(&self, rel_path: &str) -> DcResult<String> {
        let guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        guard.host.read_shared_file("host", rel_path)
    }

    /// Host approves a pending guest join request, sending them the full snapshot + CRDT docs.
    pub fn approve_guest(
        &self,
        request_id: &str,
        granted_role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let participant = guard
            .host
            .approve_guest(request_id, granted_role, custom_permissions)?;
        let snapshot = guard.host.snapshot();
        let documents = guard.host.all_shared_file_histories();

        if let Some(waiter) = guard.pending_waiters.remove(request_id) {
            let _ = waiter.tx.send(CollabWireMessage::JoinApproved {
                participant: participant.clone(),
                snapshot: snapshot.clone(),
                documents,
            });
            let _ = waiter.approval_tx.send(Ok(participant.clone()));
            guard
                .admitted_peers
                .insert(participant.id.clone(), waiter.tx);
        }

        broadcast_snapshot(&guard, snapshot);
        Ok(participant)
    }

    /// Host rejects a pending guest join request.
    pub fn reject_guest(&self, request_id: &str, reason: &str) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let _ = guard.host.reject_guest(request_id)?;
        if let Some(waiter) = guard.pending_waiters.remove(request_id) {
            let _ = waiter.tx.send(CollabWireMessage::JoinRejected {
                reason: reason.to_string(),
            });
            let _ = waiter.approval_tx.send(Err(reason.to_string()));
        }
        let snapshot = guard.host.snapshot();
        broadcast_snapshot(&guard, snapshot);
        Ok(())
    }

    /// Host updates a guest's role live.
    pub fn set_participant_role(
        &self,
        participant_id: &str,
        role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let updated = guard
            .host
            .set_participant_role(participant_id, role, custom_permissions)?;
        let snapshot = guard.host.snapshot();
        broadcast_snapshot(&guard, snapshot);
        Ok(updated)
    }

    /// Host removes an admitted guest immediately.
    pub fn kick_participant(&self, participant_id: &str) -> DcResult<CollabParticipant> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let removed = guard.host.kick_participant(participant_id)?;
        if let Some(tx) = guard.admitted_peers.remove(participant_id) {
            let _ = tx.send(CollabWireMessage::SessionEnded {
                reason: "Removed from Live Share session by host".to_string(),
            });
        }
        let snapshot = guard.host.snapshot();
        broadcast_snapshot(&guard, snapshot);
        Ok(removed)
    }

    /// Host applies a local text insert and broadcasts CRDT ops to all connected peers.
    pub fn host_insert(&self, rel_path: &str, pos: usize, text: &str) -> DcResult<Vec<CrdtOp>> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let ops = guard.host.host_local_insert(rel_path, pos, text)?;
        if !ops.is_empty() {
            broadcast_ops(&guard, "host", rel_path, &ops);
        }
        Ok(ops)
    }

    /// Host applies a local text delete and broadcasts CRDT ops to all connected peers.
    pub fn host_delete(&self, rel_path: &str, pos: usize, len: usize) -> DcResult<Vec<CrdtOp>> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let ops = guard.host.host_local_delete(rel_path, pos, len)?;
        if !ops.is_empty() {
            broadcast_ops(&guard, "host", rel_path, &ops);
        }
        Ok(ops)
    }

    /// Host submits explicit CRDT ops on a shared file and broadcasts them.
    pub fn host_submit_ops(&self, rel_path: &str, ops: Vec<CrdtOp>) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        for op in &ops {
            guard.host.apply_guest_op("host", rel_path, op.clone())?;
        }
        broadcast_ops(&guard, "host", rel_path, &ops);
        Ok(())
    }

    /// Host updates its cursor presence and broadcasts to all guests.
    pub fn host_update_presence(
        &self,
        file_path: String,
        line: u32,
        column: u32,
        selection_end_line: Option<u32>,
        selection_end_col: Option<u32>,
    ) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let presence = RemotePresence {
            participant_id: "host".to_string(),
            name: String::new(),
            color_token: String::new(),
            file_path,
            line,
            column,
            selection_end_line,
            selection_end_col,
            following_id: None,
        };
        guard.host.update_presence(presence)?;
        if let Some(updated) = guard
            .host
            .snapshot()
            .presences
            .into_iter()
            .find(|p| p.participant_id == "host")
        {
            for tx in guard.admitted_peers.values() {
                let _ = tx.send(CollabWireMessage::PresenceBroadcast {
                    presence: updated.clone(),
                });
            }
            let _ = guard
                .events_tx
                .send(CollabLiveEvent::Presence { presence: updated });
        }
        Ok(())
    }

    /// Host posts a session chat message and broadcasts to all guests.
    pub fn host_send_chat(
        &self,
        text: String,
        code_ref: Option<String>,
    ) -> DcResult<CollabChatMessage> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let msg = guard
            .host
            .post_chat_message("host", text, code_ref, now_epoch_ms())?;
        for tx in guard.admitted_peers.values() {
            let _ = tx.send(CollabWireMessage::ChatBroadcast {
                message: msg.clone(),
            });
        }
        let _ = guard.events_tx.send(CollabLiveEvent::Chat {
            message: msg.clone(),
        });
        Ok(msg)
    }

    /// Host sends a spotlight navigation invitation to all participants.
    pub fn host_spotlight(
        &self,
        file_path: &str,
        line: u32,
        column: u32,
    ) -> DcResult<SpotlightTarget> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        let target = guard.host.spotlight_all("host", file_path, line, column)?;
        for tx in guard.admitted_peers.values() {
            let _ = tx.send(CollabWireMessage::Spotlight {
                target: target.clone(),
            });
        }
        let _ = guard.events_tx.send(CollabLiveEvent::Spotlight {
            target: target.clone(),
        });
        Ok(target)
    }

    /// Adds or removes custom `.dccollabignore` patterns on the live host.
    pub fn add_ignore_pattern(&self, pattern: String) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        guard.host.add_ignore_pattern(pattern);
        Ok(())
    }

    pub fn remove_ignore_pattern(&self, pattern: &str) -> DcResult<()> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsServer state poisoned"))?;
        guard.host.remove_ignore_pattern(pattern);
        Ok(())
    }

    /// Ends the Live Share session, disconnecting all WebSocket guests and stopping the server.
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.host.end_session();
            for tx in guard.admitted_peers.values() {
                let _ = tx.send(CollabWireMessage::SessionEnded {
                    reason: "Host ended the Live Share session".to_string(),
                });
            }
            for waiter in guard.pending_waiters.values() {
                let _ = waiter.tx.send(CollabWireMessage::SessionEnded {
                    reason: "Host ended the Live Share session".to_string(),
                });
            }
            guard.admitted_peers.clear();
            guard.pending_waiters.clear();
            let _ = guard.events_tx.send(CollabLiveEvent::Ended {
                reason: "Host ended the Live Share session".to_string(),
            });
        }
        self.accept_task.abort();
    }
}

impl Drop for CollabWsServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn broadcast_snapshot(guard: &ServerSharedState, snapshot: CollabSessionSnapshot) {
    for tx in guard.admitted_peers.values() {
        let _ = tx.send(CollabWireMessage::SnapshotUpdate {
            snapshot: snapshot.clone(),
        });
    }
    let _ = guard.events_tx.send(CollabLiveEvent::Snapshot { snapshot });
}

fn broadcast_ops(guard: &ServerSharedState, sender_id: &str, file_path: &str, ops: &[CrdtOp]) {
    for (peer_id, tx) in &guard.admitted_peers {
        if peer_id != sender_id {
            let _ = tx.send(CollabWireMessage::OpsBroadcast {
                file_path: file_path.to_string(),
                sender_id: sender_id.to_string(),
                ops: ops.to_vec(),
            });
        }
    }
    let _ = guard.events_tx.send(CollabLiveEvent::Ops {
        file_path: file_path.to_string(),
        sender_id: sender_id.to_string(),
        ops: ops.to_vec(),
    });
}

async fn handle_peer_connection(
    stream: tokio::net::TcpStream,
    shared: Arc<Mutex<ServerSharedState>>,
) {
    let Ok(ws_stream) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (mut ws_write, mut ws_read) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<CollabWireMessage>();

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg)
                && ws_write.send(Message::Text(json.into())).await.is_err()
            {
                break;
            }
        }
    });

    // Step 1: Wait for JoinRequest
    let first_msg = loop {
        match ws_read.next().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(parsed) = serde_json::from_str::<CollabWireMessage>(&text) {
                    break Some(parsed);
                }
                let _ = out_tx.send(CollabWireMessage::Error {
                    code: "invalidInput".to_string(),
                    message: "Malformed Live Share handshake payload".to_string(),
                });
                break None;
            }
            Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
            _ => break None,
        }
    };

    let Some(CollabWireMessage::JoinRequest {
        invite_token,
        guest_name,
        fingerprint,
        requested_role,
    }) = first_msg
    else {
        writer_task.abort();
        return;
    };

    let (approval_tx, mut approval_rx) = mpsc::unbounded_channel();
    let req_id_opt = {
        let Ok(mut guard) = shared.lock() else {
            writer_task.abort();
            return;
        };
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
                let _ = out_tx.send(CollabWireMessage::JoinPending {
                    request_id: req_id.clone(),
                    session_id,
                });
                guard.pending_waiters.insert(
                    req_id.clone(),
                    PendingWaiter {
                        tx: out_tx.clone(),
                        approval_tx,
                    },
                );
                let snapshot = guard.host.snapshot();
                broadcast_snapshot(&guard, snapshot);
                Some(req_id)
            }
            Err(err) => {
                let _ = out_tx.send(CollabWireMessage::JoinRejected {
                    reason: err.message,
                });
                None
            }
        }
    };

    let Some(request_id) = req_id_opt else {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        writer_task.abort();
        return;
    };

    // Step 2: Wait for Host approval or client disconnect.
    let participant = tokio::select! {
        decision = approval_rx.recv() => {
            match decision {
                Some(Ok(p)) => p,
                _ => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    writer_task.abort();
                    return;
                }
            }
        }
        closed = ws_read.next() => {
            let _ = closed;
            if let Ok(mut guard) = shared.lock() {
                guard.pending_waiters.remove(&request_id);
                let _ = guard.host.reject_guest(&request_id);
                let snap = guard.host.snapshot();
                broadcast_snapshot(&guard, snap);
            }
            writer_task.abort();
            return;
        }
    };

    let peer_id = participant.id.clone();

    // Step 3: Process authenticated peer messages (CRDT ops, presence, chat).
    while let Some(frame) = ws_read.next().await {
        let text = match frame {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) | Err(_) => break,
            _ => continue,
        };
        let Ok(msg) = serde_json::from_str::<CollabWireMessage>(&text) else {
            let _ = out_tx.send(CollabWireMessage::Error {
                code: "invalidInput".to_string(),
                message: "Malformed Live Share frame".to_string(),
            });
            continue;
        };

        let Ok(mut guard) = shared.lock() else {
            break;
        };

        match msg {
            CollabWireMessage::SubmitOps { file_path, ops } => {
                let mut accepted = Vec::new();
                for op in ops {
                    match guard.host.apply_guest_op(&peer_id, &file_path, op.clone()) {
                        Ok(()) => accepted.push(op),
                        Err(err) => {
                            let _ = out_tx.send(CollabWireMessage::Error {
                                code: format!("{:?}", err.code),
                                message: err.message,
                            });
                            break;
                        }
                    }
                }
                if !accepted.is_empty() {
                    broadcast_ops(&guard, &peer_id, &file_path, &accepted);
                }
            }
            CollabWireMessage::UpdatePresence {
                file_path,
                line,
                column,
                selection_end_line,
                selection_end_col,
            } => {
                let presence = RemotePresence {
                    participant_id: peer_id.clone(),
                    name: String::new(),
                    color_token: String::new(),
                    file_path,
                    line,
                    column,
                    selection_end_line,
                    selection_end_col,
                    following_id: None,
                };
                match guard.host.update_presence(presence) {
                    Ok(()) => {
                        if let Some(updated) = guard
                            .host
                            .snapshot()
                            .presences
                            .into_iter()
                            .find(|p| p.participant_id == peer_id)
                        {
                            for (other_id, tx) in &guard.admitted_peers {
                                if other_id != &peer_id {
                                    let _ = tx.send(CollabWireMessage::PresenceBroadcast {
                                        presence: updated.clone(),
                                    });
                                }
                            }
                            let _ = guard
                                .events_tx
                                .send(CollabLiveEvent::Presence { presence: updated });
                        }
                    }
                    Err(err) => {
                        let _ = out_tx.send(CollabWireMessage::Error {
                            code: format!("{:?}", err.code),
                            message: err.message,
                        });
                    }
                }
            }
            CollabWireMessage::SendChat { text, code_ref } => {
                match guard
                    .host
                    .post_chat_message(&peer_id, text, code_ref, now_epoch_ms())
                {
                    Ok(chat_msg) => {
                        for tx in guard.admitted_peers.values() {
                            let _ = tx.send(CollabWireMessage::ChatBroadcast {
                                message: chat_msg.clone(),
                            });
                        }
                        let _ = guard
                            .events_tx
                            .send(CollabLiveEvent::Chat { message: chat_msg });
                    }
                    Err(err) => {
                        let _ = out_tx.send(CollabWireMessage::Error {
                            code: format!("{:?}", err.code),
                            message: err.message,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    // Cleanup disconnected peer.
    if let Ok(mut guard) = shared.lock() {
        guard.admitted_peers.remove(&peer_id);
        let _ = guard.host.kick_participant(&peer_id);
        let snap = guard.host.snapshot();
        broadcast_snapshot(&guard, snap);
    }
    writer_task.abort();
}
