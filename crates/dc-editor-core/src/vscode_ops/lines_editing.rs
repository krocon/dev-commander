use super::*;

impl EditorSession {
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
