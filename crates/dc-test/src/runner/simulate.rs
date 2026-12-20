use crate::models::{
    AssertionDiff, TestCaseResult, TestFailureDetail, TestNode, TestRunEvent, TestRunRequest,
    TestRunScope, TestRunSummary, TestStatus, normalize_rel_path,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};

/// Executes a deterministic simulated test run over `discovered` tests without spawning
/// external processes. Honors scope filters, `target_files`, `test_ids`, `test_name_pattern`,
/// and cooperative cancellation via `cancel`.
pub fn simulate_test_run<F>(
    request: &TestRunRequest,
    discovered: &[TestNode],
    cancel: &AtomicBool,
    emit: F,
) -> TestRunSummary
where
    F: FnMut(TestRunEvent),
{
    let empty_overrides = HashMap::new();
    simulate_test_run_with_overrides(request, discovered, &empty_overrides, cancel, emit)
}

/// Executes a deterministic simulated test run with explicit per-`test_id` outcome overrides.
pub fn simulate_test_run_with_overrides<F>(
    request: &TestRunRequest,
    discovered: &[TestNode],
    overrides: &HashMap<String, TestCaseResult>,
    cancel: &AtomicBool,
    mut emit: F,
) -> TestRunSummary
where
    F: FnMut(TestRunEvent),
{
    let mut all_tests: Vec<&TestNode> = Vec::new();
    for root in discovered {
        root.collect_tests(&mut all_tests);
    }

    let normalized_targets: BTreeSet<String> = request
        .target_files
        .iter()
        .map(|f| normalize_rel_path(f))
        .collect();
    let requested_ids: BTreeSet<&str> = request.test_ids.iter().map(String::as_str).collect();

    let planned: Vec<&TestNode> = all_tests
        .into_iter()
        .filter(|node| matches_simulated_filter(node, request, &normalized_targets, &requested_ids))
        .collect();

    emit(TestRunEvent::RunStarted {
        run_id: request.run_id.clone(),
        framework: request.framework,
        total_planned: Some(planned.len()),
    });

    let mut summary = TestRunSummary {
        run_id: request.run_id.clone(),
        framework: Some(request.framework),
        total: 0,
        passed: 0,
        failed: 0,
        skipped: 0,
        errors: 0,
        duration_ms: 0,
        cancelled: false,
    };

    for (idx, node) in planned.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            emit(TestRunEvent::RunCancelled {
                run_id: request.run_id.clone(),
                summary: summary.clone(),
            });
            return summary;
        }

        emit(TestRunEvent::TestStarted {
            run_id: request.run_id.clone(),
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
        });

        let result = if let Some(custom) = overrides.get(&node.id) {
            custom.clone()
        } else {
            default_simulated_outcome(node, idx)
        };

        summary.total += 1;
        summary.duration_ms = summary.duration_ms.saturating_add(result.duration_ms);
        match result.status {
            TestStatus::Passed => summary.passed += 1,
            TestStatus::Failed => summary.failed += 1,
            TestStatus::Skipped => summary.skipped += 1,
            TestStatus::Error => summary.errors += 1,
            TestStatus::Pending | TestStatus::Running => {}
        }

        emit(TestRunEvent::TestFinished {
            run_id: request.run_id.clone(),
            test_id: result.test_id,
            full_name: result.full_name,
            file_path: result.file_path,
            line: result.line,
            status: result.status,
            duration_ms: result.duration_ms,
            failure: result.failure,
            stdout: result.stdout,
            stderr: result.stderr,
        });
    }

    emit(TestRunEvent::RunFinished {
        run_id: request.run_id.clone(),
        summary: summary.clone(),
    });
    summary
}

fn matches_simulated_filter(
    node: &TestNode,
    request: &TestRunRequest,
    normalized_targets: &BTreeSet<String>,
    requested_ids: &BTreeSet<&str>,
) -> bool {
    if node.framework != request.framework {
        return false;
    }
    if !requested_ids.is_empty() && !requested_ids.contains(node.id.as_str()) {
        return false;
    }
    if !normalized_targets.is_empty() {
        let Some(ref fp) = node.file_path else {
            return false;
        };
        if !normalized_targets.contains(&normalize_rel_path(fp)) {
            return false;
        }
    }
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
        && !node.full_name.contains(pattern.as_str())
        && !node.label.contains(pattern.as_str())
    {
        return false;
    }
    if request.scope == TestRunScope::FailedOnly {
        return node.status == TestStatus::Failed || node.status == TestStatus::Error;
    }
    true
}

fn default_simulated_outcome(node: &TestNode, idx: usize) -> TestCaseResult {
    let is_skipped = node.status == TestStatus::Skipped
        || node
            .tags
            .iter()
            .any(|t| matches!(t.as_str(), "skip" | "todo" | "ignore" | "fixme"));

    if is_skipped {
        return TestCaseResult {
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
            status: TestStatus::Skipped,
            duration_ms: 0,
            failure: None,
            stdout: None,
            stderr: None,
        };
    }

    let duration_ms = 4 + ((idx as u64 % 7) * 3);
    let lowered = node.label.to_ascii_lowercase();
    if lowered.contains("should_fail") || lowered.contains("expected_failure") {
        let failure = TestFailureDetail {
            message: format!("Simulated assertion failure in `{}`", node.label),
            diff: Some(AssertionDiff {
                expected: "expected_value".to_string(),
                actual: "actual_value".to_string(),
                operator: Some("==".to_string()),
            }),
            stack_frames: Vec::new(),
            line: node.line,
            raw_trace: None,
        };
        return TestCaseResult {
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
            status: TestStatus::Failed,
            duration_ms,
            failure: Some(failure),
            stdout: None,
            stderr: None,
        };
    }

    TestCaseResult {
        test_id: node.id.clone(),
        full_name: node.full_name.clone(),
        file_path: node.file_path.clone(),
        line: node.line,
        status: TestStatus::Passed,
        duration_ms,
        failure: None,
        stdout: None,
        stderr: None,
    }
}
