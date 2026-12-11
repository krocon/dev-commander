//! Bounded text excerpts of an open buffer for the standalone Super-Editor shell.

use crate::StandaloneBridgeState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{EditorPosition, TextContextLimits, TextContextSlice};
use std::sync::Arc;
use tauri::State;

/// Bounded text excerpt (prefix/suffix around `position`, leading lines) for typing-driven
/// consumers such as AI inline completion, which must never pull the whole document over IPC.
#[tauri::command]
pub async fn editor_get_text_context(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    position: Option<EditorPosition>,
    limits: TextContextLimits,
) -> DcResult<TextContextSlice> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.text_context(position, limits))
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}
