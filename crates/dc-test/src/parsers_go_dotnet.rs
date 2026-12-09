//! Test output parsers for Go (`go test -json` streaming + full, subtests, benchmarks)
//! and .NET (`dotnet test --logger trx` XML + C# stack frames & xUnit/NUnit diffs).

use crate::models::{
    AssertionDiff, StackFrame, TestCaseResult, TestFailureDetail, TestFramework, TestStatus,
    normalize_rel_path,
};
use crate::parsers::{ParsedTestRun, strip_ansi_codes};
use crate::parsers_ext::build_parsed_run_ext;
use crate::registry::StreamLineEvent;
use crate::xml_util::{XmlNode, parse_xml_elements};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

// ---------------------------------------------------------------------------
// Go `go test -json` Streaming & Full Parser (Tests, Subtests & Benchmarks)
// ---------------------------------------------------------------------------

/// Parses a single `go test -json` NDJSON line for real-time streaming events.
pub fn parse_go_test_json_line(line: &str) -> Option<StreamLineEvent> {
    parse_go_test_json_line_with_module(line, None)
}

/// Parses a single `go test -json` NDJSON line with optional `go.mod` module prefix so streaming
/// `test_id` values (`go:{pkg_rel}:{test_name}`) match batch `parse_go_test_json_output` 1:1.
pub fn parse_go_test_json_line_with_module(
    line: &str,
    go_module: Option<&str>,
) -> Option<StreamLineEvent> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let action = val.get("Action").and_then(Value::as_str)?;
    let test_name = val.get("Test").and_then(Value::as_str)?;
    if test_name.is_empty() {
        return None;
    }
    let pkg = val.get("Package").and_then(Value::as_str).unwrap_or("");
    let pkg_rel = go_pkg_rel_dir(pkg, go_module);
    let test_id = format!("go:{pkg_rel}:{test_name}");

    match action {
        "run" => Some(StreamLineEvent::TestStarted {
            test_id,
            full_name: test_name.to_string(),
            file_path: None,
            line: None,
        }),
        "pass" | "fail" | "skip" => {
            let status = match action {
                "pass" => TestStatus::Passed,
                "fail" => TestStatus::Failed,
                _ => TestStatus::Skipped,
            };
            let duration_ms = val
                .get("Elapsed")
                .and_then(Value::as_f64)
                .map(|s| (s * 1000.0).max(0.0).round() as u64)
                .unwrap_or(0);
            Some(StreamLineEvent::TestFinished(Box::new(TestCaseResult {
                test_id,
                full_name: test_name.to_string(),
                file_path: None,
                line: None,
                status,
                duration_ms,
                failure: None,
                stdout: None,
                stderr: None,
            })))
        }
        _ => None,
    }
}

/// Parses complete `go test -json` NDJSON output including nested subtests (`TestA/sub`),
/// benchmarks (`BenchmarkX`), build errors, file:line stackframes, and Expected/Actual diffs.
pub fn parse_go_test_json_output(
    run_id: &str,
    raw_output: &str,
    workspace_root: Option<&Path>,
) -> DcResult<ParsedTestRun> {
    let go_module = workspace_root.and_then(crate::coverage_ext::read_go_module_path);

    #[derive(Default)]
    struct GoCaseAcc {
        pkg: String,
        test_name: String,
        status: Option<TestStatus>,
        duration_ms: u64,
        output: String,
    }

    let mut cases: BTreeMap<(String, String), GoCaseAcc> = BTreeMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    let mut pkg_outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut pkg_failed: Vec<(String, u64)> = Vec::new();
    let mut saw_json = false;
    let mut total_elapsed_ms = 0u64;

    for raw_line in raw_output.lines() {
        let trimmed = raw_line.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(action) = val.get("Action").and_then(Value::as_str) else {
            continue;
        };
        saw_json = true;
        let pkg = val
            .get("Package")
            .and_then(Value::as_str)
            .or_else(|| val.get("ImportPath").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();

        if let Some(test_name) = val
            .get("Test")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let key = (pkg.clone(), test_name.to_string());
            let entry = cases.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                GoCaseAcc {
                    pkg: pkg.clone(),
                    test_name: test_name.to_string(),
                    ..Default::default()
                }
            });
            match action {
                "output" => {
                    if let Some(out) = val.get("Output").and_then(Value::as_str) {
                        entry.output.push_str(&strip_ansi_codes(out));
                    }
                }
                "pass" => {
                    entry.status = Some(TestStatus::Passed);
                    if let Some(el) = val.get("Elapsed").and_then(Value::as_f64) {
                        entry.duration_ms = (el * 1000.0).max(0.0).round() as u64;
                    }
                }
                "fail" => {
                    entry.status = Some(TestStatus::Failed);
                    if let Some(el) = val.get("Elapsed").and_then(Value::as_f64) {
                        entry.duration_ms = (el * 1000.0).max(0.0).round() as u64;
                    }
                }
                "skip" => {
                    entry.status = Some(TestStatus::Skipped);
                    if let Some(el) = val.get("Elapsed").and_then(Value::as_f64) {
                        entry.duration_ms = (el * 1000.0).max(0.0).round() as u64;
                    }
                }
                _ => {}
            }
        } else {
            // Package-level event (build-output, bench line, package pass/fail).
            match action {
                "output" | "build-output" => {
                    if let Some(out) = val.get("Output").and_then(Value::as_str) {
                        let clean_out = strip_ansi_codes(out);
                        // Capture benchmark result line (`BenchmarkAdd-8 1000000 112.5 ns/op`)
                        if let Some(bench_name) = parse_go_benchmark_output_line(&clean_out) {
                            let key = (pkg.clone(), bench_name.clone());
                            let entry = cases.entry(key.clone()).or_insert_with(|| {
                                order.push(key.clone());
                                GoCaseAcc {
                                    pkg: pkg.clone(),
                                    test_name: bench_name,
                                    status: Some(TestStatus::Passed),
                                    ..Default::default()
                                }
                            });
                            entry.status.get_or_insert(TestStatus::Passed);
                            entry.output.push_str(&clean_out);
                        }
                        pkg_outputs
                            .entry(pkg.clone())
                            .or_default()
                            .push_str(&clean_out);
                    }
                }
                "pass" | "fail" | "build-fail" => {
                    let el_ms = val
                        .get("Elapsed")
                        .and_then(Value::as_f64)
                        .map(|s| (s * 1000.0).max(0.0).round() as u64)
                        .unwrap_or(0);
                    total_elapsed_ms = total_elapsed_ms.saturating_add(el_ms);
                    if action == "fail" || action == "build-fail" {
                        pkg_failed.push((pkg, el_ms));
                    }
                }
                _ => {}
            }
        }
    }

    if !saw_json {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no go test -json events found in output",
        ));
    }

    // Identify parent tests that spawned subtests (`Parent/sub`) so we don't double-count
    // container failures when a subtest already failed (keep parent only if it failed on its own
    // while every subtest passed).
    let mut subtest_failures: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    for ((pkg, name), acc) in &cases {
        if let Some((parent, _)) = name.rsplit_once('/') {
            let mut cur = parent;
            loop {
                let entry = subtest_failures
                    .entry((pkg.clone(), cur.to_string()))
                    .or_insert((0, 0));
                entry.0 += 1;
                if matches!(acc.status, Some(TestStatus::Failed | TestStatus::Error)) {
                    entry.1 += 1;
                }
                match cur.rsplit_once('/') {
                    Some((grand, _)) => cur = grand,
                    None => break,
                }
            }
        }
    }

    let mut results = Vec::new();
    for key in order {
        let Some(acc) = cases.remove(&key) else {
            continue;
        };
        let status = acc.status.unwrap_or(TestStatus::Passed);
        if let Some(&(sub_total, sub_failed)) = subtest_failures.get(&key)
            && sub_total > 0
            && (status == TestStatus::Passed || sub_failed > 0)
        {
            continue;
        }
        let pkg_rel = go_pkg_rel_dir(&acc.pkg, go_module.as_deref());
        let failure = if matches!(status, TestStatus::Failed | TestStatus::Error) {
            Some(build_go_failure_detail(&acc.output, &pkg_rel))
        } else {
            None
        };
        let file_path = failure
            .as_ref()
            .and_then(|f| f.stack_frames.first())
            .map(|sf| sf.file_path.clone());
        let line = failure.as_ref().and_then(|f| f.line);
        let test_id = format!("go:{pkg_rel}:{}", acc.test_name);

        results.push(TestCaseResult {
            test_id,
            full_name: acc.test_name,
            file_path,
            line,
            status,
            duration_ms: acc.duration_ms,
            failure,
            stdout: if acc.output.trim().is_empty() {
                None
            } else {
                Some(acc.output)
            },
            stderr: None,
        });
    }

    // If a package failed to build and produced no individual test cases, record a build error case.
    for (pkg, el_ms) in pkg_failed {
        let pkg_rel = go_pkg_rel_dir(&pkg, go_module.as_deref());
        let has_pkg_case = results
            .iter()
            .any(|r| r.test_id.starts_with(&format!("go:{pkg_rel}:")));
        if !has_pkg_case {
            let out = pkg_outputs.get(&pkg).cloned().unwrap_or_default();
            let detail = build_go_failure_detail(&out, &pkg_rel);
            results.push(TestCaseResult {
                test_id: format!("go-build-error:{pkg_rel}"),
                full_name: format!("build {pkg}"),
                file_path: detail.stack_frames.first().map(|f| f.file_path.clone()),
                line: detail.line,
                status: TestStatus::Error,
                duration_ms: el_ms,
                failure: Some(detail),
                stdout: if out.is_empty() { None } else { Some(out) },
                stderr: None,
            });
        }
    }

    let case_sum: u64 = results.iter().map(|r| r.duration_ms).sum();
    Ok(build_parsed_run_ext(
        run_id,
        TestFramework::GoTest,
        results,
        total_elapsed_ms.max(case_sum),
    ))
}

fn go_pkg_rel_dir(pkg: &str, go_module: Option<&str>) -> String {
    if let Some(module) = go_module {
        if pkg == module {
            return ".".to_string();
        }
        let prefix = format!("{}/", module.trim_end_matches('/'));
        if let Some(rest) = pkg.strip_prefix(&prefix) {
            return normalize_rel_path(rest);
        }
    }
    if pkg.is_empty() {
        ".".to_string()
    } else {
        normalize_rel_path(pkg)
    }
}

fn parse_go_benchmark_output_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("Benchmark") {
        return None;
    }
    let first = trimmed.split_whitespace().next()?;
    if !trimmed.contains("ns/op") && !trimmed.contains("B/op") {
        return None;
    }
    // Strip `-8` GOMAXPROCS suffix if numeric
    if let Some((base, suffix)) = first.rsplit_once('-')
        && suffix.chars().all(|c| c.is_ascii_digit())
    {
        return Some(base.to_string());
    }
    Some(first.to_string())
}

fn build_go_failure_detail(output: &str, pkg_rel: &str) -> TestFailureDetail {
    let stack_frames = extract_go_stack_frames(output, pkg_rel);
    let diff = extract_go_assertion_diff(output);
    let line = stack_frames.first().and_then(|f| f.line);
    let message = output
        .lines()
        .map(str::trim)
        .find(|l| {
            !l.is_empty()
                && !l.starts_with("=== RUN")
                && !l.starts_with("--- FAIL")
                && !l.starts_with("=== PAUSE")
                && !l.starts_with("=== CONT")
        })
        .unwrap_or("Go test failed")
        .to_string();

    TestFailureDetail {
        message,
        diff,
        stack_frames,
        line,
        raw_trace: if output.trim().is_empty() {
            None
        } else {
            Some(output.trim().to_string())
        },
    }
}

// ---------------------------------------------------------------------------
// .NET TRX XML Parser (dotnet test --logger trx)
// ---------------------------------------------------------------------------

/// Parses a .NET VSTest `.trx` XML report produced by `dotnet test --logger trx`.
pub fn parse_dotnet_trx_xml(run_id: &str, raw_xml: &str) -> DcResult<ParsedTestRun> {
    let roots = parse_xml_elements(raw_xml);
    let mut unit_results: Vec<&XmlNode> = Vec::new();
    for root in &roots {
        root.collect_named("UnitTestResult", &mut unit_results);
    }
    if unit_results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "TRX XML did not contain any <UnitTestResult> elements",
        ));
    }

    let mut results = Vec::with_capacity(unit_results.len());
    let mut total_duration_ms = 0u64;

    for node in unit_results {
        let name = node.attr("testName").unwrap_or("unnamed").trim();
        let outcome = node.attr("outcome").unwrap_or("Failed");
        let status = match outcome {
            "Passed" => TestStatus::Passed,
            "Failed" => TestStatus::Failed,
            "NotExecuted" | "Skipped" | "Ignored" => TestStatus::Skipped,
            _ => TestStatus::Error,
        };
        let duration_ms = node
            .attr("duration")
            .and_then(parse_trx_duration_ms)
            .unwrap_or(0);
        total_duration_ms = total_duration_ms.saturating_add(duration_ms);

        let output_node = node.child("Output");
        let stdout = output_node
            .and_then(|o| o.child("StdOut"))
            .map(|n| strip_ansi_codes(n.all_text().trim()))
            .filter(|s| !s.is_empty());
        let failure = if matches!(status, TestStatus::Failed | TestStatus::Error) {
            let err_info = output_node.and_then(|o| o.child("ErrorInfo"));
            let msg = err_info
                .and_then(|e| e.child("Message"))
                .map(|n| strip_ansi_codes(n.all_text().trim()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "dotnet test failed".to_string());
            let trace = err_info
                .and_then(|e| e.child("StackTrace"))
                .map(|n| strip_ansi_codes(n.all_text().trim()))
                .filter(|s| !s.is_empty());
            let combined = match &trace {
                Some(t) => format!("{msg}\n{t}"),
                None => msg.clone(),
            };
            let frames = extract_csharp_stack_frames(&combined);
            let diff = extract_csharp_assertion_diff(&combined);
            let line = frames.first().and_then(|f| f.line);
            Some(TestFailureDetail {
                message: msg,
                diff,
                stack_frames: frames,
                line,
                raw_trace: Some(combined),
            })
        } else {
            None
        };

        let file_path = failure
            .as_ref()
            .and_then(|f| f.stack_frames.first())
            .map(|sf| sf.file_path.clone());
        let line = failure.as_ref().and_then(|f| f.line);

        results.push(TestCaseResult {
            test_id: format!("dotnet:{name}"),
            full_name: name.to_string(),
            file_path,
            line,
            status,
            duration_ms,
            failure,
            stdout,
            stderr: None,
        });
    }

    Ok(build_parsed_run_ext(
        run_id,
        TestFramework::Dotnet,
        results,
        total_duration_ms,
    ))
}

fn parse_trx_duration_ms(raw: &str) -> Option<u64> {
    // Format: `00:00:00.0123456`
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours = parts[0].parse::<f64>().ok()?;
    let mins = parts[1].parse::<f64>().ok()?;
    let secs = parts[2].parse::<f64>().ok()?;
    Some(
        ((hours * 3600.0 + mins * 60.0 + secs) * 1000.0)
            .max(0.0)
            .round() as u64,
    )
}

/// Extracts Go failure file:line locations (`calc_test.go:18: ...` or `Error Trace: /path/calc_test.go:18`).
pub fn extract_go_stack_frames(output: &str, pkg_rel: &str) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        // testify `Error Trace: /path/to/calc_test.go:18`
        if let Some(rest) = trimmed.strip_prefix("Error Trace:")
            && let Some((file_part, line_part)) = rest.trim().rsplit_once(':')
            && let Ok(line_num) = line_part.trim().parse::<u32>()
        {
            frames.push(StackFrame {
                function_name: None,
                file_path: normalize_rel_path(file_part.trim()),
                line: Some(line_num),
                column: None,
                raw: trimmed.to_string(),
            });
            continue;
        }

        // Standard `testing`: `calc_test.go:18: got 4, want 5`
        if let Some((file_part, rest)) = trimmed.split_once(':')
            && file_part.ends_with(".go")
            && !file_part.contains(' ')
            && let Some((line_part, _)) = rest.split_once(':')
            && let Ok(line_num) = line_part.trim().parse::<u32>()
        {
            let full_path = if file_part.contains('/') || pkg_rel == "." || pkg_rel.is_empty() {
                normalize_rel_path(file_part)
            } else {
                normalize_rel_path(&format!("{pkg_rel}/{file_part}"))
            };
            frames.push(StackFrame {
                function_name: None,
                file_path: full_path,
                line: Some(line_num),
                column: None,
                raw: trimmed.to_string(),
            });
        }
    }
    frames
}

/// Extracts Go Expected/Actual diffs (`got X, want Y`, `want X, got Y`, testify `expected:/actual:`).
pub fn extract_go_assertion_diff(output: &str) -> Option<AssertionDiff> {
    let mut expected: Option<String> = None;
    let mut actual: Option<String> = None;

    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        // testify multi-line: `expected: 5` / `actual  : 4`
        if let Some(rest) = trimmed.strip_prefix("expected:") {
            expected = Some(rest.trim().to_string());
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("actual:")
            .or_else(|| trimmed.strip_prefix("actual  :"))
            .or_else(|| trimmed.strip_prefix("actual :"))
        {
            actual = Some(rest.trim().to_string());
            continue;
        }

        // Idiomatic Go: `got 4, want 5` or `got = 4, want = 5`
        if let Some(got_idx) = trimmed.find("got ")
            && let Some(want_idx) = trimmed[got_idx..].find("want ")
        {
            let got_part = trimmed[got_idx + 4..got_idx + want_idx]
                .trim()
                .trim_end_matches([',', ';'])
                .trim_start_matches('=')
                .trim();
            let want_part = trimmed[got_idx + want_idx + 5..]
                .trim()
                .trim_start_matches('=')
                .trim();
            if !got_part.is_empty() && !want_part.is_empty() {
                return Some(AssertionDiff {
                    expected: want_part.to_string(),
                    actual: got_part.to_string(),
                    operator: Some("==".to_string()),
                });
            }
        }
    }

    if let (Some(exp), Some(act)) = (expected, actual) {
        return Some(AssertionDiff {
            expected: exp,
            actual: act,
            operator: Some("==".to_string()),
        });
    }
    None
}

fn extract_csharp_assertion_diff(clean: &str) -> Option<AssertionDiff> {
    let mut expected: Option<String> = None;
    let mut actual: Option<String> = None;
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("Expected:") {
            expected = Some(rest.trim().to_string());
        } else if let Some(rest) = trimmed
            .strip_prefix("Actual:")
            .or_else(|| trimmed.strip_prefix("But was:"))
        {
            actual = Some(rest.trim().to_string());
        }
    }
    match (expected, actual) {
        (Some(e), Some(a)) if !e.is_empty() && !a.is_empty() => Some(AssertionDiff {
            expected: e,
            actual: a,
            operator: Some("Equal".to_string()),
        }),
        _ => None,
    }
}

fn extract_csharp_stack_frames(clean: &str) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        // `at Demo.CalcTests.Adds() in /ws/Tests/CalcTests.cs:line 14`
        if let Some(rest) = trimmed.strip_prefix("at ")
            && let Some((fn_part, loc_part)) = rest.split_once(" in ")
            && let Some((file_part, line_part)) = loc_part.rsplit_once(":line ")
            && let Ok(line_num) = line_part.trim().parse::<u32>()
        {
            frames.push(StackFrame {
                function_name: Some(fn_part.trim().to_string()),
                file_path: normalize_rel_path(file_part.trim()),
                line: Some(line_num),
                column: None,
                raw: trimmed.to_string(),
            });
        }
    }
    frames
}
