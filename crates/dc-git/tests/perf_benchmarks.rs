use dc_git::{CommitEntry, build_commit_graph_rows};
use std::time::Instant;

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_50k_commit_graph_lanes() {
    let mut commits = Vec::with_capacity(50_000);
    for i in 0..50_000_usize {
        let hash = format!("c{i:06x}");
        let mut parents = Vec::new();
        if i + 1 < 50_000 {
            parents.push(format!("c{:06x}", i + 1));
        }
        if i % 50 == 0 && i + 7 < 50_000 {
            parents.push(format!("c{:06x}", i + 7));
        }
        commits.push(CommitEntry {
            short_hash: hash[..7].to_string(),
            hash,
            author: "Dev Commander Bench".to_string(),
            timestamp: "2026-12-04 20:00".to_string(),
            subject: format!("commit #{i}"),
            parents,
            refs: if i == 0 {
                vec!["HEAD -> main".to_string()]
            } else {
                Vec::new()
            },
            lane: 0,
        });
    }

    let started = Instant::now();
    let rows = build_commit_graph_rows(&mut commits);
    let elapsed = started.elapsed();

    assert_eq!(rows.len(), 50_000);
    eprintln!(
        "[bench] dc-git 50k-commit Metro graph layout: {:?}",
        elapsed
    );
    assert!(
        elapsed.as_millis() < 300,
        "Expected 50k-commit graph layout < 300ms, got {:?}",
        elapsed
    );
}
