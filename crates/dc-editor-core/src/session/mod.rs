//! Editor session state: multi-caret, block selection, virtual space, grapheme layout,
//! and bounded `O(visible_rows * visible_cols)` viewport frame rendering.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/editor/layout.rs`, `model.rs`, `mod.rs`).

use crate::angular_template::AngularViewportHighlighter;
use crate::bookmarks::{BookmarkLineTracker, TrackedBookmarkLine};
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
use crate::text_context::{TextContextLimits, TextContextSlice};
use crate::text_safety::{TextSafetyFinding, line_has_rtl, scan_line_text_safety};
use crate::treesitter::{
    BackgroundParseJob, EnclosingBlockRange, IncrementalTsState, ts_compute_bracket_color_spans,
    ts_enclosing_block,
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

mod carets_history;
mod editing_ops;
mod lifecycle_folds;
#[cfg(test)]
mod tests;
mod viewport;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub read_only_reason: Option<ReadOnlyReason>,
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
    /// Live in-memory tracked bookmark lines for this buffer (0 extra IPCs per keystroke).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_bookmarks: Vec<TrackedBookmarkLine>,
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
    /// Full bounded viewport frame pushed directly from Rust (e.g. incoming Live Share CRDT edits).
    FrameUpdated {
        buffer_id: String,
        frame: Box<ViewportFrame>,
    },
}

pub use crate::collab_hooks::minimap_slice_from_rope;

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
    pub(crate) bookmarks: BookmarkLineTracker,
}
