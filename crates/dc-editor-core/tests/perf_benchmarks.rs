use dc_editor_core::{
    CompletionCandidate, CompletionCaseSensitivity, CompletionFrecencyScorer, EditorSession,
    LanguageId, SemanticTokenLegend, decode_semantic_tokens_data, merge_semantic_over_syntax,
};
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

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_semantic_merge_100k_lines() {
    let total_lines = 100_000_usize;
    let line = "const value = computeScore(param, item.count);\n";
    let mut big = String::with_capacity(line.len() * total_lines);
    for _ in 0..total_lines {
        big.push_str(line);
    }

    let mut session = EditorSession::from_text(&big);
    session.set_language(LanguageId::TypeScript);

    let legend = SemanticTokenLegend {
        token_types: vec![
            "variable".to_owned(),
            "function".to_owned(),
            "parameter".to_owned(),
            "property".to_owned(),
        ],
        token_modifiers: vec!["readonly".to_owned()],
    };

    // 4 semantic tokens per line * 100,000 lines = 400,000 semantic tokens (2,000,000 u32s).
    let mut raw_data = Vec::with_capacity(total_lines * 4 * 5);
    for line_idx in 0..total_lines {
        let delta_line = if line_idx == 0 { 0 } else { 1 };
        // `value` at col 6, len 5
        raw_data.extend_from_slice(&[delta_line, 6, 5, 0, 1]);
        // `computeScore` at col 14 (delta 8), len 12
        raw_data.extend_from_slice(&[0, 8, 12, 1, 0]);
        // `param` at col 27 (delta 13), len 5
        raw_data.extend_from_slice(&[0, 13, 5, 2, 1]);
        // `count` at col 39 (delta 12), len 5
        raw_data.extend_from_slice(&[0, 12, 5, 3, 0]);
    }
    let decoded = decode_semantic_tokens_data(&raw_data, &legend);
    assert_eq!(decoded.len(), total_lines * 4);

    // Measure merging a 60-line viewport in the middle of the 100k-line document.
    let first_line = 50_000_usize;
    let visible_rows = 60_usize;
    let frame = session.viewport_frame(first_line, visible_rows, 0, 160);

    let syntax_rows: Vec<Vec<dc_editor_core::HighlightSpan>> = frame
        .spans
        .iter()
        .map(|row| {
            row.iter()
                .map(|s| dc_editor_core::HighlightSpan {
                    start_col: s.start_col,
                    end_col: s.end_col,
                    token_kind: s.token_kind,
                })
                .collect()
        })
        .collect();

    let started = Instant::now();
    let mut total_merged = 0_usize;
    for (idx, line_spans) in syntax_rows.iter().enumerate() {
        let line_zero_based = (first_line - 1) + idx;
        let merged = merge_semantic_over_syntax(line_spans, &decoded, line_zero_based);
        total_merged += merged.len();
    }
    let elapsed = started.elapsed();

    assert!(total_merged >= visible_rows * 4);
    eprintln!(
        "[bench] dc-editor-core 100k-line semantic merge (60 viewport lines, {} total tokens): {:?}",
        decoded.len(),
        elapsed
    );
    assert!(
        elapsed.as_millis() < 5,
        "Expected semantic merge for 60-line viewport on 100k lines < 5ms, got {:?}",
        elapsed
    );
}

#[test]
#[ignore = "Performance benchmark: run with cargo test --release -- --ignored measure_"]
fn measure_completion_ranking_2000_candidates() {
    let mut scorer = CompletionFrecencyScorer::new();
    for i in 0..80 {
        scorer.record_selection("typeScript", &format!("fetchUserProfile{i}"));
    }

    let kinds = [
        "method",
        "function",
        "variable",
        "property",
        "class",
        "interface",
    ];
    let mut candidates = Vec::with_capacity(2_000);
    for i in 0..2_000 {
        let label = match i % 5 {
            0 => format!("fetchUserProfile{i}"),
            1 => format!("formatUserAddress{i}"),
            2 => format!("filterPendingOrders{i}"),
            3 => format!("computeInvoiceTotal{i}"),
            _ => format!("renderWorkspacePanel{i}"),
        };
        candidates.push(CompletionCandidate {
            label,
            filter_text: None,
            sort_text: Some(format!("{:04}", i % 500)),
            kind: Some(kinds[i % kinds.len()].to_owned()),
            scope_distance: Some((i % 7) as u32),
            matches_expected_type: i % 11 == 0,
            preselect: i == 0,
            deprecated: i % 53 == 0,
        });
    }

    // Warm up then time 2,000-candidate ranking with frecency + character match indices.
    let _ = scorer.rank_candidates_with_options(
        "typeScript",
        "fUP",
        &candidates,
        CompletionCaseSensitivity::FirstLetter,
        true,
    );

    let started = Instant::now();
    let ranked = scorer.rank_candidates_with_options(
        "typeScript",
        "fUP",
        &candidates,
        CompletionCaseSensitivity::FirstLetter,
        true,
    );
    let elapsed = started.elapsed();

    assert!(!ranked.is_empty());
    assert!(!ranked[0].match_indices.is_empty());
    eprintln!(
        "[bench] dc-editor-core completion ranking (2,000 candidates, {} matched): {:?}",
        ranked.len(),
        elapsed
    );
    assert!(
        elapsed.as_millis() < 10,
        "Expected 2,000-candidate completion ranking < 10ms, got {:?}",
        elapsed
    );
}
