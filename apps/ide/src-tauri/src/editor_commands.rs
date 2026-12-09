//! Thin `async` Tauri IPC command layer for the Rust Rope-backed Super-Editor (`dc-editor-core`).
//!
//! All heavy file I/O, Rope edits, syntax highlighting, folding, search/replace, and multi-caret
//! operations execute inside `crates/dc-editor-core` on `tokio::task::spawn_blocking`, sending
//! only bounded `O(visible_rows * visible_cols)` `ViewportFrame` snapshots across IPC.

use crate::commands::{BackendState, app_config_dir};
use crate::trust::{is_workspace_trusted, require_trusted_workspace};
use dc_core::{
    DcError, DcErrorCode, DcResult, HistoryAction, LocalHistoryStore, atomic_write_bytes,
    resolve_editorconfig_confined,
};
use dc_editor_core::{
    BatchTextEdit, BracketColorSpan, CompletionCandidate, CompletionCaseSensitivity, Decoration,
    DecorationKind, Document, DocumentMutationEvent, EditorDerivedEvent, EditorPosition,
    EditorSession, EditorSessionStore, EnclosingBlockRange, EncodingKind, ExpectedTypeHint,
    FoldKind, FoldRange, HippieCompletionResult, IndentStyle, LanguageId, LargeFileProfile,
    LineEnding, LiveTemplateEntry, MoveDirection, MoveGranularity, ParsedSnippet,
    PathCompletionItem, RecentEditEntry, ScoredCompletion, SearchMatch, SearchOptions,
    SemanticTokenModifier, SemanticTokenSpan, SemanticTokenType, SnippetContext, SpellIssue,
    StatementCompletionEdit, StickyLine, SymbolNode, ViewportFrame, VimKeyInput, VimKeyResponse,
    add_user_spell_word, analyze_expected_type, check_session_spelling, collect_hippie_candidates,
    complete_current_statement, complete_words, compute_fold_ranges, compute_fold_ranges_windowed,
    compute_sticky_lines, extract_structure_outline, load_user_live_templates,
    load_user_spell_dictionary, minimap_slice_from_rope, parse_rope_snapshot_cancellable,
    parse_snippet, parse_syntax_tree, resolve_path_completions, save_rope_atomic,
    save_user_live_templates, search_rope,
};
use dc_lsp::{
    FileChangeType, LspAppliedWorkspaceEdit, LspDecodedSemanticToken, LspFileEvent,
    LspFoldingRange, LspFoldingRangeKind, LspIncrementalChange, LspOrchestrator, LspSyncMutation,
    LspWorkspaceEdit, ValidatedEditStep, apply_editor_text_edits, file_uri_to_path,
    path_to_file_uri, validate_workspace_edit_steps,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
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

pub(crate) fn lsp_language_id_for(lang: LanguageId, path: Option<&Path>) -> &'static str {
    if let Some(p) = path
        && let Some(ext) = p.extension().and_then(|e| e.to_str())
    {
        match ext.to_ascii_lowercase().as_str() {
            "tsx" => return "typescriptreact",
            "jsx" => return "javascriptreact",
            "vue" => return "vue",
            "scss" => return "scss",
            "less" => return "less",
            "jsonc" => return "jsonc",
            _ => {}
        }
    }
    match lang {
        LanguageId::TypeScript => "typescript",
        LanguageId::JavaScript => "javascript",
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        LanguageId::Java => "java",
        LanguageId::Html => "html",
        LanguageId::Css => "css",
        LanguageId::Json => "json",
        LanguageId::Svelte => "svelte",
        LanguageId::Sql => "sql",
        LanguageId::Xml => "xml",
        LanguageId::Markdown => "markdown",
        LanguageId::Dockerfile => "dockerfile",
        LanguageId::Toml => "toml",
        LanguageId::Yaml => "yaml",
        LanguageId::Http => "http",
        LanguageId::Go => "go",
        LanguageId::C => "c",
        LanguageId::Cpp => "cpp",
        LanguageId::CSharp => "csharp",
        LanguageId::Php => "php",
        LanguageId::Ruby => "ruby",
        LanguageId::Kotlin => "kotlin",
        LanguageId::Swift => "swift",
        LanguageId::Bash => "bash",
        LanguageId::Vue => "vue",
        LanguageId::GraphQl => "graphql",
        LanguageId::Lua => "lua",
        LanguageId::Zig => "zig",
        LanguageId::Hcl => "hcl",
        LanguageId::Protobuf => "protobuf",
        LanguageId::PlainText => "plaintext",
    }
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

fn record_window(hub: &EditorDerivedHub, buffer_id: &str, window: Option<&FrameWindowArgs>) {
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

fn convert_editor_mutations(events: Vec<DocumentMutationEvent>) -> Vec<LspSyncMutation> {
    events
        .into_iter()
        .map(|ev| match ev {
            DocumentMutationEvent::Incremental { changes } => LspSyncMutation::Incremental(
                changes
                    .into_iter()
                    .map(|r| LspIncrementalChange {
                        start_line: r.start_line,
                        start_col: r.start_col,
                        end_line: r.end_line,
                        end_col: r.end_col,
                        start_utf8_col: r.start_utf8_col,
                        end_utf8_col: r.end_utf8_col,
                        start_utf16_col: r.start_utf16_col,
                        end_utf16_col: r.end_utf16_col,
                        new_text: r.new_text,
                    })
                    .collect(),
            ),
            DocumentMutationEvent::FullReset => LspSyncMutation::FullReset,
        })
        .collect()
}

pub(crate) fn sync_session_open_to_lsp(session: &mut EditorSession, lsp: &LspOrchestrator) {
    if session.large_file_profile().disable_lsp_sync {
        let _ = session.drain_pending_changes();
        return;
    }
    let Some(path) = session.document().path().map(Path::to_path_buf) else {
        return;
    };
    let _ = session.drain_pending_changes();
    let uri = path_to_file_uri(&path);
    let lang = lsp_language_id_for(session.language(), Some(&path));
    let _ = lsp.sync_open_document(&uri, lang, session.document().rope().clone());
}

pub(crate) fn sync_session_mutations_to_lsp(session: &mut EditorSession, lsp: &LspOrchestrator) {
    if session.large_file_profile().disable_lsp_sync {
        let _ = session.drain_pending_changes();
        return;
    }
    let Some(path) = session.document().path().map(Path::to_path_buf) else {
        return;
    };
    let mutations = convert_editor_mutations(session.drain_pending_changes());
    if mutations.is_empty() {
        return;
    }
    let uri = path_to_file_uri(&path);
    let lang = lsp_language_id_for(session.language(), Some(&path));
    let _ = lsp.sync_document_mutations(&uri, lang, session.document().rope().clone(), &mutations);
}

pub(crate) fn sync_session_save_to_lsp(session: &mut EditorSession, lsp: &LspOrchestrator) {
    if session.large_file_profile().disable_lsp_sync {
        let _ = session.drain_pending_changes();
        return;
    }
    sync_session_mutations_to_lsp(session, lsp);
    let Some(path) = session.document().path().map(Path::to_path_buf) else {
        return;
    };
    let uri = path_to_file_uri(&path);
    let lang = lsp_language_id_for(session.language(), Some(&path));
    let text = session.text();
    lsp.sync_save_document(&uri, Some(lang), Some(&text));
}

pub(crate) fn sync_session_close_to_lsp(path: Option<&Path>, lsp: &LspOrchestrator) {
    if let Some(p) = path {
        let uri = path_to_file_uri(p);
        lsp.sync_close_document(&uri);
    }
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Flushes any pending Rope mutations from an open `EditorSession` matching `uri` directly into
/// `state.lsp` and guarantees every applicable running server has `didOpen` before a query executes.
pub(crate) fn ensure_uri_synced_from_editors(
    state: &BackendState,
    uri: &str,
) -> Option<&'static str> {
    let target_path = file_uri_to_path(uri);
    let mut detected_lang: Option<&'static str> = None;

    if let Some(ref target) = target_path {
        for (_, handle) in state.editors.snapshot_handles() {
            if let Ok(mut session) = handle.lock()
                && session
                    .document()
                    .path()
                    .is_some_and(|p| paths_match(p, target))
            {
                let lang = lsp_language_id_for(session.language(), Some(target));
                detected_lang = Some(lang);
                if !session.large_file_profile().disable_lsp_sync {
                    sync_session_mutations_to_lsp(&mut session, &state.lsp);
                    if state.lsp.ropes().get_open(uri).is_none() {
                        let _ = state.lsp.sync_open_document(
                            uri,
                            lang,
                            session.document().rope().clone(),
                        );
                    }
                }
                break;
            }
        }
    }

    state.lsp.ensure_document_synced(uri, detected_lang);
    detected_lang
}

/// Installs Rope-decoded LSP semantic tokens onto any open `EditorSession` matching `uri` so
/// subsequent `ViewportFrame` snapshots blend semantic highlighting over syntax spans.
pub(crate) fn install_semantic_tokens_for_uri(
    state: &BackendState,
    uri: &str,
    tokens: &[LspDecodedSemanticToken],
) {
    let Some(target) = file_uri_to_path(uri) else {
        return;
    };
    let converted: Vec<SemanticTokenSpan> = tokens
        .iter()
        .map(|tok| SemanticTokenSpan {
            line: tok.line as usize,
            start_col: tok.start_char as usize,
            length: tok.length as usize,
            token_type: SemanticTokenType::from_lsp_name(&tok.token_type),
            modifiers: tok
                .modifiers
                .iter()
                .filter_map(|m| SemanticTokenModifier::from_lsp_name(m))
                .collect(),
        })
        .collect();

    state.editors.for_each_session(|_, session| {
        if session
            .document()
            .path()
            .is_some_and(|p| paths_match(p, &target))
        {
            session.set_semantic_tokens(converted.clone());
        }
    });
}

/// Installs server-provided LSP folding ranges onto every open `EditorSession` matching `uri` so
/// `editor_toggle_fold`, `hidden_line_set`, and rendered `ViewportFrame` snapshots honor LSP-specific
/// folds (such as `#region` markers and custom `end_line` spans).
pub(crate) fn install_folding_ranges_for_uri(
    state: &BackendState,
    uri: &str,
    ranges: &[LspFoldingRange],
) {
    let Some(target) = file_uri_to_path(uri) else {
        return;
    };
    let converted: Vec<FoldRange> = ranges
        .iter()
        .filter(|r| r.end_line > r.start_line)
        .map(|r| {
            let kind = match r.kind {
                Some(LspFoldingRangeKind::Comment) => FoldKind::Comment,
                Some(LspFoldingRangeKind::Imports) => FoldKind::Imports,
                Some(LspFoldingRangeKind::Region) => FoldKind::Region,
                None => FoldKind::Block,
            };
            let span_lines = r.end_line.saturating_sub(r.start_line);
            let label = r
                .collapsed_text
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| match kind {
                    FoldKind::Comment => format!("/* ... ({span_lines} lines) */"),
                    FoldKind::Imports => format!("imports ({span_lines} lines)"),
                    FoldKind::Region => format!("region ({span_lines} lines)"),
                    _ => format!("... ({span_lines} lines)"),
                });
            FoldRange {
                start_line: r.start_line as usize,
                end_line: r.end_line as usize,
                kind,
                label,
                collapsed: false,
            }
        })
        .collect();

    state.editors.for_each_session(|_, session| {
        if session
            .document()
            .path()
            .is_some_and(|p| paths_match(p, &target))
        {
            session.set_lsp_fold_ranges(converted.clone());
        }
    });
}

/// Applies an LSP [`LspWorkspaceEdit`] in exact `documentChanges` execution order while protecting
/// open dirty `EditorSession` buffers from stale-disk corruption and data loss.
///
/// - **Open dirty buffers (`dirty == true`):** text edits are applied strictly in-memory via
///   `EditorSession::apply_batch_edits` (atomic undo entry + immediate incremental LSP sync),
///   preserving unsaved user edits without overwriting disk or reloading from stale disk content.
/// - **Open clean buffers (`dirty == false`):** text edits are applied via
///   `EditorSession::apply_batch_edits` (undoable + immediate incremental LSP sync) and atomically
///   saved to disk so cross-file refactors remain synchronized on disk.
/// - **Closed files & resource operations (`CreateFile` / `RenameFile` / `DeleteFile`):** executed
///   with strict symlink-safe path confinement, keeping open session paths/LSP sync coherent across
///   renames and deletions.
pub(crate) fn apply_workspace_edit_with_open_buffers(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    editors: &Arc<EditorSessionStore>,
    editor_titles: &Arc<Mutex<HashMap<String, String>>>,
    lsp: &Arc<LspOrchestrator>,
) -> DcResult<LspAppliedWorkspaceEdit> {
    let handles = editors.snapshot_handles();

    // Collect open buffer paths (both raw and canonicalized) so Phase-1 validation sees open files.
    let mut open_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for (_, handle) in &handles {
        if let Ok(session) = handle.lock()
            && let Some(p) = session.document().path()
        {
            open_paths.insert(p.to_path_buf());
            if let Ok(canon) = std::fs::canonicalize(p) {
                open_paths.insert(canon);
            }
        }
    }

    // Phase 1: Validate confinement + virtual preconditions BEFORE mutating any buffer or file!
    let steps = validate_workspace_edit_steps(workspace_root, edit, &open_paths)?;

    // Also pre-check writability of any open buffer targeted by text edits.
    for step in &steps {
        if let ValidatedEditStep::TextEdits { path, .. } = step {
            for (_, handle) in &handles {
                if let Ok(session) = handle.lock()
                    && session
                        .document()
                        .path()
                        .is_some_and(|p| paths_match(p, path))
                {
                    session.enforce_writable()?;
                }
            }
        }
    }

    let mut result = LspAppliedWorkspaceEdit::default();

    // Phase 2: Execute every validated step in exact LSP order.
    for step in steps {
        match step {
            ValidatedEditStep::Create {
                path,
                overwrite,
                ignore_if_exists,
            } => {
                if path.exists() {
                    if ignore_if_exists && !overwrite {
                        continue;
                    }
                    if !overwrite {
                        continue;
                    }
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                }
                atomic_write_bytes(&path, b"")?;
                if overwrite {
                    for (_, handle) in &handles {
                        if let Ok(mut session) = handle.lock()
                            && !session.is_dirty()
                            && session
                                .document()
                                .path()
                                .is_some_and(|p| paths_match(p, &path))
                        {
                            let enc = session.encoding();
                            if session.reopen_with_encoding(enc).is_ok() {
                                sync_session_open_to_lsp(&mut session, lsp);
                            }
                        }
                    }
                }
                result
                    .created_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedEditStep::TextEdits { path, edits, .. } => {
                let matching_handles: Vec<(String, _)> = handles
                    .iter()
                    .filter(|(_, h)| {
                        h.lock().ok().is_some_and(|s| {
                            s.document().path().is_some_and(|p| paths_match(p, &path))
                        })
                    })
                    .map(|(id, h)| (id.clone(), Arc::clone(h)))
                    .collect();

                if !matching_handles.is_empty() {
                    let batch: Vec<BatchTextEdit> = edits
                        .iter()
                        .map(|e| BatchTextEdit {
                            start: EditorPosition::new(
                                e.range.start.line.max(1) as usize,
                                e.range.start.column.max(1) as usize,
                            ),
                            end: EditorPosition::new(
                                e.range.end.line.max(1) as usize,
                                e.range.end.column.max(1) as usize,
                            ),
                            new_text: e.new_text.clone(),
                            utf16_columns: false,
                        })
                        .collect();

                    let mut any_saved_to_disk = false;
                    for (_, handle) in matching_handles {
                        if let Ok(mut session) = handle.lock() {
                            let was_dirty = session.is_dirty();
                            session.apply_batch_edits(&batch, None);
                            sync_session_mutations_to_lsp(&mut session, lsp);
                            if !was_dirty {
                                session.atomic_save(None)?;
                                sync_session_save_to_lsp(&mut session, lsp);
                                any_saved_to_disk = true;
                            }
                        }
                    }
                    result
                        .modified_paths
                        .push(path.to_string_lossy().into_owned());
                    if any_saved_to_disk {
                        result.watched_file_events.push(LspFileEvent {
                            uri: path_to_file_uri(&path),
                            change_type: FileChangeType::Changed,
                        });
                    }
                } else {
                    let original = if path.is_file() {
                        std::fs::read_to_string(&path)
                            .map_err(|err| DcError::from_io(err, &path))?
                    } else {
                        return Err(DcError::with_path(
                            DcErrorCode::NotFound,
                            "Target file for LSP text edit does not exist",
                            &path,
                        ));
                    };
                    let updated = apply_editor_text_edits(&original, &edits);
                    atomic_write_bytes(&path, updated.as_bytes())?;
                    result
                        .modified_paths
                        .push(path.to_string_lossy().into_owned());
                    result.watched_file_events.push(LspFileEvent {
                        uri: path_to_file_uri(&path),
                        change_type: FileChangeType::Changed,
                    });
                }
            }
            ValidatedEditStep::Rename {
                old_path,
                new_path,
                overwrite,
                ignore_if_exists,
            } => {
                if new_path.exists() {
                    if ignore_if_exists && !overwrite {
                        continue;
                    }
                    if overwrite {
                        if new_path.is_dir() {
                            std::fs::remove_dir_all(&new_path)
                                .map_err(|err| DcError::from_io(err, &new_path))?;
                        } else {
                            std::fs::remove_file(&new_path)
                                .map_err(|err| DcError::from_io(err, &new_path))?;
                        }
                    }
                }
                if let Some(parent) = new_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                }
                let old_uri = path_to_file_uri(&old_path);
                let matching_sessions: Vec<(String, String, _)> = handles
                    .iter()
                    .filter_map(|(id, h)| {
                        let s = h.lock().ok()?;
                        let doc_path = s.document().path()?;
                        if paths_match(doc_path, &old_path) {
                            Some((id.clone(), path_to_file_uri(doc_path), Arc::clone(h)))
                        } else {
                            None
                        }
                    })
                    .collect();
                if old_path.exists() {
                    std::fs::rename(&old_path, &new_path)
                        .map_err(|err| DcError::from_io(err, &old_path))?;
                }
                for (id, session_old_uri, handle) in matching_sessions {
                    if let Ok(mut session) = handle.lock() {
                        lsp.sync_close_document(&session_old_uri);
                        if session_old_uri != old_uri {
                            lsp.sync_close_document(&old_uri);
                        }
                        session.rename_path(new_path.clone());
                        if let Ok(mut titles_guard) = editor_titles.lock() {
                            titles_guard.insert(id, title_for_path(&new_path));
                        }
                        sync_session_open_to_lsp(&mut session, lsp);
                    }
                }
                result.renamed_paths.push((
                    old_path.to_string_lossy().into_owned(),
                    new_path.to_string_lossy().into_owned(),
                ));
                result.watched_file_events.push(LspFileEvent {
                    uri: old_uri,
                    change_type: FileChangeType::Deleted,
                });
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&new_path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedEditStep::Delete {
                path,
                recursive,
                ignore_if_not_exists,
            } => {
                if !path.exists() {
                    if ignore_if_not_exists {
                        continue;
                    }
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Target path for LSP DeleteFile does not exist",
                        &path,
                    ));
                }
                let deleted_uri = path_to_file_uri(&path);
                let matching_uris: Vec<String> = handles
                    .iter()
                    .filter_map(|(_, h)| {
                        let s = h.lock().ok()?;
                        let doc_path = s.document().path()?;
                        if paths_match(doc_path, &path) {
                            Some(path_to_file_uri(doc_path))
                        } else {
                            None
                        }
                    })
                    .collect();
                if path.is_dir() {
                    if recursive {
                        std::fs::remove_dir_all(&path)
                            .map_err(|err| DcError::from_io(err, &path))?;
                    } else {
                        std::fs::remove_dir(&path).map_err(|err| DcError::from_io(err, &path))?;
                    }
                } else {
                    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
                }
                if !matching_uris.is_empty() {
                    for session_uri in matching_uris {
                        lsp.sync_close_document(&session_uri);
                    }
                    lsp.sync_close_document(&deleted_uri);
                }
                result
                    .deleted_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: deleted_uri,
                    change_type: FileChangeType::Deleted,
                });
            }
        }
    }

    Ok(result)
}

/// Summary DTO matching frontend `BufferSummary`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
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

#[tauri::command]
pub async fn editor_subscribe_derived(
    buffer_id: String,
    window: Option<FrameWindowArgs>,
    channel: Channel<EditorDerivedEvent>,
    state: State<'_, BackendState>,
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

fn open_session_with_editorconfig(
    file_path: &std::path::Path,
    initial_text: Option<String>,
    workspace_root: Option<&std::path::Path>,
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
    Ok(summary)
}

#[tauri::command]
pub async fn editor_close_buffer(
    buffer_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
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
    Ok(())
}

#[tauri::command]
pub async fn editor_reload_buffer(
    buffer_id: String,
    disk_text: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<BufferSummaryDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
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
            sync_session_open_to_lsp(session, &lsp);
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
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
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
        let summary = editors.with_session(&buffer_id, |session| {
            session.on_snapshot_saved(check_path.clone(), revision);
            if path_changed {
                if let Some(old_p) = old_path.as_deref() {
                    lsp.sync_close_document(&path_to_file_uri(old_p));
                }
                sync_session_open_to_lsp(session, &lsp);
            } else {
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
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
            sync_session_mutations_to_lsp(session, &lsp);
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
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| view.run_named_operation(&operation))?;
            sync_session_mutations_to_lsp(session, &lsp);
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
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| {
                let _ = view.undo();
            });
            sync_session_mutations_to_lsp(session, &lsp);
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
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            session.with_view(view_id, |view| {
                let _ = view.redo();
            });
            sync_session_mutations_to_lsp(session, &lsp);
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
) -> DcResult<CutSelectionResultDto> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    record_window(&derived_hub, &buffer_id, window.as_ref());
    let buf_id_for_sched = buffer_id.clone();

    let res = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.enforce_writable()?;
            let view_id = window.as_ref().and_then(|w| w.view_id.as_deref());
            let (segments, whole_line) =
                session.with_view(view_id, |view| view.cut_selection_or_lines());
            sync_session_mutations_to_lsp(session, &lsp);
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
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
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
                sync_session_mutations_to_lsp(session, &lsp);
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

#[tauri::command]
pub async fn editor_get_minimap_slice(
    buffer_id: String,
    max_samples: Option<usize>,
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
pub async fn editor_rank_completions(
    language: String,
    prefix: String,
    candidates: Vec<CompletionCandidate>,
    case_sensitivity: Option<CompletionCaseSensitivity>,
    filter_non_matching: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ScoredCompletion>> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let guard = frecency.lock().map_err(|_| lock_err())?;
        Ok(guard.rank_candidates_with_options(
            &language,
            &prefix,
            &candidates,
            case_sensitivity.unwrap_or_default(),
            filter_non_matching.unwrap_or(true),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_record_completion_selection(
    language: String,
    symbol: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let snapshot = {
            let mut guard = frecency.lock().map_err(|_| lock_err())?;
            guard.record_selection(&language, &symbol);
            guard.clone()
        };
        let dir = app_config_dir();
        let _ = snapshot.save_to_dir(&dir);
        Ok(())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_reset_completion_frecency(state: State<'_, BackendState>) -> DcResult<()> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let snapshot = {
            let mut guard = frecency.lock().map_err(|_| lock_err())?;
            guard.clear();
            guard.clone()
        };
        let dir = app_config_dir();
        let _ = snapshot.save_to_dir(&dir);
        Ok(())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_parse_snippet(
    body: String,
    context: SnippetContext,
    indent_style: Option<IndentStyle>,
) -> DcResult<ParsedSnippet> {
    tokio::task::spawn_blocking(move || {
        Ok(parse_snippet(
            &body,
            &context,
            indent_style.unwrap_or_default(),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_load_live_templates() -> DcResult<Vec<LiveTemplateEntry>> {
    tokio::task::spawn_blocking(move || {
        let dir = app_config_dir();
        Ok(load_user_live_templates(&dir))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_save_live_templates(templates: Vec<LiveTemplateEntry>) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let dir = app_config_dir();
        save_user_live_templates(&dir, &templates)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_expected_type(
    text: String,
    language: LanguageId,
    position: EditorPosition,
) -> DcResult<ExpectedTypeHint> {
    tokio::task::spawn_blocking(move || Ok(analyze_expected_type(&text, language, position)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_complete_statement(
    text: String,
    language: LanguageId,
    position: EditorPosition,
    indent_style: Option<IndentStyle>,
) -> DcResult<StatementCompletionEdit> {
    tokio::task::spawn_blocking(move || {
        Ok(complete_current_statement(
            &text,
            language,
            position,
            indent_style.unwrap_or_default(),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_hippie_candidates(
    text: String,
    position: EditorPosition,
    other_buffers: Option<Vec<(String, String)>>,
    max_candidates: Option<usize>,
) -> DcResult<HippieCompletionResult> {
    tokio::task::spawn_blocking(move || {
        let others = other_buffers.unwrap_or_default();
        Ok(collect_hippie_candidates(
            &text,
            position,
            &others,
            max_candidates.unwrap_or(64),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_path_completions(
    workspace_root: String,
    file_path: String,
    text: String,
    language: LanguageId,
    position: EditorPosition,
) -> DcResult<Vec<PathCompletionItem>> {
    tokio::task::spawn_blocking(move || {
        resolve_path_completions(
            &PathBuf::from(&workspace_root),
            &PathBuf::from(&file_path),
            &text,
            language,
            position,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_enclosing_block(
    buffer_id: String,
    position: EditorPosition,
    state: State<'_, BackendState>,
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
    buffer_id: String,
    limit: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<RecentEditEntry>> {
    let editors = Arc::clone(&state.editors);
    let max_items = limit.unwrap_or(8).clamp(1, 16);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| Ok(session.recent_edits(max_items)))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_vim_set_enabled(
    buffer_id: String,
    enabled: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
) -> DcResult<VimKeyResponse> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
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
            let after_rev = session.document().revision();
            let did_mutate = after_rev != before_rev;
            if did_mutate {
                sync_session_mutations_to_lsp(session, &lsp);
            }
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
    state: State<'_, BackendState>,
) -> DcResult<Vec<SpellIssue>> {
    let editors = Arc::clone(&state.editors);
    let cfg_dir = app_config_dir();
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
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || add_user_spell_word(&cfg_dir, &word))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_ignore_word(
    buffer_id: String,
    word: String,
    state: State<'_, BackendState>,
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

    #[test]
    fn deserializes_camel_case_edit_and_selection_requests() {
        let paste: EditorEditRequest =
            serde_json::from_str(r#"{"kind":"pasteText","text":"hello","wholeLine":true}"#)
                .expect("deserialize pasteText");
        assert!(matches!(
            paste,
            EditorEditRequest::PasteText {
                ref text,
                whole_line: true
            } if text == "hello"
        ));

        let mv: EditorEditRequest = serde_json::from_str(
            r#"{"kind":"moveSelectedText","target":{"line":2,"column":3},"copyOnly":true}"#,
        )
        .expect("deserialize moveSelectedText");
        assert!(matches!(
            mv,
            EditorEditRequest::MoveSelectedText {
                copy_only: true,
                ..
            }
        ));

        let nav: EditorSelectionRequest = serde_json::from_str(
            r#"{"kind":"moveCarets","direction":"right","granularity":"word","extend":true}"#,
        )
        .expect("deserialize moveCarets");
        assert!(matches!(
            nav,
            EditorSelectionRequest::MoveCarets {
                direction: MoveDirection::Right,
                granularity: MoveGranularity::Word,
                extend: true
            }
        ));
    }

    #[test]
    fn frame_for_window_respects_primary_and_secondary_views_and_folds() {
        let text = "fn main() {\n    let a = 1;\n    let b = 2;\n}\nfn tail() {}\n";
        let mut session = EditorSession::from_text(text);
        session.set_language(LanguageId::Rust);

        let sec_window = FrameWindowArgs {
            first_line: Some(1),
            visible_rows: Some(4),
            first_col: Some(0),
            visible_cols: Some(120),
            view_id: Some("secondary".to_string()),
        };
        session.with_view(Some("secondary"), |v| {
            v.set_caret(EditorPosition::new(5, 4));
        });
        let primary_frame = frame_for_window(&mut session, None);
        let secondary_frame = frame_for_window(&mut session, Some(&sec_window));
        assert_eq!(primary_frame.caret, EditorPosition::new(1, 1));
        assert_eq!(secondary_frame.caret, EditorPosition::new(5, 4));

        assert!(session.toggle_fold(1));
        let folded_frame = frame_for_window(
            &mut session,
            Some(&FrameWindowArgs {
                first_line: Some(1),
                visible_rows: Some(3),
                first_col: Some(0),
                visible_cols: Some(120),
                view_id: None,
            }),
        );
        assert_eq!(folded_frame.folded_line_starts, vec![1]);
        assert!(folded_frame.lines.iter().any(|l| l.line_number == 5));
    }

    #[tokio::test]
    async fn derived_hub_20x_resubscribe_and_unsubscribe_leaves_zero_leaked_tasks() {
        let hub = EditorDerivedHub::default();
        let mut last_sub = 0_u64;
        for i in 0..20_usize {
            let buf_id = format!("buf-{i}");
            last_sub = hub.spawn_relay("primary", &buf_id, |_| true);
            tokio::task::yield_now().await;
        }
        // Only the latest subscription on "primary" may remain alive after 20 rapid tab switches.
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            hub.active_relay_count(),
            1,
            "replacing subscription on same pane must immediately cancel all 19 prior relay tasks"
        );

        assert!(hub.unsubscribe_pane("primary", Some(last_sub)));
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            hub.active_relay_count(),
            0,
            "explicit unsubscribe must leave exactly 0 active relay tasks"
        );
    }

    #[tokio::test]
    async fn derived_hub_stale_unsubscribe_from_tab_a_does_not_cancel_tab_b() {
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

        // Delayed unsubscribe from Tab A must NOT cancel Tab B's live relay!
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

        // Matching unsubscribe for Tab B cleanly tears down the relay.
        assert!(hub.unsubscribe_pane("primary", Some(sub_b)));
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert_eq!(hub.active_relay_count(), 0);
    }

    #[test]
    fn ide_editor_open_file_respects_detect_editor_config_flag() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join(".editorconfig"),
            "root = true\n\n[*.txt]\nindent_style = tab\ntab_width = 8\n",
        )
        .expect("write .editorconfig");
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "\thello\n").expect("write notes.txt");

        let enabled = open_session_with_editorconfig(&file, None, Some(dir.path()), true)
            .expect("open with editorconfig");
        assert_eq!(enabled.tab_size(), 8);
        assert!(enabled.indent_style().use_tabs);

        let disabled = open_session_with_editorconfig(&file, None, Some(dir.path()), false)
            .expect("open without editorconfig");
        assert_ne!(disabled.tab_size(), 8);
        assert!(!disabled.indent_style().use_tabs);
    }
}
