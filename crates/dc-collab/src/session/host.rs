use super::policy::{CollabSecurityPolicy, normalize_collab_path};
use super::{
    COLLAB_COLOR_TOKENS, CollabChatMessage, CollabParticipant, CollabSessionSnapshot,
    DEFAULT_INVITE_TTL_MS, ParticipantPermissions, ParticipantRole, PendingJoinRequest,
    RemotePresence, SpotlightTarget,
};
use crate::crdt::{CrdtOp, RgaDocument, SiteId};
use crate::crypto::constant_time_eq;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(super) fn mix_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 33;
    x
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Authoritative host controller for a Dev Commander Live Share session.
///
/// Enforces short-lived invite tokens, explicit host approval for guests,
/// server-side `ReadOnly` write rejection, and mandatory secret file exclusion.
#[derive(Debug, Clone)]
pub struct CollabSessionHost {
    session_id: String,
    invite_token: String,
    invite_expires_at_ms: u64,
    active: bool,
    security_policy: CollabSecurityPolicy,
    participants: Vec<CollabParticipant>,
    pending_requests: Vec<PendingJoinRequest>,
    presences: BTreeMap<String, RemotePresence>,
    documents: BTreeMap<String, RgaDocument>,
    chat: Vec<CollabChatMessage>,
    spotlight: Option<SpotlightTarget>,
    next_site_id: SiteId,
    next_request_seq: u64,
    next_chat_seq: u64,
    spotlight_seq: u64,
}

impl CollabSessionHost {
    /// Starts a new collaboration session with a short-lived invite token.
    pub fn new(host_name: impl Into<String>, security_policy: CollabSecurityPolicy) -> Self {
        Self::new_at(host_name, security_policy, current_epoch_ms())
    }

    /// Constructor accepting an explicit timestamp for TTL tests while generating
    /// cryptographically random session/invite identifiers via OS CSPRNG (`getrandom`).
    pub fn new_at(
        host_name: impl Into<String>,
        security_policy: CollabSecurityPolicy,
        now_ms: u64,
    ) -> Self {
        let host_name = host_name.into();
        let mut entropy = [0u8; 24];
        if getrandom::fill(&mut entropy).is_err() {
            // Fallback mixing only if OS CSPRNG is unavailable in exotic sandboxes.
            let seed_a = mix_u64(now_ms ^ 0xDC04_4001);
            let seed_b = mix_u64(seed_a ^ (host_name.len() as u64).wrapping_mul(0x9E37_79B9));
            let seed_c = mix_u64(seed_b ^ 0xA5A5_5A5A_1234_5678);
            entropy[0..8].copy_from_slice(&seed_a.to_le_bytes());
            entropy[8..16].copy_from_slice(&seed_b.to_le_bytes());
            entropy[16..24].copy_from_slice(&seed_c.to_le_bytes());
        }
        let session_hex = encode_hex(&entropy[0..4]);
        let token_part_a = encode_hex(&entropy[4..12]);
        let token_part_b = encode_hex(&entropy[12..20]);
        let fp_hex = encode_hex(&entropy[20..24]);

        let session_id = format!("collab-{session_hex}");
        let invite_token = format!("dc-live-{token_part_a}-{token_part_b}");

        let host_participant = CollabParticipant {
            id: "host".to_string(),
            site_id: 1,
            name: host_name.clone(),
            role: ParticipantRole::Host,
            permissions: ParticipantPermissions::for_role(ParticipantRole::Host),
            color_token: COLLAB_COLOR_TOKENS[0].to_string(),
            fingerprint: format!("fp-host-{fp_hex}"),
            following_id: None,
        };

        let host_presence = RemotePresence {
            participant_id: "host".to_string(),
            name: host_name,
            color_token: COLLAB_COLOR_TOKENS[0].to_string(),
            file_path: String::new(),
            line: 1,
            column: 1,
            selection_end_line: None,
            selection_end_col: None,
            following_id: None,
        };

        let mut presences = BTreeMap::new();
        presences.insert("host".to_string(), host_presence);

        Self {
            session_id,
            invite_token,
            invite_expires_at_ms: now_ms.saturating_add(DEFAULT_INVITE_TTL_MS),
            active: true,
            security_policy,
            participants: vec![host_participant],
            pending_requests: Vec::new(),
            presences,
            documents: BTreeMap::new(),
            chat: Vec::new(),
            spotlight: None,
            next_site_id: 2,
            next_request_seq: 1,
            next_chat_seq: 1,
            spotlight_seq: 0,
        }
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn invite_token(&self) -> &str {
        &self.invite_token
    }

    pub fn invite_expires_at_ms(&self) -> u64 {
        self.invite_expires_at_ms
    }

    /// Overrides the invite token expiration timestamp (used in reconnect/TTL tests).
    pub fn set_invite_expires_at_ms(&mut self, expires_at_ms: u64) {
        self.invite_expires_at_ms = expires_at_ms;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn security_policy(&self) -> &CollabSecurityPolicy {
        &self.security_policy
    }

    /// Queues a guest join request after validating the invite token and TTL.
    ///
    /// Guests are NOT admitted until the host calls `approve_guest`.
    pub fn request_join(
        &mut self,
        invite_token: &str,
        guest_name: impl Into<String>,
        fingerprint: impl Into<String>,
        requested_role: ParticipantRole,
        now_ms: u64,
    ) -> DcResult<PendingJoinRequest> {
        if !self.active {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Collaboration session is not active",
            ));
        }
        if !constant_time_eq(invite_token.as_bytes(), self.invite_token.as_bytes()) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Invalid collaboration invite token",
            ));
        }
        if now_ms > self.invite_expires_at_ms {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Collaboration invite token has expired",
            ));
        }
        if requested_role == ParticipantRole::Host {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Guests cannot request the Host role",
            ));
        }

        let guest_name = guest_name.into();
        if guest_name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Guest name cannot be empty",
            ));
        }

        let request = PendingJoinRequest {
            request_id: format!("req-{}", self.next_request_seq),
            guest_name: guest_name.trim().to_string(),
            fingerprint: fingerprint.into(),
            requested_role,
            requested_at_ms: now_ms,
        };
        self.next_request_seq += 1;
        self.pending_requests.push(request.clone());
        Ok(request)
    }

    /// Explicitly approves a pending guest join request and admits them with the granted role.
    pub fn approve_guest(
        &mut self,
        request_id: &str,
        granted_role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        if !self.active {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Collaboration session is not active",
            ));
        }
        if granted_role == ParticipantRole::Host {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Cannot grant Host role to a guest participant",
            ));
        }

        let Some(pos) = self
            .pending_requests
            .iter()
            .position(|r| r.request_id == request_id)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Pending join request '{request_id}' not found"),
            ));
        };

        let request = self.pending_requests.remove(pos);
        let site_id = self.next_site_id;
        self.next_site_id += 1;

        let mut permissions =
            custom_permissions.unwrap_or_else(|| ParticipantPermissions::for_role(granted_role));
        if granted_role == ParticipantRole::ReadOnly {
            permissions.can_edit = false;
        }

        let color_idx = ((site_id as usize).saturating_sub(1)) % COLLAB_COLOR_TOKENS.len();
        let participant_id = format!("guest-{site_id}");
        let color_token = COLLAB_COLOR_TOKENS[color_idx].to_string();

        let participant = CollabParticipant {
            id: participant_id.clone(),
            site_id,
            name: request.guest_name.clone(),
            role: granted_role,
            permissions,
            color_token: color_token.clone(),
            fingerprint: request.fingerprint,
            following_id: None,
        };

        self.presences.insert(
            participant_id.clone(),
            RemotePresence {
                participant_id,
                name: request.guest_name,
                color_token,
                file_path: String::new(),
                line: 1,
                column: 1,
                selection_end_line: None,
                selection_end_col: None,
                following_id: None,
            },
        );
        self.participants.push(participant.clone());
        Ok(participant)
    }

    /// Re-admits a previously approved guest with their exact original `id`, `site_id`,
    /// `role`, and `permissions` independently of the 15-minute `invite_token` TTL.
    pub fn resume_admitted_guest(
        &mut self,
        participant: CollabParticipant,
    ) -> DcResult<CollabParticipant> {
        if !self.active {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Collaboration session is not active",
            ));
        }
        if participant.role == ParticipantRole::Host || participant.id == "host" {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Cannot resume as Host",
            ));
        }
        let mut resumed = participant;
        if resumed.role == ParticipantRole::ReadOnly {
            resumed.permissions.can_edit = false;
        }
        self.next_site_id = self.next_site_id.max(resumed.site_id.saturating_add(1));
        self.participants.retain(|p| p.id != resumed.id);
        self.presences.insert(
            resumed.id.clone(),
            RemotePresence {
                participant_id: resumed.id.clone(),
                name: resumed.name.clone(),
                color_token: resumed.color_token.clone(),
                file_path: String::new(),
                line: 1,
                column: 1,
                selection_end_line: None,
                selection_end_col: None,
                following_id: resumed.following_id.clone(),
            },
        );
        self.participants.push(resumed.clone());
        Ok(resumed)
    }

    /// Rejects and removes a pending guest join request without admitting the guest.
    pub fn reject_guest(&mut self, request_id: &str) -> DcResult<PendingJoinRequest> {
        let Some(pos) = self
            .pending_requests
            .iter()
            .position(|r| r.request_id == request_id)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Pending join request '{request_id}' not found"),
            ));
        };
        Ok(self.pending_requests.remove(pos))
    }

    /// Changes an admitted guest's role and fine-grained capabilities live.
    pub fn set_participant_role(
        &mut self,
        participant_id: &str,
        role: ParticipantRole,
        custom_permissions: Option<ParticipantPermissions>,
    ) -> DcResult<CollabParticipant> {
        if participant_id == "host" || role == ParticipantRole::Host {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Cannot assign or modify the Host role",
            ));
        }
        let participant = self
            .participants
            .iter_mut()
            .find(|p| p.id == participant_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Participant '{participant_id}' not found"),
                )
            })?;
        let mut perms =
            custom_permissions.unwrap_or_else(|| ParticipantPermissions::for_role(role));
        if role == ParticipantRole::ReadOnly {
            perms.can_edit = false;
        }
        participant.role = role;
        participant.permissions = perms;
        Ok(participant.clone())
    }

    /// Adds a `.dccollabignore` pattern to the live session policy.
    pub fn add_ignore_pattern(&mut self, pattern: String) {
        let trimmed = pattern.trim();
        if !trimmed.is_empty()
            && !self
                .security_policy
                .extra_ignore_patterns
                .iter()
                .any(|p| p == trimmed)
        {
            self.security_policy
                .extra_ignore_patterns
                .push(trimmed.to_string());
        }
    }

    /// Removes a custom `.dccollabignore` pattern (built-in secret blocks remain active).
    pub fn remove_ignore_pattern(&mut self, pattern: &str) {
        self.security_policy
            .extra_ignore_patterns
            .retain(|p| p != pattern);
    }

    /// Performs a local host insert on a shared document and returns the CRDT ops to broadcast.
    pub fn host_local_insert(
        &mut self,
        rel_path: &str,
        pos: usize,
        text: &str,
    ) -> DcResult<Vec<CrdtOp>> {
        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by collaboration security policy",
                rel_path,
            ));
        }
        let normalized = normalize_collab_path(rel_path);
        let doc = self
            .documents
            .entry(normalized)
            .or_insert_with(|| RgaDocument::new(1));
        Ok(doc.local_insert_str(pos, text))
    }

    /// Performs a local host delete on a shared document and returns the CRDT ops to broadcast.
    pub fn host_local_delete(
        &mut self,
        rel_path: &str,
        pos: usize,
        len: usize,
    ) -> DcResult<Vec<CrdtOp>> {
        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by collaboration security policy",
                rel_path,
            ));
        }
        let normalized = normalize_collab_path(rel_path);
        let Some(doc) = self.documents.get_mut(&normalized) else {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Shared file is not registered in this session",
                rel_path,
            ));
        };
        Ok(doc.local_delete_range(pos, len))
    }

    /// Returns snapshots of all allowed shared documents to bootstrap newly approved guests.
    pub fn all_shared_file_histories(&self) -> BTreeMap<String, Vec<CrdtOp>> {
        self.documents
            .iter()
            .filter(|(path, _)| self.security_policy.is_file_allowed(path))
            .map(|(path, doc)| (path.clone(), doc.history_ops().to_vec()))
            .collect()
    }

    /// Immediately removes an admitted guest from the session and clears any follow pointers to them.
    pub fn kick_participant(&mut self, participant_id: &str) -> DcResult<CollabParticipant> {
        if participant_id == "host" {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Cannot kick the session host; call end_session instead",
            ));
        }

        let Some(pos) = self
            .participants
            .iter()
            .position(|p| p.id == participant_id)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Participant '{participant_id}' not found"),
            ));
        };

        let removed = self.participants.remove(pos);
        self.presences.remove(participant_id);

        for p in &mut self.participants {
            if p.following_id.as_deref() == Some(participant_id) {
                p.following_id = None;
            }
        }
        for presence in self.presences.values_mut() {
            if presence.following_id.as_deref() == Some(participant_id) {
                presence.following_id = None;
            }
        }

        Ok(removed)
    }

    /// Ends the collaboration session, disconnecting all guests and clearing pending requests.
    pub fn end_session(&mut self) {
        self.active = false;
        self.pending_requests.clear();
        self.participants.retain(|p| p.id == "host");
        self.presences.retain(|id, _| id == "host");
    }

    /// Registers a workspace file for collaborative editing after verifying `CollabSecurityPolicy`.
    pub fn share_file(&mut self, rel_path: &str, initial_content: &str) -> DcResult<()> {
        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by collaboration security policy and cannot be shared",
                rel_path,
            ));
        }

        let normalized = normalize_collab_path(rel_path);
        let mut doc = RgaDocument::new(1);
        let _ = doc.local_insert_str(0, initial_content);
        self.documents.insert(normalized, doc);
        Ok(())
    }

    /// Reads the current shared document text for an admitted participant, enforcing secret exclusion.
    pub fn read_shared_file(&self, participant_id: &str, rel_path: &str) -> DcResult<String> {
        self.require_admitted(participant_id)?;
        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by collaboration security policy",
                rel_path,
            ));
        }
        let normalized = normalize_collab_path(rel_path);
        let Some(doc) = self.documents.get(&normalized) else {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Shared file is not registered in this session",
                rel_path,
            ));
        };
        Ok(doc.text())
    }

    /// Returns the CRDT operation history of a shared file so newly admitted guests can catch up.
    pub fn shared_file_history(&self, rel_path: &str) -> DcResult<Vec<CrdtOp>> {
        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by collaboration security policy",
                rel_path,
            ));
        }
        let normalized = normalize_collab_path(rel_path);
        self.documents
            .get(&normalized)
            .map(|doc| doc.history_ops().to_vec())
            .ok_or_else(|| {
                DcError::with_path(
                    DcErrorCode::NotFound,
                    "Shared file is not registered in this session",
                    rel_path,
                )
            })
    }

    /// Applies an incoming CRDT operation from a participant after server-side RBAC
    /// and secret-exclusion validation.
    ///
    /// Returns `DcErrorCode::PermissionDenied` if the participant is `ReadOnly`, lacks
    /// `can_edit`, is not admitted, or targets a blocked secret file.
    pub fn apply_guest_op(
        &mut self,
        participant_id: &str,
        rel_path: &str,
        op: CrdtOp,
    ) -> DcResult<()> {
        if !self.active {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Collaboration session is not active",
            ));
        }

        let participant = self.require_admitted(participant_id)?;
        if participant.role == ParticipantRole::ReadOnly || !participant.permissions.can_edit {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Participant '{}' does not have edit permission (role: {:?})",
                    participant.name, participant.role
                ),
            ));
        }
        if op.author_site() != participant.site_id {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "CRDT operation site_id {} does not match authenticated participant site_id {}",
                    op.author_site(),
                    participant.site_id
                ),
            ));
        }

        if !self.security_policy.is_file_allowed(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Edits to security-excluded files are rejected by the host",
                rel_path,
            ));
        }

        let normalized = normalize_collab_path(rel_path);
        let Some(doc) = self.documents.get_mut(&normalized) else {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Shared file is not registered in this session",
                rel_path,
            ));
        };

        doc.apply_remote(op);
        Ok(())
    }

    /// Updates remote cursor/selection presence for an admitted participant.
    pub fn update_presence(&mut self, mut presence: RemotePresence) -> DcResult<()> {
        let participant = self.require_admitted(&presence.participant_id)?.clone();
        if !presence.file_path.is_empty()
            && !self.security_policy.is_file_allowed(&presence.file_path)
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Presence cannot advertise a security-excluded file path",
                &presence.file_path,
            ));
        }
        presence.name = participant.name;
        presence.color_token = participant.color_token;
        presence.following_id = participant.following_id;
        self.presences
            .insert(presence.participant_id.clone(), presence);
        Ok(())
    }

    /// Sets or clears which participant `follower_id` is actively following.
    pub fn set_follow_target(
        &mut self,
        follower_id: &str,
        target_id: Option<&str>,
    ) -> DcResult<()> {
        self.require_admitted(follower_id)?;
        if let Some(target) = target_id {
            if target == follower_id {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "A participant cannot follow themselves",
                ));
            }
            self.require_admitted(target)?;
        }

        let target_owned = target_id.map(String::from);
        if let Some(participant) = self.participants.iter_mut().find(|p| p.id == follower_id) {
            participant.following_id.clone_from(&target_owned);
        }
        if let Some(presence) = self.presences.get_mut(follower_id) {
            presence.following_id = target_owned;
        }
        Ok(())
    }

    /// Sends a spotlight navigation invitation to focus all participants on a file and location.
    pub fn spotlight_all(
        &mut self,
        initiator_id: &str,
        file_path: &str,
        line: u32,
        column: u32,
    ) -> DcResult<SpotlightTarget> {
        self.require_admitted(initiator_id)?;
        if !self.security_policy.is_file_allowed(file_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Cannot spotlight a security-excluded file",
                file_path,
            ));
        }

        self.spotlight_seq += 1;
        let target = SpotlightTarget {
            initiator_id: initiator_id.to_string(),
            file_path: normalize_collab_path(file_path),
            line,
            column,
            sequence: self.spotlight_seq,
        };
        self.spotlight = Some(target.clone());
        Ok(target)
    }

    /// Appends a chat message (with optional clickable `file:line` reference) to the session log.
    pub fn post_chat_message(
        &mut self,
        sender_id: &str,
        text: impl Into<String>,
        code_ref: Option<String>,
        now_ms: u64,
    ) -> DcResult<CollabChatMessage> {
        let sender = self.require_admitted(sender_id)?.clone();
        let text = text.into();
        if text.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Chat message text cannot be empty",
            ));
        }

        let msg = CollabChatMessage {
            id: format!("msg-{}", self.next_chat_seq),
            sender_id: sender.id,
            sender_name: sender.name,
            text: text.trim().to_string(),
            code_ref,
            timestamp_ms: now_ms,
        };
        self.next_chat_seq += 1;
        self.chat.push(msg.clone());
        Ok(msg)
    }

    /// Produces a serializable session snapshot suitable for UI rendering over IPC.
    pub fn snapshot(&self) -> CollabSessionSnapshot {
        CollabSessionSnapshot {
            session_id: self.session_id.clone(),
            invite_token: self.invite_token.clone(),
            invite_expires_at_ms: self.invite_expires_at_ms,
            host_id: "host".to_string(),
            active: self.active,
            participants: self.participants.clone(),
            pending_requests: self.pending_requests.clone(),
            presences: self.presences.values().cloned().collect(),
            chat: self.chat.clone(),
            spotlight: self.spotlight.clone(),
            shared_files: self.documents.keys().cloned().collect(),
        }
    }

    pub(super) fn require_admitted(&self, participant_id: &str) -> DcResult<&CollabParticipant> {
        self.participants
            .iter()
            .find(|p| p.id == participant_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Participant '{participant_id}' is not admitted to this session"),
                )
            })
    }
}
