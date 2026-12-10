//! Extended Live Share protocol DTOs and encrypted wire messages (Prompt 028).

use crate::crdt::CrdtOp;
use crate::session::{
    CollabChatMessage, CollabParticipant, CollabSessionSnapshot, ParticipantRole, RemotePresence,
    SpotlightTarget,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Connection reachability mode selected when starting a Live Share host session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CollabConnectionMode {
    /// Bind loopback `127.0.0.1:0` (same machine / local testing only).
    #[default]
    Localhost,
    /// Bind an explicitly chosen local LAN network interface (with optional TLS + firewall warning).
    Lan,
    /// Connect outbound to a user-configured self-hosted `dc-collab-relay` (`wss://...`).
    /// Dev Commander never provides a public default relay.
    Relay,
}

/// Shared file status entry exposed across Host and Guests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSharedFileInfo {
    pub rel_path: String,
    pub dirty: bool,
    pub open_on_host: bool,
}

/// Single `.dccollabignore`- and secret-filtered search hit returned by the Host to a Guest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSearchHitDto {
    pub file_path: String,
    pub line_number: usize,
    pub column: usize,
    pub line_text: String,
}

/// Descriptor for a shared PTY terminal session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSharedTerminalInfo {
    pub terminal_id: String,
    pub title: String,
    pub shared: bool,
    /// Always `true` by default; individual guests only gain write access when explicitly granted by host.
    pub read_only_by_default: bool,
    /// Participant IDs explicitly granted write access for this specific terminal session.
    #[serde(default)]
    pub writable_participant_ids: Vec<String>,
}

/// Sanitized read-only diff file from a shared Prompt-015 Agent Session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSharedAgentDiffFile {
    pub path: String,
    pub status: String,
    pub unified_diff: String,
}

/// Sanitized read-only transcript item from a shared Prompt-015 Agent Session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSharedAgentTranscriptItem {
    pub id: String,
    pub kind: String,
    pub text: String,
    #[ts(type = "number")]
    pub timestamp_ms: u64,
}

/// Sanitized, strictly read-only snapshot of a Prompt-015 Agent Session shared with guests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CollabSharedAgentSession {
    pub session_id: String,
    pub title: String,
    pub engine: String,
    pub status: String,
    pub pending_approvals_count: usize,
    pub host_approval_only: bool,
    pub transcript: Vec<CollabSharedAgentTranscriptItem>,
    pub diffs: Vec<CollabSharedAgentDiffFile>,
    #[ts(type = "number")]
    pub updated_at_ms: u64,
}

/// Inner E2EE-encrypted wire protocol exchanged between `CollabEncryptedHost` and `CollabEncryptedClient`.
///
/// Every variant is serialized to JSON and sealed inside an `EncryptedFrameEnvelope`
/// (ChaCha20-Poly1305 AEAD + HKDF-SHA256 + AAD + anti-replay sequence) before touching any socket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CollabWireV2 {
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
        #[serde(default)]
        resume_token: String,
        snapshot: CollabSessionSnapshot,
        shared_files: Vec<CollabSharedFileInfo>,
        documents: BTreeMap<String, Vec<CrdtOp>>,
        shared_terminals: Vec<CollabSharedTerminalInfo>,
        shared_agents: Vec<CollabSharedAgentSession>,
    },
    JoinRejected {
        reason: String,
    },
    /// Reconnect catch-up request from a previously approved guest with offline-buffered ops.
    ResumeSession {
        #[serde(default)]
        invite_token: String,
        #[serde(default)]
        resume_token: String,
        participant_id: String,
        guest_name: String,
        fingerprint: String,
        pending_ops: BTreeMap<String, Vec<CrdtOp>>,
    },
    ResumeAccepted {
        participant: CollabParticipant,
        snapshot: CollabSessionSnapshot,
        shared_files: Vec<CollabSharedFileInfo>,
        documents: BTreeMap<String, Vec<CrdtOp>>,
        #[serde(default)]
        shared_terminals: Vec<CollabSharedTerminalInfo>,
        #[serde(default)]
        shared_agents: Vec<CollabSharedAgentSession>,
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
    FileOpened {
        file_path: String,
        ops: Vec<CrdtOp>,
        dirty: bool,
    },
    FileClosed {
        file_path: String,
    },
    FileSaved {
        file_path: String,
        saved_by: String,
    },
    FileRenamed {
        old_path: String,
        new_path: String,
    },
    OpenFileRequest {
        request_id: String,
        file_path: String,
    },
    OpenFileResponse {
        request_id: String,
        file_path: String,
        ok: bool,
        dirty: bool,
        ops: Vec<CrdtOp>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ListFilesRequest {
        request_id: String,
    },
    ListFilesResponse {
        request_id: String,
        files: Vec<String>,
    },
    RequestSave {
        request_id: String,
        file_path: String,
    },
    SaveResult {
        request_id: String,
        file_path: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    RequestRename {
        request_id: String,
        old_path: String,
        new_path: String,
    },
    RenameResult {
        request_id: String,
        old_path: String,
        new_path: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    RequestSearch {
        request_id: String,
        query: String,
        case_sensitive: bool,
        regex: bool,
        max_results: usize,
    },
    SearchResult {
        request_id: String,
        hits: Vec<CollabSearchHitDto>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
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
        shared_files: Vec<CollabSharedFileInfo>,
        shared_terminals: Vec<CollabSharedTerminalInfo>,
    },
    Spotlight {
        target: SpotlightTarget,
    },
    TerminalShared {
        terminals: Vec<CollabSharedTerminalInfo>,
    },
    TerminalOutput {
        terminal_id: String,
        chunk: String,
    },
    TerminalWrite {
        request_id: String,
        terminal_id: String,
        data: String,
    },
    TerminalWriteResult {
        request_id: String,
        terminal_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    AgentSessionUpdate {
        sessions: Vec<CollabSharedAgentSession>,
    },
    /// Explicitly modeled guest approval/apply/merge attempt so the host can deterministically
    /// enforce and verify unconditional `PermissionDenied` rejection on the protocol boundary.
    AgentApprovalAttempt {
        request_id: String,
        agent_session_id: String,
        action: String,
    },
    AgentApprovalResult {
        request_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Error {
        code: String,
        message: String,
    },
    SessionEnded {
        reason: String,
    },
}

/// Rich live event stream pushed from Rust to Angular over `Channel<CollabSessionEvent>`.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CollabSessionEvent {
    Snapshot {
        snapshot: Box<CollabSessionSnapshot>,
        shared_files: Vec<CollabSharedFileInfo>,
        shared_terminals: Vec<CollabSharedTerminalInfo>,
        shared_agents: Vec<CollabSharedAgentSession>,
        local_participant_id: String,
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
    FileOpened {
        file_path: String,
        dirty: bool,
    },
    FileClosed {
        file_path: String,
    },
    FileSaved {
        file_path: String,
        saved_by: String,
    },
    FileRenamed {
        old_path: String,
        new_path: String,
    },
    TerminalOutput {
        terminal_id: String,
        chunk: String,
    },
    AgentSessionsUpdated {
        sessions: Vec<CollabSharedAgentSession>,
    },
    Error {
        message: String,
    },
    Ended {
        reason: String,
    },
}
