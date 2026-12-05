//! Pure-Rust RGA (Replicated Growable Array) Text CRDT with deterministic tie-breaking,
//! causal out-of-order buffering, and per-site local undo/redo.
//!
//! Convergence guarantee:
//! - Inserts attach after `after: Option<OpId>` and scan past siblings whose `OpId > new_id`
//!   (descending `OpId` order), producing an order-independent canonical pre-order DFS.
//! - Deletes and Undeletes accumulate signed per-actor counts in a commutative ledger, so
//!   arbitrary out-of-order delivery (including Delete/Undelete before Insert) converges
//!   deterministically to identical text on every replica.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Globally unique identifier for a collaboration replica / participant.
pub type SiteId = u64;

/// Strictly ordered Lamport operation identifier (`clock` primary, `site` tie-breaker).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpId {
    pub clock: u64,
    pub site: SiteId,
}

/// Wire-serializable CRDT text operation exchanged between replicas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CrdtOp {
    Insert {
        id: OpId,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<OpId>,
        ch: char,
    },
    Delete {
        target: OpId,
        actor: SiteId,
    },
    Undelete {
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
}

#[derive(Debug, Clone, Copy)]
struct RgaNode {
    id: OpId,
    ch: char,
    deleted: bool,
}

#[derive(Debug, Clone)]
enum LocalEditBatch {
    Inserted(Vec<OpId>),
    Deleted(Vec<OpId>),
}

/// Replicated Growable Array (RGA) collaborative text buffer for a single replica site.
#[derive(Debug, Clone)]
pub struct RgaDocument {
    site_id: SiteId,
    clock: u64,
    nodes: Vec<RgaNode>,
    visible_len: usize,
    known_ids: HashSet<OpId>,
    /// Per-target, per-actor signed delete counts (`Delete` = +1, `Undelete` = -1).
    /// A node is tombstoned iff any actor has a positive balance (`count > 0`).
    delete_ledger: HashMap<OpId, Vec<(SiteId, i64)>>,
    /// Causal holdback buffer for inserts whose `after` predecessor has not yet arrived.
    pending_inserts: HashMap<OpId, Vec<CrdtOp>>,
    /// Operations authored locally by `self.site_id` for per-site undo.
    undo_stack: Vec<LocalEditBatch>,
    /// Locally undone batches eligible for per-site redo.
    redo_stack: Vec<LocalEditBatch>,
    /// Applied operation history for bootstrapping late-joining peers.
    history: Vec<CrdtOp>,
}

impl RgaDocument {
    /// Creates an empty collaborative RGA document bound to `site_id`.
    pub fn new(site_id: SiteId) -> Self {
        Self {
            site_id,
            clock: 0,
            nodes: Vec::new(),
            visible_len: 0,
            known_ids: HashSet::new(),
            delete_ledger: HashMap::new(),
            pending_inserts: HashMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            history: Vec::new(),
        }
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

    /// Returns all operations applied to this replica (used to sync newly joined guests).
    pub fn history_ops(&self) -> &[CrdtOp] {
        &self.history
    }

    /// Materializes the current visible document contents as a UTF-8 `String`.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.visible_len);
        for node in &self.nodes {
            if !node.deleted {
                out.push(node.ch);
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
        let mut ops = Vec::with_capacity(text.chars().count());
        let mut inserted_ids = Vec::with_capacity(text.chars().count());

        for ch in text.chars() {
            self.clock += 1;
            let id = OpId {
                clock: self.clock,
                site: self.site_id,
            };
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

        let mut target_ids = Vec::with_capacity(len.min(self.visible_len - pos));
        let mut visible_idx = 0usize;

        for node in &self.nodes {
            if node.deleted {
                continue;
            }
            if visible_idx >= pos && target_ids.len() < len {
                target_ids.push(node.id);
                if target_ids.len() == len {
                    break;
                }
            }
            visible_idx += 1;
        }

        if target_ids.is_empty() {
            return Vec::new();
        }

        let mut ops = Vec::with_capacity(target_ids.len());
        for &target in &target_ids {
            let op = CrdtOp::Delete {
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

        let ops: Vec<CrdtOp> = match &batch {
            LocalEditBatch::Inserted(ids) => ids
                .iter()
                .map(|&target| CrdtOp::Delete {
                    target,
                    actor: self.site_id,
                })
                .collect(),
            LocalEditBatch::Deleted(ids) => ids
                .iter()
                .map(|&target| CrdtOp::Undelete {
                    target,
                    actor: self.site_id,
                })
                .collect(),
        };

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

        let ops: Vec<CrdtOp> = match &batch {
            LocalEditBatch::Inserted(ids) => ids
                .iter()
                .map(|&target| CrdtOp::Undelete {
                    target,
                    actor: self.site_id,
                })
                .collect(),
            LocalEditBatch::Deleted(ids) => ids
                .iter()
                .map(|&target| CrdtOp::Delete {
                    target,
                    actor: self.site_id,
                })
                .collect(),
        };

        for op in &ops {
            self.apply_remote(op.clone());
        }

        self.undo_stack.push(batch);
        ops
    }

    /// Applies a remote (or replayed) CRDT operation deterministically, buffering
    /// causally out-of-order inserts until their predecessor arrives.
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
                    self.pending_inserts
                        .entry(parent_id)
                        .or_default()
                        .push(CrdtOp::Insert { id, after, ch });
                    return;
                }

                self.insert_ready_and_drain(id, after, ch);
            }
            CrdtOp::Delete { target, actor } => {
                self.history.push(CrdtOp::Delete { target, actor });
                self.apply_delete_delta(target, actor, 1);
            }
            CrdtOp::Undelete { target, actor } => {
                self.history.push(CrdtOp::Undelete { target, actor });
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

    fn insert_ready_and_drain(&mut self, initial_id: OpId, initial_after: Option<OpId>, ch: char) {
        let mut queue = VecDeque::new();
        queue.push_back((initial_id, initial_after, ch));

        while let Some((id, after, ch)) = queue.pop_front() {
            if self.known_ids.contains(&id) {
                continue;
            }
            self.clock = self.clock.max(id.clock);

            let start_pos = match after {
                None => 0,
                Some(parent_id) => match self.nodes.iter().position(|n| n.id == parent_id) {
                    Some(idx) => idx + 1,
                    None => {
                        self.pending_inserts
                            .entry(parent_id)
                            .or_default()
                            .push(CrdtOp::Insert { id, after, ch });
                        continue;
                    }
                },
            };

            let mut insert_pos = start_pos;
            while insert_pos < self.nodes.len() && self.nodes[insert_pos].id > id {
                insert_pos += 1;
            }

            let already_deleted = self.is_target_deleted(id);
            self.nodes.insert(
                insert_pos,
                RgaNode {
                    id,
                    ch,
                    deleted: already_deleted,
                },
            );
            if !already_deleted {
                self.visible_len += 1;
            }
            self.known_ids.insert(id);
            self.history.push(CrdtOp::Insert { id, after, ch });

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

    fn apply_delete_delta(&mut self, target: OpId, actor: SiteId, delta: i64) {
        let actors = self.delete_ledger.entry(target).or_default();
        if let Some((_, count)) = actors.iter_mut().find(|(a, _)| *a == actor) {
            *count += delta;
        } else {
            actors.push((actor, delta));
        }

        let now_deleted = actors.iter().any(|(_, count)| *count > 0);
        if let Some(node) = self.nodes.iter_mut().find(|n| n.id == target)
            && node.deleted != now_deleted
        {
            node.deleted = now_deleted;
            if now_deleted {
                self.visible_len = self.visible_len.saturating_sub(1);
            } else {
                self.visible_len += 1;
            }
        }
    }

    fn is_target_deleted(&self, target: OpId) -> bool {
        self.delete_ledger
            .get(&target)
            .is_some_and(|actors| actors.iter().any(|(_, count)| *count > 0))
    }

    fn predecessor_id_for_visible_pos(&self, visible_pos: usize) -> Option<OpId> {
        if visible_pos == 0 {
            return None;
        }
        let target_visible_idx = visible_pos - 1;
        let mut seen = 0usize;
        for node in &self.nodes {
            if !node.deleted {
                if seen == target_visible_idx {
                    return Some(node.id);
                }
                seen += 1;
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
        // Site 2 has higher OpId than Site 1 at equal Lamport clock -> "world" precedes "hello".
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

        // Apply in completely reversed order (Deletes/Undeletes and children arrive BEFORE roots!).
        let mut b = RgaDocument::new(2);
        for op in all_ops.iter().rev() {
            b.apply_remote(op.clone());
        }

        assert_eq!(b.pending_insert_count(), 0);
        assert_eq!(b.text(), "abef");
        assert_eq!(a.text(), b.text());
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

        // Host presses Cmd+Z -> must ONLY remove "// header\n", keeping guest's println! intact.
        let host_undo = host.local_undo();
        guest.apply_remote_batch(&host_undo);
        assert_eq!(host.text(), "fn main() {println!(\"hi\");}\n");
        assert_eq!(guest.text(), host.text());

        // Guest presses Cmd+Z -> removes guest's println!, keeping host's "fn main() {}\n".
        let guest_undo = guest.local_undo();
        host.apply_remote_batch(&guest_undo);
        assert_eq!(host.text(), "fn main() {}\n");
        assert_eq!(guest.text(), host.text());

        // Host presses Cmd+Shift+Z -> restores "// header\n".
        let host_redo = host.local_redo();
        guest.apply_remote_batch(&host_redo);
        assert_eq!(host.text(), "// header\nfn main() {}\n");
        assert_eq!(guest.text(), host.text());
    }

    #[test]
    fn fuzz_1000_plus_concurrent_multi_client_ops_with_shuffled_delivery_converge() {
        const CLIENT_COUNT: usize = 4;
        const ROUNDS: usize = 30;
        const ACTIONS_PER_CLIENT_PER_ROUND: usize = 10; // 30 * 4 * 10 = 1,200+ logical actions (>1,500 CRDT ops)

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

            // Deliver each round's ops to every other client in a DIFFERENT shuffled order.
            for (target_idx, doc) in clients.iter_mut().enumerate() {
                let mut inbox: Vec<CrdtOp> = Vec::new();
                for (origin_idx, ops) in &round_ops {
                    if *origin_idx != target_idx {
                        inbox.extend(ops.iter().cloned());
                    }
                }
                // Shuffle with distinct per-client/per-round entropy.
                let mut delivery_rng =
                    XorShift64::new(((round as u64 + 1) << 16) ^ (target_idx as u64 + 1) ^ 0x5A5A);
                delivery_rng.shuffle(&mut inbox);
                doc.apply_remote_batch(&inbox);
            }

            let reference = clients[0].text();
            for (idx, doc) in clients.iter().enumerate() {
                assert_eq!(
                    doc.pending_insert_count(),
                    0,
                    "client {idx} still has pending inserts at round {round}"
                );
                assert_eq!(
                    doc.text(),
                    reference,
                    "client {idx} diverged from client 0 at round {round}"
                );
            }
        }

        assert!(
            total_ops_generated >= 1_000,
            "expected >= 1,000 CRDT ops, got {total_ops_generated}"
        );
    }

    #[test]
    fn handles_unicode_duplicate_inserts_and_out_of_bounds_clamping() {
        let mut doc = RgaDocument::new(7);
        let ops = doc.local_insert_str(999, "Grüß 🚀");
        // Re-applying the same Insert ops must be idempotent.
        doc.apply_remote_batch(&ops);
        assert_eq!(doc.text(), "Grüß 🚀");
        assert_eq!(doc.len(), 6);

        // Out-of-bounds delete clamps safely without panicking.
        let del = doc.local_delete_range(4, 100);
        assert_eq!(del.len(), 2);
        assert_eq!(doc.text(), "Grüß");
        assert!(doc.local_delete_range(100, 5).is_empty());
    }
}
