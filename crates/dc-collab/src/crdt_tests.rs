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

    let del = alice.local_delete_range(2, 2);
    bob.apply_remote_batch(&del);
    bob.apply_remote_batch(&del);
    bob.apply_remote_batch(&del);
    alice.apply_remote_batch(&del);
    assert_eq!(alice.text(), "abef");
    assert_eq!(bob.text(), "abef");

    let undo = alice.local_undo();
    bob.apply_remote_batch(&undo);
    bob.apply_remote_batch(&undo);
    alice.apply_remote_batch(&undo);

    assert_eq!(alice.text(), "abcdef");
    assert_eq!(bob.text(), "abcdef");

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

        for (target_idx, doc) in clients.iter_mut().enumerate() {
            let mut inbox: Vec<CrdtOp> = Vec::new();
            for (origin_idx, ops) in &round_ops {
                if *origin_idx != target_idx {
                    inbox.extend(ops.iter().cloned());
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
    let line = "const item = 42;\n";
    for _ in 0..1_200 {
        doc.local_insert_str(doc.len(), line);
    }
    assert_eq!(doc.len(), 1_200 * line.len());
    assert!(doc.chunks.len() > 50, "expected chunked block storage");
    assert!(doc.history_ops().len() <= 25_000);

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
