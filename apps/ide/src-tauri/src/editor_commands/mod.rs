//! Thin `async` Tauri IPC command layer for the Rust Rope-backed Super-Editor (`dc-editor-core`).
//!
//! All heavy file I/O, Rope edits, syntax highlighting, folding, search/replace, and multi-caret
//! operations execute inside `crates/dc-editor-core` on `tokio::task::spawn_blocking`, sending
//! only bounded `O(visible_rows * visible_cols)` `ViewportFrame` snapshots across IPC.

mod edits;
mod helpers;
mod intelligence;
mod lifecycle;
mod lsp_workspace_edit;
#[cfg(test)]
mod tests;
mod vim_spell;

pub use edits::*;
pub use helpers::{
    BufferSummaryDto, CutSelectionResultDto, EditorDerivedHub, EditorEditRequest,
    EditorSelectionRequest, FrameWindowArgs, ReplaceAllResultDto, SelectionCopyPayloadDto,
};
pub(crate) use helpers::{
    frame_for_window, record_window, reload_all_open_buffer_language_packs,
    schedule_derived_and_reparse, summarize_session, title_for_path,
};
pub use intelligence::*;
pub use lifecycle::*;
pub(crate) use lsp_workspace_edit::apply_workspace_edit_with_open_buffers;
pub use vim_spell::*;

pub(crate) use crate::remote_editor_mirror::{
    ensure_uri_synced_from_editors, sync_session_close_to_lsp, sync_session_mutations_to_lsp,
    sync_session_open_to_lsp, sync_session_save_to_lsp,
};
pub(crate) use crate::remote_routing::{
    install_folding_ranges_for_uri, install_semantic_tokens_for_uri, lsp_language_id_for,
};
