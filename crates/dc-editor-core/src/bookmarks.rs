//! In-memory bookmark line tracking across rope edits, undo/redo, and collaborative patches.
//!
//! Zero overhead for buffers without bookmarks (`entries().is_empty()` fast path) and zero extra
//! IPCs per keystroke: tracked lines travel inside existing [`crate::session::ViewportFrame`]
//! responses and are persisted atomically on buffer save.

use crate::deco::{Bias, EditMap};
use crate::document::{Document, EditDelta};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

const MAX_BOOKMARK_SNAPSHOTS: usize = 256;

/// Lightweight `(id, line)` projection of an active bookmark tracked by an [`crate::EditorSession`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TrackedBookmarkLine {
    pub id: String,
    pub line: usize,
}

/// Tracks bookmark 1-based line numbers across incremental document edits with lossless
/// `state_id`-indexed undo/redo restoration.
#[derive(Debug, Clone, Default)]
pub struct BookmarkLineTracker {
    bookmarks: Vec<TrackedBookmarkLine>,
    persisted: Vec<TrackedBookmarkLine>,
    snapshots: VecDeque<(u64, Vec<TrackedBookmarkLine>)>,
}

impl BookmarkLineTracker {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bookmarks.is_empty()
    }

    #[must_use]
    pub fn entries(&self) -> &[TrackedBookmarkLine] {
        &self.bookmarks
    }

    /// Returns `true` when at least one tracked bookmark line differs from its last persisted line.
    #[must_use]
    pub fn has_line_changes(&self) -> bool {
        self.bookmarks != self.persisted
    }

    /// Marks the current in-memory lines as synchronized with `BookmarkStore` on disk.
    pub fn mark_persisted(&mut self) {
        self.persisted = self.bookmarks.clone();
    }

    /// Replaces the tracked bookmark set from the authoritative `BookmarkStore` for this file.
    pub fn sync_from_store(
        &mut self,
        entries: Vec<TrackedBookmarkLine>,
        total_lines: usize,
        current_state_id: u64,
    ) {
        let max_line = total_lines.max(1);
        let normalized: Vec<TrackedBookmarkLine> = entries
            .into_iter()
            .map(|entry| TrackedBookmarkLine {
                id: entry.id,
                line: entry.line.clamp(1, max_line),
            })
            .collect();
        self.bookmarks = normalized.clone();
        self.persisted = normalized;
        if self.bookmarks.is_empty() {
            self.snapshots.clear();
        } else {
            // Retain snapshots only for still-existing bookmark ids and record current state.
            let active_ids: HashMap<&str, usize> = self
                .bookmarks
                .iter()
                .map(|b| (b.id.as_str(), b.line))
                .collect();
            for (_, snap) in &mut self.snapshots {
                snap.retain(|entry| active_ids.contains_key(entry.id.as_str()));
            }
            self.record_snapshot(current_state_id);
        }
    }

    /// Captures pre-edit char offsets of column 1 for each tracked bookmark.
    /// Returns an empty `Vec` immediately when the buffer has no bookmarks.
    #[must_use]
    pub fn snapshot_pre_edit_line_starts(&self, doc: &Document) -> Vec<(String, usize)> {
        if self.bookmarks.is_empty() {
            return Vec::new();
        }
        let max_idx = doc.line_count().saturating_sub(1);
        self.bookmarks
            .iter()
            .map(|entry| {
                let line_idx = entry.line.saturating_sub(1).min(max_idx);
                (entry.id.clone(), doc.rope().line_to_char(line_idx))
            })
            .collect()
    }

    /// Updates tracked bookmark lines after a forward edit batch and stores `before_state_id` /
    /// `after_state_id` snapshots so Undo/Redo restores exact pre-edit lines even after deletions.
    pub fn on_forward_edits(
        &mut self,
        pre_line_starts: &[(String, usize)],
        deltas: &[EditDelta],
        post_doc: &Document,
        before_state_id: u64,
        after_state_id: u64,
    ) -> bool {
        if self.bookmarks.is_empty() || deltas.is_empty() {
            return false;
        }
        if !self.has_snapshot(before_state_id) {
            self.record_snapshot(before_state_id);
        }
        let changed = self.apply_edit_map(pre_line_starts, deltas, post_doc);
        self.record_snapshot(after_state_id);
        changed
    }

    /// Updates tracked bookmark lines after `undo` or `redo`, preferring the exact recorded
    /// `after_state_id` snapshot (merged by bookmark id) and falling back to `EditMap` for any
    /// bookmark created after the original snapshot.
    pub fn on_history_deltas(
        &mut self,
        pre_line_starts: &[(String, usize)],
        deltas: &[EditDelta],
        post_doc: &Document,
        after_state_id: u64,
    ) -> bool {
        if self.bookmarks.is_empty() {
            return false;
        }
        let max_line = post_doc.line_count().max(1);
        if let Some(snapshot) = self.find_snapshot(after_state_id).cloned() {
            let snap_map: HashMap<&str, usize> = snapshot
                .iter()
                .map(|entry| (entry.id.as_str(), entry.line))
                .collect();
            let pre_map: HashMap<&str, usize> = pre_line_starts
                .iter()
                .map(|(id, off)| (id.as_str(), *off))
                .collect();
            let edit_map = EditMap::new(deltas);
            let mut changed = false;
            for entry in &mut self.bookmarks {
                let next_line = if let Some(&snap_line) = snap_map.get(entry.id.as_str()) {
                    snap_line.clamp(1, max_line)
                } else if let Some(&old_start) = pre_map.get(entry.id.as_str()) {
                    let mapped = edit_map.map(old_start, Bias::Right);
                    post_doc
                        .char_to_pos(mapped.min(post_doc.len_chars()))
                        .line
                        .clamp(1, max_line)
                } else {
                    entry.line.clamp(1, max_line)
                };
                if next_line != entry.line {
                    entry.line = next_line;
                    changed = true;
                }
            }
            return changed;
        }

        if deltas.is_empty() {
            return false;
        }
        self.apply_edit_map(pre_line_starts, deltas, post_doc)
    }

    /// Updates tracked bookmark lines across sequential collaborative CRDT rope patches.
    pub fn on_sequential_deltas(
        &mut self,
        pre_line_starts: &[(String, usize)],
        deltas: &[EditDelta],
        post_doc: &Document,
    ) -> bool {
        if self.bookmarks.is_empty() || deltas.is_empty() {
            return false;
        }
        let mut offsets: HashMap<&str, usize> = pre_line_starts
            .iter()
            .map(|(id, off)| (id.as_str(), *off))
            .collect();
        for &delta in deltas {
            let single = [delta];
            let map = EditMap::new(&single);
            for offset in offsets.values_mut() {
                *offset = map.map(*offset, Bias::Right);
            }
        }
        let max_line = post_doc.line_count().max(1);
        let doc_len = post_doc.len_chars();
        let mut changed = false;
        for entry in &mut self.bookmarks {
            if let Some(&mapped_char) = offsets.get(entry.id.as_str()) {
                let next_line = post_doc
                    .char_to_pos(mapped_char.min(doc_len))
                    .line
                    .clamp(1, max_line);
                if next_line != entry.line {
                    entry.line = next_line;
                    changed = true;
                }
            }
        }
        self.snapshots.clear();
        changed
    }

    /// Clamps tracked lines into `[1, total_lines]` after a full buffer reload and clears stale
    /// `state_id` undo snapshots.
    pub fn on_full_reload(&mut self, total_lines: usize) -> bool {
        self.snapshots.clear();
        if self.bookmarks.is_empty() {
            return false;
        }
        let max_line = total_lines.max(1);
        let mut changed = false;
        for entry in &mut self.bookmarks {
            let clamped = entry.line.clamp(1, max_line);
            if clamped != entry.line {
                entry.line = clamped;
                changed = true;
            }
        }
        changed
    }

    fn apply_edit_map(
        &mut self,
        pre_line_starts: &[(String, usize)],
        deltas: &[EditDelta],
        post_doc: &Document,
    ) -> bool {
        let pre_map: HashMap<&str, usize> = pre_line_starts
            .iter()
            .map(|(id, off)| (id.as_str(), *off))
            .collect();
        let edit_map = EditMap::new(deltas);
        let max_line = post_doc.line_count().max(1);
        let doc_len = post_doc.len_chars();
        let mut changed = false;
        for entry in &mut self.bookmarks {
            let Some(&old_start) = pre_map.get(entry.id.as_str()) else {
                continue;
            };
            let mapped_char = edit_map.map(old_start, Bias::Right);
            let next_line = post_doc
                .char_to_pos(mapped_char.min(doc_len))
                .line
                .clamp(1, max_line);
            if next_line != entry.line {
                entry.line = next_line;
                changed = true;
            }
        }
        changed
    }

    fn has_snapshot(&self, state_id: u64) -> bool {
        self.snapshots.iter().any(|(id, _)| *id == state_id)
    }

    fn find_snapshot(&self, state_id: u64) -> Option<&Vec<TrackedBookmarkLine>> {
        self.snapshots
            .iter()
            .rev()
            .find(|(id, _)| *id == state_id)
            .map(|(_, entries)| entries)
    }

    fn record_snapshot(&mut self, state_id: u64) {
        if let Some((_, existing)) = self.snapshots.iter_mut().find(|(id, _)| *id == state_id) {
            *existing = self.bookmarks.clone();
            return;
        }
        if self.snapshots.len() >= MAX_BOOKMARK_SNAPSHOTS {
            self.snapshots.pop_front();
        }
        self.snapshots.push_back((state_id, self.bookmarks.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EditorSession;
    use crate::document::EditorPosition;

    fn bm(id: &str, line: usize) -> TrackedBookmarkLine {
        TrackedBookmarkLine {
            id: id.to_string(),
            line,
        }
    }

    #[test]
    fn tracks_insertions_above_at_col1_midline_and_on_empty_lines() {
        let mut session = EditorSession::from_text("line1\nline2\nline3\n\nline5\n");
        session.sync_tracked_bookmarks(vec![bm("b3", 3), bm("b4", 4), bm("b5", 5)]);

        // Insert two lines above line 3 -> b3: 3->5, b4: 4->6, b5: 5->7.
        session.set_caret(EditorPosition::new(1, 1));
        session.insert_text("topA\ntopB\n");
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b3", 5), bm("b4", 6), bm("b5", 7)]
        );
        assert!(session.has_dirty_tracked_bookmarks());

        // Press Enter at col 1 of bookmarked line 5 ("line3") -> follows "line3" to line 6!
        session.set_caret(EditorPosition::new(5, 1));
        session.insert_newline();
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b3", 6), bm("b4", 7), bm("b5", 8)]
        );

        // Press Enter mid-line of line 6 ("li|ne3") -> b3 stays on line 6, b4/b5 shift down!
        session.set_caret(EditorPosition::new(6, 3));
        session.insert_newline();
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b3", 6), bm("b4", 8), bm("b5", 9)]
        );

        // Type on empty bookmarked line 8 ("b4"), then press Enter at its end -> b4 stays on line 8!
        session.set_caret(EditorPosition::new(8, 1));
        session.insert_text("const x = 1;");
        assert_eq!(session.tracked_bookmarks()[1], bm("b4", 8));
        session.insert_newline();
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b3", 6), bm("b4", 8), bm("b5", 10)]
        );
    }

    #[test]
    fn restores_exact_lines_on_undo_and_redo_even_after_deleting_bookmarked_lines() {
        let mut session = EditorSession::from_text("l1\nl2\nl3\nl4\nl5\nl6\nl7\n");
        session.sync_tracked_bookmarks(vec![bm("b4", 4), bm("b5", 5), bm("b7", 7)]);

        // Delete lines 3..=6 completely (collapsing both b4 and b5 to line 3, b7 to line 3).
        session.replace_pos_range(EditorPosition::new(3, 1), EditorPosition::new(7, 1), "");
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b4", 3), bm("b5", 3), bm("b7", 3)]
        );
        assert!(session.has_dirty_tracked_bookmarks());

        // Undo restores exact original lines 4, 5, 7 AND clears dirty flag!
        assert!(session.undo());
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b4", 4), bm("b5", 5), bm("b7", 7)]
        );
        assert!(!session.has_dirty_tracked_bookmarks());

        // Redo reapplies exact shifted positions.
        assert!(session.redo());
        assert_eq!(
            session.tracked_bookmarks(),
            &[bm("b4", 3), bm("b5", 3), bm("b7", 3)]
        );
        assert!(session.has_dirty_tracked_bookmarks());
    }

    #[test]
    fn viewport_frame_omits_tracked_bookmarks_when_empty_and_includes_when_present() {
        let mut session = EditorSession::from_text("a\nb\nc\n");
        let empty_frame = session.viewport_frame(1, 10, 0, 80);
        assert!(empty_frame.tracked_bookmarks.is_empty());
        let empty_json = serde_json::to_string(&empty_frame).expect("serialize empty frame");
        assert!(!empty_json.contains("trackedBookmarks"));

        session.sync_tracked_bookmarks(vec![bm("bm-1", 2)]);
        session.set_caret(EditorPosition::new(1, 1));
        session.insert_newline();
        let tracked_frame = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(tracked_frame.tracked_bookmarks, vec![bm("bm-1", 3)]);
    }

    #[test]
    fn tracks_collab_patches_and_clamps_on_reload() {
        let mut session = EditorSession::from_text("a\nb\nc\nd\n");
        session.sync_tracked_bookmarks(vec![bm("bm-c", 3)]);

        let deltas = session.apply_collab_patches(
            &[crate::CollabRopePatch {
                start_char: 0,
                delete_len: 0,
                insert_text: "x\ny\n".to_string(),
            }],
            true,
        );
        assert!(!deltas.is_empty());
        assert_eq!(session.tracked_bookmarks(), &[bm("bm-c", 5)]);

        // Reload with a shorter file clamps safely to [1, line_count].
        session.reload_from_text("only1\nonly2");
        assert_eq!(session.tracked_bookmarks(), &[bm("bm-c", 2)]);
    }
}
