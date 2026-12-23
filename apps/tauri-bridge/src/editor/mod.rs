//! Thin `async` Tauri IPC command layer for the Rust Rope-backed Super-Editor (`dc-editor-core`).
//!
//! Uses per-session locking (`EditorSessionStore`), O(1) `Rope` snapshots outside session locks
//! for search/save/derived computation, cancellable background Tree-sitter reparsing, and a
//! debounced `tauri::ipc::Channel<EditorDerivedEvent>` push hub (Prompt 021).

mod derived;
mod editing;
mod inspection;
mod lifecycle;
#[cfg(test)]
mod tests;
mod types;

use dc_core::{DcError, DcErrorCode};

pub use derived::{EditorDerivedHub, schedule_derived_and_reparse};
pub use editing::*;
pub use inspection::*;
pub use lifecycle::*;
pub use types::{
    BufferSummaryDto, CutSelectionResultDto, DecorationInputDto, EditorEditRequest,
    EditorSelectionRequest, FrameWindowArgs, ReplaceAllResultDto, SelectionCopyPayloadDto,
};
pub(crate) use types::{frame_for_window, record_window};

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

pub(super) fn lock_err() -> DcError {
    DcError::new(DcErrorCode::Internal, "editor state lock poisoned")
}
