//! Viewport frame, text editing, undo/redo, selection, and search/replace commands for Super-Editor.

use super::derived::schedule_derived_and_reparse;
use super::join_err;
use super::types::{
    CutSelectionResultDto, EditorEditRequest, EditorSelectionRequest, FrameWindowArgs,
    ReplaceAllResultDto, SelectionCopyPayloadDto, frame_for_window, record_window,
};
use crate::StandaloneBridgeState;
use dc_core::DcResult;
use dc_editor_core::{EditorPosition, SearchMatch, SearchOptions, ViewportFrame, search_rope};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn editor_get_frame(
    buffer_id: String,
    first_line: usize,
    visible_rows: usize,
    first_col: Option<usize>,
    visible_cols: Option<usize>,
    view_id: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let prev_first_line = derived_hub.window_for(&buffer_id).0;
    let window = FrameWindowArgs {
        first_line: Some(first_line),
        visible_rows: Some(visible_rows),
        first_col,
        visible_cols,
        view_id,
    };
    record_window(&derived_hub, &buffer_id, Some(&window));
    let buf_id_for_sched = buffer_id.clone();
    let (frame, viewport_folds_only) = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let f = frame_for_window(session, Some(&window));
            let vp_folds = f.large_file_profile.viewport_folds_only;
            Ok((f, vp_folds))
        })
    })
    .await
    .map_err(join_err)??;

    if viewport_folds_only && prev_first_line != first_line {
        schedule_derived_and_reparse(
            Arc::clone(&state.editors),
            derived_hub,
            buf_id_for_sched,
            false,
        );
    }
    Ok(frame)
}

#[tauri::command]
pub async fn editor_get_text(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<String> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let rope =
            editors.with_session(&buffer_id, |session| Ok(session.document().rope().clone()))?;
        Ok(rope.to_string())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_apply_edit(
    buffer_id: String,
    edit: EditorEditRequest,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.enforce_writable()?;
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| match edit {
                EditorEditRequest::InsertText { text } => view.insert_text(&text),
                EditorEditRequest::InsertWithAutoClose { ch } => {
                    if let Some(first_ch) = ch.chars().next()
                        && ch.chars().count() == 1
                    {
                        view.insert_with_auto_close(first_ch);
                    } else {
                        view.insert_text(&ch);
                    }
                }
                EditorEditRequest::InsertNewline => view.insert_newline(),
                EditorEditRequest::DeleteBackward => view.delete_backward(),
                EditorEditRequest::DeleteForward => view.delete_forward(),
                EditorEditRequest::PasteText { text, whole_line } => {
                    if whole_line {
                        let caret = view.primary_caret();
                        view.set_caret(EditorPosition::new(caret.head.line, 1));
                        let payload = if text.ends_with('\n') {
                            text
                        } else {
                            format!("{text}\n")
                        };
                        view.insert_text(&payload);
                    } else {
                        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
                        view.paste_lines(&lines);
                    }
                }
                EditorEditRequest::ReplaceRange { start, end, text } => {
                    view.replace_pos_range(start, end, &text);
                }
                EditorEditRequest::ApplyBatchEdits {
                    edits,
                    primary_index,
                } => {
                    view.apply_batch_edits(&edits, primary_index);
                }
                EditorEditRequest::MoveSelectedText { target, copy_only } => {
                    view.move_selected_text(target, copy_only);
                }
                EditorEditRequest::ReplaceAllText { text } => {
                    view.replace_all_text(&text);
                }
            });
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_apply_multi_edit(
    buffer_id: String,
    operation: String,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| view.run_named_operation(&operation))?;
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_undo(
    buffer_id: String,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| {
                let _ = view.undo();
            });
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_redo(
    buffer_id: String,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| {
                let _ = view.redo();
            });
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_set_caret(
    buffer_id: String,
    position: EditorPosition,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| view.set_caret(position));
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_selections(
    buffer_id: String,
    selection: EditorSelectionRequest,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| match selection {
                EditorSelectionRequest::SetCaret { position } => view.set_caret(position),
                EditorSelectionRequest::AddCaret { position } => {
                    view.push_cursor_snapshot();
                    view.add_caret(position);
                }
                EditorSelectionRequest::ToggleCaret { position } => {
                    view.push_cursor_snapshot();
                    view.toggle_caret_at(position);
                }
                EditorSelectionRequest::SetSelection { anchor, head } => {
                    view.set_selection(anchor, head);
                }
                EditorSelectionRequest::SetBlockSelection { anchor, head } => {
                    view.push_cursor_snapshot();
                    view.set_block_selection(anchor, head);
                }
                EditorSelectionRequest::ClearSecondaryCarets => view.clear_secondary_carets(),
                EditorSelectionRequest::UndoCursor => {
                    let _ = view.undo_cursor();
                }
                EditorSelectionRequest::MoveCarets {
                    direction,
                    granularity,
                    extend,
                } => {
                    view.move_carets(direction, granularity, extend);
                }
            });
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_selected_text(
    buffer_id: String,
    view_id: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<SelectionCopyPayloadDto> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let (segments, whole_line) =
                session.with_view(view_id.as_deref(), |view| view.copy_selection_or_lines());
            let text = segments.join("\n");
            Ok(SelectionCopyPayloadDto {
                text,
                whole_line,
                segments,
            })
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_cut_selection(
    buffer_id: String,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<CutSelectionResultDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let result = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.enforce_writable()?;
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            let (segments, whole_line) =
                session.with_view(view_id, |view| view.cut_selection_or_lines());
            let text = segments.join("\n");
            let frame = frame_for_window(session, window.as_ref());
            Ok(CutSelectionResultDto {
                text,
                whole_line,
                segments,
                frame,
            })
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(result)
}

#[tauri::command]
pub async fn editor_search(
    buffer_id: String,
    query: String,
    options: SearchOptions,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<SearchMatch>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        // Clone O(1) Rope snapshot and immediately drop the session lock before searching!
        let rope =
            editors.with_session(&buffer_id, |session| Ok(session.document().rope().clone()))?;
        search_rope(&rope, &query, options, None)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_replace_matches(
    buffer_id: String,
    query: Option<String>,
    single_match: Option<SearchMatch>,
    replacement: String,
    options: SearchOptions,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ReplaceAllResultDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let res = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.enforce_writable()?;
            let replaced = if let Some(m) = single_match {
                session.replace_search_match(&m, &replacement)?
            } else if let Some(q) = query {
                session.replace_search_all(&q, &replacement, options)?
            } else {
                0
            };
            let frame = frame_for_window(session, window.as_ref());
            Ok(ReplaceAllResultDto { replaced, frame })
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        false,
    );
    Ok(res)
}
