use super::{ParsedTestRun, build_parsed_run, strip_ansi_codes};
use crate::models::{
    AssertionDiff, StackFrame, TestCaseResult, TestFailureDetail, TestFramework, TestStatus,
    normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;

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

pub(super) fn extract_js_stack_frames(clean_text: &str) -> Vec<StackFrame> {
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

pub(super) fn split_path_line_col(loc: &str) -> Option<(String, u32, Option<u32>)> {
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
