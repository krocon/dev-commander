use crate::models::{FlakyTestEntry, TestHistoryEntry, TestStability, TestStatus};
use std::collections::BTreeMap;

/// Appends a new run to a bounded chronological test history ring buffer.
pub fn append_history_entry(
    history: &mut Vec<TestHistoryEntry>,
    entry: TestHistoryEntry,
    max_entries: usize,
) {
    if max_entries == 0 {
        history.clear();
        return;
    }
    history.push(entry);
    if history.len() > max_entries {
        let excess = history.len() - max_entries;
        history.drain(0..excess);
    }
}

/// Analyzes chronologically ordered `TestHistoryEntry` runs and classifies every observed test
/// into `StablePass`, `StableFail`, `Regression`, `Fixed`, `Flaky`, or `Unknown`.
pub fn analyze_test_history(entries: &[TestHistoryEntry]) -> Vec<FlakyTestEntry> {
    struct Accumulator {
        full_name: String,
        statuses: Vec<TestStatus>,
    }

    let mut per_test: BTreeMap<String, Accumulator> = BTreeMap::new();
    for run in entries {
        for case in &run.results {
            let acc = per_test
                .entry(case.test_id.clone())
                .or_insert_with(|| Accumulator {
                    full_name: case.full_name.clone(),
                    statuses: Vec::new(),
                });
            acc.full_name = case.full_name.clone();
            acc.statuses.push(case.status);
        }
    }

    let mut out = Vec::with_capacity(per_test.len());
    for (test_id, acc) in per_test {
        let executed: Vec<TestStatus> = acc
            .statuses
            .iter()
            .copied()
            .filter(|s| {
                matches!(
                    s,
                    TestStatus::Passed | TestStatus::Failed | TestStatus::Error
                )
            })
            .collect();

        let total_runs = executed.len();
        let pass_count = executed
            .iter()
            .filter(|&&s| s == TestStatus::Passed)
            .count();
        let fail_count = executed
            .iter()
            .filter(|&&s| matches!(s, TestStatus::Failed | TestStatus::Error))
            .count();

        let mut transitions = 0usize;
        for pair in executed.windows(2) {
            let prev_pass = pair[0] == TestStatus::Passed;
            let next_pass = pair[1] == TestStatus::Passed;
            if prev_pass != next_pass {
                transitions += 1;
            }
        }

        let latest_status = acc.statuses.last().copied().unwrap_or(TestStatus::Pending);

        let stability = if total_runs == 0 {
            TestStability::Unknown
        } else if fail_count == 0 {
            TestStability::StablePass
        } else if pass_count == 0 {
            TestStability::StableFail
        } else if transitions >= 2 {
            TestStability::Flaky
        } else if latest_status == TestStatus::Passed {
            TestStability::Fixed
        } else {
            TestStability::Regression
        };

        let flake_rate = if total_runs <= 1 {
            0.0
        } else {
            let ratio = transitions as f64 / (total_runs - 1) as f64;
            (ratio * 10_000.0).round() / 10_000.0
        };

        out.push(FlakyTestEntry {
            test_id,
            full_name: acc.full_name,
            total_runs,
            pass_count,
            fail_count,
            transitions,
            flake_rate,
            stability,
            latest_status,
        });
    }

    out
}

/// Returns tests identified as flaky (oscillating between pass and fail across runs),
/// sorted by highest `flake_rate` then `transitions`.
pub fn detect_flaky_tests(entries: &[TestHistoryEntry]) -> Vec<FlakyTestEntry> {
    let mut flaky: Vec<FlakyTestEntry> = analyze_test_history(entries)
        .into_iter()
        .filter(|entry| entry.stability == TestStability::Flaky)
        .collect();
    flaky.sort_by(|a, b| {
        b.flake_rate
            .total_cmp(&a.flake_rate)
            .then_with(|| b.transitions.cmp(&a.transitions))
            .then_with(|| a.test_id.cmp(&b.test_id))
    });
    flaky
}

/// Returns newly broken regression tests (previously passing, now failing in latest run).
pub fn detect_regressions(entries: &[TestHistoryEntry]) -> Vec<FlakyTestEntry> {
    let mut regressions: Vec<FlakyTestEntry> = analyze_test_history(entries)
        .into_iter()
        .filter(|entry| entry.stability == TestStability::Regression)
        .collect();
    regressions.sort_by(|a, b| a.test_id.cmp(&b.test_id));
    regressions
}
