//! Encrypted Live Share Guest client supporting Direct (`ws://`/`wss://`) and Relay
//! (`dc-collab-relay`) connections, Rust-to-Rust CRDT-Rope deltas, reconnect catch-up,
//! and host-proxied save, rename, search, and shared terminal/agent operations.

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::{CollabCipher, CollabInviteLink, CollabInviteMode, RoomKey};
use crate::delta::{CoalescedTextPatch, LocalCharEdit, coalesce_deltas};
use crate::guest_io::{
    GuestSharedState, PendingRpcReply, open_transport_and_register_if_relay, read_wire_envelope,
    run_guest_io_loop, send_wire_envelope,
};
use crate::protocol::{
    CollabSearchHitDto, CollabSessionEvent, CollabSharedAgentSession, CollabSharedFileInfo,
    CollabSharedTerminalInfo, CollabWireV2,
};
use crate::security_guard::normalize_rel_path;
use crate::session::{
    CollabParticipant, CollabSessionSnapshot, ParticipantPermissions, ParticipantRole,
};
use crate::tls::CollabTlsClientConfig;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

const RPC_TIMEOUT: Duration = Duration::from_secs(10);

/// Guest-side callbacks coupling [`CollabEncryptedClient`] directly to the IDE's Rust `EditorSession`s.
pub trait CollabGuestCallbacks: Send + Sync + 'static {
    fn on_remote_deltas(&self, _rel_path: &str, _patches: Vec<CoalescedTextPatch>) {}
    fn on_file_saved(&self, _rel_path: &str, _saved_by: &str) {}
    fn on_file_renamed(&self, _old_path: &str, _new_path: &str) {}
    fn on_file_closed(&self, _rel_path: &str) {}
    fn on_role_changed(&self, _role: ParticipantRole, _permissions: ParticipantPermissions) {}
}

#[derive(Debug, Default)]
pub struct DefaultGuestCallbacks;

impl CollabGuestCallbacks for DefaultGuestCallbacks {}

/// Connection parameters for joining a Live Share session as a guest.
#[derive(Debug, Clone)]
pub struct CollabGuestJoinConfig {
    pub mode: CollabInviteMode,
    pub endpoint_url: String,
    pub room_id: String,
    pub invite_token: String,
    pub room_key: RoomKey,
    pub relay_auth_token: Option<String>,
    pub tls_config: CollabTlsClientConfig,
    pub guest_name: String,
    pub fingerprint: String,
    pub requested_role: ParticipantRole,
}

impl CollabGuestJoinConfig {
    /// Builds guest connection settings directly from a `dc-collab://join?...#t=...&k=...` URI.
    pub fn from_invite_link(
        invite_uri: &str,
        guest_name: impl Into<String>,
        fingerprint: impl Into<String>,
        requested_role: ParticipantRole,
        relay_auth_token: Option<String>,
        ca_cert_path: Option<std::path::PathBuf>,
    ) -> DcResult<Self> {
        let parsed = CollabInviteLink::parse_uri(invite_uri)?;
        Ok(Self {
            mode: parsed.mode,
            endpoint_url: parsed.endpoint_url,
            room_id: parsed.room_id,
            invite_token: parsed.invite_token,
            room_key: parsed.room_key,
            relay_auth_token,
            tls_config: CollabTlsClientConfig {
                ca_cert_path,
                pinned_cert_sha256: parsed.tls_cert_fingerprint,
            },
            guest_name: guest_name.into(),
            fingerprint: fingerprint.into(),
            requested_role,
        })
    }
}

/// Encrypted Live Share Guest client with local CRDT buffers, Rust-to-Rust delta callbacks,
/// and reconnect catch-up.
pub struct CollabEncryptedClient {
    outbound_tx: Mutex<mpsc::UnboundedSender<CollabWireV2>>,
    shared: Arc<Mutex<GuestSharedState>>,
    io_task: Mutex<Option<JoinHandle<()>>>,
    next_rpc_seq: AtomicU64,
}

impl CollabEncryptedClient {
    pub async fn connect_and_request_join(
        config: CollabGuestJoinConfig,
        callbacks: Arc<dyn CollabGuestCallbacks>,
    ) -> DcResult<(Self, String)> {
        if config.guest_name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Guest name cannot be empty",
            ));
        }

        let mut ephemeral_bytes = [0u8; 8];
        getrandom::fill(&mut ephemeral_bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("OS CSPRNG failed while creating guest sender ID: {err}"),
            )
        })?;
        let mut ephem_hex = String::with_capacity(16);
        for b in ephemeral_bytes {
            use std::fmt::Write;
            let _ = write!(&mut ephem_hex, "{b:02x}");
        }
        let ephemeral_sender_id = format!("pending-{ephem_hex}");

        let mut cipher = CollabCipher::new(config.room_id.clone(), config.room_key.clone())?;
        let (mut ws_write, mut ws_read) = open_transport_and_register_if_relay(&config).await?;

        let join_msg = CollabWireV2::JoinRequest {
            invite_token: config.invite_token.clone(),
            guest_name: config.guest_name.clone(),
            fingerprint: config.fingerprint.clone(),
            requested_role: config.requested_role,
        };
        let sealed = cipher.seal_json(&ephemeral_sender_id, Some("host"), &join_msg)?;
        send_wire_envelope(&mut ws_write, &config, &sealed).await?;

        let request_id = loop {
            let envelope = read_wire_envelope(&mut ws_read, config.mode).await?;
            let wire: CollabWireV2 = cipher.open_json(Some("host"), &envelope)?;
            match wire {
                CollabWireV2::JoinPending { request_id, .. } => break request_id,
                CollabWireV2::JoinRejected { reason } => {
                    return Err(DcError::new(DcErrorCode::PermissionDenied, reason));
                }
                CollabWireV2::Error { message, .. } => {
                    return Err(DcError::new(DcErrorCode::PermissionDenied, message));
                }
                _ => {}
            }
        };

        let (outbound_tx, outbound_rx) = mpsc::unbounded_channel::<CollabWireV2>();
        let (events_tx, _) = broadcast::channel(512);
        let shared = Arc::new(Mutex::new(GuestSharedState {
            config,
            ephemeral_sender_id,
            participant: None,
            resume_token: None,
            snapshot: None,
            shared_files: Vec::new(),
            shared_terminals: Vec::new(),
            shared_agents: Vec::new(),
            docs: BTreeMap::new(),
            offline_pending_ops: BTreeMap::new(),
            connected: true,
            cipher,
            pending_rpcs: HashMap::new(),
            last_error: None,
            ended_reason: None,
            events_tx,
            callbacks,
        }));

        let shared_io = Arc::clone(&shared);
        let task = tokio::spawn(async move {
            run_guest_io_loop(ws_write, ws_read, outbound_rx, shared_io).await;
        });

        Ok((
            Self {
                outbound_tx: Mutex::new(outbound_tx),
                shared,
                io_task: Mutex::new(Some(task)),
                next_rpc_seq: AtomicU64::new(1),
            },
            request_id,
        ))
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CollabSessionEvent> {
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

    pub fn shared_files(&self) -> Vec<CollabSharedFileInfo> {
        self.shared
            .lock()
            .map(|g| g.shared_files.clone())
            .unwrap_or_default()
    }

    pub fn shared_terminals(&self) -> Vec<CollabSharedTerminalInfo> {
        self.shared
            .lock()
            .map(|g| g.shared_terminals.clone())
            .unwrap_or_default()
    }

    pub fn shared_agents(&self) -> Vec<CollabSharedAgentSession> {
        self.shared
            .lock()
            .map(|g| g.shared_agents.clone())
            .unwrap_or_default()
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|g| g.last_error.clone())
    }

    pub fn document_text(&self, rel_path: &str) -> Option<String> {
        let norm = normalize_rel_path(rel_path);
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.docs.get(&norm).map(RgaDocument::text))
    }

    pub fn guest_apply_local_edits(
        &self,
        rel_path: &str,
        edits: &[LocalCharEdit],
    ) -> DcResult<Vec<CrdtOp>> {
        if edits.is_empty() {
            return Ok(Vec::new());
        }
        let norm = normalize_rel_path(rel_path);
        let (ops, is_connected) = {
            let mut guard = self.lock_shared()?;
            let site_id = guard
                .participant
                .as_ref()
                .map(|p| p.site_id)
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::PermissionDenied,
                        "Guest has not been approved by host yet",
                    )
                })?;
            let doc = guard
                .docs
                .entry(norm.clone())
                .or_insert_with(|| RgaDocument::new(site_id));
            let ops = doc.local_apply_char_edits(edits);
            if !guard.connected && !ops.is_empty() {
                guard
                    .offline_pending_ops
                    .entry(norm.clone())
                    .or_default()
                    .extend(ops.clone());
            }
            (ops, guard.connected)
        };
        if is_connected && !ops.is_empty() {
            let _ = self.send_wire(CollabWireV2::SubmitOps {
                file_path: norm,
                ops: ops.clone(),
            });
        }
        Ok(ops)
    }

    pub fn guest_local_undo(&self, rel_path: &str) -> DcResult<Vec<CoalescedTextPatch>> {
        let norm = normalize_rel_path(rel_path);
        let (ops, deltas, is_connected) = {
            let mut guard = self.lock_shared()?;
            let Some(doc) = guard.docs.get_mut(&norm) else {
                return Ok(Vec::new());
            };
            let (ops, deltas) = doc.local_undo_with_deltas();
            if !guard.connected && !ops.is_empty() {
                guard
                    .offline_pending_ops
                    .entry(norm.clone())
                    .or_default()
                    .extend(ops.clone());
            }
            (ops, deltas, guard.connected)
        };
        if is_connected && !ops.is_empty() {
            let _ = self.send_wire(CollabWireV2::SubmitOps {
                file_path: norm,
                ops,
            });
        }
        Ok(coalesce_deltas(&deltas))
    }

    pub fn guest_local_redo(&self, rel_path: &str) -> DcResult<Vec<CoalescedTextPatch>> {
        let norm = normalize_rel_path(rel_path);
        let (ops, deltas, is_connected) = {
            let mut guard = self.lock_shared()?;
            let Some(doc) = guard.docs.get_mut(&norm) else {
                return Ok(Vec::new());
            };
            let (ops, deltas) = doc.local_redo_with_deltas();
            if !guard.connected && !ops.is_empty() {
                guard
                    .offline_pending_ops
                    .entry(norm.clone())
                    .or_default()
                    .extend(ops.clone());
            }
            (ops, deltas, guard.connected)
        };
        if is_connected && !ops.is_empty() {
            let _ = self.send_wire(CollabWireV2::SubmitOps {
                file_path: norm,
                ops,
            });
        }
        Ok(coalesce_deltas(&deltas))
    }

    pub fn send_raw_ops(&self, rel_path: &str, ops: Vec<CrdtOp>) -> DcResult<()> {
        self.send_wire(CollabWireV2::SubmitOps {
            file_path: normalize_rel_path(rel_path),
            ops,
        })
    }

    pub async fn request_open_file(&self, rel_path: &str) -> DcResult<(String, bool)> {
        let norm = normalize_rel_path(rel_path);
        if let Some((text, dirty)) = {
            let guard = self.lock_shared()?;
            guard.docs.get(&norm).map(|d| {
                let is_dirty = guard
                    .shared_files
                    .iter()
                    .find(|f| f.rel_path == norm)
                    .is_some_and(|f| f.dirty);
                (d.text(), is_dirty)
            })
        } {
            return Ok((text, dirty));
        }

        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::OpenFile(tx));
        self.send_wire(CollabWireV2::OpenFileRequest {
            request_id: req_id,
            file_path: norm,
        })?;
        await_rpc(rx).await
    }

    pub async fn request_list_files(&self) -> DcResult<Vec<String>> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::ListFiles(tx));
        self.send_wire(CollabWireV2::ListFilesRequest { request_id: req_id })?;
        await_rpc(rx).await
    }

    pub async fn request_save_file(&self, rel_path: &str) -> DcResult<()> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::Save(tx));
        self.send_wire(CollabWireV2::RequestSave {
            request_id: req_id,
            file_path: normalize_rel_path(rel_path),
        })?;
        await_rpc(rx).await
    }

    pub async fn request_rename_file(&self, old_path: &str, new_path: &str) -> DcResult<()> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::Rename(tx));
        self.send_wire(CollabWireV2::RequestRename {
            request_id: req_id,
            old_path: normalize_rel_path(old_path),
            new_path: normalize_rel_path(new_path),
        })?;
        await_rpc(rx).await
    }

    pub async fn request_search(
        &self,
        query: &str,
        case_sensitive: bool,
        regex: bool,
        max_results: usize,
    ) -> DcResult<Vec<CollabSearchHitDto>> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::Search(tx));
        self.send_wire(CollabWireV2::RequestSearch {
            request_id: req_id,
            query: query.to_string(),
            case_sensitive,
            regex,
            max_results,
        })?;
        await_rpc(rx).await
    }

    pub async fn send_terminal_write(&self, terminal_id: &str, data: &str) -> DcResult<()> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::TerminalWrite(tx));
        self.send_wire(CollabWireV2::TerminalWrite {
            request_id: req_id,
            terminal_id: terminal_id.to_string(),
            data: data.to_string(),
        })?;
        await_rpc(rx).await
    }

    pub async fn attempt_agent_approval(
        &self,
        agent_session_id: &str,
        action: &str,
    ) -> DcResult<()> {
        let req_id = self.next_rpc_id();
        let (tx, rx) = oneshot::channel();
        self.lock_shared()?
            .pending_rpcs
            .insert(req_id.clone(), PendingRpcReply::AgentApproval(tx));
        self.send_wire(CollabWireV2::AgentApprovalAttempt {
            request_id: req_id,
            agent_session_id: agent_session_id.to_string(),
            action: action.to_string(),
        })?;
        await_rpc(rx).await
    }

    pub fn send_presence(
        &self,
        file_path: String,
        line: u32,
        column: u32,
        selection_end_line: Option<u32>,
        selection_end_col: Option<u32>,
    ) -> DcResult<()> {
        self.send_wire(CollabWireV2::UpdatePresence {
            file_path: normalize_rel_path(&file_path),
            line,
            column,
            selection_end_line,
            selection_end_col,
        })
    }

    pub fn send_chat(&self, text: String, code_ref: Option<String>) -> DcResult<()> {
        self.send_wire(CollabWireV2::SendChat { text, code_ref })
    }

    pub fn drop_transport_for_reconnect(&self) {
        if let Ok(mut task) = self.io_task.lock()
            && let Some(h) = task.take()
        {
            h.abort();
        }
        if let Ok(mut guard) = self.shared.lock() {
            guard.connected = false;
        }
    }

    pub async fn reconnect_and_resync(&self) -> DcResult<()> {
        let (config, participant, resume_token, pending_ops, ephem_id) = {
            let guard = self.lock_shared()?;
            let participant = guard.participant.clone().ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Cannot reconnect before initial approval",
                )
            })?;
            (
                guard.config.clone(),
                participant,
                guard.resume_token.clone().unwrap_or_default(),
                guard.offline_pending_ops.clone(),
                guard.ephemeral_sender_id.clone(),
            )
        };

        let mut new_cipher = CollabCipher::new(config.room_id.clone(), config.room_key.clone())?;
        let (mut ws_write, mut ws_read) = open_transport_and_register_if_relay(&config).await?;

        let resume = CollabWireV2::ResumeSession {
            invite_token: config.invite_token.clone(),
            resume_token,
            participant_id: participant.id.clone(),
            guest_name: participant.name.clone(),
            fingerprint: participant.fingerprint.clone(),
            pending_ops,
        };
        let sealed = new_cipher.seal_json(&ephem_id, Some("host"), &resume)?;
        send_wire_envelope(&mut ws_write, &config, &sealed).await?;

        let accepted_msg = loop {
            let env = read_wire_envelope(&mut ws_read, config.mode).await?;
            let wire: CollabWireV2 = new_cipher.open_json(Some("host"), &env)?;
            match wire {
                CollabWireV2::ResumeAccepted { .. } => break wire,
                CollabWireV2::JoinRejected { reason } => {
                    return Err(DcError::new(DcErrorCode::PermissionDenied, reason));
                }
                _ => {}
            }
        };

        let mut delta_callbacks = Vec::new();
        {
            let mut guard = self.lock_shared()?;
            guard.cipher = new_cipher;
            guard.connected = true;
            guard.offline_pending_ops.clear();
            if let CollabWireV2::ResumeAccepted {
                participant: new_p,
                snapshot,
                shared_files,
                documents,
                shared_terminals,
                shared_agents,
            } = accepted_msg
            {
                let site_id = new_p.site_id;
                guard.participant = Some(new_p.clone());
                guard.snapshot = Some(snapshot.clone());
                guard.shared_files = shared_files.clone();
                if !shared_terminals.is_empty() {
                    guard.shared_terminals = shared_terminals;
                }
                if !shared_agents.is_empty() {
                    guard.shared_agents = shared_agents;
                }
                // Ensure every already-open local RGA document has `site_id == new_p.site_id`.
                for doc in guard.docs.values_mut() {
                    doc.set_site_id(site_id);
                }
                for (path, ops) in documents {
                    let doc = guard
                        .docs
                        .entry(path.clone())
                        .or_insert_with(|| RgaDocument::new(site_id));
                    doc.set_site_id(site_id);
                    let deltas = doc.apply_remote_batch_with_deltas(&ops);
                    let patches = coalesce_deltas(&deltas);
                    if !patches.is_empty() {
                        delta_callbacks.push((path, patches));
                    }
                }
                let _ = guard.events_tx.send(CollabSessionEvent::Snapshot {
                    snapshot: Box::new(snapshot),
                    shared_files,
                    shared_terminals: guard.shared_terminals.clone(),
                    shared_agents: guard.shared_agents.clone(),
                    local_participant_id: new_p.id,
                });
            }
        }

        let cb = self.lock_shared()?.callbacks.clone();
        for (path, patches) in delta_callbacks {
            cb.on_remote_deltas(&path, patches);
        }

        let (new_tx, new_rx) = mpsc::unbounded_channel::<CollabWireV2>();
        if let Ok(mut tx_guard) = self.outbound_tx.lock() {
            *tx_guard = new_tx;
        }
        let shared_io = Arc::clone(&self.shared);
        let task = tokio::spawn(async move {
            run_guest_io_loop(ws_write, ws_read, new_rx, shared_io).await;
        });
        if let Ok(mut h_guard) = self.io_task.lock()
            && let Some(prev) = h_guard.replace(task)
        {
            prev.abort();
        }
        Ok(())
    }

    pub fn disconnect(&self) {
        if let Ok(mut h) = self.io_task.lock()
            && let Some(task) = h.take()
        {
            task.abort();
        }
        if let Ok(mut guard) = self.shared.lock() {
            guard.connected = false;
        }
    }

    fn next_rpc_id(&self) -> String {
        let seq = self.next_rpc_seq.fetch_add(1, Ordering::Relaxed);
        format!("rpc-{seq}")
    }

    fn send_wire(&self, msg: CollabWireV2) -> DcResult<()> {
        let guard = self
            .outbound_tx
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "Guest outbound lock poisoned"))?;
        guard
            .send(msg)
            .map_err(|_| DcError::new(DcErrorCode::IoError, "Live Share connection closed"))
    }

    fn lock_shared(&self) -> DcResult<std::sync::MutexGuard<'_, GuestSharedState>> {
        self.shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabEncryptedClient poisoned"))
    }
}

impl Drop for CollabEncryptedClient {
    fn drop(&mut self) {
        self.disconnect();
    }
}

async fn await_rpc<T>(rx: oneshot::Receiver<DcResult<T>>) -> DcResult<T> {
    match tokio::time::timeout(RPC_TIMEOUT, rx).await {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err(DcError::new(
            DcErrorCode::IoError,
            "Live Share connection closed while waiting for host response",
        )),
        Err(_) => Err(DcError::new(
            DcErrorCode::IoError,
            "Timed out waiting for Live Share host response",
        )),
    }
}
