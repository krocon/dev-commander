//! Editor session state: multi-caret, block selection, virtual space, grapheme layout,
//! and bounded `O(visible_rows * visible_cols)` viewport frame rendering.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/editor/layout.rs`, `model.rs`, `mod.rs`).

use crate::brackets::{
    BracketColorSpan, MatchingBracketPair, compute_bracket_color_spans,
    compute_viewport_brackets_and_match,
};
use crate::deco::{Bias, DecorationStore, EditMap, FrameDecoration};
use crate::document::{
    CoalesceKind, Document, DocumentMutationEvent, EditDelta, EditorPosition, EncodingKind,
    LineEnding, RecentEditEntry,
};
use crate::extras::{
    FrameColorSwatch, detect_runnable_script, extract_css_colors, toggle_block_comment,
    toggle_line_comment,
};
use crate::folding::{FoldRange, compute_fold_ranges};
use crate::highlight::{HighlightSpan, Highlighter, LanguageId, TokenKind};
use crate::language_pack::{
    CompiledLanguagePack, LanguageEditorConfig, detect_language_pack_id_for_path,
    editor_config_for_pack, extract_folds_with_pack_query, highlight_line_with_pack_query,
    language_id_for_pack_id, pack_id_for_language_id,
};
use crate::postfix::expand_postfix;
use crate::read_only_encoding::{
    LargeFileProfile, ReadOnlyReason, SYNC_TREESITTER_MAX_BYTES, detect_read_only_reason,
    evaluate_large_file_profile,
};
use crate::semantic::{
    SemanticTokenModifier, SemanticTokenSpan, SemanticTokenType, merge_semantic_over_syntax,
};
use crate::text_safety::{TextSafetyFinding, line_has_rtl, scan_line_text_safety};
use crate::treesitter::{
    BackgroundParseJob, EnclosingBlockRange, IncrementalTsState, ts_compute_bracket_color_spans,
    ts_enclosing_block, ts_highlight_line,
};
use crate::vim::{VimKeyInput, VimKeyResponse, VimState, VimStatusDto, process_vim_key};
use crate::vscode_ops::CaseTransformKind;
use dc_core::{DcError, DcErrorCode, DcResult, EditorConfigProps};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_FULL_LINE_LEX_CHARS: usize = 4096;
const MAX_CURSOR_HISTORY: usize = 64;

/// Caret with optional selection (`anchor != head`) and optional virtual column past line end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Caret {
    pub anchor: EditorPosition,
    pub head: EditorPosition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub virtual_col: Option<usize>,
}

impl Caret {
    pub const fn at(pos: EditorPosition) -> Self {
        Self {
            anchor: pos,
            head: pos,
            virtual_col: None,
        }
    }

    pub const fn selection(anchor: EditorPosition, head: EditorPosition) -> Self {
        Self {
            anchor,
            head,
            virtual_col: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn ordered(&self) -> (EditorPosition, EditorPosition) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn char_range(&self, doc: &Document) -> (usize, usize) {
        let (start, end) = self.ordered();
        (doc.pos_to_char(start), doc.pos_to_char(end))
    }
}

/// Single replacement edit inside an atomic multi-edit transaction (e.g. completion + auto-import).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTextEdit {
    pub start: EditorPosition,
    pub end: EditorPosition,
    pub new_text: String,
    /// When `true`, `start.column` and `end.column` are 1-based UTF-16 code-unit columns (LSP coordinates).
    #[serde(default)]
    pub utf16_columns: bool,
}

/// Indentation settings for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IndentStyle {
    pub use_tabs: bool,
    pub size: u8,
}

impl Default for IndentStyle {
    fn default() -> Self {
        Self {
            use_tabs: false,
            size: 2,
        }
    }
}

impl IndentStyle {
    pub const fn default_for_language(language: LanguageId) -> Self {
        match language {
            LanguageId::Java | LanguageId::Python => Self {
                use_tabs: false,
                size: 4,
            },
            _ => Self {
                use_tabs: false,
                size: 2,
            },
        }
    }

    pub fn unit_str(self) -> String {
        if self.use_tabs {
            "\t".to_owned()
        } else {
            " ".repeat(usize::from(self.size.max(1)))
        }
    }
}

fn indent_style_for_pack_or_language(pack_id: Option<&str>, language: LanguageId) -> IndentStyle {
    if let Some(id) = pack_id
        && let Some(cfg) = editor_config_for_pack(id)
        && (cfg.use_tabs || cfg.tab_size != 2 || cfg.line_comment.is_some())
    {
        return IndentStyle {
            use_tabs: cfg.use_tabs,
            size: cfg.tab_size.clamp(1, 16) as u8,
        };
    }
    IndentStyle::default_for_language(language)
}

/// Current viewport scroll origin (1-based top line, 0-based left column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrollOffset {
    pub top_line: usize,
    pub left_col: usize,
}

impl Default for ScrollOffset {
    fn default() -> Self {
        Self {
            top_line: 1,
            left_col: 0,
        }
    }
}

/// Single visible line inside a `ViewportFrame`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FrameLine {
    pub line_number: usize,
    pub text: String,
    pub display_width: usize,
    /// Full Unicode scalar length of this line (independent of horizontal viewport clipping).
    #[serde(default)]
    pub raw_length: usize,
    /// `true` when the visible line contains strong right-to-left script characters (Arabic/Hebrew).
    #[serde(default)]
    pub has_rtl: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub runnable_script: Option<String>,
}

/// Highlight span inside a [`ViewportFrame`], combining baseline syntax highlighting with
/// optional LSP semantic token overlays (`--syn-sem-*` and `.syn-mod-*`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FrameSpan {
    pub start_col: usize,
    pub end_col: usize,
    pub token_kind: TokenKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_type: Option<SemanticTokenType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub semantic_modifiers: Vec<SemanticTokenModifier>,
}

impl FrameSpan {
    pub fn from_syntax(span: HighlightSpan) -> Self {
        Self {
            start_col: span.start_col,
            end_col: span.end_col,
            token_kind: span.token_kind,
            semantic_type: None,
            semantic_modifiers: Vec::new(),
        }
    }
}

/// Bounded viewport snapshot sent across IPC.
///
/// Payload size is strictly proportional to `visible_rows * visible_cols`, independent of file size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ViewportFrame {
    pub total_lines: usize,
    #[serde(default)]
    pub total_bytes: usize,
    #[serde(default)]
    pub total_visible_lines: usize,
    #[serde(default)]
    pub max_line_cols: usize,
    pub first_line: usize,
    pub first_col: usize,
    pub line_ending: LineEnding,
    pub encoding: EncodingKind,
    pub dirty: bool,
    #[serde(default)]
    pub document_revision: u64,
    #[serde(default)]
    pub read_only: bool,
    pub language: LanguageId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub language_pack_id: Option<String>,
    pub indent_style: IndentStyle,
    /// Visual tab-stop width in columns (`1..=16`, default from `indent_style.size` or `.editorconfig` `tab_width`).
    #[serde(default = "default_tab_size")]
    pub tab_size: u8,
    /// Primary caret head position (kept for direct status bar & backwards compatibility).
    pub caret: EditorPosition,
    pub carets: Vec<Caret>,
    pub lines: Vec<FrameLine>,
    /// Highlight spans aligned 1:1 with `lines` (syntax + merged LSP semantic tokens).
    pub spans: Vec<Vec<FrameSpan>>,
    pub decorations: Vec<FrameDecoration>,
    pub colors: Vec<FrameColorSwatch>,
    #[serde(default)]
    pub folded_line_starts: Vec<usize>,
    /// Matching bracket pair at/adjacent to the primary caret (0 follow-up IPCs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub matching_bracket: Option<MatchingBracketPair>,
    /// Colorized bracket spans strictly for the visible viewport lines (0 follow-up IPCs).
    #[serde(default)]
    pub viewport_brackets: Vec<BracketColorSpan>,
    /// Rust-authoritative graded large-file degradation profile.
    #[serde(default)]
    pub large_file_profile: LargeFileProfile,
    /// Trojan-Source Bidi controls, invisible chars, and mixed-script homoglyphs in visible lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_safety_findings: Vec<TextSafetyFinding>,
    /// Active Vim modal status when Vim mode is enabled on this session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub vim_state: Option<VimStatusDto>,
}

const fn default_tab_size() -> u8 {
    2
}

/// Incremental derived viewport data pushed asynchronously from Rust over `tauri::ipc::Channel`
/// (eliminates post-keystroke polling for folds, minimap, and async Tree-sitter highlights).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EditorDerivedEvent {
    FoldsUpdated {
        buffer_id: String,
        document_revision: u64,
        folds: Vec<FoldRange>,
    },
    MinimapUpdated {
        buffer_id: String,
        document_revision: u64,
        lines: Vec<String>,
    },
    HighlightsRefreshed {
        buffer_id: String,
        document_revision: u64,
        first_line: usize,
        spans: Vec<Vec<FrameSpan>>,
    },
}

/// Samples up to `max_samples` evenly spaced line prefixes across any `Rope` snapshot in
/// `O(max_samples)` without holding a session lock.
pub fn minimap_slice_from_rope(rope: &ropey::Rope, max_samples: usize) -> Vec<String> {
    let total = rope.len_lines().max(1);
    let cap = max_samples.clamp(1, 1024);
    let read_prefix = |idx: usize| -> String {
        if idx >= rope.len_lines() {
            return String::new();
        }
        let line = rope.line(idx);
        let mut len = line.len_chars();
        while len > 0 {
            let ch = line.char(len - 1);
            if ch == '\n' || ch == '\r' {
                len -= 1;
            } else {
                break;
            }
        }
        let take = len.min(120);
        line.slice(0..take).to_string()
    };
    if total <= cap {
        return (0..total).map(read_prefix).collect();
    }
    let mut out = Vec::with_capacity(cap);
    for i in 0..cap {
        let idx = ((i * (total - 1)) / (cap - 1)).min(total - 1);
        out.push(read_prefix(idx));
    }
    out
}

/// Computes terminal/monospace display column width of `text` using Unicode grapheme clusters
/// and tab-stop expansion at `tab_size` columns starting from `start_visual_col`.
pub fn grapheme_display_width_with_tab(
    text: &str,
    start_visual_col: usize,
    tab_size: usize,
) -> usize {
    let step = tab_size.max(1);
    let mut col = start_visual_col;
    for g in text.graphemes(true) {
        if g == "\t" {
            col += step - (col % step);
        } else {
            col += g.width();
        }
    }
    col.saturating_sub(start_visual_col)
}

/// Computes terminal/monospace display column width of `text` using Unicode grapheme clusters
/// (defaults to 4-column tab stops for backwards compatibility; use
/// [`grapheme_display_width_with_tab`] for session-configured tab width).
pub fn grapheme_display_width(text: &str) -> usize {
    grapheme_display_width_with_tab(text, 0, 4)
}

/// Advances 1-based scalar column `col_1based` to the next grapheme boundary within `line`.
pub fn next_grapheme_col(line: &str, col_1based: usize) -> usize {
    let target_offset = col_1based.saturating_sub(1);
    let mut char_pos = 0_usize;
    for grapheme in line.graphemes(true) {
        let g_chars = grapheme.chars().count();
        let end = char_pos + g_chars;
        if end > target_offset {
            return end + 1;
        }
        char_pos = end;
    }
    char_pos + 1
}

/// Moves 1-based scalar column `col_1based` backward to the previous grapheme boundary within `line`.
pub fn prev_grapheme_col(line: &str, col_1based: usize) -> usize {
    let target_offset = col_1based.saturating_sub(1);
    if target_offset == 0 {
        return 1;
    }
    let mut prev_start = 0_usize;
    let mut char_pos = 0_usize;
    for grapheme in line.graphemes(true) {
        let g_chars = grapheme.chars().count();
        let end = char_pos + g_chars;
        if end >= target_offset {
            return char_pos + 1;
        }
        prev_start = char_pos;
        char_pos = end;
    }
    prev_start + 1
}

/// Slices a line string to Unicode scalar columns `[first_col, first_col + visible_cols)` and
/// returns `(sliced_text, display_width)`.
pub fn slice_visible_columns(line: &str, first_col: usize, visible_cols: usize) -> (String, usize) {
    if visible_cols == 0 || line.is_empty() {
        return (String::new(), 0);
    }
    let sliced: String = line.chars().skip(first_col).take(visible_cols).collect();
    let width = grapheme_display_width(&sliced);
    (sliced, width)
}

/// Thread-safe handle to a single [`EditorSession`] with its own independent mutex.
pub type EditorSessionHandle = Arc<Mutex<EditorSession>>;

/// Concurrent per-session editor buffer registry (Prompt 021).
///
/// Replaces the global `Mutex<HashMap<String, EditorSession>>` with an `RwLock` over per-buffer
/// `Arc<Mutex<EditorSession>>` handles. Lookups clone the handle and drop the map `RwLock`
/// immediately so operations on Buffer A can never block edits on Buffer B.
#[derive(Debug, Default)]
pub struct EditorSessionStore {
    sessions: RwLock<HashMap<String, EditorSessionHandle>>,
}

impl EditorSessionStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the independent per-session handle for `id`, releasing the map read lock immediately.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<EditorSessionHandle> {
        self.sessions
            .read()
            .ok()
            .and_then(|guard| guard.get(id).cloned())
    }

    /// Inserts a new session under `id` and returns its per-session handle.
    pub fn insert(&self, id: String, session: EditorSession) -> DcResult<EditorSessionHandle> {
        let handle = Arc::new(Mutex::new(session));
        let mut guard = self.sessions.write().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "editor session registry lock poisoned",
            )
        })?;
        guard.insert(id, Arc::clone(&handle));
        Ok(handle)
    }

    /// Removes and returns the session handle for `id`, if present.
    pub fn remove(&self, id: &str) -> DcResult<Option<EditorSessionHandle>> {
        let mut guard = self.sessions.write().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "editor session registry lock poisoned",
            )
        })?;
        Ok(guard.remove(id))
    }

    /// Snapshots all `(id, handle)` pairs and drops the map read lock before returning so callers
    /// never hold the registry lock while locking individual sessions.
    #[must_use]
    pub fn snapshot_handles(&self) -> Vec<(String, EditorSessionHandle)> {
        self.sessions
            .read()
            .map(|guard| {
                guard
                    .iter()
                    .map(|(k, v)| (k.clone(), Arc::clone(v)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns the number of currently open sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.read().map(|g| g.len()).unwrap_or(0)
    }

    /// Returns `true` if no sessions are open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns `true` if any open session has unsaved modifications.
    #[must_use]
    pub fn has_any_dirty(&self) -> bool {
        for (_, handle) in self.snapshot_handles() {
            if let Ok(session) = handle.lock()
                && session.is_dirty()
            {
                return true;
            }
        }
        false
    }

    /// Executes `f` while holding ONLY the mutex of session `id` (never the map lock).
    pub fn with_session<F, R>(&self, id: &str, f: F) -> DcResult<R>
    where
        F: FnOnce(&mut EditorSession) -> DcResult<R>,
    {
        let handle = self
            .get(id)
            .ok_or_else(|| DcError::new(DcErrorCode::NotFound, format!("Unknown buffer {id}")))?;
        let mut session = handle
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor session lock poisoned"))?;
        f(&mut session)
    }

    /// Visits every open session one by one without ever holding the registry lock while a session
    /// mutex is locked.
    pub fn for_each_session<F>(&self, mut f: F)
    where
        F: FnMut(&str, &mut EditorSession),
    {
        for (id, handle) in self.snapshot_handles() {
            if let Ok(mut session) = handle.lock() {
                f(&id, &mut session);
            }
        }
    }
}

/// Interactive editing session owning a `Document`, primary + secondary split carets,
/// folding state, highlighting, and decorations.
#[derive(Debug, Clone)]
pub struct EditorSession {
    pub(crate) document: Document,
    pub(crate) carets: Vec<Caret>,
    pub(crate) secondary_carets: Vec<Caret>,
    pub(crate) cursor_history: Vec<Vec<Caret>>,
    pub(crate) block_selection: Option<(EditorPosition, EditorPosition)>,
    pub(crate) virtual_space: bool,
    pub(crate) scroll: ScrollOffset,
    pub(crate) secondary_scroll: ScrollOffset,
    pub(crate) indent_style: IndentStyle,
    pub(crate) tab_size: u8,
    pub(crate) highlighter: Highlighter,
    pub(crate) ts_state: IncrementalTsState,
    pub(crate) decorations: DecorationStore,
    pub(crate) read_only: bool,
    pub(crate) read_only_reason: Option<ReadOnlyReason>,
    pub(crate) collapsed_folds: BTreeSet<usize>,
    pub(crate) fold_ranges: Vec<FoldRange>,
    pub(crate) fold_ranges_rev: Option<u64>,
    pub(crate) semantic_tokens: Vec<SemanticTokenSpan>,
    pub(crate) vim: VimState,
    pub(crate) ignored_spell_words: BTreeSet<String>,
}

impl EditorSession {
    pub fn from_text(text: &str) -> Self {
        Self::from_document(Document::from_text(text))
    }

    pub fn from_document(document: Document) -> Self {
        let first_line = (document.line_count() > 0).then(|| document.line_prefix_chars(0, 256));
        let detected_pack =
            detect_language_pack_id_for_path(document.path(), first_line.as_deref());
        let language = match detected_pack.as_deref() {
            Some(pack_id) => {
                let mapped = language_id_for_pack_id(pack_id);
                if mapped != LanguageId::PlainText {
                    mapped
                } else {
                    LanguageId::from_path_and_content(document.path(), first_line.as_deref())
                }
            }
            None => LanguageId::from_path_and_content(document.path(), first_line.as_deref()),
        };
        let indent_style = indent_style_for_pack_or_language(detected_pack.as_deref(), language);
        let mut ts_state = IncrementalTsState::new_with_pack(language, detected_pack);
        let _ = ts_state.ensure_parsed_if_sync(&document);
        Self {
            document,
            carets: vec![Caret::at(EditorPosition::new(1, 1))],
            secondary_carets: vec![Caret::at(EditorPosition::new(1, 1))],
            cursor_history: Vec::new(),
            block_selection: None,
            virtual_space: false,
            scroll: ScrollOffset::default(),
            secondary_scroll: ScrollOffset::default(),
            indent_style,
            tab_size: indent_style.size.clamp(1, 16),
            highlighter: Highlighter::new(language),
            ts_state,
            decorations: DecorationStore::new(),
            read_only: false,
            read_only_reason: None,
            collapsed_folds: BTreeSet::new(),
            fold_ranges: Vec::new(),
            fold_ranges_rev: None,
            semantic_tokens: Vec::new(),
            vim: VimState::default(),
            ignored_spell_words: BTreeSet::new(),
        }
    }

    pub fn open_file(path: &Path, cancel: Option<&AtomicBool>) -> DcResult<Self> {
        if dc_core::is_raster_image_path(path) {
            let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
            if !meta.is_file() {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Path is not a regular file",
                    path,
                ));
            }
            let doc = Document::from_text("").with_path(path.to_path_buf());
            let mut session = Self::from_document(doc);
            session.set_read_only_with_reason(Some(ReadOnlyReason::BinaryAsset));
            return Ok(session);
        }
        if dc_core::sniff_is_binary_file(path)? {
            let byte_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("binary file");
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "Binary file '{name}' ({}) cannot be displayed in the editor",
                    dc_core::format_byte_size(byte_len)
                ),
                path,
            ));
        }
        let doc = Document::open_file(path, cancel)?;
        let mut session = Self::from_document(doc);
        if let Some(reason) = detect_read_only_reason(path) {
            session.set_read_only_with_reason(Some(reason));
        }
        Ok(session)
    }

    pub fn atomic_save(&mut self, target: Option<&Path>) -> DcResult<()> {
        self.enforce_writable()?;
        self.document.atomic_save(target)?;
        if let Some(path) = self.document.path() {
            let detected = LanguageId::from_path(path);
            if detected != LanguageId::PlainText {
                self.highlighter.set_language(detected);
                self.ts_state.set_language(detected);
                let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
            }
        }
        Ok(())
    }

    /// Evaluates the authoritative graded [`LargeFileProfile`] for this session.
    #[must_use]
    pub fn large_file_profile(&self) -> LargeFileProfile {
        evaluate_large_file_profile(
            self.document.len_bytes(),
            self.document.line_count(),
            self.document.sampled_max_line_chars(),
        )
    }

    /// Returns a lock-free background Tree-sitter parse job when the session's AST needs an
    /// asynchronous refresh (e.g. files between `256 KiB` and `4 MiB`).
    #[must_use]
    pub fn prepare_background_parse(&self) -> Option<BackgroundParseJob> {
        self.ts_state.prepare_background_parse(&self.document)
    }

    /// Installs a background-parsed Tree-sitter AST if its generation is still current.
    pub fn install_background_tree(
        &mut self,
        expected_generation: u64,
        compiled_pack: Option<Arc<CompiledLanguagePack>>,
        tree: Arc<tree_sitter::Tree>,
    ) -> bool {
        self.ts_state
            .install_background_tree(expected_generation, compiled_pack, tree)
    }

    /// Updates language metadata after an unlocked snapshot save completes.
    pub fn on_snapshot_saved(&mut self, saved_path: std::path::PathBuf, expected_revision: u64) {
        let detected = LanguageId::from_path(&saved_path);
        let _ = self
            .document
            .mark_saved_at_revision(saved_path, expected_revision);
        if detected != LanguageId::PlainText && detected != self.language() {
            self.highlighter.set_language(detected);
            self.ts_state.set_language(detected);
            let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        }
    }

    /// Re-associates this open session with a renamed path while preserving unsaved edits and undo history.
    pub fn rename_path(&mut self, new_path: std::path::PathBuf) {
        let detected = LanguageId::from_path(&new_path);
        self.document.set_path(new_path);
        if detected != LanguageId::PlainText {
            self.highlighter.set_language(detected);
            self.ts_state.set_language(detected);
            let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    /// Returns up to `limit` most recent edit history entries on this buffer in chronological order.
    pub fn recent_edits(&self, limit: usize) -> Vec<RecentEditEntry> {
        self.document.recent_edits(limit)
    }

    /// Resolves the enclosing Tree-sitter AST block at `caret` (e.g. function, method, struct,
    /// or control-flow block) anchored to exact Rope positions and byte offsets.
    pub fn enclosing_block_at(&mut self, caret: EditorPosition) -> Option<EnclosingBlockRange> {
        let tree = self.ts_state.ensure_parsed(&self.document)?;
        ts_enclosing_block(tree, &self.document, caret)
    }

    pub fn line_count(&self) -> usize {
        self.document.line_count()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.document.line_ending()
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        self.document.set_line_ending(line_ending);
    }

    pub fn encoding(&self) -> EncodingKind {
        self.document.encoding()
    }

    pub fn set_encoding(&mut self, encoding: EncodingKind) {
        self.document.set_encoding(encoding);
    }

    pub fn reopen_with_encoding(&mut self, encoding: EncodingKind) -> DcResult<()> {
        if self
            .document
            .path()
            .is_some_and(dc_core::is_raster_image_path)
        {
            self.set_read_only_with_reason(Some(ReadOnlyReason::BinaryAsset));
            return Ok(());
        }
        if let Some(path) = self.document.path()
            && dc_core::sniff_is_binary_file(path)
                .unwrap_or_else(|_| dc_core::is_unsupported_binary_path(path))
        {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("binary file");
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Binary file '{name}' cannot be displayed in the editor"),
                path,
            ));
        }
        self.document.reopen_with_encoding(encoding)?;
        self.highlighter.invalidate_from_line(0);
        self.ts_state.invalidate();
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        self.fold_ranges_rev = None;
        self.collapsed_folds.clear();
        self.semantic_tokens.clear();
        self.carets = vec![Caret::at(EditorPosition::new(1, 1))];
        self.secondary_carets = vec![Caret::at(EditorPosition::new(1, 1))];
        Ok(())
    }

    /// Runs `f` against either the primary or secondary split view while sharing the same Rope.
    pub fn with_view<R>(&mut self, view_id: Option<&str>, f: impl FnOnce(&mut Self) -> R) -> R {
        if view_id != Some("secondary") {
            return f(self);
        }
        std::mem::swap(&mut self.carets, &mut self.secondary_carets);
        std::mem::swap(&mut self.scroll, &mut self.secondary_scroll);
        let result = f(self);
        std::mem::swap(&mut self.carets, &mut self.secondary_carets);
        std::mem::swap(&mut self.scroll, &mut self.secondary_scroll);
        result
    }

    pub fn push_cursor_snapshot(&mut self) {
        self.cursor_history.push(self.carets.clone());
        if self.cursor_history.len() > MAX_CURSOR_HISTORY {
            let overflow = self.cursor_history.len() - MAX_CURSOR_HISTORY;
            self.cursor_history.drain(0..overflow);
        }
    }

    pub fn undo_cursor(&mut self) -> bool {
        if let Some(prev) = self.cursor_history.pop() {
            self.carets = prev;
            self.normalize_carets();
            self.block_selection = None;
            return true;
        }
        false
    }

    pub fn ensure_fold_ranges_fresh(&mut self) {
        let rev = self.document.revision();
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.fold_ranges.clear();
            self.fold_ranges_rev = Some(rev);
            return;
        }
        if profile.viewport_folds_only {
            let anchor = self.scroll.top_line.max(1);
            self.ensure_windowed_folds_around(anchor, 256);
            return;
        }
        if self.fold_ranges_rev == Some(rev) {
            return;
        }
        if let (Some(pack), Some(tree)) = (self.ts_state.compiled_pack(), self.ts_state.tree())
            && pack.folds.is_some()
        {
            self.fold_ranges = extract_folds_with_pack_query(pack, tree, &self.document.text());
        } else {
            self.fold_ranges = compute_fold_ranges(&self.document.text(), self.language());
        }
        self.fold_ranges_rev = Some(rev);
    }

    /// Computes windowed fold ranges around `anchor_line` for Elevated/Large files (`viewport_folds_only`),
    /// preserving any already-collapsed fold entries outside the current window so `hidden_line_set()`
    /// stays accurate across scrolling and toggling at arbitrary line offsets (e.g. line 40,000 / 60,000).
    fn ensure_windowed_folds_around(&mut self, anchor_line: usize, visible_rows: usize) {
        let rev = self.document.revision();
        let computed = crate::folding::compute_fold_ranges_windowed(
            self.document.rope(),
            self.language(),
            anchor_line,
            visible_rows,
        );
        if self.fold_ranges_rev != Some(rev) {
            self.fold_ranges = computed;
            self.fold_ranges_rev = Some(rev);
            return;
        }
        let mut by_start: std::collections::BTreeMap<usize, FoldRange> = self
            .fold_ranges
            .iter()
            .filter(|r| self.collapsed_folds.contains(&r.start_line))
            .map(|r| (r.start_line, r.clone()))
            .collect();
        for r in computed {
            by_start.insert(r.start_line, r);
        }
        self.fold_ranges = by_start.into_values().collect();
    }

    pub fn fold_ranges(&mut self) -> &[FoldRange] {
        self.ensure_fold_ranges_fresh();
        &self.fold_ranges
    }

    /// Computes or returns fold ranges covering the given viewport window (`first_line..first_line+visible_rows`).
    pub fn fold_ranges_for_window(
        &mut self,
        first_line: usize,
        visible_rows: usize,
    ) -> &[FoldRange] {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.fold_ranges.clear();
            self.fold_ranges_rev = Some(self.document.revision());
            return &self.fold_ranges;
        }
        if profile.viewport_folds_only {
            self.ensure_windowed_folds_around(first_line.max(1), visible_rows.max(64));
            return &self.fold_ranges;
        }
        self.fold_ranges()
    }

    /// Installs server-provided LSP folding ranges into this session so `toggle_fold`,
    /// `hidden_line_set`, and `viewport_frame` collapse and expand LSP-specific folds
    /// (e.g. `#region`, custom comment/import blocks, or custom `end_line` spans).
    ///
    /// Passing an empty list reverts to local AST/heuristic fold computation on next refresh.
    pub fn set_lsp_fold_ranges(&mut self, ranges: Vec<FoldRange>) {
        let total = self.line_count();
        let mut sanitized: Vec<FoldRange> = ranges
            .into_iter()
            .filter_map(|mut r| {
                let start = r.start_line.clamp(1, total);
                let end = r.end_line.min(total);
                if end <= start {
                    return None;
                }
                r.start_line = start;
                r.end_line = end;
                r.collapsed = self.collapsed_folds.contains(&start);
                Some(r)
            })
            .collect();

        if sanitized.is_empty() {
            self.fold_ranges_rev = None;
            return;
        }

        // Sort ascending by start_line, widest range first when duplicate starts appear.
        sanitized.sort_by(|a, b| {
            a.start_line
                .cmp(&b.start_line)
                .then_with(|| b.end_line.cmp(&a.end_line))
        });
        let mut deduped: Vec<FoldRange> = Vec::with_capacity(sanitized.len());
        for range in sanitized {
            if deduped
                .last()
                .is_some_and(|prev| prev.start_line == range.start_line)
            {
                continue;
            }
            deduped.push(range);
        }

        let valid_starts: BTreeSet<usize> = deduped.iter().map(|r| r.start_line).collect();
        self.collapsed_folds.retain(|s| valid_starts.contains(s));
        self.fold_ranges = deduped;
        self.fold_ranges_rev = Some(self.document.revision());
    }

    pub fn toggle_fold(&mut self, start_line: usize) -> bool {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            return false;
        }
        if profile.viewport_folds_only {
            self.ensure_windowed_folds_around(start_line.max(1), 256);
        } else {
            self.ensure_fold_ranges_fresh();
        }
        if self.collapsed_folds.contains(&start_line) {
            self.collapsed_folds.remove(&start_line);
            return false;
        }
        if self.fold_ranges.iter().any(|r| r.start_line == start_line) {
            self.collapsed_folds.insert(start_line);
            return true;
        }
        false
    }

    pub fn set_collapsed_folds(&mut self, starts: Vec<usize>) {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.collapsed_folds.clear();
            return;
        }
        if profile.viewport_folds_only {
            for &s in &starts {
                self.ensure_windowed_folds_around(s.max(1), 128);
            }
        } else {
            self.ensure_fold_ranges_fresh();
        }
        let valid: BTreeSet<usize> = self.fold_ranges.iter().map(|r| r.start_line).collect();
        self.collapsed_folds = starts.into_iter().filter(|s| valid.contains(s)).collect();
    }

    pub fn collapsed_folds(&self) -> &BTreeSet<usize> {
        &self.collapsed_folds
    }

    /// Computes 1-based line numbers currently hidden inside collapsed fold regions.
    pub fn hidden_line_set(&self) -> BTreeSet<usize> {
        let mut hidden = BTreeSet::new();
        if self.collapsed_folds.is_empty() {
            return hidden;
        }
        for range in &self.fold_ranges {
            if self.collapsed_folds.contains(&range.start_line) {
                for line in (range.start_line + 1)..=range.end_line {
                    hidden.insert(line);
                }
            }
        }
        hidden
    }

    /// Samples up to `max_samples` evenly spaced lines across the entire Rope in O(`max_samples`).
    pub fn minimap_slice(&self, max_samples: usize) -> Vec<String> {
        minimap_slice_from_rope(self.document.rope(), max_samples)
    }

    /// Computes document-consistent 6-level bracket depths for the visible line window.
    pub fn viewport_bracket_colors(
        &self,
        first_line: usize,
        visible_rows: usize,
    ) -> Vec<BracketColorSpan> {
        if self.large_file_profile().disable_brackets {
            return Vec::new();
        }
        if self.document.len_bytes() <= SYNC_TREESITTER_MAX_BYTES
            && let Some(ts_tree) = self.ts_state.tree()
        {
            let text = self.document.text();
            let lines: Vec<String> = text
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
                .collect();
            return ts_compute_bracket_color_spans(
                ts_tree,
                &text,
                &lines,
                first_line,
                visible_rows,
            );
        }
        compute_bracket_color_spans(&self.document, first_line, visible_rows)
    }

    /// Replaces the entire document text in a single atomic undoable edit.
    pub fn replace_all_text(&mut self, text: &str) {
        if self.read_only {
            return;
        }
        let len = self.document.len_chars();
        self.apply_document_edits(vec![(0, len, text.to_owned())], CoalesceKind::None);
    }

    /// Replaces the explicit range `[start, end)` with `text`.
    pub fn replace_pos_range(&mut self, start: EditorPosition, end: EditorPosition, text: &str) {
        if self.read_only {
            return;
        }
        let s = self.document.pos_to_char(start);
        let e = self.document.pos_to_char(end);
        let (a, b) = if s <= e { (s, e) } else { (e, s) };
        let deltas = self.apply_document_edits(vec![(a, b, text.to_owned())], CoalesceKind::None);
        if let Some(&(from, _, inserted)) = deltas.first() {
            let pos = self.document.char_to_pos(from + inserted);
            self.carets = vec![Caret::at(pos)];
            self.block_selection = None;
        }
    }

    /// Converts a 1-based `(line, utf16_column)` LSP position into a 1-based Unicode scalar [`EditorPosition`].
    #[must_use]
    pub fn utf16_pos_to_scalar_pos(&self, pos: EditorPosition) -> EditorPosition {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let target_utf16 = pos.column.saturating_sub(1);
        let line_text = self.document.line_text(line_idx);
        let mut utf16_seen = 0_usize;
        let mut scalar_col = 0_usize;
        for ch in line_text.chars() {
            if utf16_seen >= target_utf16 {
                break;
            }
            utf16_seen = utf16_seen.saturating_add(ch.len_utf16());
            scalar_col += 1;
        }
        EditorPosition::new(line_idx + 1, scalar_col + 1)
    }

    /// Applies multiple text edits (e.g. primary completion replacement + LSP `additionalTextEdits`
    /// auto-imports) in a **single atomic undo transaction**.
    ///
    /// When `primary_index` is given, places the primary caret at the exact mapped end offset of
    /// that edit (even if additional edits inserted lines above it).
    pub fn apply_batch_edits(&mut self, edits: &[BatchTextEdit], primary_index: Option<usize>) {
        if self.read_only || edits.is_empty() {
            return;
        }

        let mut char_edits: Vec<(usize, usize, String)> = Vec::with_capacity(edits.len());
        let mut primary_old_end: Option<usize> = None;

        for (idx, edit) in edits.iter().enumerate() {
            let start_pos = if edit.utf16_columns {
                self.utf16_pos_to_scalar_pos(edit.start)
            } else {
                edit.start
            };
            let end_pos = if edit.utf16_columns {
                self.utf16_pos_to_scalar_pos(edit.end)
            } else {
                edit.end
            };
            let s = self.document.pos_to_char(start_pos);
            let e = self.document.pos_to_char(end_pos);
            let (a, b) = if s <= e { (s, e) } else { (e, s) };
            if primary_index == Some(idx) {
                primary_old_end = Some(b);
            }
            char_edits.push((a, b, edit.new_text.clone()));
        }

        let deltas = self.apply_document_edits(char_edits, CoalesceKind::None);
        if let Some(old_end) = primary_old_end {
            let map = EditMap::new(&deltas);
            let mapped = map.map(old_end, Bias::Right);
            let pos = self.document.char_to_pos(mapped);
            self.carets = vec![Caret::at(pos)];
            self.block_selection = None;
        }
    }

    /// Moves or copies the active primary selection to `target`.
    pub fn move_selected_text(&mut self, target: EditorPosition, copy_only: bool) {
        if self.read_only {
            return;
        }
        let primary = self.primary_caret();
        if primary.is_empty() {
            return;
        }
        let (start_ch, end_ch) = primary.char_range(&self.document);
        let target_ch = self.document.pos_to_char(target);
        if !copy_only && target_ch >= start_ch && target_ch <= end_ch {
            return;
        }
        let selected = self.document.slice_chars(start_ch, end_ch);
        if selected.is_empty() {
            return;
        }
        let edits = if copy_only {
            vec![(target_ch, target_ch, selected.clone())]
        } else if target_ch < start_ch {
            vec![
                (target_ch, target_ch, selected.clone()),
                (start_ch, end_ch, String::new()),
            ]
        } else {
            vec![
                (start_ch, end_ch, String::new()),
                (target_ch, target_ch, selected.clone()),
            ]
        };
        let sel_len = selected.chars().count();
        self.apply_document_edits(edits, CoalesceKind::None);
        let final_start = if copy_only || target_ch < start_ch {
            target_ch
        } else {
            target_ch.saturating_sub(end_ch.saturating_sub(start_ch))
        };
        let a = self.document.char_to_pos(final_start);
        let b = self.document.char_to_pos(final_start + sel_len);
        self.carets = vec![Caret::selection(a, b)];
        self.block_selection = None;
    }

    /// Executes any named `EditOperation` from the frontend on this Rust `EditorSession`.
    pub fn run_named_operation(&mut self, op: &str) -> DcResult<()> {
        match op {
            "duplicateLine" => self.duplicate_line_or_selection(),
            "joinLines" => self.join_lines(),
            "toggleCase" => self.toggle_case(),
            "sortLinesAsc" => self.sort_lines(true),
            "sortLinesDesc" => self.sort_lines(false),
            "reverseLines" => self.reverse_lines(),
            "transposeLines" => self.transpose_lines(),
            "indentLines" => self.indent_lines(),
            "unindentLines" => self.unindent_lines(),
            "convertIndentsToSpaces" => self.convert_indents(false),
            "convertIndentsToTabs" => self.convert_indents(true),
            "toggleLineComment" => {
                let _ = toggle_line_comment(self);
            }
            "toggleBlockComment" => {
                let _ = toggle_block_comment(self);
            }
            "expandWordSelection" => self.expand_word_selection(),
            "moveLinesUp" => self.move_lines_up(),
            "moveLinesDown" => self.move_lines_down(),
            "copyLinesUp" => self.copy_lines_up(),
            "copyLinesDown" => self.copy_lines_down(),
            "deleteLines" => self.delete_lines(),
            "insertLineBelow" => self.insert_line_below(),
            "insertLineAbove" => self.insert_line_above(),
            "deleteWordLeft" => self.delete_word_left(),
            "deleteWordRight" => self.delete_word_right(),
            "trimTrailingWhitespace" => {
                let _ = self.trim_trailing_whitespace();
            }
            "removeDuplicateLines" => {
                let _ = self.remove_duplicate_lines();
            }
            "addCursorAbove" => {
                self.push_cursor_snapshot();
                self.add_cursor_above();
            }
            "addCursorBelow" => {
                self.push_cursor_snapshot();
                self.add_cursor_below();
            }
            "addCursorsToLineEnds" => {
                self.push_cursor_snapshot();
                self.add_cursors_to_line_ends();
            }
            "addNextOccurrence" => {
                self.push_cursor_snapshot();
                let _ = self.add_selection_to_next_find_match();
            }
            "skipNextOccurrence" => {
                self.push_cursor_snapshot();
                let _ = self.skip_last_selection_to_next_find_match();
            }
            "selectAllOccurrences" => {
                self.push_cursor_snapshot();
                let _ = self.select_all_occurrences();
            }
            "selectAll" => {
                let last_line = self.line_count();
                let last_col = self.document.line_len_chars(last_line - 1) + 1;
                self.set_selection(
                    EditorPosition::new(1, 1),
                    EditorPosition::new(last_line, last_col),
                );
            }
            "transformUpper" => self.transform_case(CaseTransformKind::Upper),
            "transformLower" => self.transform_case(CaseTransformKind::Lower),
            "transformTitle" => self.transform_case(CaseTransformKind::Title),
            "transformCamel" => self.transform_case(CaseTransformKind::Camel),
            "transformPascal" => self.transform_case(CaseTransformKind::Pascal),
            "transformSnake" => self.transform_case(CaseTransformKind::Snake),
            "transformKebab" => self.transform_case(CaseTransformKind::Kebab),
            "transformScreamingSnake" => self.transform_case(CaseTransformKind::ScreamingSnake),
            "expandPostfix" => {
                let head = self.primary_caret().head;
                let line_idx = head.line.saturating_sub(1);
                let line = self.document.line_text(line_idx);
                let prefix: String = line.chars().take(head.column.saturating_sub(1)).collect();
                if let Some(exp) = expand_postfix(&prefix, self.language()) {
                    let start = EditorPosition::new(head.line, exp.replace_start_col + 1);
                    let end = EditorPosition::new(head.line, head.column);
                    self.replace_pos_range(start, end, &exp.replacement);
                }
            }
            other => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Unsupported editor operation: {other}"),
                ));
            }
        }
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.document.is_dirty()
    }

    /// Returns `true` when the buffer is locked against mutating text operations.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Returns the reason the buffer is currently in read-only mode, if any.
    pub fn read_only_reason(&self) -> Option<ReadOnlyReason> {
        self.read_only_reason
    }

    /// Enables or disables read-only mode (uses [`ReadOnlyReason::ManualToggle`] when enabling).
    /// Binary image assets remain locked read-only to prevent text saves from corrupting them.
    pub fn set_read_only(&mut self, read_only: bool) {
        if !read_only && self.read_only_reason == Some(ReadOnlyReason::BinaryAsset) {
            return;
        }
        self.read_only = read_only;
        self.read_only_reason = if read_only {
            Some(ReadOnlyReason::ManualToggle)
        } else {
            None
        };
    }

    /// Sets read-only mode with an explicit [`ReadOnlyReason`] (or clears it when `None`).
    pub fn set_read_only_with_reason(&mut self, reason: Option<ReadOnlyReason>) {
        self.read_only = reason.is_some();
        self.read_only_reason = reason;
    }

    /// Verifies that the buffer is writable, returning `PermissionDenied` when read-only.
    pub fn enforce_writable(&self) -> DcResult<()> {
        if self.read_only {
            let detail = self
                .read_only_reason
                .map(ReadOnlyReason::label)
                .unwrap_or("read-only");
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Cannot modify read-only buffer ({detail})"),
            ));
        }
        Ok(())
    }

    pub fn text(&self) -> String {
        self.document.text()
    }

    pub fn language(&self) -> LanguageId {
        self.highlighter.language()
    }

    pub fn language_pack_id(&self) -> Option<&str> {
        self.ts_state.pack_id()
    }

    pub fn set_language(&mut self, language: LanguageId) {
        if language == LanguageId::Java && self.indent_style == IndentStyle::default() {
            self.indent_style = IndentStyle::default_for_language(language);
        }
        self.highlighter.set_language(language);
        self.ts_state.set_language(language);
        self.semantic_tokens.clear();
        self.fold_ranges_rev = None;
        if language == LanguageId::Python && self.indent_style == IndentStyle::default() {
            self.indent_style = IndentStyle {
                use_tabs: false,
                size: 4,
            };
        }
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    /// Binds this session to an explicit language pack ID (e.g. a `dc-ext` installed WASM pack)
    /// and reparses incrementally.
    pub fn set_language_pack(&mut self, pack_id: Option<String>) {
        let lang = pack_id
            .as_deref()
            .map(language_id_for_pack_id)
            .unwrap_or(LanguageId::PlainText);
        self.indent_style = indent_style_for_pack_or_language(pack_id.as_deref(), lang);
        self.highlighter.set_language(lang);
        self.ts_state.set_language_pack(lang, pack_id);
        self.semantic_tokens.clear();
        self.fold_ranges_rev = None;
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    /// Returns the active language pack's [`LanguageEditorConfig`] (comments, brackets, indent),
    /// if a language pack is bound to this session.
    #[must_use]
    pub fn editor_config(&self) -> Option<LanguageEditorConfig> {
        self.ts_state.pack_id().and_then(editor_config_for_pack)
    }

    /// Re-detects and reloads the language pack for this buffer's path (called when a language
    /// pack is installed, enabled, disabled, or uninstalled via `dc-ext`).
    pub fn reload_language_pack(&mut self) {
        let first_line =
            (self.document.line_count() > 0).then(|| self.document.line_prefix_chars(0, 256));
        let detected_pack =
            detect_language_pack_id_for_path(self.document.path(), first_line.as_deref());
        let lang = detected_pack
            .as_deref()
            .map(language_id_for_pack_id)
            .filter(|&l| l != LanguageId::PlainText)
            .unwrap_or_else(|| {
                LanguageId::from_path_and_content(self.document.path(), first_line.as_deref())
            });
        self.indent_style = indent_style_for_pack_or_language(detected_pack.as_deref(), lang);
        self.highlighter.set_language(lang);
        self.ts_state.invalidate();
        self.ts_state.set_language_pack(lang, detected_pack);
        self.fold_ranges_rev = None;
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    pub fn indent_style(&self) -> IndentStyle {
        self.indent_style
    }

    pub fn set_indent_style(&mut self, indent_style: IndentStyle) {
        let clamped_size = indent_style.size.clamp(1, 16);
        self.indent_style = IndentStyle {
            use_tabs: indent_style.use_tabs,
            size: clamped_size,
        };
        self.tab_size = clamped_size;
    }

    pub fn tab_size(&self) -> u8 {
        self.tab_size.clamp(1, 16)
    }

    pub fn set_tab_size(&mut self, tab_size: u8) {
        self.tab_size = tab_size.clamp(1, 16);
    }

    /// Applies resolved `.editorconfig` indentation, tab width, and line ending settings.
    pub fn apply_editorconfig(&mut self, props: &EditorConfigProps) {
        if let Some(ref style) = props.indent_style {
            self.indent_style.use_tabs = style.eq_ignore_ascii_case("tab");
        }
        if let Some(indent_size) = props.indent_size {
            self.indent_style.size = (indent_size.clamp(1, 16)) as u8;
            if props.tab_width.is_none() {
                self.tab_size = self.indent_style.size;
            }
        }
        if let Some(tab_width) = props.tab_width {
            self.tab_size = (tab_width.clamp(1, 16)) as u8;
            if props.indent_size.is_none() {
                self.indent_style.size = self.tab_size;
            }
        }
        if let Some(ref eol) = props.end_of_line {
            match eol.to_ascii_lowercase().as_str() {
                "crlf" => self.document.set_line_ending(LineEnding::Crlf),
                "lf" => self.document.set_line_ending(LineEnding::Lf),
                _ => {}
            }
        }
    }

    /// Computes the 1-based visual display column at `pos`, expanding tabs using `self.tab_size()`.
    #[must_use]
    pub fn visual_column_at(&self, pos: EditorPosition) -> usize {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let col0 = pos.column.saturating_sub(1);
        let prefix = self.document.line_prefix_chars(line_idx, col0);
        grapheme_display_width_with_tab(&prefix, 0, usize::from(self.tab_size())) + 1
    }

    pub fn vim_enabled(&self) -> bool {
        self.vim.enabled
    }

    pub fn set_vim_enabled(&mut self, enabled: bool) {
        self.vim.set_enabled(enabled);
    }

    pub fn vim_status(&self) -> VimStatusDto {
        self.vim.status_dto()
    }

    pub fn handle_vim_key(
        &mut self,
        input: &VimKeyInput,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> VimKeyResponse {
        process_vim_key(
            self,
            input,
            first_line,
            visible_rows,
            first_col,
            visible_cols,
        )
    }

    pub fn ignore_spell_word(&mut self, word: &str) {
        let clean = word.trim().to_lowercase();
        if !clean.is_empty() {
            self.ignored_spell_words.insert(clean);
        }
    }

    pub fn ignored_spell_words(&self) -> &BTreeSet<String> {
        &self.ignored_spell_words
    }

    /// Replaces character range `[start_char, end_char)` directly via `apply_document_edits`.
    pub fn replace_char_range(
        &mut self,
        start_char: usize,
        end_char: usize,
        replacement: &str,
        coalesce: CoalesceKind,
    ) {
        self.apply_document_edits(
            vec![(start_char, end_char, replacement.to_owned())],
            coalesce,
        );
    }

    pub fn virtual_space(&self) -> bool {
        self.virtual_space
    }

    pub fn set_virtual_space(&mut self, enabled: bool) {
        self.virtual_space = enabled;
        if !enabled {
            for caret in &mut self.carets {
                caret.virtual_col = None;
            }
        }
    }

    pub fn scroll(&self) -> ScrollOffset {
        self.scroll
    }

    pub fn set_scroll(&mut self, top_line: usize, left_col: usize) {
        self.scroll = ScrollOffset {
            top_line: top_line.clamp(1, self.line_count()),
            left_col,
        };
    }

    pub fn decorations(&self) -> &DecorationStore {
        &self.decorations
    }

    pub fn decorations_mut(&mut self) -> &mut DecorationStore {
        &mut self.decorations
    }

    /// Replaces the LSP semantic token overlay merged into rendered [`ViewportFrame`] spans.
    ///
    /// Expects 0-based line and Unicode scalar columns (sorted by line, start_col).
    pub fn set_semantic_tokens(&mut self, mut tokens: Vec<SemanticTokenSpan>) {
        tokens.sort_by_key(|t| (t.line, t.start_col));
        self.semantic_tokens = tokens;
    }

    /// Clears the active LSP semantic token overlay.
    pub fn clear_semantic_tokens(&mut self) {
        self.semantic_tokens.clear();
    }

    /// Returns the currently installed semantic token spans.
    pub fn semantic_tokens(&self) -> &[SemanticTokenSpan] {
        &self.semantic_tokens
    }

    /// Drains incremental/reset document mutation records for direct Rust LSP synchronization.
    pub fn drain_pending_changes(&mut self) -> Vec<DocumentMutationEvent> {
        self.document.drain_pending_changes()
    }

    /// Returns whether this session has unconsumed document mutations waiting for LSP sync.
    pub fn has_pending_changes(&self) -> bool {
        self.document.has_pending_changes()
    }

    pub fn carets(&self) -> &[Caret] {
        &self.carets
    }

    pub fn primary_caret(&self) -> Caret {
        self.carets
            .first()
            .copied()
            .unwrap_or_else(|| Caret::at(EditorPosition::new(1, 1)))
    }

    pub fn block_selection(&self) -> Option<(EditorPosition, EditorPosition)> {
        self.block_selection
    }

    pub fn clamp_position(&self, pos: EditorPosition) -> (EditorPosition, Option<usize>) {
        let line = pos.line.clamp(1, self.line_count());
        let line_len = self.document.line_len_chars(line - 1);
        let requested_col = pos.column.max(1);
        let max_col = line_len + 1;
        if requested_col > max_col && self.virtual_space {
            (EditorPosition::new(line, max_col), Some(requested_col))
        } else {
            (EditorPosition::new(line, requested_col.min(max_col)), None)
        }
    }

    pub fn set_caret(&mut self, pos: EditorPosition) {
        let (clamped, virtual_col) = self.clamp_position(pos);
        self.carets = vec![Caret {
            anchor: clamped,
            head: clamped,
            virtual_col,
        }];
        self.block_selection = None;
        self.document.break_undo_group();
    }

    pub fn add_caret(&mut self, pos: EditorPosition) {
        let (clamped, virtual_col) = self.clamp_position(pos);
        self.carets.push(Caret {
            anchor: clamped,
            head: clamped,
            virtual_col,
        });
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
    }

    pub fn set_selection(&mut self, anchor: EditorPosition, head: EditorPosition) {
        let (a, _) = self.clamp_position(anchor);
        let (h, virtual_col) = self.clamp_position(head);
        self.carets = vec![Caret {
            anchor: a,
            head: h,
            virtual_col,
        }];
        self.block_selection = None;
        self.document.break_undo_group();
    }

    /// Creates a rectangular column/block selection spanning every line between `anchor` and `head`.
    pub fn set_block_selection(&mut self, anchor: EditorPosition, head: EditorPosition) {
        let min_line = anchor.line.min(head.line).clamp(1, self.line_count());
        let max_line = anchor.line.max(head.line).clamp(1, self.line_count());
        let min_col = anchor.column.min(head.column).max(1);
        let max_col = anchor.column.max(head.column).max(1);

        let mut next_carets = Vec::with_capacity(max_line - min_line + 1);
        for line in min_line..=max_line {
            let line_len = self.document.line_len_chars(line - 1);
            let max_allowed = line_len + 1;
            let a_col = min_col.min(max_allowed);
            let h_col = max_col.min(max_allowed);
            let virtual_col = if self.virtual_space && max_col > max_allowed {
                Some(max_col)
            } else {
                None
            };
            next_carets.push(Caret {
                anchor: EditorPosition::new(line, a_col),
                head: EditorPosition::new(line, h_col),
                virtual_col,
            });
        }

        if !next_carets.is_empty() {
            self.carets = next_carets;
            self.block_selection = Some((anchor, head));
        }
        self.document.break_undo_group();
    }

    pub fn clear_secondary_carets(&mut self) {
        if let Some(primary) = self.carets.first().copied() {
            self.carets = vec![primary];
        }
        self.block_selection = None;
    }

    /// Returns sorted, unique 0-based line indices touched by all active carets/selections.
    pub fn selected_line_indices(&self) -> Vec<usize> {
        let max_idx = self.line_count().saturating_sub(1);
        let mut lines = BTreeSet::new();
        for caret in &self.carets {
            let (start, end) = caret.ordered();
            let first = start.line.saturating_sub(1).min(max_idx);
            let mut last = end.line.saturating_sub(1).min(max_idx);
            // If selection ends at column 1 on a subsequent line, don't include that empty tail line.
            if !caret.is_empty() && end.line > start.line && end.column == 1 {
                last = last.saturating_sub(1);
            }
            for idx in first..=last {
                lines.insert(idx);
            }
        }
        lines.into_iter().collect()
    }

    /// Applies document edits, updates decorations, invalidates highlighter checkpoints, and remaps carets.
    pub fn apply_document_edits(
        &mut self,
        edits: Vec<(usize, usize, String)>,
        coalesce: CoalesceKind,
    ) -> Vec<EditDelta> {
        if self.read_only || edits.is_empty() {
            return Vec::new();
        }
        let earliest_char = edits.iter().map(|e| e.0).min().unwrap_or(0);
        let max_old_end_char = edits.iter().map(|e| e.1).max().unwrap_or(earliest_char);
        let pre_ts_edit =
            self.ts_state
                .snapshot_pre_edit(&self.document, earliest_char, max_old_end_char);
        let earliest_line = self
            .document
            .char_to_pos(earliest_char)
            .line
            .saturating_sub(1);

        let caret_offsets: Vec<(usize, usize)> = self
            .carets
            .iter()
            .map(|c| {
                (
                    self.document.pos_to_char(c.anchor),
                    self.document.pos_to_char(c.head),
                )
            })
            .collect();
        let secondary_offsets: Vec<(usize, usize)> = self
            .secondary_carets
            .iter()
            .map(|c| {
                (
                    self.document.pos_to_char(c.anchor),
                    self.document.pos_to_char(c.head),
                )
            })
            .collect();

        let deltas = self.document.apply_edits(edits, coalesce);
        self.decorations.track_edit(&deltas);
        self.highlighter.invalidate_from_line(earliest_line);
        self.semantic_tokens.retain(|tok| tok.line < earliest_line);
        self.fold_ranges_rev = None;

        let map = EditMap::new(&deltas);
        let new_end_char = map.map(max_old_end_char, Bias::Right);
        self.ts_state
            .commit_rope_edit(&self.document, pre_ts_edit, new_end_char);
        self.carets = caret_offsets
            .into_iter()
            .map(|(anchor_ch, head_ch)| {
                let new_anchor = self.document.char_to_pos(map.map(anchor_ch, Bias::Right));
                let new_head = self.document.char_to_pos(map.map(head_ch, Bias::Right));
                Caret {
                    anchor: new_anchor,
                    head: new_head,
                    virtual_col: None,
                }
            })
            .collect();
        self.secondary_carets = secondary_offsets
            .into_iter()
            .map(|(anchor_ch, head_ch)| {
                let new_anchor = self.document.char_to_pos(map.map(anchor_ch, Bias::Right));
                let new_head = self.document.char_to_pos(map.map(head_ch, Bias::Right));
                Caret {
                    anchor: new_anchor,
                    head: new_head,
                    virtual_col: None,
                }
            })
            .collect();
        self.normalize_carets();
        deltas
    }

    fn snapshot_secondary_char_offsets(&self) -> Vec<(usize, usize)> {
        self.secondary_carets
            .iter()
            .map(|c| {
                (
                    self.document.pos_to_char(c.anchor),
                    self.document.pos_to_char(c.head),
                )
            })
            .collect()
    }

    pub fn undo(&mut self) -> bool {
        self.undo_returning_start_char().is_some()
    }

    /// Undoes the latest transaction and returns the earliest char offset of the restored edit
    /// so modal editors (Vim `u`) can position the caret at the start of the restored change.
    pub fn undo_returning_start_char(&mut self) -> Option<usize> {
        if self.read_only {
            return None;
        }
        let sec = self.snapshot_secondary_char_offsets();
        let deltas = self.document.undo()?;
        let earliest = deltas.iter().map(|d| d.0).min().unwrap_or(0);
        self.sync_after_history_deltas(&deltas, sec);
        Some(earliest)
    }

    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let sec = self.snapshot_secondary_char_offsets();
        let Some(deltas) = self.document.redo() else {
            return false;
        };
        self.sync_after_history_deltas(&deltas, sec);
        true
    }

    /// Replaces a single `SearchMatch` with `replacement` and synchronizes highlights,
    /// decorations, folds, and carets.
    pub fn replace_search_match(
        &mut self,
        matched: &crate::search::SearchMatch,
        replacement: &str,
    ) -> DcResult<usize> {
        self.enforce_writable()?;
        let sec = self.snapshot_secondary_char_offsets();
        let deltas = crate::search::replace_match(&mut self.document, matched, replacement);
        if deltas.is_empty() {
            return Ok(0);
        }
        self.sync_after_history_deltas(&deltas, sec);
        Ok(1)
    }

    /// Replaces all occurrences matching `query` with `replacement` and synchronizes highlights,
    /// decorations, folds, and carets.
    pub fn replace_search_all(
        &mut self,
        query: &str,
        replacement: &str,
        options: crate::search::SearchOptions,
    ) -> DcResult<usize> {
        self.enforce_writable()?;
        let sec = self.snapshot_secondary_char_offsets();
        let (count, deltas) =
            crate::search::replace_all(&mut self.document, query, replacement, options, None)?;
        if !deltas.is_empty() {
            self.sync_after_history_deltas(&deltas, sec);
        }
        Ok(count)
    }

    fn sync_after_history_deltas(
        &mut self,
        deltas: &[EditDelta],
        secondary_offsets: Vec<(usize, usize)>,
    ) {
        self.decorations.track_edit(deltas);
        let earliest_char = deltas.iter().map(|d| d.0).min().unwrap_or(0);
        let earliest_line = self
            .document
            .char_to_pos(earliest_char)
            .line
            .saturating_sub(1);
        self.highlighter.invalidate_from_line(earliest_line);
        self.semantic_tokens.retain(|tok| tok.line < earliest_line);
        self.ts_state.invalidate();
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        if let Some(&(start, _, inserted)) = deltas.last() {
            let pos = self.document.char_to_pos(start + inserted);
            self.carets = vec![Caret::at(pos)];
        }
        let map = EditMap::new(deltas);
        self.secondary_carets = secondary_offsets
            .into_iter()
            .map(|(anchor_ch, head_ch)| Caret {
                anchor: self.document.char_to_pos(map.map(anchor_ch, Bias::Right)),
                head: self.document.char_to_pos(map.map(head_ch, Bias::Right)),
                virtual_col: None,
            })
            .collect();
        if self.secondary_carets.is_empty() {
            self.secondary_carets
                .push(Caret::at(EditorPosition::new(1, 1)));
        }
        self.fold_ranges_rev = None;
        self.block_selection = None;
    }

    pub(crate) fn normalize_carets(&mut self) {
        if self.carets.is_empty() {
            self.carets.push(Caret::at(EditorPosition::new(1, 1)));
            return;
        }
        self.carets.sort_by_key(|c| {
            let (start, end) = c.ordered();
            (start, end)
        });
        let mut merged: Vec<Caret> = Vec::with_capacity(self.carets.len());
        for caret in self.carets.drain(..) {
            if let Some(prev) = merged.last_mut() {
                let (prev_s, prev_e) = prev.ordered();
                let (cur_s, cur_e) = caret.ordered();
                if cur_s < prev_e || (prev_s == cur_s && prev_e == cur_e) {
                    let combined_end = prev_e.max(cur_e);
                    prev.anchor = prev_s;
                    prev.head = combined_end;
                    prev.virtual_col = None;
                    continue;
                }
            }
            merged.push(caret);
        }
        self.carets = merged;
    }

    /// Computes a strictly bounded `O(visible_rows * visible_cols)` viewport frame.
    ///
    /// Skips lines hidden inside collapsed folds BEFORE counting `visible_rows` so folding
    /// never leaves an empty gap at the bottom of the viewport, and preserves `lex_state`
    /// cleanly across lines exceeding `MAX_FULL_LINE_LEX_CHARS`.
    pub fn viewport_frame(
        &self,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> ViewportFrame {
        let total_lines = self.line_count();
        let hidden = self.hidden_line_set();
        let total_visible_lines = total_lines.saturating_sub(hidden.len()).max(1);
        let mut start_line_1 = first_line.clamp(1, total_lines);
        while start_line_1 > 1 && hidden.contains(&start_line_1) {
            start_line_1 -= 1;
        }
        let start_idx = start_line_1 - 1;

        let is_package_json = self
            .document
            .path()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("package.json"));

        let mut in_scripts_block = if is_package_json {
            detect_scripts_block_state(&self.document, start_idx)
        } else {
            false
        };

        let mut lex_state = self.highlighter.state_at_line(&self.document, start_idx);

        let mut lines = Vec::with_capacity(visible_rows);
        let mut spans = Vec::with_capacity(visible_rows);
        let mut colors = Vec::new();
        let mut text_safety_findings = Vec::new();
        let mut max_line_cols = 0_usize;
        let active_tab_size = usize::from(self.tab_size());

        let mut line_idx = start_idx;
        let mut last_rendered_idx = start_idx;

        while line_idx < total_lines && lines.len() < visible_rows {
            let line_number = line_idx + 1;
            if hidden.contains(&line_number) {
                // Keep lexer state accurate across folded lines (capped at 4096 chars per line).
                let raw_len = self.document.line_len_chars(line_idx);
                if raw_len <= MAX_FULL_LINE_LEX_CHARS {
                    let full_line = self.document.line_text(line_idx);
                    let (_, next_state) = self
                        .highlighter
                        .highlight_line_clipped(&full_line, lex_state, 0, 0);
                    lex_state = next_state;
                }
                line_idx += 1;
                continue;
            }

            let raw_len = self.document.line_len_chars(line_idx);
            max_line_cols = max_line_cols.max(raw_len);
            let slice_start = first_col.min(raw_len);
            let slice_end = if visible_cols == usize::MAX {
                raw_len
            } else {
                slice_start.saturating_add(visible_cols).min(raw_len)
            };

            // O(log N + visible_cols) rope slice for ultra-long minified lines.
            let line_slice = self.document.rope().line(line_idx);
            let visible_text = if slice_start < slice_end {
                line_slice.slice(slice_start..slice_end).to_string()
            } else {
                String::new()
            };
            let display_width = grapheme_display_width_with_tab(&visible_text, 0, active_tab_size);
            let has_rtl = line_has_rtl(&visible_text);
            if !visible_text.is_ascii() {
                text_safety_findings.extend(scan_line_text_safety(
                    line_number,
                    &visible_text,
                    first_col,
                ));
            }

            let has_semantics = !self.semantic_tokens.is_empty();
            let (line_spans, next_state) = if raw_len <= MAX_FULL_LINE_LEX_CHARS {
                let full_line = self.document.line_text(line_idx);
                let col_end = first_col.saturating_add(visible_cols);
                let res = if let (Some(pack), Some(ts_tree)) =
                    (self.ts_state.compiled_pack(), self.ts_state.tree())
                {
                    let raw_ts_spans = highlight_line_with_pack_query(
                        pack,
                        ts_tree,
                        self.document.rope(),
                        line_idx,
                        &full_line,
                    );
                    let frame_spans = if has_semantics {
                        clip_merged_spans(
                            &merge_semantic_over_syntax(
                                &raw_ts_spans,
                                &self.semantic_tokens,
                                line_idx,
                            ),
                            first_col,
                            col_end,
                        )
                    } else {
                        clip_syntax_spans(&raw_ts_spans, first_col, col_end)
                    };
                    (frame_spans, lex_state)
                } else if let Some(ts_tree) = self.ts_state.tree() {
                    let raw_ts_spans =
                        ts_highlight_line(ts_tree, &full_line, line_idx, self.language());
                    let frame_spans = if has_semantics {
                        clip_merged_spans(
                            &merge_semantic_over_syntax(
                                &raw_ts_spans,
                                &self.semantic_tokens,
                                line_idx,
                            ),
                            first_col,
                            col_end,
                        )
                    } else {
                        clip_syntax_spans(&raw_ts_spans, first_col, col_end)
                    };
                    (frame_spans, lex_state)
                } else if has_semantics {
                    let (raw_lex_spans, next_lex) = self.highlighter.highlight_line_clipped(
                        &full_line,
                        lex_state,
                        0,
                        usize::MAX,
                    );
                    let merged =
                        merge_semantic_over_syntax(&raw_lex_spans, &self.semantic_tokens, line_idx);
                    (clip_merged_spans(&merged, first_col, col_end), next_lex)
                } else {
                    let (clipped, next_lex) = self.highlighter.highlight_line_clipped(
                        &full_line,
                        lex_state,
                        first_col,
                        visible_cols,
                    );
                    (
                        clipped.into_iter().map(FrameSpan::from_syntax).collect(),
                        next_lex,
                    )
                };
                if matches!(
                    self.language(),
                    LanguageId::Css
                        | LanguageId::Html
                        | LanguageId::Svelte
                        | LanguageId::TypeScript
                        | LanguageId::JavaScript
                        | LanguageId::Json
                ) && (full_line.contains('#') || full_line.contains("rgb"))
                {
                    for swatch in extract_css_colors(&full_line) {
                        if swatch.end_col <= first_col || swatch.start_col >= col_end {
                            continue;
                        }
                        colors.push(FrameColorSwatch {
                            line_number,
                            start_col: swatch.start_col.saturating_sub(first_col),
                            end_col: swatch.end_col.min(col_end).saturating_sub(first_col),
                            hex: swatch.hex,
                            raw: swatch.raw,
                        });
                    }
                }
                res
            } else {
                // Highlight the visible horizontal slice WITHOUT overwriting `lex_state` from an
                // arbitrary mid-line fragment so subsequent lines never lose block-comment/string state.
                let (clipped_spans, _) = self.highlighter.highlight_line_clipped(
                    &visible_text,
                    lex_state,
                    0,
                    visible_cols,
                );
                let frame_spans = if has_semantics {
                    let shifted: Vec<HighlightSpan> = clipped_spans
                        .into_iter()
                        .map(|s| HighlightSpan {
                            start_col: s.start_col.saturating_add(first_col),
                            end_col: s.end_col.saturating_add(first_col),
                            token_kind: s.token_kind,
                        })
                        .collect();
                    let col_end = first_col.saturating_add(visible_cols);
                    let merged =
                        merge_semantic_over_syntax(&shifted, &self.semantic_tokens, line_idx);
                    clip_merged_spans(&merged, first_col, col_end)
                } else {
                    clipped_spans
                        .into_iter()
                        .map(FrameSpan::from_syntax)
                        .collect()
                };
                for swatch in extract_css_colors(&visible_text) {
                    colors.push(FrameColorSwatch {
                        line_number,
                        start_col: swatch.start_col,
                        end_col: swatch.end_col,
                        hex: swatch.hex,
                        raw: swatch.raw,
                    });
                }
                (frame_spans, lex_state)
            };
            lex_state = next_state;

            let runnable_script = if is_package_json {
                let trimmed = visible_text.trim();
                if trimmed.contains("\"scripts\"") && trimmed.contains('{') {
                    in_scripts_block = true;
                    None
                } else if in_scripts_block {
                    if trimmed.starts_with('}') {
                        in_scripts_block = false;
                        None
                    } else {
                        detect_runnable_script(trimmed)
                    }
                } else {
                    None
                }
            } else {
                None
            };

            lines.push(FrameLine {
                line_number,
                text: visible_text,
                display_width,
                raw_length: raw_len,
                has_rtl,
                runnable_script,
            });
            spans.push(line_spans);
            last_rendered_idx = line_idx;
            line_idx += 1;
        }

        // For standard/elevated files, also inspect bounded neighborhood for max_line_cols
        // so the horizontal scrollbar stays stable when scrolling vertically. For very large
        // files (>50k lines), reuse Document's O(1) cached sampled max line length.
        if total_lines <= 50_000 {
            let sample_end = total_lines.min(start_idx.saturating_add(visible_rows * 4).max(256));
            for idx in 0..sample_end.min(256) {
                max_line_cols = max_line_cols.max(self.document.line_len_chars(idx));
            }
        } else {
            max_line_cols = max_line_cols.max(self.document.sampled_max_line_chars());
        }

        let end_idx = last_rendered_idx.saturating_add(1).min(total_lines);
        let decorations = self.decorations.project_viewport(
            &self.document,
            start_idx,
            end_idx,
            first_col,
            visible_cols,
        );

        let primary_head = self.primary_caret().head;
        let large_file_profile = evaluate_large_file_profile(
            self.document.len_bytes(),
            total_lines,
            max_line_cols.max(self.document.sampled_max_line_chars()),
        );
        let (viewport_brackets, matching_bracket) = if large_file_profile.disable_brackets {
            (Vec::new(), None)
        } else {
            compute_viewport_brackets_and_match(
                &self.document,
                start_line_1,
                lines.len().max(visible_rows),
                primary_head,
            )
        };

        ViewportFrame {
            total_lines,
            total_bytes: self.document.len_bytes(),
            total_visible_lines,
            max_line_cols,
            first_line: start_line_1,
            first_col,
            line_ending: self.document.line_ending(),
            encoding: self.document.encoding(),
            dirty: self.document.is_dirty(),
            document_revision: self.document.revision(),
            read_only: self.read_only,
            language: self.language(),
            language_pack_id: self
                .ts_state
                .pack_id()
                .map(str::to_owned)
                .or_else(|| pack_id_for_language_id(self.language()).map(str::to_owned)),
            indent_style: self.indent_style,
            tab_size: self.tab_size(),
            caret: primary_head,
            carets: self.carets.clone(),
            lines,
            spans,
            decorations,
            colors,
            folded_line_starts: self.collapsed_folds.iter().copied().collect(),
            matching_bracket,
            viewport_brackets,
            large_file_profile,
            text_safety_findings,
            vim_state: self.vim.enabled.then(|| self.vim.status_dto()),
        }
    }
}

fn clip_syntax_spans(raw: &[HighlightSpan], first_col: usize, col_end: usize) -> Vec<FrameSpan> {
    let mut clipped = Vec::with_capacity(raw.len());
    for span in raw {
        if span.end_col <= first_col || span.start_col >= col_end {
            continue;
        }
        let s = span.start_col.max(first_col) - first_col;
        let e = span.end_col.min(col_end) - first_col;
        if s < e {
            clipped.push(FrameSpan {
                start_col: s,
                end_col: e,
                token_kind: span.token_kind,
                semantic_type: None,
                semantic_modifiers: Vec::new(),
            });
        }
    }
    clipped
}

fn clip_merged_spans(
    merged: &[crate::semantic::MergedHighlightSpan],
    first_col: usize,
    col_end: usize,
) -> Vec<FrameSpan> {
    let mut clipped = Vec::with_capacity(merged.len());
    for span in merged {
        if span.end_col <= first_col || span.start_col >= col_end {
            continue;
        }
        let s = span.start_col.max(first_col) - first_col;
        let e = span.end_col.min(col_end) - first_col;
        if s < e {
            clipped.push(FrameSpan {
                start_col: s,
                end_col: e,
                token_kind: span.syntax_kind,
                semantic_type: span.semantic_type,
                semantic_modifiers: span.modifiers.clone(),
            });
        }
    }
    clipped
}

fn detect_scripts_block_state(doc: &Document, before_line_idx: usize) -> bool {
    let scan_from = before_line_idx.saturating_sub(64);
    let mut inside = false;
    for idx in scan_from..before_line_idx {
        let line = doc.line_text(idx);
        let trimmed = line.trim();
        if trimmed.contains("\"scripts\"") && trimmed.contains('{') {
            inside = true;
        } else if inside && trimmed.starts_with('}') {
            inside = false;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deco::{Decoration, DecorationKind};
    use std::time::Instant;

    #[test]
    fn handles_unicode_graphemes_and_wide_display_width() {
        // Combining mark + emoji + CJK
        let line = "e\u{0301}\u{4E2D}\u{6587}a";
        assert_eq!(grapheme_display_width(line), 1 + 2 + 2 + 1);
        // Column 1 is 'e' + combining acute (2 scalars), next grapheme starts at scalar col 3
        assert_eq!(next_grapheme_col(line, 1), 3);
        assert_eq!(prev_grapheme_col(line, 3), 1);

        let (sliced, width) = slice_visible_columns(line, 2, 2);
        assert_eq!(sliced, "\u{4E2D}\u{6587}");
        assert_eq!(width, 4);
    }

    #[test]
    fn supports_multi_caret_block_selection_and_virtual_space() {
        let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
        session.set_virtual_space(true);
        session.set_caret(EditorPosition::new(1, 20));
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 6));
        assert_eq!(session.primary_caret().virtual_col, Some(20));

        session.set_block_selection(EditorPosition::new(1, 2), EditorPosition::new(3, 4));
        assert_eq!(session.carets().len(), 3);
        assert_eq!(session.carets()[0].anchor, EditorPosition::new(1, 2));
        assert_eq!(session.carets()[0].head, EditorPosition::new(1, 4));
        assert_eq!(session.carets()[2].anchor, EditorPosition::new(3, 2));
        assert_eq!(session.carets()[2].head, EditorPosition::new(3, 4));

        session.clear_secondary_carets();
        assert_eq!(session.carets().len(), 1);
    }

    #[test]
    fn renders_viewport_frame_with_spans_decorations_colors_and_runnable_scripts() {
        let pkg = Document::from_text(
            "{\n  \"name\": \"demo\",\n  \"scripts\": {\n    \"build\": \"pnpm build\",\n    \"test\": \"vitest\"\n  }\n}",
        )
        .with_path("package.json");
        let mut session = EditorSession::from_document(pkg);
        let (line4_start, _) = session.document().line_char_range(3);
        session.decorations_mut().add(
            Decoration::new(
                "lint",
                DecorationKind::Info,
                line4_start + 4,
                line4_start + 11,
            )
            .with_message("runnable script"),
        );

        let frame = session.viewport_frame(1, 10, 0, 120);
        assert_eq!(frame.total_lines, 7);
        assert_eq!(frame.language, LanguageId::Json);
        assert_eq!(frame.lines[3].runnable_script.as_deref(), Some("build"));
        assert_eq!(frame.lines[4].runnable_script.as_deref(), Some("test"));
        assert_eq!(frame.decorations.len(), 1);
        assert!(!frame.spans[3].is_empty());
    }

    #[test]
    fn viewport_frame_on_100k_lines_is_bounded_and_fast() {
        let mut buf = String::with_capacity(100_000 * 32);
        for i in 1..=100_000_usize {
            buf.push_str("const item_");
            buf.push_str(&i.to_string());
            buf.push_str(": number = ");
            buf.push_str(&i.to_string());
            buf.push_str("; // #2563eb\n");
        }
        let mut session = EditorSession::from_text(&buf);
        session.set_language(LanguageId::TypeScript);
        assert!(session.line_count() >= 100_000);

        let start = Instant::now();
        let frame = session.viewport_frame(99_940, 40, 0, 120);
        let elapsed = start.elapsed();

        assert_eq!(frame.lines.len(), 40);
        assert_eq!(frame.spans.len(), 40);
        assert_eq!(frame.lines[0].line_number, 99_940);
        assert!(frame.lines[0].text.contains("item_99940"));
        assert_eq!(frame.colors.len(), 40);
        assert!(
            elapsed.as_millis() < 250,
            "100k-line viewport_frame should be O(viewport), took {elapsed:?}"
        );
    }

    #[test]
    fn read_only_blocks_atomic_save_and_convert_indents() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("locked.txt");
        std::fs::write(&path, "    indented\n").expect("write");

        let mut session = EditorSession::open_file(&path, None).expect("open");
        session.set_read_only(true);
        assert!(!session.indent_style().use_tabs);

        session.convert_indents(true);
        assert!(!session.indent_style().use_tabs);
        assert_eq!(session.document().text(), "    indented\n");

        let err = session
            .atomic_save(None)
            .expect_err("read-only buffer must reject save");
        assert_eq!(err.code, dc_core::DcErrorCode::PermissionDenied);
    }

    #[test]
    fn folding_fills_visible_rows_without_empty_gap_and_long_lines_preserve_lex_state() {
        let mut src = String::from("function big() {\n");
        for i in 1..=20 {
            src.push_str(&format!("  const a{i} = {i};\n"));
        }
        src.push_str("}\n");
        for i in 1..=10 {
            src.push_str(&format!("export const after{i} = {i};\n"));
        }
        let mut session = EditorSession::from_text(&src);
        session.set_language(LanguageId::TypeScript);
        assert!(session.toggle_fold(1));

        // Asking for 10 visible rows must return 10 visible rows (line 1 + lines after fold),
        // never shrinking to 1 line with 9 empty rows at the bottom!
        let frame = session.viewport_frame(1, 10, 0, 120);
        assert_eq!(frame.lines.len(), 10);
        assert_eq!(frame.lines[0].line_number, 1);
        assert_eq!(frame.lines[1].line_number, 23);

        // Long line (> 4096 chars) containing `/*` in the visible slice must NOT turn next line into a comment
        let long_line = format!("const huge = \"/*\"; {}", "x".repeat(5000));
        let doc_text = format!("{long_line}\nexport const clean = 42;\n");
        let mut long_session = EditorSession::from_text(&doc_text);
        long_session.set_language(LanguageId::TypeScript);
        let long_frame = long_session.viewport_frame(1, 5, 0, 80);
        assert_eq!(long_frame.lines[0].raw_length, long_line.chars().count());
        assert!(long_frame.max_line_cols >= 5000);
        // Line 2 (`export const clean = 42;`) must highlight `export` as Keyword, not Comment!
        assert!(
            long_frame.spans[1]
                .iter()
                .any(|s| s.token_kind == crate::highlight::TokenKind::Keyword),
            "Line after >4096-char line lost syntax highlighting: {:?}",
            long_frame.spans[1]
        );
    }

    #[test]
    fn supports_multi_caret_sticky_col_secondary_split_view_and_proportional_minimap() {
        let mut session = EditorSession::from_text("const alpha = 12345;\nx\nconst omega = 67890;");
        session.set_language(LanguageId::TypeScript);

        // Multi-caret movement preserves all carets AND sticky virtual_col across short line 2
        session.set_caret(EditorPosition::new(1, 15));
        session.add_caret(EditorPosition::new(3, 15));
        session.move_carets(
            crate::vscode_ops::MoveDirection::Down,
            crate::vscode_ops::MoveGranularity::Line,
            false,
        );
        assert_eq!(session.carets().len(), 2);
        assert_eq!(session.carets()[0].head, EditorPosition::new(2, 2));
        assert_eq!(session.carets()[0].virtual_col, Some(15));

        // Moving down again restores sticky column 15 on line 3!
        session.set_caret(EditorPosition::new(1, 15));
        session.move_carets(
            crate::vscode_ops::MoveDirection::Down,
            crate::vscode_ops::MoveGranularity::Line,
            false,
        );
        session.move_carets(
            crate::vscode_ops::MoveDirection::Down,
            crate::vscode_ops::MoveGranularity::Line,
            false,
        );
        assert_eq!(session.primary_caret().head, EditorPosition::new(3, 15));

        // Secondary split view edits the same Rope while maintaining an independent caret
        session.set_caret(EditorPosition::new(1, 1));
        session.with_view(Some("secondary"), |view| {
            view.set_caret(EditorPosition::new(3, 1));
            view.insert_text("// split ");
        });
        assert!(session.document().line_text(2).starts_with("// split "));
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));

        // Proportional minimap slice covers 10,000 lines evenly
        let big_text = (1..=10_000)
            .map(|i| format!("line_{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let big_session = EditorSession::from_text(&big_text);
        let slice = big_session.minimap_slice(200);
        assert_eq!(slice.len(), 200);
        assert_eq!(slice.first().map(String::as_str), Some("line_1"));
        assert_eq!(slice.last().map(String::as_str), Some("line_10000"));
    }

    #[test]
    fn opens_raster_images_as_empty_read_only_sessions_without_decoding_binary_bytes() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let png_path = dir.path().join("favicon.png");
        let raw_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x80\xfe\xff\x01binary";
        std::fs::write(&png_path, raw_png).expect("write png");

        let mut session = EditorSession::open_file(&png_path, None).expect("open png");
        assert!(
            session.text().is_empty(),
            "must not decode binary PNG bytes as text"
        );
        assert!(session.is_read_only());
        assert_eq!(
            session.read_only_reason(),
            Some(ReadOnlyReason::BinaryAsset)
        );

        // Attempting to unlock or save must never overwrite the binary image on disk.
        session.set_read_only(false);
        assert!(session.is_read_only());
        let save_err = session
            .atomic_save(None)
            .expect_err("refuse saving binary image as text");
        assert_eq!(save_err.code, DcErrorCode::PermissionDenied);
        assert_eq!(std::fs::read(&png_path).expect("re-read png"), raw_png);

        // Reopening with another encoding keeps the binary image session empty and read-only.
        session
            .reopen_with_encoding(EncodingKind::Windows1252)
            .expect("reopen_with_encoding no-op");
        assert!(session.text().is_empty());
        assert!(session.is_read_only());

        // Missing image file still yields NotFound.
        let missing = EditorSession::open_file(&dir.path().join("missing.webp"), None)
            .expect_err("missing webp");
        assert_eq!(missing.code, DcErrorCode::NotFound);
    }

    #[test]
    fn rejects_unsupported_binary_files_without_loading_into_editor() {
        let dir = tempfile::TempDir::new().expect("temp dir");

        let webm_path = dir.path().join("demo.webm");
        std::fs::write(&webm_path, b"\x1a\x45\xdf\xa3\x00\x00\x00\x20webm").expect("write webm");
        let webm_err =
            EditorSession::open_file(&webm_path, None).expect_err("must reject webm video");
        assert_eq!(webm_err.code, DcErrorCode::InvalidInput);
        assert!(
            webm_err
                .message
                .contains("cannot be displayed in the editor")
        );

        let mp4_path = dir.path().join("recording.mp4");
        std::fs::write(&mp4_path, b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42")
            .expect("write mp4");
        let mp4_err = EditorSession::open_file(&mp4_path, None).expect_err("must reject mp4 video");
        assert_eq!(mp4_err.code, DcErrorCode::InvalidInput);

        let unknown_bin = dir.path().join("blob-without-ext");
        std::fs::write(&unknown_bin, b"\x7fELF\x02\x01\x01\x00\x00\x00binary")
            .expect("write raw binary");
        let bin_err =
            EditorSession::open_file(&unknown_bin, None).expect_err("must reject raw binary blob");
        assert_eq!(bin_err.code, DcErrorCode::InvalidInput);

        // TypeScript files (.ts/.mts/.cts) must still open normally.
        let ts_path = dir.path().join("module.ts");
        std::fs::write(&ts_path, "export const x = 42;\n").expect("write ts");
        let ts_session = EditorSession::open_file(&ts_path, None).expect("open ts");
        assert_eq!(ts_session.text(), "export const x = 42;\n");
    }

    #[test]
    fn apply_batch_edits_handles_utf16_emojis_auto_import_and_single_undo() {
        let original = "#!/usr/bin/env node\nimport { a } from './a';\n\nconst 🚀ü = comp;\n";
        let mut session = EditorSession::from_text(original);

        // Line 4: "const " (6) + "🚀" (2 UTF-16 units) + "ü" (1) + " = " (3) = 12 UTF-16 -> col 13 (1-based)
        // "comp" spans UTF-16 cols 13..17 (1-based)
        session.apply_batch_edits(
            &[
                BatchTextEdit {
                    start: EditorPosition::new(3, 1),
                    end: EditorPosition::new(3, 1),
                    new_text: "import { computeTotal } from './math';\n".to_owned(),
                    utf16_columns: true,
                },
                BatchTextEdit {
                    start: EditorPosition::new(4, 13),
                    end: EditorPosition::new(4, 17),
                    new_text: "computeTotal".to_owned(),
                    utf16_columns: true,
                },
            ],
            Some(1),
        );

        assert_eq!(
            session.text(),
            "#!/usr/bin/env node\nimport { a } from './a';\nimport { computeTotal } from './math';\n\nconst 🚀ü = computeTotal;\n"
        );
        // Caret should be right after "computeTotal" on shifted line 5!
        // Scalar col: "const " (6) + "🚀" (1) + "ü" (1) + " = " (3) + "computeTotal" (12) = 23 -> 1-based col 24
        assert_eq!(session.primary_caret().head, EditorPosition::new(5, 24));

        // A single undo reverts BOTH the completion and the auto-import!
        assert!(session.undo());
        assert_eq!(session.text(), original);
    }

    #[test]
    fn records_incremental_change_journal_with_utf8_and_utf16_columns_for_emoji_and_cjk() {
        let mut session =
            EditorSession::from_text("const 🚀 = 日本語(e\u{0301});\nlet next = 1;\n");
        session.set_language(LanguageId::TypeScript);
        assert!(!session.has_pending_changes());

        // Replace `日本語` on line 1 (1-based scalar cols 11..14) with `sum`
        session.replace_pos_range(
            EditorPosition::new(1, 11),
            EditorPosition::new(1, 14),
            "sum",
        );
        let events = session.drain_pending_changes();
        assert_eq!(events.len(), 1);
        let DocumentMutationEvent::Incremental { changes } = &events[0] else {
            panic!("expected incremental mutation");
        };
        assert_eq!(changes.len(), 1);
        let c = &changes[0];
        // "const " (6 bytes, 6 u16, 6 chars) + "🚀" (4 bytes, 2 u16, 1 char) + " = " (3 bytes, 3 u16, 3 chars)
        assert_eq!(c.start_line, 0);
        assert_eq!(c.start_col, 10);
        assert_eq!(c.start_utf8_col, 13);
        assert_eq!(c.start_utf16_col, 11);
        // "日本語" = 3 chars, 9 UTF-8 bytes, 3 UTF-16 code units
        assert_eq!(c.end_line, 0);
        assert_eq!(c.end_col, 13);
        assert_eq!(c.end_utf8_col, 22);
        assert_eq!(c.end_utf16_col, 14);
        assert_eq!(c.new_text, "sum");

        // Undo & Redo must also emit exact incremental change records
        assert!(session.undo());
        let undo_events = session.drain_pending_changes();
        assert_eq!(undo_events.len(), 1);
        let DocumentMutationEvent::Incremental {
            changes: undo_changes,
        } = &undo_events[0]
        else {
            panic!("expected undo incremental mutation");
        };
        assert_eq!(undo_changes[0].new_text, "日本語");
        assert_eq!(undo_changes[0].start_utf16_col, 11);
        assert_eq!(undo_changes[0].end_utf16_col, 14);

        assert!(session.redo());
        let redo_events = session.drain_pending_changes();
        assert_eq!(redo_events.len(), 1);
    }

    #[test]
    fn merges_semantic_tokens_into_viewport_frame_with_emoji_offsets_and_clipping() {
        let mut session =
            EditorSession::from_text("const 🚀 = deprecatedFn(param);\nconst ok = 1;\n");
        session.set_language(LanguageId::TypeScript);

        // Scalar columns on line 0: "const " (6) + "🚀" (1) + " = " (3) = 10 -> "deprecatedFn" is 10..22
        session.set_semantic_tokens(vec![
            SemanticTokenSpan {
                line: 0,
                start_col: 10,
                length: 12,
                token_type: SemanticTokenType::Function,
                modifiers: vec![SemanticTokenModifier::Deprecated],
            },
            SemanticTokenSpan {
                line: 0,
                start_col: 23,
                length: 5,
                token_type: SemanticTokenType::Parameter,
                modifiers: vec![SemanticTokenModifier::Readonly],
            },
        ]);

        let frame = session.viewport_frame(1, 5, 0, 80);
        let fn_span = frame.spans[0]
            .iter()
            .find(|s| s.start_col == 10 && s.end_col == 22)
            .expect("semantic function span in viewport frame");
        assert_eq!(fn_span.semantic_type, Some(SemanticTokenType::Function));
        assert_eq!(
            fn_span.semantic_modifiers,
            vec![SemanticTokenModifier::Deprecated]
        );

        let param_span = frame.spans[0]
            .iter()
            .find(|s| s.start_col == 23 && s.end_col == 28)
            .expect("semantic parameter span in viewport frame");
        assert_eq!(param_span.semantic_type, Some(SemanticTokenType::Parameter));
        assert_eq!(
            param_span.semantic_modifiers,
            vec![SemanticTokenModifier::Readonly]
        );

        // Horizontal scroll clipping shifts semantic spans accurately by first_col
        let scrolled = session.viewport_frame(1, 5, 8, 20);
        let clipped_fn = scrolled.spans[0]
            .iter()
            .find(|s| s.semantic_type == Some(SemanticTokenType::Function))
            .expect("clipped semantic span");
        assert_eq!(clipped_fn.start_col, 2);
        assert_eq!(clipped_fn.end_col, 14);
    }

    #[test]
    fn lsp_fold_ranges_drive_toggle_hidden_lines_and_viewport_frame() {
        use crate::folding::{FoldKind, FoldRange};

        let mut session = EditorSession::from_text(
            "// custom-section-start\nconst a = 1;\nconst b = 2;\nconst c = 3;\n// custom-section-end\nconst tail = 4;",
        );
        session.set_language(LanguageId::TypeScript);

        // Install an LSP-specific custom region fold (not recognized by heuristic AST folding)
        // with a custom end_line = 5.
        session.set_lsp_fold_ranges(vec![FoldRange {
            start_line: 1,
            end_line: 5,
            kind: FoldKind::Region,
            label: "region (4 lines)".to_owned(),
            collapsed: false,
        }]);

        assert_eq!(session.fold_ranges().len(), 1);
        assert_eq!(session.fold_ranges()[0].start_line, 1);
        assert_eq!(session.fold_ranges()[0].end_line, 5);
        assert_eq!(session.fold_ranges()[0].kind, FoldKind::Region);

        // Collapse via toggle_fold -> lines 2..=5 must be hidden in hidden_line_set & viewport_frame.
        assert!(session.toggle_fold(1));
        let hidden = session.hidden_line_set();
        assert_eq!(hidden, [2, 3, 4, 5].into_iter().collect());

        let collapsed_frame = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(collapsed_frame.folded_line_starts, vec![1]);
        let visible_line_numbers: Vec<usize> = collapsed_frame
            .lines
            .iter()
            .map(|l| l.line_number)
            .collect();
        assert_eq!(visible_line_numbers, vec![1, 6]);

        // Unfold again -> all lines reappear.
        assert!(!session.toggle_fold(1));
        assert!(session.hidden_line_set().is_empty());
        let expanded_frame = session.viewport_frame(1, 10, 0, 80);
        assert!(expanded_frame.folded_line_starts.is_empty());
        assert_eq!(expanded_frame.lines.len(), 6);
    }

    #[test]
    fn viewport_frame_reports_authoritative_document_revision_across_edits_and_undo() {
        let mut session = EditorSession::from_text("const a = 1;\n");
        let f0 = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(f0.document_revision, session.document().revision());

        // Empty undo must NOT bump revision (frontend stays synchronized via frame.document_revision).
        session.undo();
        let f_empty_undo = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(f_empty_undo.document_revision, f0.document_revision);

        // Real edit increments revision.
        session.insert_text("// comment\n");
        let f1 = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(f1.document_revision, session.document().revision());
        assert!(f1.document_revision > f0.document_revision);

        // Undo updates revision to exact authoritative Document::revision().
        session.undo();
        let f2 = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(f2.document_revision, session.document().revision());
        assert_ne!(f2.document_revision, f1.document_revision);

        // Redo updates revision again.
        session.redo();
        let f3 = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(f3.document_revision, session.document().revision());
        assert_ne!(f3.document_revision, f2.document_revision);
    }

    #[test]
    fn session_applies_manifest_editor_config_for_indent_comments_and_brackets() {
        let go_session = EditorSession::from_document(
            Document::from_text("package main\nfunc main() {}\n")
                .with_path(std::path::PathBuf::from("cmd/main.go")),
        );
        assert_eq!(go_session.language_pack_id(), Some("go"));
        assert!(
            go_session.indent_style().use_tabs,
            "Go manifest specifies useTabs: true"
        );
        assert_eq!(go_session.indent_style().size, 4);
        let go_cfg = go_session.editor_config().expect("go editor_config");
        assert_eq!(go_cfg.line_comment.as_deref(), Some("//"));
        assert!(!go_cfg.brackets.is_empty());

        let mut lua_session = EditorSession::from_document(
            Document::from_text("local x = 1\n").with_path(std::path::PathBuf::from("init.lua")),
        );
        assert!(!lua_session.indent_style().use_tabs);
        assert_eq!(lua_session.indent_style().size, 2);
        assert!(toggle_line_comment(&mut lua_session));
        assert!(lua_session.document().text().starts_with("-- local x = 1"));
    }

    #[test]
    fn configurable_tab_width_2_4_8_updates_display_width_visual_columns_and_editorconfig() {
        let mut session = EditorSession::from_text("\tlet x = 1;\nab\tc");

        for (tab_width, expected_line1_w, expected_line2_col) in
            [(2_u8, 12, 5), (4_u8, 14, 5), (8_u8, 18, 9)]
        {
            session.set_tab_size(tab_width);
            let frame = session.viewport_frame(1, 5, 0, 80);
            assert_eq!(frame.tab_size, tab_width);
            assert_eq!(frame.lines[0].display_width, expected_line1_w);
            // Line 2 is `ab\tc`: column 4 (after `\t`) snaps to next tab stop multiple + 1.
            assert_eq!(
                session.visual_column_at(EditorPosition::new(2, 4)),
                expected_line2_col
            );
        }

        let props = EditorConfigProps {
            indent_style: Some("tab".to_owned()),
            indent_size: Some(4),
            tab_width: Some(8),
            end_of_line: Some("crlf".to_owned()),
            ..EditorConfigProps::default()
        };
        session.apply_editorconfig(&props);
        assert!(session.indent_style().use_tabs);
        assert_eq!(session.indent_style().size, 4);
        assert_eq!(session.tab_size(), 8);
        assert_eq!(session.line_ending(), LineEnding::Crlf);

        // Changing visual tab_size directly must preserve an explicit indent_size.
        session.set_tab_size(6);
        assert_eq!(session.tab_size(), 6);
        assert_eq!(session.indent_style().size, 4);
    }

    #[test]
    fn viewport_frame_flags_rtl_lines_and_trojan_source_findings() {
        let src = "const ok = 1;\nconst rtl = \"مرحبا\";\nconst bad = \"\u{202E}admin\";\n";
        let session = EditorSession::from_text(src);
        let frame = session.viewport_frame(1, 10, 0, 120);
        assert!(!frame.lines[0].has_rtl);
        assert!(frame.lines[1].has_rtl);
        assert!(!frame.lines[2].has_rtl);
        assert_eq!(frame.text_safety_findings.len(), 1);
        assert_eq!(frame.text_safety_findings[0].line_number, 3);
        assert_eq!(frame.text_safety_findings[0].code_point, "U+202E");
    }
}
