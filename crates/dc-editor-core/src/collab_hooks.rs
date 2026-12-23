//! Rust-to-Rust collaboration hooks for `dc-editor-core`:
//! - Exact char-offset mutation records (`rope_change_record`) feeding both LSP and CRDT sync,
//! - Applying remote CRDT patches directly to `Document` / `EditorSession` Rope **without**
//!   polluting local `UndoStack`, while keeping carets, decorations, Tree-sitter, and LSP coherent.

use crate::deco::{Bias, EditMap};
use crate::document::{
    Document, DocumentChangeRecord, DocumentMutationEvent, EditDelta, EditorPosition,
    normalize_line_endings,
};
use crate::session::{Caret, EditorSession};
use ropey::Rope;
use serde::{Deserialize, Serialize};

/// Single contiguous char-offset text patch produced by a remote CRDT op or local CRDT undo/redo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabRopePatch {
    pub start_char: usize,
    pub delete_len: usize,
    pub insert_text: String,
}

/// Computes an exact pre-edit [`DocumentChangeRecord`] including char, scalar, UTF-8, and UTF-16 columns.
pub(crate) fn rope_change_record(
    rope: &Rope,
    start_char: usize,
    end_char: usize,
    new_text: String,
) -> DocumentChangeRecord {
    let total = rope.len_chars();
    let s = start_char.min(total);
    let e = end_char.clamp(s, total);

    let start_line = rope.char_to_line(s);
    let start_line_char = rope.line_to_char(start_line);
    let start_col = s.saturating_sub(start_line_char);
    let start_utf8_col = rope
        .char_to_byte(s)
        .saturating_sub(rope.char_to_byte(start_line_char));
    let start_utf16_col = rope
        .char_to_utf16_cu(s)
        .saturating_sub(rope.char_to_utf16_cu(start_line_char));

    let end_line = rope.char_to_line(e);
    let end_line_char = rope.line_to_char(end_line);
    let end_col = e.saturating_sub(end_line_char);
    let end_utf8_col = rope
        .char_to_byte(e)
        .saturating_sub(rope.char_to_byte(end_line_char));
    let end_utf16_col = rope
        .char_to_utf16_cu(e)
        .saturating_sub(rope.char_to_utf16_cu(end_line_char));

    DocumentChangeRecord {
        start_char: s,
        end_char: e,
        start_line,
        start_col,
        end_line,
        end_col,
        start_utf8_col,
        end_utf8_col,
        start_utf16_col,
        end_utf16_col,
        new_text,
    }
}

/// Samples up to `max_samples` evenly spaced line prefixes across any `Rope` snapshot in
/// `O(max_samples)` without holding a session lock.
pub fn minimap_slice_from_rope(rope: &Rope, max_samples: usize) -> Vec<String> {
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

impl Document {
    /// Applies sequential collaborative CRDT patches directly to the Rope **without** recording
    /// anything on the local `UndoStack` (since collaborative per-site undo is owned by the CRDT).
    ///
    /// Emits incremental `DocumentMutationEvent`s so LSP stays 100% synchronized.
    pub fn apply_collab_patches(&mut self, patches: &[CollabRopePatch]) -> Vec<EditDelta> {
        if patches.is_empty() {
            return Vec::new();
        }

        let mut deltas = Vec::with_capacity(patches.len());
        let mut incremental_changes = Vec::with_capacity(patches.len());

        for patch in patches {
            let doc_len = self.rope.len_chars();
            let start = patch.start_char.min(doc_len);
            let end = start.saturating_add(patch.delete_len).min(doc_len);
            let text = if patch.insert_text.contains('\r') {
                normalize_line_endings(&patch.insert_text)
            } else {
                patch.insert_text.clone()
            };
            if start == end && text.is_empty() {
                continue;
            }
            incremental_changes.push(rope_change_record(&self.rope, start, end, text.clone()));
            let inserted_chars = text.chars().count();
            if start < end {
                self.rope.remove(start..end);
            }
            if !text.is_empty() {
                self.rope.insert(start, &text);
            }
            let start_pos = self.char_to_pos(start);
            let line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars = self.cached_sampled_max_line_chars.max(line_len);
            deltas.push((start, end, inserted_chars));
        }

        if deltas.is_empty() {
            return deltas;
        }

        self.pending_changes
            .push(DocumentMutationEvent::Incremental {
                changes: incremental_changes,
            });
        let next_state = self.next_state_id;
        self.next_state_id = self.next_state_id.saturating_add(1);
        self.state_id = next_state;
        self.revision = self.revision.saturating_add(1);
        deltas
    }

    /// Marks the document clean at its current state (used after Host confirms a collaborative save).
    pub fn mark_clean_at_current_state(&mut self) {
        self.saved_state_id = self.state_id;
    }
}

impl EditorSession {
    /// Applies sequential collaborative CRDT patches directly to the session Rope, updating
    /// decorations, syntax highlighter checkpoints, Tree-sitter state, and primary/secondary carets
    /// without mutating local `UndoStack` (works even when the guest session is `read_only`).
    ///
    /// When `preserve_local_carets` is `true` (incoming remote edit), local carets are remapped
    /// through each patch delta so the local user's cursor shifts naturally. When `false` (local
    /// CRDT undo/redo), the primary caret moves to the end of the final restored patch.
    pub fn apply_collab_patches(
        &mut self,
        patches: &[CollabRopePatch],
        preserve_local_carets: bool,
    ) -> Vec<EditDelta> {
        if patches.is_empty() {
            return Vec::new();
        }

        let mut primary_offsets: Vec<(usize, usize)> = self
            .carets
            .iter()
            .map(|c| {
                (
                    self.document.pos_to_char(c.anchor),
                    self.document.pos_to_char(c.head),
                )
            })
            .collect();
        let mut secondary_offsets: Vec<(usize, usize)> = self
            .secondary_carets
            .iter()
            .map(|c| {
                (
                    self.document.pos_to_char(c.anchor),
                    self.document.pos_to_char(c.head),
                )
            })
            .collect();

        let pre_bookmark_starts = self.bookmarks.snapshot_pre_edit_line_starts(&self.document);
        let deltas = self.document.apply_collab_patches(patches);
        if deltas.is_empty() {
            return deltas;
        }
        self.bookmarks
            .on_sequential_deltas(&pre_bookmark_starts, &deltas, &self.document);

        // Apply each sequential delta in order to decorations and caret char offsets.
        let mut earliest_char = usize::MAX;
        for &delta in &deltas {
            earliest_char = earliest_char.min(delta.0);
            let single = [delta];
            self.decorations.track_edit(&single);
            let map = EditMap::new(&single);
            for (anchor, head) in &mut primary_offsets {
                *anchor = map.map(*anchor, Bias::Right);
                *head = map.map(*head, Bias::Right);
            }
            for (anchor, head) in &mut secondary_offsets {
                *anchor = map.map(*anchor, Bias::Right);
                *head = map.map(*head, Bias::Right);
            }
        }

        let earliest_line = self
            .document
            .char_to_pos(earliest_char.min(self.document.len_chars()))
            .line
            .saturating_sub(1);
        self.highlighter.invalidate_from_line(earliest_line);
        self.semantic_tokens.retain(|tok| tok.line < earliest_line);
        self.ts_state.invalidate();
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        self.fold_ranges_rev = None;

        if preserve_local_carets {
            self.carets = primary_offsets
                .into_iter()
                .map(|(a, h)| Caret {
                    anchor: self.document.char_to_pos(a),
                    head: self.document.char_to_pos(h),
                    virtual_col: None,
                })
                .collect();
        } else if let Some(&(start, _, inserted)) = deltas.last() {
            let pos = self.document.char_to_pos(start + inserted);
            self.carets = vec![Caret::at(pos)];
            self.block_selection = None;
        }

        self.secondary_carets = secondary_offsets
            .into_iter()
            .map(|(a, h)| Caret {
                anchor: self.document.char_to_pos(a),
                head: self.document.char_to_pos(h),
                virtual_col: None,
            })
            .collect();
        if self.secondary_carets.is_empty() {
            self.secondary_carets
                .push(Caret::at(EditorPosition::new(1, 1)));
        }
        self.normalize_carets();
        deltas
    }

    /// Marks the session clean after a host-confirmed collaborative save.
    pub fn mark_collab_saved(&mut self) {
        self.document.mark_clean_at_current_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_collab_patches_update_readonly_rope_remap_carets_and_never_pollute_undo() {
        let mut session = EditorSession::from_text("hello world");
        session.set_caret(EditorPosition::new(1, 7)); // before "world"
        session.set_read_only(true);

        // Remote peer inserts "// " at start of line 1
        let deltas = session.apply_collab_patches(
            &[CollabRopePatch {
                start_char: 0,
                delete_len: 0,
                insert_text: "// ".to_string(),
            }],
            true,
        );
        assert_eq!(deltas.len(), 1);
        assert_eq!(session.text(), "// hello world");
        assert_eq!(session.primary_caret().head, EditorPosition::new(1, 10));
        assert!(!session.document().can_undo());

        // Pending changes carry exact char offsets for LSP/CRDT
        let pending = session.drain_pending_changes();
        assert_eq!(pending.len(), 1);
        match &pending[0] {
            DocumentMutationEvent::Incremental { changes } => {
                assert_eq!(changes[0].start_char, 0);
                assert_eq!(changes[0].end_char, 0);
                assert_eq!(changes[0].new_text, "// ");
            }
            DocumentMutationEvent::FullReset => panic!("expected incremental"),
        }
    }
}
