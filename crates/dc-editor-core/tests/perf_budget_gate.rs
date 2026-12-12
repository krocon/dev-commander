//! Active CI Performance Budget Gate for `dc-editor-core` (Prompt 021).
//!
//! Unlike `perf_benchmarks.rs` (which is `#[ignore]`d for `--release` microbenchmarking),
//! every test in this file runs on every `cargo test` / `pnpm check` / CI run with
//! deterministic, CI-safe budgets to catch performance regressions immediately.

use dc_editor_core::{
    Document, EditorPosition, EditorSession, EditorSessionStore, EncodingKind, LanguageId,
    LargeFileTier, LineEnding, MoveDirection, MoveGranularity, SearchOptions,
    evaluate_large_file_profile, parse_rope_snapshot_cancellable, save_rope_atomic, search_rope,
};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// How often a wall-clock gate is sampled before it counts as a regression.
const TIMING_ATTEMPTS: usize = 3;

/// Runs a wall-clock gate up to `TIMING_ATTEMPTS` times and fails only if every attempt fails.
///
/// A single sample on a shared CI runner can be inflated by a noisy neighbour or by the other
/// gates of this file running in parallel (two of them hold a 50 MB buffer). A real regression
/// is slow on every attempt, so it still fails; the panic of the last attempt is re-raised.
fn with_timing_retries(gate: impl Fn()) {
    for attempt in 1..=TIMING_ATTEMPTS {
        match catch_unwind(AssertUnwindSafe(&gate)) {
            Ok(()) => return,
            Err(panic) if attempt == TIMING_ATTEMPTS => resume_unwind(panic),
            Err(_) => eprintln!(
                "perf budget gate missed on attempt {attempt}/{TIMING_ATTEMPTS}, sampling again"
            ),
        }
    }
}

#[test]
fn timing_retries_pass_when_a_later_attempt_meets_the_budget() {
    let attempts = AtomicUsize::new(0);
    with_timing_retries(|| {
        let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(attempt >= 2, "first sample is over budget");
    });
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[test]
#[should_panic(expected = "over budget on every attempt")]
fn timing_retries_still_fail_when_every_attempt_misses_the_budget() {
    with_timing_retries(|| panic!("over budget on every attempt"));
}

#[test]
fn budget_gate_50mb_single_line_horizontal_slice_payload_and_latency() {
    with_timing_retries(check_50mb_single_line_horizontal_slice_payload_and_latency);
}

fn check_50mb_single_line_horizontal_slice_payload_and_latency() {
    let single_line = "const token_0123456789abcdef = 42; ".repeat(1_500_000); // ~52.5 MB
    assert!(single_line.len() > 50 * 1024 * 1024);

    let open_started = Instant::now();
    let mut session = EditorSession::from_text(&single_line);
    let open_elapsed = open_started.elapsed();

    let profile = session.large_file_profile();
    assert_eq!(profile.tier, LargeFileTier::Large);
    assert!(profile.disable_word_wrap);
    assert!(profile.disable_full_text_sync);

    // Viewport frame at col 25,000,000 must slice strictly to visible_cols (< 8 KiB JSON!)
    let frame_started = Instant::now();
    let frame = session.viewport_frame(1, 40, 25_000_000, 160);
    let frame_elapsed = frame_started.elapsed();

    assert_eq!(frame.lines.len(), 1);
    assert!(frame.lines[0].text.len() <= 160);
    assert!(frame.lines[0].raw_length > 50_000_000);
    let serialized = serde_json::to_vec(&frame).expect("serialize frame");
    assert!(
        serialized.len() < 8 * 1024,
        "50 MB single-line ViewportFrame IPC payload must be < 8 KiB, got {} bytes",
        serialized.len()
    );

    // Caret movement on a 50 MB single line must stay O(log N), never allocating the 50 MB line!
    let move_started = Instant::now();
    session.set_caret(EditorPosition::new(1, 25_000_010));
    session.move_carets(MoveDirection::Right, MoveGranularity::Char, false);
    session.move_carets(MoveDirection::Left, MoveGranularity::Word, false);
    session.insert_text("X");
    let edit_frame = session.viewport_frame(1, 40, 25_000_000, 160);
    let move_edit_elapsed = move_started.elapsed();
    assert!(edit_frame.dirty);

    assert!(
        frame_elapsed < Duration::from_millis(50),
        "50 MB single-line viewport_frame exceeded CI budget: {frame_elapsed:?} (open: {open_elapsed:?})"
    );
    assert!(
        move_edit_elapsed < Duration::from_millis(100),
        "50 MB single-line caret move + edit exceeded CI budget: {move_edit_elapsed:?}"
    );
}

#[test]
fn budget_gate_20k_ts_elevated_tier_keeps_folding_and_brackets_without_blocking_edit() {
    with_timing_retries(
        check_20k_ts_elevated_tier_keeps_folding_and_brackets_without_blocking_edit,
    );
}

fn check_20k_ts_elevated_tier_keeps_folding_and_brackets_without_blocking_edit() {
    let mut source = String::with_capacity(1_850_000);
    for i in 1..=20_000 {
        source.push_str(&format!(
            "export function computeRecord{i}(input: number): number {{ return (input + {i}) * 2; }}\n"
        ));
    }

    let doc = Document::from_text(&source).with_path(std::path::PathBuf::from("medium.ts"));
    let open_started = Instant::now();
    let mut session = EditorSession::from_document(doc);
    let open_elapsed = open_started.elapsed();

    let profile = session.large_file_profile();
    assert_eq!(profile.tier, LargeFileTier::Elevated);
    assert!(
        profile.async_treesitter,
        "20k TS (~1.8 MB) must use async background Tree-sitter"
    );
    assert!(
        !profile.disable_folding,
        "20k TS must keep folding active (graded LargeFileProfile, not flat 10k cutoff)"
    );
    assert!(
        !profile.disable_brackets,
        "20k TS must keep viewport brackets active"
    );
    assert!(
        !profile.disable_minimap,
        "20k TS must keep sampled minimap active"
    );
    assert!(
        profile.disable_full_text_sync,
        "20k TS must disable full-text IPC sync"
    );

    // Interactive edit + frame must not block on synchronous Tree-sitter full reparse!
    session.set_caret(EditorPosition::new(1, 35));
    let edit_started = Instant::now();
    session.insert_text("/*fast*/");
    let frame = session.viewport_frame(1, 40, 0, 160);
    let edit_elapsed = edit_started.elapsed();

    assert!(frame.dirty);
    assert_eq!(frame.large_file_profile.tier, LargeFileTier::Elevated);
    assert!(
        !frame.viewport_brackets.is_empty(),
        "ViewportFrame must include viewportBrackets directly (0 follow-up IPCs)"
    );
    assert!(
        open_elapsed < Duration::from_millis(500),
        "20k TS open exceeded CI budget (must not block on sync Tree-sitter): {open_elapsed:?}"
    );
    assert!(
        edit_elapsed < Duration::from_millis(50),
        "20k TS edit+frame exceeded CI budget: {edit_elapsed:?}"
    );
}

#[test]
fn budget_gate_background_treesitter_parse_cancels_on_newer_edit() {
    let mut source = String::with_capacity(500_000);
    for i in 1..=8_000 {
        source.push_str(&format!("export const item{i}: number = ({i} * 3) + 1;\n"));
    }
    let doc = Document::from_text(&source).with_path(std::path::PathBuf::from("async_cancel.ts"));
    let mut session = EditorSession::from_document(doc);

    let job = session
        .prepare_background_parse()
        .expect("async-tier TS file must produce a background parse job");

    // Simulate a newer keystroke bumping the session's parse generation BEFORE/DURING background parse.
    session.set_caret(EditorPosition::new(1, 1));
    session.insert_text("// newer edit\n");

    let cancelled_result = parse_rope_snapshot_cancellable(&job);
    assert!(
        cancelled_result.is_none(),
        "stale background Tree-sitter parse must cancel and return None"
    );

    // Fresh job after the newer edit completes and installs cleanly.
    let fresh_job = session
        .prepare_background_parse()
        .expect("fresh background parse job");
    let (pack, tree) = parse_rope_snapshot_cancellable(&fresh_job)
        .expect("current-generation background parse must succeed");
    assert!(
        session.install_background_tree(fresh_job.expected_generation, pack, tree),
        "installing current-generation tree must succeed"
    );
    // Installing an older generation afterward must be rejected.
    assert!(
        !session.install_background_tree(
            job.expected_generation,
            None,
            Arc::new(
                dc_editor_core::parse_with_tree_sitter(
                    "const a = 1;",
                    LanguageId::TypeScript,
                    None
                )
                .expect("small tree")
            )
        ),
        "installing stale-generation tree must be rejected"
    );
}

#[test]
fn budget_gate_graded_large_file_profile_tiers() {
    let std_p = evaluate_large_file_profile(18_000, 200, 90);
    assert_eq!(std_p.tier, LargeFileTier::Standard);
    assert!(!std_p.active);
    assert!(!std_p.disable_folding);
    assert!(!std_p.disable_brackets);
    assert!(!std_p.disable_full_text_sync);

    let elev_p = evaluate_large_file_profile(2 * 1024 * 1024, 20_000, 100);
    assert_eq!(elev_p.tier, LargeFileTier::Elevated);
    assert!(elev_p.active);
    assert!(elev_p.async_treesitter);
    assert!(!elev_p.disable_folding);
    assert!(!elev_p.disable_brackets);
    assert!(!elev_p.disable_minimap);
    assert!(elev_p.disable_full_text_sync);

    let large_p = evaluate_large_file_profile(30 * 1024 * 1024, 600_000, 120);
    assert_eq!(large_p.tier, LargeFileTier::Large);
    assert!(large_p.disable_treesitter);
    assert!(large_p.disable_lsp_sync);
    assert!(large_p.disable_word_wrap);
    assert!(!large_p.disable_folding);
    assert!(!large_p.disable_brackets);

    let extreme_p = evaluate_large_file_profile(105 * 1024 * 1024, 920_000, 120);
    assert_eq!(extreme_p.tier, LargeFileTier::Extreme);
    assert!(extreme_p.disable_folding);
    assert!(extreme_p.disable_brackets);
    assert!(extreme_p.disable_minimap);
    assert!(extreme_p.disable_lsp_sync);
    assert!(extreme_p.banner_message.is_some());
}

#[test]
fn budget_gate_concurrent_search_in_buffer_a_never_blocks_edits_in_buffer_b() {
    with_timing_retries(check_concurrent_search_in_buffer_a_never_blocks_edits_in_buffer_b);
}

fn check_concurrent_search_in_buffer_a_never_blocks_edits_in_buffer_b() {
    let store = Arc::new(EditorSessionStore::new());

    let mut big_a = String::with_capacity(5_000_000);
    for i in 0..80_000 {
        big_a.push_str(&format!("line {i}: alpha beta gamma needle_{i}\n"));
    }
    store
        .insert("buf-a".to_string(), EditorSession::from_text(&big_a))
        .expect("insert A");
    store
        .insert(
            "buf-b".to_string(),
            EditorSession::from_text("export const x = 1;\n"),
        )
        .expect("insert B");

    // Thread 1 holds Buffer A's lock while running a barrier-gated search, AND also demonstrates
    // unlocked Rope-snapshot search on Buffer A.
    let barrier_enter = Arc::new(Barrier::new(2));
    let barrier_release = Arc::new(Barrier::new(2));

    let store_a = Arc::clone(&store);
    let b_enter = Arc::clone(&barrier_enter);
    let b_release = Arc::clone(&barrier_release);
    let handle_a = thread::spawn(move || {
        let h_a = store_a.get("buf-a").expect("buf-a");
        let _guard_a = h_a.lock().expect("lock A");
        let rope_a = _guard_a.document().rope().clone();
        // Signal that Thread 1 is actively holding Buffer A's mutex!
        b_enter.wait();
        let hits =
            search_rope(&rope_a, "needle_79999", SearchOptions::default(), None).expect("search A");
        assert_eq!(hits.len(), 1);
        // Wait until Thread 2 has finished editing Buffer B while Buffer A's mutex is STILL held!
        b_release.wait();
    });

    // Wait until Buffer A's mutex is definitely held by Thread 1.
    barrier_enter.wait();

    // Now edit Buffer B 20 times concurrently — must complete immediately without blocking!
    let started = Instant::now();
    for i in 0..20 {
        store
            .with_session("buf-b", |sess| {
                sess.insert_text(&format!("// edit {i}\n"));
                let _ = sess.viewport_frame(1, 20, 0, 120);
                Ok(())
            })
            .expect("edit B must succeed while A is locked");
    }
    let elapsed_b = started.elapsed();

    // Release Thread 1 only AFTER Buffer B finished all 20 edits!
    barrier_release.wait();
    handle_a.join().expect("thread A joined");

    assert!(
        elapsed_b < Duration::from_millis(200),
        "Editing Buffer B while Buffer A is locked/searching took too long: {elapsed_b:?}"
    );
    let final_b = store
        .with_session("buf-b", |s| Ok(s.text()))
        .expect("read B");
    assert!(final_b.contains("// edit 19"));
}

#[test]
fn budget_gate_streaming_rope_save_roundtrips_crlf_and_preserves_dirty_on_concurrent_edit() {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("streamed.log");

    let mut session = EditorSession::from_text("line 1\r\nline 2\r\nline 3\r\n");
    assert_eq!(session.line_ending(), LineEnding::Crlf);
    session.set_caret(EditorPosition::new(1, 1));
    session.insert_text("EDITED: ");
    let snap_rev = session.document().revision();
    let snap_rope = session.document().rope().clone();

    save_rope_atomic(&snap_rope, &path, EncodingKind::Utf8, LineEnding::Crlf)
        .expect("streaming atomic save");

    let saved_bytes = std::fs::read(&path).expect("read saved file");
    assert_eq!(
        String::from_utf8(saved_bytes).expect("utf8"),
        "EDITED: line 1\r\nline 2\r\nline 3\r\n"
    );

    // If a concurrent edit happened before save completed, buffer MUST stay dirty!
    session.insert_text("MORE ");
    session.on_snapshot_saved(path.clone(), snap_rev);
    assert!(
        session.is_dirty(),
        "buffer modified during unlocked save must remain dirty"
    );

    // Saving at current revision marks buffer clean.
    let rev2 = session.document().revision();
    save_rope_atomic(
        session.document().rope(),
        &path,
        EncodingKind::Utf8,
        LineEnding::Crlf,
    )
    .expect("second save");
    session.on_snapshot_saved(path, rev2);
    assert!(
        !session.is_dirty(),
        "buffer saved at latest revision must be clean"
    );
}

#[test]
fn budget_gate_50mb_single_line_enter_backspace_delete_and_autoclose_are_o1() {
    with_timing_retries(check_50mb_single_line_enter_backspace_delete_and_autoclose_are_o1);
}

fn check_50mb_single_line_enter_backspace_delete_and_autoclose_are_o1() {
    let payload = "a".repeat(50 * 1024 * 1024);
    let doc = Document::from_text(&payload).with_path(PathBuf::from("huge-single.ts"));
    let mut session = EditorSession::from_document(doc);
    session.set_caret(EditorPosition::new(1, 25_000_000));

    let t_auto = Instant::now();
    session.insert_with_auto_close('(');
    let dt_auto = t_auto.elapsed();
    assert!(
        dt_auto < Duration::from_millis(10),
        "insert_with_auto_close('(') on 50 MB single line must be O(1) (< 10 ms), took {dt_auto:?}"
    );

    let t_bs = Instant::now();
    session.delete_backward();
    let dt_bs = t_bs.elapsed();
    assert!(
        dt_bs < Duration::from_millis(10),
        "delete_backward() on 50 MB single line must be O(1) (< 10 ms), took {dt_bs:?}"
    );

    let t_del = Instant::now();
    session.delete_forward();
    let dt_del = t_del.elapsed();
    assert!(
        dt_del < Duration::from_millis(10),
        "delete_forward() on 50 MB single line must be O(1) (< 10 ms), took {dt_del:?}"
    );

    let t_nl = Instant::now();
    session.insert_newline();
    let dt_nl = t_nl.elapsed();
    assert!(
        dt_nl < Duration::from_millis(10),
        "insert_newline() on 50 MB single line must be O(1) (< 10 ms), took {dt_nl:?}"
    );
    assert_eq!(session.line_count(), 2);
}

#[test]
fn budget_gate_60k_line_file_folds_and_unfolds_at_line_40000() {
    // 60,000 lines (15,000 4-line functions) -> Elevated/Large viewport_folds_only tier (> 25k lines!)
    let mut src = String::with_capacity(60_000 * 44);
    for i in 0..15_000_usize {
        src.push_str(&format!("export function fn_{i}(x: number) {{\n"));
        src.push_str("  const doubled = x * 2;\n");
        src.push_str("  return doubled + 1;\n");
        src.push_str("}\n");
    }
    let doc = Document::from_text(&src).with_path(PathBuf::from("big-60k.ts"));
    let mut session = EditorSession::from_document(doc);
    assert!(session.line_count() >= 60_000);

    let profile = session.large_file_profile();
    assert!(
        !profile.disable_folding,
        "60k-line TS must keep folding active"
    );
    assert!(
        profile.viewport_folds_only,
        "60k-line TS should use windowed viewport folds"
    );

    // Scroll to line 40,001 (start of function fn_10000: lines 40,001..=40,004)
    let target_start = 40_001_usize;
    let ranges = session.fold_ranges_for_window(target_start, 40).to_vec();
    assert!(
        ranges
            .iter()
            .any(|r| r.start_line == target_start && r.end_line == target_start + 3),
        "Expected fold range covering lines {target_start}..={} in 60k-line file",
        target_start + 3
    );

    // Collapse the fold at line 40,001 -> lines 40,002..=40,004 must be hidden in viewport_frame!
    let collapsed = session.toggle_fold(target_start);
    assert!(
        collapsed,
        "toggle_fold({target_start}) must collapse region past 25k lines"
    );
    let frame_collapsed = session.viewport_frame(target_start, 10, 0, 120);
    assert!(frame_collapsed.folded_line_starts.contains(&target_start));
    assert_eq!(frame_collapsed.lines[0].line_number, target_start);
    assert_eq!(
        frame_collapsed.lines[1].line_number,
        target_start + 4,
        "interior lines 40002..=40004 must be collapsed away"
    );

    // Toggle again -> region expands cleanly back to normal!
    let expanded = session.toggle_fold(target_start);
    assert!(!expanded, "second toggle_fold must expand region");
    let frame_expanded = session.viewport_frame(target_start, 10, 0, 120);
    assert!(!frame_expanded.folded_line_starts.contains(&target_start));
    assert_eq!(frame_expanded.lines[1].line_number, target_start + 1);
}

#[test]
fn budget_gate_ultra_long_line_search_finds_match_across_512k_chunk_boundary() {
    // Construct a >2 MiB single line with a sentinel token straddling the exact 512 KiB boundary.
    let needle = "BOUNDARY_NEEDLE_TOKEN_021";
    let half = needle.len() / 2;
    let mut line = "x".repeat(512 * 1024 - half);
    line.push_str(needle);
    line.push_str(&"y".repeat(2 * 1024 * 1024));
    let rope = ropey::Rope::from_str(&line);

    let matches = search_rope(&rope, needle, SearchOptions::default(), None)
        .expect("chunked search must succeed");
    assert_eq!(
        matches.len(),
        1,
        "must find exact 1 match across 512 KiB chunk boundary (no miss, no duplicate)"
    );
    assert_eq!(matches[0].matched_text, needle);
    assert_eq!(matches[0].start_char, 512 * 1024 - half);
}
