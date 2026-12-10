//! Encrypted, host-authoritative Live Share server supporting Localhost, LAN (optional TLS),
//! and self-hosted `dc-collab-relay` (`ws://` / `wss://`) transports.

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::{CollabCipher, RoomKey};
use crate::delta::{CoalescedTextPatch, LocalCharEdit, coalesce_deltas};
use crate::host_dispatch::now_epoch_ms;
use crate::host_transport::{start_direct_transport, start_relay_transport};
use crate::protocol::{
    CollabConnectionMode, CollabSearchHitDto, CollabSessionEvent, CollabSharedAgentSession,
    CollabSharedFileInfo, CollabSharedTerminalInfo, CollabWireV2,
};
use crate::security_guard::{
    CollabPathGuard, normalize_rel_path, sanitize_agent_diff_files, sanitize_agent_transcript,
    sanitize_collab_stream_output,
};
use crate::session::{
    CollabChatMessage, CollabParticipant, CollabSecurityPolicy, CollabSessionHost,
    CollabSessionSnapshot, ParticipantPermissions, ParticipantRole, RemotePresence,
    SpotlightTarget,
};
use crate::tls::CollabTlsClientConfig;
use dc_core::{
    DcError, DcErrorCode, DcResult, SearchScope, WorkspaceSearchOptions, search_workspace,
};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

/// Maximum incoming/outgoing WebSocket frame size (512 KiB).
pub(crate) const MAX_COLLAB_FRAME_BYTES: usize = 512 * 1024;

/// Configuration for starting [`CollabEncryptedHost`].
#[derive(Debug, Clone)]
pub struct CollabHostStartConfig {
    pub host_name: String,
    pub mode: CollabConnectionMode,
    /// Required for `Lan` mode (explicitly chosen local IP address, e.g. `"192.168.1.25"`).
    pub bind_interface: Option<String>,
    /// Required for `Relay` mode (user-configured self-hosted relay URL; no public default!).
    pub relay_url: Option<String>,
    /// Optional pre-shared relay access token (matches `dc-collab-relay --auth-token`).
    pub relay_auth_token: Option<String>,
    /// Optional PEM cert + key for direct TLS (`Lan` / `Localhost`).
    pub tls_cert_path: Option<PathBuf>,
    pub tls_key_path: Option<PathBuf>,
    /// When `true` in `Lan` mode without explicit cert files, generates an ephemeral Ed25519 TLS cert
    /// and embeds its SHA-256 fingerprint in the invite link `#fragment`.
    pub enable_ephemeral_lan_tls: bool,
    /// Client TLS configuration used when Host connects outbound to a `wss://` Relay.
    pub relay_tls_config: CollabTlsClientConfig,
    /// Optional workspace root enabling `.dccollabignore` loading, canonical confinement, and save/search.
    pub workspace_root: Option<PathBuf>,
    /// Extra custom ignore patterns merged with `<workspace_root>/.dccollabignore`.
    pub extra_ignore_patterns: Vec<String>,
}

impl Default for CollabHostStartConfig {
    fn default() -> Self {
        Self {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            bind_interface: None,
            relay_url: None,
            relay_auth_token: None,
            tls_cert_path: None,
            tls_key_path: None,
            enable_ephemeral_lan_tls: true,
            relay_tls_config: CollabTlsClientConfig::default(),
            workspace_root: None,
            extra_ignore_patterns: Vec::new(),
        }
    }
}

/// Host-side callbacks coupling [`CollabEncryptedHost`] directly to the IDE's Rust Rope, FS, PTY,
/// and Workspace Trust checks without any Tauri dependency in `dc-collab`.
pub trait CollabHostCallbacks: Send + Sync + 'static {
    fn on_remote_deltas(&self, _rel_path: &str, _patches: Vec<CoalescedTextPatch>) {}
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

pub(crate) type OutboundWireTx = mpsc::UnboundedSender<CollabWireV2>;

pub(crate) struct PeerSlot {
    pub(crate) ephemeral_sender_id: String,
    pub(crate) participant_id: Option<String>,
    pub(crate) pending_request_id: Option<String>,
    pub(crate) tx: OutboundWireTx,
}

pub(crate) struct HostSharedState {
    pub(crate) host: CollabSessionHost,
    pub(crate) path_guard: CollabPathGuard,
    pub(crate) cipher: CollabCipher,
    pub(crate) docs: BTreeMap<String, RgaDocument>,
    pub(crate) file_meta: BTreeMap<String, CollabSharedFileInfo>,
    pub(crate) shared_terminals: BTreeMap<String, CollabSharedTerminalInfo>,
    pub(crate) shared_agents: BTreeMap<String, CollabSharedAgentSession>,
    pub(crate) slots: HashMap<String, PeerSlot>,
    pub(crate) participant_to_conn: HashMap<String, String>,
    pub(crate) request_to_conn: HashMap<String, String>,
    pub(crate) disconnected_participants: HashMap<String, CollabParticipant>,
    pub(crate) events_tx: broadcast::Sender<CollabSessionEvent>,
    pub(crate) callbacks: Arc<dyn CollabHostCallbacks>,
    pub(crate) next_conn_seq: u64,
}

impl HostSharedState {
    pub(crate) fn shared_files_vec(&self) -> Vec<CollabSharedFileInfo> {
        self.file_meta.values().cloned().collect()
    }

    pub(crate) fn shared_terminals_vec(&self) -> Vec<CollabSharedTerminalInfo> {
        self.shared_terminals.values().cloned().collect()
    }

    pub(crate) fn shared_agents_vec(&self) -> Vec<CollabSharedAgentSession> {
        self.shared_agents.values().cloned().collect()
    }

    pub(crate) fn all_doc_histories(&self) -> BTreeMap<String, Vec<CrdtOp>> {
        self.docs
            .iter()
            .filter(|(p, _)| self.path_guard.validate_read_path(p).is_ok())
            .map(|(p, d)| (p.clone(), d.history_ops().to_vec()))
            .collect()
    }

    pub(crate) fn emit_snapshot(&self) {
        let snapshot = self.host.snapshot();
        let shared_files = self.shared_files_vec();
        let shared_terminals = self.shared_terminals_vec();
        let shared_agents = self.shared_agents_vec();
        for conn_id in self.participant_to_conn.values() {
            if let Some(slot) = self.slots.get(conn_id) {
                let _ = slot.tx.send(CollabWireV2::SnapshotUpdate {
                    snapshot: snapshot.clone(),
                    shared_files: shared_files.clone(),
                    shared_terminals: shared_terminals.clone(),
                });
            }
        }
        let _ = self.events_tx.send(CollabSessionEvent::Snapshot {
            snapshot: Box::new(snapshot),
            shared_files,
            shared_terminals,
            shared_agents,
            local_participant_id: "host".to_string(),
        });
    }

    pub(crate) fn broadcast_to_admitted(
        &self,
        exclude_participant: Option<&str>,
        msg: CollabWireV2,
    ) {
        for (pid, conn_id) in &self.participant_to_conn {
            if exclude_participant == Some(pid.as_str()) {
                continue;
            }
            if let Some(slot) = self.slots.get(conn_id) {
                let _ = slot.tx.send(msg.clone());
            }
        }
    }

    pub(crate) fn participant_by_id(&self, participant_id: &str) -> Option<CollabParticipant> {
        self.host
            .snapshot()
            .participants
            .into_iter()
            .find(|p| p.id == participant_id)
    }
}

/// Encrypted, multi-mode Live Share Host supporting Localhost, LAN (+TLS), and Relay (`dc-collab-relay`).
pub struct CollabEncryptedHost {
    mode: CollabConnectionMode,
    endpoint_url: String,
    room_id: String,
    invite_link: String,
    tls_fingerprint: Option<String>,
    shared: Arc<Mutex<HostSharedState>>,
    driver_task: JoinHandle<()>,
}

impl CollabEncryptedHost {
    pub async fn start(
        config: CollabHostStartConfig,
        callbacks: Arc<dyn CollabHostCallbacks>,
    ) -> DcResult<Self> {
        let path_guard = match config.workspace_root.clone() {
            Some(root) => {
                let extra = config.extra_ignore_patterns.clone();
                tokio::task::spawn_blocking(move || {
                    CollabPathGuard::from_workspace_root(root, &extra)
                })
                .await
                .map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to load .dccollabignore: {err}"),
                    )
                })?
            }
            None => CollabPathGuard::policy_only(CollabSecurityPolicy::new(
                config.extra_ignore_patterns.clone(),
            )),
        };

        let host = CollabSessionHost::new(config.host_name.clone(), path_guard.policy().clone());
        let room_id = host.session_id().to_string();
        let invite_token = host.invite_token().to_string();
        let room_key = RoomKey::generate()?;
        let cipher = CollabCipher::new(room_id.clone(), room_key.clone())?;
        let (events_tx, _) = broadcast::channel(512);

        let shared = Arc::new(Mutex::new(HostSharedState {
            host,
            path_guard,
            cipher,
            docs: BTreeMap::new(),
            file_meta: BTreeMap::new(),
            shared_terminals: BTreeMap::new(),
            shared_agents: BTreeMap::new(),
            slots: HashMap::new(),
            participant_to_conn: HashMap::new(),
            request_to_conn: HashMap::new(),
            disconnected_participants: HashMap::new(),
            events_tx,
            callbacks,
            next_conn_seq: 1,
        }));

        let started = match config.mode {
            CollabConnectionMode::Localhost | CollabConnectionMode::Lan => {
                start_direct_transport(
                    &config,
                    &room_id,
                    invite_token,
                    room_key,
                    Arc::clone(&shared),
                )
                .await?
            }
            CollabConnectionMode::Relay => {
                start_relay_transport(
                    &config,
                    &room_id,
                    invite_token,
                    room_key,
                    Arc::clone(&shared),
                )
                .await?
            }
        };

        Ok(Self {
            mode: config.mode,
            endpoint_url: started.endpoint_url,
            room_id,
            invite_link: started.invite_link,
            tls_fingerprint: started.tls_fingerprint,
            shared,
            driver_task: started.driver_task,
        })
    }

    pub fn mode(&self) -> CollabConnectionMode {
        self.mode
    }

    pub fn endpoint_url(&self) -> &str {
        &self.endpoint_url
    }

    pub fn room_id(&self) -> &str {
        &self.room_id
    }

    pub fn invite_link(&self) -> &str {
        &self.invite_link
    }

    pub fn tls_fingerprint(&self) -> Option<&str> {
        self.tls_fingerprint.as_deref()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CollabSessionEvent> {
        self.shared
            .lock()
            .map(|g| g.events_tx.subscribe())
            .unwrap_or_else(|_| broadcast::channel(1).1)
    }

    pub fn snapshot(&self) -> DcResult<CollabSessionSnapshot> {
        Ok(self.lock_shared()?.host.snapshot())
    }

    pub fn shared_files(&self) -> DcResult<Vec<CollabSharedFileInfo>> {
        Ok(self.lock_shared()?.shared_files_vec())
    }

    pub fn shared_terminals(&self) -> DcResult<Vec<CollabSharedTerminalInfo>> {
        Ok(self.lock_shared()?.shared_terminals_vec())
    }

    pub fn shared_agents(&self) -> DcResult<Vec<CollabSharedAgentSession>> {
        Ok(self.lock_shared()?.shared_agents_vec())
    }

    pub fn path_guard(&self) -> DcResult<CollabPathGuard> {
        Ok(self.lock_shared()?.path_guard.clone())
    }

    pub fn document_text(&self, rel_path: &str) -> DcResult<String> {
        let guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(rel_path)?;
        guard.docs.get(&norm).map(RgaDocument::text).ok_or_else(|| {
            DcError::with_path(
                DcErrorCode::NotFound,
                "Shared file is not registered in this session",
                rel_path,
            )
        })
    }

    pub fn share_file_from_rope(
        &self,
        rel_path: &str,
        initial_text: &str,
        dirty: bool,
    ) -> DcResult<String> {
        let mut guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(rel_path)?;
        let doc = RgaDocument::from_initial_text(1, initial_text);
        let ops = doc.snapshot_ops();
        guard.docs.insert(norm.clone(), doc);
        guard.file_meta.insert(
            norm.clone(),
            CollabSharedFileInfo {
                rel_path: norm.clone(),
                dirty,
                open_on_host: true,
            },
        );
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::FileOpened {
                file_path: norm.clone(),
                ops,
                dirty,
            },
        );
        let _ = guard.events_tx.send(CollabSessionEvent::FileOpened {
            file_path: norm.clone(),
            dirty,
        });
        guard.emit_snapshot();
        Ok(norm)
    }

    pub fn host_apply_local_edits(
        &self,
        rel_path: &str,
        edits: &[LocalCharEdit],
    ) -> DcResult<Vec<CrdtOp>> {
        if edits.is_empty() {
            return Ok(Vec::new());
        }
        let mut guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(rel_path)?;
        let doc = guard
            .docs
            .entry(norm.clone())
            .or_insert_with(|| RgaDocument::new(1));
        let ops = doc.local_apply_char_edits(edits);
        if let Some(meta) = guard.file_meta.get_mut(&norm) {
            meta.dirty = true;
        }
        if !ops.is_empty() {
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::OpsBroadcast {
                    file_path: norm,
                    sender_id: "host".to_string(),
                    ops: ops.clone(),
                },
            );
        }
        Ok(ops)
    }

    pub fn host_local_undo(&self, rel_path: &str) -> DcResult<Vec<CoalescedTextPatch>> {
        let mut guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(rel_path)?;
        let Some(doc) = guard.docs.get_mut(&norm) else {
            return Ok(Vec::new());
        };
        let (ops, deltas) = doc.local_undo_with_deltas();
        if !ops.is_empty() {
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::OpsBroadcast {
                    file_path: norm,
                    sender_id: "host".to_string(),
                    ops,
                },
            );
        }
        Ok(coalesce_deltas(&deltas))
    }

    pub fn host_local_redo(&self, rel_path: &str) -> DcResult<Vec<CoalescedTextPatch>> {
        let mut guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(rel_path)?;
        let Some(doc) = guard.docs.get_mut(&norm) else {
            return Ok(Vec::new());
        };
        let (ops, deltas) = doc.local_redo_with_deltas();
        if !ops.is_empty() {
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::OpsBroadcast {
                    file_path: norm,
                    sender_id: "host".to_string(),
                    ops,
                },
            );
        }
        Ok(coalesce_deltas(&deltas))
    }

    pub fn host_notify_file_closed(&self, rel_path: &str) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        let norm = normalize_rel_path(rel_path);
        if let Some(meta) = guard.file_meta.get_mut(&norm) {
            meta.open_on_host = false;
        }
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::FileClosed {
                file_path: norm.clone(),
            },
        );
        let _ = guard
            .events_tx
            .send(CollabSessionEvent::FileClosed { file_path: norm });
        guard.emit_snapshot();
        Ok(())
    }

    pub fn host_notify_file_saved(&self, rel_path: &str) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        let norm = normalize_rel_path(rel_path);
        if let Some(meta) = guard.file_meta.get_mut(&norm) {
            meta.dirty = false;
        }
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::FileSaved {
                file_path: norm.clone(),
                saved_by: "host".to_string(),
            },
        );
        let _ = guard.events_tx.send(CollabSessionEvent::FileSaved {
            file_path: norm,
            saved_by: "host".to_string(),
        });
        guard.emit_snapshot();
        Ok(())
    }

    pub fn host_notify_file_renamed(&self, old_rel: &str, new_rel: &str) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        let old_norm = normalize_rel_path(old_rel);
        let new_allowed = guard.path_guard.validate_read_path(new_rel).ok();
        let existing_doc = guard.docs.remove(&old_norm);
        let existing_meta = guard.file_meta.remove(&old_norm);

        if let Some((new_norm, _)) = new_allowed {
            if let Some(doc) = existing_doc {
                guard.docs.insert(new_norm.clone(), doc);
            }
            if let Some(mut meta) = existing_meta {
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
                old_path: old_norm,
                new_path: new_norm,
            });
        } else {
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::FileClosed {
                    file_path: old_norm.clone(),
                },
            );
            let _ = guard.events_tx.send(CollabSessionEvent::FileClosed {
                file_path: old_norm,
            });
        }
        guard.emit_snapshot();
        Ok(())
    }

    pub fn approve_guest(
        &self,
        request_id: &str,
        granted_role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        let mut guard = self.lock_shared()?;
        let participant = guard
            .host
            .approve_guest(request_id, granted_role, custom_permissions)?;
        let snapshot = guard.host.snapshot();
        let shared_files = guard.shared_files_vec();
        let documents = guard.all_doc_histories();
        let shared_terminals = guard.shared_terminals_vec();
        let shared_agents = guard.shared_agents_vec();

        if let Some(conn_id) = guard.request_to_conn.remove(request_id) {
            if let Some(slot) = guard.slots.get_mut(&conn_id) {
                slot.participant_id = Some(participant.id.clone());
                slot.pending_request_id = None;
                let _ = slot.tx.send(CollabWireV2::JoinApproved {
                    participant: participant.clone(),
                    snapshot: snapshot.clone(),
                    shared_files,
                    documents,
                    shared_terminals,
                    shared_agents,
                });
            }
            guard
                .participant_to_conn
                .insert(participant.id.clone(), conn_id);
        }
        guard.emit_snapshot();
        Ok(participant)
    }

    pub fn reject_guest(&self, request_id: &str, reason: &str) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        let _ = guard.host.reject_guest(request_id)?;
        if let Some(conn_id) = guard.request_to_conn.remove(request_id)
            && let Some(slot) = guard.slots.remove(&conn_id)
        {
            let _ = slot.tx.send(CollabWireV2::JoinRejected {
                reason: reason.to_string(),
            });
        }
        guard.emit_snapshot();
        Ok(())
    }

    pub fn set_participant_role(
        &self,
        participant_id: &str,
        role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        let mut guard = self.lock_shared()?;
        let updated = guard
            .host
            .set_participant_role(participant_id, role, custom_permissions)?;
        guard.emit_snapshot();
        Ok(updated)
    }

    pub fn set_terminal_write(
        &self,
        participant_id: &str,
        can_write: bool,
    ) -> DcResult<CollabParticipant> {
        let mut guard = self.lock_shared()?;
        let existing = guard.participant_by_id(participant_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Participant '{participant_id}' not found"),
            )
        })?;
        let mut perms = existing.permissions;
        perms.can_run_terminal = can_write;
        let updated =
            guard
                .host
                .set_participant_role(participant_id, existing.role, Some(perms))?;
        guard.emit_snapshot();
        Ok(updated)
    }

    pub fn kick_participant(&self, participant_id: &str) -> DcResult<CollabParticipant> {
        let mut guard = self.lock_shared()?;
        let removed = guard.host.kick_participant(participant_id)?;
        guard.disconnected_participants.remove(participant_id);
        if let Some(conn_id) = guard.participant_to_conn.remove(participant_id)
            && let Some(slot) = guard.slots.remove(&conn_id)
        {
            let _ = slot.tx.send(CollabWireV2::SessionEnded {
                reason: "Removed from Live Share session by host".to_string(),
            });
        }
        guard.emit_snapshot();
        Ok(removed)
    }

    pub fn host_update_presence(
        &self,
        file_path: String,
        line: u32,
        column: u32,
        selection_end_line: Option<u32>,
        selection_end_col: Option<u32>,
    ) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        if !file_path.trim().is_empty() && guard.path_guard.validate_read_path(&file_path).is_err()
        {
            return Ok(());
        }
        let norm = if file_path.trim().is_empty() {
            String::new()
        } else {
            normalize_rel_path(&file_path)
        };
        let presence = RemotePresence {
            participant_id: "host".to_string(),
            name: String::new(),
            color_token: String::new(),
            file_path: norm,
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
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::PresenceBroadcast {
                    presence: updated.clone(),
                },
            );
            let _ = guard
                .events_tx
                .send(CollabSessionEvent::Presence { presence: updated });
        }
        Ok(())
    }

    pub fn host_send_chat(
        &self,
        text: String,
        code_ref: Option<String>,
    ) -> DcResult<CollabChatMessage> {
        let mut guard = self.lock_shared()?;
        let msg = guard
            .host
            .post_chat_message("host", text, code_ref, now_epoch_ms())?;
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::ChatBroadcast {
                message: msg.clone(),
            },
        );
        let _ = guard.events_tx.send(CollabSessionEvent::Chat {
            message: msg.clone(),
        });
        Ok(msg)
    }

    pub fn host_spotlight(
        &self,
        file_path: &str,
        line: u32,
        column: u32,
    ) -> DcResult<SpotlightTarget> {
        let mut guard = self.lock_shared()?;
        let (norm, _) = guard.path_guard.validate_read_path(file_path)?;
        let target = guard.host.spotlight_all("host", &norm, line, column)?;
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::Spotlight {
                target: target.clone(),
            },
        );
        let _ = guard.events_tx.send(CollabSessionEvent::Spotlight {
            target: target.clone(),
        });
        Ok(target)
    }

    pub fn add_ignore_pattern(&self, pattern: String) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        guard.host.add_ignore_pattern(pattern.clone());
        let trimmed = pattern.trim();
        if !trimmed.is_empty()
            && !guard
                .path_guard
                .policy()
                .extra_ignore_patterns
                .iter()
                .any(|p| p == trimmed)
        {
            guard
                .path_guard
                .policy_mut()
                .extra_ignore_patterns
                .push(trimmed.to_string());
        }
        let revoked: Vec<String> = guard
            .docs
            .keys()
            .filter(|p| guard.path_guard.validate_read_path(p).is_err())
            .cloned()
            .collect();
        for path in revoked {
            guard.docs.remove(&path);
            guard.file_meta.remove(&path);
            guard.broadcast_to_admitted(
                None,
                CollabWireV2::FileClosed {
                    file_path: path.clone(),
                },
            );
            let _ = guard
                .events_tx
                .send(CollabSessionEvent::FileClosed { file_path: path });
        }
        guard.emit_snapshot();
        Ok(())
    }

    pub fn remove_ignore_pattern(&self, pattern: &str) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        guard.host.remove_ignore_pattern(pattern);
        guard
            .path_guard
            .policy_mut()
            .extra_ignore_patterns
            .retain(|p| p != pattern);
        Ok(())
    }

    pub fn share_terminal(&self, terminal_id: &str, title: &str, shared: bool) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        if shared {
            guard.shared_terminals.insert(
                terminal_id.to_string(),
                CollabSharedTerminalInfo {
                    terminal_id: terminal_id.to_string(),
                    title: title.to_string(),
                    shared: true,
                    read_only_by_default: true,
                },
            );
        } else {
            guard.shared_terminals.remove(terminal_id);
        }
        let terminals = guard.shared_terminals_vec();
        guard.broadcast_to_admitted(None, CollabWireV2::TerminalShared { terminals });
        guard.emit_snapshot();
        Ok(())
    }

    pub fn publish_terminal_output(&self, terminal_id: &str, raw_chunk: &str) {
        if raw_chunk.is_empty() {
            return;
        }
        let Ok(guard) = self.shared.lock() else {
            return;
        };
        if !guard
            .shared_terminals
            .get(terminal_id)
            .is_some_and(|t| t.shared)
        {
            return;
        }
        let sanitized = sanitize_collab_stream_output(raw_chunk);
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::TerminalOutput {
                terminal_id: terminal_id.to_string(),
                chunk: sanitized.clone(),
            },
        );
        let _ = guard.events_tx.send(CollabSessionEvent::TerminalOutput {
            terminal_id: terminal_id.to_string(),
            chunk: sanitized,
        });
    }

    pub fn upsert_shared_agent_session(
        &self,
        mut session: CollabSharedAgentSession,
        shared: bool,
    ) -> DcResult<()> {
        let mut guard = self.lock_shared()?;
        if shared {
            session.host_approval_only = true;
            session.diffs = sanitize_agent_diff_files(&guard.path_guard, session.diffs);
            session.transcript = sanitize_agent_transcript(&guard.path_guard, session.transcript);
            guard
                .shared_agents
                .insert(session.session_id.clone(), session);
        } else {
            guard.shared_agents.remove(&session.session_id);
        }
        let sessions = guard.shared_agents_vec();
        guard.broadcast_to_admitted(
            None,
            CollabWireV2::AgentSessionUpdate {
                sessions: sessions.clone(),
            },
        );
        let _ = guard
            .events_tx
            .send(CollabSessionEvent::AgentSessionsUpdated { sessions });
        guard.emit_snapshot();
        Ok(())
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.host.end_session();
            for slot in guard.slots.values() {
                let _ = slot.tx.send(CollabWireV2::SessionEnded {
                    reason: "Host ended the Live Share session".to_string(),
                });
            }
            guard.slots.clear();
            guard.participant_to_conn.clear();
            guard.request_to_conn.clear();
            guard.disconnected_participants.clear();
            let _ = guard.events_tx.send(CollabSessionEvent::Ended {
                reason: "Host ended the Live Share session".to_string(),
            });
        }
        self.driver_task.abort();
    }

    fn lock_shared(&self) -> DcResult<std::sync::MutexGuard<'_, HostSharedState>> {
        self.shared
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "CollabEncryptedHost state poisoned"))
    }
}

impl Drop for CollabEncryptedHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}
