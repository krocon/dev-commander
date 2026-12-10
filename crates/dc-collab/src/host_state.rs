//! Shared host state and configuration types for [`crate::host_engine::CollabEncryptedHost`].

use crate::crdt::{CrdtOp, RgaDocument};
use crate::crypto::CollabCipher;
use crate::host_dispatch_io::CollabHostCallbacks;
use crate::protocol::{
    CollabConnectionMode, CollabSessionEvent, CollabSharedAgentSession, CollabSharedFileInfo,
    CollabSharedTerminalInfo, CollabWireV2,
};
use crate::security_guard::CollabPathGuard;
use crate::session::{CollabParticipant, CollabSessionHost};
use crate::tls::CollabTlsClientConfig;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

/// Maximum incoming/outgoing WebSocket frame size (512 KiB).
pub(crate) const MAX_COLLAB_FRAME_BYTES: usize = 512 * 1024;

/// Configuration for starting [`crate::host_engine::CollabEncryptedHost`].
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

pub(crate) type OutboundWireTx = mpsc::Sender<CollabWireV2>;

#[inline]
pub(crate) fn enqueue_wire(tx: &OutboundWireTx, msg: CollabWireV2) {
    let _ = tx.try_send(msg);
}

pub(crate) fn generate_resume_token() -> DcResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("OS CSPRNG failed while generating Live Share resume token: {err}"),
        )
    })?;
    let mut hex = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(format!("dc-resume-{hex}"))
}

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
    pub(crate) terminal_write_grants: HashMap<String, HashSet<String>>,
    pub(crate) shared_agents: BTreeMap<String, CollabSharedAgentSession>,
    pub(crate) slots: HashMap<String, PeerSlot>,
    pub(crate) participant_to_conn: HashMap<String, String>,
    pub(crate) request_to_conn: HashMap<String, String>,
    pub(crate) disconnected_participants: HashMap<String, CollabParticipant>,
    pub(crate) resume_tokens: HashMap<String, String>,
    pub(crate) peer_tasks: HashMap<u64, JoinHandle<()>>,
    pub(crate) events_tx: broadcast::Sender<CollabSessionEvent>,
    pub(crate) callbacks: Arc<dyn CollabHostCallbacks>,
    pub(crate) next_conn_seq: u64,
}

impl HostSharedState {
    pub(crate) fn shared_files_vec(&self) -> Vec<CollabSharedFileInfo> {
        self.file_meta.values().cloned().collect()
    }

    pub(crate) fn shared_terminals_vec(&self) -> Vec<CollabSharedTerminalInfo> {
        self.shared_terminals
            .values()
            .cloned()
            .map(|mut info| {
                let mut writers: Vec<String> = self
                    .terminal_write_grants
                    .get(&info.terminal_id)
                    .map(|set| set.iter().cloned().collect())
                    .unwrap_or_default();
                writers.sort();
                info.writable_participant_ids = writers;
                info
            })
            .collect()
    }

    pub(crate) fn has_terminal_write_access(
        &self,
        participant_id: &str,
        terminal_id: &str,
    ) -> bool {
        self.terminal_write_grants
            .get(terminal_id)
            .is_some_and(|set| set.contains(participant_id))
    }

    pub(crate) fn sync_participant_terminal_flag(&mut self, participant_id: &str) {
        let has_any = self
            .shared_terminals
            .iter()
            .filter(|(_, t)| t.shared)
            .any(|(tid, _)| self.has_terminal_write_access(participant_id, tid));
        if let Some(existing) = self.participant_by_id(participant_id) {
            let mut perms = existing.permissions;
            if perms.can_run_terminal != has_any {
                perms.can_run_terminal = has_any;
                let _ = self
                    .host
                    .set_participant_role(participant_id, existing.role, Some(perms));
            }
        }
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
                enqueue_wire(
                    &slot.tx,
                    CollabWireV2::SnapshotUpdate {
                        snapshot: snapshot.clone(),
                        shared_files: shared_files.clone(),
                        shared_terminals: shared_terminals.clone(),
                    },
                );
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
                enqueue_wire(&slot.tx, msg.clone());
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
