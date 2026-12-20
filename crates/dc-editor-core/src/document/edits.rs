use super::*;

impl Document {
    /// Drains all incremental or reset mutation events accumulated since the last drain.
    pub fn drain_pending_changes(&mut self) -> Vec<DocumentMutationEvent> {
        std::mem::take(&mut self.pending_changes)
    }

    /// Returns whether any unconsumed mutation events are waiting to be flushed to LSP.
    pub fn has_pending_changes(&self) -> bool {
        !self.pending_changes.is_empty()
    }

    /// Clears accumulated mutation events (e.g. immediately after sending a fresh `didOpen`).
    pub fn clear_pending_changes(&mut self) {
        self.pending_changes.clear();
    }

    /// Returns up to `limit` most recent buffer edit history entries in chronological order.
    pub fn recent_edits(&self, limit: usize) -> Vec<RecentEditEntry> {
        if limit == 0 || self.recent_edits.is_empty() {
            return Vec::new();
        }
        let skip = self.recent_edits.len().saturating_sub(limit);
        self.recent_edits.iter().skip(skip).cloned().collect()
    }

    fn push_recent_edit(
        &mut self,
        version: u64,
        start_line: usize,
        end_line: usize,
        old_text: &str,
        new_text: &str,
    ) {
        let entry = RecentEditEntry {
            version,
            start_line: start_line.max(1),
            end_line: end_line.max(start_line.max(1)),
            old_text: truncate_utf8_bytes(old_text, MAX_RECENT_EDIT_SNIPPET_BYTES),
            new_text: truncate_utf8_bytes(new_text, MAX_RECENT_EDIT_SNIPPET_BYTES),
            timestamp_ms: now_millis(),
        };
        if self.recent_edits.len() >= MAX_RECENT_EDIT_HISTORY {
            self.recent_edits.pop_front();
        }
        self.recent_edits.push_back(entry);
    }

    /// Applies a single replacement `[start_char, end_char) -> replacement` and pushes to undo history.
    pub fn replace_range(
        &mut self,
        start_char: usize,
        end_char: usize,
        replacement: &str,
        coalesce: CoalesceKind,
    ) -> Vec<EditDelta> {
        self.apply_edits(
            vec![(start_char, end_char, replacement.to_owned())],
            coalesce,
        )
    }

    /// Applies a batch of non-overlapping edits `(start_char, end_char, replacement)` expressed in
    /// pre-edit coordinates, recording them as one atomic undo transaction.
    ///
    /// Returns sorted pre-edit deltas `(from_char, to_char, inserted_char_len)`.
    pub fn apply_edits(
        &mut self,
        mut edits: Vec<(usize, usize, String)>,
        coalesce: CoalesceKind,
    ) -> Vec<EditDelta> {
        if edits.is_empty() {
            return Vec::new();
        }

        let doc_len = self.rope.len_chars();
        for (start, end, text) in &mut edits {
            *start = (*start).min(doc_len);
            *end = (*end).clamp(*start, doc_len);
            if text.contains('\r') {
                *text = normalize_line_endings(text);
            }
        }
        edits.sort_by_key(|(start, end, _)| (*start, *end));

        // Coalesce/clamp overlapping ranges so back-to-front rope mutations can never
        // observe out-of-bounds indices.
        let mut normalized_edits: Vec<(usize, usize, String)> = Vec::with_capacity(edits.len());
        for (start, end, text) in edits {
            if let Some(prev) = normalized_edits.last_mut()
                && start < prev.1
            {
                prev.1 = prev.1.max(end);
                prev.2.push_str(&text);
            } else {
                normalized_edits.push((start, end, text));
            }
        }

        let mut deltas = Vec::with_capacity(normalized_edits.len());
        let mut recorded = Vec::with_capacity(normalized_edits.len());
        let mut incremental_changes = Vec::with_capacity(normalized_edits.len());

        // Apply back-to-front so earlier char indices remain valid during batch application.
        for (start, end, new_text) in normalized_edits.into_iter().rev() {
            incremental_changes.push(rope_change_record(&self.rope, start, end, new_text.clone()));
            let old_text = self.rope.slice(start..end).to_string();
            let inserted_chars = new_text.chars().count();
            if start < end {
                self.rope.remove(start..end);
            }
            if !new_text.is_empty() {
                self.rope.insert(start, &new_text);
            }
            deltas.push((start, end, inserted_chars));
            recorded.push(EditChange {
                start_char: start,
                end_char: end,
                old_text,
                new_text,
            });
        }

        deltas.reverse();
        recorded.reverse();

        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }

        let before_state_id = self.state_id;
        let after_state_id = self.mint_state_id();
        self.state_id = after_state_id;
        let next_revision = self.revision.saturating_add(1);
        for change in &recorded {
            let start_pos = self.char_to_pos(change.start_char);
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let added_lines = change.new_text.matches('\n').count();
            let removed_lines = change.old_text.matches('\n').count();
            let end_line = start_pos.line + added_lines.max(removed_lines);
            self.push_recent_edit(
                next_revision,
                start_pos.line,
                end_line,
                &change.old_text,
                &change.new_text,
            );
        }
        self.undo.push(EditTransaction {
            changes: recorded,
            compound_steps: Vec::new(),
            coalesce,
            before_state_id,
            after_state_id,
            selection_snapshot: None,
        });
        self.revision = next_revision;
        deltas
    }

    pub fn begin_undo_group(&mut self) {
        self.undo.begin_group();
    }

    pub fn end_undo_group(&mut self) {
        self.undo.end_group();
    }

    pub fn in_undo_group(&self) -> bool {
        self.undo.in_group()
    }

    pub(crate) fn apply_undo_transaction_steps(
        &mut self,
        tx: &EditTransaction,
        deltas_out: &mut Vec<EditDelta>,
        incremental_out: &mut Vec<DocumentChangeRecord>,
        rev: u64,
    ) {
        if !tx.compound_steps.is_empty() {
            for step in tx.compound_steps.iter().rev() {
                self.apply_undo_transaction_steps(step, deltas_out, incremental_out, rev);
            }
            return;
        }

        let mut step_deltas = Vec::with_capacity(tx.changes.len());
        let mut shift: isize = 0;
        let mut reverse_ops = Vec::with_capacity(tx.changes.len());
        for change in &tx.changes {
            let cur_start = (change.start_char as isize + shift).max(0) as usize;
            let new_len = change.new_text.chars().count();
            let old_len = change.old_text.chars().count();
            let cur_end = (cur_start + new_len).min(self.rope.len_chars());
            reverse_ops.push((cur_start, cur_end, change.old_text.clone(), old_len));
            shift += new_len as isize - old_len as isize;
        }

        for (start, end, restore_text, restore_len) in reverse_ops.into_iter().rev() {
            incremental_out.push(rope_change_record(
                &self.rope,
                start,
                end,
                restore_text.clone(),
            ));
            if start < end {
                self.rope.remove(start..end);
            }
            if !restore_text.is_empty() {
                self.rope.insert(start, &restore_text);
            }
            step_deltas.push((start, end, restore_len));
        }
        step_deltas.reverse();
        deltas_out.extend(step_deltas);

        for change in &tx.changes {
            let start_pos = self.char_to_pos(change.start_char.min(self.rope.len_chars()));
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let span = change
                .old_text
                .matches('\n')
                .count()
                .max(change.new_text.matches('\n').count());
            self.push_recent_edit(
                rev,
                start_pos.line,
                start_pos.line + span,
                &change.new_text,
                &change.old_text,
            );
        }
    }

    pub(crate) fn apply_redo_transaction_steps(
        &mut self,
        tx: &EditTransaction,
        deltas_out: &mut Vec<EditDelta>,
        incremental_out: &mut Vec<DocumentChangeRecord>,
        rev: u64,
    ) {
        if !tx.compound_steps.is_empty() {
            for step in &tx.compound_steps {
                self.apply_redo_transaction_steps(step, deltas_out, incremental_out, rev);
            }
            return;
        }

        let mut step_deltas = Vec::with_capacity(tx.changes.len());
        for change in tx.changes.iter().rev() {
            let start = change.start_char.min(self.rope.len_chars());
            let end = change.end_char.clamp(start, self.rope.len_chars());
            let new_len = change.new_text.chars().count();
            incremental_out.push(rope_change_record(
                &self.rope,
                start,
                end,
                change.new_text.clone(),
            ));
            if start < end {
                self.rope.remove(start..end);
            }
            if !change.new_text.is_empty() {
                self.rope.insert(start, &change.new_text);
            }
            step_deltas.push((start, end, new_len));
        }
        step_deltas.reverse();
        deltas_out.extend(step_deltas);

        for change in &tx.changes {
            let start_pos = self.char_to_pos(change.start_char.min(self.rope.len_chars()));
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let span = change
                .old_text
                .matches('\n')
                .count()
                .max(change.new_text.matches('\n').count());
            self.push_recent_edit(
                rev,
                start_pos.line,
                start_pos.line + span,
                &change.old_text,
                &change.new_text,
            );
        }
    }

    /// Undoes the latest transaction and returns sorted edit deltas applied during undo.
    pub fn undo(&mut self) -> Option<Vec<EditDelta>> {
        self.undo_with_selection().map(|(deltas, _)| deltas)
    }

    /// Redoes the latest undone transaction and returns sorted edit deltas applied during redo.
    pub fn redo(&mut self) -> Option<Vec<EditDelta>> {
        self.redo_with_selection().map(|(deltas, _)| deltas)
    }
}
