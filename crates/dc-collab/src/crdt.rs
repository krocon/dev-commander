//! Hardened Pure-Rust RGA (Replicated Growable Array) Text CRDT with:
//! - Deterministic tie-breaking & causal out-of-order buffering,
//! - Unique `OpId` deduplication across `Insert`, `Delete`, AND `Undelete` (100% idempotent on network retries!),
//! - Chunked block storage + O(1) `OpId -> chunk` indexing (eliminating O(N) `Vec::insert` & linear scans),
//! - Per-site local undo/redo that never corrupts on duplicate deliveries,
//! - Bounded history & safe tombstone compaction.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Globally unique identifier for a collaboration replica / participant.
pub type SiteId = u64;

/// Maximum nodes stored inside a single chunk before splitting (keeps inserts O(1) bounded).
const CHUNK_SPLIT_THRESHOLD: usize = 256;

/// Default maximum number of raw history operations retained before compacting redundant churn.
pub const DEFAULT_MAX_HISTORY_OPS: usize = 100_000;

/// Strictly ordered Lamport operation identifier (`clock` primary, `site` tie-breaker).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub struct OpId {
    pub clock: u64,
    pub site: SiteId,
}

/// Wire-serializable CRDT text operation exchanged between replicas.
///
/// Every variant carries a globally unique [`OpId`] so duplicate network deliveries of
/// `Insert`, `Delete`, or `Undelete` are strictly idempotent and never corrupt `local_undo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CrdtOp {
    Insert {
        id: OpId,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<OpId>,
        ch: char,
    },
    Delete {
        op_id: OpId,
        target: OpId,
        actor: SiteId,
    },
    Undelete {
        op_id: OpId,
        target: OpId,
        actor: SiteId,
    },
}

impl CrdtOp {
    /// Returns the authenticated replica `SiteId` claiming authorship of this operation.
    pub const fn author_site(&self) -> SiteId {
        match self {
            Self::Insert { id, .. } => id.site,
            Self::Delete { actor, .. } | Self::Undelete { actor, .. } => *actor,
        }
    }

    /// Returns the unique [`OpId`] identifying this operation packet.
    pub const fn op_id(&self) -> OpId {
        match self {
            Self::Insert { id, .. } => *id,
            Self::Delete { op_id, .. } | Self::Undelete { op_id, .. } => *op_id,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RgaNode {
    pub(crate) id: OpId,
    pub(crate) ch: char,
    pub(crate) deleted: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct RgaChunk {
    pub(crate) chunk_id: u64,
    pub(crate) nodes: Vec<RgaNode>,
    pub(crate) visible_count: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum LocalEditBatch {
    Inserted(Vec<OpId>),
    Deleted(Vec<OpId>),
    Compound {
        deleted: Vec<OpId>,
        inserted: Vec<OpId>,
    },
}

/// Replicated Growable Array (RGA) collaborative text buffer for a single replica site.
#[derive(Debug, Clone)]
pub struct RgaDocument {
    pub(crate) site_id: SiteId,
    pub(crate) clock: u64,
    pub(crate) chunks: Vec<RgaChunk>,
    pub(crate) next_chunk_id: u64,
    pub(crate) chunk_slot: HashMap<u64, usize>,
    pub(crate) node_chunk: HashMap<OpId, u64>,
    pub(crate) visible_len: usize,
    pub(crate) total_nodes: usize,
    pub(crate) known_ids: HashSet<OpId>,
    pub(crate) applied_mutations: HashSet<OpId>,
    pub(crate) delete_ledger: HashMap<OpId, Vec<(SiteId, i64)>>,
    pub(crate) pending_inserts: HashMap<OpId, Vec<CrdtOp>>,
    pub(crate) undo_stack: Vec<LocalEditBatch>,
    pub(crate) redo_stack: Vec<LocalEditBatch>,
    pub(crate) history: Vec<CrdtOp>,
    pub(crate) max_history_ops: usize,
}

impl RgaDocument {
    /// Creates an empty collaborative RGA document bound to `site_id`.
    pub fn new(site_id: SiteId) -> Self {
        let mut chunk_slot = HashMap::new();
        chunk_slot.insert(0, 0);
        Self {
            site_id,
            clock: 0,
            chunks: vec![RgaChunk {
                chunk_id: 0,
                nodes: Vec::new(),
                visible_count: 0,
            }],
            next_chunk_id: 1,
            chunk_slot,
            node_chunk: HashMap::new(),
            visible_len: 0,
            total_nodes: 0,
            known_ids: HashSet::new(),
            applied_mutations: HashSet::new(),
            delete_ledger: HashMap::new(),
            pending_inserts: HashMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            history: Vec::new(),
            max_history_ops: DEFAULT_MAX_HISTORY_OPS,
        }
    }

    /// Configures a custom maximum history size before automatic snapshot compaction.
    pub fn with_max_history_ops(mut self, max_history_ops: usize) -> Self {
        self.max_history_ops = max_history_ops.max(64);
        self
    }

    /// Returns the replica site identifier that owns this document instance.
    pub fn site_id(&self) -> SiteId {
        self.site_id
    }

    /// Returns the current Lamport clock value.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Returns the number of currently visible Unicode scalar values (`char`s).
    pub fn len(&self) -> usize {
        self.visible_len
    }

    /// Returns the total number of stored RGA nodes (visible + tombstones).
    pub fn total_node_count(&self) -> usize {
        self.total_nodes
    }

    /// Returns the number of tombstoned nodes currently retained in the RGA structure.
    pub fn tombstone_count(&self) -> usize {
        self.total_nodes.saturating_sub(self.visible_len)
    }

    /// Returns `true` when there are no visible characters in the document.
    pub fn is_empty(&self) -> bool {
        self.visible_len == 0
    }

    /// Returns the number of causally buffered inserts waiting for missing predecessors.
    pub fn pending_insert_count(&self) -> usize {
        self.pending_inserts.values().map(Vec::len).sum()
    }

    /// Returns `true` if this site has at least one local edit available to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if this site has at least one undone edit available to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns operations applied to this replica (used to sync newly joined guests).
    pub fn history_ops(&self) -> &[CrdtOp] {
        &self.history
    }

    /// Produces a compact snapshot stream of operations representing the current visible
    /// document state without redundant delete/undelete churn.
    pub fn snapshot_ops(&self) -> Vec<CrdtOp> {
        let mut ops = Vec::with_capacity(self.visible_len);
        let mut prev: Option<OpId> = None;
        for chunk in &self.chunks {
            for node in &chunk.nodes {
                if !node.deleted {
                    ops.push(CrdtOp::Insert {
                        id: node.id,
                        after: prev,
                        ch: node.ch,
                    });
                    prev = Some(node.id);
                }
            }
        }
        ops
    }

    /// Compacts tombstoned nodes that have no causally pending children waiting on them
    /// (safe to invoke at quiescent checkpoints or when tombstone ratio grows large).
    /// Returns the number of tombstones reclaimed.
    pub fn compact_tombstones(&mut self) -> usize {
        if !self.pending_inserts.is_empty() {
            return 0;
        }
        let mut removed = 0usize;
        for chunk in &mut self.chunks {
            let before = chunk.nodes.len();
            chunk.nodes.retain(|node| {
                if node.deleted {
                    self.node_chunk.remove(&node.id);
                    self.known_ids.remove(&node.id);
                    self.delete_ledger.remove(&node.id);
                    false
                } else {
                    true
                }
            });
            removed += before - chunk.nodes.len();
        }
        self.total_nodes = self.total_nodes.saturating_sub(removed);

        // Drop empty non-first chunks to keep chunk list compact.
        if self.chunks.len() > 1 {
            self.chunks.retain(|c| !c.nodes.is_empty());
            if self.chunks.is_empty() {
                self.chunks.push(RgaChunk {
                    chunk_id: self.next_chunk_id,
                    nodes: Vec::new(),
                    visible_count: 0,
                });
                self.next_chunk_id += 1;
            }
            self.rebuild_chunk_slots();
        }

        if removed > 0 {
            self.history = self.snapshot_ops();
        }
        removed
    }

    /// Materializes the current visible document contents as a UTF-8 `String`.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.visible_len);
        for chunk in &self.chunks {
            for node in &chunk.nodes {
                if !node.deleted {
                    out.push(node.ch);
                }
            }
        }
        out
    }

    /// Inserts `text` at visible character offset `pos` (clamped to `self.len()`),
    /// recording the batch on this site's local undo stack and returning the ops to broadcast.
    pub fn local_insert_str(&mut self, pos: usize, text: &str) -> Vec<CrdtOp> {
        if text.is_empty() {
            return Vec::new();
        }

        let clamped_pos = pos.min(self.visible_len);
        let mut after = self.predecessor_id_for_visible_pos(clamped_pos);
        let char_count = text.chars().count();
        let mut ops = Vec::with_capacity(char_count);
        let mut inserted_ids = Vec::with_capacity(char_count);

        for ch in text.chars() {
            let id = self.next_op_id();
            let op = CrdtOp::Insert { id, after, ch };
            self.apply_remote(op.clone());
            ops.push(op);
            inserted_ids.push(id);
            after = Some(id);
        }

        if !inserted_ids.is_empty() {
            self.undo_stack.push(LocalEditBatch::Inserted(inserted_ids));
            self.redo_stack.clear();
        }

        ops
    }

    /// Deletes up to `len` visible characters starting at visible offset `pos`,
    /// recording the batch on this site's local undo stack and returning the ops to broadcast.
    pub fn local_delete_range(&mut self, pos: usize, len: usize) -> Vec<CrdtOp> {
        if len == 0 || pos >= self.visible_len {
            return Vec::new();
        }

        let want = len.min(self.visible_len - pos);
        let mut target_ids = Vec::with_capacity(want);
        let mut seen_visible = 0usize;

        for chunk in &self.chunks {
            if seen_visible + chunk.visible_count <= pos {
                seen_visible += chunk.visible_count;
                continue;
            }
            for node in &chunk.nodes {
                if node.deleted {
                    continue;
                }
                if seen_visible >= pos && target_ids.len() < want {
                    target_ids.push(node.id);
                    if target_ids.len() == want {
                        break;
                    }
                }
                seen_visible += 1;
            }
            if target_ids.len() == want {
                break;
            }
        }

        if target_ids.is_empty() {
            return Vec::new();
        }

        let mut ops = Vec::with_capacity(target_ids.len());
        for &target in &target_ids {
            let op_id = self.next_op_id();
            let op = CrdtOp::Delete {
                op_id,
                target,
                actor: self.site_id,
            };
            self.apply_remote(op.clone());
            ops.push(op);
        }

        self.undo_stack.push(LocalEditBatch::Deleted(target_ids));
        self.redo_stack.clear();
        ops
    }

    /// Undoes ONLY the most recent local edit batch authored by `self.site_id`,
    /// leaving edits authored by all other collaborators untouched.
    pub fn local_undo(&mut self) -> Vec<CrdtOp> {
        let Some(batch) = self.undo_stack.pop() else {
            return Vec::new();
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

        for op in &ops {
            self.apply_remote(op.clone());
        }

        self.redo_stack.push(batch);
        ops
    }

    /// Redoes the most recently undone local edit batch authored by `self.site_id`.
    pub fn local_redo(&mut self) -> Vec<CrdtOp> {
        let Some(batch) = self.redo_stack.pop() else {
            return Vec::new();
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

        for op in &ops {
            self.apply_remote(op.clone());
        }

        self.undo_stack.push(batch);
        ops
    }

    /// Applies a remote (or replayed) CRDT operation deterministically and **idempotently**,
    /// buffering causally out-of-order inserts until their predecessor arrives and deduplicating
    /// repeated `Insert`, `Delete`, and `Undelete` deliveries by `OpId`.
    pub fn apply_remote(&mut self, op: CrdtOp) {
        match op {
            CrdtOp::Insert { id, after, ch } => {
                if self.known_ids.contains(&id) {
                    return;
                }
                self.clock = self.clock.max(id.clock);

                if let Some(parent_id) = after
                    && !self.known_ids.contains(&parent_id)
                {
                    let waiting = self.pending_inserts.entry(parent_id).or_default();
                    if !waiting.iter().any(|existing| existing.op_id() == id) {
                        waiting.push(CrdtOp::Insert { id, after, ch });
                    }
                    return;
                }

                self.insert_ready_and_drain(id, after, ch);
            }
            CrdtOp::Delete {
                op_id,
                target,
                actor,
            } => {
                // Strictly idempotent deduplication: duplicate network retries are ignored!
                if !self.applied_mutations.insert(op_id) {
                    return;
                }
                self.clock = self.clock.max(op_id.clock);
                self.push_history(CrdtOp::Delete {
                    op_id,
                    target,
                    actor,
                });
                self.apply_delete_delta(target, actor, 1);
            }
            CrdtOp::Undelete {
                op_id,
                target,
                actor,
            } => {
                // Strictly idempotent deduplication: duplicate network retries are ignored!
                if !self.applied_mutations.insert(op_id) {
                    return;
                }
                self.clock = self.clock.max(op_id.clock);
                self.push_history(CrdtOp::Undelete {
                    op_id,
                    target,
                    actor,
                });
                self.apply_delete_delta(target, actor, -1);
            }
        }
    }

    /// Applies a slice of remote operations in sequence.
    pub fn apply_remote_batch(&mut self, ops: &[CrdtOp]) {
        for op in ops {
            self.apply_remote(op.clone());
        }
    }

    pub(crate) fn next_op_id(&mut self) -> OpId {
        self.clock += 1;
        OpId {
            clock: self.clock,
            site: self.site_id,
        }
    }

    pub(crate) fn push_history(&mut self, op: CrdtOp) {
        self.history.push(op);
        if self.history.len() > self.max_history_ops {
            // Compact history into clean minimal insert sequence for late-join bootstrap
            // while keeping live RGA nodes & undo stack intact.
            self.history = self.snapshot_ops();
        }
    }

    pub(crate) fn find_node_location(&self, id: OpId) -> Option<(usize, usize)> {
        let &chunk_id = self.node_chunk.get(&id)?;
        let &slot = self.chunk_slot.get(&chunk_id)?;
        let chunk = self.chunks.get(slot)?;
        let pos = chunk.nodes.iter().position(|n| n.id == id)?;
        Some((slot, pos))
    }

    fn insert_ready_and_drain(&mut self, initial_id: OpId, initial_after: Option<OpId>, ch: char) {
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

            // Scan forward across chunk boundaries while sibling OpId > new id.
            loop {
                let len = self.chunks[chunk_idx].nodes.len();
                while node_idx < len && self.chunks[chunk_idx].nodes[node_idx].id > id {
                    node_idx += 1;
                }
                if node_idx < len {
                    break;
                }
                // Reached end of this chunk; check if the first node of the next chunk also has id > new id.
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
            }
            self.total_nodes += 1;
            self.node_chunk.insert(id, target_chunk_id);
            self.known_ids.insert(id);
            self.push_history(CrdtOp::Insert { id, after, ch });

            if self.chunks[chunk_idx].nodes.len() >= CHUNK_SPLIT_THRESHOLD {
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

    pub(crate) fn split_chunk(&mut self, slot: usize) {
        let mid = self.chunks[slot].nodes.len() / 2;
        let right_nodes = self.chunks[slot].nodes.split_off(mid);
        let right_visible = right_nodes.iter().filter(|n| !n.deleted).count();
        self.chunks[slot].visible_count = self.chunks[slot]
            .visible_count
            .saturating_sub(right_visible);

        let right_chunk_id = self.next_chunk_id;
        self.next_chunk_id += 1;
        for node in &right_nodes {
            self.node_chunk.insert(node.id, right_chunk_id);
        }

        self.chunks.insert(
            slot + 1,
            RgaChunk {
                chunk_id: right_chunk_id,
                nodes: right_nodes,
                visible_count: right_visible,
            },
        );
        self.rebuild_chunk_slots();
    }

    fn rebuild_chunk_slots(&mut self) {
        self.chunk_slot.clear();
        for (slot, chunk) in self.chunks.iter().enumerate() {
            self.chunk_slot.insert(chunk.chunk_id, slot);
        }
    }

    fn apply_delete_delta(&mut self, target: OpId, actor: SiteId, delta: i64) {
        let actors = self.delete_ledger.entry(target).or_default();
        if let Some((_, count)) = actors.iter_mut().find(|(a, _)| *a == actor) {
            *count += delta;
        } else {
            actors.push((actor, delta));
        }

        let now_deleted = actors.iter().any(|(_, count)| *count > 0);
        if let Some((slot, pos)) = self.find_node_location(target) {
            let node = &mut self.chunks[slot].nodes[pos];
            if node.deleted != now_deleted {
                node.deleted = now_deleted;
                if now_deleted {
                    self.chunks[slot].visible_count =
                        self.chunks[slot].visible_count.saturating_sub(1);
                    self.visible_len = self.visible_len.saturating_sub(1);
                } else {
                    self.chunks[slot].visible_count += 1;
                    self.visible_len += 1;
                }
            }
        }
    }

    pub(crate) fn is_target_deleted(&self, target: OpId) -> bool {
        self.delete_ledger
            .get(&target)
            .is_some_and(|actors| actors.iter().any(|(_, count)| *count > 0))
    }

    pub(crate) fn predecessor_id_for_visible_pos(&self, visible_pos: usize) -> Option<OpId> {
        if visible_pos == 0 {
            return None;
        }
        let target_visible_idx = visible_pos - 1;
        let mut seen = 0usize;
        for chunk in &self.chunks {
            if seen + chunk.visible_count <= target_visible_idx {
                seen += chunk.visible_count;
                continue;
            }
            for node in &chunk.nodes {
                if !node.deleted {
                    if seen == target_visible_idx {
                        return Some(node.id);
                    }
                    seen += 1;
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct XorShift64(u64);

    impl XorShift64 {
        fn new(seed: u64) -> Self {
            Self(if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            })
        }

        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn gen_range(&mut self, upper: usize) -> usize {
            if upper <= 1 {
                return 0;
            }
            (self.next_u64() as usize) % upper
        }

        fn shuffle<T>(&mut self, slice: &mut [T]) {
            for i in (1..slice.len()).rev() {
                let j = self.gen_range(i + 1);
                slice.swap(i, j);
            }
        }
    }

    #[test]
    fn deterministic_tie_breaking_converges_for_concurrent_same_position_inserts() {
        let mut alice = RgaDocument::new(1);
        let mut bob = RgaDocument::new(2);

        let alice_ops = alice.local_insert_str(0, "hello");
        let bob_ops = bob.local_insert_str(0, "world");

        alice.apply_remote_batch(&bob_ops);
        bob.apply_remote_batch(&alice_ops);

        assert_eq!(alice.text(), bob.text());
        assert_eq!(alice.text(), "worldhello");
    }

    #[test]
    fn out_of_order_causal_delivery_and_delete_before_insert_converge() {
        let mut a = RgaDocument::new(1);
        let ops_insert = a.local_insert_str(0, "abcdef");
        let ops_delete = a.local_delete_range(2, 2); // deletes "cd"
        let ops_undo = a.local_undo(); // restores "cd"
        let ops_redo = a.local_redo(); // deletes "cd" again -> "abef"

        assert_eq!(a.text(), "abef");

        let mut all_ops = Vec::new();
        all_ops.extend(ops_insert);
        all_ops.extend(ops_delete);
        all_ops.extend(ops_undo);
        all_ops.extend(ops_redo);

        let mut b = RgaDocument::new(2);
        for op in all_ops.iter().rev() {
            b.apply_remote(op.clone());
        }

        assert_eq!(b.pending_insert_count(), 0);
        assert_eq!(b.text(), "abef");
        assert_eq!(a.text(), b.text());
    }

    #[test]
    fn duplicate_delete_and_undelete_packets_never_corrupt_ledger_or_local_undo() {
        let mut alice = RgaDocument::new(1);
        let mut bob = RgaDocument::new(2);

        let ins = alice.local_insert_str(0, "abcdef");
        bob.apply_remote_batch(&ins);

        let del = alice.local_delete_range(2, 2); // deletes "cd" -> "abef"
        // Simulate aggressive network retry delivering the exact same Delete packets 3 times!
        bob.apply_remote_batch(&del);
        bob.apply_remote_batch(&del);
        bob.apply_remote_batch(&del);
        alice.apply_remote_batch(&del);
        assert_eq!(alice.text(), "abef");
        assert_eq!(bob.text(), "abef");

        // Now Alice presses Undo ONCE -> "cd" MUST reappear on both Alice AND Bob!
        let undo = alice.local_undo();
        bob.apply_remote_batch(&undo);
        // Duplicate the Undelete packet too!
        bob.apply_remote_batch(&undo);
        alice.apply_remote_batch(&undo);

        assert_eq!(alice.text(), "abcdef");
        assert_eq!(bob.text(), "abcdef");

        // Now Alice presses Redo ONCE -> "cd" MUST disappear cleanly again!
        let redo = alice.local_redo();
        bob.apply_remote_batch(&redo);
        bob.apply_remote_batch(&redo);
        assert_eq!(alice.text(), "abef");
        assert_eq!(bob.text(), "abef");
    }

    #[test]
    fn per_site_local_undo_never_undoes_partner_edits() {
        let mut host = RgaDocument::new(1);
        let mut guest = RgaDocument::new(2);

        let op1 = host.local_insert_str(0, "fn main() {}\n");
        guest.apply_remote_batch(&op1);

        let op2 = guest.local_insert_str(11, "println!(\"hi\");");
        host.apply_remote_batch(&op2);

        let op3 = host.local_insert_str(0, "// header\n");
        guest.apply_remote_batch(&op3);

        assert_eq!(host.text(), "// header\nfn main() {println!(\"hi\");}\n");
        assert_eq!(host.text(), guest.text());

        let host_undo = host.local_undo();
        guest.apply_remote_batch(&host_undo);
        assert_eq!(host.text(), "fn main() {println!(\"hi\");}\n");
        assert_eq!(guest.text(), host.text());

        let guest_undo = guest.local_undo();
        host.apply_remote_batch(&guest_undo);
        assert_eq!(host.text(), "fn main() {}\n");
        assert_eq!(guest.text(), host.text());

        let host_redo = host.local_redo();
        guest.apply_remote_batch(&host_redo);
        assert_eq!(host.text(), "// header\nfn main() {}\n");
        assert_eq!(guest.text(), host.text());
    }

    #[test]
    fn fuzz_1000_plus_duplicated_and_shuffled_ops_converge_and_preserve_undo() {
        const CLIENT_COUNT: usize = 4;
        const ROUNDS: usize = 30;
        const ACTIONS_PER_CLIENT_PER_ROUND: usize = 10;

        let mut rng = XorShift64::new(0xDC04_4045_CAFE_BABE);
        let mut clients: Vec<RgaDocument> =
            (1..=CLIENT_COUNT as SiteId).map(RgaDocument::new).collect();

        let alphabet = [
            "a", "b", "c", "x", "y", "z", "\n", " ", "fn ", "let ", "ü", "🚀", "0", "9",
        ];
        let mut total_ops_generated = 0usize;

        for round in 0..ROUNDS {
            let mut round_ops: Vec<(usize, Vec<CrdtOp>)> = Vec::new();

            for (client_idx, doc) in clients.iter_mut().enumerate() {
                let mut produced = Vec::new();
                for _ in 0..ACTIONS_PER_CLIENT_PER_ROUND {
                    let action = rng.gen_range(100);
                    let ops = if action < 55 || doc.is_empty() {
                        let pos = rng.gen_range(doc.len() + 1);
                        let snippet = alphabet[rng.gen_range(alphabet.len())];
                        doc.local_insert_str(pos, snippet)
                    } else if action < 78 {
                        let pos = rng.gen_range(doc.len());
                        let del_len = 1 + rng.gen_range(3);
                        doc.local_delete_range(pos, del_len)
                    } else if action < 90 {
                        doc.local_undo()
                    } else {
                        doc.local_redo()
                    };
                    produced.extend(ops);
                }
                total_ops_generated += produced.len();
                round_ops.push((client_idx, produced));
            }

            // Deliver EVERY packet with duplicates (2x) AND shuffled order across peers!
            for (target_idx, doc) in clients.iter_mut().enumerate() {
                let mut inbox: Vec<CrdtOp> = Vec::new();
                for (origin_idx, ops) in &round_ops {
                    if *origin_idx != target_idx {
                        inbox.extend(ops.iter().cloned());
                        // Simulate network retries duplicating every Insert/Delete/Undelete packet!
                        inbox.extend(ops.iter().cloned());
                    }
                }
                let mut delivery_rng =
                    XorShift64::new(((round as u64 + 1) << 16) ^ (target_idx as u64 + 1) ^ 0x5A5A);
                delivery_rng.shuffle(&mut inbox);
                doc.apply_remote_batch(&inbox);
            }

            let reference = clients[0].text();
            for (idx, doc) in clients.iter().enumerate() {
                assert_eq!(doc.pending_insert_count(), 0);
                assert_eq!(
                    doc.text(),
                    reference,
                    "client {idx} diverged from client 0 at round {round}"
                );
            }
        }

        // Verify local_undo still works cleanly and converges after heavy duplicated traffic!
        for idx in 0..CLIENT_COUNT {
            let undo_ops = clients[idx].local_undo();
            for (other_idx, other) in clients.iter_mut().enumerate() {
                if other_idx != idx {
                    other.apply_remote_batch(&undo_ops);
                    other.apply_remote_batch(&undo_ops);
                }
            }
        }
        let final_ref = clients[0].text();
        for doc in &clients {
            assert_eq!(doc.text(), final_ref);
        }

        assert!(total_ops_generated >= 1_000);
    }

    #[test]
    fn chunked_storage_scales_to_20000_chars_and_compacts_tombstones() {
        let mut doc = RgaDocument::new(1).with_max_history_ops(5_000);
        let line = "const item = 42;\n"; // 17 chars
        for _ in 0..1_200 {
            doc.local_insert_str(doc.len(), line);
        }
        assert_eq!(doc.len(), 1_200 * line.len());
        assert!(doc.chunks.len() > 50, "expected chunked block storage");
        assert!(doc.history_ops().len() <= 25_000);

        // Delete first 5,000 chars and compact tombstones.
        doc.local_delete_range(0, 5_000);
        assert_eq!(doc.tombstone_count(), 5_000);
        let reclaimed = doc.compact_tombstones();
        assert_eq!(reclaimed, 5_000);
        assert_eq!(doc.tombstone_count(), 0);
        assert_eq!(doc.len(), 1_200 * line.len() - 5_000);
    }

    #[test]
    fn handles_unicode_duplicate_inserts_and_out_of_bounds_clamping() {
        let mut doc = RgaDocument::new(7);
        let ops = doc.local_insert_str(999, "Grüß 🚀");
        doc.apply_remote_batch(&ops);
        assert_eq!(doc.text(), "Grüß 🚀");
        assert_eq!(doc.len(), 6);

        let del = doc.local_delete_range(4, 100);
        assert_eq!(del.len(), 2);
        assert_eq!(doc.text(), "Grüß");
        assert!(doc.local_delete_range(100, 5).is_empty());
    }
}
