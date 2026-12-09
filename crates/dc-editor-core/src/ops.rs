//! Full Edit menu editing operations: multi-caret text editing, line transformations,
//! indentation conversion, and progressive word/expression/line selection.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/editor/ops.rs`, `expand.rs`, `words.rs`).

use crate::document::{CoalesceKind, EditorPosition};
use crate::session::{Caret, EditorSession, next_grapheme_col, prev_grapheme_col};

impl EditorSession {
    /// Inserts `text` at every active caret, replacing any active selection and padding virtual space.
    pub fn insert_text(&mut self, text: &str) {
        if self.read_only {
            return;
        }
        if text.is_empty() && self.carets.iter().all(Caret::is_empty) {
            return;
        }
        let coalesce = if self.carets.len() == 1
            && self.carets[0].is_empty()
            && self.carets[0].virtual_col.is_none()
            && !text.contains('\n')
            && text.chars().count() == 1
        {
            CoalesceKind::Insert
        } else {
            CoalesceKind::None
        };

        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            let mut insertion = String::new();
            if let Some(vcol) = caret.virtual_col
                && start == end
                && vcol > caret.head.column
            {
                insertion.push_str(&" ".repeat(vcol - caret.head.column));
            }
            insertion.push_str(text);
            edits.push((start, end, insertion));
        }

        let deltas = self.apply_document_edits(edits, coalesce);
        self.collapse_carets_after_insert(&deltas);
    }

    /// Inserts a newline at each caret, preserving the current line's leading indentation
    /// (and adding one PEP 8 indent level after `:` in Python).
    /// Operates on O(1) bounded `RopeSlice` windows so 50+ MB single lines stay sub-millisecond.
    pub fn insert_newline(&mut self) {
        if self.read_only {
            return;
        }
        const MAX_INDENT_SCAN_CHARS: usize = 256;
        let is_python = self.highlighter.language() == crate::highlight::LanguageId::Python;
        let indent_unit = self.indent_style.unit_str();
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            let line_idx = caret.ordered().0.line.saturating_sub(1);
            let col0 = caret.ordered().0.column.saturating_sub(1);
            let line_len = self.document.line_len_chars(line_idx);
            let clamped_col0 = col0.min(line_len);

            // Scan only up to MAX_INDENT_SCAN_CHARS at the start of the line via RopeSlice.
            let line_slice = self.document.rope().line(line_idx);
            let lead_cap = clamped_col0.min(MAX_INDENT_SCAN_CHARS);
            let mut indent = String::new();
            for ch in line_slice.slice(0..lead_cap).chars() {
                if ch == ' ' || ch == '\t' {
                    indent.push(ch);
                } else {
                    break;
                }
            }
            if is_python && clamped_col0 > 0 {
                // Only inspect the bounded window before the caret (comments/trailing `:` fit in 512 chars).
                let py_start = clamped_col0.saturating_sub(512);
                let prefix_before_caret = line_slice.slice(py_start..clamped_col0).to_string();
                if python_line_opens_block(&prefix_before_caret) {
                    indent.push_str(&indent_unit);
                }
            }
            edits.push((start, end, format!("\n{indent}")));
        }
        let deltas = self.apply_document_edits(edits, CoalesceKind::None);
        self.collapse_carets_after_insert(&deltas);
    }

    /// Grapheme-aware backward deletion across all carets (deletes selection if non-empty).
    /// Operates on a bounded local `RopeSlice` window so 50+ MB single lines stay O(1).
    pub fn delete_backward(&mut self) {
        if self.read_only {
            return;
        }
        const LOCAL_WINDOW: usize = 64;
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            if start < end {
                edits.push((start, end, String::new()));
            } else if start > 0 {
                let pos = self.document.char_to_pos(start);
                if pos.column > 1 {
                    let line_idx = pos.line - 1;
                    let line_len = self.document.line_len_chars(line_idx);
                    let col0 = (pos.column - 1).min(line_len);
                    let win_start = col0.saturating_sub(LOCAL_WINDOW);
                    let win_end = (col0 + LOCAL_WINDOW).min(line_len);
                    let local = self
                        .document
                        .rope()
                        .line(line_idx)
                        .slice(win_start..win_end)
                        .to_string();
                    let rel_col1 = (col0 - win_start) + 1;
                    let prev_rel_col1 = prev_grapheme_col(&local, rel_col1);
                    let prev_col = win_start + prev_rel_col1;
                    let prev_char = self
                        .document
                        .pos_to_char(EditorPosition::new(pos.line, prev_col));
                    edits.push((prev_char, start, String::new()));
                } else {
                    // Delete preceding '\n'
                    edits.push((start - 1, start, String::new()));
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        let coalesce = if self.carets.len() == 1 && self.carets[0].is_empty() {
            CoalesceKind::DeleteBackward
        } else {
            CoalesceKind::None
        };
        let deltas = self.apply_document_edits(edits, coalesce);
        self.collapse_carets_after_insert(&deltas);
    }

    /// Alias for [`Self::delete_backward`] matching standard keyboard backspace terminology.
    pub fn backspace(&mut self) {
        self.delete_backward();
    }

    /// Grapheme-aware forward deletion across all carets (deletes selection if non-empty).
    /// Operates on a bounded local `RopeSlice` window so 50+ MB single lines stay O(1).
    pub fn delete_forward(&mut self) {
        if self.read_only {
            return;
        }
        const LOCAL_WINDOW: usize = 64;
        let doc_len = self.document.len_chars();
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            if start < end {
                edits.push((start, end, String::new()));
            } else if start < doc_len {
                let pos = self.document.char_to_pos(start);
                let line_idx = pos.line - 1;
                let line_len = self.document.line_len_chars(line_idx);
                if pos.column <= line_len {
                    let col0 = pos.column - 1;
                    let win_start = col0.saturating_sub(LOCAL_WINDOW);
                    let win_end = (col0 + LOCAL_WINDOW).min(line_len);
                    let local = self
                        .document
                        .rope()
                        .line(line_idx)
                        .slice(win_start..win_end)
                        .to_string();
                    let rel_col1 = (col0 - win_start) + 1;
                    let next_rel_col1 = next_grapheme_col(&local, rel_col1);
                    let next_col = win_start + next_rel_col1;
                    let next_char = self
                        .document
                        .pos_to_char(EditorPosition::new(pos.line, next_col));
                    edits.push((start, next_char, String::new()));
                } else {
                    // Delete trailing '\n'
                    edits.push((start, start + 1, String::new()));
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        let coalesce = if self.carets.len() == 1 && self.carets[0].is_empty() {
            CoalesceKind::DeleteForward
        } else {
            CoalesceKind::None
        };
        let deltas = self.apply_document_edits(edits, coalesce);
        self.collapse_carets_after_insert(&deltas);
    }

    /// Duplicates each active selection inline, or duplicates touched lines below if carets are empty.
    pub fn duplicate_line_or_selection(&mut self) {
        let any_selection = self.carets.iter().any(|c| !c.is_empty());
        if any_selection {
            let mut edits = Vec::with_capacity(self.carets.len());
            for caret in &self.carets {
                let (start, end) = caret.char_range(&self.document);
                if start < end {
                    let selected = self.document.slice_chars(start, end);
                    edits.push((end, end, selected));
                } else {
                    let line_idx = caret.head.line.saturating_sub(1);
                    let line_text = self.document.line_text(line_idx);
                    let (_, line_end) = self.document.line_char_range(line_idx);
                    edits.push((line_end, line_end, format!("\n{line_text}")));
                }
            }
            self.apply_document_edits(edits, CoalesceKind::None);
        } else {
            let line_indices = self.selected_line_indices();
            let mut edits = Vec::with_capacity(line_indices.len());
            for line_idx in line_indices {
                let text = self.document.line_text(line_idx);
                let (_, line_end) = self.document.line_char_range(line_idx);
                edits.push((line_end, line_end, format!("\n{text}")));
            }
            let deltas = self.apply_document_edits(edits, CoalesceKind::None);
            self.collapse_carets_after_insert(&deltas);
        }
    }

    /// Joins selected lines (or the current line with the following line) separated by a single space.
    pub fn join_lines(&mut self) {
        let mut line_indices = self.selected_line_indices();
        if line_indices.is_empty() {
            return;
        }
        if line_indices.len() == 1 {
            let first = line_indices[0];
            if first + 1 >= self.line_count() {
                return;
            }
            line_indices.push(first + 1);
        }

        let first_line = line_indices[0];
        let last_line = line_indices[line_indices.len() - 1];
        let (range_start, _) = self.document.line_char_range(first_line);
        let (_, range_end) = self.document.line_char_range(last_line);

        let mut joined = self.document.line_text(first_line);
        for line_idx in (first_line + 1)..=last_line {
            let next = self.document.line_text(line_idx);
            let trimmed = next.trim_start();
            if !trimmed.is_empty() {
                if !joined.is_empty() && !joined.ends_with(' ') {
                    joined.push(' ');
                }
                joined.push_str(trimmed);
            }
        }

        let deltas =
            self.apply_document_edits(vec![(range_start, range_end, joined)], CoalesceKind::None);
        self.collapse_carets_after_insert(&deltas);
    }

    /// Toggles uppercase/lowercase on active selections or the word under each caret.
    pub fn toggle_case(&mut self) {
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (mut start, mut end) = caret.char_range(&self.document);
            if start == end {
                let (w_start, w_end) = self.word_char_range_at(caret.head);
                start = w_start;
                end = w_end;
            }
            if start < end {
                let slice = self.document.slice_chars(start, end);
                let has_lower = slice.chars().any(char::is_lowercase);
                let toggled = if has_lower {
                    slice.to_uppercase()
                } else {
                    slice.to_lowercase()
                };
                edits.push((start, end, toggled));
            }
        }
        if !edits.is_empty() {
            self.apply_document_edits(edits, CoalesceKind::None);
        }
    }

    /// Sorts selected lines (or all lines when no multi-line selection exists).
    pub fn sort_lines(&mut self, ascending: bool) {
        let (first_line, last_line) = self.target_line_span_for_bulk_op();
        let (range_start, _) = self.document.line_char_range(first_line);
        let (_, range_end) = self.document.line_char_range(last_line);

        let mut lines: Vec<String> = (first_line..=last_line)
            .map(|idx| self.document.line_text(idx))
            .collect();
        lines.sort_by(|a, b| {
            let cmp = a
                .to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b));
            if ascending { cmp } else { cmp.reverse() }
        });

        let replacement = lines.join("\n");
        self.apply_document_edits(
            vec![(range_start, range_end, replacement)],
            CoalesceKind::None,
        );
    }

    /// Reverses the order of selected lines (or all lines when no multi-line selection exists).
    pub fn reverse_lines(&mut self) {
        let (first_line, last_line) = self.target_line_span_for_bulk_op();
        let (range_start, _) = self.document.line_char_range(first_line);
        let (_, range_end) = self.document.line_char_range(last_line);

        let mut lines: Vec<String> = (first_line..=last_line)
            .map(|idx| self.document.line_text(idx))
            .collect();
        lines.reverse();

        let replacement = lines.join("\n");
        self.apply_document_edits(
            vec![(range_start, range_end, replacement)],
            CoalesceKind::None,
        );
    }

    /// Swaps the current line with the line below (or above if on the last line).
    pub fn transpose_lines(&mut self) {
        if self.line_count() < 2 {
            return;
        }
        let cur_idx = self.primary_caret().head.line.saturating_sub(1);
        let (a_idx, b_idx) = if cur_idx + 1 < self.line_count() {
            (cur_idx, cur_idx + 1)
        } else {
            (cur_idx - 1, cur_idx)
        };
        let (range_start, _) = self.document.line_char_range(a_idx);
        let (_, range_end) = self.document.line_char_range(b_idx);
        let line_a = self.document.line_text(a_idx);
        let line_b = self.document.line_text(b_idx);
        let swapped = format!("{line_b}\n{line_a}");
        self.apply_document_edits(vec![(range_start, range_end, swapped)], CoalesceKind::None);
    }

    /// Indents every line touched by active carets using the session's `IndentStyle`.
    pub fn indent_lines(&mut self) {
        let unit = self.indent_style.unit_str();
        let line_indices = self.selected_line_indices();
        let edits: Vec<(usize, usize, String)> = line_indices
            .into_iter()
            .map(|idx| {
                let (line_start, _) = self.document.line_char_range(idx);
                (line_start, line_start, unit.clone())
            })
            .collect();
        self.apply_document_edits(edits, CoalesceKind::None);
    }

    /// Removes one indentation level from every line touched by active carets.
    pub fn unindent_lines(&mut self) {
        let tab_width = usize::from(self.indent_style.size.max(1));
        let line_indices = self.selected_line_indices();
        let mut edits = Vec::new();
        for idx in line_indices {
            let text = self.document.line_text(idx);
            let remove_chars = if text.starts_with('\t') {
                1
            } else {
                text.chars()
                    .take(tab_width)
                    .take_while(|c| *c == ' ')
                    .count()
            };
            if remove_chars > 0 {
                let (line_start, _) = self.document.line_char_range(idx);
                edits.push((line_start, line_start + remove_chars, String::new()));
            }
        }
        if !edits.is_empty() {
            self.apply_document_edits(edits, CoalesceKind::None);
        }
    }

    /// Converts leading indentation between spaces and tabs across selected lines or entire document.
    pub fn convert_indents(&mut self, to_tabs: bool) {
        if self.enforce_writable().is_err() {
            return;
        }
        let tab_width = usize::from(self.indent_style.size.max(1));
        let (first_line, last_line) = self.target_line_span_for_bulk_op();
        let mut edits = Vec::new();

        for idx in first_line..=last_line {
            let line = self.document.line_text(idx);
            let lead_chars = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            if lead_chars == 0 {
                continue;
            }
            let lead_str: String = line.chars().take(lead_chars).collect();
            let visual_spaces: usize = lead_str
                .chars()
                .map(|c| if c == '\t' { tab_width } else { 1 })
                .sum();
            let converted = if to_tabs {
                let tabs = visual_spaces / tab_width;
                let rem = visual_spaces % tab_width;
                format!("{}{}", "\t".repeat(tabs), " ".repeat(rem))
            } else {
                " ".repeat(visual_spaces)
            };
            if converted != lead_str {
                let (line_start, _) = self.document.line_char_range(idx);
                edits.push((line_start, line_start + lead_chars, converted));
            }
        }

        self.indent_style.use_tabs = to_tabs;
        if !edits.is_empty() {
            self.apply_document_edits(edits, CoalesceKind::None);
        }
    }

    /// Progressive double/triple-click selection:
    /// caret -> word -> dotted/scoped expression -> line content -> full line (with newline).
    pub fn expand_word_selection(&mut self) {
        let mut updated = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (cur_start, cur_end) = caret.char_range(&self.document);
            let line_idx = caret.head.line.saturating_sub(1);
            let (line_start, line_end) = self.document.line_char_range(line_idx);
            let (full_start, full_end) = self.document.line_full_char_range(line_idx);

            let (w_start, w_end) = self.word_char_range_at(caret.head);
            let (expr_start, expr_end) = self.expr_char_range_at(caret.head);

            let (next_start, next_end) = if (cur_start, cur_end) == (w_start, w_end)
                || (cur_start < w_start && cur_end > w_end)
            {
                if (expr_start < cur_start || expr_end > cur_end) && expr_start < expr_end {
                    (expr_start, expr_end)
                } else if cur_start > line_start || cur_end < line_end {
                    (line_start, line_end)
                } else if full_end > cur_end {
                    (full_start, full_end)
                } else {
                    (0, self.document.len_chars())
                }
            } else if cur_start == cur_end && w_start < w_end {
                (w_start, w_end)
            } else if cur_start > line_start || cur_end < line_end {
                (line_start, line_end)
            } else if full_end > cur_end {
                (full_start, full_end)
            } else {
                (0, self.document.len_chars())
            };

            updated.push(Caret::selection(
                self.document.char_to_pos(next_start),
                self.document.char_to_pos(next_end),
            ));
        }
        self.carets = updated;
        self.normalize_carets();
    }

    fn collapse_carets_after_insert(&mut self, deltas: &[(usize, usize, usize)]) {
        if deltas.is_empty() {
            return;
        }
        let mut shift: isize = 0;
        let mut next_carets = Vec::with_capacity(deltas.len());
        for &(from, to, inserted) in deltas {
            let new_start = (from as isize + shift).max(0) as usize;
            let caret_char = (new_start + inserted).min(self.document.len_chars());
            next_carets.push(Caret::at(self.document.char_to_pos(caret_char)));
            shift += inserted as isize - (to.saturating_sub(from)) as isize;
        }
        self.carets = next_carets;
        self.normalize_carets();
    }

    fn target_line_span_for_bulk_op(&self) -> (usize, usize) {
        let selected = self.selected_line_indices();
        let has_multi_line_selection =
            selected.len() > 1 || self.carets.iter().any(|c| !c.is_empty());
        if has_multi_line_selection && !selected.is_empty() {
            (selected[0], selected[selected.len() - 1])
        } else {
            (0, self.line_count().saturating_sub(1))
        }
    }

    fn word_char_range_at(&self, pos: EditorPosition) -> (usize, usize) {
        self.scan_line_class(pos, |c| c.is_alphanumeric() || c == '_' || c == '$')
    }

    fn expr_char_range_at(&self, pos: EditorPosition) -> (usize, usize) {
        self.scan_line_class(pos, |c| {
            c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | ':' | '-')
        })
    }

    fn scan_line_class<F>(&self, pos: EditorPosition, pred: F) -> (usize, usize)
    where
        F: Fn(char) -> bool,
    {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let line = self.document.line_text(line_idx);
        let chars: Vec<char> = line.chars().collect();
        let (line_start, _) = self.document.line_char_range(line_idx);
        if chars.is_empty() {
            return (line_start, line_start);
        }
        let mut pivot = pos.column.saturating_sub(1).min(chars.len());
        if pivot == chars.len() || !pred(chars[pivot]) {
            if pivot > 0 && pred(chars[pivot - 1]) {
                pivot -= 1;
            } else {
                return (line_start + pivot, line_start + pivot);
            }
        }
        let mut start = pivot;
        while start > 0 && pred(chars[start - 1]) {
            start -= 1;
        }
        let mut end = pivot + 1;
        while end < chars.len() && pred(chars[end]) {
            end += 1;
        }
        (line_start + start, line_start + end)
    }
}

/// Free-function wrappers matching the Edit menu command catalog.
pub fn duplicate_line_or_selection(session: &mut EditorSession) {
    session.duplicate_line_or_selection();
}

pub fn join_lines(session: &mut EditorSession) {
    session.join_lines();
}

pub fn toggle_case(session: &mut EditorSession) {
    session.toggle_case();
}

pub fn sort_lines(session: &mut EditorSession, ascending: bool) {
    session.sort_lines(ascending);
}

pub fn reverse_lines(session: &mut EditorSession) {
    session.reverse_lines();
}

pub fn transpose_lines(session: &mut EditorSession) {
    session.transpose_lines();
}

pub fn indent_lines(session: &mut EditorSession) {
    session.indent_lines();
}

pub fn unindent_lines(session: &mut EditorSession) {
    session.unindent_lines();
}

pub fn convert_indents(session: &mut EditorSession, to_tabs: bool) {
    session.convert_indents(to_tabs);
}

pub fn expand_word_selection(session: &mut EditorSession) {
    session.expand_word_selection();
}

/// Returns `true` when `line_prefix` (text before caret on a Python line) ends with a block-opening
/// colon `:` outside string literals and `#` line comments.
pub(crate) fn python_line_opens_block(line_prefix: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut code_end = line_prefix.len();
    for (idx, ch) in line_prefix.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '#' => {
                code_end = idx;
                break;
            }
            _ => {}
        }
    }
    line_prefix[..code_end].trim_end().ends_with(':')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::IndentStyle;

    #[test]
    fn multi_caret_insert_delete_and_undo_work_atomically() {
        let mut session = EditorSession::from_text("one\ntwo\nthree");
        session.set_caret(EditorPosition::new(1, 1));
        session.add_caret(EditorPosition::new(2, 1));
        session.add_caret(EditorPosition::new(3, 1));

        session.insert_text("- ");
        assert_eq!(session.text(), "- one\n- two\n- three");

        session.delete_backward();
        assert_eq!(session.text(), "-one\n-two\n-three");

        assert!(session.undo());
        assert_eq!(session.text(), "- one\n- two\n- three");
        assert!(session.undo());
        assert_eq!(session.text(), "one\ntwo\nthree");
    }

    #[test]
    fn grapheme_delete_removes_full_cluster() {
        let mut session = EditorSession::from_text("ae\u{0301}b");
        session.set_caret(EditorPosition::new(1, 4));
        session.delete_backward();
        assert_eq!(session.text(), "ab");
    }

    #[test]
    fn edit_menu_line_operations_behave_as_expected() {
        let mut session = EditorSession::from_text("charlie\nalpha\nbeta");
        sort_lines(&mut session, true);
        assert_eq!(session.text(), "alpha\nbeta\ncharlie");

        reverse_lines(&mut session);
        assert_eq!(session.text(), "charlie\nbeta\nalpha");

        session.set_caret(EditorPosition::new(1, 1));
        transpose_lines(&mut session);
        assert_eq!(session.text(), "beta\ncharlie\nalpha");

        session.set_caret(EditorPosition::new(1, 1));
        duplicate_line_or_selection(&mut session);
        assert_eq!(session.text(), "beta\nbeta\ncharlie\nalpha");

        session.set_selection(EditorPosition::new(1, 1), EditorPosition::new(2, 5));
        join_lines(&mut session);
        assert_eq!(session.text(), "beta beta\ncharlie\nalpha");

        session.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 5));
        toggle_case(&mut session);
        assert_eq!(session.text(), "BETA beta\ncharlie\nalpha");
        session.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 5));
        toggle_case(&mut session);
        assert_eq!(session.text(), "beta beta\ncharlie\nalpha");
    }

    #[test]
    fn indent_unindent_and_convert_indents_spaces_tabs() {
        let mut session = EditorSession::from_text("fn main() {\n  println!();\n}");
        session.set_indent_style(IndentStyle {
            use_tabs: false,
            size: 2,
        });
        session.set_selection(EditorPosition::new(2, 1), EditorPosition::new(2, 5));
        indent_lines(&mut session);
        assert_eq!(session.text(), "fn main() {\n    println!();\n}");

        convert_indents(&mut session, true);
        assert_eq!(session.text(), "fn main() {\n\t\tprintln!();\n}");
        assert!(session.indent_style().use_tabs);

        session.set_caret(EditorPosition::new(2, 1));
        unindent_lines(&mut session);
        assert_eq!(session.text(), "fn main() {\n\tprintln!();\n}");

        convert_indents(&mut session, false);
        assert_eq!(session.text(), "fn main() {\n  println!();\n}");
    }

    #[test]
    fn progressive_expand_word_selection_grows_from_word_to_expr_to_line() {
        let mut session = EditorSession::from_text("let value = app.config.theme;\nnext();");
        session.set_caret(EditorPosition::new(1, 19)); // inside "config"

        expand_word_selection(&mut session);
        let (s1, e1) = session.primary_caret().char_range(session.document());
        assert_eq!(session.document().slice_chars(s1, e1), "config");

        expand_word_selection(&mut session);
        let (s2, e2) = session.primary_caret().char_range(session.document());
        assert_eq!(session.document().slice_chars(s2, e2), "app.config.theme");

        expand_word_selection(&mut session);
        let (s3, e3) = session.primary_caret().char_range(session.document());
        assert_eq!(
            session.document().slice_chars(s3, e3),
            "let value = app.config.theme;"
        );

        expand_word_selection(&mut session);
        let (s4, e4) = session.primary_caret().char_range(session.document());
        assert_eq!(
            session.document().slice_chars(s4, e4),
            "let value = app.config.theme;\n"
        );
    }

    #[test]
    fn python_enter_after_colon_indents_four_spaces_pep8() {
        let mut session = EditorSession::from_text("#!/usr/bin/env python3\ndef greet(name):");
        assert_eq!(session.language(), crate::highlight::LanguageId::Python);
        assert_eq!(session.indent_style().size, 4);

        session.set_caret(EditorPosition::new(2, 17));
        session.insert_newline();
        assert_eq!(
            session.text(),
            "#!/usr/bin/env python3\ndef greet(name):\n    "
        );
        assert_eq!(session.primary_caret().head, EditorPosition::new(3, 5));

        // Nested block with trailing comment after colon
        session.insert_text("if name:  # check");
        session.insert_newline();
        assert_eq!(
            session.text(),
            "#!/usr/bin/env python3\ndef greet(name):\n    if name:  # check\n        "
        );
        assert_eq!(session.primary_caret().head, EditorPosition::new(4, 9));
    }
}
