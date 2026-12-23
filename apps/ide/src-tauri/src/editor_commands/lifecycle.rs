use super::helpers::{
    BufferSummaryDto, FrameWindowArgs, frame_for_window, join_err, lock_err, record_window,
    schedule_derived_and_reparse, summarize_session, title_for_path,
};
use super::{
    lsp_language_id_for, sync_session_close_to_lsp, sync_session_open_to_lsp,
    sync_session_save_to_lsp,
};
use crate::commands::{BackendState, app_config_dir};
use crate::editor_bookmarks::{
    paths_match, persist_session_bookmarks_if_dirty, seed_session_bookmarks,
};
use crate::trust::{is_workspace_trusted, require_trusted_workspace};
use dc_core::{
    DcError, DcErrorCode, DcResult, HistoryAction, LocalHistoryStore, resolve_editorconfig_confined,
};
use dc_editor_core::{
    Document, EditorDerivedEvent, EditorSession, LanguageId, ViewportFrame, save_rope_atomic,
};
use dc_lsp::path_to_file_uri;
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
    state: State<'_, BackendState>,
) -> DcResult<u64> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_subscribe_derived(
            &state,
            &buffer_id,
            window.as_ref(),
            channel,
        );
    }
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
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let pane_key = view_id.as_deref().unwrap_or("primary");
    let _ = state
        .derived_hub
        .unsubscribe_pane(pane_key, subscription_id);
    Ok(())
}

#[tauri::command]
pub async fn editor_list_buffers(
    state: State<'_, BackendState>,
) -> DcResult<Vec<BufferSummaryDto>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "editor.list_buffers",
            serde_json::json!({}),
        )
        .await;
    }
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

pub(super) fn open_session_with_editorconfig(
    file_path: &Path,
    initial_text: Option<String>,
    workspace_root: Option<&Path>,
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
    if detect_editor_config
        && let Ok(ec_props) = resolve_editorconfig_confined(workspace_root, file_path)
    {
        session.apply_editorconfig(&ec_props);
    }
    Ok(session)
}

#[tauri::command]
pub async fn editor_open_file(
    path: String,
    initial_text: Option<String>,
    detect_editor_config: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_open_file(&state, &path).await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let order = Arc::clone(&state.editor_order);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let next_id = state.next_buffer_id();
    let file_path = PathBuf::from(&path);
    let auto_start_path = file_path.clone();
    let workspace_root_for_ec = state.active_workspace_root();
    let apply_ec = detect_editor_config.unwrap_or(true);

    let (summary, lsp_lang, should_auto_start_lsp) = tokio::task::spawn_blocking(move || {
        // Reuse already-open buffer for the same path without holding any global session lock.
        let titles_snapshot = titles.lock().map_err(|_| lock_err())?.clone();
        for (existing_id, handle) in editors.snapshot_handles() {
            if let Ok(mut session) = handle.lock()
                && session.document().path() == Some(file_path.as_path())
            {
                let title = titles_snapshot
                    .get(&existing_id)
                    .cloned()
                    .unwrap_or_else(|| title_for_path(&file_path));
                let lang = lsp_language_id_for(session.language(), Some(&file_path));
                let allow_lsp = !session.large_file_profile().disable_lsp_sync;
                sync_session_open_to_lsp(&mut session, &lsp);
                return Ok((
                    summarize_session(&existing_id, &title, &session),
                    lang,
                    allow_lsp,
                ));
            }
        }

        let mut session = open_session_with_editorconfig(
            &file_path,
            initial_text,
            workspace_root_for_ec.as_deref(),
            apply_ec,
        )?;
        seed_session_bookmarks(&mut session, &file_path, &app_config_dir());
        let title = title_for_path(&file_path);
        let lang = lsp_language_id_for(session.language(), Some(&file_path));
        let allow_lsp = !session.large_file_profile().disable_lsp_sync;
        sync_session_open_to_lsp(&mut session, &lsp);
        let summary = summarize_session(&next_id, &title, &session);

        // Capture a one-time baseline snapshot when a file is opened for the first time
        // so the user can always diff against the original content after their first save.
        if !summary.truncated
            && file_path.is_file()
            && let Ok(meta) = std::fs::metadata(&file_path)
            && meta.len() <= 2 * 1024 * 1024
            && let Ok(bytes) = std::fs::read(&file_path)
        {
            let history_dir = app_config_dir().join("local-history");
            let store = LocalHistoryStore::new(&history_dir);
            let _ = store.record_baseline_if_absent(&file_path, &bytes);
        }

        editors.insert(next_id.clone(), session)?;
        let mut order_guard = order.lock().map_err(|_| lock_err())?;
        let mut titles_guard = titles.lock().map_err(|_| lock_err())?;
        order_guard.push(next_id.clone());
        titles_guard.insert(next_id, title);
        Ok((summary, lang, allow_lsp))
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        summary.id.clone(),
        true,
    );
    crate::collab_hooks::on_editor_opened_for_collab(&summary.id, &state).await;

    // Auto-start primary + supplementary language servers ONLY when workspace is trusted and LSP sync is active.
    if should_auto_start_lsp {
        let lsp_bg = Arc::clone(&state.lsp);
        let active_root = state.active_workspace_root();
        tokio::spawn(async move {
            let trust_target = active_root
                .as_deref()
                .filter(|root| auto_start_path.starts_with(root))
                .unwrap_or(auto_start_path.as_path());
            if is_workspace_trusted(trust_target) {
                let _ = lsp_bg
                    .ensure_servers_for_document(&auto_start_path, lsp_lang, true)
                    .await;
            }
        });
    }

    Ok(summary)
}

#[tauri::command]
pub async fn editor_create_buffer(
    title: Option<String>,
    path: Option<String>,
    text: String,
    language: Option<LanguageId>,
    read_only: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_create_buffer(
            &state, title, path, text, language, read_only,
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let order = Arc::clone(&state.editor_order);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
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
        sync_session_open_to_lsp(&mut session, &lsp);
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
    crate::collab_hooks::on_editor_opened_for_collab(&summary.id, &state).await;
    Ok(summary)
}

#[tauri::command]
pub async fn editor_close_buffer(
    buffer_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        state.connection.clear_dirty_buffer(&buffer_id);
        state.connection.editor_mirror().remove_buffer(&buffer_id);
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "editor.close_buffer",
            serde_json::json!({ "bufferId": buffer_id }),
        )
        .await?;
        return Ok(());
    }
    let removed = state.editors.remove(&buffer_id)?;
    state.derived_hub.remove_buffer(&buffer_id);
    let closed_path = removed.and_then(|handle| {
        handle
            .lock()
            .ok()
            .and_then(|s| s.document().path().map(Path::to_path_buf))
    });
    {
        let mut order_guard = state.editor_order.lock().map_err(|_| lock_err())?;
        let mut titles_guard = state.editor_titles.lock().map_err(|_| lock_err())?;
        order_guard.retain(|id| id != &buffer_id);
        titles_guard.remove(&buffer_id);
    }
    sync_session_close_to_lsp(closed_path.as_deref(), &state.lsp);
    crate::collab_hooks::on_editor_closed_for_collab(&buffer_id, &state);
    Ok(())
}

#[tauri::command]
pub async fn editor_reload_buffer(
    buffer_id: String,
    disk_text: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    if state.connection.is_remote() {
        return crate::remote_editor_mirror::remote_editor_reload_buffer(
            &state, &buffer_id, disk_text,
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
    let buf_id_for_sched = buffer_id.clone();

    let summary = tokio::task::spawn_blocking(move || {
        let title = titles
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
            sync_session_open_to_lsp(session, &lsp);
            crate::collab_hooks::on_host_reloaded_buffer(&buffer_id, session, &collab);
            Ok(summarize_session(&buffer_id, &title, session))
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
    state: State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_editor_save_file(
            &state,
            &buffer_id,
            target_path.as_deref(),
        )
        .await;
    }
    if let Some(guest_res) =
        crate::collab_hooks::try_guest_save_collab_buffer(&buffer_id, &state).await
    {
        return guest_res;
    }
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let summary = tokio::task::spawn_blocking(move || {
        let resolved_target = target_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);

        // Snapshot Rope + metadata under a microsecond per-session lock, then drop lock before disk I/O!
        let (rope_snapshot, old_path, check_path, encoding, line_ending, revision) = editors
            .with_session(&buffer_id, |session| {
                session.enforce_writable()?;
                let existing = session.document().path().map(Path::to_path_buf);
                let save_path = resolved_target
                    .clone()
                    .or_else(|| existing.clone())
                    .ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::InvalidPath,
                            "Buffer has no target path; provide a file path to save",
                        )
                    })?;
                Ok((
                    session.document().rope().clone(),
                    existing,
                    save_path,
                    session.encoding(),
                    session.line_ending(),
                    session.document().revision(),
                ))
            })?;

        require_trusted_workspace(&check_path)?;

        let history_dir = app_config_dir().join("local-history");
        let pre_save_bytes = if check_path.is_file()
            && std::fs::metadata(&check_path)
                .map(|m| m.len() <= 4 * 1024 * 1024)
                .unwrap_or(false)
        {
            std::fs::read(&check_path).ok()
        } else {
            None
        };

        // Stream Rope chunks atomically outside any session lock (handles 100+ MB cleanly).
        save_rope_atomic(&rope_snapshot, &check_path, encoding, line_ending)?;

        let path_changed = match &old_path {
            Some(old_p) => !paths_match(old_p, &check_path),
            None => true,
        };

        let title = title_for_path(&check_path);
        let config_dir = app_config_dir();
        let summary = editors.with_session(&buffer_id, |session| {
            session.on_snapshot_saved(check_path.clone(), revision);
            if path_changed {
                seed_session_bookmarks(session, &check_path, &config_dir);
                if let Some(old_p) = old_path.as_deref() {
                    lsp.sync_close_document(&path_to_file_uri(old_p));
                }
                sync_session_open_to_lsp(session, &lsp);
            } else {
                persist_session_bookmarks_if_dirty(session, &check_path, &config_dir);
                sync_session_save_to_lsp(session, &lsp);
            }
            Ok(summarize_session(&buffer_id, &title, session))
        })?;

        let store = LocalHistoryStore::new(&history_dir);
        if let Some(before) = pre_save_bytes {
            let _ = store.record_snapshot_if_changed(
                &check_path,
                &before,
                HistoryAction::ExternalChange,
                None,
            );
        }
        if let Ok(meta) = std::fs::metadata(&check_path)
            && meta.len() <= 4 * 1024 * 1024
            && let Ok(after) = std::fs::read(&check_path)
        {
            let _ =
                store.record_snapshot_if_changed(&check_path, &after, HistoryAction::Save, None);
        }

        let mut titles_guard = titles.lock().map_err(|_| lock_err())?;
        titles_guard.insert(buffer_id, title);
        Ok(summary)
    })
    .await
    .map_err(join_err)??;
    if let Some(ref p) = summary.path {
        crate::collab_hooks::on_host_saved_file(Path::new(p), &state).await;
    }
    Ok(summary)
}

#[tauri::command]
pub async fn editor_get_frame(
    buffer_id: String,
    first_line: usize,
    visible_rows: usize,
    first_col: Option<usize>,
    visible_cols: Option<usize>,
    view_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    if state.connection.is_remote() {
        let w = FrameWindowArgs {
            first_line: Some(first_line),
            visible_rows: Some(visible_rows),
            first_col,
            visible_cols,
            view_id,
        };
        return crate::remote_routing::remote_call(
            &state,
            "editor.get_frame",
            serde_json::json!({ "bufferId": buffer_id, "window": w }),
        )
        .await;
    }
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

    // For Elevated/Large files using windowed viewport folds, schedule a debounced push
    // whenever vertical scrolling moves the viewport so gutter fold markers stay fresh.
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
    state: State<'_, BackendState>,
) -> DcResult<String> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "editor.get_text",
            serde_json::json!({ "bufferId": buffer_id }),
        )
        .await;
    }
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let rope =
            editors.with_session(&buffer_id, |session| Ok(session.document().rope().clone()))?;
        Ok(rope.to_string())
    })
    .await
    .map_err(join_err)?
}
