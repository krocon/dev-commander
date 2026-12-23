use dc_core::{DcError, DcErrorCode};
use dc_editor_core::{
    BatchTextEdit, DecorationKind, EditorDerivedEvent, EditorPosition, EditorSession,
    EditorSessionStore, EncodingKind, IndentStyle, LanguageId, LargeFileProfile, LineEnding,
    MoveDirection, MoveGranularity, ViewportFrame, compute_fold_ranges,
    compute_fold_ranges_windowed, minimap_slice_from_rope, parse_rope_snapshot_cancellable,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

pub(super) fn lock_err() -> DcError {
    DcError::new(DcErrorCode::Internal, "editor state lock poisoned")
}

/// RAII drop guard keeping `EditorDerivedHub::active_relay_count` exact even on abort/panic.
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

    /// Spawns a cancellable relay task for `pane_key` -> `buffer_id`, immediately cancelling any
    /// prior relay registered on the same `pane_key` so tab switches never leak tasks or send
    /// duplicate IPC events. Returns a monotonic `subscription_id` for race-safe unsubscription.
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

    /// Explicitly cancels and tears down the active derived relay task on `pane_key`, guarded by
    /// `expected_subscription_id` so a delayed unsubscribe from an older tab never cancels a newer
    /// tab's subscription on the same pane.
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

    /// Number of currently live derived relay tasks (0 once unsubscribed / replaced).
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
/// (sampled minimap + viewport folds) completely outside interactive edit locks.
pub(crate) fn schedule_derived_and_reparse(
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

pub(crate) fn record_window(
    hub: &EditorDerivedHub,
    buffer_id: &str,
    window: Option<&FrameWindowArgs>,
) {
    if let Some(w) = window {
        let (fl, vr, fc, vc, _) = w.resolve();
        hub.update_window(buffer_id, fl, vr, fc, vc);
    }
}

/// Reloads language packs on all currently open editor sessions (called when a language pack is
/// installed, enabled, disabled, or uninstalled via `dc-ext`).
pub(crate) fn reload_all_open_buffer_language_packs(editors: &Arc<EditorSessionStore>) {
    editors.for_each_session(|_, session| {
        session.reload_language_pack();
    });
}

/// Summary DTO matching frontend `BufferSummary`.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionCopyPayloadDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CutSelectionResultDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceAllResultDto {
    pub replaced: usize,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameWindowArgs {
    pub first_line: Option<usize>,
    pub visible_rows: Option<usize>,
    pub first_col: Option<usize>,
    pub visible_cols: Option<usize>,
    pub view_id: Option<String>,
}

impl FrameWindowArgs {
    pub(super) fn resolve(&self) -> (usize, usize, usize, usize, Option<&str>) {
        (
            self.first_line.unwrap_or(1).max(1),
            self.visible_rows.unwrap_or(60).clamp(1, 512),
            self.first_col.unwrap_or(0),
            self.visible_cols.unwrap_or(240).clamp(16, 4096),
            self.view_id.as_deref(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

pub(crate) fn summarize_session(
    id: &str,
    title: &str,
    session: &EditorSession,
) -> BufferSummaryDto {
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

pub(crate) fn title_for_path(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(crate) fn frame_for_window(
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
