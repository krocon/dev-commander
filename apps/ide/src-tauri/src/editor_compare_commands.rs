//! `editor_compare_source` (Prompt 036) and `editor_apply_compare_result` (Prompt 037):
//! atomic, size-checked snapshot and revision-guarded minimal apply for `Compare with Clipboard`.
//! The logic lives in `dc_editor_core::{compare_source, compare_apply}`; this is the thin IPC
//! wrapper feeding the exact same LSP / Collab / derived-update pipeline as `editor_apply_edit`.

use crate::commands::BackendState;
use crate::editor_commands::{
    EditorEditRequest, FrameWindowArgs, frame_for_window, record_window,
    schedule_derived_and_reparse,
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
/// document without a selection), with range, line ending and revision. Above the limits it fails
/// with `errors.compare.tooLarge` / `errors.compare.tooManyLines` without building the text.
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

/// Conditionally replaces `[start, end)` with `text` under a single buffer lock only when the
/// buffer is writable and `Document::revision() == expected_revision` (Prompt 037).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn editor_apply_compare_result(
    buffer_id: String,
    view_id: Option<String>,
    start: EditorPosition,
    end: EditorPosition,
    text: String,
    expected_revision: u64,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<CompareApplyResult> {
    let effective_window = with_view_window(view_id.as_deref(), window);

    if state.connection.is_remote() {
        let mirror_store = state.connection.editor_mirror().store();
        let bid = buffer_id.clone();
        let vid = view_id.clone();
        let win_clone = effective_window.clone();
        let text_clone = text.clone();
        let (plan, unchanged_frame) = tokio::task::spawn_blocking(move || {
            mirror_store.with_session(&bid, |session| {
                let plan = session.with_view(vid.as_deref(), |view| {
                    view.plan_compare_apply(start, end, &text_clone, expected_revision)
                })?;
                let frame = if plan.minimal_edit.is_none() {
                    Some(frame_for_window(session, win_clone.as_ref()))
                } else {
                    None
                };
                Ok((plan, frame))
            })
        })
        .await
        .map_err(|err| {
            DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
        })??;

        let Some(minimal) = plan.minimal_edit else {
            let frame = unchanged_frame.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::Internal,
                    "missing viewport frame for no-op apply",
                )
            })?;
            return Ok(CompareApplyResult {
                revision: frame.document_revision,
                frame,
                end: plan.ordered_end,
                changed: false,
                line_count: plan.line_count,
                byte_len: plan.byte_len,
                eol: plan.eol,
            });
        };

        let edit = EditorEditRequest::ReplaceRange {
            start: minimal.start,
            end: minimal.end,
            text: minimal.replacement,
        };
        let frame = crate::remote_routing::remote_editor_apply_edit(
            &state,
            &buffer_id,
            &edit,
            effective_window.as_ref(),
        )
        .await?;
        let mirror_store = state.connection.editor_mirror().store();
        let bid = buffer_id.clone();
        let range_start = plan.range_start;
        let new_lf_chars = plan.new_lf_chars;
        let new_end = tokio::task::spawn_blocking(move || {
            mirror_store
                .with_session(&bid, |session| {
                    Ok(session.document().char_to_pos(range_start + new_lf_chars))
                })
                .unwrap_or(end)
        })
        .await
        .unwrap_or(end);
        return Ok(CompareApplyResult {
            revision: frame.document_revision,
            frame,
            end: new_end,
            changed: true,
            line_count: plan.line_count,
            byte_len: plan.byte_len,
            eol: plan.eol,
        });
    }

    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    record_window(&derived_hub, &buffer_id, effective_window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let result = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let outcome = session.with_view(view_id.as_deref(), |view| {
                view.apply_compare_result(start, end, &text, expected_revision)
            })?;
            if outcome.changed {
                crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                    &buffer_id, session, &lsp, &collab,
                );
            }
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
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}")))??;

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
    use dc_editor_core::{EditorPosition, EditorSessionStore};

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
    fn unknown_buffer_apply_is_a_defined_error() {
        let err = EditorSessionStore::new()
            .apply_compare_result(
                "no-such-buffer",
                None,
                EditorPosition::new(1, 1),
                EditorPosition::new(1, 1),
                "updated",
                0,
                1,
                60,
                0,
                240,
            )
            .expect_err("unknown buffer");
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert!(err.message.contains("no-such-buffer"));
    }

    #[test]
    fn command_is_registered_for_editor_windows() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"editor_compare_source"));
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"editor_apply_compare_result"));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-editor-compare-source\""));
        assert!(DETACHED_EDITOR_PERMISSIONS.contains("\"allow-editor-compare-source\""));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-editor-apply-compare-result\""));
        assert!(DETACHED_EDITOR_PERMISSIONS.contains("\"allow-editor-apply-compare-result\""));
        assert!(DETACHED_EDITOR_PERMISSIONS.contains("\"allow-diff-apply-hunk-to-right\""));
    }
}
