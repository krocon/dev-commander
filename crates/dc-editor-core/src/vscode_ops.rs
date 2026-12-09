//! VS Code and WebStorm style power-editing operations: multi-caret navigation (including
//! CamelHumps subword boundaries), clipboard selection/line operations, multi-cursor occurrence
//! commands, line movement/duplication/deletion, case transformations, and auto-closing pairs.

use crate::deco::{Bias, EditMap};
use crate::document::{CoalesceKind, Document, EditorPosition};
use crate::highlight::LanguageId;
use crate::session::{Caret, EditorSession, next_grapheme_col, prev_grapheme_col};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Direction for caret navigation and selection extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveDirection {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
}

/// Movement step granularity for `move_carets`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveGranularity {
    Char,
    Word,
    Subword,
    Line,
    Document,
}

/// Target casing style for `transform_case`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaseTransformKind {
    Upper,
    Lower,
    Title,
    Camel,
    Pascal,
    Snake,
    Kebab,
    ScreamingSnake,
}

impl EditorSession {
    /// Returns the currently selected text for each active caret (empty string for collapsed carets).
    pub fn get_selected_texts(&self) -> Vec<String> {
        self.carets
            .iter()
            .map(|caret| {
                let (start, end) = caret.char_range(&self.document);
                self.document.slice_chars(start, end)
            })
            .collect()
    }

    /// Copies active selections, or copies touched whole lines when all carets are empty.
    ///
    /// Returns `(copied_segments, is_whole_line)`.
    pub fn copy_selection_or_lines(&self) -> (Vec<String>, bool) {
        if self.carets.iter().all(Caret::is_empty) {
            let lines = self
                .selected_line_indices()
                .into_iter()
                .map(|idx| self.document.line_text(idx))
                .collect();
            (lines, true)
        } else {
            (self.get_selected_texts(), false)
        }
    }

    /// Cuts active selections, or cuts touched whole lines when all carets are empty.
    ///
    /// Returns `(cut_segments, is_whole_line)`.
    pub fn cut_selection_or_lines(&mut self) -> (Vec<String>, bool) {
        let (texts, is_whole_line) = self.copy_selection_or_lines();
        if is_whole_line {
            self.delete_lines();
        } else {
            let mut edits = Vec::with_capacity(self.carets.len());
            for caret in &self.carets {
                let (start, end) = caret.char_range(&self.document);
                if start < end {
                    edits.push((start, end, String::new()));
                }
            }
            if !edits.is_empty() {
                let deltas = self.apply_document_edits(edits, CoalesceKind::None);
                collapse_carets_after_deltas(self, &deltas);
            }
        }
        (texts, is_whole_line)
    }

    /// Pastes `lines` across active carets.
    ///
    /// When multiple carets are active and `lines.len() == carets.len()`, distributes lines 1:1
    /// across carets; otherwise inserts `lines.join("\n")` at every caret.
    pub fn paste_lines(&mut self, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        if self.carets.len() > 1 && lines.len() == self.carets.len() {
            let mut edits = Vec::with_capacity(self.carets.len());
            for (caret, text) in self.carets.iter().zip(lines.iter()) {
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
            let deltas = self.apply_document_edits(edits, CoalesceKind::None);
            collapse_carets_after_deltas(self, &deltas);
        } else {
            let joined = lines.join("\n");
            self.insert_text(&joined);
        }
    }

    /// Adds a secondary caret at `pos`, or removes an existing caret at `pos` when `carets.len() > 1`.
    pub fn toggle_caret_at(&mut self, pos: EditorPosition) {
        let (clamped, virtual_col) = self.clamp_position(pos);
        if let Some(idx) = self.carets.iter().position(|c| c.head == clamped) {
            if self.carets.len() > 1 {
                self.carets.remove(idx);
                self.block_selection = None;
                self.document.break_undo_group();
            }
            return;
        }
        self.carets.push(Caret {
            anchor: clamped,
            head: clamped,
            virtual_col,
        });
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
    }

    /// Moves all active carets in `dir` with `granularity`, optionally extending selections.
    ///
    /// Preserves sticky horizontal column (`virtual_col`) during vertical `Up`/`Down` movement
    /// and skips hidden lines inside collapsed folds.
    pub fn move_carets(&mut self, dir: MoveDirection, granularity: MoveGranularity, extend: bool) {
        let hidden = self.hidden_line_set();
        let mut next_carets = Vec::with_capacity(self.carets.len());
        for &caret in &self.carets {
            let is_vertical = matches!(dir, MoveDirection::Up | MoveDirection::Down);
            let sticky_col = if is_vertical {
                caret.virtual_col.unwrap_or(caret.head.column)
            } else {
                caret.head.column
            };

            let mut next_head = if !extend
                && !caret.is_empty()
                && granularity == MoveGranularity::Char
                && matches!(dir, MoveDirection::Left | MoveDirection::Right)
            {
                let (start, end) = caret.ordered();
                if dir == MoveDirection::Left {
                    start
                } else {
                    end
                }
            } else if is_vertical {
                let total = self.document.line_count();
                let mut target_line = caret.head.line;
                if dir == MoveDirection::Up {
                    while target_line > 1 {
                        target_line -= 1;
                        if !hidden.contains(&target_line) {
                            break;
                        }
                    }
                } else {
                    while target_line < total {
                        target_line += 1;
                        if !hidden.contains(&target_line) {
                            break;
                        }
                    }
                }
                EditorPosition::new(target_line, sticky_col)
            } else {
                compute_moved_position(&self.document, caret.head, dir, granularity)
            };

            // If horizontal wrap landed on a folded line, advance past hidden lines.
            if !is_vertical && hidden.contains(&next_head.line) {
                let total = self.document.line_count();
                if dir == MoveDirection::Left {
                    while next_head.line > 1 && hidden.contains(&next_head.line) {
                        next_head.line -= 1;
                    }
                    next_head.column = self.document.line_len_chars(next_head.line - 1) + 1;
                } else {
                    while next_head.line < total && hidden.contains(&next_head.line) {
                        next_head.line += 1;
                    }
                    next_head.column = 1;
                }
            }

            let (clamped_head, clamped_vcol) = self.clamp_position(next_head);
            let next_virtual_col = if is_vertical {
                Some(sticky_col)
            } else {
                clamped_vcol
            };
            let anchor = if extend { caret.anchor } else { clamped_head };
            next_carets.push(Caret {
                anchor,
                head: clamped_head,
                virtual_col: next_virtual_col,
            });
        }
        self.carets = next_carets;
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
    }

    /// Selects the word under the primary caret if empty, or adds a selection for the next match.
    pub fn add_selection_to_next_find_match(&mut self) -> bool {
        if self.carets.iter().all(Caret::is_empty) {
            let primary = self.primary_caret();
            let (w_start, w_end) = word_char_range_at(&self.document, primary.head);
            if w_start < w_end {
                let start_pos = self.document.char_to_pos(w_start);
                let end_pos = self.document.char_to_pos(w_end);
                if let Some(first) = self.carets.first_mut() {
                    first.anchor = start_pos;
                    first.head = end_pos;
                    first.virtual_col = None;
                }
                self.normalize_carets();
                self.block_selection = None;
                self.document.break_undo_group();
                return true;
            }
            return false;
        }

        let Some(last_caret) = self.carets.iter().rev().find(|c| !c.is_empty()).copied() else {
            return false;
        };
        let (last_start, last_end) = last_caret.char_range(&self.document);
        let needle = self.document.slice_chars(last_start, last_end);
        if needle.is_empty() {
            return false;
        }

        let existing: HashSet<(usize, usize)> = self
            .carets
            .iter()
            .map(|c| c.char_range(&self.document))
            .collect();
        let all_matches = find_all_char_ranges(&self.document, &needle);

        let next_match = all_matches
            .iter()
            .copied()
            .find(|&(s, e)| s >= last_end && !existing.contains(&(s, e)))
            .or_else(|| {
                all_matches
                    .iter()
                    .copied()
                    .find(|&(s, e)| !existing.contains(&(s, e)))
            });

        let Some((s, e)) = next_match else {
            return false;
        };

        self.carets.push(Caret::selection(
            self.document.char_to_pos(s),
            self.document.char_to_pos(e),
        ));
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
        true
    }

    /// Moves the last active selection to the next occurrence of the same text (Cmd+K Cmd+D).
    pub fn skip_last_selection_to_next_find_match(&mut self) -> bool {
        let Some(last_idx) = self.carets.iter().rposition(|c| !c.is_empty()) else {
            return false;
        };
        let (last_start, last_end) = self.carets[last_idx].char_range(&self.document);
        let needle = self.document.slice_chars(last_start, last_end);
        if needle.is_empty() {
            return false;
        }

        let excluded: HashSet<(usize, usize)> = self
            .carets
            .iter()
            .map(|c| c.char_range(&self.document))
            .collect();
        let all_matches = find_all_char_ranges(&self.document, &needle);

        let next_match = all_matches
            .iter()
            .copied()
            .find(|&(s, e)| s >= last_end && !excluded.contains(&(s, e)))
            .or_else(|| {
                all_matches
                    .iter()
                    .copied()
                    .find(|&(s, e)| !excluded.contains(&(s, e)))
            });

        let Some((s, e)) = next_match else {
            return false;
        };

        self.carets[last_idx] =
            Caret::selection(self.document.char_to_pos(s), self.document.char_to_pos(e));
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
        true
    }

    /// Selects every occurrence of the active selection (or word under primary caret).
    pub fn select_all_occurrences(&mut self) -> usize {
        let primary = self.primary_caret();
        let (start, end) = if !primary.is_empty() {
            primary.char_range(&self.document)
        } else {
            word_char_range_at(&self.document, primary.head)
        };
        if start >= end {
            return 0;
        }
        let needle = self.document.slice_chars(start, end);
        if needle.is_empty() {
            return 0;
        }

        let matches = find_all_char_ranges(&self.document, &needle);
        if matches.is_empty() {
            return 0;
        }

        self.carets = matches
            .into_iter()
            .map(|(s, e)| {
                Caret::selection(self.document.char_to_pos(s), self.document.char_to_pos(e))
            })
            .collect();
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
        self.carets.len()
    }

    /// Adds a caret one line above each existing caret (where possible).
    pub fn add_cursor_above(&mut self) {
        let mut additions = Vec::new();
        for caret in &self.carets {
            if caret.head.line > 1 {
                let target_col = caret.virtual_col.unwrap_or(caret.head.column);
                let (clamped, virtual_col) =
                    self.clamp_position(EditorPosition::new(caret.head.line - 1, target_col));
                additions.push(Caret {
                    anchor: clamped,
                    head: clamped,
                    virtual_col,
                });
            }
        }
        if !additions.is_empty() {
            self.carets.extend(additions);
            self.normalize_carets();
            self.block_selection = None;
            self.document.break_undo_group();
        }
    }

    /// Adds a caret one line below each existing caret (where possible).
    pub fn add_cursor_below(&mut self) {
        let max_line = self.line_count();
        let mut additions = Vec::new();
        for caret in &self.carets {
            if caret.head.line < max_line {
                let target_col = caret.virtual_col.unwrap_or(caret.head.column);
                let (clamped, virtual_col) =
                    self.clamp_position(EditorPosition::new(caret.head.line + 1, target_col));
                additions.push(Caret {
                    anchor: clamped,
                    head: clamped,
                    virtual_col,
                });
            }
        }
        if !additions.is_empty() {
            self.carets.extend(additions);
            self.normalize_carets();
            self.block_selection = None;
            self.document.break_undo_group();
        }
    }

    /// Places one collapsed caret at the end of every line touched by active selections.
    pub fn add_cursors_to_line_ends(&mut self) {
        let line_indices = self.selected_line_indices();
        if line_indices.is_empty() {
            return;
        }
        self.carets = line_indices
            .into_iter()
            .map(|idx| {
                let end_col = self.document.line_len_chars(idx) + 1;
                Caret::at(EditorPosition::new(idx + 1, end_col))
            })
            .collect();
        self.normalize_carets();
        self.block_selection = None;
        self.document.break_undo_group();
    }

    /// Moves all touched line block(s) up by one line, preserving selections and columns.
    pub fn move_lines_up(&mut self) {
        let runs = group_contiguous_runs(&self.selected_line_indices());
        let movable: Vec<(usize, usize)> =
            runs.into_iter().filter(|&(first, _)| first > 0).collect();
        if movable.is_empty() {
            return;
        }

        let old_carets = self.carets.clone();
        let mut edits = Vec::with_capacity(movable.len());
        for &(first, last) in &movable {
            let above = first - 1;
            let (range_start, _) = self.document.line_char_range(above);
            let (_, range_end) = self.document.line_char_range(last);
            let mut reordered = Vec::with_capacity(last - above + 1);
            for idx in first..=last {
                reordered.push(self.document.line_text(idx));
            }
            reordered.push(self.document.line_text(above));
            edits.push((range_start, range_end, reordered.join("\n")));
        }

        self.apply_document_edits(edits, CoalesceKind::None);

        let moved_runs = movable;
        self.carets = old_carets
            .into_iter()
            .map(|caret| shift_caret_lines_for_move(caret, &moved_runs, -1, self))
            .collect();
        self.normalize_carets();
    }

    /// Moves all touched line block(s) down by one line, preserving selections and columns.
    pub fn move_lines_down(&mut self) {
        let max_idx = self.line_count().saturating_sub(1);
        let runs = group_contiguous_runs(&self.selected_line_indices());
        let movable: Vec<(usize, usize)> = runs
            .into_iter()
            .filter(|&(_, last)| last < max_idx)
            .collect();
        if movable.is_empty() {
            return;
        }

        let old_carets = self.carets.clone();
        let mut edits = Vec::with_capacity(movable.len());
        for &(first, last) in &movable {
            let below = last + 1;
            let (range_start, _) = self.document.line_char_range(first);
            let (_, range_end) = self.document.line_char_range(below);
            let mut reordered = Vec::with_capacity(below - first + 1);
            reordered.push(self.document.line_text(below));
            for idx in first..=last {
                reordered.push(self.document.line_text(idx));
            }
            edits.push((range_start, range_end, reordered.join("\n")));
        }

        self.apply_document_edits(edits, CoalesceKind::None);

        self.carets = old_carets
            .into_iter()
            .map(|caret| shift_caret_lines_for_move(caret, &movable, 1, self))
            .collect();
        self.normalize_carets();
    }

    /// Copies touched line block(s) above themselves, keeping carets on the upper copy.
    pub fn copy_lines_up(&mut self) {
        let runs = group_contiguous_runs(&self.selected_line_indices());
        if runs.is_empty() {
            return;
        }
        let old_carets = self.carets.clone();
        let mut edits = Vec::with_capacity(runs.len());
        for &(first, last) in &runs {
            let (insert_at, _) = self.document.line_char_range(first);
            let block: Vec<String> = (first..=last)
                .map(|idx| self.document.line_text(idx))
                .collect();
            edits.push((insert_at, insert_at, format!("{}\n", block.join("\n"))));
        }
        self.apply_document_edits(edits, CoalesceKind::None);

        // Each caret stays on the upper copy of its own run; shift down only by strictly earlier runs.
        self.carets = old_carets
            .into_iter()
            .map(|caret| {
                let anchor_shift = lines_inserted_before_run(caret.anchor.line - 1, &runs, false);
                let head_shift = lines_inserted_before_run(caret.head.line - 1, &runs, false);
                let (anchor, _) = self.clamp_position(EditorPosition::new(
                    caret.anchor.line + anchor_shift,
                    caret.anchor.column,
                ));
                let (head, virtual_col) = self.clamp_position(EditorPosition::new(
                    caret.head.line + head_shift,
                    caret.head.column,
                ));
                Caret {
                    anchor,
                    head,
                    virtual_col,
                }
            })
            .collect();
        self.normalize_carets();
    }

    /// Copies touched line block(s) below themselves, moving carets onto the lower copy.
    pub fn copy_lines_down(&mut self) {
        let runs = group_contiguous_runs(&self.selected_line_indices());
        if runs.is_empty() {
            return;
        }
        let old_carets = self.carets.clone();
        let mut edits = Vec::with_capacity(runs.len());
        for &(first, last) in &runs {
            let (_, insert_at) = self.document.line_char_range(last);
            let block: Vec<String> = (first..=last)
                .map(|idx| self.document.line_text(idx))
                .collect();
            edits.push((insert_at, insert_at, format!("\n{}", block.join("\n"))));
        }
        self.apply_document_edits(edits, CoalesceKind::None);

        // Move each caret onto the lower copy: shift down by its own run and all earlier runs.
        self.carets = old_carets
            .into_iter()
            .map(|caret| {
                let anchor_shift = lines_inserted_before_run(caret.anchor.line - 1, &runs, true);
                let head_shift = lines_inserted_before_run(caret.head.line - 1, &runs, true);
                let (anchor, _) = self.clamp_position(EditorPosition::new(
                    caret.anchor.line + anchor_shift,
                    caret.anchor.column,
                ));
                let (head, virtual_col) = self.clamp_position(EditorPosition::new(
                    caret.head.line + head_shift,
                    caret.head.column,
                ));
                Caret {
                    anchor,
                    head,
                    virtual_col,
                }
            })
            .collect();
        self.normalize_carets();
    }

    /// Deletes all lines touched by active carets/selections.
    pub fn delete_lines(&mut self) {
        let line_count = self.line_count();
        let runs = group_contiguous_runs(&self.selected_line_indices());
        if runs.is_empty() {
            return;
        }

        let doc_len = self.document.len_chars();
        let mut edits = Vec::with_capacity(runs.len());
        let mut target_lines = Vec::with_capacity(runs.len());
        let mut removed_before = 0_usize;

        for &(first, last) in &runs {
            let height = last - first + 1;
            let (del_start, del_end) = if first == 0 && last + 1 >= line_count {
                (0, doc_len)
            } else if last + 1 < line_count {
                let (start, _) = self.document.line_char_range(first);
                let (next_start, _) = self.document.line_char_range(last + 1);
                (start, next_start)
            } else {
                let (start, _) = self.document.line_char_range(first);
                (start.saturating_sub(1), doc_len)
            };
            if del_start < del_end {
                edits.push((del_start, del_end, String::new()));
            }
            let landing_line = first.saturating_sub(removed_before) + 1;
            target_lines.push(landing_line);
            removed_before += height;
        }

        if edits.is_empty() {
            return;
        }

        self.apply_document_edits(edits, CoalesceKind::None);
        let new_max_line = self.line_count();
        self.carets = target_lines
            .into_iter()
            .map(|line| {
                let clamped_line = line.clamp(1, new_max_line);
                Caret::at(EditorPosition::new(clamped_line, 1))
            })
            .collect();
        self.normalize_carets();
    }

    /// Inserts a new indented line immediately below each caret's line and moves carets there.
    pub fn insert_line_below(&mut self) {
        let mut target_lines: Vec<usize> = self
            .carets
            .iter()
            .map(|c| c.ordered().1.line.saturating_sub(1))
            .collect();
        target_lines.sort_unstable();
        target_lines.dedup();

        let mut edits = Vec::with_capacity(target_lines.len());
        for line_idx in target_lines {
            let indent = leading_indent(&self.document.line_text(line_idx));
            let (_, line_end) = self.document.line_char_range(line_idx);
            edits.push((line_end, line_end, format!("\n{indent}")));
        }
        let deltas = self.apply_document_edits(edits, CoalesceKind::None);
        collapse_carets_after_deltas(self, &deltas);
    }

    /// Inserts a new indented line immediately above each caret's line and moves carets there.
    pub fn insert_line_above(&mut self) {
        let mut target_lines: Vec<usize> = self
            .carets
            .iter()
            .map(|c| c.ordered().0.line.saturating_sub(1))
            .collect();
        target_lines.sort_unstable();
        target_lines.dedup();

        let mut edits = Vec::with_capacity(target_lines.len());
        let mut indent_lens = Vec::with_capacity(target_lines.len());
        for line_idx in target_lines {
            let indent = leading_indent(&self.document.line_text(line_idx));
            indent_lens.push(indent.chars().count());
            let (line_start, _) = self.document.line_char_range(line_idx);
            edits.push((line_start, line_start, format!("{indent}\n")));
        }
        let deltas = self.apply_document_edits(edits, CoalesceKind::None);

        let mut shift: isize = 0;
        let mut next_carets = Vec::with_capacity(deltas.len());
        for (&(from, to, inserted), indent_len) in deltas.iter().zip(indent_lens) {
            let new_start = (from as isize + shift).max(0) as usize;
            let caret_char = (new_start + indent_len).min(self.document.len_chars());
            next_carets.push(Caret::at(self.document.char_to_pos(caret_char)));
            shift += inserted as isize - (to.saturating_sub(from)) as isize;
        }
        self.carets = next_carets;
        self.normalize_carets();
    }

    /// Deletes one word to the left of each caret (or deletes active selection if non-empty).
    pub fn delete_word_left(&mut self) {
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            if start < end {
                edits.push((start, end, String::new()));
            } else if start > 0 {
                let target_pos = compute_moved_position(
                    &self.document,
                    caret.head,
                    MoveDirection::Left,
                    MoveGranularity::Word,
                );
                let target_char = self.document.pos_to_char(target_pos);
                if target_char < start {
                    edits.push((target_char, start, String::new()));
                }
            }
        }
        if !edits.is_empty() {
            let deltas = self.apply_document_edits(edits, CoalesceKind::None);
            collapse_carets_after_deltas(self, &deltas);
        }
    }

    /// Deletes one word to the right of each caret (or deletes active selection if non-empty).
    pub fn delete_word_right(&mut self) {
        let doc_len = self.document.len_chars();
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);
            if start < end {
                edits.push((start, end, String::new()));
            } else if start < doc_len {
                let target_pos = compute_moved_position(
                    &self.document,
                    caret.head,
                    MoveDirection::Right,
                    MoveGranularity::Word,
                );
                let target_char = self.document.pos_to_char(target_pos);
                if target_char > start {
                    edits.push((start, target_char, String::new()));
                }
            }
        }
        if !edits.is_empty() {
            let deltas = self.apply_document_edits(edits, CoalesceKind::None);
            collapse_carets_after_deltas(self, &deltas);
        }
    }

    /// Removes trailing spaces and tabs from every line in the document.
    ///
    /// Returns the number of modified lines.
    pub fn trim_trailing_whitespace(&mut self) -> usize {
        let total = self.line_count();
        let mut edits = Vec::new();
        for idx in 0..total {
            let text = self.document.line_text(idx);
            let trimmed = text.trim_end_matches([' ', '\t']);
            let orig_chars = text.chars().count();
            let trimmed_chars = trimmed.chars().count();
            if trimmed_chars < orig_chars {
                let (line_start, line_end) = self.document.line_char_range(idx);
                edits.push((line_start + trimmed_chars, line_end, String::new()));
            }
        }
        let count = edits.len();
        if count > 0 {
            self.apply_document_edits(edits, CoalesceKind::None);
        }
        count
    }

    /// Removes duplicate lines within the selected line span (or entire document), keeping the first
    /// occurrence of each line. Returns the number of removed lines.
    pub fn remove_duplicate_lines(&mut self) -> usize {
        let (first_line, last_line) = target_line_span_for_bulk(self);
        let mut seen = HashSet::new();
        let mut kept = Vec::with_capacity(last_line - first_line + 1);
        let mut removed = 0_usize;

        for idx in first_line..=last_line {
            let line = self.document.line_text(idx);
            if seen.insert(line.clone()) {
                kept.push(line);
            } else {
                removed += 1;
            }
        }

        if removed > 0 {
            let (range_start, _) = self.document.line_char_range(first_line);
            let (_, range_end) = self.document.line_char_range(last_line);
            self.apply_document_edits(
                vec![(range_start, range_end, kept.join("\n"))],
                CoalesceKind::None,
            );
        }
        removed
    }

    /// Transforms the case of each active selection (or the word under each caret) to `kind`.
    pub fn transform_case(&mut self, kind: CaseTransformKind) {
        let mut edits = Vec::with_capacity(self.carets.len());
        for caret in &self.carets {
            let (mut start, mut end) = caret.char_range(&self.document);
            if start == end {
                let (w_start, w_end) = word_char_range_at(&self.document, caret.head);
                start = w_start;
                end = w_end;
            }
            if start < end {
                let slice = self.document.slice_chars(start, end);
                let transformed = transform_case_str(&slice, kind);
                if transformed != slice {
                    edits.push((start, end, transformed));
                }
            }
        }
        if !edits.is_empty() {
            self.apply_document_edits(edits, CoalesceKind::None);
        }
    }

    /// Inserts `ch` with auto-closing pairs (`()[]{}""''\`\``), closing-character overtype,
    /// active-selection auto-surround, and Rust lifetime awareness (`'a`).
    pub fn insert_with_auto_close(&mut self, ch: char) {
        let is_pair_open = closing_pair_for(ch).is_some();
        let is_pair_close = is_closing_bracket(ch);
        if !is_pair_open && !is_pair_close {
            let mut buf = [0_u8; 4];
            self.insert_text(ch.encode_utf8(&mut buf));
            return;
        }

        #[derive(Debug)]
        enum Action {
            Overtype(usize),
            Edit {
                start: usize,
                end: usize,
                replacement: String,
                /// `(anchor_rel, head_rel)` relative to post-edit `new_start`.
                caret_rel: (usize, usize),
            },
        }

        let lang = self.language();
        let mut actions = Vec::with_capacity(self.carets.len());

        for caret in &self.carets {
            let (start, end) = caret.char_range(&self.document);

            // 1. Auto-surround active selection when typing an opening bracket or quote.
            if start < end
                && is_pair_open
                && let Some(close) = closing_pair_for(ch)
            {
                let selected = self.document.slice_chars(start, end);
                let selected_len = selected.chars().count();
                actions.push(Action::Edit {
                    start,
                    end,
                    replacement: format!("{ch}{selected}{close}"),
                    caret_rel: (1, 1 + selected_len),
                });
                continue;
            }

            // 2. Empty caret: check overtype for closing brackets and quotes on a bounded local
            // RopeSlice window so 50+ MB single lines stay O(1) in time and memory.
            if start == end {
                const LOCAL_WINDOW: usize = 64;
                let line_idx = caret.head.line.saturating_sub(1);
                let line_len = self.document.line_len_chars(line_idx);
                let col0 = caret.head.column.saturating_sub(1).min(line_len);
                let win_start = col0.saturating_sub(LOCAL_WINDOW);
                let win_end = (col0 + LOCAL_WINDOW).min(line_len);
                let line_slice = self.document.rope().line(line_idx);
                let local_chars: Vec<char> = line_slice.slice(win_start..win_end).chars().collect();
                let local_col0 = col0 - win_start;
                let prev_char = local_col0
                    .checked_sub(1)
                    .and_then(|i| local_chars.get(i).copied());
                let next_char = local_chars.get(local_col0).copied();

                let is_quote = matches!(ch, '"' | '\'' | '`');
                let escaped_prev = prev_char == Some('\\')
                    && local_col0 >= 2
                    && local_chars.get(local_col0 - 2).is_none_or(|&c| c != '\\');
                let prev_is_single_backslash =
                    prev_char == Some('\\') && (local_col0 < 2 || escaped_prev);

                if next_char == Some(ch)
                    && (is_pair_close || (is_quote && !prev_is_single_backslash))
                {
                    actions.push(Action::Overtype(start + 1));
                    continue;
                }

                // 3. Auto-close opening pair if context permits.
                if let Some(close) = closing_pair_for(ch) {
                    let should_close = if is_quote {
                        should_auto_close_quote(ch, lang, &local_chars, local_col0, next_char)
                    } else {
                        should_auto_close_bracket(next_char)
                    };
                    if should_close {
                        actions.push(Action::Edit {
                            start,
                            end,
                            replacement: format!("{ch}{close}"),
                            caret_rel: (1, 1),
                        });
                        continue;
                    }
                }
            }

            // Fallback: plain character insertion (replacing any selection).
            actions.push(Action::Edit {
                start,
                end,
                replacement: ch.to_string(),
                caret_rel: (1, 1),
            });
        }

        let mut edits = Vec::new();
        for action in &actions {
            if let Action::Edit {
                start,
                end,
                replacement,
                ..
            } = action
            {
                edits.push((*start, *end, replacement.clone()));
            }
        }

        let is_plain_single_char_typing = self.carets.len() == 1
            && self.carets[0].is_empty()
            && actions.len() == 1
            && matches!(
                actions.first(),
                Some(Action::Edit { replacement, .. })
                if replacement.chars().count() == 1 && !replacement.contains('\n')
            );

        let deltas = if edits.is_empty() {
            Vec::new()
        } else {
            let coalesce = if is_plain_single_char_typing {
                CoalesceKind::Insert
            } else {
                CoalesceKind::None
            };
            self.apply_document_edits(edits, coalesce)
        };

        let edit_map = EditMap::new(&deltas);
        let mut next_carets = Vec::with_capacity(actions.len());
        let mut delta_idx = 0_usize;
        let mut shift: isize = 0;

        for action in actions {
            match action {
                Action::Overtype(orig_target) => {
                    let mapped = edit_map.map(orig_target, Bias::Right);
                    let pos = self.document.char_to_pos(mapped);
                    next_carets.push(Caret::at(pos));
                }
                Action::Edit { caret_rel, .. } => {
                    if let Some(&(from, to, inserted)) = deltas.get(delta_idx) {
                        let new_start = (from as isize + shift).max(0) as usize;
                        let anchor_ch = (new_start + caret_rel.0).min(self.document.len_chars());
                        let head_ch = (new_start + caret_rel.1).min(self.document.len_chars());
                        next_carets.push(Caret::selection(
                            self.document.char_to_pos(anchor_ch),
                            self.document.char_to_pos(head_ch),
                        ));
                        shift += inserted as isize - (to.saturating_sub(from)) as isize;
                        delta_idx += 1;
                    }
                }
            }
        }

        if !next_carets.is_empty() {
            self.carets = next_carets;
            self.normalize_carets();
            self.block_selection = None;
            if !is_plain_single_char_typing {
                self.document.break_undo_group();
            }
        }
    }
}

/// Free-function wrappers matching `ops.rs` conventions.
pub fn get_selected_texts(session: &EditorSession) -> Vec<String> {
    session.get_selected_texts()
}

pub fn copy_selection_or_lines(session: &EditorSession) -> (Vec<String>, bool) {
    session.copy_selection_or_lines()
}

pub fn cut_selection_or_lines(session: &mut EditorSession) -> (Vec<String>, bool) {
    session.cut_selection_or_lines()
}

pub fn paste_lines(session: &mut EditorSession, lines: &[String]) {
    session.paste_lines(lines);
}

pub fn toggle_caret_at(session: &mut EditorSession, pos: EditorPosition) {
    session.toggle_caret_at(pos);
}

pub fn move_carets(
    session: &mut EditorSession,
    dir: MoveDirection,
    granularity: MoveGranularity,
    extend: bool,
) {
    session.move_carets(dir, granularity, extend);
}

pub fn add_selection_to_next_find_match(session: &mut EditorSession) -> bool {
    session.add_selection_to_next_find_match()
}

pub fn skip_last_selection_to_next_find_match(session: &mut EditorSession) -> bool {
    session.skip_last_selection_to_next_find_match()
}

pub fn select_all_occurrences(session: &mut EditorSession) -> usize {
    session.select_all_occurrences()
}

pub fn add_cursor_above(session: &mut EditorSession) {
    session.add_cursor_above();
}

pub fn add_cursor_below(session: &mut EditorSession) {
    session.add_cursor_below();
}

pub fn add_cursors_to_line_ends(session: &mut EditorSession) {
    session.add_cursors_to_line_ends();
}

pub fn move_lines_up(session: &mut EditorSession) {
    session.move_lines_up();
}

pub fn move_lines_down(session: &mut EditorSession) {
    session.move_lines_down();
}

pub fn copy_lines_up(session: &mut EditorSession) {
    session.copy_lines_up();
}

pub fn copy_lines_down(session: &mut EditorSession) {
    session.copy_lines_down();
}

pub fn delete_lines(session: &mut EditorSession) {
    session.delete_lines();
}

pub fn insert_line_below(session: &mut EditorSession) {
    session.insert_line_below();
}

pub fn insert_line_above(session: &mut EditorSession) {
    session.insert_line_above();
}

pub fn delete_word_left(session: &mut EditorSession) {
    session.delete_word_left();
}

pub fn delete_word_right(session: &mut EditorSession) {
    session.delete_word_right();
}

pub fn trim_trailing_whitespace(session: &mut EditorSession) -> usize {
    session.trim_trailing_whitespace()
}

pub fn remove_duplicate_lines(session: &mut EditorSession) -> usize {
    session.remove_duplicate_lines()
}

pub fn transform_case(session: &mut EditorSession, kind: CaseTransformKind) {
    session.transform_case(kind);
}

pub fn insert_with_auto_close(session: &mut EditorSession, ch: char) {
    session.insert_with_auto_close(ch);
}

// --- Internal helpers ---

fn collapse_carets_after_deltas(session: &mut EditorSession, deltas: &[(usize, usize, usize)]) {
    if deltas.is_empty() {
        return;
    }
    let mut shift: isize = 0;
    let mut next_carets = Vec::with_capacity(deltas.len());
    for &(from, to, inserted) in deltas {
        let new_start = (from as isize + shift).max(0) as usize;
        let caret_char = (new_start + inserted).min(session.document.len_chars());
        next_carets.push(Caret::at(session.document.char_to_pos(caret_char)));
        shift += inserted as isize - (to.saturating_sub(from)) as isize;
    }
    session.carets = next_carets;
    session.normalize_carets();
}

fn target_line_span_for_bulk(session: &EditorSession) -> (usize, usize) {
    let selected = session.selected_line_indices();
    let has_multi_line_selection =
        selected.len() > 1 || session.carets.iter().any(|c| !c.is_empty());
    if has_multi_line_selection && !selected.is_empty() {
        (selected[0], selected[selected.len() - 1])
    } else {
        (0, session.line_count().saturating_sub(1))
    }
}

fn group_contiguous_runs(indices: &[usize]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &idx in indices {
        if let Some(last) = runs.last_mut()
            && idx <= last.1 + 1
        {
            last.1 = last.1.max(idx);
            continue;
        }
        runs.push((idx, idx));
    }
    runs
}

fn shift_caret_lines_for_move(
    caret: Caret,
    moved_runs: &[(usize, usize)],
    delta: isize,
    session: &EditorSession,
) -> Caret {
    let anchor_line = shift_line_if_in_runs(caret.anchor.line, moved_runs, delta);
    let head_line = shift_line_if_in_runs(caret.head.line, moved_runs, delta);
    let (anchor, _) = session.clamp_position(EditorPosition::new(anchor_line, caret.anchor.column));
    let (head, virtual_col) =
        session.clamp_position(EditorPosition::new(head_line, caret.head.column));
    Caret {
        anchor,
        head,
        virtual_col,
    }
}

fn shift_line_if_in_runs(line_1: usize, moved_runs: &[(usize, usize)], delta: isize) -> usize {
    let idx = line_1.saturating_sub(1);
    if moved_runs
        .iter()
        .any(|&(first, last)| idx >= first && idx <= last)
    {
        (line_1 as isize + delta).max(1) as usize
    } else {
        line_1
    }
}

fn lines_inserted_before_run(
    line_idx: usize,
    runs: &[(usize, usize)],
    include_self: bool,
) -> usize {
    let mut total = 0_usize;
    for &(first, last) in runs {
        let height = last - first + 1;
        if line_idx > last || (include_self && line_idx >= first && line_idx <= last) {
            total += height;
        }
    }
    total
}

fn leading_indent(line: &str) -> String {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punct,
}

fn classify_char(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if is_word_char(ch) {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

fn word_char_range_at(doc: &Document, pos: EditorPosition) -> (usize, usize) {
    let line_idx = pos
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line = doc.line_text(line_idx);
    let chars: Vec<char> = line.chars().collect();
    let (line_start, _) = doc.line_char_range(line_idx);
    if chars.is_empty() {
        return (line_start, line_start);
    }
    let mut pivot = pos.column.saturating_sub(1).min(chars.len());
    if pivot == chars.len() || !is_word_char(chars[pivot]) {
        if pivot > 0 && is_word_char(chars[pivot - 1]) {
            pivot -= 1;
        } else {
            return (line_start + pivot, line_start + pivot);
        }
    }
    let mut start = pivot;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pivot + 1;
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    (line_start + start, line_start + end)
}

fn find_all_char_ranges(doc: &Document, needle: &str) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let full = doc.text();
    let needle_chars = needle.chars().count();
    let mut out = Vec::new();
    for (byte_idx, _) in full.match_indices(needle) {
        let start_char = doc.rope().byte_to_char(byte_idx);
        out.push((start_char, start_char + needle_chars));
    }
    out
}

fn compute_moved_position(
    doc: &Document,
    pos: EditorPosition,
    dir: MoveDirection,
    granularity: MoveGranularity,
) -> EditorPosition {
    let line_count = doc.line_count();
    let line = pos.line.clamp(1, line_count);
    let line_idx = line - 1;
    let line_len = doc.line_len_chars(line_idx);
    let col = pos.column.clamp(1, line_len + 1);

    // Document boundaries override direction/granularity cleanly.
    if dir == MoveDirection::DocStart
        || (granularity == MoveGranularity::Document
            && matches!(dir, MoveDirection::Left | MoveDirection::Up))
    {
        return EditorPosition::new(1, 1);
    }
    if dir == MoveDirection::DocEnd
        || (granularity == MoveGranularity::Document
            && matches!(dir, MoveDirection::Right | MoveDirection::Down))
    {
        let last_len = doc.line_len_chars(line_count - 1);
        return EditorPosition::new(line_count, last_len + 1);
    }

    // Smart Home / Line Start (bounded prefix scan — O(log N) on 50 MB single lines)
    if dir == MoveDirection::LineStart
        || (granularity == MoveGranularity::Line && dir == MoveDirection::Left)
    {
        let prefix = doc.line_prefix_chars(line_idx, 256);
        let first_non_ws = prefix
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .count()
            + 1;
        let target_col = if first_non_ws > 1 && first_non_ws <= line_len && col != first_non_ws {
            first_non_ws
        } else {
            1
        };
        return EditorPosition::new(line, target_col);
    }

    // Line End
    if dir == MoveDirection::LineEnd
        || (granularity == MoveGranularity::Line && dir == MoveDirection::Right)
    {
        return EditorPosition::new(line, line_len + 1);
    }

    // Vertical moves never need the current line's string at all.
    match dir {
        MoveDirection::Up => {
            return if line > 1 {
                let prev_len = doc.line_len_chars(line_idx - 1);
                EditorPosition::new(line - 1, col.min(prev_len + 1))
            } else {
                EditorPosition::new(1, col)
            };
        }
        MoveDirection::Down => {
            return if line < line_count {
                let next_len = doc.line_len_chars(line_idx + 1);
                EditorPosition::new(line + 1, col.min(next_len + 1))
            } else {
                EditorPosition::new(line, col)
            };
        }
        _ => {}
    }

    // Local bounded window around `col` so ultra-long single lines (50 MB) stay O(log N).
    const WINDOW_RADIUS: usize = 512;
    let col0 = col.saturating_sub(1);
    let win_start = col0.saturating_sub(WINDOW_RADIUS);
    let win_end = col0.saturating_add(WINDOW_RADIUS).min(line_len);
    let line_slice = doc.rope().line(line_idx);
    let win_text = if win_start < win_end {
        line_slice.slice(win_start..win_end).to_string()
    } else {
        String::new()
    };
    let rel_col = col0.saturating_sub(win_start) + 1;

    match dir {
        MoveDirection::Left => match granularity {
            MoveGranularity::Char => {
                if col > 1 {
                    let prev_rel = prev_grapheme_col(&win_text, rel_col);
                    EditorPosition::new(line, win_start + prev_rel)
                } else if line > 1 {
                    let prev_len = doc.line_len_chars(line_idx - 1);
                    EditorPosition::new(line - 1, prev_len + 1)
                } else {
                    EditorPosition::new(1, 1)
                }
            }
            MoveGranularity::Word => {
                if col == 1 {
                    if line > 1 {
                        let prev_len = doc.line_len_chars(line_idx - 1);
                        EditorPosition::new(line - 1, prev_len + 1)
                    } else {
                        EditorPosition::new(1, 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = prev_word_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, win_start + next_idx + 1)
                }
            }
            MoveGranularity::Subword => {
                if col == 1 {
                    if line > 1 {
                        let prev_len = doc.line_len_chars(line_idx - 1);
                        EditorPosition::new(line - 1, prev_len + 1)
                    } else {
                        EditorPosition::new(1, 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = prev_subword_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, win_start + next_idx + 1)
                }
            }
            MoveGranularity::Line | MoveGranularity::Document => EditorPosition::new(line, 1),
        },
        MoveDirection::Right => match granularity {
            MoveGranularity::Char => {
                if col <= line_len {
                    let next_rel = next_grapheme_col(&win_text, rel_col);
                    EditorPosition::new(line, (win_start + next_rel).min(line_len + 1))
                } else if line < line_count {
                    EditorPosition::new(line + 1, 1)
                } else {
                    EditorPosition::new(line, line_len + 1)
                }
            }
            MoveGranularity::Word => {
                if col > line_len {
                    if line < line_count {
                        EditorPosition::new(line + 1, 1)
                    } else {
                        EditorPosition::new(line, line_len + 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = next_word_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, (win_start + next_idx + 1).min(line_len + 1))
                }
            }
            MoveGranularity::Subword => {
                if col > line_len {
                    if line < line_count {
                        EditorPosition::new(line + 1, 1)
                    } else {
                        EditorPosition::new(line, line_len + 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = next_subword_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, (win_start + next_idx + 1).min(line_len + 1))
                }
            }
            MoveGranularity::Line | MoveGranularity::Document => {
                EditorPosition::new(line, line_len + 1)
            }
        },
        MoveDirection::Up
        | MoveDirection::Down
        | MoveDirection::LineStart
        | MoveDirection::LineEnd
        | MoveDirection::DocStart
        | MoveDirection::DocEnd => pos,
    }
}

fn prev_word_boundary(chars: &[char], mut idx: usize) -> usize {
    idx = idx.min(chars.len());
    while idx > 0 && chars[idx - 1].is_whitespace() {
        idx -= 1;
    }
    if idx == 0 {
        return 0;
    }
    let cls = classify_char(chars[idx - 1]);
    while idx > 0 && classify_char(chars[idx - 1]) == cls {
        idx -= 1;
    }
    idx
}

fn next_word_boundary(chars: &[char], mut idx: usize) -> usize {
    let len = chars.len();
    idx = idx.min(len);
    while idx < len && chars[idx].is_whitespace() {
        idx += 1;
    }
    if idx >= len {
        return len;
    }
    let cls = classify_char(chars[idx]);
    while idx < len && classify_char(chars[idx]) == cls {
        idx += 1;
    }
    idx
}

/// Splits a contiguous word run `chars[start..end]` into CamelHumps / snake_case subword ranges.
fn split_subword_ranges(chars: &[char], start: usize, end: usize) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cur_start: Option<usize> = None;

    for i in start..end {
        let ch = chars[i];
        if ch == '_' || ch == '$' {
            if let Some(s) = cur_start.take() {
                ranges.push((s, i));
            }
            continue;
        }

        if let Some(s) = cur_start {
            let prev = chars[i - 1];
            let next = if i + 1 < end {
                Some(chars[i + 1])
            } else {
                None
            };
            let split_here = (prev.is_lowercase() && ch.is_uppercase())
                || (prev.is_uppercase()
                    && ch.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
                || (prev.is_alphabetic() != ch.is_alphabetic());
            if split_here {
                ranges.push((s, i));
                cur_start = Some(i);
            }
        } else {
            cur_start = Some(i);
        }
    }

    if let Some(s) = cur_start {
        ranges.push((s, end));
    }

    if ranges.is_empty() && start < end {
        ranges.push((start, end));
    }
    ranges
}

fn prev_subword_boundary(chars: &[char], mut idx: usize) -> usize {
    idx = idx.min(chars.len());
    while idx > 0 && chars[idx - 1].is_whitespace() {
        idx -= 1;
    }
    if idx == 0 {
        return 0;
    }
    let cls = classify_char(chars[idx - 1]);
    if cls != CharClass::Word {
        while idx > 0 && classify_char(chars[idx - 1]) == cls {
            idx -= 1;
        }
        return idx;
    }

    // Find full enclosing word run `[run_start, run_end)`.
    let mut run_start = idx;
    while run_start > 0 && classify_char(chars[run_start - 1]) == CharClass::Word {
        run_start -= 1;
    }
    let mut run_end = idx;
    while run_end < chars.len() && classify_char(chars[run_end]) == CharClass::Word {
        run_end += 1;
    }

    let subwords = split_subword_ranges(chars, run_start, run_end);
    for &(s, _) in subwords.iter().rev() {
        if s < idx {
            return s;
        }
    }
    run_start
}

fn next_subword_boundary(chars: &[char], mut idx: usize) -> usize {
    let len = chars.len();
    idx = idx.min(len);
    while idx < len && chars[idx].is_whitespace() {
        idx += 1;
    }
    if idx >= len {
        return len;
    }
    let cls = classify_char(chars[idx]);
    if cls != CharClass::Word {
        while idx < len && classify_char(chars[idx]) == cls {
            idx += 1;
        }
        return idx;
    }

    let mut run_start = idx;
    while run_start > 0 && classify_char(chars[run_start - 1]) == CharClass::Word {
        run_start -= 1;
    }
    let mut run_end = idx;
    while run_end < len && classify_char(chars[run_end]) == CharClass::Word {
        run_end += 1;
    }

    let subwords = split_subword_ranges(chars, run_start, run_end);
    for &(_, e) in &subwords {
        if e > idx {
            return e;
        }
    }
    run_end
}

fn split_identifier_words(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut words = Vec::new();
    let mut i = 0;

    while i < len {
        if !chars[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < len && chars[i].is_alphanumeric() {
            i += 1;
        }
        for (s, e) in split_subword_ranges(&chars, run_start, i) {
            let piece: String = chars[s..e].iter().collect();
            if !piece.is_empty() {
                words.push(piece);
            }
        }
    }
    words
}

fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(word.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    for c in chars {
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

fn transform_case_str(input: &str, kind: CaseTransformKind) -> String {
    match kind {
        CaseTransformKind::Upper => input.to_uppercase(),
        CaseTransformKind::Lower => input.to_lowercase(),
        CaseTransformKind::Title => {
            let mut out = String::with_capacity(input.len());
            let mut word_start = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if word_start {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        word_start = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    word_start = true;
                }
            }
            out
        }
        CaseTransformKind::Camel => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            let mut out = String::new();
            for (idx, word) in words.iter().enumerate() {
                if idx == 0 {
                    out.push_str(&word.to_lowercase());
                } else {
                    out.push_str(&capitalize_word(word));
                }
            }
            out
        }
        CaseTransformKind::Pascal => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words.iter().map(|w| capitalize_word(w)).collect()
        }
        CaseTransformKind::Snake => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_lowercase())
                .collect::<Vec<_>>()
                .join("_")
        }
        CaseTransformKind::Kebab => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_lowercase())
                .collect::<Vec<_>>()
                .join("-")
        }
        CaseTransformKind::ScreamingSnake => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_uppercase())
                .collect::<Vec<_>>()
                .join("_")
        }
    }
}

fn closing_pair_for(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closing_bracket(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

fn should_auto_close_bracket(next_char: Option<char>) -> bool {
    next_char.is_none_or(|c| {
        c.is_whitespace()
            || matches!(
                c,
                ')' | ']' | '}' | ',' | ';' | ':' | '.' | '"' | '\'' | '`'
            )
    })
}

fn should_auto_close_quote(
    ch: char,
    lang: LanguageId,
    line_chars: &[char],
    col0: usize,
    next_char: Option<char>,
) -> bool {
    let prev_char = col0.checked_sub(1).and_then(|i| line_chars.get(i).copied());
    if prev_char.is_some_and(|c| c == '\\' || c.is_alphanumeric() || c == '_') {
        return false;
    }
    if next_char.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return false;
    }

    // Respect Rust lifetimes (`&'a`, `<'a>`, `&mut 'a`, `where 'a: 'b`, `T + 'static`, `break 'lbl`).
    if lang == LanguageId::Rust && ch == '\'' {
        let mut scan = col0;
        while scan > 0 && line_chars[scan - 1].is_whitespace() {
            scan -= 1;
        }
        if let Some(prev_non_ws) = scan.checked_sub(1).and_then(|i| line_chars.get(i).copied())
            && matches!(prev_non_ws, '&' | '<' | ',' | '+' | ':')
        {
            return false;
        }
        let prefix: String = line_chars[..scan].iter().collect();
        let last_word = prefix
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        if matches!(last_word, "mut" | "where" | "break" | "continue" | "for") {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_cut_and_multi_cursor_paste_handle_empty_selections_and_1to1_distribution() {
        let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
        session.set_caret(EditorPosition::new(2, 3));

        // Empty selection copies whole line
        let (copied, whole_line) = session.copy_selection_or_lines();
        assert!(whole_line);
        assert_eq!(copied, vec!["beta".to_owned()]);

        // Empty selection cuts whole line
        let (cut, cut_whole) = session.cut_selection_or_lines();
        assert!(cut_whole);
        assert_eq!(cut, vec!["beta".to_owned()]);
        assert_eq!(session.text(), "alpha\ngamma");

        // Explicit selection copies and cuts only selection
        session.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 4));
        assert_eq!(session.get_selected_texts(), vec!["alp".to_owned()]);
        let (sel_copy, sel_whole) = session.copy_selection_or_lines();
        assert!(!sel_whole);
        assert_eq!(sel_copy, vec!["alp".to_owned()]);

        // 1:1 paste distribution across 3 carets
        let mut multi = EditorSession::from_text("a=\nb=\nc=");
        multi.set_caret(EditorPosition::new(1, 3));
        multi.add_caret(EditorPosition::new(2, 3));
        multi.add_caret(EditorPosition::new(3, 3));
        multi.paste_lines(&["1".to_owned(), "2".to_owned(), "3".to_owned()]);
        assert_eq!(multi.text(), "a=1\nb=2\nc=3");

        // Mismatched line count inserts joined block at every caret
        let mut multi2 = EditorSession::from_text("x\ny");
        multi2.set_caret(EditorPosition::new(1, 2));
        multi2.add_caret(EditorPosition::new(2, 2));
        multi2.paste_lines(&["!".to_owned()]);
        assert_eq!(multi2.text(), "x!\ny!");
    }

    #[test]
    fn toggle_caret_adds_and_removes_without_dropping_last_caret() {
        let mut session = EditorSession::from_text("one\ntwo\nthree");
        session.set_caret(EditorPosition::new(1, 2));
        session.toggle_caret_at(EditorPosition::new(2, 2));
        assert_eq!(session.carets().len(), 2);

        // Removing existing secondary caret works
        session.toggle_caret_at(EditorPosition::new(2, 2));
        assert_eq!(session.carets().len(), 1);

        // Toggling the sole remaining caret does not leave 0 carets
        session.toggle_caret_at(EditorPosition::new(1, 2));
        assert_eq!(session.carets().len(), 1);
    }

    #[test]
    fn move_carets_supports_char_word_subword_camel_humps_smart_home_and_document() {
        let mut session = EditorSession::from_text("  parseHTMLDocument snake_case_name\nsecond");
        session.set_caret(EditorPosition::new(1, 10));

        // Smart Home toggles between first non-whitespace (col 3) and col 1
        session.move_carets(MoveDirection::LineStart, MoveGranularity::Line, false);
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 3));
        session.move_carets(MoveDirection::LineStart, MoveGranularity::Line, false);
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));

        // CamelHumps subword navigation: parse | HTML | Document
        session.set_caret(EditorPosition::new(1, 3));
        session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
        assert_eq!(session.get_selected_texts(), vec!["parse".to_owned()]);
        session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
        assert_eq!(session.get_selected_texts(), vec!["parseHTML".to_owned()]);
        session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
        assert_eq!(
            session.get_selected_texts(),
            vec!["parseHTMLDocument".to_owned()]
        );

        // Move left by subword inside snake_case_name
        session.move_carets(MoveDirection::LineEnd, MoveGranularity::Line, false);
        session.move_carets(MoveDirection::Left, MoveGranularity::Subword, true);
        assert_eq!(session.get_selected_texts(), vec!["name".to_owned()]);
        session.move_carets(MoveDirection::Left, MoveGranularity::Subword, true);
        assert_eq!(session.get_selected_texts(), vec!["case_name".to_owned()]);

        // Document start and end
        session.move_carets(MoveDirection::DocEnd, MoveGranularity::Document, false);
        assert_eq!(session.primary_caret().head, EditorPosition::new(2, 7));
        session.move_carets(MoveDirection::DocStart, MoveGranularity::Document, false);
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));
    }

    #[test]
    fn find_match_multi_cursor_add_skip_and_select_all_work() {
        let mut session = EditorSession::from_text("foo + bar + foo + baz + foo");
        session.set_caret(EditorPosition::new(1, 2)); // inside first "foo"

        // First call selects word under caret
        assert!(session.add_selection_to_next_find_match());
        assert_eq!(session.carets().len(), 1);
        assert_eq!(session.get_selected_texts(), vec!["foo".to_owned()]);

        // Second call adds 2nd occurrence
        assert!(session.add_selection_to_next_find_match());
        assert_eq!(session.carets().len(), 2);

        // Skip moves 2nd selection to 3rd occurrence
        assert!(session.skip_last_selection_to_next_find_match());
        assert_eq!(session.carets().len(), 2);
        assert_eq!(session.carets()[1].anchor, EditorPosition::new(1, 25));

        // Wrap-around adds the skipped 2nd occurrence
        assert!(session.add_selection_to_next_find_match());
        assert_eq!(session.carets().len(), 3);
        assert!(!session.add_selection_to_next_find_match());

        // Select all occurrences from collapsed caret
        session.set_caret(EditorPosition::new(1, 2));
        let count = session.select_all_occurrences();
        assert_eq!(count, 3);
        session.insert_text("qux");
        assert_eq!(session.text(), "qux + bar + qux + baz + qux");
    }

    #[test]
    fn add_cursors_above_below_and_to_line_ends() {
        let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
        session.set_caret(EditorPosition::new(2, 3));
        session.add_cursor_above();
        session.add_cursor_below();
        assert_eq!(session.carets().len(), 3);
        assert_eq!(session.carets()[0].head, EditorPosition::new(1, 3));
        assert_eq!(session.carets()[1].head, EditorPosition::new(2, 3));
        assert_eq!(session.carets()[2].head, EditorPosition::new(3, 3));

        session.set_selection(EditorPosition::new(1, 2), EditorPosition::new(3, 2));
        session.add_cursors_to_line_ends();
        assert_eq!(session.carets().len(), 3);
        assert_eq!(session.carets()[0].head, EditorPosition::new(1, 6));
        assert_eq!(session.carets()[1].head, EditorPosition::new(2, 5));
        assert_eq!(session.carets()[2].head, EditorPosition::new(3, 6));
    }

    #[test]
    fn line_and_word_mutations_preserve_positions_and_undo() {
        let mut session = EditorSession::from_text("one\ntwo\nthree\nfour");
        session.set_caret(EditorPosition::new(3, 2));
        session.move_lines_up();
        assert_eq!(session.text(), "one\nthree\ntwo\nfour");
        assert_eq!(session.primary_caret().head, EditorPosition::new(2, 2));

        session.move_lines_down();
        assert_eq!(session.text(), "one\ntwo\nthree\nfour");
        assert_eq!(session.primary_caret().head, EditorPosition::new(3, 2));

        session.copy_lines_down();
        assert_eq!(session.text(), "one\ntwo\nthree\nthree\nfour");
        assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

        session.copy_lines_up();
        assert_eq!(session.text(), "one\ntwo\nthree\nthree\nthree\nfour");
        assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

        session.delete_lines();
        assert_eq!(session.text(), "one\ntwo\nthree\nthree\nfour");

        // Insert line below and above keep leading indent
        let mut indented = EditorSession::from_text("  alpha\n  beta");
        indented.set_caret(EditorPosition::new(1, 4));
        indented.insert_line_below();
        assert_eq!(indented.text(), "  alpha\n  \n  beta");
        assert_eq!(indented.primary_caret().head, EditorPosition::new(2, 3));

        indented.set_caret(EditorPosition::new(3, 4));
        indented.insert_line_above();
        assert_eq!(indented.text(), "  alpha\n  \n  \n  beta");
        assert_eq!(indented.primary_caret().head, EditorPosition::new(3, 3));

        // Word deletions
        let mut words = EditorSession::from_text("hello world rust");
        words.set_caret(EditorPosition::new(1, 12));
        words.delete_word_left();
        assert_eq!(words.text(), "hello  rust");
        words.set_caret(EditorPosition::new(1, 7));
        words.delete_word_right();
        assert_eq!(words.text(), "hello ");
    }

    #[test]
    fn trim_whitespace_remove_duplicates_and_transform_all_case_kinds() {
        let mut session = EditorSession::from_text("foo   \nbar\t \nfoo\nbar\nbaz");
        let trimmed = session.trim_trailing_whitespace();
        assert_eq!(trimmed, 2);
        assert_eq!(session.text(), "foo\nbar\nfoo\nbar\nbaz");

        let removed = session.remove_duplicate_lines();
        assert_eq!(removed, 2);
        assert_eq!(session.text(), "foo\nbar\nbaz");

        let cases = [
            (CaseTransformKind::Upper, "helloWorld", "HELLOWORLD"),
            (CaseTransformKind::Lower, "HelloWorld", "helloworld"),
            (CaseTransformKind::Title, "hello world", "Hello World"),
            (CaseTransformKind::Camel, "parse_html_doc", "parseHtmlDoc"),
            (CaseTransformKind::Pascal, "parse_html_doc", "ParseHtmlDoc"),
            (
                CaseTransformKind::Snake,
                "parseHTMLDocument",
                "parse_html_document",
            ),
            (
                CaseTransformKind::Kebab,
                "parseHTMLDocument",
                "parse-html-document",
            ),
            (
                CaseTransformKind::ScreamingSnake,
                "myServiceUrl",
                "MY_SERVICE_URL",
            ),
        ];

        for (kind, input, expected) in cases {
            let mut s = EditorSession::from_text(input);
            s.set_selection(
                EditorPosition::new(1, 1),
                EditorPosition::new(1, input.chars().count() + 1),
            );
            transform_case(&mut s, kind);
            assert_eq!(s.text(), expected, "failed for {kind:?}");
        }
    }

    #[test]
    fn auto_close_overtype_auto_surround_and_rust_lifetimes() {
        let mut ts = EditorSession::from_text("");
        ts.set_language(LanguageId::TypeScript);
        ts.insert_with_auto_close('(');
        assert_eq!(ts.text(), "()");
        assert_eq!(ts.primary_caret().head, EditorPosition::new(1, 2));

        // Overtype closing bracket instead of duplicating
        ts.insert_with_auto_close(')');
        assert_eq!(ts.text(), "()");
        assert_eq!(ts.primary_caret().head, EditorPosition::new(1, 3));

        // Auto-surround selection
        let mut sur = EditorSession::from_text("value");
        sur.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 6));
        sur.insert_with_auto_close('"');
        assert_eq!(sur.text(), "\"value\"");
        assert_eq!(sur.get_selected_texts(), vec!["value".to_owned()]);

        // Rust lifetimes must NOT auto-close single quote, while char literals do
        let mut rs = EditorSession::from_text("fn foo<");
        rs.set_language(LanguageId::Rust);
        rs.set_caret(EditorPosition::new(1, 8));
        rs.insert_with_auto_close('\'');
        assert_eq!(rs.text(), "fn foo<'");
        assert_eq!(rs.primary_caret().head, EditorPosition::new(1, 9));

        let mut rs_ref = EditorSession::from_text("x: &");
        rs_ref.set_language(LanguageId::Rust);
        rs_ref.set_caret(EditorPosition::new(1, 5));
        rs_ref.insert_with_auto_close('\'');
        assert_eq!(rs_ref.text(), "x: &'");

        let mut rs_char = EditorSession::from_text("let c = ");
        rs_char.set_language(LanguageId::Rust);
        rs_char.set_caret(EditorPosition::new(1, 9));
        rs_char.insert_with_auto_close('\'');
        assert_eq!(rs_char.text(), "let c = ''");
        assert_eq!(rs_char.primary_caret().head, EditorPosition::new(1, 10));

        // All bracket & quote pairs auto-close and overtype in JS/TS
        for (open, close) in [
            ('(', ')'),
            ('[', ']'),
            ('{', '}'),
            ('"', '"'),
            ('\'', '\''),
            ('`', '`'),
        ] {
            let mut s = EditorSession::from_text("");
            s.set_language(LanguageId::TypeScript);
            insert_with_auto_close(&mut s, open);
            assert_eq!(s.text(), format!("{open}{close}"));
            assert_eq!(s.primary_caret().head, EditorPosition::new(1, 2));
            insert_with_auto_close(&mut s, close);
            assert_eq!(s.text(), format!("{open}{close}"));
            assert_eq!(s.primary_caret().head, EditorPosition::new(1, 3));
        }
    }

    #[test]
    fn multiline_move_and_copy_lines_handle_blocks_and_boundaries() {
        let mut session = EditorSession::from_text("a\nb\nc\nd");
        session.set_selection(EditorPosition::new(2, 1), EditorPosition::new(3, 2));

        move_lines_up(&mut session);
        assert_eq!(session.text(), "b\nc\na\nd");
        assert_eq!(session.primary_caret().anchor, EditorPosition::new(1, 1));
        assert_eq!(session.primary_caret().head, EditorPosition::new(2, 2));

        // Moving up at line 1 is a safe no-op
        move_lines_up(&mut session);
        assert_eq!(session.text(), "b\nc\na\nd");

        // Copy multi-line block down keeps block contiguous
        copy_lines_down(&mut session);
        assert_eq!(session.text(), "b\nc\nb\nc\na\nd");
        assert_eq!(session.primary_caret().anchor, EditorPosition::new(3, 1));
        assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

        // Move down to bottom and verify bottom boundary no-op
        move_lines_down(&mut session);
        move_lines_down(&mut session);
        assert_eq!(session.text(), "b\nc\na\nd\nb\nc");
        move_lines_down(&mut session);
        assert_eq!(session.text(), "b\nc\na\nd\nb\nc");
    }
}
