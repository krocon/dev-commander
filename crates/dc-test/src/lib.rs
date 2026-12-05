//! Unified test discovery, runner parser, Live Unit Testing, and code coverage engine (`crates/dc-test`).

pub mod coverage;
pub mod discovery;
pub mod live;
pub mod models;
pub mod parsers;
pub mod runner;

pub use coverage::{
    load_coverage_file, parse_coverage_auto, parse_istanbul_json, parse_lcov, parse_llvm_cov_json,
};
pub use discovery::{
    detect_frameworks, discover_workspace_tests, parse_rust_tests, parse_ts_js_tests,
};
pub use live::{
    DEFAULT_LIVE_DEBOUNCE_MS, IncrementalImportGraph, LiveTestWatcher, extract_ts_js_imports,
    plan_affected_tests, plan_affected_tests_incremental,
};
pub use models::{
    AffectedTestTarget, AssertionDiff, BranchCoverageHit, CoverageFormat, CoverageReport,
    CoverageSummaryRow, DetectedFramework, FileCoverage, FlakyTestEntry, ImpactReason,
    LineCoverageHit, LineCoverageStatus, LiveTestingPlan, OutputStream, StackFrame, TestCaseResult,
    TestDiscoveryResult, TestFailureDetail, TestFramework, TestHistoryEntry, TestNode,
    TestNodeKind, TestRunEvent, TestRunRequest, TestRunScope, TestRunSummary, TestStability,
    TestStatus, normalize_rel_path, round_percentage,
};
pub use parsers::{
    CargoStreamLine, ParsedTestRun, analyze_test_history, append_history_entry, detect_flaky_tests,
    detect_regressions, extract_js_assertion_diff, extract_rust_assertion_diff,
    parse_cargo_test_line, parse_cargo_test_output, parse_jest_json, parse_nextest_line,
    parse_nextest_output, parse_node_test_line, parse_node_test_output, parse_playwright_json,
    parse_rust_failure_block, parse_vitest_json, strip_ansi_codes,
};
pub use runner::{
    TestCommandSpec, build_test_command, discover_workspace_coverage, run_command_streaming,
    run_tests_streaming, simulate_test_run, simulate_test_run_with_overrides,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tempfile::TempDir;

    fn write_file(root: &std::path::Path, rel: &str, content: &str) {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(&full, content).expect("write fixture file");
    }

    #[test]
    fn serializes_dtos_in_camel_case_json() {
        let evt = TestRunEvent::TestFinished {
            run_id: "run-1".to_string(),
            test_id: "test:src/math.spec.ts:Math adds".to_string(),
            full_name: "Math adds".to_string(),
            file_path: Some("src/math.spec.ts".to_string()),
            line: Some(4),
            status: TestStatus::Failed,
            duration_ms: 12,
            failure: Some(TestFailureDetail {
                message: "mismatch".to_string(),
                diff: Some(AssertionDiff {
                    expected: "3".to_string(),
                    actual: "2".to_string(),
                    operator: Some("==".to_string()),
                }),
                stack_frames: vec![StackFrame {
                    function_name: Some("adds".to_string()),
                    file_path: "src/math.spec.ts".to_string(),
                    line: Some(5),
                    column: Some(12),
                    raw: "at adds (src/math.spec.ts:5:12)".to_string(),
                }],
                line: Some(5),
                raw_trace: None,
            }),
            stdout: None,
            stderr: None,
        };

        let json = serde_json::to_string(&evt).expect("serialize TestRunEvent");
        assert!(json.contains("\"kind\":\"testFinished\""));
        assert!(json.contains("\"runId\":\"run-1\""));
        assert!(json.contains("\"testId\":\"test:src/math.spec.ts:Math adds\""));
        assert!(json.contains("\"fullName\":\"Math adds\""));
        assert!(json.contains("\"filePath\":\"src/math.spec.ts\""));
        assert!(json.contains("\"durationMs\":12"));
        assert!(json.contains("\"stackFrames\""));
        assert!(json.contains("\"functionName\":\"adds\""));

        let roundtrip: TestRunEvent =
            serde_json::from_str(&json).expect("deserialize TestRunEvent");
        assert_eq!(roundtrip, evt);

        let plan = LiveTestingPlan {
            changed_files: vec!["src/a.ts".to_string()],
            affected_files: vec!["src/a.spec.ts".to_string()],
            affected_test_ids: vec!["test:src/a.spec.ts:works".to_string()],
            targets: vec![AffectedTestTarget {
                test_file: "src/a.spec.ts".to_string(),
                framework: TestFramework::Vitest,
                test_ids: vec!["test:src/a.spec.ts:works".to_string()],
                reason: ImpactReason::NamingConvention,
                triggered_by: vec!["src/a.ts".to_string()],
            }],
            frameworks: vec![TestFramework::Vitest],
            full_rerun_required: false,
            debounce_ms: DEFAULT_LIVE_DEBOUNCE_MS,
        };
        let plan_json = serde_json::to_string(&plan).expect("serialize LiveTestingPlan");
        assert!(plan_json.contains("\"changedFiles\""));
        assert!(plan_json.contains("\"affectedTestIds\""));
        assert!(plan_json.contains("\"fullRerunRequired\":false"));
        assert!(plan_json.contains("\"namingConvention\""));
    }

    #[test]
    fn detects_all_six_test_frameworks_in_workspace() {
        let dir = TempDir::new().expect("create temp workspace");
        write_file(dir.path(), "vitest.config.ts", "export default {};");
        write_file(dir.path(), "packages/legacy/jest.config.json", "{}");
        write_file(dir.path(), "e2e/playwright.config.ts", "export default {};");
        write_file(
            dir.path(),
            "packages/node-svc/package.json",
            r#"{"name":"node-svc","scripts":{"test":"node --test"}}"#,
        );
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        write_file(dir.path(), ".config/nextest.toml", "[profile.default]\n");
        // Should be ignored
        write_file(
            dir.path(),
            "node_modules/fake-pkg/jest.config.js",
            "module.exports = {};",
        );

        let detected = detect_frameworks(dir.path()).expect("detect frameworks");
        let kinds: Vec<TestFramework> = detected.iter().map(|d| d.framework).collect();
        assert!(kinds.contains(&TestFramework::Vitest));
        assert!(kinds.contains(&TestFramework::Jest));
        assert!(kinds.contains(&TestFramework::Playwright));
        assert!(kinds.contains(&TestFramework::Node));
        assert!(kinds.contains(&TestFramework::Cargo));
        assert!(kinds.contains(&TestFramework::Nextest));
        assert!(
            !detected
                .iter()
                .any(|d| d.config_path.contains("node_modules"))
        );
    }

    #[test]
    fn discovers_ts_js_tests_with_nesting_modifiers_and_exact_line_numbers() {
        let source = r#"import { describe, it, test, expect } from 'vitest';

// it('commented out should not appear', () => {});
/*
  describe('block comment suite', () => {
    test('block comment test', () => {});
  });
*/

describe('Calculator', () => {
  describe('addition', () => {
    it('adds positive numbers', () => {
      const re = /['"{}]/;
      expect(re.test('x')).toBe(false);
    });

    it.only('focuses negative numbers', () => {});
    it.skip('skips overflow edge case', () => {});
  });

  test.each([
    [1, 2, 3],
    [2, 3, 5],
  ])('adds %i + %i = %i', (a, b, expected) => {
    expect(a + b).toBe(expected);
  });

  test.each`
    a | b | expected
    ${1} | ${1} | ${2}
  `('template table $a + $b', () => {});
});

test.describe('Playwright Login', () => {
  test('renders sign-in form', async () => {});
  test.todo('handles MFA challenge');
});
"#;

        let nodes = parse_ts_js_tests(source, "src/calc.spec.ts", TestFramework::Vitest);
        assert_eq!(nodes.len(), 2);

        let calc = &nodes[0];
        assert_eq!(calc.kind, TestNodeKind::Suite);
        assert_eq!(calc.label, "Calculator");
        assert_eq!(calc.line, Some(10));
        assert_eq!(calc.children.len(), 3);

        let addition = &calc.children[0];
        assert_eq!(addition.kind, TestNodeKind::Suite);
        assert_eq!(addition.label, "addition");
        assert_eq!(addition.full_name, "Calculator addition");
        assert_eq!(addition.line, Some(11));
        assert_eq!(addition.children.len(), 3);

        assert_eq!(addition.children[0].label, "adds positive numbers");
        assert_eq!(addition.children[0].line, Some(12));
        assert_eq!(addition.children[0].status, TestStatus::Pending);

        assert_eq!(addition.children[1].label, "focuses negative numbers");
        assert_eq!(addition.children[1].line, Some(17));
        assert!(addition.children[1].tags.contains(&"only".to_string()));

        assert_eq!(addition.children[2].label, "skips overflow edge case");
        assert_eq!(addition.children[2].line, Some(18));
        assert_eq!(addition.children[2].status, TestStatus::Skipped);
        assert!(addition.children[2].tags.contains(&"skip".to_string()));

        let each_arr = &calc.children[1];
        assert_eq!(each_arr.kind, TestNodeKind::Test);
        assert_eq!(each_arr.label, "adds %i + %i = %i");
        assert_eq!(each_arr.line, Some(21));
        assert!(each_arr.tags.contains(&"each".to_string()));

        let each_tpl = &calc.children[2];
        assert_eq!(each_tpl.label, "template table $a + $b");
        assert_eq!(each_tpl.line, Some(28));
        assert!(each_tpl.tags.contains(&"each".to_string()));

        let pw_suite = &nodes[1];
        assert_eq!(pw_suite.kind, TestNodeKind::Suite);
        assert_eq!(pw_suite.label, "Playwright Login");
        assert_eq!(pw_suite.line, Some(34));
        assert_eq!(pw_suite.children.len(), 2);
        assert_eq!(pw_suite.children[0].line, Some(35));
        assert_eq!(pw_suite.children[1].status, TestStatus::Skipped);
        assert!(pw_suite.children[1].tags.contains(&"todo".to_string()));
    }

    #[test]
    fn discovers_rust_tests_with_attributes_mods_lifetimes_and_exact_line_numbers() {
        let source = r##"pub fn greet<'a>(name: &'a str) -> &'static str {
    let _fake = r#"#[test] fn inside_raw_string() {}"#;
    let _ch = '\'';
    if name.is_empty() { "world" } else { "ok" }
}

mod helpers {
    pub fn value() -> i32 { 42 }
}

#[cfg(test)]
mod tests {
    // #[test] fn commented_out() {}

    #[test]
    fn sync_unit_test() {
        assert_eq!(2 + 2, 4);
    }

    #[tokio::test]
    async fn async_tokio_test() {}

    #[rstest]
    #[case(1, 2)]
    fn parameterized_rstest() {}

    mod nested {
        #[test]
        #[ignore = "slow"]
        fn ignored_nested_test() {}
    }
}
"##;

        let nodes = parse_rust_tests(
            source,
            "crates/demo/src/math.rs",
            TestFramework::Cargo,
            Some("math"),
        );
        // Non-test `mod helpers` must be pruned; only `mod tests` remains.
        assert_eq!(nodes.len(), 1);

        let tests_mod = &nodes[0];
        assert_eq!(tests_mod.kind, TestNodeKind::Suite);
        assert_eq!(tests_mod.label, "tests");
        assert_eq!(tests_mod.full_name, "math::tests");
        assert_eq!(tests_mod.line, Some(12));
        assert_eq!(tests_mod.children.len(), 4);

        let sync_t = &tests_mod.children[0];
        assert_eq!(sync_t.label, "sync_unit_test");
        assert_eq!(sync_t.full_name, "math::tests::sync_unit_test");
        assert_eq!(sync_t.line, Some(16));
        assert_eq!(sync_t.status, TestStatus::Pending);

        let tokio_t = &tests_mod.children[1];
        assert_eq!(tokio_t.label, "async_tokio_test");
        assert_eq!(tokio_t.line, Some(21));
        assert!(tokio_t.tags.contains(&"tokio".to_string()));
        assert!(tokio_t.tags.contains(&"async".to_string()));

        let rstest_t = &tests_mod.children[2];
        assert_eq!(rstest_t.label, "parameterized_rstest");
        assert_eq!(rstest_t.line, Some(25));
        assert!(rstest_t.tags.contains(&"rstest".to_string()));
        assert!(rstest_t.tags.contains(&"case".to_string()));

        let nested_mod = &tests_mod.children[3];
        assert_eq!(nested_mod.kind, TestNodeKind::Suite);
        assert_eq!(nested_mod.full_name, "math::tests::nested");
        assert_eq!(nested_mod.line, Some(27));
        assert_eq!(nested_mod.children.len(), 1);
        assert_eq!(nested_mod.children[0].label, "ignored_nested_test");
        assert_eq!(
            nested_mod.children[0].full_name,
            "math::tests::nested::ignored_nested_test"
        );
        assert_eq!(nested_mod.children[0].line, Some(30));
        assert_eq!(nested_mod.children[0].status, TestStatus::Skipped);
    }

    #[test]
    fn discovers_monorepo_workspace_hierarchy_in_tempdir() {
        let dir = TempDir::new().expect("create temp monorepo");
        write_file(dir.path(), "vitest.config.ts", "export default {};");
        write_file(
            dir.path(),
            "packages/web/package.json",
            r#"{"name":"@demo/web","devDependencies":{"vitest":"^3.0.0"}}"#,
        );
        write_file(
            dir.path(),
            "packages/web/src/app.spec.ts",
            "describe('App', () => {\n  it('boots', () => {});\n  it('renders', () => {});\n});\n",
        );
        write_file(
            dir.path(),
            "crates/engine/Cargo.toml",
            "[package]\nname = \"demo-engine\"\nversion = \"0.1.0\"\n",
        );
        write_file(
            dir.path(),
            "crates/engine/src/lib.rs",
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn computes() {}\n}\n",
        );

        let discovery = discover_workspace_tests(dir.path()).expect("discover workspace");
        assert_eq!(discovery.total_files, 2);
        assert_eq!(discovery.total_suites, 2);
        assert_eq!(discovery.total_tests, 3);
        assert_eq!(discovery.roots.len(), 2);

        let pkg_names: Vec<&str> = discovery.roots.iter().map(|r| r.label.as_str()).collect();
        assert!(pkg_names.contains(&"@demo/web"));
        assert!(pkg_names.contains(&"demo-engine"));
    }

    #[test]
    fn parses_vitest_json_report_with_diffs_ansi_and_stack_frames() {
        let fixture = r#"
RUN  v3.1.0 /workspace

{
  "numTotalTestSuites": 2,
  "numPassedTestSuites": 1,
  "numFailedTestSuites": 1,
  "numTotalTests": 4,
  "numPassedTests": 1,
  "numFailedTests": 2,
  "numPendingTests": 1,
  "success": false,
  "testResults": [
    {
      "name": "/workspace/src/math.spec.ts",
      "status": "failed",
      "startTime": 1700000000000,
      "endTime": 1700000000045,
      "assertionResults": [
        {
          "ancestorTitles": ["Math"],
          "fullName": "Math adds numbers",
          "status": "passed",
          "title": "adds numbers",
          "duration": 4,
          "failureMessages": [],
          "location": { "line": 4, "column": 3 }
        },
        {
          "ancestorTitles": ["Math"],
          "fullName": "Math divides numbers",
          "status": "failed",
          "title": "divides numbers",
          "duration": 11,
          "failureMessages": [
            "\u001b[31mAssertionError: expected 2 to deeply equal 3\u001b[39m\n\u001b[32mExpected: 3\u001b[39m\n\u001b[31mReceived: 2\u001b[39m\n    at Object.divides (/workspace/src/math.spec.ts:12:19)"
          ],
          "location": { "line": 10, "column": 3 }
        },
        {
          "ancestorTitles": ["Math"],
          "fullName": "Math formats diff block",
          "status": "failed",
          "title": "formats diff block",
          "duration": 7,
          "failureMessages": [
            "AssertionError: object mismatch\n- Expected\n+ Received\n- {\"ok\": true}\n+ {\"ok\": false}\n \u276f src/math.spec.ts:22:15"
          ]
        },
        {
          "ancestorTitles": ["Math"],
          "fullName": "Math skips unfinished case",
          "status": "pending",
          "title": "skips unfinished case",
          "duration": 0,
          "failureMessages": []
        }
      ]
    }
  ]
}
"#;

        let parsed = parse_vitest_json("run-vitest-1", fixture).expect("parse vitest json");
        assert_eq!(parsed.summary.total, 4);
        assert_eq!(parsed.summary.passed, 1);
        assert_eq!(parsed.summary.failed, 2);
        assert_eq!(parsed.summary.skipped, 1);
        assert_eq!(parsed.summary.duration_ms, 45);
        assert_eq!(parsed.events.len(), 6); // RunStarted + 4 TestFinished + RunFinished

        let fail1 = &parsed.results[1];
        assert_eq!(fail1.status, TestStatus::Failed);
        assert_eq!(fail1.line, Some(10));
        let detail1 = fail1.failure.as_ref().expect("failure detail 1");
        assert!(!detail1.message.contains("\x1b["));
        let diff1 = detail1.diff.as_ref().expect("assertion diff 1");
        assert_eq!(diff1.expected, "3");
        assert_eq!(diff1.actual, "2");
        assert_eq!(detail1.stack_frames.len(), 1);
        assert_eq!(
            detail1.stack_frames[0].file_path,
            "/workspace/src/math.spec.ts"
        );
        assert_eq!(detail1.stack_frames[0].line, Some(12));
        assert_eq!(detail1.stack_frames[0].column, Some(19));

        let fail2 = &parsed.results[2];
        let detail2 = fail2.failure.as_ref().expect("failure detail 2");
        let diff2 = detail2.diff.as_ref().expect("assertion diff 2");
        assert_eq!(diff2.expected, "{\"ok\": true}");
        assert_eq!(diff2.actual, "{\"ok\": false}");
        assert_eq!(detail2.line, Some(22));
    }

    #[test]
    fn parses_jest_and_playwright_json_reports() {
        let jest_fixture = r#"{
          "testResults": [{
            "name": "src/util.test.ts",
            "status": "failed",
            "startTime": 100,
            "endTime": 130,
            "assertionResults": [{
              "ancestorTitles": ["Util"],
              "fullName": "Util normalizes names",
              "status": "failed",
              "title": "normalizes names",
              "duration": 15,
              "failureMessages": ["AssertionError: expected 'bar' to deeply equal 'foo'\n    at src/util.test.ts:9:11"],
              "failureDetails": [{ "expected": "foo", "actual": "bar", "operator": "strictEqual", "message": "Name mismatch" }]
            }]
          }]
        }"#;
        let jest = parse_jest_json("run-jest", jest_fixture).expect("parse jest json");
        assert_eq!(jest.summary.failed, 1);
        let diff = jest.results[0]
            .failure
            .as_ref()
            .expect("jest detail")
            .diff
            .as_ref()
            .expect("jest diff");
        assert_eq!(diff.expected, "foo");
        assert_eq!(diff.actual, "bar");
        assert_eq!(diff.operator.as_deref(), Some("strictEqual"));

        let pw_fixture = r#"{
          "suites": [{
            "title": "e2e/login.spec.ts",
            "file": "e2e/login.spec.ts",
            "suites": [{
              "title": "Login flow",
              "specs": [{
                "title": "signs in user",
                "file": "e2e/login.spec.ts",
                "line": 7,
                "tests": [{
                  "status": "expected",
                  "results": [{ "status": "passed", "duration": 210 }]
                }]
              }]
            }]
          }],
          "stats": { "duration": 210 }
        }"#;
        let pw = parse_playwright_json("run-pw", pw_fixture).expect("parse playwright json");
        assert_eq!(pw.summary.passed, 1);
        assert_eq!(pw.results[0].full_name, "Login flow signs in user");
        assert_eq!(pw.results[0].line, Some(7));
    }

    #[test]
    fn parses_cargo_test_standard_output_with_assertion_diffs() {
        let fixture = r#"
     Running unittests src/lib.rs (target/debug/deps/dc_math-abc123)

running 4 tests
test math::tests::adds_numbers ... ok
test math::tests::slow_case ... ignored
test math::tests::fails_equality ... FAILED
test math::tests::fails_multiline_struct ... FAILED

failures:

---- math::tests::fails_equality stdout ----
thread 'math::tests::fails_equality' panicked at crates/dc-math/src/math.rs:42:9:
assertion `left == right` failed: sum mismatch
  left: 5
 right: 6
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- math::tests::fails_multiline_struct stdout ----
thread 'math::tests::fails_multiline_struct' panicked at crates/dc-math/src/math.rs:64:5:
assertion `left == right` failed
  left: [
    "alpha",
    "beta",
]
 right: [
    "alpha",
    "gamma",
]
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

failures:
    math::tests::fails_equality
    math::tests::fails_multiline_struct

test result: FAILED. 1 passed; 2 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.14s
"#;

        let parsed = parse_cargo_test_output("run-cargo-1", fixture).expect("parse cargo output");
        assert_eq!(parsed.summary.total, 4);
        assert_eq!(parsed.summary.passed, 1);
        assert_eq!(parsed.summary.failed, 2);
        assert_eq!(parsed.summary.skipped, 1);
        assert_eq!(parsed.summary.duration_ms, 140);

        let eq_fail = parsed
            .results
            .iter()
            .find(|r| r.full_name == "math::tests::fails_equality")
            .expect("find fails_equality");
        assert_eq!(
            eq_fail.file_path.as_deref(),
            Some("crates/dc-math/src/math.rs")
        );
        assert_eq!(eq_fail.line, Some(42));
        let eq_detail = eq_fail.failure.as_ref().expect("eq detail");
        let eq_diff = eq_detail.diff.as_ref().expect("eq diff");
        assert_eq!(eq_diff.actual, "5");
        assert_eq!(eq_diff.expected, "6");
        assert_eq!(eq_diff.operator.as_deref(), Some("=="));

        let multi_fail = parsed
            .results
            .iter()
            .find(|r| r.full_name == "math::tests::fails_multiline_struct")
            .expect("find fails_multiline_struct");
        let multi_diff = multi_fail
            .failure
            .as_ref()
            .expect("multi detail")
            .diff
            .as_ref()
            .expect("multi diff");
        assert!(multi_diff.actual.contains("\"beta\""));
        assert!(multi_diff.expected.contains("\"gamma\""));
    }

    #[test]
    fn parses_cargo_test_libtest_json_output() {
        let fixture = concat!(
            "   Compiling dc-demo v0.1.0\n",
            "{\"type\":\"suite\",\"event\":\"started\",\"test_count\":3}\n",
            "{\"type\":\"test\",\"event\":\"started\",\"name\":\"core::ok_case\"}\n",
            "{\"type\":\"test\",\"name\":\"core::ok_case\",\"event\":\"ok\",\"exec_time\":0.004}\n",
            "{\"type\":\"test\",\"name\":\"core::skip_case\",\"event\":\"ignored\"}\n",
            "{\"type\":\"test\",\"name\":\"core::fail_case\",\"event\":\"failed\",\"exec_time\":0.015,\"stdout\":\"thread 'core::fail_case' panicked at src/core.rs:19:9:\\nassertion `left == right` failed\\n  left: \\\"actual\\\"\\n right: \\\"expected\\\"\\n\"}\n",
            "{\"type\":\"suite\",\"event\":\"ok\",\"passed\":1,\"failed\":1,\"ignored\":1,\"measured\":0,\"filtered_out\":0,\"exec_time\":0.025}\n"
        );

        let parsed = parse_cargo_test_output("run-cargo-json", fixture).expect("parse cargo json");
        assert_eq!(parsed.summary.total, 3);
        assert_eq!(parsed.summary.passed, 1);
        assert_eq!(parsed.summary.failed, 1);
        assert_eq!(parsed.summary.skipped, 1);
        assert_eq!(parsed.summary.duration_ms, 25);

        let failed = parsed
            .results
            .iter()
            .find(|r| r.full_name == "core::fail_case")
            .expect("find fail_case");
        assert_eq!(failed.duration_ms, 15);
        assert_eq!(failed.file_path.as_deref(), Some("src/core.rs"));
        assert_eq!(failed.line, Some(19));
        let diff = failed
            .failure
            .as_ref()
            .expect("detail")
            .diff
            .as_ref()
            .expect("diff");
        assert_eq!(diff.actual, "\"actual\"");
        assert_eq!(diff.expected, "\"expected\"");
    }

    #[test]
    fn detects_flaky_tests_and_regressions_from_history() {
        let make_run = |run_id: &str, statuses: &[(&str, TestStatus)]| -> TestHistoryEntry {
            let results: Vec<TestCaseResult> = statuses
                .iter()
                .map(|(name, st)| TestCaseResult {
                    test_id: format!("id:{name}"),
                    full_name: (*name).to_string(),
                    file_path: None,
                    line: None,
                    status: *st,
                    duration_ms: 5,
                    failure: None,
                    stdout: None,
                    stderr: None,
                })
                .collect();
            TestHistoryEntry {
                run_id: run_id.to_string(),
                timestamp: "2026-12-04T22:00:00Z".to_string(),
                framework: TestFramework::Vitest,
                summary: TestRunSummary::default(),
                results,
            }
        };

        let mut history = Vec::new();
        append_history_entry(
            &mut history,
            make_run(
                "r0",
                &[
                    ("stable_ok", TestStatus::Passed),
                    ("flaky_net", TestStatus::Passed),
                ],
            ),
            4,
        );
        append_history_entry(
            &mut history,
            make_run(
                "r1",
                &[
                    ("stable_ok", TestStatus::Passed),
                    ("flaky_net", TestStatus::Passed),
                    ("regression_case", TestStatus::Passed),
                    ("fixed_case", TestStatus::Failed),
                ],
            ),
            4,
        );
        append_history_entry(
            &mut history,
            make_run(
                "r2",
                &[
                    ("stable_ok", TestStatus::Passed),
                    ("flaky_net", TestStatus::Failed),
                    ("regression_case", TestStatus::Passed),
                    ("fixed_case", TestStatus::Passed),
                ],
            ),
            4,
        );
        append_history_entry(
            &mut history,
            make_run(
                "r3",
                &[
                    ("stable_ok", TestStatus::Passed),
                    ("flaky_net", TestStatus::Passed),
                    ("regression_case", TestStatus::Failed),
                    ("fixed_case", TestStatus::Passed),
                ],
            ),
            4,
        );
        append_history_entry(
            &mut history,
            make_run(
                "r4",
                &[
                    ("stable_ok", TestStatus::Passed),
                    ("flaky_net", TestStatus::Failed),
                    ("regression_case", TestStatus::Failed),
                    ("fixed_case", TestStatus::Passed),
                ],
            ),
            4,
        );
        // Bounded to 4 entries (`r0` was evicted)
        assert_eq!(history.len(), 4);
        assert_eq!(history[0].run_id, "r1");

        let flaky = detect_flaky_tests(&history);
        assert_eq!(flaky.len(), 1);
        assert_eq!(flaky[0].full_name, "flaky_net");
        assert_eq!(flaky[0].transitions, 3);
        assert_eq!(flaky[0].stability, TestStability::Flaky);
        assert_eq!(flaky[0].flake_rate, 1.0);

        let regressions = detect_regressions(&history);
        assert_eq!(regressions.len(), 1);
        assert_eq!(regressions[0].full_name, "regression_case");
        assert_eq!(regressions[0].stability, TestStability::Regression);

        let all = analyze_test_history(&history);
        let fixed = all
            .iter()
            .find(|e| e.full_name == "fixed_case")
            .expect("find fixed_case");
        assert_eq!(fixed.stability, TestStability::Fixed);
    }

    #[test]
    fn parses_lcov_with_partial_branches_and_duplicate_sf_merge() {
        let lcov = r#"TN:unit
SF:src/math.ts
FN:1,add
FN:5,clamp
FNDA:3,add
FNDA:0,clamp
DA:1,3
DA:2,3
DA:6,2
DA:7,0
BRDA:2,0,0,3
BRDA:2,0,1,-
BRDA:6,1,0,1
BRDA:6,1,1,1
end_of_record
SF:src/math.ts
FNDA:2,clamp
DA:1,2
end_of_record
"#;

        let report = parse_lcov(lcov).expect("parse lcov");
        assert_eq!(report.format, CoverageFormat::Lcov);
        assert_eq!(report.files.len(), 1);
        assert_eq!(report.summary_rows.len(), 1);

        let file = &report.files[0];
        assert_eq!(file.file_path, "src/math.ts");
        assert_eq!(file.lines_total, 4);
        assert_eq!(file.lines_covered, 3);
        assert_eq!(file.lines_partial, 1);
        assert_eq!(file.line_pct, 75.0);
        assert_eq!(file.branches_total, 4);
        assert_eq!(file.branches_covered, 3);
        assert_eq!(file.branch_pct, 75.0);
        assert_eq!(file.functions_total, 2);
        assert_eq!(file.functions_covered, 2); // merged FNDA for clamp
        assert_eq!(file.uncovered_lines, vec![7]);

        // Duplicate SF merged DA:1 (3 + 2 = 5)
        let line1 = file.lines.iter().find(|l| l.line == 1).expect("line 1");
        assert_eq!(line1.hits, 5);
        assert_eq!(line1.status, LineCoverageStatus::Covered);

        // Line 2 has 1/2 branches covered -> Partial
        let line2 = file.lines.iter().find(|l| l.line == 2).expect("line 2");
        assert_eq!(line2.status, LineCoverageStatus::Partial);
        assert_eq!(line2.branches_total, 2);
        assert_eq!(line2.branches_covered, 1);

        // Line 7 has 0 hits -> Uncovered
        let line7 = file.lines.iter().find(|l| l.line == 7).expect("line 7");
        assert_eq!(line7.status, LineCoverageStatus::Uncovered);

        // GuiExpert Table summary row
        let row = &report.summary_rows[0];
        assert_eq!(row.file_path, "src/math.ts");
        assert_eq!(row.first_uncovered_line, Some(7));
        assert_eq!(row.line_pct, 75.0);
    }

    #[test]
    fn parses_istanbul_v8_coverage_final_json() {
        let istanbul = r#"{
          "/workspace/src/pricing.ts": {
            "path": "/workspace/src/pricing.ts",
            "statementMap": {
              "0": { "start": { "line": 2, "column": 2 }, "end": { "line": 2, "column": 20 } },
              "1": { "start": { "line": 3, "column": 4 }, "end": { "line": 3, "column": 18 } },
              "2": { "start": { "line": 5, "column": 4 }, "end": { "line": 5, "column": 18 } }
            },
            "s": { "0": 10, "1": 10, "2": 0 },
            "branchMap": {
              "0": {
                "line": 2,
                "type": "if",
                "locations": [
                  { "start": { "line": 2, "column": 2 }, "end": { "line": 3, "column": 18 } },
                  { "start": { "line": 4, "column": 2 }, "end": { "line": 5, "column": 18 } }
                ]
              }
            },
            "b": { "0": [10, 0] },
            "fnMap": {
              "0": { "name": "calculateDiscount", "line": 1 },
              "1": { "name": "unusedHelper", "line": 8 }
            },
            "f": { "0": 10, "1": 0 }
          }
        }"#;

        let report = parse_istanbul_json(istanbul).expect("parse istanbul json");
        assert_eq!(report.format, CoverageFormat::IstanbulJson);
        assert_eq!(report.files.len(), 1);

        let file = &report.files[0];
        assert_eq!(file.lines_total, 3);
        assert_eq!(file.lines_covered, 2);
        assert_eq!(file.lines_partial, 1);
        assert_eq!(file.branches_total, 2);
        assert_eq!(file.branches_covered, 1);
        assert_eq!(file.branch_pct, 50.0);
        assert_eq!(file.functions_total, 2);
        assert_eq!(file.functions_covered, 1);
        assert_eq!(file.function_pct, 50.0);
        assert_eq!(file.uncovered_lines, vec![5]);

        let line2 = file.lines.iter().find(|l| l.line == 2).expect("line 2");
        assert_eq!(line2.status, LineCoverageStatus::Partial);
        assert_eq!(line2.branches_covered, 1);
        assert_eq!(line2.branches_total, 2);
    }

    #[test]
    fn parses_cargo_llvm_cov_json_and_auto_loads_from_disk() {
        let llvm_cov = r#"{
          "type": "llvm.coverage.json.export",
          "version": "2.0.1",
          "data": [
            {
              "files": [
                {
                  "filename": "/workspace/crates/dc-core/src/calc.rs",
                  "segments": [
                    [1, 1, 6, true, true, false],
                    [2, 5, 6, true, true, false],
                    [3, 9, 0, true, true, false],
                    [5, 2, 0, false, false, false]
                  ],
                  "branches": [
                    [2, 8, 2, 18, 6, 0, 0, 0, 4]
                  ],
                  "summary": {
                    "lines": { "count": 3, "covered": 2, "percent": 66.67 },
                    "branches": { "count": 2, "covered": 1, "percent": 50.0 },
                    "functions": { "count": 2, "covered": 1, "percent": 50.0 }
                  }
                }
              ],
              "functions": [
                {
                  "name": "dc_core::calc::abs",
                  "count": 6,
                  "filenames": ["/workspace/crates/dc-core/src/calc.rs"]
                },
                {
                  "name": "dc_core::calc::unused",
                  "count": 0,
                  "filenames": ["/workspace/crates/dc-core/src/calc.rs"]
                }
              ]
            }
          ]
        }"#;

        let dir = TempDir::new().expect("create temp coverage dir");
        let cov_path = dir.path().join("llvm-cov.json");
        fs::write(&cov_path, llvm_cov).expect("write llvm-cov.json");

        let report = load_coverage_file(&cov_path).expect("auto-load llvm-cov json");
        assert_eq!(report.format, CoverageFormat::LlvmCovJson);
        assert_eq!(report.files.len(), 1);

        let file = &report.files[0];
        assert_eq!(file.lines_total, 3);
        assert_eq!(file.lines_covered, 2);
        assert_eq!(file.lines_partial, 1);
        assert_eq!(file.branches_total, 2);
        assert_eq!(file.branches_covered, 1);
        assert_eq!(file.functions_total, 2);
        assert_eq!(file.functions_covered, 1);
        assert_eq!(file.uncovered_lines, vec![3]);
        assert_eq!(report.summary_rows[0].first_uncovered_line, Some(3));
    }

    #[test]
    fn plans_live_unit_tests_across_naming_imports_and_rust_crates() {
        let dir = TempDir::new().expect("create temp live workspace");
        write_file(dir.path(), "vitest.config.ts", "export default {};");
        write_file(
            dir.path(),
            "package.json",
            r#"{"name":"live-demo","devDependencies":{"vitest":"^3.0.0"}}"#,
        );

        // Naming convention pair (`src/math.ts` -> `src/math.spec.ts`)
        write_file(
            dir.path(),
            "src/math.ts",
            "export const add = (a: number, b: number) => a + b;\n",
        );
        write_file(
            dir.path(),
            "src/math.spec.ts",
            "describe('math', () => { it('adds', () => {}); });\n",
        );

        // Transitive ES/TS import chain + cycle: `core.ts` <- `formatter.ts` <- `report.spec.ts`
        write_file(
            dir.path(),
            "src/core.ts",
            "import { helper } from './cycle';\nexport const core = () => helper();\n",
        );
        write_file(
            dir.path(),
            "src/cycle.ts",
            "import { core } from './core';\nexport const helper = () => Boolean(core);\n",
        );
        write_file(
            dir.path(),
            "src/formatter.ts",
            "import { core } from './core.js';\nexport const fmt = () => String(core());\n",
        );
        write_file(
            dir.path(),
            "src/report.spec.ts",
            "import { fmt } from './formatter';\ndescribe('report', () => { it('formats', () => { fmt(); }); });\n",
        );
        write_file(
            dir.path(),
            "src/unrelated.spec.ts",
            "describe('unrelated', () => { it('stays untouched', () => {}); });\n",
        );

        // Rust crates: dc-alpha (changed), dc-beta (depends on dc-alpha), dc-gamma (unrelated)
        write_file(
            dir.path(),
            "crates/dc-alpha/Cargo.toml",
            "[package]\nname = \"dc-alpha\"\nversion = \"0.1.0\"\n",
        );
        write_file(
            dir.path(),
            "crates/dc-alpha/src/calc.rs",
            "pub fn sum(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn inline_sum_test() {}\n}\n",
        );
        write_file(
            dir.path(),
            "crates/dc-alpha/tests/integration.rs",
            "use dc_alpha::calc;\n#[test]\nfn integration_uses_calc() { let _ = calc::sum(1, 2); }\n",
        );
        write_file(
            dir.path(),
            "crates/dc-beta/Cargo.toml",
            "[package]\nname = \"dc-beta\"\nversion = \"0.1.0\"\n[dependencies]\ndc-alpha = { path = \"../dc-alpha\" }\n",
        );
        write_file(
            dir.path(),
            "crates/dc-beta/src/lib.rs",
            "use dc_alpha::calc;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn beta_uses_alpha() { let _ = super::calc::sum(1, 1); }\n}\n",
        );
        write_file(
            dir.path(),
            "crates/dc-gamma/Cargo.toml",
            "[package]\nname = \"dc-gamma\"\nversion = \"0.1.0\"\n",
        );
        write_file(
            dir.path(),
            "crates/dc-gamma/src/lib.rs",
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn gamma_unrelated() {}\n}\n",
        );

        let discovery = discover_workspace_tests(dir.path()).expect("discover tests");

        // 1. Naming convention (`src/math.ts` -> `src/math.spec.ts`)
        let math_plan =
            plan_affected_tests(&["src/math.ts".to_string()], dir.path(), &discovery.roots)
                .expect("plan math");
        assert_eq!(math_plan.affected_files, vec!["src/math.spec.ts"]);
        assert_eq!(math_plan.targets[0].reason, ImpactReason::NamingConvention);
        assert!(!math_plan.full_rerun_required);

        // 2. Transitive ES/TS import (`src/core.ts` -> `src/formatter.ts` -> `src/report.spec.ts`)
        let import_plan =
            plan_affected_tests(&["src/core.ts".to_string()], dir.path(), &discovery.roots)
                .expect("plan import chain");
        assert_eq!(import_plan.affected_files, vec!["src/report.spec.ts"]);
        assert_eq!(
            import_plan.targets[0].reason,
            ImpactReason::ImportDependency
        );
        assert!(
            !import_plan
                .affected_files
                .contains(&"src/unrelated.spec.ts".to_string())
        );

        // 3. Rust module/crate ownership (`dc-alpha/src/calc.rs` affects inline + integration + dependent dc-beta, NOT dc-gamma)
        let rust_plan = plan_affected_tests(
            &["crates/dc-alpha/src/calc.rs".to_string()],
            dir.path(),
            &discovery.roots,
        )
        .expect("plan rust impact");
        assert!(
            rust_plan
                .affected_files
                .contains(&"crates/dc-alpha/src/calc.rs".to_string())
        );
        assert!(
            rust_plan
                .affected_files
                .contains(&"crates/dc-alpha/tests/integration.rs".to_string())
        );
        assert!(
            rust_plan
                .affected_files
                .contains(&"crates/dc-beta/src/lib.rs".to_string())
        );
        assert!(
            !rust_plan
                .affected_files
                .contains(&"crates/dc-gamma/src/lib.rs".to_string())
        );
        let integration_target = rust_plan
            .targets
            .iter()
            .find(|t| t.test_file == "crates/dc-alpha/tests/integration.rs")
            .expect("integration target");
        assert_eq!(integration_target.reason, ImpactReason::RustModuleOwnership);

        // 4. Config edit (`vitest.config.ts` -> full JS rerun, not Rust)
        let cfg_plan = plan_affected_tests(
            &["vitest.config.ts".to_string()],
            dir.path(),
            &discovery.roots,
        )
        .expect("plan config fallback");
        assert!(cfg_plan.full_rerun_required);
        assert_eq!(cfg_plan.frameworks, vec![TestFramework::Vitest]);
        assert!(
            cfg_plan
                .affected_files
                .contains(&"src/math.spec.ts".to_string())
        );
        assert!(
            cfg_plan
                .affected_files
                .contains(&"src/unrelated.spec.ts".to_string())
        );
        assert!(
            !cfg_plan
                .affected_files
                .contains(&"crates/dc-gamma/src/lib.rs".to_string())
        );
    }

    #[test]
    fn builds_commands_for_all_six_frameworks() {
        let dir = TempDir::new().expect("create temp workspace");
        write_file(
            dir.path(),
            "crates/dc-demo/Cargo.toml",
            "[package]\nname = \"dc-demo\"\nversion = \"0.1.0\"\n",
        );
        write_file(dir.path(), "crates/dc-demo/src/lib.rs", "");
        let ws = dir.path().to_string_lossy().into_owned();

        let vitest = build_test_command(&TestRunRequest {
            run_id: "r1".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Vitest,
            scope: TestRunScope::File,
            target_files: vec!["src/a.spec.ts".to_string()],
            test_name_pattern: Some("adds".to_string()),
            test_ids: Vec::new(),
            collect_coverage: true,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("vitest cmd");
        assert!(vitest.args.contains(&"run".to_string()));
        assert!(vitest.args.contains(&"--reporter=json".to_string()));
        assert!(vitest.args.contains(&"--coverage".to_string()));
        assert!(vitest.args.contains(&"-t".to_string()));
        assert!(vitest.args.contains(&"src/a.spec.ts".to_string()));

        let jest = build_test_command(&TestRunRequest {
            run_id: "r2".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Jest,
            scope: TestRunScope::File,
            target_files: vec!["src/a.test.ts".to_string()],
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("jest cmd");
        assert!(jest.args.contains(&"--json".to_string()));
        assert!(jest.args.contains(&"--runTestsByPath".to_string()));

        let pw = build_test_command(&TestRunRequest {
            run_id: "r3".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Playwright,
            scope: TestRunScope::Suite,
            target_files: vec!["e2e/login.spec.ts".to_string()],
            test_name_pattern: Some("Login".to_string()),
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("playwright cmd");
        assert!(pw.args.contains(&"test".to_string()));
        assert!(pw.args.contains(&"-g".to_string()));

        let node = build_test_command(&TestRunRequest {
            run_id: "r4".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Node,
            scope: TestRunScope::All,
            target_files: Vec::new(),
            test_name_pattern: Some("smoke".to_string()),
            test_ids: Vec::new(),
            collect_coverage: true,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("node cmd");
        assert!(node.args.contains(&"--test".to_string()));
        assert!(
            node.args
                .contains(&"--experimental-test-coverage".to_string())
        );
        assert!(node.args.contains(&"--test-name-pattern=smoke".to_string()));

        let cargo = build_test_command(&TestRunRequest {
            run_id: "r5".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Cargo,
            scope: TestRunScope::SingleTest,
            target_files: vec!["crates/dc-demo/src/lib.rs".to_string()],
            test_name_pattern: Some("tests::my_test".to_string()),
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: vec!["--nocapture".to_string()],
        })
        .expect("cargo cmd");
        assert_eq!(cargo.args[0], "test");
        assert!(cargo.args.windows(2).any(|w| w == ["-p", "dc-demo"]));
        assert!(cargo.args.contains(&"tests::my_test".to_string()));
        assert!(cargo.args.contains(&"--nocapture".to_string()));

        let cargo_cov = build_test_command(&TestRunRequest {
            run_id: "r5b".to_string(),
            workspace_root: ws.clone(),
            framework: TestFramework::Cargo,
            scope: TestRunScope::All,
            target_files: Vec::new(),
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: true,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("cargo cov cmd");
        assert_eq!(cargo_cov.args[0], "llvm-cov");
        assert_eq!(cargo_cov.args[1], "--json");

        let nextest = build_test_command(&TestRunRequest {
            run_id: "r6".to_string(),
            workspace_root: ws,
            framework: TestFramework::Nextest,
            scope: TestRunScope::File,
            target_files: vec!["crates/dc-demo/src/lib.rs".to_string()],
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        })
        .expect("nextest cmd");
        assert_eq!(nextest.args[0], "nextest");
        assert_eq!(nextest.args[1], "run");
        assert!(nextest.args.windows(2).any(|w| w == ["-p", "dc-demo"]));
    }

    #[test]
    fn simulates_test_run_with_filters_overrides_and_cancellation() {
        let source = r#"describe('Suite', () => {
  it('passes normally', () => {});
  it('should_fail deterministically', () => {});
  it.skip('is skipped', () => {});
});
"#;
        let nodes = parse_ts_js_tests(source, "src/sim.spec.ts", TestFramework::Vitest);
        let req = TestRunRequest {
            run_id: "sim-1".to_string(),
            workspace_root: "/workspace".to_string(),
            framework: TestFramework::Vitest,
            scope: TestRunScope::All,
            target_files: Vec::new(),
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        };

        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let summary = simulate_test_run(&req, &nodes, &cancel, |evt| events.push(evt));
        assert_eq!(summary.total, 3);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.skipped, 1);
        assert!(!summary.cancelled);
        assert!(matches!(
            events.first(),
            Some(TestRunEvent::RunStarted { .. })
        ));
        assert!(matches!(
            events.last(),
            Some(TestRunEvent::RunFinished { .. })
        ));

        // Cancel midway after first test finishes
        let cancel_mid = Arc::new(AtomicBool::new(false));
        let cancel_handle = Arc::clone(&cancel_mid);
        let mut cancelled_events = Vec::new();
        let cancelled_summary =
            simulate_test_run_with_overrides(&req, &nodes, &HashMap::new(), &cancel_mid, |evt| {
                if matches!(evt, TestRunEvent::TestFinished { .. }) {
                    cancel_handle.store(true, Ordering::Relaxed);
                }
                cancelled_events.push(evt);
            });
        assert!(cancelled_summary.cancelled);
        assert_eq!(cancelled_summary.total, 1);
        assert!(matches!(
            cancelled_events.last(),
            Some(TestRunEvent::RunCancelled { .. })
        ));
    }

    #[tokio::test]
    async fn streams_process_output_and_honors_cancellation() {
        let dir = TempDir::new().expect("temp dir");
        let req = TestRunRequest {
            run_id: "stream-1".to_string(),
            workspace_root: dir.path().to_string_lossy().into_owned(),
            framework: TestFramework::Cargo,
            scope: TestRunScope::All,
            target_files: Vec::new(),
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        };

        // 1. Pre-cancelled token immediately emits RunCancelled without spawning
        let pre_cancel = Arc::new(AtomicBool::new(true));
        let mut pre_events = Vec::new();
        let spec_unused = TestCommandSpec {
            program: "nonexistent-binary-never-spawned".to_string(),
            args: Vec::new(),
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };
        let pre_summary = run_command_streaming(&req, &spec_unused, pre_cancel, |e| {
            pre_events.push(e);
        })
        .await
        .expect("pre-cancelled run returns Ok");
        assert!(pre_summary.cancelled);
        assert!(matches!(
            pre_events.last(),
            Some(TestRunEvent::RunCancelled { .. })
        ));

        // 2. Real subprocess emitting cargo-test output streamed and parsed into TestFinished
        #[cfg(unix)]
        let spec = TestCommandSpec {
            program: "sh".to_string(),
            args: vec![
                "-c".to_string(),
                "printf 'running 1 test\\ntest demo::works ... ok\\ntest result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.02s\\n'".to_string(),
            ],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };
        #[cfg(windows)]
        let spec = TestCommandSpec {
            program: "cmd".to_string(),
            args: vec![
                "/C".to_string(),
                "echo running 1 test& echo test demo::works ... ok& echo test result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.02s".to_string(),
            ],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };

        let active_cancel = Arc::new(AtomicBool::new(false));
        let mut live_events = Vec::new();
        let summary = run_command_streaming(&req, &spec, active_cancel, |e| {
            live_events.push(e);
        })
        .await
        .expect("streaming run succeeds");
        assert!(!summary.cancelled);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.total, 1);
        assert!(
            live_events
                .iter()
                .any(|e| matches!(e, TestRunEvent::Output { .. }))
        );
        assert!(live_events.iter().any(|e| matches!(
            e,
            TestRunEvent::TestFinished {
                full_name,
                status: TestStatus::Passed,
                ..
            } if full_name == "demo::works"
        )));

        // 3. Mid-flight cooperative cancellation terminates an in-progress child process promptly
        #[cfg(unix)]
        let slow_spec = TestCommandSpec {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), "sleep 5".to_string()],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };
        #[cfg(windows)]
        let slow_spec = TestCommandSpec {
            program: "cmd".to_string(),
            args: vec!["/C".to_string(), "ping -n 6 127.0.0.1 > nul".to_string()],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };
        let mid_cancel = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&mid_cancel);
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            trigger.store(true, Ordering::Relaxed);
        });
        let mut mid_events = Vec::new();
        let mid_summary = run_command_streaming(&req, &slow_spec, mid_cancel, |e| {
            mid_events.push(e);
        })
        .await
        .expect("mid-flight cancel returns Ok");
        assert!(mid_summary.cancelled);
        assert!(matches!(
            mid_events.last(),
            Some(TestRunEvent::RunCancelled { .. })
        ));
    }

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
}
