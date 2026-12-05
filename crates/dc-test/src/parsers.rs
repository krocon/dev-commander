use crate::models::{
    AssertionDiff, FlakyTestEntry, StackFrame, TestCaseResult, TestFailureDetail, TestFramework,
    TestHistoryEntry, TestRunEvent, TestRunSummary, TestStability, TestStatus, normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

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

/// Parses a Vitest JSON reporter output (`vitest run --reporter=json`).
pub fn parse_vitest_json(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    parse_jest_compatible_json(run_id, raw_output, TestFramework::Vitest)
}

/// Parses a Jest JSON reporter output (`jest --json`).
pub fn parse_jest_json(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    parse_jest_compatible_json(run_id, raw_output, TestFramework::Jest)
}

fn parse_jest_compatible_json(
    run_id: &str,
    raw_output: &str,
    framework: TestFramework,
) -> DcResult<ParsedTestRun> {
    let json_slice = extract_json_object_slice(raw_output).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("no JSON object found in {} output", framework.as_str()),
        )
    })?;

    let root: Value = serde_json::from_str(json_slice).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse {} JSON report: {err}", framework.as_str()),
        )
    })?;

    let test_results = root
        .get("testResults")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "JSON test report missing 'testResults' array",
            )
        })?;

    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut total_duration_ms = 0u64;

    for suite in test_results {
        let file_path = suite
            .get("name")
            .and_then(Value::as_str)
            .map(normalize_rel_path);
        let suite_duration = suite
            .get("endTime")
            .and_then(Value::as_u64)
            .zip(suite.get("startTime").and_then(Value::as_u64))
            .map(|(end, start)| end.saturating_sub(start))
            .unwrap_or(0);

        let assertions = suite
            .get("assertionResults")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        if assertions.is_empty() && suite.get("status").and_then(Value::as_str) == Some("failed") {
            let msg = suite
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Test suite failed to execute");
            let failure = parse_js_failure_detail(&[msg.to_string()], None);
            let name = file_path
                .clone()
                .unwrap_or_else(|| "unnamed-suite".to_string());
            results.push(TestCaseResult {
                test_id: format!("suite-error:{name}"),
                full_name: name,
                file_path: file_path.clone(),
                line: failure.line,
                status: TestStatus::Error,
                duration_ms: suite_duration,
                failure: Some(failure),
                stdout: None,
                stderr: None,
            });
            total_duration_ms = total_duration_ms.saturating_add(suite_duration);
            continue;
        }

        let mut suite_case_duration = 0u64;
        for case in assertions {
            let title = case
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("unnamed test");
            let full_name = case
                .get("fullName")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    let mut parts: Vec<&str> = case
                        .get("ancestorTitles")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    parts.push(title);
                    parts.join(" ")
                });

            let status_str = case
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let status = map_js_test_status(status_str);

            let duration_ms = case
                .get("duration")
                .and_then(Value::as_f64)
                .map(|v| v.max(0.0).round() as u64)
                .unwrap_or(0);
            suite_case_duration = suite_case_duration.saturating_add(duration_ms);

            let location_line = case
                .get("location")
                .and_then(|loc| loc.get("line"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());

            let failure_messages: Vec<String> = case
                .get("failureMessages")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();

            let first_failure_detail = case
                .get("failureDetails")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first());

            let failure = if status == TestStatus::Failed || status == TestStatus::Error {
                Some(parse_js_failure_detail(
                    &failure_messages,
                    first_failure_detail,
                ))
            } else {
                None
            };

            let line = location_line.or_else(|| failure.as_ref().and_then(|f| f.line));
            let test_id = match &file_path {
                Some(fp) => format!("test:{fp}:{full_name}"),
                None => format!("test:{full_name}"),
            };

            results.push(TestCaseResult {
                test_id,
                full_name,
                file_path: file_path.clone(),
                line,
                status,
                duration_ms,
                failure,
                stdout: None,
                stderr: None,
            });
        }

        total_duration_ms =
            total_duration_ms.saturating_add(suite_duration.max(suite_case_duration));
    }

    Ok(build_parsed_run(
        run_id,
        framework,
        results,
        total_duration_ms,
    ))
}

/// Parses a Playwright JSON reporter output (`playwright test --reporter=json`).
pub fn parse_playwright_json(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let json_slice = extract_json_object_slice(raw_output).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "no JSON object found in playwright output",
        )
    })?;

    let root: Value = serde_json::from_str(json_slice).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse playwright JSON report: {err}"),
        )
    })?;

    let suites = root
        .get("suites")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "playwright JSON report missing 'suites' array",
            )
        })?;

    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut ancestors: Vec<String> = Vec::new();
    for suite in suites {
        collect_playwright_suite(suite, &mut ancestors, &mut results);
    }

    let total_duration = root
        .get("stats")
        .and_then(|s| s.get("duration"))
        .and_then(Value::as_f64)
        .map(|v| v.max(0.0).round() as u64)
        .unwrap_or_else(|| results.iter().map(|r| r.duration_ms).sum());

    Ok(build_parsed_run(
        run_id,
        TestFramework::Playwright,
        results,
        total_duration,
    ))
}

fn collect_playwright_suite(
    suite: &Value,
    ancestors: &mut Vec<String>,
    out: &mut Vec<TestCaseResult>,
) {
    let title = suite.get("title").and_then(Value::as_str).unwrap_or("");
    let file_path = suite
        .get("file")
        .and_then(Value::as_str)
        .map(normalize_rel_path);
    let pushed = !title.is_empty() && file_path.as_deref() != Some(title);
    if pushed {
        ancestors.push(title.to_string());
    }

    if let Some(specs) = suite.get("specs").and_then(Value::as_array) {
        for spec in specs {
            let spec_title = spec.get("title").and_then(Value::as_str).unwrap_or("test");
            let spec_file = spec
                .get("file")
                .and_then(Value::as_str)
                .map(normalize_rel_path)
                .or_else(|| file_path.clone());
            let spec_line = spec
                .get("line")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());

            let full_name = if ancestors.is_empty() {
                spec_title.to_string()
            } else {
                format!("{} {}", ancestors.join(" "), spec_title)
            };

            let tests = spec
                .get("tests")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for test in tests {
                let last_result = test
                    .get("results")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.last());
                let status_str = last_result
                    .and_then(|r| r.get("status"))
                    .and_then(Value::as_str)
                    .or_else(|| test.get("status").and_then(Value::as_str))
                    .unwrap_or("unknown");
                let status = map_js_test_status(status_str);
                let duration_ms = last_result
                    .and_then(|r| r.get("duration"))
                    .and_then(Value::as_f64)
                    .map(|v| v.max(0.0).round() as u64)
                    .unwrap_or(0);

                let failure = if status == TestStatus::Failed || status == TestStatus::Error {
                    let msg = last_result
                        .and_then(|r| r.get("error"))
                        .and_then(|e| {
                            e.get("stack")
                                .and_then(Value::as_str)
                                .or_else(|| e.get("message").and_then(Value::as_str))
                        })
                        .unwrap_or("Playwright test failed");
                    Some(parse_js_failure_detail(&[msg.to_string()], None))
                } else {
                    None
                };

                let test_id = match &spec_file {
                    Some(fp) => format!("test:{fp}:{full_name}"),
                    None => format!("test:{full_name}"),
                };

                out.push(TestCaseResult {
                    test_id,
                    full_name: full_name.clone(),
                    file_path: spec_file.clone(),
                    line: spec_line.or_else(|| failure.as_ref().and_then(|f| f.line)),
                    status,
                    duration_ms,
                    failure,
                    stdout: None,
                    stderr: None,
                });
            }
        }
    }

    if let Some(children) = suite.get("suites").and_then(Value::as_array) {
        for child in children {
            collect_playwright_suite(child, ancestors, out);
        }
    }

    if pushed {
        let _ = ancestors.pop();
    }
}

fn map_js_test_status(status: &str) -> TestStatus {
    match status.to_ascii_lowercase().as_str() {
        "passed" | "expected" | "ok" => TestStatus::Passed,
        "failed" | "unexpected" | "timedout" | "interrupted" => TestStatus::Failed,
        "pending" | "skipped" | "todo" | "disabled" | "ignored" => TestStatus::Skipped,
        _ => TestStatus::Error,
    }
}

fn extract_json_object_slice(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Some(trimmed);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end >= start {
        Some(&trimmed[start..=end])
    } else {
        None
    }
}

fn parse_js_failure_detail(
    failure_messages: &[String],
    structured_detail: Option<&Value>,
) -> TestFailureDetail {
    let raw_joined = failure_messages.join("\n\n");
    let clean = strip_ansi_codes(&raw_joined);

    let structured_diff = structured_detail.and_then(|detail| {
        let expected = detail.get("expected").map(json_value_to_display_string)?;
        let actual = detail.get("actual").map(json_value_to_display_string)?;
        let operator = detail
            .get("operator")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        Some(AssertionDiff {
            expected,
            actual,
            operator,
        })
    });

    let diff = structured_diff.or_else(|| extract_js_assertion_diff(&clean));
    let stack_frames = extract_js_stack_frames(&clean);
    let first_line = stack_frames.first().and_then(|frame| frame.line);

    let message = structured_detail
        .and_then(|d| d.get("message"))
        .and_then(Value::as_str)
        .map(strip_ansi_codes)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            clean
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| "Test assertion failed".to_string());

    TestFailureDetail {
        message,
        diff,
        stack_frames,
        line: first_line,
        raw_trace: if clean.is_empty() { None } else { Some(clean) },
    }
}

fn json_value_to_display_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// Extracts `AssertionDiff` from Vitest/Jest/Chai failure text (ANSI already stripped).
pub fn extract_js_assertion_diff(clean_text: &str) -> Option<AssertionDiff> {
    // 1. Explicit `Expected:` and `Received:` / `Actual:` lines (Jest / Vitest)
    let mut expected_lines: Vec<String> = Vec::new();
    let mut actual_lines: Vec<String> = Vec::new();
    let mut mode: Option<&str> = None;

    for raw_line in clean_text.lines() {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("Expected:") {
            mode = Some("expected");
            let val = rest.trim();
            if !val.is_empty() {
                expected_lines.push(val.to_string());
            }
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Received:")
            .or_else(|| trimmed.strip_prefix("Actual:"))
        {
            mode = Some("actual");
            let val = rest.trim();
            if !val.is_empty() {
                actual_lines.push(val.to_string());
            }
            continue;
        }
        if trimmed.is_empty()
            || trimmed.starts_with("at ")
            || trimmed.starts_with("\u{276f} ")
            || trimmed.starts_with("> ")
            || trimmed.starts_with("Number of calls:")
        {
            mode = None;
            continue;
        }
        match mode {
            Some("expected") => expected_lines.push(raw_line.trim_end().to_string()),
            Some("actual") => actual_lines.push(raw_line.trim_end().to_string()),
            _ => {}
        }
    }

    if !expected_lines.is_empty() && !actual_lines.is_empty() {
        return Some(AssertionDiff {
            expected: expected_lines.join("\n"),
            actual: actual_lines.join("\n"),
            operator: Some("toEqual".to_string()),
        });
    }

    // 2. Unified diff block (`- Expected` / `+ Received`) used by Vitest and Jest
    let mut saw_diff_header = false;
    let mut diff_expected: Vec<String> = Vec::new();
    let mut diff_actual: Vec<String> = Vec::new();
    for raw_line in clean_text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("- Expected") {
            saw_diff_header = true;
            continue;
        }
        if saw_diff_header && trimmed.starts_with("+ Received") {
            continue;
        }
        if saw_diff_header {
            if trimmed.starts_with("at ") || trimmed.starts_with("\u{276f} ") {
                break;
            }
            if let Some(rest) = raw_line.strip_prefix("- ") {
                diff_expected.push(rest.to_string());
            } else if let Some(rest) = raw_line.strip_prefix("+ ") {
                diff_actual.push(rest.to_string());
            }
        }
    }
    if !diff_expected.is_empty() && !diff_actual.is_empty() {
        return Some(AssertionDiff {
            expected: diff_expected.join("\n"),
            actual: diff_actual.join("\n"),
            operator: Some("diff".to_string()),
        });
    }

    // 3. Chai / Vitest single-line `expected <actual> to ... equal/be <expected>`
    for line in clean_text.lines() {
        let trimmed = line.trim();
        let body = trimmed
            .strip_prefix("AssertionError:")
            .map(str::trim)
            .unwrap_or(trimmed);
        let Some(after_expected) = body.strip_prefix("expected ") else {
            continue;
        };
        for needle in [
            " to deeply equal ",
            " to strictly equal ",
            " to equal ",
            " to eql ",
            " to be ",
        ] {
            if let Some((actual_part, expected_part)) = after_expected.split_once(needle) {
                let expected_clean = expected_part
                    .split(" // ")
                    .next()
                    .unwrap_or(expected_part)
                    .trim();
                let actual_clean = actual_part.trim();
                if !actual_clean.is_empty() && !expected_clean.is_empty() {
                    return Some(AssertionDiff {
                        expected: expected_clean.to_string(),
                        actual: actual_clean.to_string(),
                        operator: Some(needle.trim().to_string()),
                    });
                }
            }
        }
    }

    None
}

fn extract_js_stack_frames(clean_text: &str) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in clean_text.lines() {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("at ") {
            if let Some(frame) = parse_js_at_frame(trimmed, rest) {
                frames.push(frame);
            }
        } else if let Some(rest) = trimmed.strip_prefix("\u{276f} ")
            && let Some(frame) = parse_js_at_frame(trimmed, rest)
        {
            frames.push(frame);
        }
    }
    frames
}

fn parse_js_at_frame(raw: &str, body: &str) -> Option<StackFrame> {
    let (function_name, location) = if let Some(open_paren) = body.rfind('(')
        && body.ends_with(')')
    {
        let fn_name = body[..open_paren].trim();
        let loc = &body[open_paren + 1..body.len() - 1];
        (
            if fn_name.is_empty() {
                None
            } else {
                Some(fn_name.to_string())
            },
            loc.trim(),
        )
    } else {
        (None, body.trim())
    };

    let loc = location
        .strip_prefix("file:///")
        .map(|s| {
            if s.as_bytes().get(1) == Some(&b':') {
                s.to_string()
            } else {
                format!("/{s}")
            }
        })
        .unwrap_or_else(|| location.to_string());

    let (file_path, line, column) = split_path_line_col(&loc)?;
    Some(StackFrame {
        function_name,
        file_path: normalize_rel_path(&file_path),
        line: Some(line),
        column,
        raw: raw.to_string(),
    })
}

fn split_path_line_col(loc: &str) -> Option<(String, u32, Option<u32>)> {
    // Handles Unix `/a/b.ts:10:5`, Windows `C:\a\b.ts:10:5`, and `/a/b.ts:10`.
    let (before_last, last_part) = loc.rsplit_once(':')?;
    let last_num = last_part.parse::<u32>().ok()?;
    if let Some((path_part, mid_part)) = before_last.rsplit_once(':')
        && let Ok(line_num) = mid_part.parse::<u32>()
        && !path_part.is_empty()
    {
        return Some((path_part.to_string(), line_num, Some(last_num)));
    }
    if before_last.is_empty() {
        return None;
    }
    Some((before_last.to_string(), last_num, None))
}

// ---------------------------------------------------------------------------
// Rust `cargo test` Parser (Standard Text + Libtest NDJSON)
// ---------------------------------------------------------------------------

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

fn parse_libtest_json_line(trimmed: &str) -> Option<CargoStreamLine> {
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

fn build_parsed_run(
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

// ---------------------------------------------------------------------------
// Test History & Flaky / Regression Detection
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Node.js Built-In Test Runner (`node --test`) Parser (TAP v13 + Spec)
// ---------------------------------------------------------------------------

/// Attempts to parse a single streaming line from `node --test` (TAP v13 or spec output).
pub fn parse_node_test_line(line: &str) -> Option<TestCaseResult> {
    let clean = strip_ansi_codes(line);
    let trimmed = clean.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("TAP version")
        || trimmed.starts_with("1..")
        || trimmed.starts_with('#')
    {
        return None;
    }

    // TAP v13: `ok 1 - adds numbers` / `not ok 2 - fails # SKIP reason`
    let (passed, rest) = if let Some(r) = trimmed.strip_prefix("ok ") {
        (true, r.trim_start())
    } else if let Some(r) = trimmed.strip_prefix("not ok ") {
        (false, r.trim_start())
    } else if let Some(r) = trimmed
        .strip_prefix('\u{2714}')
        .or_else(|| trimmed.strip_prefix('\u{2713}'))
    {
        return parse_node_spec_line(r.trim(), TestStatus::Passed);
    } else if let Some(r) = trimmed
        .strip_prefix('\u{2716}')
        .or_else(|| trimmed.strip_prefix('\u{2717}'))
    {
        return parse_node_spec_line(r.trim(), TestStatus::Failed);
    } else {
        let r = trimmed.strip_prefix('\u{25CB}')?;
        return parse_node_spec_line(r.trim(), TestStatus::Skipped);
    };

    // Strip leading test index number (`1 - title` or `1 title`)
    let after_num = rest
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start();
    let desc_raw = after_num.strip_prefix('-').unwrap_or(after_num).trim();
    let (name_part, directive) = match desc_raw.split_once('#') {
        Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim().to_ascii_uppercase())),
        None => (desc_raw, None),
    };
    if name_part.is_empty() {
        return None;
    }

    let status = if let Some(ref dir) = directive
        && (dir.starts_with("SKIP") || dir.starts_with("TODO"))
    {
        TestStatus::Skipped
    } else if passed {
        TestStatus::Passed
    } else {
        TestStatus::Failed
    };

    let failure = if status == TestStatus::Failed {
        Some(TestFailureDetail {
            message: format!("Test '{name_part}' failed"),
            diff: None,
            stack_frames: Vec::new(),
            line: None,
            raw_trace: None,
        })
    } else {
        None
    };

    Some(TestCaseResult {
        test_id: format!("node:{name_part}"),
        full_name: name_part.to_string(),
        file_path: None,
        line: None,
        status,
        duration_ms: 0,
        failure,
        stdout: None,
        stderr: None,
    })
}

fn parse_node_spec_line(rest: &str, status: TestStatus) -> Option<TestCaseResult> {
    if rest.is_empty() {
        return None;
    }
    let (name_part, duration_ms) = if let Some(open) = rest.rfind('(')
        && rest.ends_with("ms)")
    {
        let dur_str = rest[open + 1..rest.len() - 3].trim();
        let dur = dur_str
            .parse::<f64>()
            .map(|ms| ms.max(0.0).round() as u64)
            .unwrap_or(0);
        (rest[..open].trim(), dur)
    } else {
        (rest, 0)
    };
    if name_part.is_empty() {
        return None;
    }
    Some(TestCaseResult {
        test_id: format!("node:{name_part}"),
        full_name: name_part.to_string(),
        file_path: None,
        line: None,
        status,
        duration_ms,
        failure: if status == TestStatus::Failed {
            Some(TestFailureDetail {
                message: format!("Test '{name_part}' failed"),
                diff: None,
                stack_frames: Vec::new(),
                line: None,
                raw_trace: None,
            })
        } else {
            None
        },
        stdout: None,
        stderr: None,
    })
}

/// Parses complete `node --test` output (TAP v13 with YAML diagnostic blocks or spec reporter).
pub fn parse_node_test_output(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let clean = strip_ansi_codes(raw_output);
    let lines: Vec<&str> = clean.lines().collect();
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut subtest_stack: Vec<(usize, String)> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let indent = line.len().saturating_sub(line.trim_start().len());
        let trimmed = line.trim();

        if let Some(sub) = trimmed.strip_prefix("# Subtest:") {
            let title = sub.trim().to_string();
            while subtest_stack.last().is_some_and(|(ind, _)| *ind >= indent) {
                subtest_stack.pop();
            }
            subtest_stack.push((indent, title));
            i += 1;
            continue;
        }

        if let Some(mut case) = parse_node_test_line(line) {
            // Skip parent summary line when its nested subtests were already recorded.
            while subtest_stack.last().is_some_and(|(ind, _)| *ind > indent) {
                subtest_stack.pop();
            }
            let prefix_parts: Vec<&str> = subtest_stack
                .iter()
                .filter(|(ind, name)| *ind < indent && name != &case.full_name)
                .map(|(_, name)| name.as_str())
                .collect();
            if !prefix_parts.is_empty() {
                case.full_name = format!("{} > {}", prefix_parts.join(" > "), case.full_name);
                case.test_id = format!("node:{}", case.full_name);
            }

            // Parse optional TAP YAML block (`---` ... `...`) immediately following the result.
            let mut j = i + 1;
            if j < lines.len() && lines[j].trim() == "---" {
                j += 1;
                let mut err_msg: Option<String> = None;
                let mut actual: Option<String> = None;
                let mut expected: Option<String> = None;
                let mut operator: Option<String> = None;
                let mut stack_lines: Vec<String> = Vec::new();
                let mut in_stack = false;
                let mut diag_raw = String::new();

                while j < lines.len() && lines[j].trim() != "..." {
                    let yline = lines[j];
                    let yt = yline.trim();
                    diag_raw.push_str(yline);
                    diag_raw.push('\n');

                    if in_stack {
                        if yt.contains(':') && !yt.starts_with("at ") && !yt.starts_with('|') {
                            in_stack = false;
                        } else {
                            stack_lines.push(yt.to_string());
                            j += 1;
                            continue;
                        }
                    }

                    if let Some(v) = yt.strip_prefix("duration_ms:") {
                        if let Ok(ms) = v.trim().parse::<f64>() {
                            case.duration_ms = ms.max(0.0).round() as u64;
                        }
                    } else if let Some(v) = yt.strip_prefix("error:") {
                        let cleaned = v.trim().trim_matches('\'').trim_matches('"').to_string();
                        if !cleaned.is_empty() {
                            err_msg = Some(cleaned);
                        }
                    } else if let Some(v) = yt.strip_prefix("actual:") {
                        actual = Some(v.trim().trim_matches('\'').trim_matches('"').to_string());
                    } else if let Some(v) = yt.strip_prefix("expected:") {
                        expected = Some(v.trim().trim_matches('\'').trim_matches('"').to_string());
                    } else if let Some(v) = yt.strip_prefix("operator:") {
                        operator = Some(v.trim().trim_matches('\'').trim_matches('"').to_string());
                    } else if let Some(v) = yt.strip_prefix("stack:") {
                        let rest = v.trim();
                        if rest == "|-" || rest == "|" || rest.is_empty() {
                            in_stack = true;
                        } else {
                            stack_lines.push(rest.trim_matches('\'').trim_matches('"').to_string());
                        }
                    }
                    j += 1;
                }
                if j < lines.len() && lines[j].trim() == "..." {
                    j += 1;
                }

                if case.status == TestStatus::Failed {
                    let frames = extract_js_stack_frames(&stack_lines.join("\n"));
                    let first_frame = frames.first();
                    if let Some(frame) = first_frame {
                        case.file_path = Some(frame.file_path.clone());
                        case.line = frame.line;
                    }
                    let diff = match (expected, actual) {
                        (Some(exp), Some(act)) => Some(AssertionDiff {
                            expected: exp,
                            actual: act,
                            operator,
                        }),
                        _ => None,
                    };
                    case.failure = Some(TestFailureDetail {
                        message: err_msg
                            .unwrap_or_else(|| format!("Test '{}' failed", case.full_name)),
                        diff,
                        line: first_frame.and_then(|f| f.line),
                        stack_frames: frames,
                        raw_trace: if diag_raw.trim().is_empty() {
                            None
                        } else {
                            Some(diag_raw.trim().to_string())
                        },
                    });
                }
                i = j;
            } else {
                i += 1;
            }

            // Avoid duplicating a parent suite summary line when child subtests already exist.
            let is_parent_summary = results.iter().any(|existing| {
                existing
                    .full_name
                    .starts_with(&format!("{} > ", case.full_name))
            });
            if !is_parent_summary {
                results.push(case);
            }
            continue;
        }

        i += 1;
    }

    if results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no node --test results found in output",
        ));
    }

    Ok(build_parsed_run(run_id, TestFramework::Node, results, 0))
}

// ---------------------------------------------------------------------------
// Cargo Nextest (`cargo nextest run`) Parser
// ---------------------------------------------------------------------------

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
