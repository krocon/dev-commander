use super::cargo::{CargoStreamLine, parse_libtest_json_line, parse_rust_failure_block};
use super::{ParsedTestRun, build_parsed_run, strip_ansi_codes};
use crate::models::{TestCaseResult, TestFramework, TestStatus};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;

/// Attempts to parse a single stdout/stderr line from `cargo nextest run` (standard or JSON).
pub fn parse_nextest_line(line: &str) -> Option<CargoStreamLine> {
    let clean = strip_ansi_codes(line);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return parse_libtest_json_line(trimmed);
    }

    // Nextest lines look like:
    //   `START             dc-core::unit tests::my_test`
    //   `PASS [   0.012s] dc-core::unit tests::my_test`
    //   `FAIL [   0.034s] dc-core tests::broken`
    //   `SKIP             dc-core tests::ignored_case`
    //   `LEAK [   0.020s] dc-core tests::leaky`
    //   `TIMEOUT [ 60.000s] dc-core tests::slow`
    let mut parts = trimmed.split_whitespace();
    let tag = parts.next()?;
    let (is_start, status) = match tag {
        "START" => (true, TestStatus::Running),
        "PASS" | "LEAK" => (false, TestStatus::Passed),
        "FAIL" | "TIMEOUT" | "ABORT" => (false, TestStatus::Failed),
        "SKIP" => (false, TestStatus::Skipped),
        _ => return None,
    };

    let rest = trimmed[tag.len()..].trim_start();
    let (duration_ms, after_dur) = if let Some(bracketed) = rest.strip_prefix('[')
        && let Some((inside, tail)) = bracketed.split_once(']')
    {
        let dur_clean = inside.trim().trim_end_matches('s').trim();
        let ms = dur_clean
            .parse::<f64>()
            .map(|secs| (secs * 1000.0).max(0.0).round() as u64)
            .unwrap_or(0);
        (ms, tail.trim_start())
    } else {
        (0, rest)
    };

    if after_dur.is_empty() {
        return None;
    }

    // Nextest prints `<binary_id> <test_name>` (e.g. `dc-core::dc-core tests::foo`).
    let full_name = if let Some((bin_id, test_name)) = after_dur.split_once(char::is_whitespace) {
        let tn = test_name.trim();
        if tn.is_empty() {
            bin_id.to_string()
        } else {
            format!("{bin_id}::{tn}")
        }
    } else {
        after_dur.to_string()
    };

    if is_start {
        return Some(CargoStreamLine::TestStarted { name: full_name });
    }

    Some(CargoStreamLine::TestFinished(Box::new(TestCaseResult {
        test_id: format!("nextest:{full_name}"),
        full_name,
        file_path: None,
        line: None,
        status,
        duration_ms,
        failure: None,
        stdout: None,
        stderr: None,
    })))
}

/// Parses complete `cargo nextest run` output (including stderr/stdout failure sections).
pub fn parse_nextest_output(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let clean = strip_ansi_codes(raw_output);
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut failure_traces: HashMap<String, String> = HashMap::new();
    let mut current_fail_key: Option<String> = None;
    let mut current_fail_buf = String::new();

    for line in clean.lines() {
        let trimmed = line.trim();
        // Nextest prints failure output under `--- STDOUT:              <bin> <test> ---`
        // or `--- STDERR:              <bin> <test> ---`.
        if let Some(after_dash) = trimmed
            .strip_prefix("--- STDOUT:")
            .or_else(|| trimmed.strip_prefix("--- STDERR:"))
        {
            if let Some(prev_key) = current_fail_key.take() {
                failure_traces
                    .entry(prev_key)
                    .and_modify(|e| {
                        e.push('\n');
                        e.push_str(current_fail_buf.trim());
                    })
                    .or_insert_with(|| current_fail_buf.trim().to_string());
                current_fail_buf.clear();
            }
            let header = after_dash.trim_end_matches("---").trim();
            let normalized_key =
                if let Some((bin_id, test_name)) = header.split_once(char::is_whitespace) {
                    format!("{}::{}", bin_id.trim(), test_name.trim())
                } else {
                    header.to_string()
                };
            current_fail_key = Some(normalized_key);
            continue;
        }

        if let Some(CargoStreamLine::TestFinished(case)) = parse_nextest_line(line) {
            if let Some(prev_key) = current_fail_key.take() {
                failure_traces
                    .entry(prev_key)
                    .and_modify(|e| {
                        e.push('\n');
                        e.push_str(current_fail_buf.trim());
                    })
                    .or_insert_with(|| current_fail_buf.trim().to_string());
                current_fail_buf.clear();
            }
            results.push(*case);
            continue;
        }

        if trimmed.starts_with("Cancelling") || trimmed.starts_with("Summary [") {
            if let Some(prev_key) = current_fail_key.take() {
                failure_traces
                    .entry(prev_key)
                    .and_modify(|e| {
                        e.push('\n');
                        e.push_str(current_fail_buf.trim());
                    })
                    .or_insert_with(|| current_fail_buf.trim().to_string());
                current_fail_buf.clear();
            }
            continue;
        }

        if current_fail_key.is_some() {
            current_fail_buf.push_str(line);
            current_fail_buf.push('\n');
        }
    }

    if let Some(prev_key) = current_fail_key.take() {
        failure_traces
            .entry(prev_key)
            .and_modify(|e| {
                e.push('\n');
                e.push_str(current_fail_buf.trim());
            })
            .or_insert_with(|| current_fail_buf.trim().to_string());
    }

    for case in &mut results {
        if case.status == TestStatus::Failed {
            let trace = failure_traces
                .get(&case.full_name)
                .cloned()
                .unwrap_or_default();
            let failure = parse_rust_failure_block(&case.full_name, &trace);
            case.file_path = failure.stack_frames.first().map(|f| f.file_path.clone());
            case.line = failure.line;
            if !trace.is_empty() {
                case.stderr = Some(trace);
            }
            case.failure = Some(failure);
        }
    }

    if results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no cargo nextest results found in output",
        ));
    }

    Ok(build_parsed_run(run_id, TestFramework::Nextest, results, 0))
}
