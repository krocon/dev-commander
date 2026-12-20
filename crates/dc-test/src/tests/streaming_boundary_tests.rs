use super::write_file;
use crate::*;
use std::fs;
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

#[test]
fn handles_boundary_inputs_crlf_unicode_and_legacy_cargo_panics() {
    // 1. CRLF + Unicode in TS discovery preserves exact 1-based line numbers
    let crlf_ts = "describe('Suite \u{2713}', () => {\r\n  it('handles UTF-8 \u{2603}', () => {});\r\n});\r\n";
    let nodes = parse_ts_js_tests(crlf_ts, "src\\win\\utf8.spec.ts", TestFramework::Vitest);
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].file_path.as_deref(), Some("src/win/utf8.spec.ts"));
    assert_eq!(nodes[0].line, Some(1));
    assert_eq!(nodes[0].children[0].line, Some(2));
    assert_eq!(nodes[0].children[0].label, "handles UTF-8 \u{2603}");

    // 2. Legacy multi-line Rust panic format extracts diff + file/line
    let legacy_cargo = concat!(
        "running 1 test\n",
        "test legacy_case ... FAILED\n",
        "failures:\n",
        "---- legacy_case stdout ----\n",
        "thread 'legacy_case' panicked at 'assertion failed: `(left == right)`\n",
        "  left: `10`,\n",
        " right: `20`', src/legacy.rs:12:5\n",
        "test result: FAILED. 0 passed; 1 failed; 0 ignored; finished in 0.01s\n"
    );
    let parsed = parse_cargo_test_output("run-legacy", legacy_cargo).expect("parse legacy");
    assert_eq!(parsed.summary.failed, 1);
    assert_eq!(
        parsed.results[0].file_path.as_deref(),
        Some("src/legacy.rs")
    );
    assert_eq!(parsed.results[0].line, Some(12));
    let diff = parsed.results[0]
        .failure
        .as_ref()
        .expect("detail")
        .diff
        .as_ref()
        .expect("diff");
    assert_eq!(diff.actual, "10");
    assert_eq!(diff.expected, "20");

    // 3. ES/TS import extractor handles multiline, barrel re-exports, dynamic, and ignores comments
    let imports = extract_ts_js_imports(
        r#"
            // import { fake } from './ignored';
            import {
              alpha,
              beta
            } from './core';
            export * from './barrel';
            import './polyfill';
            const cjs = require('./legacy');
            const lazy = import('./lazy');
            "#,
    );
    assert_eq!(
        imports,
        vec!["./core", "./barrel", "./polyfill", "./legacy", "./lazy"]
    );

    // 4. Typed DcError on invalid inputs & missing paths
    let missing = std::path::Path::new("/nonexistent/dev-commander-test-dir-99999");
    assert_eq!(
        detect_frameworks(missing).expect_err("missing dir").code,
        dc_core::DcErrorCode::NotFound
    );
    assert_eq!(
        parse_vitest_json("r", "not json")
            .expect_err("bad vitest")
            .code,
        dc_core::DcErrorCode::InvalidInput
    );
    assert_eq!(
        parse_lcov("garbage without SF").expect_err("bad lcov").code,
        dc_core::DcErrorCode::InvalidInput
    );
    assert!(parse_lcov("").expect("empty lcov ok").files.is_empty());
    assert_eq!(
        parse_istanbul_json("[]").expect_err("bad istanbul").code,
        dc_core::DcErrorCode::InvalidInput
    );
    assert_eq!(
        parse_llvm_cov_json("{}").expect_err("bad llvm-cov").code,
        dc_core::DcErrorCode::InvalidInput
    );
    let bad_req = TestRunRequest {
        run_id: "   ".to_string(),
        workspace_root: "/tmp".to_string(),
        framework: TestFramework::Cargo,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };
    assert_eq!(
        build_test_command(&bad_req).expect_err("empty run_id").code,
        dc_core::DcErrorCode::InvalidInput
    );
}

#[test]
fn parses_node_test_tap_and_spec_outputs() {
    let tap = r#"TAP version 13
# Subtest: math suite
    # Subtest: adds numbers
    ok 1 - adds numbers
      ---
      duration_ms: 2.4
      ...
    # Subtest: divides safely
    not ok 2 - divides safely
      ---
      duration_ms: 4.9
      error: 'Expected 2 to equal 3'
      actual: '2'
      expected: '3'
      operator: 'strictEqual'
      stack: |-
        at TestContext.<anonymous> (src/math.test.mjs:14:10)
      ...
    ok 3 - skipped case # SKIP not ready
    1..3
not ok 1 - math suite
1..1
"#;
    let parsed = parse_node_test_output("node-1", tap).expect("parse node TAP");
    assert_eq!(parsed.summary.total, 3);
    assert_eq!(parsed.summary.passed, 1);
    assert_eq!(parsed.summary.failed, 1);
    assert_eq!(parsed.summary.skipped, 1);
    let failed = parsed
        .results
        .iter()
        .find(|r| r.status == TestStatus::Failed)
        .expect("failed case");
    assert!(failed.full_name.contains("math suite"));
    assert!(failed.full_name.contains("divides safely"));
    assert_eq!(failed.duration_ms, 5);
    assert_eq!(failed.file_path.as_deref(), Some("src/math.test.mjs"));
    assert_eq!(failed.line, Some(14));
    let diff = failed
        .failure
        .as_ref()
        .and_then(|f| f.diff.as_ref())
        .expect("diff");
    assert_eq!(diff.expected, "3");
    assert_eq!(diff.actual, "2");
}

#[test]
fn parses_cargo_nextest_streaming_and_failure_traces() {
    let output = r#"    Starting 3 tests across 1 binary
       START             dc-core::dc-core tests::ok_case
        PASS [   0.014s] dc-core::dc-core tests::ok_case
        SKIP             dc-core::dc-core tests::ignored_case
        FAIL [   0.029s] dc-core::dc-core tests::broken_case

--- STDERR:              dc-core::dc-core tests::broken_case ---
thread 'tests::broken_case' panicked at crates/dc-core/src/lib.rs:42:9:
assertion `left == right` failed
  left: 10
 right: 20
   Cancelling due to test failure
     Summary [   0.043s] 2 tests run: 1 passed, 1 failed, 1 skipped
"#;
    let parsed = parse_nextest_output("nx-1", output).expect("parse nextest");
    assert_eq!(parsed.summary.total, 3);
    assert_eq!(parsed.summary.passed, 1);
    assert_eq!(parsed.summary.failed, 1);
    assert_eq!(parsed.summary.skipped, 1);
    let failed = parsed
        .results
        .iter()
        .find(|r| r.status == TestStatus::Failed)
        .expect("failed nextest");
    assert_eq!(failed.duration_ms, 29);
    assert_eq!(
        failed.file_path.as_deref(),
        Some("crates/dc-core/src/lib.rs")
    );
    assert_eq!(failed.line, Some(42));
    let diff = failed
        .failure
        .as_ref()
        .and_then(|f| f.diff.as_ref())
        .expect("rust diff");
    assert_eq!(diff.actual, "10");
    assert_eq!(diff.expected, "20");
}

#[test]
fn plans_affected_tests_using_tsconfig_path_aliases_and_incremental_updates() {
    let dir = TempDir::new().expect("temp workspace");
    write_file(
        dir.path(),
        "tsconfig.json",
        r#"{
              // JSONC comment
              "compilerOptions": {
                "baseUrl": ".",
                "paths": {
                  "@core/*": ["src/core/*"],
                }
              }
            }"#,
    );
    write_file(dir.path(), "vitest.config.ts", "export default {};");
    write_file(
        dir.path(),
        "src/core/calc.ts",
        "export const add = (a: number, b: number) => a + b;\n",
    );
    write_file(
        dir.path(),
        "src/features/checkout.spec.ts",
        "import { add } from '@core/calc';\ndescribe('checkout', () => { it('sums', () => expect(add(1, 2)).toBe(3)); });\n",
    );

    let discovered = discover_workspace_tests(dir.path()).expect("discover");
    let mut graph = IncrementalImportGraph::build(dir.path());
    let plan = plan_affected_tests_incremental(
        &["src/core/calc.ts".to_string()],
        dir.path(),
        &discovered.roots,
        &mut graph,
    )
    .expect("plan incremental");
    assert!(
        plan.affected_files
            .contains(&"src/features/checkout.spec.ts".to_string()),
        "expected tsconfig @core/* alias to map to checkout.spec.ts, got: {:?}",
        plan.affected_files
    );
}

#[cfg(unix)]
#[tokio::test]
async fn streams_watch_mode_without_hanging_and_emits_coverage_ready() {
    let dir = TempDir::new().expect("temp ws");
    // 1. Watch-mode streaming emits TestFinished live BEFORE process exits, and cancel kills cleanly.
    let watch_req = TestRunRequest {
        run_id: "watch-1".to_string(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: TestFramework::Node,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: true,
        extra_args: Vec::new(),
    };
    let watch_spec = TestCommandSpec {
        program: "/bin/sh".to_string(),
        args: vec![
            "-c".to_string(),
            "echo 'ok 1 - live watch case'; echo 'Waiting for file changes...'; sleep 30"
                .to_string(),
        ],
        cwd: dir.path().to_path_buf(),
        env: Vec::new(),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_trigger = Arc::clone(&cancel);
    let mut saw_live_finish = false;
    let summary = run_command_streaming(&watch_req, &watch_spec, cancel, |ev| {
        if let TestRunEvent::TestFinished { full_name, .. } = ev
            && full_name == "live watch case"
        {
            saw_live_finish = true;
            cancel_trigger.store(true, Ordering::Relaxed);
        }
    })
    .await
    .expect("watch run cancelled cleanly");
    assert!(
        saw_live_finish,
        "watch mode must stream TestFinished before EOF"
    );
    assert!(summary.cancelled);

    // 2. Coverage run writes LCOV report and emits CoverageReady.
    write_file(
        dir.path(),
        "coverage/lcov.info",
        "SF:src/math.ts\nDA:1,2\nDA:2,0\nLF:2\nLH:1\nend_of_record\n",
    );
    let cov_req = TestRunRequest {
        run_id: "cov-1".to_string(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: TestFramework::Node,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: true,
        watch: false,
        extra_args: Vec::new(),
    };
    let cov_spec = TestCommandSpec {
        program: "/bin/sh".to_string(),
        args: vec!["-c".to_string(), "echo 'ok 1 - cov case'".to_string()],
        cwd: dir.path().to_path_buf(),
        env: Vec::new(),
    };
    let mut saw_coverage = false;
    let cov_summary = run_command_streaming(
        &cov_req,
        &cov_spec,
        Arc::new(AtomicBool::new(false)),
        |ev| {
            if let TestRunEvent::CoverageReady { report, .. } = ev
                && !report.files.is_empty()
            {
                saw_coverage = true;
            }
        },
    )
    .await
    .expect("coverage run");
    assert_eq!(cov_summary.passed, 1);
    assert!(
        saw_coverage,
        "collect_coverage: true must emit CoverageReady"
    );
}

#[test]
fn parses_vitest_5_json_report_written_to_file() {
    let dir = TempDir::new().expect("temp dir");
    let report_dir = dir.path().join(".vitest/json");
    fs::create_dir_all(&report_dir).expect("create .vitest/json");
    let report_file = report_dir.join("output.json");
    fs::write(
        &report_file,
        r#"{
          "numTotalTests": 1,
          "numPassedTests": 1,
          "numFailedTests": 0,
          "numPendingTests": 0,
          "testResults": [
            {
              "name": "src/math.spec.ts",
              "status": "passed",
              "assertionResults": [
                { "title": "adds", "fullName": "math adds", "status": "passed", "duration": 2 }
              ]
            }
          ]
        }"#,
    )
    .expect("write report");

    let stdout = format!("JSON report written to {}\n", report_file.display());
    let parsed = crate::runner::parse_output_for_framework(
        TestFramework::Vitest,
        &crate::RawTestOutput {
            run_id: "run-vitest-5",
            cwd: dir.path(),
            stdout: &stdout,
            stderr: "",
            exit_ok: true,
            elapsed_ms: 15,
            artifact_dir: None,
        },
        std::time::SystemTime::now(),
    );
    assert_eq!(parsed.summary.passed, 1);
    assert_eq!(parsed.results.len(), 1);
    assert_eq!(parsed.results[0].full_name, "math adds");
}
