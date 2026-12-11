//! Bounded viewport-structure IPC for the Super-Editor: Sticky Scroll scope headers and
//! HTML/XML tag-tree depths.
//!
//! Both answers depend on text outside the visible window, so they are computed in Rust from the
//! open session and only a handful of lines / one small integer per row cross IPC. Remote buffers
//! are answered from the local mirror, which adds no network roundtrip.

use crate::commands::BackendState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{
    EditorSessionStore, StickyLine, TagLineDepths, buffer_sticky_lines, buffer_tag_depths,
};
use std::sync::Arc;
use tauri::State;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn session_store(state: &BackendState) -> Arc<EditorSessionStore> {
    if state.connection.is_remote() {
        state.connection.editor_mirror().store()
    } else {
        Arc::clone(&state.editors)
    }
}

/// Scope headers (class, function, heading, ...) enclosing 1-based `top_line`, read from the
/// incremental Tree-sitter tree of the session; scrolling never re-parses the document.
#[tauri::command]
pub async fn editor_get_buffer_sticky_lines(
    buffer_id: String,
    top_line: usize,
    max_sticky: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<StickyLine>> {
    let editors = session_store(&state);
    tokio::task::spawn_blocking(move || {
        buffer_sticky_lines(&editors, &buffer_id, top_line, max_sticky.unwrap_or(5))
    })
    .await
    .map_err(join_err)?
}

/// Tag nesting depth of each of the 1-based `lines` of an HTML/XML buffer (at most
/// `MAX_TAG_DEPTH_LINES`); empty for other languages and degraded large files.
#[tauri::command]
pub async fn editor_get_tag_depths(
    buffer_id: String,
    lines: Vec<usize>,
    state: State<'_, BackendState>,
) -> DcResult<TagLineDepths> {
    let editors = session_store(&state);
    tokio::task::spawn_blocking(move || buffer_tag_depths(&editors, &buffer_id, &lines))
        .await
        .map_err(join_err)?
}
