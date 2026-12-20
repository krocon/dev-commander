//! Collaboration session host, RBAC enforcement, secret/file exclusion policy,
//! remote presence & Follow/Spotlight state, and deterministic in-memory loopback network.

mod host;
mod loopback;
mod policy;

#[cfg(test)]
#[path = "../session_tests.rs"]
mod tests;

pub use host::CollabSessionHost;
pub use loopback::LoopbackCollabNetwork;
pub use policy::{CollabSecurityPolicy, is_file_allowed_for_collab};

use crate::crdt::SiteId;
use serde::{Deserialize, Serialize};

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
