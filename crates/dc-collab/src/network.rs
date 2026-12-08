//! Real WebSocket Live Share host server and guest client (`tokio-tungstenite`, Prompt 058).
//!
//! Provides real TCP/WebSocket networking over loopback, LAN, or TLS (`wss://`) relay endpoints:
//! - CSPRNG invite token validation (constant-time) + TTL enforcement,
//! - Explicit host approval queue (`JoinPending` -> `JoinApproved` / `JoinRejected`),
//! - Server-side RBAC enforcement (`ReadOnly` edits rejected, spoofed `SiteId` rejected),
//! - `.dccollabignore` & built-in secret exclusion enforced on every op/presence/file sync,
//! - Real-time CRDT op fan-out, remote carets/presence, spotlighting, and session chat.

use crate::crdt::{CrdtOp, RgaDocument};
use crate::session::{
    CollabChatMessage, CollabParticipant, CollabSecurityPolicy, CollabSessionHost,
    CollabSessionSnapshot, ParticipantPermissions, ParticipantRole, RemotePresence,
    SpotlightTarget,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

/// Wire protocol messages exchanged between [`CollabWsServer`] and [`CollabWsClient`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CollabWireMessage {
    JoinRequest {
        invite_token: String,
        guest_name: String,
        fingerprint: String,
        requested_role: ParticipantRole,
    },
    JoinPending {
        request_id: String,
        session_id: String,
    },
    JoinApproved {
        participant: CollabParticipant,
        snapshot: CollabSessionSnapshot,
        documents: BTreeMap<String, Vec<CrdtOp>>,
    },
    JoinRejected {
        reason: String,
    },
    SubmitOps {
        file_path: String,
        ops: Vec<CrdtOp>,
    },
    OpsBroadcast {
        file_path: String,
        sender_id: String,
        ops: Vec<CrdtOp>,
    },
    UpdatePresence {
        file_path: String,
        line: u32,
        column: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_end_line: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_end_col: Option<u32>,
    },
    PresenceBroadcast {
        presence: RemotePresence,
    },
    SendChat {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code_ref: Option<String>,
    },
    ChatBroadcast {
        message: CollabChatMessage,
    },
    SnapshotUpdate {
        snapshot: CollabSessionSnapshot,
    },
    Spotlight {
        target: SpotlightTarget,
    },
    Error {
        code: String,
        message: String,
    },
    SessionEnded {
        reason: String,
    },
}

/// Event emitted locally by [`CollabWsServer`] or [`CollabWsClient`] for UI streaming.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum CollabLiveEvent {
    Snapshot {
        snapshot: CollabSessionSnapshot,
    },
    Ops {
        file_path: String,
        sender_id: String,
        ops: Vec<CrdtOp>,
    },
    Presence {
        presence: RemotePresence,
    },
    Chat {
        message: CollabChatMessage,
    },
    Spotlight {
        target: SpotlightTarget,
    },
    Error {
        message: String,
    },
    Ended {
        reason: String,
    },
}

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

struct ClientSharedState {
    participant: Option<CollabParticipant>,
    snapshot: Option<CollabSessionSnapshot>,
    documents: BTreeMap<String, RgaDocument>,
    last_error: Option<String>,
    ended_reason: Option<String>,
    events_tx: broadcast::Sender<CollabLiveEvent>,
}

/// Live WebSocket Live Share guest client connecting to a `ws://` or `wss://` host.
pub struct CollabWsClient {
    outbound_tx: mpsc::UnboundedSender<CollabWireMessage>,
    shared: Arc<Mutex<ClientSharedState>>,
    io_task: JoinHandle<()>,
}

impl CollabWsClient {
    /// Connects to a Live Share host WebSocket URL (`ws://...` or `wss://...`) and sends
    /// a `JoinRequest`. Returns `(client, pending_request_id)` once queued on the host.
    pub async fn connect_and_request_join(
        ws_url: &str,
        invite_token: &str,
        guest_name: &str,
        fingerprint: &str,
        requested_role: ParticipantRole,
    ) -> DcResult<(Self, String)> {
        let trimmed = ws_url.trim();
        if !(trimmed.starts_with("ws://") || trimmed.starts_with("wss://")) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Live Share URL must start with ws:// or wss://: '{ws_url}'"),
            ));
        }

        let (ws_stream, _) = tokio_tungstenite::connect_async(trimmed)
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to connect to Live Share host at {trimmed}: {err}"),
                )
            })?;
        let (mut ws_write, mut ws_read) = ws_stream.split();

        let handshake = CollabWireMessage::JoinRequest {
            invite_token: invite_token.to_string(),
            guest_name: guest_name.to_string(),
            fingerprint: fingerprint.to_string(),
            requested_role,
        };
        let payload = serde_json::to_string(&handshake).map_err(|err| {
            DcError::new(DcErrorCode::Internal, format!("Serialize error: {err}"))
        })?;
        ws_write
            .send(Message::Text(payload.into()))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to send Live Share JoinRequest: {err}"),
                )
            })?;

        // Wait for JoinPending or JoinRejected
        let request_id = loop {
            match ws_read.next().await {
                Some(Ok(Message::Text(text))) => {
                    let msg: CollabWireMessage = serde_json::from_str(&text).map_err(|err| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Invalid Live Share handshake response: {err}"),
                        )
                    })?;
                    match msg {
                        CollabWireMessage::JoinPending { request_id, .. } => break request_id,
                        CollabWireMessage::JoinRejected { reason } => {
                            return Err(DcError::new(DcErrorCode::PermissionDenied, reason));
                        }
                        CollabWireMessage::Error { message, .. } => {
                            return Err(DcError::new(DcErrorCode::PermissionDenied, message));
                        }
                        _ => {}
                    }
                }
                Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
                _ => {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        "Live Share host closed connection during handshake",
                    ));
                }
            }
        };

        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<CollabWireMessage>();
        let (events_tx, _) = broadcast::channel(256);
        let shared = Arc::new(Mutex::new(ClientSharedState {
            participant: None,
            snapshot: None,
            documents: BTreeMap::new(),
            last_error: None,
            ended_reason: None,
            events_tx,
        }));

        let shared_io = Arc::clone(&shared);
        let io_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    maybe_out = outbound_rx.recv() => {
                        let Some(msg) = maybe_out else { break; };
                        if let Ok(json) = serde_json::to_string(&msg)
                            && ws_write.send(Message::Text(json.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    maybe_in = ws_read.next() => {
                        let Some(Ok(frame)) = maybe_in else { break; };
                        let Message::Text(text) = frame else { continue; };
                        let Ok(wire) = serde_json::from_str::<CollabWireMessage>(&text) else {
                            continue;
                        };
                        let Ok(mut guard) = shared_io.lock() else { break; };
                        match wire {
                            CollabWireMessage::JoinApproved {
                                participant,
                                snapshot,
                                documents,
                            } => {
                                let site_id = participant.site_id;
                                guard.participant = Some(participant);
                                guard.snapshot = Some(snapshot.clone());
                                for (path, ops) in documents {
                                    let mut doc = RgaDocument::new(site_id);
                                    doc.apply_remote_batch(&ops);
                                    guard.documents.insert(path, doc);
                                }
                                let _ = guard.events_tx.send(CollabLiveEvent::Snapshot { snapshot });
                            }
                            CollabWireMessage::JoinRejected { reason } => {
                                guard.ended_reason = Some(reason.clone());
                                let _ = guard.events_tx.send(CollabLiveEvent::Ended { reason });
                                break;
                            }
                            CollabWireMessage::OpsBroadcast {
                                file_path,
                                sender_id,
                                ops,
                            } => {
                                let site_id = guard
                                    .participant
                                    .as_ref()
                                    .map_or(0, |p| p.site_id);
                                let doc = guard
                                    .documents
                                    .entry(file_path.clone())
                                    .or_insert_with(|| RgaDocument::new(site_id));
                                doc.apply_remote_batch(&ops);
                                let _ = guard.events_tx.send(CollabLiveEvent::Ops {
                                    file_path,
                                    sender_id,
                                    ops,
                                });
                            }
                            CollabWireMessage::PresenceBroadcast { presence } => {
                                let _ = guard.events_tx.send(CollabLiveEvent::Presence { presence });
                            }
                            CollabWireMessage::ChatBroadcast { message } => {
                                if let Some(snap) = guard.snapshot.as_mut() {
                                    snap.chat.push(message.clone());
                                }
                                let _ = guard.events_tx.send(CollabLiveEvent::Chat { message });
                            }
                            CollabWireMessage::SnapshotUpdate { snapshot } => {
                                guard.snapshot = Some(snapshot.clone());
                                let _ = guard.events_tx.send(CollabLiveEvent::Snapshot { snapshot });
                            }
                            CollabWireMessage::Spotlight { target } => {
                                let _ = guard.events_tx.send(CollabLiveEvent::Spotlight { target });
                            }
                            CollabWireMessage::Error { message, .. } => {
                                guard.last_error = Some(message.clone());
                                let _ = guard.events_tx.send(CollabLiveEvent::Error { message });
                            }
                            CollabWireMessage::SessionEnded { reason } => {
                                guard.ended_reason = Some(reason.clone());
                                let _ = guard.events_tx.send(CollabLiveEvent::Ended { reason });
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
        });

        Ok((
            Self {
                outbound_tx,
                shared,
                io_task,
            },
            request_id,
        ))
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CollabLiveEvent> {
        self.shared
            .lock()
            .map(|g| g.events_tx.subscribe())
            .unwrap_or_else(|_| broadcast::channel(1).1)
    }

    pub fn participant(&self) -> Option<CollabParticipant> {
        self.shared.lock().ok().and_then(|g| g.participant.clone())
    }

    pub fn snapshot(&self) -> Option<CollabSessionSnapshot> {
        self.shared.lock().ok().and_then(|g| g.snapshot.clone())
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|g| g.last_error.clone())
    }

    pub fn document_text(&self, file_path: &str) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.documents.get(file_path).map(RgaDocument::text))
    }

    /// Performs a local guest insert and transmits the CRDT ops over WebSocket to the host.
    pub fn local_insert(&self, file_path: &str, pos: usize, text: &str) -> DcResult<Vec<CrdtOp>> {
        let mut guard = self
            .shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabWsClient state poisoned"))?;
        let site_id = guard
            .participant
            .as_ref()
            .map(|p| p.site_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Guest has not been approved by the host yet",
                )
            })?;
        let doc = guard
            .documents
            .entry(file_path.to_string())
            .or_insert_with(|| RgaDocument::new(site_id));
        let ops = doc.local_insert_str(pos, text);
        if !ops.is_empty() {
            let _ = self.outbound_tx.send(CollabWireMessage::SubmitOps {
                file_path: file_path.to_string(),
                ops: ops.clone(),
            });
        }
        Ok(ops)
    }

    /// Sends raw CRDT ops over WebSocket (also used to verify server-side RBAC enforcement).
    pub fn send_ops(&self, file_path: &str, ops: Vec<CrdtOp>) -> DcResult<()> {
        self.outbound_tx
            .send(CollabWireMessage::SubmitOps {
                file_path: file_path.to_string(),
                ops,
            })
            .map_err(|_| DcError::new(DcErrorCode::IoError, "Live Share connection closed"))
    }

    /// Sends cursor/selection presence update over WebSocket.
    pub fn send_presence(
        &self,
        file_path: String,
        line: u32,
        column: u32,
        selection_end_line: Option<u32>,
        selection_end_col: Option<u32>,
    ) -> DcResult<()> {
        self.outbound_tx
            .send(CollabWireMessage::UpdatePresence {
                file_path,
                line,
                column,
                selection_end_line,
                selection_end_col,
            })
            .map_err(|_| DcError::new(DcErrorCode::IoError, "Live Share connection closed"))
    }

    /// Sends a session chat message over WebSocket.
    pub fn send_chat(&self, text: String, code_ref: Option<String>) -> DcResult<()> {
        self.outbound_tx
            .send(CollabWireMessage::SendChat { text, code_ref })
            .map_err(|_| DcError::new(DcErrorCode::IoError, "Live Share connection closed"))
    }

    pub fn disconnect(&self) {
        self.io_task.abort();
    }
}

impl Drop for CollabWsClient {
    fn drop(&mut self) {
        self.io_task.abort();
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn wait_until<F>(mut check: F) -> bool
    where
        F: FnMut() -> bool,
    {
        for _ in 0..80 {
            if check() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        false
    }

    #[tokio::test]
    async fn real_websocket_host_and_two_guests_converge_with_rbac_and_approval() {
        let server =
            CollabWsServer::start("127.0.0.1:0", "Host Alice", CollabSecurityPolicy::default())
                .await
                .expect("start ws server");

        server
            .share_file("src/main.rs", "fn main() {}\n")
            .expect("share allowed file");
        assert!(
            server.share_file(".env", "SECRET=1").is_err(),
            ".env must remain blocked"
        );

        let token = server.snapshot().expect("snap").invite_token;
        let ws_url = server.ws_url();

        // 1. Bad invite token MUST be rejected immediately
        let bad_join = CollabWsClient::connect_and_request_join(
            &ws_url,
            "dc-live-invalid-token",
            "Mallory",
            "fp-bad",
            ParticipantRole::ReadWrite,
        )
        .await;
        assert!(bad_join.is_err());

        // 2. Guest 1 (ReadWrite) & Guest 2 (ReadOnly) connect over real loopback WebSockets
        let (guest_rw, req_rw) = CollabWsClient::connect_and_request_join(
            &ws_url,
            &token,
            "Bob",
            "fp-bob",
            ParticipantRole::ReadWrite,
        )
        .await
        .expect("guest_rw pending");

        let (guest_ro, req_ro) = CollabWsClient::connect_and_request_join(
            &ws_url,
            &token,
            "Carol",
            "fp-carol",
            ParticipantRole::ReadOnly,
        )
        .await
        .expect("guest_ro pending");

        // Host approves both guests
        server
            .approve_guest(&req_rw, ParticipantRole::ReadWrite, None)
            .expect("approve bob");
        server
            .approve_guest(&req_ro, ParticipantRole::ReadOnly, None)
            .expect("approve carol");

        assert!(
            wait_until(
                || guest_rw.document_text("src/main.rs").as_deref() == Some("fn main() {}\n")
            )
            .await,
            "guest_rw receives initial document snapshot"
        );
        assert!(
            wait_until(
                || guest_ro.document_text("src/main.rs").as_deref() == Some("fn main() {}\n")
            )
            .await,
            "guest_ro receives initial document snapshot"
        );

        // 3. Concurrent edits from Host and Guest RW over real WebSockets MUST converge on all 3 peers!
        server
            .host_insert("src/main.rs", 0, "// live\n")
            .expect("host insert");
        guest_rw
            .local_insert("src/main.rs", 11, "println!(\"ws\");")
            .expect("guest_rw insert");

        let expected = "// live\nfn main() {println!(\"ws\");}\n";
        assert!(
            wait_until(|| server.read_shared_file("src/main.rs").ok().as_deref() == Some(expected))
                .await,
            "server converged"
        );
        assert!(
            wait_until(|| guest_rw.document_text("src/main.rs").as_deref() == Some(expected)).await,
            "guest_rw converged"
        );
        assert!(
            wait_until(|| guest_ro.document_text("src/main.rs").as_deref() == Some(expected)).await,
            "guest_ro converged"
        );

        // 4. ReadOnly guest attempting to edit MUST be rejected server-side!
        let _ = guest_ro.local_insert("src/main.rs", 0, "ILLEGAL");
        assert!(
            wait_until(|| guest_ro.last_error().is_some()).await,
            "readonly edit must receive server RBAC error"
        );
        assert_eq!(
            server.read_shared_file("src/main.rs").expect("host text"),
            expected
        );

        // 5. Real WebSocket chat broadcast
        guest_rw
            .send_chat(
                "Check src/main.rs:1".to_string(),
                Some("src/main.rs:1".to_string()),
            )
            .expect("send chat");
        assert!(
            wait_until(|| !server.snapshot().unwrap().chat.is_empty()).await,
            "host received guest chat"
        );

        server.shutdown();
    }
}
