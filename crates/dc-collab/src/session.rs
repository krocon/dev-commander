//! Collaboration session host, RBAC enforcement, secret/file exclusion policy,
//! remote presence & Follow/Spotlight state, and deterministic in-memory loopback network.

use crate::crdt::{CrdtOp, RgaDocument, SiteId};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Accessible collaboration presence color tokens defined across all 24 IDE themes.
pub const COLLAB_COLOR_TOKENS: [&str; 8] = [
    "--dc-collab-1",
    "--dc-collab-2",
    "--dc-collab-3",
    "--dc-collab-4",
    "--dc-collab-5",
    "--dc-collab-6",
    "--dc-collab-7",
    "--dc-collab-8",
];

/// Default invite token lifetime (15 minutes).
pub const DEFAULT_INVITE_TTL_MS: u64 = 15 * 60 * 1000;

/// Coarse role assigned to each collaboration participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ParticipantRole {
    Host,
    ReadWrite,
    ReadOnly,
}

/// Fine-grained capabilities controlled by the session host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantPermissions {
    pub can_edit: bool,
    pub can_run_terminal: bool,
    pub can_control_debugger: bool,
}

impl ParticipantPermissions {
    /// Returns the default capability flags for a participant role.
    pub fn for_role(role: ParticipantRole) -> Self {
        match role {
            ParticipantRole::Host => Self {
                can_edit: true,
                can_run_terminal: true,
                can_control_debugger: true,
            },
            ParticipantRole::ReadWrite => Self {
                can_edit: true,
                can_run_terminal: false,
                can_control_debugger: false,
            },
            ParticipantRole::ReadOnly => Self {
                can_edit: false,
                can_run_terminal: false,
                can_control_debugger: false,
            },
        }
    }
}

/// Active remote cursor, selection, and follow state for a participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemotePresence {
    pub participant_id: String,
    pub name: String,
    pub color_token: String,
    pub file_path: String,
    pub line: u32,
    pub column: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub selection_end_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub selection_end_col: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub following_id: Option<String>,
}

/// Session chat message with optional clickable `file:line` code reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabChatMessage {
    pub id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub code_ref: Option<String>,
    pub timestamp_ms: u64,
}

/// Admitted session participant record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabParticipant {
    pub id: String,
    pub site_id: SiteId,
    pub name: String,
    pub role: ParticipantRole,
    pub permissions: ParticipantPermissions,
    pub color_token: String,
    pub fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub following_id: Option<String>,
}

/// Pending guest join request awaiting explicit host approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PendingJoinRequest {
    pub request_id: String,
    pub guest_name: String,
    pub fingerprint: String,
    pub requested_role: ParticipantRole,
    pub requested_at_ms: u64,
}

/// Spotlight navigation invitation emitted by `spotlight_all`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SpotlightTarget {
    pub initiator_id: String,
    pub file_path: String,
    pub line: u32,
    pub column: u32,
    pub sequence: u64,
}

/// Read-only snapshot of the current collaboration session state for UI rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSessionSnapshot {
    pub session_id: String,
    pub invite_token: String,
    pub invite_expires_at_ms: u64,
    pub host_id: String,
    pub active: bool,
    pub participants: Vec<CollabParticipant>,
    pub pending_requests: Vec<PendingJoinRequest>,
    pub presences: Vec<RemotePresence>,
    pub chat: Vec<CollabChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub spotlight: Option<SpotlightTarget>,
    pub shared_files: Vec<String>,
}

/// Server-side security policy controlling which workspace files may be shared with guests.
///
/// Built-in hard blocks (`.env`, `.env.*`, `*.pem`, `*.key`, `.git/config`, and path
/// traversal segments) cannot be disabled by custom patterns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabSecurityPolicy {
    #[serde(default)]
    pub extra_ignore_patterns: Vec<String>,
}

impl CollabSecurityPolicy {
    pub fn new(extra_ignore_patterns: Vec<String>) -> Self {
        Self {
            extra_ignore_patterns,
        }
    }

    /// Parses a `.dccollabignore` file (one glob pattern per line, `#` comments ignored).
    pub fn from_dccollabignore(content: &str) -> Self {
        let patterns = content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(String::from)
            .collect();
        Self {
            extra_ignore_patterns: patterns,
        }
    }

    /// Checks whether `rel_path` is permitted for sharing with collaboration guests.
    pub fn is_file_allowed(&self, rel_path: &str) -> bool {
        is_file_allowed_for_collab(rel_path, &self.extra_ignore_patterns)
    }
}

/// Determines whether a workspace-relative file path may be shared with collaboration guests.
///
/// Hard-blocks `.env`, `.env.*`, `*.pem`, `*.key`, `.git/config`, path traversal (`..`),
/// and any custom `.dccollabignore` glob pattern.
pub fn is_file_allowed_for_collab(rel_path: &str, extra_ignore_patterns: &[String]) -> bool {
    let normalized = normalize_collab_path(rel_path);
    if normalized.is_empty() {
        return false;
    }

    // Reject path traversal or null bytes.
    if normalized.contains('\0') || normalized.split('/').any(|seg| seg == "..") {
        return false;
    }

    let lower_path = normalized.to_ascii_lowercase();
    let file_name = lower_path.rsplit('/').next().unwrap_or(&lower_path);

    // Non-overridable built-in secret exclusions.
    if file_name == ".env" || file_name.starts_with(".env.") {
        return false;
    }
    if file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
        || file_name.ends_with(".jks")
        || file_name.ends_with(".keystore")
    {
        return false;
    }
    if file_name == "id_rsa"
        || file_name.starts_with("id_rsa.")
        || file_name == "id_ed25519"
        || file_name.starts_with("id_ed25519.")
        || file_name == "id_ecdsa"
        || file_name.starts_with("id_ecdsa.")
        || file_name == "id_dsa"
        || file_name == ".npmrc"
        || file_name == ".netrc"
        || file_name == ".pypirc"
        || file_name == ".dockercfg"
        || file_name == "http-client.private.env.json"
    {
        return false;
    }
    if lower_path == ".git"
        || lower_path.starts_with(".git/")
        || lower_path.contains("/.git/")
        || lower_path.ends_with("/.git")
    {
        return false;
    }

    // Evaluate custom `.dccollabignore` glob patterns.
    for raw_pattern in extra_ignore_patterns {
        let pattern = raw_pattern.trim();
        if pattern.is_empty() || pattern.starts_with('#') {
            continue;
        }
        if collab_glob_matches(pattern, &normalized) {
            return false;
        }
    }

    true
}

fn normalize_collab_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let mut s = replaced.as_str();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    s.trim_start_matches('/').to_string()
}

fn collab_glob_matches(pattern: &str, normalized_path: &str) -> bool {
    let pat = normalize_collab_path(pattern).to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    let path_lower = normalized_path.to_ascii_lowercase();

    // Directory prefix pattern like `secrets/` or `infra/certs/`.
    if let Some(dir_prefix) = pat.strip_suffix('/') {
        return path_lower == dir_prefix
            || path_lower.starts_with(&format!("{dir_prefix}/"))
            || path_lower.contains(&format!("/{dir_prefix}/"));
    }

    // Basename/segment pattern when no `/` is present.
    if !pat.contains('/') {
        let file_name = path_lower.rsplit('/').next().unwrap_or(&path_lower);
        if glob_match_chars(&pat, file_name, false) {
            return true;
        }
        return path_lower
            .split('/')
            .any(|seg| glob_match_chars(&pat, seg, false));
    }

    glob_match_chars(&pat, &path_lower, true)
}

fn glob_match_chars(pattern: &str, text: &str, slash_aware: bool) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_dp(&p, &t, slash_aware)
}

fn glob_match_dp(p: &[char], t: &[char], slash_aware: bool) -> bool {
    let n = p.len();
    let m = t.len();
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;

    for i in 1..=n {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        } else if i >= 2 && p[i - 2] == '*' && p[i - 1] == '/' {
            // `**/` can match zero leading directories.
            if i >= 3 && p[i - 3] == '*' {
                dp[i][0] = dp[i - 3][0];
            }
        }
    }

    for i in 1..=n {
        let is_double_star = p[i - 1] == '*' && i < n && p[i] == '*';
        let prev_is_double_star = p[i - 1] == '*' && i >= 2 && p[i - 2] == '*';

        for j in 1..=m {
            if p[i - 1] == '*' {
                if !slash_aware || is_double_star || prev_is_double_star {
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                } else if t[j - 1] == '/' {
                    dp[i][j] = dp[i - 1][j];
                } else {
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                }
            } else if p[i - 1] == '?' {
                if !slash_aware || t[j - 1] != '/' {
                    dp[i][j] = dp[i - 1][j - 1];
                }
            } else if p[i - 1] == t[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }

            // Allow `**/` to match zero directory segments before `t[..j]`.
            if i >= 3 && p[i - 3] == '*' && p[i - 2] == '*' && p[i - 1] == '/' && dp[i - 3][j] {
                dp[i][j] = true;
            }
        }
    }

    dp[n][m]
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn mix_u64(mut x: u64) -> u64 {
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

/// Constant-time byte slice equality to prevent timing side-channels on invite tokens.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let len_diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    let mut diff: u8 = if len_diff == 0 { 0 } else { 1 };
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= ba ^ bb;
    }
    diff == 0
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

    fn require_admitted(&self, participant_id: &str) -> DcResult<&CollabParticipant> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crdt::OpId;

    #[test]
    fn security_policy_hard_blocks_secrets_and_dccollabignore_globs() {
        let ignore_file = r#"
# Project-specific private files
secrets/
*.tfvars
config/**/local-creds.json
"#;
        let policy = CollabSecurityPolicy::from_dccollabignore(ignore_file);

        // Built-in hard blocks (must never be shared).
        for blocked in [
            ".env",
            ".env.local",
            ".env.production",
            "apps/api/.env",
            "apps/api/.env.staging",
            "certs/server.pem",
            "tls/private.key",
            ".git/config",
            "subrepo/.git/config",
            "../outside.rs",
            "secrets/api-token.txt",
            "infra/prod.tfvars",
            "config/eu/local-creds.json",
        ] {
            assert!(
                !policy.is_file_allowed(blocked),
                "expected '{blocked}' to be blocked"
            );
        }

        // Normal source files remain allowed.
        for allowed in [
            "src/main.rs",
            "packages/ui-kit/src/index.ts",
            "docs/env-guide.md",
            "config/default.json",
        ] {
            assert!(
                policy.is_file_allowed(allowed),
                "expected '{allowed}' to be allowed"
            );
        }
    }

    #[test]
    fn host_requires_approval_enforces_readonly_and_supports_kick_follow_spotlight_chat() {
        let now = 1_733_300_000_000;
        let mut host = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
        host.share_file("src/app.ts", "const x = 1;")
            .expect("share app.ts");

        // Blocked secret files cannot be shared or read.
        let secret_err = host
            .share_file(".env.local", "API_KEY=secret")
            .expect_err("must block .env.local");
        assert_eq!(secret_err.code, DcErrorCode::PermissionDenied);

        let token = host.invite_token().to_string();

        // Wrong token or expired token rejected.
        assert_eq!(
            host.request_join(
                "wrong-token",
                "Alice",
                "fp-1",
                ParticipantRole::ReadWrite,
                now
            )
            .expect_err("wrong token")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            host.request_join(
                &token,
                "Alice",
                "fp-1",
                ParticipantRole::ReadWrite,
                host.invite_expires_at_ms() + 1
            )
            .expect_err("expired token")
            .code,
            DcErrorCode::PermissionDenied
        );

        // Request join queues pending approval; guest is NOT admitted yet.
        let req_rw = host
            .request_join(
                &token,
                "Alice",
                "fp-alice",
                ParticipantRole::ReadWrite,
                now + 10,
            )
            .expect("queue alice");
        let req_ro = host
            .request_join(&token, "Bob", "fp-bob", ParticipantRole::ReadOnly, now + 20)
            .expect("queue bob");
        let req_reject = host
            .request_join(&token, "Eve", "fp-eve", ParticipantRole::ReadOnly, now + 30)
            .expect("queue eve");

        assert_eq!(host.snapshot().pending_requests.len(), 3);
        assert_eq!(host.snapshot().participants.len(), 1);

        let alice = host
            .approve_guest(&req_rw.request_id, ParticipantRole::ReadWrite, None)
            .expect("approve alice");
        let bob = host
            .approve_guest(&req_ro.request_id, ParticipantRole::ReadOnly, None)
            .expect("approve bob");
        let rejected = host
            .reject_guest(&req_reject.request_id)
            .expect("reject eve");
        assert_eq!(rejected.guest_name, "Eve");

        // Server-side RBAC: ReadOnly guest MUST receive PermissionDenied on apply_guest_op.
        let illegal_op = CrdtOp::Insert {
            id: OpId {
                clock: 99,
                site: bob.site_id,
            },
            after: None,
            ch: '!',
        };
        let ro_err = host
            .apply_guest_op(&bob.id, "src/app.ts", illegal_op)
            .expect_err("readonly guest write must fail");
        assert_eq!(ro_err.code, DcErrorCode::PermissionDenied);

        // Follow, spotlight, and chat workflows.
        host.set_follow_target(&bob.id, Some(&alice.id))
            .expect("bob follows alice");
        let spot = host
            .spotlight_all("host", "src/app.ts", 42, 8)
            .expect("spotlight");
        assert_eq!(spot.line, 42);
        let msg = host
            .post_chat_message(
                &alice.id,
                "Check line 42",
                Some("src/app.ts:42".to_string()),
                now + 50,
            )
            .expect("chat");
        assert_eq!(msg.code_ref.as_deref(), Some("src/app.ts:42"));

        // Kicking Alice clears Bob's following_id.
        let kicked = host.kick_participant(&alice.id).expect("kick alice");
        assert_eq!(kicked.name, "Alice");
        let snap = host.snapshot();
        assert_eq!(snap.participants.len(), 2);
        let bob_snap = snap
            .participants
            .iter()
            .find(|p| p.id == bob.id)
            .expect("bob still present");
        assert!(bob_snap.following_id.is_none());
    }

    #[test]
    fn loopback_network_converges_across_three_clients_and_blocks_readonly_guest() {
        let mut net = LoopbackCollabNetwork::new(
            "Host",
            "src/lib.rs",
            "fn run() {}\n",
            CollabSecurityPolicy::default(),
        )
        .expect("init loopback");

        let alice = net
            .add_approved_guest("Alice", ParticipantRole::ReadWrite)
            .expect("add alice");
        let bob = net
            .add_approved_guest("Bob", ParticipantRole::ReadWrite)
            .expect("add bob");
        let viewer = net
            .add_approved_guest("Viewer", ParticipantRole::ReadOnly)
            .expect("add viewer");

        // Concurrent edits across host + 2 ReadWrite guests.
        net.client_insert("host", 0, "// doc\n")
            .expect("host insert");
        net.client_insert(&alice.id, 10, "let a = 1; ")
            .expect("alice insert");
        net.client_insert(&bob.id, 10, "let b = 2; ")
            .expect("bob insert");

        // ReadOnly guest cannot edit.
        let err = net
            .client_insert(&viewer.id, 0, "hack")
            .expect_err("viewer write blocked");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Shuffled out-of-order delivery across all 4 replicas -> identical text!
        net.flush_shuffled(12345);
        let converged = net.assert_converged().expect("all 4 replicas converged");
        assert!(converged.contains("// doc\n"));
        assert!(converged.contains("let a = 1; "));
        assert!(converged.contains("let b = 2; "));

        // Alice undoes ONLY her own edit; host and Bob edits remain intact.
        net.client_undo(&alice.id).expect("alice undo");
        net.flush_shuffled(98765);
        let after_undo = net.assert_converged().expect("converged after undo");
        assert!(!after_undo.contains("let a = 1; "));
        assert!(after_undo.contains("let b = 2; "));
        assert!(after_undo.contains("// doc\n"));
    }

    #[test]
    fn presence_spotlight_and_end_session_enforce_security_boundaries() {
        let now = 1_733_300_000_000;
        let mut host = CollabSessionHost::new_at("Host", CollabSecurityPolicy::default(), now);
        host.share_file("src/main.rs", "fn main() {}")
            .expect("share");
        let token = host.invite_token().to_string();
        let req = host
            .request_join(&token, "Guest", "fp-g", ParticipantRole::ReadWrite, now + 1)
            .expect("join req");
        let guest = host
            .approve_guest(&req.request_id, ParticipantRole::ReadWrite, None)
            .expect("approve");

        // Presence and spotlight must reject secret file paths.
        let bad_presence = RemotePresence {
            participant_id: guest.id.clone(),
            name: guest.name.clone(),
            color_token: guest.color_token.clone(),
            file_path: ".env.production".to_string(),
            line: 1,
            column: 1,
            selection_end_line: None,
            selection_end_col: None,
            following_id: None,
        };
        assert_eq!(
            host.update_presence(bad_presence)
                .expect_err("block .env presence")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            host.spotlight_all("host", "certs/server.key", 1, 1)
                .expect_err("block .key spotlight")
                .code,
            DcErrorCode::PermissionDenied
        );

        // Ending the session disconnects guests and rejects further ops.
        host.end_session();
        assert!(!host.is_active());
        assert_eq!(host.snapshot().participants.len(), 1);
        let op = CrdtOp::Insert {
            id: OpId {
                clock: 10,
                site: guest.site_id,
            },
            after: None,
            ch: 'x',
        };
        assert_eq!(
            host.apply_guest_op(&guest.id, "src/main.rs", op)
                .expect_err("ended session rejects ops")
                .code,
            DcErrorCode::PermissionDenied
        );
    }

    #[test]
    fn csprng_tokens_differ_at_same_timestamp_blocks_site_spoofing_and_extended_secrets() {
        let now = 1_733_300_000_000;
        let host_a = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
        let host_b = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
        assert_ne!(host_a.invite_token(), host_b.invite_token());
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc123", b"abc124"));
        assert!(!constant_time_eq(b"abc", b"abcd"));

        let policy = CollabSecurityPolicy::default();
        for secret in [
            "id_rsa",
            ".ssh/id_ed25519",
            "cert.p12",
            ".npmrc",
            ".netrc",
            "http-client.private.env.json",
            ".git/HEAD",
            "sub/.git/objects/pack",
        ] {
            assert!(
                !policy.is_file_allowed(secret),
                "expected '{secret}' to be hard-blocked"
            );
        }

        let mut host = host_a;
        host.share_file("src/main.rs", "fn main() {}")
            .expect("share");
        let token = host.invite_token().to_string();
        let req = host
            .request_join(&token, "Alice", "fp-a", ParticipantRole::ReadWrite, now + 1)
            .expect("request");
        let alice = host
            .approve_guest(&req.request_id, ParticipantRole::ReadWrite, None)
            .expect("approve");

        // Spoofed op claiming host site_id (1) from Alice (site_id 2) must be rejected.
        let spoofed = CrdtOp::Insert {
            id: OpId { clock: 1, site: 1 },
            after: None,
            ch: 'X',
        };
        let err = host
            .apply_guest_op(&alice.id, "src/main.rs", spoofed)
            .expect_err("must reject site spoofing");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}
