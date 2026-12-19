//! `editor_compare_source` (Prompt 036) and `editor_apply_compare_result` (Prompt 037) for the
//! standalone Super-Editor shell; core logic lives in `dc_editor_core::{compare_source, compare_apply}`.

use crate::StandaloneBridgeState;
use crate::editor::{
    FrameWindowArgs, frame_for_window, record_window, schedule_derived_and_reparse,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{CompareApplyResult, CompareSource, EditorPosition};
use std::sync::Arc;
use tauri::State;

fn with_view_window(
    view_id: Option<&str>,
    window: Option<FrameWindowArgs>,
) -> Option<FrameWindowArgs> {
    match (window, view_id) {
        (Some(mut w), Some(vid)) => {
            if w.view_id.is_none() {
                w.view_id = Some(vid.to_owned());
            }
            Some(w)
        }
        (Some(w), None) => Some(w),
        (None, Some(vid)) => Some(FrameWindowArgs {
            first_line: None,
            visible_rows: None,
            first_col: None,
            visible_cols: None,
            view_id: Some(vid.to_owned()),
        }),
        (None, None) => None,
    }
}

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

/// Conditionally replaces `[start, end)` with `text` under a single buffer lock only when writable
/// and `Document::revision() == expected_revision` (Prompt 037).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn editor_apply_compare_result(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    view_id: Option<String>,
    start: EditorPosition,
    end: EditorPosition,
    text: String,
    expected_revision: u64,
    window: Option<FrameWindowArgs>,
) -> DcResult<CompareApplyResult> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let effective_window = with_view_window(view_id.as_deref(), window);
    record_window(&derived_hub, &buffer_id, effective_window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let result = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let outcome = session.with_view(view_id.as_deref(), |view| {
                view.apply_compare_result(start, end, &text, expected_revision)
            })?;
            let frame = frame_for_window(session, effective_window.as_ref());
            Ok(CompareApplyResult {
                frame,
                end: outcome.end,
                revision: outcome.revision,
                changed: outcome.changed,
                line_count: outcome.line_count,
                byte_len: outcome.byte_len,
                eol: outcome.eol,
            })
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    if result.changed {
        schedule_derived_and_reparse(
            Arc::clone(&state.editors),
            derived_hub,
            buf_id_for_sched,
            false,
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use dc_core::DcErrorCode;
    use dc_editor_core::{EditorPosition, EditorSession, EditorSessionStore};

    #[test]
    fn bridge_store_apply_rejects_unknown_buffer_and_revision_conflict() {
        let store = EditorSessionStore::new();
        let missing = store
            .apply_compare_result(
                "missing",
                None,
                EditorPosition::new(1, 1),
                EditorPosition::new(1, 1),
                "x",
                0,
                1,
                60,
                0,
                240,
            )
            .expect_err("missing buffer");
        assert_eq!(missing.code, DcErrorCode::NotFound);

        store
            .insert("buf-1".to_owned(), EditorSession::from_text("one\ntwo\n"))
            .expect("insert");
        let applied = store
            .apply_compare_result(
                "buf-1",
                None,
                EditorPosition::new(1, 1),
                EditorPosition::new(3, 1),
                "one\nTWO\n",
                0,
                1,
                60,
                0,
                240,
            )
            .expect("apply");
        assert!(applied.changed);
        assert_eq!(applied.revision, 1);

        let conflict = store
            .apply_compare_result(
                "buf-1",
                None,
                EditorPosition::new(1, 1),
                EditorPosition::new(3, 1),
                "stale\n",
                0,
                1,
                60,
                0,
                240,
            )
            .expect_err("stale revision");
        assert_eq!(
            conflict.message_key.as_deref(),
            Some("errors.compare.documentChanged")
        );
    }
}
