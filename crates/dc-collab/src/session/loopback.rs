use super::host::{CollabSessionHost, mix_u64};
use super::policy::{CollabSecurityPolicy, normalize_collab_path};
use super::{CollabParticipant, ParticipantRole};
use crate::crdt::{CrdtOp, RgaDocument};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;

/// Deterministic in-memory loopback collaboration network for 2-4 client tests and Browser Dev Mode.
#[derive(Debug, Clone)]
pub struct LoopbackCollabNetwork {
    host: CollabSessionHost,
    file_path: String,
    clients: BTreeMap<String, RgaDocument>,
    in_flight: Vec<(String, CrdtOp)>,
    clock_ms: u64,
}

impl LoopbackCollabNetwork {
    /// Initializes a loopback collaboration network with a host and one shared file.
    pub fn new(
        host_name: &str,
        file_path: &str,
        initial_text: &str,
        policy: CollabSecurityPolicy,
    ) -> DcResult<Self> {
        let now_ms = 1_733_300_000_000;
        let mut host = CollabSessionHost::new_at(host_name, policy, now_ms);
        host.share_file(file_path, initial_text)?;

        let normalized = normalize_collab_path(file_path);
        let initial_ops = host.shared_file_history(&normalized)?;
        let mut host_doc = RgaDocument::new(1);
        host_doc.apply_remote_batch(&initial_ops);

        let mut clients = BTreeMap::new();
        clients.insert("host".to_string(), host_doc);

        Ok(Self {
            host,
            file_path: normalized,
            clients,
            in_flight: Vec::new(),
            clock_ms: now_ms,
        })
    }

    pub fn host(&self) -> &CollabSessionHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut CollabSessionHost {
        &mut self.host
    }

    /// Runs the full invite -> request -> host approval handshake and syncs the shared buffer.
    pub fn add_approved_guest(
        &mut self,
        name: &str,
        role: ParticipantRole,
    ) -> DcResult<CollabParticipant> {
        self.clock_ms += 100;
        let token = self.host.invite_token().to_string();
        let req =
            self.host
                .request_join(&token, name, format!("fp-{name}"), role, self.clock_ms)?;
        let participant = self.host.approve_guest(&req.request_id, role, None)?;

        let mut guest_doc = RgaDocument::new(participant.site_id);
        let history = self.host.shared_file_history(&self.file_path)?;
        guest_doc.apply_remote_batch(&history);
        self.clients.insert(participant.id.clone(), guest_doc);
        Ok(participant)
    }

    /// Performs a local insert on `participant_id`, validates RBAC on the host, and queues broadcast.
    pub fn client_insert(
        &mut self,
        participant_id: &str,
        pos: usize,
        text: &str,
    ) -> DcResult<Vec<CrdtOp>> {
        self.ensure_can_edit(participant_id)?;
        let Some(doc) = self.clients.get_mut(participant_id) else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Client '{participant_id}' not found in loopback network"),
            ));
        };
        let ops = doc.local_insert_str(pos, text);
        self.submit_ops(participant_id, &ops)?;
        Ok(ops)
    }

    /// Performs a local delete on `participant_id`, validates RBAC on the host, and queues broadcast.
    pub fn client_delete(
        &mut self,
        participant_id: &str,
        pos: usize,
        len: usize,
    ) -> DcResult<Vec<CrdtOp>> {
        self.ensure_can_edit(participant_id)?;
        let Some(doc) = self.clients.get_mut(participant_id) else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Client '{participant_id}' not found in loopback network"),
            ));
        };
        let ops = doc.local_delete_range(pos, len);
        self.submit_ops(participant_id, &ops)?;
        Ok(ops)
    }

    /// Performs a per-site local undo on `participant_id` and queues broadcast.
    pub fn client_undo(&mut self, participant_id: &str) -> DcResult<Vec<CrdtOp>> {
        self.ensure_can_edit(participant_id)?;
        let Some(doc) = self.clients.get_mut(participant_id) else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Client '{participant_id}' not found in loopback network"),
            ));
        };
        let ops = doc.local_undo();
        self.submit_ops(participant_id, &ops)?;
        Ok(ops)
    }

    /// Performs a per-site local redo on `participant_id` and queues broadcast.
    pub fn client_redo(&mut self, participant_id: &str) -> DcResult<Vec<CrdtOp>> {
        self.ensure_can_edit(participant_id)?;
        let Some(doc) = self.clients.get_mut(participant_id) else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Client '{participant_id}' not found in loopback network"),
            ));
        };
        let ops = doc.local_redo();
        self.submit_ops(participant_id, &ops)?;
        Ok(ops)
    }

    /// Delivers all queued operations to every peer in FIFO order.
    pub fn flush_all(&mut self) {
        let batch = std::mem::take(&mut self.in_flight);
        for (sender_id, op) in batch {
            for (peer_id, doc) in &mut self.clients {
                if peer_id != &sender_id {
                    doc.apply_remote(op.clone());
                }
            }
        }
    }

    /// Delivers all queued operations to each peer in a deterministic pseudo-random order.
    pub fn flush_shuffled(&mut self, seed: u64) {
        let batch = std::mem::take(&mut self.in_flight);
        for (idx, (peer_id, doc)) in self.clients.iter_mut().enumerate() {
            let mut peer_ops: Vec<CrdtOp> = batch
                .iter()
                .filter(|(sender, _)| sender != peer_id)
                .map(|(_, op)| op.clone())
                .collect();
            let mut state = mix_u64(seed ^ ((idx as u64 + 1).wrapping_mul(0x9E37_79B9)));
            for i in (1..peer_ops.len()).rev() {
                state = mix_u64(state.wrapping_add(1));
                let j = (state as usize) % (i + 1);
                peer_ops.swap(i, j);
            }
            doc.apply_remote_batch(&peer_ops);
        }
    }

    pub fn client_text(&self, participant_id: &str) -> DcResult<String> {
        self.clients
            .get(participant_id)
            .map(RgaDocument::text)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Client '{participant_id}' not found in loopback network"),
                )
            })
    }

    /// Verifies that the authoritative host document and every connected client have identical text.
    pub fn assert_converged(&self) -> DcResult<String> {
        let host_text = self.host.read_shared_file("host", &self.file_path)?;
        for (peer_id, doc) in &self.clients {
            let peer_text = doc.text();
            if peer_text != host_text {
                return Err(DcError::new(
                    DcErrorCode::Internal,
                    format!(
                        "Replica '{peer_id}' diverged from host ('{peer_text}' != '{host_text}')"
                    ),
                ));
            }
        }
        Ok(host_text)
    }

    fn ensure_can_edit(&self, participant_id: &str) -> DcResult<()> {
        let participant = self.host.require_admitted(participant_id)?;
        if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Participant '{participant_id}' is read-only"),
            ));
        }
        Ok(())
    }

    fn submit_ops(&mut self, participant_id: &str, ops: &[CrdtOp]) -> DcResult<()> {
        for op in ops {
            self.host
                .apply_guest_op(participant_id, &self.file_path, op.clone())?;
            self.in_flight
                .push((participant_id.to_string(), op.clone()));
        }
        Ok(())
    }
}
