use super::*;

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
}
