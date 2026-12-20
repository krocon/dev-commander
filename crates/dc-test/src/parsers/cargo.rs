use super::js::split_path_line_col;
use super::{ParsedTestRun, build_parsed_run, strip_ansi_codes};
use crate::models::{
    AssertionDiff, StackFrame, TestCaseResult, TestFailureDetail, TestFramework, TestStatus,
    normalize_rel_path,
};
use dc_core::DcResult;
use serde_json::Value;
use std::collections::HashMap;

/// Single-line incremental parse result for live `cargo test` streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CargoStreamLine {
    TestStarted { name: String },
    TestFinished(Box<TestCaseResult>),
}

/// Attempts to parse a single stdout line from `cargo test` (standard or `--format=json`).
pub fn parse_cargo_test_line(line: &str) -> Option<CargoStreamLine> {
    let clean = strip_ansi_codes(line);
    let trimmed = clean.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return parse_libtest_json_line(trimmed);
    }

    if let Some(rest) = trimmed.strip_prefix("test ")
        && let Some((name, outcome)) = rest.rsplit_once(" ... ")
    {
        let test_name = name.trim();
        if test_name.is_empty() || test_name.starts_with("result:") {
            return None;
        }
        let status = match outcome.trim() {
            "ok" => TestStatus::Passed,
            "FAILED" => TestStatus::Failed,
            other if other.starts_with("ignored") => TestStatus::Skipped,
            _ => return None,
        };
        return Some(CargoStreamLine::TestFinished(Box::new(TestCaseResult {
            test_id: format!("cargo:{test_name}"),
            full_name: test_name.to_string(),
            file_path: None,
            line: None,
            status,
            duration_ms: 0,
            failure: None,
            stdout: None,
            stderr: None,
        })));
    }

    None
}

pub(super) fn parse_libtest_json_line(trimmed: &str) -> Option<CargoStreamLine> {
    let val: Value = serde_json::from_str(trimmed).ok()?;
    if val.get("type").and_then(Value::as_str) != Some("test") {
        return None;
    }
    let event = val.get("event").and_then(Value::as_str)?;
    let name = val.get("name").and_then(Value::as_str)?;

    if event == "started" {
        return Some(CargoStreamLine::TestStarted {
            name: name.to_string(),
        });
    }

    let status = match event {
        "ok" => TestStatus::Passed,
        "failed" => TestStatus::Failed,
        "ignored" => TestStatus::Skipped,
        _ => return None,
    };

    let duration_ms = val
        .get("exec_time")
        .and_then(Value::as_f64)
        .map(|secs| (secs * 1000.0).max(0.0).round() as u64)
        .unwrap_or(0);

    let stdout = val
        .get("stdout")
        .and_then(Value::as_str)
        .map(strip_ansi_codes);

    let failure = if status == TestStatus::Failed {
        Some(parse_rust_failure_block(
            name,
            stdout.as_deref().unwrap_or(""),
        ))
    } else {
        None
    };

    let file_path = failure
        .as_ref()
        .and_then(|f| f.stack_frames.first())
        .map(|sf| sf.file_path.clone());
    let line = failure.as_ref().and_then(|f| f.line);

    Some(CargoStreamLine::TestFinished(Box::new(TestCaseResult {
        test_id: format!("cargo:{name}"),
        full_name: name.to_string(),
        file_path,
        line,
        status,
        duration_ms,
        failure,
        stdout,
        stderr: None,
    })))
}

/// Parses complete `cargo test` output (auto-detecting standard human-readable text or
/// libtest `--format=json` NDJSON lines) including `assertion \`left == right\` failed` diffs.
pub fn parse_cargo_test_output(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let clean = strip_ansi_codes(raw_output);
    let has_libtest_json = clean.lines().any(|line| {
        let t = line.trim();
        t.starts_with('{') && t.contains("\"type\":\"test\"")
            || t.starts_with('{') && t.contains("\"type\": \"test\"")
    });

    if has_libtest_json {
        return Ok(parse_cargo_libtest_json_output(run_id, &clean));
    }

    Ok(parse_cargo_standard_text_output(run_id, &clean))
}

fn parse_cargo_libtest_json_output(run_id: &str, clean: &str) -> ParsedTestRun {
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut total_duration_ms = 0u64;

    for line in clean.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            continue;
        }
        if let Some(CargoStreamLine::TestFinished(case)) = parse_libtest_json_line(trimmed) {
            results.push(*case);
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed)
            && val.get("type").and_then(Value::as_str) == Some("suite")
            && matches!(
                val.get("event").and_then(Value::as_str),
                Some("ok" | "failed")
            )
            && let Some(secs) = val.get("exec_time").and_then(Value::as_f64)
        {
            total_duration_ms =
                total_duration_ms.saturating_add((secs * 1000.0).max(0.0).round() as u64);
        }
    }

    let case_sum: u64 = results.iter().map(|r| r.duration_ms).sum();
    build_parsed_run(
        run_id,
        TestFramework::Cargo,
        results,
        total_duration_ms.max(case_sum),
    )
}

fn parse_cargo_standard_text_output(run_id: &str, clean: &str) -> ParsedTestRun {
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut result_indices: HashMap<String, usize> = HashMap::new();
    let mut failure_blocks: HashMap<String, String> = HashMap::new();
    let mut current_source_file: Option<String> = None;
    let mut total_duration_ms = 0u64;

    let lines: Vec<&str> = clean.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        // Track binary/source header: `Running unittests src/lib.rs (...)` or `Running tests/foo.rs (...)`
        if let Some(rest) = trimmed.strip_prefix("Running ") {
            current_source_file = extract_cargo_running_source(rest);
            i += 1;
            continue;
        }

        // Capture `---- <test_name> stdout ----` blocks inside `failures:` section
        if let Some(rest) = trimmed.strip_prefix("---- ")
            && let Some(test_name) = rest.strip_suffix(" stdout ----")
        {
            let name = test_name.trim().to_string();
            i += 1;
            let mut block_lines: Vec<&str> = Vec::new();
            while i < lines.len() {
                let next_trimmed = lines[i].trim();
                if (next_trimmed.starts_with("---- ") && next_trimmed.ends_with(" stdout ----"))
                    || next_trimmed == "failures:"
                    || next_trimmed.starts_with("test result:")
                    || next_trimmed.starts_with("Running ")
                {
                    break;
                }
                block_lines.push(lines[i]);
                i += 1;
            }
            failure_blocks.insert(name, block_lines.join("\n").trim().to_string());
            continue;
        }

        // Parse summary duration: `test result: FAILED. 2 passed; ...; finished in 0.14s`
        if trimmed.starts_with("test result:") {
            if let Some(ms) = parse_cargo_finished_in_ms(trimmed) {
                total_duration_ms = total_duration_ms.saturating_add(ms);
            }
            i += 1;
            continue;
        }

        // Parse individual test result line: `test foo::bar ... ok`
        if let Some(CargoStreamLine::TestFinished(case)) = parse_cargo_test_line(trimmed) {
            let mut case = *case;
            if case.file_path.is_none() {
                case.file_path = current_source_file.clone();
            }
            let idx = results.len();
            result_indices.insert(case.full_name.clone(), idx);
            results.push(case);
        }

        i += 1;
    }

    // Attach parsed failure details & AssertionDiffs to their corresponding test cases
    for (test_name, block) in failure_blocks {
        let detail = parse_rust_failure_block(&test_name, &block);
        let frame_file = detail.stack_frames.first().map(|sf| sf.file_path.clone());
        let frame_line = detail.line;

        if let Some(&idx) = result_indices.get(&test_name) {
            let case = &mut results[idx];
            if frame_file.is_some() {
                case.file_path = frame_file;
            }
            if frame_line.is_some() {
                case.line = frame_line;
            }
            case.stdout = Some(block);
            case.failure = Some(detail);
        } else {
            results.push(TestCaseResult {
                test_id: format!("cargo:{test_name}"),
                full_name: test_name,
                file_path: frame_file,
                line: frame_line,
                status: TestStatus::Failed,
                duration_ms: 0,
                failure: Some(detail),
                stdout: Some(block),
                stderr: None,
            });
        }
    }

    build_parsed_run(run_id, TestFramework::Cargo, results, total_duration_ms)
}

fn extract_cargo_running_source(rest: &str) -> Option<String> {
    let before_paren = rest.split(" (").next().unwrap_or(rest).trim();
    let candidate = before_paren
        .strip_prefix("unittests ")
        .unwrap_or(before_paren)
        .trim();
    if candidate.ends_with(".rs") {
        Some(normalize_rel_path(candidate))
    } else {
        None
    }
}

fn parse_cargo_finished_in_ms(line: &str) -> Option<u64> {
    let after = line.split("finished in ").nth(1)?;
    let secs_str = after.trim().strip_suffix('s')?;
    let secs = secs_str.parse::<f64>().ok()?;
    Some((secs * 1000.0).max(0.0).round() as u64)
}

/// Parses a Rust panic / assertion failure stdout block into `TestFailureDetail` + `AssertionDiff`.
pub fn parse_rust_failure_block(test_name: &str, block: &str) -> TestFailureDetail {
    let clean = strip_ansi_codes(block);
    let mut stack_frames = Vec::new();
    let mut message_lines: Vec<String> = Vec::new();

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("thread '") && trimmed.contains("panicked at ") {
            if let Some(frame) = parse_rust_panic_frame(trimmed, test_name) {
                stack_frames.push(frame);
            }
            continue;
        }
        if stack_frames.is_empty()
            && let Some((_, loc)) = trimmed.rsplit_once("', ")
            && let Some((file_path, line_num, col_num)) = split_path_line_col(loc.trim())
        {
            stack_frames.push(StackFrame {
                function_name: Some(test_name.to_string()),
                file_path: normalize_rel_path(&file_path),
                line: Some(line_num),
                column: col_num,
                raw: trimmed.to_string(),
            });
        }
        if !trimmed.is_empty()
            && !trimmed.starts_with("note: run with `RUST_BACKTRACE")
            && !trimmed.starts_with("left:")
            && !trimmed.starts_with("right:")
        {
            message_lines.push(trimmed.to_string());
        }
    }

    let diff = extract_rust_assertion_diff(&clean);
    let line = stack_frames.first().and_then(|f| f.line);
    let message = message_lines
        .first()
        .cloned()
        .unwrap_or_else(|| format!("Test `{test_name}` failed"));

    TestFailureDetail {
        message,
        diff,
        stack_frames,
        line,
        raw_trace: if clean.is_empty() { None } else { Some(clean) },
    }
}

fn parse_rust_panic_frame(line: &str, test_name: &str) -> Option<StackFrame> {
    let after_panicked = line.split("panicked at ").nth(1)?;
    // New format (Rust 1.73+): `src/lib.rs:42:9:`
    let loc_candidate = if after_panicked.starts_with('\'') {
        // Older format: `'message', src/lib.rs:42:9`
        after_panicked.rsplit_once("', ")?.1.trim()
    } else {
        after_panicked.trim().trim_end_matches(':')
    };
    let (file_path, line_num, col_num) = split_path_line_col(loc_candidate)?;
    Some(StackFrame {
        function_name: Some(test_name.to_string()),
        file_path: normalize_rel_path(&file_path),
        line: Some(line_num),
        column: col_num,
        raw: line.to_string(),
    })
}

/// Extracts `AssertionDiff { expected, actual, operator }` from Rust `assert_eq!` / `assert_ne!`
/// panic output (`left` -> `actual`, `right` -> `expected`).
pub fn extract_rust_assertion_diff(clean_text: &str) -> Option<AssertionDiff> {
    let operator = if clean_text.contains("left == right") {
        Some("==".to_string())
    } else if clean_text.contains("left != right") {
        Some("!=".to_string())
    } else {
        None
    };

    let lines: Vec<&str> = clean_text.lines().collect();
    let mut left_idx: Option<usize> = None;
    let mut right_idx: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if left_idx.is_none() && trimmed.starts_with("left:") {
            left_idx = Some(idx);
        } else if left_idx.is_some() && right_idx.is_none() && trimmed.starts_with("right:") {
            right_idx = Some(idx);
            break;
        }
    }

    let l_idx = left_idx?;
    let r_idx = right_idx?;

    let mut left_parts: Vec<String> = Vec::new();
    let first_left = lines[l_idx]
        .trim_start()
        .strip_prefix("left:")
        .unwrap_or("")
        .trim();
    if !first_left.is_empty() {
        left_parts.push(first_left.to_string());
    }
    for line in &lines[l_idx + 1..r_idx] {
        left_parts.push((*line).to_string());
    }

    let mut right_parts: Vec<String> = Vec::new();
    let first_right = lines[r_idx]
        .trim_start()
        .strip_prefix("right:")
        .unwrap_or("")
        .trim();
    if !first_right.is_empty() {
        right_parts.push(first_right.to_string());
    }
    for line in &lines[r_idx + 1..] {
        let trimmed = line.trim();
        if trimmed.starts_with("note: run with `RUST_BACKTRACE")
            || trimmed.starts_with("stack backtrace:")
            || trimmed.starts_with("thread '")
        {
            break;
        }
        if trimmed.is_empty() && !right_parts.is_empty() {
            break;
        }
        right_parts.push((*line).to_string());
    }

    let actual = clean_rust_diff_value(&left_parts.join("\n"));
    let expected = clean_rust_diff_value(&right_parts.join("\n"));
    if actual.is_empty() && expected.is_empty() {
        return None;
    }

    Some(AssertionDiff {
        expected,
        actual,
        operator,
    })
}

fn clean_rust_diff_value(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Handle older Rust format `` `10`, `` or `` `20`', src/foo.rs:1:1 ``
    if let Some(pos) = s.find("`', ") {
        s.truncate(pos + 1);
    }
    if let Some(stripped) = s.strip_suffix(',')
        && stripped.starts_with('`')
        && stripped.ends_with('`')
    {
        s = stripped.to_string();
    }
    if s.len() >= 2 && s.starts_with('`') && s.ends_with('`') {
        s = s[1..s.len() - 1].to_string();
    }
    s
}
