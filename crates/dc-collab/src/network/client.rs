use super::{CollabLiveEvent, CollabWireMessage};
use crate::crdt::{CrdtOp, RgaDocument};
use crate::session::{CollabParticipant, CollabSessionSnapshot, ParticipantRole};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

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
