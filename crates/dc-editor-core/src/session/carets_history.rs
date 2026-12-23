use super::*;

impl EditorSession {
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

        let before_state_id = self.document.state_id();
        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);

        let deltas = self.document.apply_edits(edits, coalesce);
        self.bookmarks.on_forward_edits(
            &pre_bookmark_starts,
            &deltas,
            &self.document,
            before_state_id,
            self.document.state_id(),
        );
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
        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);
        let (deltas, restored_sel) = self.document.undo_with_selection()?;
        self.bookmarks.on_history_deltas(
            &pre_bookmark_starts,
            &deltas,
            &self.document,
            self.document.state_id(),
        );
        let earliest = deltas.iter().map(|d| d.0).min().unwrap_or(0);
        self.sync_after_history_deltas(&deltas, sec, restored_sel);
        Some(earliest)
    }

    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let sec = self.snapshot_secondary_char_offsets();
        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);
        let Some((deltas, restored_sel)) = self.document.redo_with_selection() else {
            return false;
        };
        self.bookmarks.on_history_deltas(
            &pre_bookmark_starts,
            &deltas,
            &self.document,
            self.document.state_id(),
        );
        self.sync_after_history_deltas(&deltas, sec, restored_sel);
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
        let before_state_id = self.document.state_id();
        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);
        let deltas = crate::search::replace_match(&mut self.document, matched, replacement);
        if deltas.is_empty() {
            return Ok(0);
        }
        self.bookmarks.on_forward_edits(
            &pre_bookmark_starts,
            &deltas,
            &self.document,
            before_state_id,
            self.document.state_id(),
        );
        self.sync_after_history_deltas(&deltas, sec, None);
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
        let before_state_id = self.document.state_id();
        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);
        let (count, deltas) =
            crate::search::replace_all(&mut self.document, query, replacement, options, None)?;
        if !deltas.is_empty() {
            self.bookmarks.on_forward_edits(
                &pre_bookmark_starts,
                &deltas,
                &self.document,
                before_state_id,
                self.document.state_id(),
            );
            self.sync_after_history_deltas(&deltas, sec, None);
        }
        Ok(count)
    }

    fn sync_after_history_deltas(
        &mut self,
        deltas: &[EditDelta],
        secondary_offsets: Vec<(usize, usize)>,
        restored_selection: Option<Vec<(EditorPosition, EditorPosition)>>,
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
        if let Some(sel) = restored_selection
            && !sel.is_empty()
        {
            self.carets = sel
                .into_iter()
                .map(|(a, h)| Caret {
                    anchor: self.clamp_position(a).0,
                    head: self.clamp_position(h).0,
                    virtual_col: None,
                })
                .collect();
        } else if let Some(&(start, _, inserted)) = deltas.last() {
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
}
