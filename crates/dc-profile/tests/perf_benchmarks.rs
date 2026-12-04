use dc_profile::{
    DEFAULT_FOLDED_SAMPLE_US, aggregate_and_layout_folded_stacks, parse_collapsed_stacks,
};
use std::fmt::Write as _;
use std::time::Instant;

fn build_50k_frame_folded_fixture() -> String {
    // 5,000 stack traces * 10 frames per stack = 50,000 stack frames
    let mut folded = String::with_capacity(5_000 * 160);
    for i in 0..5_000usize {
        let subsystem = i % 8;
        let module = (i / 8) % 16;
        let handler = (i / 128) % 32;
        let leaf = i % 64;
        let _ = writeln!(
            folded,
            "main;runtime_loop;dispatch_s{subsystem};module_m{module};service_h{handler};pipeline_stage_a;pipeline_stage_b;transform_pass;compute_kernel;leaf_op_{leaf} {}",
            (i % 7) + 1
        );
    }
    folded
}

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_profile_50k_frames() {
    let folded = build_50k_frame_folded_fixture();

    // Warm up allocator / branch predictors once before timed measurement
    let _ = aggregate_and_layout_folded_stacks(&folded, DEFAULT_FOLDED_SAMPLE_US)
        .expect("warmup aggregate_and_layout");

    let started = Instant::now();
    let report = parse_collapsed_stacks(&folded).expect("parse 50k stack frames");
    let elapsed = started.elapsed();

    assert!(report.total_samples >= 5_000);
    assert!(report.root.width_ratio > 0.99);
    assert!(!report.hotspots.is_empty());
    assert!(!report.call_tree.is_empty());

    eprintln!(
        "[bench] dc-profile 50k stack frames aggregate+layout+report ({} flame nodes, {} hotspots): {:?}",
        report.frame_count,
        report.hotspots.len(),
        elapsed
    );
    assert!(
        elapsed.as_millis() < 16,
        "Expected 50,000 stack frames aggregate+layout < 16ms, got {:?}",
        elapsed
    );
}
