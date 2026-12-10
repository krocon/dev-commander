//! Exact visible char-offset delta extraction, coalescing, clean seed initialization,
//! and atomic multi-edit / local-undo coupling between `RgaDocument` and `dc-editor-core` Rope.

use crate::crdt::{CrdtOp, LocalEditBatch, OpId, RgaDocument, RgaNode, SiteId};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Chunk split threshold mirrored from `crdt.rs`.
const DELTA_CHUNK_SPLIT_THRESHOLD: usize = 256;

/// Single atomic visible-text transition produced when applying a CRDT operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RgaTextDelta {
    Insert { char_pos: usize, ch: char },
    Delete { char_pos: usize, len: usize },
}

/// Coalesced contiguous char-offset text patch ready to apply to a `ropey::Rope` / `EditorSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoalescedTextPatch {
    pub start_char: usize,
    pub delete_len: usize,
    pub insert_text: String,
}

/// Sequential local edit `(start_char, delete_len, insert_text)` drained from `dc-editor-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCharEdit {
    pub start_char: usize,
    pub delete_len: usize,
    pub insert_text: String,
}

/// Collapses adjacent sequential [`RgaTextDelta`] items into minimal [`CoalescedTextPatch`] steps.
pub fn coalesce_deltas(deltas: &[RgaTextDelta]) -> Vec<CoalescedTextPatch> {
    let mut patches: Vec<CoalescedTextPatch> = Vec::new();
    for delta in deltas {
        match delta {
            RgaTextDelta::Insert { char_pos, ch } => {
                if let Some(last) = patches.last_mut()
                    && last.delete_len == 0
                    && last.start_char + last.insert_text.chars().count() == *char_pos
                {
                    last.insert_text.push(*ch);
                    continue;
                }
                patches.push(CoalescedTextPatch {
                    start_char: *char_pos,
                    delete_len: 0,
                    insert_text: ch.to_string(),
                });
            }
            RgaTextDelta::Delete { char_pos, len } => {
                if *len == 0 {
                    continue;
                }
                if let Some(last) = patches.last_mut()
                    && last.insert_text.is_empty()
                    && last.start_char == *char_pos
                {
                    last.delete_len += *len;
                    continue;
                }
                patches.push(CoalescedTextPatch {
                    start_char: *char_pos,
                    delete_len: *len,
                    insert_text: String::new(),
                });
            }
        }
    }
    patches
}

impl RgaDocument {
    /// Creates an `RgaDocument` pre-seeded with `initial_text` using synthetic `site = 0` ops
    /// so initial file contents are NEVER placed on the host's or guests' local undo stacks.
    pub fn from_initial_text(site_id: SiteId, initial_text: &str) -> Self {
        let mut doc = Self::new(site_id);
        if initial_text.is_empty() {
            return doc;
        }
        let mut after: Option<OpId> = None;
        for (clock, ch) in (1_u64..).zip(initial_text.chars()) {
            let id = OpId { clock, site: 0 };
            let _ = doc.apply_remote_with_deltas(CrdtOp::Insert { id, after, ch });
            after = Some(id);
        }
        doc
    }

    /// Applies a sequential batch of local Rope edits `(start_char, delete_len, insert_text)`,
    /// recording ONE atomic local undo step (compound if both delete and insert occurred) and
    /// returning the CRDT operations to broadcast.
    pub fn local_apply_char_edits(&mut self, edits: &[LocalCharEdit]) -> Vec<CrdtOp> {
        let mut all_ops = Vec::new();
        let mut deleted_targets = Vec::new();
        let mut inserted_ids = Vec::new();

        for edit in edits {
            if edit.delete_len > 0 && edit.start_char < self.visible_len {
                let targets = self.collect_visible_targets(edit.start_char, edit.delete_len);
                for target in targets {
                    let op_id = self.next_op_id();
                    let op = CrdtOp::Delete {
                        op_id,
                        target,
                        actor: self.site_id,
                    };
                    self.apply_remote(op.clone());
                    all_ops.push(op);
                    deleted_targets.push(target);
                }
            }

            if !edit.insert_text.is_empty() {
                let clamped = edit.start_char.min(self.visible_len);
                let mut after = self.predecessor_id_for_visible_pos(clamped);
                for ch in edit.insert_text.chars() {
                    let id = self.next_op_id();
                    let op = CrdtOp::Insert { id, after, ch };
                    self.apply_remote(op.clone());
                    all_ops.push(op);
                    inserted_ids.push(id);
                    after = Some(id);
                }
            }
        }

        if !deleted_targets.is_empty() && !inserted_ids.is_empty() {
            self.undo_stack.push(LocalEditBatch::Compound {
                deleted: deleted_targets,
                inserted: inserted_ids,
            });
            self.redo_stack.clear();
        } else if !inserted_ids.is_empty() {
            self.undo_stack.push(LocalEditBatch::Inserted(inserted_ids));
            self.redo_stack.clear();
        } else if !deleted_targets.is_empty() {
            self.undo_stack
                .push(LocalEditBatch::Deleted(deleted_targets));
            self.redo_stack.clear();
        }

        all_ops
    }

    /// Applies a single remote CRDT op and returns the exact sequential visible-text deltas
    /// needed to mirror the change directly onto a `dc-editor-core` Rope without full-text copy.
    pub fn apply_remote_with_deltas(&mut self, op: CrdtOp) -> Vec<RgaTextDelta> {
        let mut deltas = Vec::new();
        match op {
            CrdtOp::Insert { id, after, ch } => {
                if self.known_ids.contains(&id) {
                    return deltas;
                }
                self.clock = self.clock.max(id.clock);
                if let Some(parent_id) = after
                    && !self.known_ids.contains(&parent_id)
                {
                    let waiting = self.pending_inserts.entry(parent_id).or_default();
                    if !waiting.iter().any(|existing| existing.op_id() == id) {
                        waiting.push(CrdtOp::Insert { id, after, ch });
                    }
                    return deltas;
                }
                self.insert_ready_and_drain_with_deltas(id, after, ch, &mut deltas);
            }
            CrdtOp::Delete {
                op_id,
                target,
                actor,
            } => {
                if !self.applied_mutations.insert(op_id) {
                    return deltas;
                }
                self.clock = self.clock.max(op_id.clock);
                self.push_history(CrdtOp::Delete {
                    op_id,
                    target,
                    actor,
                });
                if let Some(delta) = self.apply_delete_delta_returning(target, actor, 1) {
                    deltas.push(delta);
                }
            }
            CrdtOp::Undelete {
                op_id,
                target,
                actor,
            } => {
                if !self.applied_mutations.insert(op_id) {
                    return deltas;
                }
                self.clock = self.clock.max(op_id.clock);
                self.push_history(CrdtOp::Undelete {
                    op_id,
                    target,
                    actor,
                });
                if let Some(delta) = self.apply_delete_delta_returning(target, actor, -1) {
                    deltas.push(delta);
                }
            }
        }
        deltas
    }

    /// Applies a batch of remote CRDT ops and returns all exact sequential visible-text deltas.
    pub fn apply_remote_batch_with_deltas(&mut self, ops: &[CrdtOp]) -> Vec<RgaTextDelta> {
        let mut all = Vec::new();
        for op in ops {
            all.extend(self.apply_remote_with_deltas(op.clone()));
        }
        all
    }

    /// Undoes ONLY this replica's latest local edit batch and returns `(broadcast_ops, rope_deltas)`.
    pub fn local_undo_with_deltas(&mut self) -> (Vec<CrdtOp>, Vec<RgaTextDelta>) {
        let Some(batch) = self.undo_stack.pop() else {
            return (Vec::new(), Vec::new());
        };
        let mut ops = Vec::new();
        match &batch {
            LocalEditBatch::Inserted(ids) => {
                for &target in ids {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Delete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
            LocalEditBatch::Deleted(ids) => {
                for &target in ids {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Undelete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
            LocalEditBatch::Compound { deleted, inserted } => {
                for &target in inserted {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Delete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
                for &target in deleted {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Undelete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
        }
        let deltas = self.apply_remote_batch_with_deltas(&ops);
        self.redo_stack.push(batch);
        (ops, deltas)
    }

    /// Redoes ONLY this replica's latest locally undone batch and returns `(broadcast_ops, rope_deltas)`.
    pub fn local_redo_with_deltas(&mut self) -> (Vec<CrdtOp>, Vec<RgaTextDelta>) {
        let Some(batch) = self.redo_stack.pop() else {
            return (Vec::new(), Vec::new());
        };
        let mut ops = Vec::new();
        match &batch {
            LocalEditBatch::Inserted(ids) => {
                for &target in ids {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Undelete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
            LocalEditBatch::Deleted(ids) => {
                for &target in ids {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Delete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
            LocalEditBatch::Compound { deleted, inserted } => {
                for &target in deleted {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Delete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
                for &target in inserted {
                    let op_id = self.next_op_id();
                    ops.push(CrdtOp::Undelete {
                        op_id,
                        target,
                        actor: self.site_id,
                    });
                }
            }
        }
        let deltas = self.apply_remote_batch_with_deltas(&ops);
        self.undo_stack.push(batch);
        (ops, deltas)
    }

    fn visible_pos_of_slot(&self, chunk_idx: usize, node_idx: usize) -> usize {
        let mut pos = 0usize;
        for chunk in &self.chunks[..chunk_idx] {
            pos += chunk.visible_count;
        }
        for node in &self.chunks[chunk_idx].nodes[..node_idx] {
            if !node.deleted {
                pos += 1;
            }
        }
        pos
    }

    fn collect_visible_targets(&self, pos: usize, len: usize) -> Vec<OpId> {
        let want = len.min(self.visible_len.saturating_sub(pos));
        let mut targets = Vec::with_capacity(want);
        let mut seen = 0usize;
        for chunk in &self.chunks {
            if seen + chunk.visible_count <= pos {
                seen += chunk.visible_count;
                continue;
            }
            for node in &chunk.nodes {
                if node.deleted {
                    continue;
                }
                if seen >= pos && targets.len() < want {
                    targets.push(node.id);
                    if targets.len() == want {
                        return targets;
                    }
                }
                seen += 1;
            }
        }
        targets
    }

    fn insert_ready_and_drain_with_deltas(
        &mut self,
        initial_id: OpId,
        initial_after: Option<OpId>,
        ch: char,
        deltas_out: &mut Vec<RgaTextDelta>,
    ) {
        let mut queue = VecDeque::new();
        queue.push_back((initial_id, initial_after, ch));

        while let Some((id, after, ch)) = queue.pop_front() {
            if self.known_ids.contains(&id) {
                continue;
            }
            self.clock = self.clock.max(id.clock);

            let (mut chunk_idx, mut node_idx) = match after {
                None => (0usize, 0usize),
                Some(parent_id) => match self.find_node_location(parent_id) {
                    Some((c_idx, n_idx)) => (c_idx, n_idx + 1),
                    None => {
                        let waiting = self.pending_inserts.entry(parent_id).or_default();
                        if !waiting.iter().any(|existing| existing.op_id() == id) {
                            waiting.push(CrdtOp::Insert { id, after, ch });
                        }
                        continue;
                    }
                },
            };

            loop {
                let len = self.chunks[chunk_idx].nodes.len();
                while node_idx < len && self.chunks[chunk_idx].nodes[node_idx].id > id {
                    node_idx += 1;
                }
                if node_idx < len {
                    break;
                }
                if chunk_idx + 1 < self.chunks.len()
                    && self.chunks[chunk_idx + 1]
                        .nodes
                        .first()
                        .is_some_and(|first| first.id > id)
                {
                    chunk_idx += 1;
                    node_idx = 0;
                } else {
                    break;
                }
            }

            let already_deleted = self.is_target_deleted(id);
            let char_pos = if already_deleted {
                0
            } else {
                self.visible_pos_of_slot(chunk_idx, node_idx)
            };

            let target_chunk_id = self.chunks[chunk_idx].chunk_id;
            self.chunks[chunk_idx].nodes.insert(
                node_idx,
                RgaNode {
                    id,
                    ch,
                    deleted: already_deleted,
                },
            );
            if !already_deleted {
                self.chunks[chunk_idx].visible_count += 1;
                self.visible_len += 1;
                deltas_out.push(RgaTextDelta::Insert { char_pos, ch });
            }
            self.total_nodes += 1;
            self.node_chunk.insert(id, target_chunk_id);
            self.known_ids.insert(id);
            self.push_history(CrdtOp::Insert { id, after, ch });

            if self.chunks[chunk_idx].nodes.len() >= DELTA_CHUNK_SPLIT_THRESHOLD {
                self.split_chunk(chunk_idx);
            }

            if let Some(waiting) = self.pending_inserts.remove(&id) {
                for pending_op in waiting {
                    if let CrdtOp::Insert {
                        id: child_id,
                        after: child_after,
                        ch: child_ch,
                    } = pending_op
                    {
                        queue.push_back((child_id, child_after, child_ch));
                    }
                }
            }
        }
    }

    fn apply_delete_delta_returning(
        &mut self,
        target: OpId,
        actor: SiteId,
        delta: i64,
    ) -> Option<RgaTextDelta> {
        let actors = self.delete_ledger.entry(target).or_default();
        if let Some((_, count)) = actors.iter_mut().find(|(a, _)| *a == actor) {
            *count += delta;
        } else {
            actors.push((actor, delta));
        }

        let now_deleted = actors.iter().any(|(_, count)| *count > 0);
        let (slot, pos) = self.find_node_location(target)?;
        let prev_deleted = self.chunks[slot].nodes[pos].deleted;
        if prev_deleted == now_deleted {
            return None;
        }

        let char_pos = self.visible_pos_of_slot(slot, pos);
        let ch = self.chunks[slot].nodes[pos].ch;
        self.chunks[slot].nodes[pos].deleted = now_deleted;
        if now_deleted {
            self.chunks[slot].visible_count = self.chunks[slot].visible_count.saturating_sub(1);
            self.visible_len = self.visible_len.saturating_sub(1);
            Some(RgaTextDelta::Delete { char_pos, len: 1 })
        } else {
            self.chunks[slot].visible_count += 1;
            self.visible_len += 1;
            Some(RgaTextDelta::Insert { char_pos, ch })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_patches_to_string(s: &mut String, patches: &[CoalescedTextPatch]) {
        for p in patches {
            let mut chars: Vec<char> = s.chars().collect();
            let start = p.start_char.min(chars.len());
            let end = (start + p.delete_len).min(chars.len());
            chars.splice(start..end, p.insert_text.chars());
            *s = chars.into_iter().collect();
        }
    }

    #[test]
    fn initial_seed_not_undoable_and_compound_replace_undoes_only_own_edits() {
        let mut host = RgaDocument::from_initial_text(1, "const x = 1;\n");
        let mut guest = RgaDocument::new(2);
        let seed_ops = host.snapshot_ops();
        let seed_deltas = guest.apply_remote_batch_with_deltas(&seed_ops);
        let mut guest_mirror = String::new();
        apply_patches_to_string(&mut guest_mirror, &coalesce_deltas(&seed_deltas));
        assert_eq!(guest_mirror, "const x = 1;\n");
        assert!(!host.can_undo(), "initial file seed must not be undoable");

        // Host replaces "x" -> "value", Guest inserts "// comment\n" at start
        let host_ops = host.local_apply_char_edits(&[LocalCharEdit {
            start_char: 6,
            delete_len: 1,
            insert_text: "value".to_string(),
        }]);
        let guest_ops = guest.local_apply_char_edits(&[LocalCharEdit {
            start_char: 0,
            delete_len: 0,
            insert_text: "// comment\n".to_string(),
        }]);
        let mut host_mirror = host.text();
        guest_mirror = guest.text();

        let h_deltas = host.apply_remote_batch_with_deltas(&guest_ops);
        let g_deltas = guest.apply_remote_batch_with_deltas(&host_ops);
        apply_patches_to_string(&mut host_mirror, &coalesce_deltas(&h_deltas));
        apply_patches_to_string(&mut guest_mirror, &coalesce_deltas(&g_deltas));

        assert_eq!(host.text(), "// comment\nconst value = 1;\n");
        assert_eq!(host_mirror, host.text());
        assert_eq!(guest.text(), host.text());
        assert_eq!(guest_mirror, guest.text());

        // Host presses Undo ONCE -> reverts "value" back to "x" while keeping Guest's "// comment\n"!
        let (undo_ops, local_deltas) = host.local_undo_with_deltas();
        apply_patches_to_string(&mut host_mirror, &coalesce_deltas(&local_deltas));
        let remote_deltas = guest.apply_remote_batch_with_deltas(&undo_ops);
        apply_patches_to_string(&mut guest_mirror, &coalesce_deltas(&remote_deltas));

        assert_eq!(host.text(), "// comment\nconst x = 1;\n");
        assert_eq!(host_mirror, host.text());
        assert_eq!(guest.text(), host.text());
        assert_eq!(guest_mirror, guest.text());
    }
}
