use dc_editor_core::EditorSession;
use std::time::Instant;

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_large_file_5m_lines_viewport_frame() {
    // 5,000,000 lines (~120 MB in memory) proving O(Viewport) frame time < 5 ms
    let line = "const value = compute(42);\n";
    let mut big = String::with_capacity(line.len() * 5_000_000);
    for _ in 0..5_000_000 {
        big.push_str(line);
    }

    let session = EditorSession::from_text(&big);
    assert!(session.line_count() >= 5_000_000);

    // Warm up caches then measure middle-of-file viewport frame
    let _ = session.viewport_frame(2_500_000, 60, 0, 160);
    let started = Instant::now();
    let frame = session.viewport_frame(2_500_050, 60, 0, 160);
    let elapsed = started.elapsed();

    assert_eq!(frame.lines.len(), 60);
    eprintln!(
        "[bench] dc-editor-core 5M-line viewport_frame(60x160): {:?}",
        elapsed
    );
    assert!(
        elapsed.as_millis() < 5,
        "Expected viewport frame < 5ms on 5M lines, got {:?}",
        elapsed
    );
}

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_50mb_single_line_viewport_frame() {
    let single_line = "a".repeat(50 * 1024 * 1024);
    let session = EditorSession::from_text(&single_line);

    let started = Instant::now();
    let frame = session.viewport_frame(1, 40, 25_000_000, 160);
    let elapsed = started.elapsed();

    assert_eq!(frame.lines.len(), 1);
    assert!(frame.lines[0].text.len() <= 160);
    eprintln!(
        "[bench] dc-editor-core 50MB single-line viewport_frame: {:?}",
        elapsed
    );
    assert!(
        elapsed.as_millis() < 5,
        "Expected 50MB single-line viewport frame < 5ms, got {:?}",
        elapsed
    );
}
