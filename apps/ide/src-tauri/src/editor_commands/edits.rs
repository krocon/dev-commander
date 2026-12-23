use super::helpers::{
    CutSelectionResultDto, DecorationInputDto, EditorEditRequest, EditorSelectionRequest,
    FrameWindowArgs, ReplaceAllResultDto, SelectionCopyPayloadDto, frame_for_window, join_err,
    record_window, schedule_derived_and_reparse,
};
use super::{sync_session_mutations_to_lsp, sync_session_open_to_lsp};
use crate::commands::BackendState;
use dc_core::DcResult;
use dc_editor_core::{
    Decoration, EditorPosition, EncodingKind, IndentStyle, LanguageId, LineEnding, SearchMatch,
    SearchOptions, ViewportFrame, search_rope,
};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn editor_apply_edit(
    buffer_id: String,
    edit: EditorEditRequest,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_editor_apply_edit(
            &state,
            &buffer_id,
            &edit,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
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
            crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                &buffer_id, session, &lsp, &collab,
            );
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_apply_multi_edit(
            &state,
            &buffer_id,
            &operation,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| view.run_named_operation(&operation))?;
            crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                &buffer_id, session, &lsp, &collab,
            );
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_editor_undo_redo(
            &state,
            &buffer_id,
            true,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            if !crate::collab_hooks::try_collab_undo_or_redo(
                &buffer_id, true, session, &lsp, &collab,
            ) {
                let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
                session.with_view(view_id, |view| {
                    let _ = view.undo();
                });
                sync_session_mutations_to_lsp(session, &lsp);
            }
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_editor_undo_redo(
            &state,
            &buffer_id,
            false,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            if !crate::collab_hooks::try_collab_undo_or_redo(
                &buffer_id, false, session, &lsp, &collab,
            ) {
                let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
                session.with_view(view_id, |view| {
                    let _ = view.redo();
                });
                sync_session_mutations_to_lsp(session, &lsp);
            }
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_set_caret(
            &state,
            &buffer_id,
            position,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let collab = Arc::clone(&state.collab_registry);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| view.set_caret(position));
            crate::collab_hooks::on_editor_caret_moved(&buffer_id, session, &collab);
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_set_selections(
            &state,
            &buffer_id,
            &selection,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let collab = Arc::clone(&state.collab_registry);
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
            crate::collab_hooks::on_editor_caret_moved(&buffer_id, session, &collab);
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
    state: State<'_, BackendState>,
) -> DcResult<SelectionCopyPayloadDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_get_selected_text(
            &state,
            &buffer_id,
            view_id.as_deref(),
        )
        .await;
    }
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
    state: State<'_, BackendState>,
) -> DcResult<CutSelectionResultDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_cut_selection(
            &state,
            &buffer_id,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let res = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.enforce_writable()?;
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            let (segments, whole_line) =
                session.with_view(view_id, |view| view.cut_selection_or_lines());
            crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                &buffer_id, session, &lsp, &collab,
            );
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
    Ok(res)
}

#[tauri::command]
pub async fn editor_search(
    buffer_id: String,
    query: String,
    options: SearchOptions,
    state: State<'_, BackendState>,
) -> DcResult<Vec<SearchMatch>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "editor.search",
            serde_json::json!({ "bufferId": buffer_id, "query": query, "options": options }),
        )
        .await;
    }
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
    state: State<'_, BackendState>,
) -> DcResult<ReplaceAllResultDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_replace_matches(
            &state,
            &buffer_id,
            query,
            single_match,
            replacement,
            options,
            window.as_ref(),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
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
            if replaced > 0 {
                crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                    &buffer_id, session, &lsp, &collab,
                );
            }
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

#[tauri::command]
pub async fn editor_set_read_only(
    buffer_id: String,
    read_only: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_read_only(read_only);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_reopen_with_encoding(
    buffer_id: String,
    encoding: EncodingKind,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.reopen_with_encoding(encoding)?;
            sync_session_mutations_to_lsp(session, &lsp);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_save_encoding(
    buffer_id: String,
    encoding: EncodingKind,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_encoding(encoding);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_eol(
    buffer_id: String,
    line_ending: LineEnding,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_line_ending(line_ending);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_indent_style(
    buffer_id: String,
    indent_style: IndentStyle,
    tab_size: Option<u8>,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_indent_style(indent_style);
            if let Some(ts) = tab_size {
                session.set_tab_size(ts);
            }
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_language(
    buffer_id: String,
    language: LanguageId,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_language(language);
            sync_session_open_to_lsp(session, &lsp);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        true,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_set_decorations(
    buffer_id: String,
    owner: String,
    items: Vec<DecorationInputDto>,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let mut decos = Vec::with_capacity(items.len());
            for item in items {
                let start = session
                    .document()
                    .pos_to_char(EditorPosition::new(item.start_line, item.start_col));
                let end = session
                    .document()
                    .pos_to_char(EditorPosition::new(item.end_line, item.end_col));
                let mut deco = Decoration::new(owner.clone(), item.kind, start, end.max(start));
                if let Some(msg) = item.message {
                    deco = deco.with_message(msg);
                }
                if let Some(gutter) = item.gutter {
                    deco = deco.with_gutter(gutter);
                }
                if item.whole_line {
                    deco = deco.with_whole_line(true);
                }
                decos.push(deco);
            }
            session.decorations_mut().set_owner(&owner, decos);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_toggle_fold(
    buffer_id: String,
    start_line: usize,
    collapsed_starts: Option<Vec<usize>>,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            if let Some(starts) = collapsed_starts {
                session.set_collapsed_folds(starts);
            } else {
                let _ = session.toggle_fold(start_line);
            }
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}
