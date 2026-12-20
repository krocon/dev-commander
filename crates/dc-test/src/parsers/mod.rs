mod cargo;
mod history;
mod js;
mod nextest;
mod node;

pub use cargo::{
    CargoStreamLine, extract_rust_assertion_diff, parse_cargo_test_line, parse_cargo_test_output,
    parse_rust_failure_block,
};
pub use history::{
    analyze_test_history, append_history_entry, detect_flaky_tests, detect_regressions,
};
pub use js::{
    extract_js_assertion_diff, parse_jest_json, parse_playwright_json, parse_vitest_json,
};
pub use nextest::{parse_nextest_line, parse_nextest_output};
pub use node::{parse_node_test_line, parse_node_test_output};

use crate::models::{TestCaseResult, TestFramework, TestRunEvent, TestRunSummary, TestStatus};

/// Unified output of parsing a completed test runner report.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedTestRun {
    pub summary: TestRunSummary,
    pub results: Vec<TestCaseResult>,
    pub events: Vec<TestRunEvent>,
}

/// Strips ANSI CSI escape sequences (for example `\x1b[31m`) from test output.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if chars.peek() == Some(&'[') {
                let _ = chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

pub(super) fn build_parsed_run(
    run_id: &str,
    framework: TestFramework,
    results: Vec<TestCaseResult>,
    duration_ms: u64,
) -> ParsedTestRun {
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;

    let mut events = Vec::with_capacity(results.len() + 2);
    events.push(TestRunEvent::RunStarted {
        run_id: run_id.to_string(),
        framework,
        total_planned: Some(results.len()),
    });

    for case in &results {
        match case.status {
            TestStatus::Passed => passed += 1,
            TestStatus::Failed => failed += 1,
            TestStatus::Skipped => skipped += 1,
            TestStatus::Error => errors += 1,
            TestStatus::Pending | TestStatus::Running => {}
        }
        events.push(TestRunEvent::TestFinished {
            run_id: run_id.to_string(),
            test_id: case.test_id.clone(),
            full_name: case.full_name.clone(),
            file_path: case.file_path.clone(),
            line: case.line,
            status: case.status,
            duration_ms: case.duration_ms,
            failure: case.failure.clone(),
            stdout: case.stdout.clone(),
            stderr: case.stderr.clone(),
        });
    }

    let summary = TestRunSummary {
        run_id: run_id.to_string(),
        framework: Some(framework),
        total: results.len(),
        passed,
        failed,
        skipped,
        errors,
        duration_ms,
        cancelled: false,
    };

    events.push(TestRunEvent::RunFinished {
        run_id: run_id.to_string(),
        summary: summary.clone(),
    });

    ParsedTestRun {
        summary,
        results,
        events,
    }
}
