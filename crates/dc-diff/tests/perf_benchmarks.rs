use dc_diff::{DiffOptions, compute_diff};
use std::time::Instant;

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_50k_line_diff() {
    let mut left = String::with_capacity(50_000 * 32);
    let mut right = String::with_capacity(50_000 * 32);
    for i in 0..50_000 {
        left.push_str(&format!("line_{i:05}: original payload value\n"));
        if i % 250 == 0 {
            right.push_str(&format!("line_{i:05}: modified payload value\n"));
        } else {
            right.push_str(&format!("line_{i:05}: original payload value\n"));
        }
    }

    let started = Instant::now();
    let result = compute_diff(&left, &right, &DiffOptions::default());
    let elapsed = started.elapsed();

    assert_eq!(result.modified, 200);
    eprintln!("[bench] dc-diff 50k-line diff: {:?}", elapsed);
    assert!(
        elapsed.as_millis() < 100,
        "Expected 50k-line diff < 100ms, got {:?}",
        elapsed
    );
}
