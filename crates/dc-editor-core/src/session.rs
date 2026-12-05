//! Editor session state: multi-caret, block selection, virtual space, grapheme layout,
//! and bounded `O(visible_rows * visible_cols)` viewport frame rendering.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/editor/layout.rs`, `model.rs`, `mod.rs`).

use crate::deco::{Bias, DecorationStore, EditMap, FrameDecoration};
use crate::document::{
    CoalesceKind, Document, EditDelta, EditorPosition, EncodingKind, LineEnding,
};
use crate::extras::{FrameColorSwatch, detect_runnable_script, extract_css_colors};
use crate::highlight::{HighlightSpan, Highlighter, LanguageId};
use crate::read_only_encoding::{ReadOnlyReason, detect_read_only_reason};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_FULL_LINE_LEX_CHARS: usize = 4096;

/// Caret with optional selection (`anchor != head`) and optional virtual column past line end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caret {
    pub anchor: EditorPosition,
    pub head: EditorPosition,
    #[serde(skip_serializing_if = "Option::is_none")]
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

/// Indentation settings for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    pub fn unit_str(self) -> String {
        if self.use_tabs {
            "\t".to_owned()
        } else {
            " ".repeat(usize::from(self.size.max(1)))
        }
    }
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameLine {
    pub line_number: usize,
    pub text: String,
    pub display_width: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runnable_script: Option<String>,
}

/// Bounded viewport snapshot sent across IPC.
///
/// Payload size is strictly proportional to `visible_rows * visible_cols`, independent of file size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportFrame {
    pub total_lines: usize,
    pub first_line: usize,
    pub first_col: usize,
    pub line_ending: LineEnding,
    pub encoding: EncodingKind,
    pub dirty: bool,
    pub language: LanguageId,
    pub indent_style: IndentStyle,
    /// Primary caret head position (kept for direct status bar & backwards compatibility).
    pub caret: EditorPosition,
    pub carets: Vec<Caret>,
    pub lines: Vec<FrameLine>,
    /// Highlight spans aligned 1:1 with `lines`.
    pub spans: Vec<Vec<HighlightSpan>>,
    pub decorations: Vec<FrameDecoration>,
    pub colors: Vec<FrameColorSwatch>,
}

/// Computes terminal/monospace display column width of `text` using Unicode grapheme clusters.
pub fn grapheme_display_width(text: &str) -> usize {
    text.graphemes(true)
        .map(|g| if g == "\t" { 4 } else { g.width() })
        .sum()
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

/// Interactive editing session owning a `Document`, carets, highlighting, and decorations.
#[derive(Debug, Clone)]
pub struct EditorSession {
    pub(crate) document: Document,
    pub(crate) carets: Vec<Caret>,
    pub(crate) block_selection: Option<(EditorPosition, EditorPosition)>,
    pub(crate) virtual_space: bool,
    pub(crate) scroll: ScrollOffset,
    pub(crate) indent_style: IndentStyle,
    pub(crate) highlighter: Highlighter,
    pub(crate) decorations: DecorationStore,
    pub(crate) read_only: bool,
    pub(crate) read_only_reason: Option<ReadOnlyReason>,
}

impl EditorSession {
    pub fn from_text(text: &str) -> Self {
        Self::from_document(Document::from_text(text))
    }

    pub fn from_document(document: Document) -> Self {
        let language = document
            .path()
            .map(LanguageId::from_path)
            .unwrap_or(LanguageId::PlainText);
        Self {
            document,
            carets: vec![Caret::at(EditorPosition::new(1, 1))],
            block_selection: None,
            virtual_space: false,
            scroll: ScrollOffset::default(),
            indent_style: IndentStyle::default(),
            highlighter: Highlighter::new(language),
            decorations: DecorationStore::new(),
            read_only: false,
            read_only_reason: None,
        }
    }

    pub fn open_file(path: &Path, cancel: Option<&AtomicBool>) -> DcResult<Self> {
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
            }
        }
        Ok(())
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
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
    pub fn set_read_only(&mut self, read_only: bool) {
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

    pub fn set_language(&mut self, language: LanguageId) {
        self.highlighter.set_language(language);
    }

    pub fn indent_style(&self) -> IndentStyle {
        self.indent_style
    }

    pub fn set_indent_style(&mut self, indent_style: IndentStyle) {
        self.indent_style = indent_style;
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

        let deltas = self.document.apply_edits(edits, coalesce);
        self.decorations.track_edit(&deltas);
        self.highlighter.invalidate_from_line(earliest_line);

        let map = EditMap::new(&deltas);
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
        self.normalize_carets();
        deltas
    }

    pub fn undo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(deltas) = self.document.undo() else {
            return false;
        };
        self.sync_after_history_deltas(&deltas);
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(deltas) = self.document.redo() else {
            return false;
        };
        self.sync_after_history_deltas(&deltas);
        true
    }

    fn sync_after_history_deltas(&mut self, deltas: &[EditDelta]) {
        self.decorations.track_edit(deltas);
        let earliest_char = deltas.iter().map(|d| d.0).min().unwrap_or(0);
        let earliest_line = self
            .document
            .char_to_pos(earliest_char)
            .line
            .saturating_sub(1);
        self.highlighter.invalidate_from_line(earliest_line);
        if let Some(&(start, _, inserted)) = deltas.last() {
            let pos = self.document.char_to_pos(start + inserted);
            self.carets = vec![Caret::at(pos)];
        }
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
    pub fn viewport_frame(
        &self,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> ViewportFrame {
        let total_lines = self.line_count();
        let start_line_1 = first_line.clamp(1, total_lines);
        let start_idx = start_line_1 - 1;
        let end_idx = start_idx.saturating_add(visible_rows).min(total_lines);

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

        let mut lines = Vec::with_capacity(end_idx.saturating_sub(start_idx));
        let mut spans = Vec::with_capacity(end_idx.saturating_sub(start_idx));
        let mut colors = Vec::new();

        for line_idx in start_idx..end_idx {
            let line_number = line_idx + 1;
            let raw_len = self.document.line_len_chars(line_idx);
            let slice_start = first_col.min(raw_len);
            let slice_end = slice_start.saturating_add(visible_cols).min(raw_len);

            // O(log N + visible_cols) rope slice for ultra-long minified lines.
            let line_slice = self.document.rope().line(line_idx);
            let visible_text = if slice_start < slice_end {
                line_slice.slice(slice_start..slice_end).to_string()
            } else {
                String::new()
            };
            let display_width = grapheme_display_width(&visible_text);

            let (line_spans, next_state) = if raw_len <= MAX_FULL_LINE_LEX_CHARS {
                let full_line = self.document.line_text(line_idx);
                let res = self.highlighter.highlight_line_clipped(
                    &full_line,
                    lex_state,
                    first_col,
                    visible_cols,
                );
                if matches!(
                    self.language(),
                    LanguageId::Css
                        | LanguageId::Html
                        | LanguageId::Svelte
                        | LanguageId::TypeScript
                        | LanguageId::JavaScript
                        | LanguageId::Json
                ) {
                    let col_end = first_col.saturating_add(visible_cols);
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
                let res = self.highlighter.highlight_line_clipped(
                    &visible_text,
                    lex_state,
                    0,
                    visible_cols,
                );
                for swatch in extract_css_colors(&visible_text) {
                    colors.push(FrameColorSwatch {
                        line_number,
                        start_col: swatch.start_col,
                        end_col: swatch.end_col,
                        hex: swatch.hex,
                        raw: swatch.raw,
                    });
                }
                res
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
                runnable_script,
            });
            spans.push(line_spans);
        }

        let decorations = self.decorations.project_viewport(
            &self.document,
            start_idx,
            end_idx,
            first_col,
            visible_cols,
        );

        ViewportFrame {
            total_lines,
            first_line: start_line_1,
            first_col,
            line_ending: self.document.line_ending(),
            encoding: self.document.encoding(),
            dirty: self.document.is_dirty(),
            language: self.language(),
            indent_style: self.indent_style,
            caret: self.primary_caret().head,
            carets: self.carets.clone(),
            lines,
            spans,
            decorations,
            colors,
        }
    }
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
}
