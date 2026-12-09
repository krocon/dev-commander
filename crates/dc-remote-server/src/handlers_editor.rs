//! Remote RPC handlers for `editor.*` (Rope-backed sessions, frames, edits, save, rehydrate).

use crate::handlers_fs_editor::required_str;
use crate::state::{RemoteServerState, parse_language_id, title_for_path};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{
    Document, EditorPosition, EditorSession, EncodingKind, IndentStyle, LanguageId,
    LargeFileProfile, LineEnding, MoveDirection, MoveGranularity, SearchOptions, ViewportFrame,
    save_rope_atomic, search_rope,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBufferSummary {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub language: LanguageId,
    pub dirty: bool,
    pub line_count: usize,
    pub total_bytes: usize,
    pub line_ending: LineEnding,
    pub encoding: EncodingKind,
    pub indent_style: IndentStyle,
    pub read_only: bool,
    pub truncated: bool,
    pub large_file_warning: Option<String>,
    pub large_file_profile: LargeFileProfile,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct FrameWindow {
    first_line: Option<usize>,
    visible_rows: Option<usize>,
    first_col: Option<usize>,
    visible_cols: Option<usize>,
    view_id: Option<String>,
}

impl FrameWindow {
    fn resolve(&self) -> (usize, usize, usize, usize, Option<&str>) {
        (
            self.first_line.unwrap_or(1).max(1),
            self.visible_rows.unwrap_or(60).clamp(1, 512),
            self.first_col.unwrap_or(0),
            self.visible_cols.unwrap_or(240).clamp(16, 4096),
            self.view_id.as_deref(),
        )
    }
}

fn summarize_session(id: &str, title: String, session: &EditorSession) -> RemoteBufferSummary {
    let profile = session.large_file_profile();
    RemoteBufferSummary {
        id: id.to_string(),
        title,
        path: session
            .document()
            .path()
            .map(|p| p.to_string_lossy().into_owned()),
        language: session.language(),
        dirty: session.is_dirty(),
        line_count: session.line_count(),
        total_bytes: session.document().rope().len_bytes(),
        line_ending: session.line_ending(),
        encoding: session.encoding(),
        indent_style: session.indent_style(),
        read_only: session.is_read_only(),
        truncated: false,
        large_file_warning: profile.banner_message.clone(),
        large_file_profile: profile,
    }
}

fn frame_for_session(session: &mut EditorSession, window: &FrameWindow) -> ViewportFrame {
    let (fl, vr, fc, vc, view_id) = window.resolve();
    session.with_view(view_id, |s| s.viewport_frame(fl, vr, fc, vc))
}

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote editor worker task failed: {err}"),
    )
}

pub async fn dispatch_editor(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "editor.list_buffers" => Ok(Some(handle_editor_list_buffers(state).await?)),
        "editor.open_file" => Ok(Some(handle_editor_open_file(state, params).await?)),
        "editor.create_buffer" => Ok(Some(handle_editor_create_buffer(state, params).await?)),
        "editor.close_buffer" => Ok(Some(handle_editor_close_buffer(state, params).await?)),
        "editor.get_frame" => Ok(Some(handle_editor_get_frame(state, params).await?)),
        "editor.get_text" => Ok(Some(handle_editor_get_text(state, params).await?)),
        "editor.apply_edit" => Ok(Some(handle_editor_apply_edit(state, params).await?)),
        "editor.apply_multi_edit" => Ok(Some(handle_editor_apply_multi_edit(state, params).await?)),
        "editor.undo" => Ok(Some(handle_editor_undo_redo(state, params, true).await?)),
        "editor.redo" => Ok(Some(handle_editor_undo_redo(state, params, false).await?)),
        "editor.set_caret" => Ok(Some(handle_editor_set_caret(state, params).await?)),
        "editor.set_selections" => Ok(Some(handle_editor_set_selections(state, params).await?)),
        "editor.move_carets" => Ok(Some(handle_editor_move_carets(state, params).await?)),
        "editor.save_file" => Ok(Some(handle_editor_save_file(state, params).await?)),
        "editor.rehydrate_buffer" => Ok(Some(handle_editor_rehydrate(state, params).await?)),
        "editor.search" => Ok(Some(handle_editor_search(state, params).await?)),
        _ => Ok(None),
    }
}

async fn handle_editor_list_buffers(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let st = Arc::clone(state);
    let summaries = tokio::task::spawn_blocking(move || -> Vec<RemoteBufferSummary> {
        let order = st
            .editor_order
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let titles = st
            .editor_titles
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut out = Vec::new();
        for id in order {
            if let Some(handle) = st.editors.get(&id)
                && let Ok(session) = handle.lock()
            {
                let title = titles.get(&id).cloned().unwrap_or_else(|| id.clone());
                out.push(summarize_session(&id, title, &session));
            }
        }
        out
    })
    .await
    .map_err(join_err)?;
    serde_json::to_value(summaries).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_open_file(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let raw = required_str(&params, "path")?;
    let st = Arc::clone(state);
    let summary = tokio::task::spawn_blocking(move || -> DcResult<RemoteBufferSummary> {
        let target = st.resolve_confined(&raw)?;
        let mut session = EditorSession::open_file(&target, None)?;
        let id = st.next_buffer_id();
        let title = title_for_path(&target);
        st.sync_session_open_to_lsp(&mut session);
        let summary = summarize_session(&id, title.clone(), &session);
        st.editors.insert(id.clone(), session)?;
        if let Ok(mut order) = st.editor_order.lock() {
            order.push(id.clone());
        }
        if let Ok(mut titles) = st.editor_titles.lock() {
            titles.insert(id, title);
        }
        Ok(summary)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_create_buffer(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let title = params
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Untitled")
        .to_string();
    let text = params
        .get("content")
        .or_else(|| params.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let lang = params
        .get("language")
        .and_then(Value::as_str)
        .map(parse_language_id)
        .unwrap_or(LanguageId::PlainText);
    let st = Arc::clone(state);
    let summary = tokio::task::spawn_blocking(move || -> DcResult<RemoteBufferSummary> {
        let mut session = EditorSession::from_text(&text);
        session.set_language(lang);
        let id = st.next_buffer_id();
        let summary = summarize_session(&id, title.clone(), &session);
        st.editors.insert(id.clone(), session)?;
        if let Ok(mut order) = st.editor_order.lock() {
            order.push(id.clone());
        }
        if let Ok(mut titles) = st.editor_titles.lock() {
            titles.insert(id, title);
        }
        Ok(summary)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_close_buffer(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || -> DcResult<()> {
        if let Some(handle) = st.editors.remove(&id)?
            && let Ok(session) = handle.lock()
        {
            st.sync_session_close_to_lsp(session.document().path());
        }
        if let Ok(mut order) = st.editor_order.lock() {
            order.retain(|item| item != &id);
        }
        if let Ok(mut titles) = st.editor_titles.lock() {
            titles.remove(&id);
        }
        Ok(())
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_editor_get_frame(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let frame = tokio::task::spawn_blocking(move || {
        st.editors
            .with_session(&id, |session| Ok(frame_for_session(session, &window)))
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_get_text(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let st = Arc::clone(state);
    let text = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| Ok(session.text()))
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(text))
}

async fn handle_editor_apply_edit(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let edit = params
        .get("edit")
        .cloned()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing 'edit' payload"))?;
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);

    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            apply_single_edit_json(session, &edit)?;
            st.sync_session_mutations_to_lsp(session);
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_apply_multi_edit(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let edits = params
        .get("edits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);

    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            for edit in &edits {
                apply_single_edit_json(session, edit)?;
            }
            st.sync_session_mutations_to_lsp(session);
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

fn apply_single_edit_json(session: &mut EditorSession, edit: &Value) -> DcResult<()> {
    let kind = edit.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "insertText" => {
            let text = edit.get("text").and_then(Value::as_str).unwrap_or("");
            session.insert_text(text);
        }
        "insertWithAutoClose" => {
            let ch = edit
                .get("ch")
                .and_then(Value::as_str)
                .and_then(|s| s.chars().next())
                .ok_or_else(|| {
                    DcError::new(DcErrorCode::InvalidInput, "Missing character for autoClose")
                })?;
            session.insert_with_auto_close(ch);
        }
        "insertNewline" => {
            session.insert_newline();
        }
        "deleteBackward" => {
            session.delete_backward();
        }
        "deleteForward" => {
            session.delete_forward();
        }
        "pasteText" => {
            let text = edit.get("text").and_then(Value::as_str).unwrap_or("");
            session.insert_text(text);
        }
        "replaceRange" => {
            let start: EditorPosition =
                serde_json::from_value(edit.get("start").cloned().unwrap_or(Value::Null))
                    .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
            let end: EditorPosition =
                serde_json::from_value(edit.get("end").cloned().unwrap_or(Value::Null))
                    .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
            let text = edit.get("text").and_then(Value::as_str).unwrap_or("");
            session.set_selection(start, end);
            session.insert_text(text);
        }
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported remote edit kind '{other}'"),
            ));
        }
    }
    Ok(())
}

async fn handle_editor_undo_redo(
    state: &Arc<RemoteServerState>,
    params: Value,
    is_undo: bool,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            if is_undo {
                session.undo();
            } else {
                session.redo();
            }
            st.sync_session_mutations_to_lsp(session);
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_set_caret(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let line = params
        .get("line")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let column = params
        .get("column")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            session.set_caret(EditorPosition::new(line, column));
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_set_selections(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let anchor: EditorPosition =
        serde_json::from_value(params.get("anchor").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let head: EditorPosition =
        serde_json::from_value(params.get("head").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            session.set_selection(anchor, head);
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_move_carets(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let direction: MoveDirection =
        serde_json::from_value(params.get("direction").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let granularity: MoveGranularity = params
        .get("granularity")
        .and_then(|g| serde_json::from_value(g.clone()).ok())
        .unwrap_or(MoveGranularity::Char);
    let extend = params
        .get("extendSelection")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let window: FrameWindow = params
        .get("window")
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let frame = tokio::task::spawn_blocking(move || {
        st.editors.with_session(&id, |session| {
            session.move_carets(direction, granularity, extend);
            Ok(frame_for_session(session, &window))
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(frame).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_save_file(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("editor.save_file")?;
    let id = required_str(&params, "bufferId")?;
    let target_override = params
        .get("targetPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let st = Arc::clone(state);

    let summary = tokio::task::spawn_blocking(move || -> DcResult<RemoteBufferSummary> {
        let (rope, encoding, line_ending, revision, target_path) =
            st.editors.with_session(&id, |session| {
                let resolved = match target_override {
                    Some(ref p) => st.resolve_confined(p)?,
                    None => {
                        let existing = session.document().path().ok_or_else(|| {
                            DcError::new(
                                DcErrorCode::InvalidPath,
                                "Cannot save untitled remote buffer without targetPath",
                            )
                        })?;
                        st.resolve_confined(&existing.to_string_lossy())?
                    }
                };
                Ok((
                    session.document().rope().clone(),
                    session.encoding(),
                    session.line_ending(),
                    session.document().revision(),
                    resolved,
                ))
            })?;

        save_rope_atomic(&rope, &target_path, encoding, line_ending)?;
        st.editors.with_session(&id, |session| {
            session.on_snapshot_saved(target_path.clone(), revision);
            st.sync_session_save_to_lsp(session);
            let title = title_for_path(&target_path);
            if let Ok(mut titles) = st.editor_titles.lock() {
                titles.insert(id.clone(), title.clone());
            }
            Ok(summarize_session(&id, title, session))
        })
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

/// Restores an unsaved dirty buffer after disconnect/reconnect without losing a single byte.
async fn handle_editor_rehydrate(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let buffer_id = required_str(&params, "bufferId")?;
    let content = params
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let path_opt = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let lang = params
        .get("language")
        .and_then(Value::as_str)
        .map(parse_language_id)
        .unwrap_or(LanguageId::PlainText);
    let caret_line = params
        .get("caretLine")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let caret_col = params
        .get("caretCol")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let st = Arc::clone(state);

    let summary = tokio::task::spawn_blocking(move || -> DcResult<RemoteBufferSummary> {
        let resolved_path: Option<PathBuf> = match path_opt {
            Some(ref p) => Some(st.resolve_confined(p)?),
            None => None,
        };
        let title = resolved_path
            .as_deref()
            .map(title_for_path)
            .unwrap_or_else(|| "Untitled".to_string());

        let mut doc = Document::from_text("");
        if let Some(ref p) = resolved_path {
            doc = doc.with_path(p.clone());
        }
        let mut session = EditorSession::from_document(doc);
        session.set_language(lang);
        if !content.is_empty() {
            session.insert_text(&content);
        } else {
            session.insert_text(" ");
            session.delete_backward();
        }
        session.set_caret(EditorPosition::new(caret_line, caret_col));
        st.sync_session_open_to_lsp(&mut session);

        let summary = summarize_session(&buffer_id, title.clone(), &session);
        st.editors.insert(buffer_id.clone(), session)?;
        if let Ok(mut order) = st.editor_order.lock()
            && !order.iter().any(|existing| existing == &buffer_id)
        {
            order.push(buffer_id.clone());
        }
        if let Ok(mut titles) = st.editor_titles.lock() {
            titles.insert(buffer_id, title);
        }
        Ok(summary)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_editor_search(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let id = required_str(&params, "bufferId")?;
    let query = params
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let options: SearchOptions = params
        .get("options")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);
    let matches = tokio::task::spawn_blocking(move || {
        let rope = st
            .editors
            .with_session(&id, |s| Ok(s.document().rope().clone()))?;
        search_rope(&rope, &query, options, None)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(matches).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
