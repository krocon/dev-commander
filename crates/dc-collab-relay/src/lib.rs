//! Self-hostable, zero-knowledge WebSocket relay service for Dev Commander Live Share.
//!
//! This crate is 100% Tauri-free and forwards **only opaque end-to-end encrypted frames**
//! keyed by `room_id`. It never receives invite tokens, room encryption keys, file contents,
//! or plaintext editor operations.
//!
//! Hardening limits enforced on every connection:
//! - Configurable maximum WebSocket frame size (`max_frame_bytes`, default 512 KiB),
//! - Configurable room count, per-room client cap, and total connection cap,
//! - Per-connection token-bucket rate limiting (`max_messages_per_sec`),
//! - Idle connection timeout (`idle_timeout_secs`) with automatic empty-room cleanup,
//! - Optional native TLS (`wss://` via `rustls` + PEM cert/key files) and optional team auth token.

pub mod server;

pub use server::{
    DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_CLIENTS_PER_ROOM, DEFAULT_MAX_CONNECTIONS,
    DEFAULT_MAX_FRAME_BYTES, DEFAULT_MAX_MESSAGES_PER_SEC, DEFAULT_MAX_ROOMS, RelayConfig,
    RelayFrameObserver, RelayServer, RelayStatsSnapshot, RelayWireMessage,
};
