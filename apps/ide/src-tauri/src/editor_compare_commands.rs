//! `editor_compare_source` (Prompt 036): atomic, size-checked snapshot of the editor side of
//! `Compare with Clipboard`. The logic lives in `dc_editor_core::compare_source`; this is the thin
//! IPC wrapper. Remote buffers are answered from the local mirror (no network roundtrip).

use crate::commands::BackendState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::CompareSource;
use std::sync::Arc;
use tauri::State;

/// Selection text of `buffer_id` in `view_id` exactly as Cmd/Ctrl+C copies it (or the whole
/// document without a selection), with range, line ending and revision. Above the limits it fails with `errors.compare.tooLarge` /
/// `errors.compare.tooManyLines` without building the text.
#[tauri::command]
pub async fn editor_compare_source(
    buffer_id: String,
    view_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CompareSource> {
    let editors = if state.connection.is_remote() {
        state.connection.editor_mirror().store()
    } else {
        Arc::clone(&state.editors)
    };
    tokio::task::spawn_blocking(move || editors.compare_source(&buffer_id, view_id.as_deref()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}")))?
}

#[cfg(test)]
mod tests {
    use dc_core::DcErrorCode;
    use dc_editor_core::EditorSessionStore;

    const MAIN_IDE_PERMISSIONS: &str = include_str!("../permissions/main-ide.toml");
    const DETACHED_EDITOR_PERMISSIONS: &str = include_str!("../permissions/detached-editor.toml");

    #[test]
    fn unknown_buffer_is_a_defined_error() {
        // Same store call the command runs inside `spawn_blocking`.
        let err = EditorSessionStore::new()
            .compare_source("no-such-buffer", None)
            .expect_err("unknown buffer");
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert!(err.message.contains("no-such-buffer"));
    }

    #[test]
    fn command_is_registered_for_editor_windows() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"editor_compare_source"));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-editor-compare-source\""));
        assert!(DETACHED_EDITOR_PERMISSIONS.contains("\"allow-editor-compare-source\""));
    }
}
