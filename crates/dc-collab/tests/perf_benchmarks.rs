use dc_collab::{CrdtOp, RgaDocument, SiteId};
use std::time::Instant;

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_collab_1k_ops() {
    let mut clients: Vec<RgaDocument> = (1..=4 as SiteId).map(RgaDocument::new).collect();
    let started = Instant::now();

    let mut total_ops = 0usize;
    let mut seed: u64 = 0x5EED_C011_AB01_1000;

    // 25 rounds * 4 clients * 10 ops = 1,000 concurrent CRDT operations broadcast to all peers.
    for _round in 0..25 {
        let mut round_batches: Vec<(usize, Vec<CrdtOp>)> = Vec::with_capacity(4);
        for (client_idx, doc) in clients.iter_mut().enumerate() {
            let mut batch = Vec::with_capacity(10);
            for step in 0..10 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let ops = if step % 5 == 4 && !doc.is_empty() {
                    let pos = (seed as usize) % doc.len();
                    doc.local_delete_range(pos, 1)
                } else {
                    let pos = (seed as usize) % (doc.len() + 1);
                    let ch = (b'a' + (seed % 26) as u8) as char;
                    let mut buf = [0u8; 4];
                    doc.local_insert_str(pos, ch.encode_utf8(&mut buf))
                };
                total_ops += ops.len();
                batch.extend(ops);
            }
            round_batches.push((client_idx, batch));
        }

        for (target_idx, doc) in clients.iter_mut().enumerate() {
            for (origin_idx, ops) in &round_batches {
                if *origin_idx != target_idx {
                    doc.apply_remote_batch(ops);
                }
            }
        }
    }

    let elapsed = started.elapsed();
    let final_text = clients[0].text();
    for (idx, doc) in clients.iter().enumerate() {
        assert_eq!(doc.text(), final_text, "client {idx} diverged");
    }

    assert!(total_ops >= 1_000, "expected >= 1000 ops, got {total_ops}");
    eprintln!(
        "[bench] dc-collab 1k concurrent CRDT ops ({total_ops} ops, 4 clients, final_len={}): {:?}",
        final_text.len(),
        elapsed
    );
    assert!(
        elapsed.as_millis() < 50,
        "Expected 1,000 concurrent CRDT ops < 50ms, got {:?}",
        elapsed
    );
}
