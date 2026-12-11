//! Bounded viewport-structure IPC for the standalone Super-Editor shell: Sticky Scroll scope
//! headers and HTML/XML tag-tree depths, both computed in Rust from the open session.

use crate::StandaloneBridgeState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{StickyLine, TagLineDepths, buffer_sticky_lines, buffer_tag_depths};
use std::sync::Arc;
use tauri::State;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

/// Scope headers (class, function, heading, ...) enclosing 1-based `top_line`, read from the
/// incremental Tree-sitter tree of the session; scrolling never re-parses the document.
#[tauri::command]
pub async fn editor_get_buffer_sticky_lines(
    buffer_id: String,
    top_line: usize,
    max_sticky: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<StickyLine>> {
    let editors = Arc::clone(&state.editors);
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<TagLineDepths> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || buffer_tag_depths(&editors, &buffer_id, &lines))
        .await
        .map_err(join_err)?
}
