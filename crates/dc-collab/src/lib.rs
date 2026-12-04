//! Real-time Live Share collaboration engine: RGA text CRDT, per-site local undo/redo, RBAC & secret exclusion.

pub mod crdt;
pub mod session;

pub use crdt::{CrdtOp, OpId, RgaDocument, SiteId};
pub use session::{
    COLLAB_COLOR_TOKENS, CollabChatMessage, CollabParticipant, CollabSecurityPolicy,
    CollabSessionHost, CollabSessionSnapshot, DEFAULT_INVITE_TTL_MS, LoopbackCollabNetwork,
    ParticipantPermissions, ParticipantRole, PendingJoinRequest, RemotePresence, SpotlightTarget,
    is_file_allowed_for_collab,
};
