//! Buffer lifecycle and derived-event subscription Tauri commands for Super-Editor.

use super::derived::schedule_derived_and_reparse;
use super::types::{
    BufferSummaryDto, FrameWindowArgs, record_window, summarize_session, title_for_path,
};
use super::{join_err, lock_err};
use crate::{StandaloneBridgeState, require_trusted_workspace};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_editorconfig_confined};
use dc_editor_core::{Document, EditorDerivedEvent, EditorSession, LanguageId, save_rope_atomic};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::State;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn editor_subscribe_derived(
    buffer_id: String,
    window: Option<FrameWindowArgs>,
    channel: Channel<EditorDerivedEvent>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<u64> {
    if state.editors.get(&buffer_id).is_none() {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Unknown buffer {buffer_id}"),
        ));
    }
    let pane_key = window
        .as_ref()
        .and_then(|w| w.view_id.as_deref())
        .unwrap_or("primary")
        .to_owned();
    record_window(&state.derived_hub, &buffer_id, window.as_ref());
    let subscription_id = state
        .derived_hub
        .spawn_relay(&pane_key, &buffer_id, move |event| {
            channel.send(event).is_ok()
        });
    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        Arc::clone(&state.derived_hub),
        buffer_id,
        true,
    );
    Ok(subscription_id)
}

#[tauri::command]
pub async fn editor_unsubscribe_derived(
    view_id: Option<String>,
    subscription_id: Option<u64>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let pane_key = view_id.as_deref().unwrap_or("primary");
    let _ = state
        .derived_hub
        .unsubscribe_pane(pane_key, subscription_id);
    Ok(())
}

#[tauri::command]
pub async fn editor_list_buffers(
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<BufferSummaryDto>> {
    let editors = Arc::clone(&state.editors);
    let order = Arc::clone(&state.editor_order);
    let titles = Arc::clone(&state.editor_titles);
    tokio::task::spawn_blocking(move || {
        let order_snapshot = order.lock().map_err(|_| lock_err())?.clone();
        let titles_snapshot = titles.lock().map_err(|_| lock_err())?.clone();

        let mut list = Vec::with_capacity(order_snapshot.len());
        for id in order_snapshot {
            if let Some(handle) = editors.get(&id)
                && let Ok(session) = handle.lock()
            {
                let title = titles_snapshot
                    .get(&id)
                    .cloned()
                    .or_else(|| session.document().path().map(title_for_path))
                    .unwrap_or_else(|| id.clone());
                list.push(summarize_session(&id, &title, &session));
            }
        }
        Ok(list)
    })
    .await
    .map_err(join_err)?
}

pub(super) fn open_standalone_session_with_editorconfig(
    file_path: &Path,
    initial_text: Option<String>,
    detect_editor_config: bool,
) -> DcResult<EditorSession> {
    let cancel = AtomicBool::new(false);
    let mut session = match EditorSession::open_file(file_path, Some(&cancel)) {
        Ok(s) => s,
        Err(err)
            if err.code != DcErrorCode::InvalidInput
                && !dc_core::is_unsupported_binary_path(file_path)
                && initial_text.is_some() =>
        {
            let text = initial_text.unwrap_or_default();
            let doc = Document::from_text(&text).with_path(file_path.to_path_buf());
            EditorSession::from_document(doc)
        }
        Err(err) => return Err(err),
    };
    if detect_editor_config && let Ok(ec_props) = resolve_editorconfig_confined(None, file_path) {
        session.apply_editorconfig(&ec_props);
    }
    Ok(session)
}

#[tauri::command]
pub async fn editor_open_file(
    path: String,
    initial_text: Option<String>,
    detect_editor_config: Option<bool>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<BufferSummaryDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let order = Arc::clone(&state.editor_order);
    let titles = Arc::clone(&state.editor_titles);
    let next_id = state.next_buffer_id();
    let file_path = PathBuf::from(&path);
    let apply_ec = detect_editor_config.unwrap_or(true);

    let summary = tokio::task::spawn_blocking(move || {
        // Reuse already-open buffer for the same path without holding any global session lock.
        let titles_snapshot = titles.lock().map_err(|_| lock_err())?.clone();
        for (existing_id, handle) in editors.snapshot_handles() {
            if let Ok(session) = handle.lock()
                && session.document().path() == Some(file_path.as_path())
            {
                let title = titles_snapshot
                    .get(&existing_id)
                    .cloned()
                    .unwrap_or_else(|| title_for_path(&file_path));
                return Ok(summarize_session(&existing_id, &title, &session));
            }
        }

        let session =
            open_standalone_session_with_editorconfig(&file_path, initial_text, apply_ec)?;
        let title = title_for_path(&file_path);
        let summary = summarize_session(&next_id, &title, &session);

        editors.insert(next_id.clone(), session)?;
        let mut order_guard = order.lock().map_err(|_| lock_err())?;
        let mut titles_guard = titles.lock().map_err(|_| lock_err())?;
        order_guard.push(next_id.clone());
        titles_guard.insert(next_id, title);
        Ok(summary)
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        summary.id.clone(),
        true,
    );
    Ok(summary)
}

#[tauri::command]
pub async fn editor_create_buffer(
    title: Option<String>,
    path: Option<String>,
    text: String,
    language: Option<LanguageId>,
    read_only: Option<bool>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<BufferSummaryDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let order = Arc::clone(&state.editor_order);
    let titles = Arc::clone(&state.editor_titles);
    let buffer_id = state.next_buffer_id();

    let summary = tokio::task::spawn_blocking(move || {
        let mut doc = Document::from_text(&text);
        if let Some(ref p) = path
            && !p.trim().is_empty()
        {
            doc = doc.with_path(PathBuf::from(p));
        }
        let mut session = EditorSession::from_document(doc);
        if let Some(lang) = language {
            session.set_language(lang);
        }
        if read_only == Some(true) {
            session.set_read_only(true);
        }
        let resolved_title = title
            .filter(|t| !t.trim().is_empty())
            .or_else(|| session.document().path().map(title_for_path))
            .unwrap_or_else(|| format!("Untitled-{buffer_id}"));
        let summary = summarize_session(&buffer_id, &resolved_title, &session);

        editors.insert(buffer_id.clone(), session)?;
        let mut order_guard = order.lock().map_err(|_| lock_err())?;
        let mut titles_guard = titles.lock().map_err(|_| lock_err())?;
        order_guard.push(buffer_id.clone());
        titles_guard.insert(buffer_id, resolved_title);
        Ok(summary)
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        summary.id.clone(),
        true,
    );
    Ok(summary)
}

#[tauri::command]
pub async fn editor_close_buffer(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let _ = state.editors.remove(&buffer_id)?;
    state.derived_hub.remove_buffer(&buffer_id);
    let mut order_guard = state.editor_order.lock().map_err(|_| lock_err())?;
    let mut titles_guard = state.editor_titles.lock().map_err(|_| lock_err())?;
    order_guard.retain(|id| id != &buffer_id);
    titles_guard.remove(&buffer_id);
    Ok(())
}

#[tauri::command]
pub async fn editor_reload_buffer(
    buffer_id: String,
    disk_text: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<BufferSummaryDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let titles = Arc::clone(&state.editor_titles);
    let buf_id_for_sched = buffer_id.clone();
    let summary = tokio::task::spawn_blocking(move || {
        let title_fallback = titles
            .lock()
            .map_err(|_| lock_err())?
            .get(&buffer_id)
            .cloned()
            .unwrap_or_else(|| buffer_id.clone());
        editors.with_session(&buffer_id, |session| {
            if let Some(text) = disk_text {
                session.reload_from_text(&text);
            } else {
                let enc = session.encoding();
                session.reopen_with_encoding(enc)?;
            }
            Ok(summarize_session(&buffer_id, &title_fallback, session))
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
    Ok(summary)
}

#[tauri::command]
pub async fn editor_save_file(
    buffer_id: String,
    target_path: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<BufferSummaryDto> {
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    tokio::task::spawn_blocking(move || {
        let resolved_target = target_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);

        // Snapshot Rope + metadata under a microsecond per-session lock, then drop lock before disk I/O.
        let (rope_snapshot, save_path, encoding, line_ending, revision) =
            editors.with_session(&buffer_id, |session| {
                session.enforce_writable()?;
                let path = resolved_target
                    .clone()
                    .or_else(|| session.document().path().map(PathBuf::from))
                    .ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::InvalidPath,
                            "Buffer has no target path; provide a file path to save",
                        )
                    })?;
                Ok((
                    session.document().rope().clone(),
                    path,
                    session.encoding(),
                    session.line_ending(),
                    session.document().revision(),
                ))
            })?;

        require_trusted_workspace(&save_path)?;
        save_rope_atomic(&rope_snapshot, &save_path, encoding, line_ending)?;

        let title = title_for_path(&save_path);
        let summary = editors.with_session(&buffer_id, |session| {
            session.on_snapshot_saved(save_path.clone(), revision);
            Ok(summarize_session(&buffer_id, &title, session))
        })?;
        let mut titles_guard = titles.lock().map_err(|_| lock_err())?;
        titles_guard.insert(buffer_id, title);
        Ok(summary)
    })
    .await
    .map_err(join_err)?
}
