//! Real WebSocket Live Share host server and guest client (`tokio-tungstenite`, Prompt 058).
//!
//! Provides real TCP/WebSocket networking over loopback, LAN, or TLS (`wss://`) relay endpoints:
//! - CSPRNG invite token validation (constant-time) + TTL enforcement,
//! - Explicit host approval queue (`JoinPending` -> `JoinApproved` / `JoinRejected`),
//! - Server-side RBAC enforcement (`ReadOnly` edits rejected, spoofed `SiteId` rejected),
//! - `.dccollabignore` & built-in secret exclusion enforced on every op/presence/file sync,
//! - Real-time CRDT op fan-out, remote carets/presence, spotlighting, and session chat.

mod client;
mod server;

#[cfg(test)]
mod tests;

pub use client::CollabWsClient;
pub use server::CollabWsServer;

use crate::crdt::CrdtOp;
use crate::session::{
    CollabChatMessage, CollabParticipant, CollabSessionSnapshot, ParticipantRole, RemotePresence,
    SpotlightTarget,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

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

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
