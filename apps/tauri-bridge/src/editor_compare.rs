//! `editor_compare_source` for the standalone Super-Editor shell (Prompt 036): the same
//! size-checked editor snapshot as the IDE command; logic in `dc_editor_core::compare_source`.

use crate::StandaloneBridgeState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::CompareSource;
use std::sync::Arc;
use tauri::State;

/// Selection text of `buffer_id` in `view_id` exactly as Cmd/Ctrl+C copies it (or the whole
/// document without a selection) with range, line ending and revision; fails with
/// `errors.compare.tooLarge` / `errors.compare.tooManyLines` above the limits.
#[tauri::command]
pub async fn editor_compare_source(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    view_id: Option<String>,
) -> DcResult<CompareSource> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || editors.compare_source(&buffer_id, view_id.as_deref()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}
