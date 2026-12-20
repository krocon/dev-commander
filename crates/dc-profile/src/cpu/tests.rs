use super::*;

/// Returns a deterministic realistic [`CpuProfileReport`] for unit tests only.
#[must_use]
pub fn mock_cpu_profile_report() -> CpuProfileReport {
    let folded = "\
renderViewport (packages/super-editor/src/viewport.ts:42);tokenizeVisibleLines (crates/dc-editor-core/src/syntax.rs:118);treeSitterQuery (crates/dc-editor-core/src/syntax.rs:204) 48
renderViewport (packages/super-editor/src/viewport.ts:42);tokenizeVisibleLines (crates/dc-editor-core/src/syntax.rs:118);mergeSemanticTokens (crates/dc-editor-core/src/semantic.rs:76) 24
renderViewport (packages/super-editor/src/viewport.ts:42);computeRopeFrame (crates/dc-editor-core/src/frame.rs:64) 18
renderViewport (packages/super-editor/src/viewport.ts:42);@angular/core/detectChanges (node_modules/@angular/core/fesm2022/core.mjs:812) 14
workspaceIndexTick (crates/dc-index/src/indexer.rs:95);parseSymbols (crates/dc-index/src/symbols.rs:51) 31
workspaceIndexTick (crates/dc-index/src/indexer.rs:95);writeSqliteBatch (crates/dc-index/src/store.rs:142) 19
(garbage collector) 6
";
    match parse_collapsed_stacks_with_sample_us(folded, DEFAULT_FOLDED_SAMPLE_US) {
        Ok(mut report) => {
            report.source_kind = CpuProfileSourceKind::Mock;
            report.title = "Dev Commander Sample CPU Profile".to_owned();
            report
        }
        Err(_) => CpuProfileReport {
            source_kind: CpuProfileSourceKind::Mock,
            title: "Dev Commander Sample CPU Profile".to_owned(),
            total_us: 0,
            total_samples: 0,
            max_depth: 0,
            frame_count: 1,
            root: FlameFrameNode {
                id: 1,
                name: "(root)".to_owned(),
                file_path: None,
                line: None,
                category: FrameCategory::Idle,
                self_us: 0,
                total_us: 0,
                sample_count: 0,
                depth: 0,
                start_ratio: 0.0,
                width_ratio: 0.0,
                children: Vec::new(),
            },
            call_tree: Vec::new(),
            hotspots: Vec::new(),
            inline_heat: Vec::new(),
        },
    }
}

const SAMPLE_V8_CPUPROFILE: &str = r#"{
    "nodes": [
        {
            "id": 1,
            "callFrame": { "functionName": "(root)", "scriptId": "0", "url": "", "lineNumber": -1, "columnNumber": -1 },
            "hitCount": 0,
            "children": [2, 5]
        },
        {
            "id": 2,
            "callFrame": { "functionName": "renderApp", "scriptId": "10", "url": "src/app.ts", "lineNumber": 9, "columnNumber": 0 },
            "hitCount": 1,
            "children": [3, 4]
        },
        {
            "id": 3,
            "callFrame": { "functionName": "tokenizeLine", "scriptId": "11", "url": "src/lexer.ts", "lineNumber": 41, "columnNumber": 4 },
            "hitCount": 3,
            "children": []
        },
        {
            "id": 4,
            "callFrame": { "functionName": "detectChanges", "scriptId": "12", "url": "node_modules/@angular/core/core.mjs", "lineNumber": 120, "columnNumber": 2 },
            "hitCount": 1,
            "children": []
        },
        {
            "id": 5,
            "callFrame": { "functionName": "(garbage collector)", "scriptId": "0", "url": "", "lineNumber": -1, "columnNumber": -1 },
            "hitCount": 1,
            "children": []
        }
    ],
    "startTime": 1000000,
    "endTime": 1010000,
    "samples": [2, 3, 3, 3, 4, 5],
    "timeDeltas": [1000, 2000, 2500, 1500, 2000, 1000]
}"#;

#[test]
fn parses_v8_cpuprofile_with_normalized_flamegraph_call_tree_hotspots_and_heat() {
    let report = parse_v8_cpuprofile(SAMPLE_V8_CPUPROFILE).expect("parse v8 cpuprofile");
    assert_eq!(report.source_kind, CpuProfileSourceKind::V8CpuProfile);
    assert_eq!(report.total_us, 10_000);
    assert_eq!(report.total_samples, 6);
    assert_eq!(report.root.width_ratio, 1.0);
    assert_eq!(report.root.children.len(), 2);

    // Top hotspot by self_us must be tokenizeLine (6000 us = 60%)
    assert_eq!(report.hotspots[0].name, "tokenizeLine");
    assert_eq!(report.hotspots[0].self_us, 6_000);
    assert_eq!(report.hotspots[0].total_us, 6_000);
    assert_eq!(report.hotspots[0].line, Some(42)); // 0-based 41 -> 1-based 42
    assert!((report.hotspots[0].self_pct - 60.0).abs() < 1e-6);

    // Call tree has root + 4 frames
    assert_eq!(report.call_tree.len(), 5);
    assert_eq!(report.call_tree[0].name, "(root)");
    assert_eq!(report.call_tree[1].name, "renderApp");
    assert_eq!(report.call_tree[1].total_us, 9_000);

    // Inline heat annotations contain source file locations only (excludes GC/root)
    assert!(
        report
            .inline_heat
            .iter()
            .any(|h| { h.file_path == "src/lexer.ts" && h.line == 42 && h.self_us == 6_000 })
    );
    assert!(
        report
            .hotspots
            .iter()
            .any(|h| h.name == "detectChanges" && h.category == FrameCategory::Framework)
    );
    assert!(
        report
            .hotspots
            .iter()
            .any(|h| h.name == "(garbage collector)" && h.category == FrameCategory::Gc)
    );
}

#[test]
fn parses_collapsed_stacks_and_handles_recursion_without_double_counting() {
    let folded = "\
# samply collapsed stacks
main;parse;lex 42
main;parse;parse;lex 18
main;emit 40
";
    let report = parse_collapsed_stacks(folded).expect("parse folded stacks");
    assert_eq!(report.total_samples, 100);
    assert_eq!(report.total_us, 100_000);

    // lex appears at two call paths -> self_us = (42 + 18) * 1000 = 60_000
    let lex = report
        .hotspots
        .iter()
        .find(|h| h.name == "lex")
        .expect("lex hotspot");
    assert_eq!(lex.self_us, 60_000);
    assert_eq!(lex.total_us, 60_000);

    // Recursive `parse` must NOT double-count total_us (must equal 60_000, not 78_000)
    let parse = report
        .hotspots
        .iter()
        .find(|h| h.name == "parse")
        .expect("parse hotspot");
    assert_eq!(parse.total_us, 60_000);
}

#[test]
fn compares_cpu_profiles_identifying_regressions_and_improvements() {
    let before = parse_collapsed_stacks("main;lex 100\nmain;parse 200\n").expect("before");
    let after = parse_collapsed_stacks("main;lex 150\nmain;parse 120\n").expect("after");

    // Normalized mode (default): lex grew from 33.33% -> 55.56% (+22.22pp), parse dropped from 66.67% -> 44.44% (-22.22pp).
    let norm_diffs = compare_cpu_profiles(&before, &after);
    let norm_lex = norm_diffs
        .iter()
        .find(|d| d.name == "lex")
        .expect("lex diff");
    assert!(norm_lex.delta_pct > 20.0);
    assert!(norm_lex.delta_us > 0);
    let norm_parse = norm_diffs
        .iter()
        .find(|d| d.name == "parse")
        .expect("parse diff");
    assert!(norm_parse.delta_pct < -20.0);
    assert!(norm_parse.delta_us < 0);

    // Comparing a 20s capture vs 10s capture with identical CPU share distribution MUST report 0% regression!
    let double_len = parse_collapsed_stacks("main;lex 200\nmain;parse 400\n").expect("double_len");
    let zero_diffs = compare_cpu_profiles(&before, &double_len);
    for row in &zero_diffs {
        assert!(
            row.delta_pct.abs() < 1e-6 && row.delta_us == 0,
            "Expected zero normalized regression for 2x duration capture, got {row:?}"
        );
    }

    // Absolute mode still reports raw microsecond differences.
    let abs_diffs = compare_cpu_profiles_with_mode(&before, &after, false);
    let abs_lex = abs_diffs.iter().find(|d| d.name == "lex").expect("abs lex");
    assert_eq!(abs_lex.before_us, 100_000);
    assert_eq!(abs_lex.after_us, 150_000);
    assert_eq!(abs_lex.delta_us, 50_000);
    assert!((abs_lex.delta_pct - 50.0).abs() < 1e-6);

    let abs_parse = abs_diffs
        .iter()
        .find(|d| d.name == "parse")
        .expect("abs parse");
    assert_eq!(abs_parse.before_us, 200_000);
    assert_eq!(abs_parse.after_us, 120_000);
    assert_eq!(abs_parse.delta_us, -80_000);
    assert!((abs_parse.delta_pct - (-40.0)).abs() < 1e-6);
}

#[test]
fn mock_cpu_profile_report_is_deterministic_and_non_empty() {
    let report = mock_cpu_profile_report();
    assert_eq!(report.source_kind, CpuProfileSourceKind::Mock);
    assert!(report.total_us > 0);
    assert!(!report.hotspots.is_empty());
    assert!(!report.inline_heat.is_empty());
    assert_eq!(report, mock_cpu_profile_report());
}

#[test]
fn guards_against_cyclic_v8_nodes_and_hit_count_fallback() {
    let cyclic = r#"{
        "nodes": [
            { "id": 1, "callFrame": { "functionName": "(root)" }, "hitCount": 0, "children": [2] },
            { "id": 2, "callFrame": { "functionName": "a", "url": "src/a.ts", "lineNumber": 0 }, "hitCount": 3, "children": [3] },
            { "id": 3, "callFrame": { "functionName": "b", "url": "src/b.ts", "lineNumber": 5 }, "hitCount": 2, "children": [2] }
        ]
    }"#;
    let report = parse_v8_cpuprofile(cyclic).expect("parse cyclic v8 profile without panic");
    assert_eq!(report.total_samples, 5);
    assert_eq!(report.total_us, 5_000);
    assert_eq!(report.hotspots[0].name, "a");
    assert_eq!(report.hotspots[0].self_us, 3_000);
}

#[test]
fn rejects_invalid_v8_and_collapsed_stack_inputs() {
    assert!(parse_v8_cpuprofile("{invalid").is_err());
    assert!(parse_v8_cpuprofile(r#"{"nodes":[]}"#).is_err());
    assert!(parse_collapsed_stacks("# only comment\n\n").is_err());
    assert!(parse_collapsed_stacks("main;lex not_a_number").is_err());
}
