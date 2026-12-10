//! Real-time Live Share collaboration engine: RGA text CRDT, per-site local undo/redo, RBAC & secret exclusion.

pub mod crdt;
pub mod crypto;
pub mod delta;
pub mod guest_engine;
mod guest_io;
mod host_dispatch;
mod host_dispatch_io;
pub mod host_engine;
mod host_state;
mod host_transport;
pub mod interfaces;
pub mod network;
pub mod protocol;
pub mod security_guard;
pub mod session;
pub mod tls;

pub use crdt::{CrdtOp, DEFAULT_MAX_HISTORY_OPS, OpId, RgaDocument, SiteId};
pub use crypto::{
    COLLAB_CRYPTO_VERSION, CollabCipher, CollabInviteLink, CollabInviteMode,
    EncryptedFrameEnvelope, ROOM_KEY_LEN, RoomKey, constant_time_eq, is_loopback_host,
    validate_collab_ws_url,
};
pub use delta::{CoalescedTextPatch, LocalCharEdit, RgaTextDelta, coalesce_deltas};
pub use guest_engine::{
    CollabEncryptedClient, CollabGuestCallbacks, CollabGuestJoinConfig, DefaultGuestCallbacks,
};
pub use host_engine::{
    CollabEncryptedHost, CollabHostCallbacks, CollabHostStartConfig, DefaultHostCallbacks,
};
pub use interfaces::{NetworkInterfaceInfo, list_network_interfaces};
pub use network::{CollabLiveEvent, CollabWireMessage, CollabWsClient, CollabWsServer};
pub use protocol::{
    CollabConnectionMode, CollabSearchHitDto, CollabSessionEvent, CollabSharedAgentDiffFile,
    CollabSharedAgentSession, CollabSharedAgentTranscriptItem, CollabSharedFileInfo,
    CollabSharedTerminalInfo, CollabWireV2,
};
pub use security_guard::{
    CollabPathGuard, normalize_rel_path, sanitize_agent_diff_files, sanitize_agent_transcript,
    sanitize_collab_stream_output,
};
pub use session::{
    COLLAB_COLOR_TOKENS, CollabChatMessage, CollabParticipant, CollabSecurityPolicy,
    CollabSessionHost, CollabSessionSnapshot, DEFAULT_INVITE_TTL_MS, LoopbackCollabNetwork,
    ParticipantPermissions, ParticipantRole, PendingJoinRequest, RemotePresence, SpotlightTarget,
    is_file_allowed_for_collab,
};
pub use tls::{
    CollabTlsClientConfig, GeneratedTlsIdentity, build_tls_acceptor_from_identity,
    build_tls_acceptor_from_pem_files, build_tls_connector, cert_sha256_hex,
    ensure_rustls_provider, generate_ephemeral_ed25519_cert,
};
