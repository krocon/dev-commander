//! Thin `async` Tauri IPC command layer for the Rust Rope-backed Super-Editor (`dc-editor-core`).
//!
//! Uses per-session locking (`EditorSessionStore`), O(1) `Rope` snapshots outside session locks
//! for search/save/derived computation, cancellable background Tree-sitter reparsing, and a
//! debounced `tauri::ipc::Channel<EditorDerivedEvent>` push hub (Prompt 021).

use crate::{StandaloneBridgeState, require_trusted_workspace};
use dc_core::{DcError, DcErrorCode, DcResult, default_config_dir, resolve_editorconfig_confined};
use dc_editor_core::{
    BatchTextEdit, BracketColorSpan, Decoration, DecorationKind, Document, EditorDerivedEvent,
    EditorPosition, EditorSession, EditorSessionStore, EnclosingBlockRange, EncodingKind,
    FoldRange, IndentStyle, LanguageId, LargeFileProfile, LineEnding, MoveDirection,
    MoveGranularity, RecentEditEntry, SearchMatch, SearchOptions, SpellIssue, StickyLine,
    SymbolNode, ViewportFrame, VimKeyInput, VimKeyResponse, add_user_spell_word,
    check_session_spelling, complete_words, compute_fold_ranges, compute_fold_ranges_windowed,
    compute_sticky_lines, extract_structure_outline, load_user_spell_dictionary,
    minimap_slice_from_rope, parse_rope_snapshot_cancellable, parse_syntax_tree, save_rope_atomic,
    search_rope,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{broadcast, oneshot};

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn lock_err() -> DcError {
    DcError::new(DcErrorCode::Internal, "editor state lock poisoned")
}

struct RelayTaskGuard(Arc<AtomicUsize>);

impl Drop for RelayTaskGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Per-buffer broadcast channel and debounced worker coordinator for derived viewport pushes.
#[derive(Default)]
pub struct EditorDerivedHub {
    senders: Mutex<HashMap<String, broadcast::Sender<EditorDerivedEvent>>>,
    windows: Mutex<HashMap<String, (usize, usize, usize, usize)>>,
    generations: Mutex<HashMap<String, Arc<AtomicU64>>>,
    active_relays: Mutex<HashMap<String, (u64, oneshot::Sender<()>)>>,
    next_subscription_id: AtomicU64,
    active_relay_count: Arc<AtomicUsize>,
}

impl EditorDerivedHub {
    pub fn subscribe(&self, buffer_id: &str) -> broadcast::Receiver<EditorDerivedEvent> {
        let mut guard = self
            .senders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = guard
            .entry(buffer_id.to_owned())
            .or_insert_with(|| broadcast::channel(64).0);
        tx.subscribe()
    }

    pub fn spawn_relay<F>(&self, pane_key: &str, buffer_id: &str, mut send_fn: F) -> u64
    where
        F: FnMut(EditorDerivedEvent) -> bool + Send + 'static,
    {
        let mut rx = self.subscribe(buffer_id);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
        let sub_id = self
            .next_subscription_id
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        {
            let mut relays = self
                .active_relays
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some((_, prev_cancel)) = relays.insert(pane_key.to_owned(), (sub_id, cancel_tx))
            {
                let _ = prev_cancel.send(());
            }
        }
        self.active_relay_count.fetch_add(1, Ordering::AcqRel);
        let guard = RelayTaskGuard(Arc::clone(&self.active_relay_count));
        tokio::spawn(async move {
            let _guard = guard;
            loop {
                tokio::select! {
                    biased;
                    _ = &mut cancel_rx => break,
                    recv = rx.recv() => match recv {
                        Ok(event) => {
                            if !send_fn(event) {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        });
        sub_id
    }

    pub fn unsubscribe_pane(&self, pane_key: &str, expected_subscription_id: Option<u64>) -> bool {
        if let Ok(mut relays) = self.active_relays.lock() {
            if let Some(expected) = expected_subscription_id
                && relays
                    .get(pane_key)
                    .is_some_and(|(active_id, _)| *active_id != expected)
            {
                return false;
            }
            if let Some((_, cancel_tx)) = relays.remove(pane_key) {
                let _ = cancel_tx.send(());
                return true;
            }
        }
        false
    }

    #[cfg(test)]
    pub fn active_relay_count(&self) -> usize {
        self.active_relay_count.load(Ordering::Acquire)
    }

    pub fn has_subscribers(&self, buffer_id: &str) -> bool {
        self.senders
            .lock()
            .ok()
            .and_then(|g| g.get(buffer_id).map(|tx| tx.receiver_count() > 0))
            .unwrap_or(false)
    }

    pub fn send(&self, buffer_id: &str, event: EditorDerivedEvent) {
        if let Ok(guard) = self.senders.lock()
            && let Some(tx) = guard.get(buffer_id)
        {
            let _ = tx.send(event);
        }
    }

    pub fn update_window(
        &self,
        buffer_id: &str,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) {
        if let Ok(mut guard) = self.windows.lock() {
            guard.insert(
                buffer_id.to_owned(),
                (first_line, visible_rows, first_col, visible_cols),
            );
        }
    }

    pub fn window_for(&self, buffer_id: &str) -> (usize, usize, usize, usize) {
        self.windows
            .lock()
            .ok()
            .and_then(|g| g.get(buffer_id).copied())
            .unwrap_or((1, 60, 0, 240))
    }

    pub fn bump_generation(&self, buffer_id: &str) -> (Arc<AtomicU64>, u64) {
        let mut guard = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let counter = Arc::clone(
            guard
                .entry(buffer_id.to_owned())
                .or_insert_with(|| Arc::new(AtomicU64::new(0))),
        );
        let next = counter.fetch_add(1, Ordering::AcqRel).saturating_add(1);
        (counter, next)
    }

    pub fn remove_buffer(&self, buffer_id: &str) {
        if let Ok(mut g) = self.senders.lock() {
            g.remove(buffer_id);
        }
        if let Ok(mut g) = self.windows.lock() {
            g.remove(buffer_id);
        }
        if let Ok(mut g) = self.generations.lock()
            && let Some(counter) = g.remove(buffer_id)
        {
            counter.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Schedules cancellable background Tree-sitter parsing and debounced derived viewport pushes
/// (sampled minimap + viewport folds) completely outside the interactive edit lock.
pub fn schedule_derived_and_reparse(
    editors: Arc<EditorSessionStore>,
    hub: Arc<EditorDerivedHub>,
    buffer_id: String,
    immediate: bool,
) {
    let (gen_counter, expected_gen) = hub.bump_generation(&buffer_id);

    // 1. Inspect session once to decide whether async Tree-sitter or derived pushes are needed.
    //    For Extreme / 50 MB single-line buffers where minimap, folding, and Tree-sitter are all
    //    disabled, return immediately with zero background tasks and zero lock contention.
    let (bg_job, needs_derived) = {
        let Some(handle) = editors.get(&buffer_id) else {
            return;
        };
        let Ok(session) = handle.lock() else {
            return;
        };
        let profile = session.large_file_profile();
        (
            session.prepare_background_parse(),
            !profile.disable_minimap || !profile.disable_folding,
        )
    };

    if let Some(job) = bg_job {
        let editors_ts = Arc::clone(&editors);
        let hub_ts = Arc::clone(&hub);
        let buf_id_ts = buffer_id.clone();
        let gen_ts = Arc::clone(&gen_counter);
        tokio::spawn(async move {
            if !immediate {
                tokio::time::sleep(Duration::from_millis(60)).await;
                if gen_ts.load(Ordering::Acquire) != expected_gen {
                    return;
                }
            }
            let parsed = tokio::task::spawn_blocking(move || {
                let res = parse_rope_snapshot_cancellable(&job);
                (job.expected_generation, job.document_revision, res)
            })
            .await;

            if let Ok((parse_gen, rev, Some((pack, tree)))) = parsed
                && let Some(h) = editors_ts.get(&buf_id_ts)
                && let Ok(mut session) = h.lock()
                && session.install_background_tree(parse_gen, pack, tree)
            {
                let (fl, vr, fc, vc) = hub_ts.window_for(&buf_id_ts);
                let frame = session.viewport_frame(fl, vr, fc, vc);
                hub_ts.send(
                    &buf_id_ts,
                    EditorDerivedEvent::HighlightsRefreshed {
                        buffer_id: buf_id_ts.clone(),
                        document_revision: rev,
                        first_line: frame.first_line,
                        spans: frame.spans,
                    },
                );
            }
        });
    }

    // 2. Debounced derived data push (folds + sampled minimap) only when needed & subscribed.
    if !needs_derived || !hub.has_subscribers(&buffer_id) {
        return;
    }
    tokio::spawn(async move {
        if !immediate {
            tokio::time::sleep(Duration::from_millis(90)).await;
        }
        if gen_counter.load(Ordering::Acquire) != expected_gen {
            return;
        }
        let snapshot = {
            let Some(handle) = editors.get(&buffer_id) else {
                return;
            };
            let Ok(session) = handle.lock() else {
                return;
            };
            (
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
                session.document().revision(),
            )
        };
        let (rope, lang, profile, revision) = snapshot;
        let (first_line, visible_rows, _, _) = hub.window_for(&buffer_id);
        let gen_for_work = Arc::clone(&gen_counter);
        let buf_for_work = buffer_id.clone();
        let hub_for_work = Arc::clone(&hub);

        let _ = tokio::task::spawn_blocking(move || {
            if gen_for_work.load(Ordering::Acquire) != expected_gen {
                return;
            }
            if !profile.disable_minimap {
                let lines = minimap_slice_from_rope(&rope, 600);
                if gen_for_work.load(Ordering::Acquire) != expected_gen {
                    return;
                }
                hub_for_work.send(
                    &buf_for_work,
                    EditorDerivedEvent::MinimapUpdated {
                        buffer_id: buf_for_work.clone(),
                        document_revision: revision,
                        lines,
                    },
                );
            }
            if !profile.disable_folding {
                let folds = if profile.viewport_folds_only {
                    compute_fold_ranges_windowed(&rope, lang, first_line, visible_rows)
                } else {
                    compute_fold_ranges(&rope.to_string(), lang)
                };
                if gen_for_work.load(Ordering::Acquire) != expected_gen {
                    return;
                }
                hub_for_work.send(
                    &buf_for_work,
                    EditorDerivedEvent::FoldsUpdated {
                        buffer_id: buf_for_work.clone(),
                        document_revision: revision,
                        folds,
                    },
                );
            }
        })
        .await;
    });
}

/// Summary DTO matching frontend `BufferSummary`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BufferSummaryDto {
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

/// Copy/Cut selection payload matching frontend `SelectionCopyPayload`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionCopyPayloadDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutSelectionResultDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceAllResultDto {
    pub replaced: usize,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameWindowArgs {
    pub first_line: Option<usize>,
    pub visible_rows: Option<usize>,
    pub first_col: Option<usize>,
    pub visible_cols: Option<usize>,
    pub view_id: Option<String>,
}

impl FrameWindowArgs {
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

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EditorEditRequest {
    InsertText {
        text: String,
    },
    InsertWithAutoClose {
        ch: String,
    },
    InsertNewline,
    DeleteBackward,
    DeleteForward,
    PasteText {
        text: String,
        #[serde(default)]
        whole_line: bool,
    },
    ReplaceRange {
        start: EditorPosition,
        end: EditorPosition,
        text: String,
    },
    ApplyBatchEdits {
        edits: Vec<BatchTextEdit>,
        #[serde(default)]
        primary_index: Option<usize>,
    },
    MoveSelectedText {
        target: EditorPosition,
        #[serde(default)]
        copy_only: bool,
    },
    ReplaceAllText {
        text: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EditorSelectionRequest {
    SetCaret {
        position: EditorPosition,
    },
    AddCaret {
        position: EditorPosition,
    },
    ToggleCaret {
        position: EditorPosition,
    },
    SetSelection {
        anchor: EditorPosition,
        head: EditorPosition,
    },
    SetBlockSelection {
        anchor: EditorPosition,
        head: EditorPosition,
    },
    ClearSecondaryCarets,
    UndoCursor,
    MoveCarets {
        direction: MoveDirection,
        granularity: MoveGranularity,
        #[serde(default)]
        extend: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorationInputDto {
    pub kind: DecorationKind,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub message: Option<String>,
    pub gutter: Option<String>,
    #[serde(default)]
    pub whole_line: bool,
}

fn summarize_session(id: &str, title: &str, session: &EditorSession) -> BufferSummaryDto {
    let path_str = session
        .document()
        .path()
        .map(|p| p.to_string_lossy().into_owned());
    let profile = session.large_file_profile();
    BufferSummaryDto {
        id: id.to_owned(),
        title: title.to_owned(),
        path: path_str,
        language: session.language(),
        dirty: session.is_dirty(),
        line_count: session.line_count(),
        total_bytes: session.document().len_bytes(),
        line_ending: session.line_ending(),
        encoding: session.encoding(),
        indent_style: session.indent_style(),
        read_only: session.is_read_only(),
        truncated: false,
        large_file_warning: profile.banner_message.clone(),
        large_file_profile: profile,
    }
}

fn title_for_path(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn frame_for_window(
    session: &mut EditorSession,
    window: Option<&FrameWindowArgs>,
) -> ViewportFrame {
    let (first_line, visible_rows, first_col, visible_cols, view_id) = match window {
        Some(w) => w.resolve(),
        None => {
            let cur_scroll = session.scroll();
            (
                cur_scroll.top_line.max(1),
                60,
                cur_scroll.left_col,
                240,
                None,
            )
        }
    };
    session.with_view(view_id, |view| {
        view.set_scroll(first_line, first_col);
        view.viewport_frame(first_line, visible_rows, first_col, visible_cols)
    })
}

fn record_window(hub: &EditorDerivedHub, buffer_id: &str, window: Option<&FrameWindowArgs>) {
    if let Some(w) = window {
        let (fl, vr, fc, vc, _) = w.resolve();
        hub.update_window(buffer_id, fl, vr, fc, vc);
    }
}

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

fn open_standalone_session_with_editorconfig(
    file_path: &std::path::Path,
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
                let path = session.document().path().map(PathBuf::from);
                let lang = session.language();
                let mut doc = Document::from_text(&text);
                if let Some(p) = path {
                    doc = doc.with_path(p);
                }
                let mut fresh = EditorSession::from_document(doc);
                fresh.set_language(lang);
                *session = fresh;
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

#[tauri::command]
pub async fn editor_set_read_only(
    buffer_id: String,
    read_only: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.reopen_with_encoding(encoding)?;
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
    state: State<'_, StandaloneBridgeState>,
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
    state: State<'_, StandaloneBridgeState>,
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
    state: State<'_, StandaloneBridgeState>,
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_language(language);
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
    state: State<'_, StandaloneBridgeState>,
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
    state: State<'_, StandaloneBridgeState>,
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

#[tauri::command]
pub async fn editor_get_minimap_slice(
    buffer_id: String,
    max_samples: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<String>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let rope =
            editors.with_session(&buffer_id, |session| Ok(session.document().rope().clone()))?;
        Ok(minimap_slice_from_rope(&rope, max_samples.unwrap_or(280)))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_viewport_brackets(
    buffer_id: String,
    first_line: usize,
    visible_rows: usize,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<BracketColorSpan>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.viewport_bracket_colors(first_line, visible_rows))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_complete_words(
    buffer_id: String,
    prefix: String,
    limit: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<String>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let items = complete_words(session.document(), &prefix, limit.unwrap_or(16));
            Ok(items.into_iter().map(|i| i.label).collect())
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_buffer_outline(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<SymbolNode>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let (rope, lang, profile) = editors.with_session(&buffer_id, |session| {
            Ok((
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
            ))
        })?;
        if profile.disable_treesitter {
            return Ok(Vec::new());
        }
        Ok(extract_structure_outline(&rope.to_string(), lang))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_buffer_folds(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<FoldRange>> {
    let editors = Arc::clone(&state.editors);
    let (first_line, visible_rows, _, _) = state.derived_hub.window_for(&buffer_id);
    tokio::task::spawn_blocking(move || {
        let (rope, lang, profile) = editors.with_session(&buffer_id, |session| {
            Ok((
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
            ))
        })?;
        if profile.disable_folding {
            return Ok(Vec::new());
        }
        if profile.viewport_folds_only {
            return Ok(compute_fold_ranges_windowed(
                &rope,
                lang,
                first_line,
                visible_rows,
            ));
        }
        Ok(compute_fold_ranges(&rope.to_string(), lang))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_buffer_sticky_lines(
    buffer_id: String,
    top_line: usize,
    max_sticky: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<StickyLine>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let (rope, lang, line_count, profile) = editors.with_session(&buffer_id, |session| {
            Ok((
                session.document().rope().clone(),
                session.language(),
                session.line_count(),
                session.large_file_profile(),
            ))
        })?;
        if line_count > 25_000 || profile.disable_treesitter {
            return Ok(Vec::new());
        }
        let tree = parse_syntax_tree(&rope.to_string(), lang);
        Ok(compute_sticky_lines(
            &tree,
            top_line,
            max_sticky.unwrap_or(5),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_outline(text: String, language: LanguageId) -> DcResult<Vec<SymbolNode>> {
    tokio::task::spawn_blocking(move || extract_structure_outline(&text, language))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_folds(text: String, language: LanguageId) -> DcResult<Vec<FoldRange>> {
    tokio::task::spawn_blocking(move || compute_fold_ranges(&text, language))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_sticky_lines(
    text: String,
    language: LanguageId,
    top_line: usize,
    max_sticky: Option<usize>,
) -> DcResult<Vec<StickyLine>> {
    tokio::task::spawn_blocking(move || {
        let tree = parse_syntax_tree(&text, language);
        compute_sticky_lines(&tree, top_line, max_sticky.unwrap_or(5))
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_enclosing_block(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    position: EditorPosition,
) -> DcResult<Option<EnclosingBlockRange>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.enclosing_block_at(position))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_recent_edits(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    limit: Option<usize>,
) -> DcResult<Vec<RecentEditEntry>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.recent_edits(limit.unwrap_or(8)))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_vim_set_enabled(
    buffer_id: String,
    enabled: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_vim_enabled(enabled);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_vim_key(
    buffer_id: String,
    input: VimKeyInput,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VimKeyResponse> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let buf_id_for_sched = buffer_id.clone();

    let (response, mutated) = tokio::task::spawn_blocking(move || {
        let (first_line, visible_rows, first_col, visible_cols, view_id) = match window.as_ref() {
            Some(win) => win.resolve(),
            None => (1, 60, 0, 240, None),
        };

        editors.with_session(&buffer_id, |session| {
            let before_rev = session.document().revision();
            let resp = session.with_view(view_id, |s| {
                s.handle_vim_key(&input, first_line, visible_rows, first_col, visible_cols)
            });
            let did_mutate = session.document().revision() != before_rev;
            Ok((resp, did_mutate))
        })
    })
    .await
    .map_err(join_err)??;

    if mutated {
        schedule_derived_and_reparse(
            Arc::clone(&state.editors),
            derived_hub,
            buf_id_for_sched,
            false,
        );
    }
    Ok(response)
}

#[tauri::command]
pub async fn editor_check_spelling(
    buffer_id: String,
    first_line: usize,
    last_line: usize,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<SpellIssue>> {
    let editors = Arc::clone(&state.editors);
    let cfg_dir = default_config_dir();
    tokio::task::spawn_blocking(move || {
        let user_words = load_user_spell_dictionary(&cfg_dir).unwrap_or_default();
        editors.with_session(&buffer_id, |session| {
            Ok(check_session_spelling(
                session,
                first_line,
                last_line,
                &user_words,
                session.ignored_spell_words(),
            ))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_add_word(word: String) -> DcResult<Vec<String>> {
    let cfg_dir = default_config_dir();
    tokio::task::spawn_blocking(move || add_user_spell_word(&cfg_dir, &word))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_ignore_word(
    buffer_id: String,
    word: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<bool> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.ignore_spell_word(&word);
            Ok(true)
        })
    })
    .await
    .map_err(join_err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn standalone_derived_hub_20x_resubscribe_and_unsubscribe_leaves_zero_leaked_tasks() {
        let hub = EditorDerivedHub::default();
        let mut last_sub = 0_u64;
        for i in 0..20_usize {
            let buf_id = format!("buf-{i}");
            last_sub = hub.spawn_relay("primary", &buf_id, |_| true);
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(hub.active_relay_count(), 1);

        assert!(hub.unsubscribe_pane("primary", Some(last_sub)));
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(hub.active_relay_count(), 0);
    }

    #[tokio::test]
    async fn standalone_derived_hub_stale_unsubscribe_from_tab_a_does_not_cancel_tab_b() {
        let hub = EditorDerivedHub::default();
        let received_b = Arc::new(AtomicUsize::new(0));
        let recv_b_clone = Arc::clone(&received_b);

        let sub_a = hub.spawn_relay("primary", "buf-a", |_| true);
        let sub_b = hub.spawn_relay("primary", "buf-b", move |_| {
            recv_b_clone.fetch_add(1, Ordering::AcqRel);
            true
        });
        assert_ne!(sub_a, sub_b);
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(hub.active_relay_count(), 1);

        assert!(!hub.unsubscribe_pane("primary", Some(sub_a)));
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(hub.active_relay_count(), 1);

        hub.send(
            "buf-b",
            EditorDerivedEvent::MinimapUpdated {
                buffer_id: "buf-b".to_owned(),
                document_revision: 1,
                lines: vec!["line 1".to_owned()],
            },
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(received_b.load(Ordering::Acquire), 1);

        assert!(hub.unsubscribe_pane("primary", Some(sub_b)));
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(hub.active_relay_count(), 0);
    }

    #[test]
    fn standalone_editor_open_file_respects_detect_editor_config_flag() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join(".editorconfig"),
            "root = true\n\n[*.txt]\nindent_style = tab\ntab_width = 8\n",
        )
        .expect("write .editorconfig");
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "\thello\n").expect("write notes.txt");

        let enabled = open_standalone_session_with_editorconfig(&file, None, true).expect("open");
        assert_eq!(enabled.tab_size(), 8);
        assert!(enabled.indent_style().use_tabs);

        let disabled =
            open_standalone_session_with_editorconfig(&file, None, false).expect("open disabled");
        assert_ne!(disabled.tab_size(), 8);
        assert!(!disabled.indent_style().use_tabs);
    }
}
