//! Extended test output parsers for Python (`pytest` JUnit XML & verbose text, `unittest`),
//! Java (JUnit 5 Maven Surefire & Gradle XML), Go (`go test -json` streaming + full, subtests,
//! benchmarks), .NET (TRX XML + console), and PHPUnit (JUnit XML + console).

use crate::models::{
    AssertionDiff, StackFrame, TestCaseResult, TestFailureDetail, TestFramework, TestRunEvent,
    TestRunSummary, TestStatus, normalize_rel_path,
};
use crate::parsers::{ParsedTestRun, strip_ansi_codes};
use crate::registry::StreamLineEvent;
use crate::xml_util::{XmlNode, parse_xml_elements};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;
use std::path::Path;

pub(crate) fn build_parsed_run_ext(
    run_id: &str,
    framework: TestFramework,
    results: Vec<TestCaseResult>,
    total_duration_ms: u64,
) -> ParsedTestRun {
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;

    for r in &results {
        match r.status {
            TestStatus::Passed => passed += 1,
            TestStatus::Failed => failed += 1,
            TestStatus::Skipped => skipped += 1,
            TestStatus::Error => errors += 1,
            TestStatus::Pending | TestStatus::Running => {}
        }
    }

    let summary = TestRunSummary {
        run_id: run_id.to_string(),
        framework: Some(framework),
        total: results.len(),
        passed,
        failed,
        skipped,
        errors,
        duration_ms: total_duration_ms,
        cancelled: false,
    };

    let mut events = Vec::with_capacity(results.len() + 2);
    events.push(TestRunEvent::RunStarted {
        run_id: run_id.to_string(),
        framework,
        total_planned: Some(results.len()),
    });
    for case in &results {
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
// JUnit XML Parser (pytest --junitxml, Maven Surefire, Gradle, PHPUnit)
// ---------------------------------------------------------------------------

/// Parses a JUnit XML document (`<testsuites>` or `<testsuite>`) into a unified [`ParsedTestRun`].
pub fn parse_junit_xml(
    run_id: &str,
    framework: TestFramework,
    raw_xml: &str,
    workspace_root: Option<&Path>,
) -> DcResult<ParsedTestRun> {
    let roots = parse_xml_elements(raw_xml);
    let mut cases: Vec<&XmlNode> = Vec::new();
    let mut suites: Vec<&XmlNode> = Vec::new();
    for root in &roots {
        root.collect_named("testsuite", &mut suites);
        root.collect_named("testcase", &mut cases);
    }

    if suites.is_empty() && cases.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "JUnit XML did not contain any <testsuite> or <testcase> elements",
        ));
    }

    let mut results = Vec::with_capacity(cases.len());
    let mut total_duration_ms = 0u64;

    for tc in cases {
        let classname = tc.attr("classname").unwrap_or("").trim();
        let name = tc.attr("name").unwrap_or("unnamed").trim();
        let duration_ms = tc
            .attr("time")
            .and_then(|t| t.parse::<f64>().ok())
            .map(|secs| (secs * 1000.0).max(0.0).round() as u64)
            .unwrap_or(0);
        total_duration_ms = total_duration_ms.saturating_add(duration_ms);

        let file_attr = tc.attr("file").map(normalize_rel_path);
        let line_attr = tc.attr("line").and_then(|l| l.parse::<u32>().ok());

        let failure_el = tc.child("failure");
        let error_el = tc.child("error");
        let skipped_el = tc.child("skipped");
        let sys_out = tc
            .child("system-out")
            .map(|n| strip_ansi_codes(n.all_text().trim()))
            .filter(|s| !s.is_empty());
        let sys_err = tc
            .child("system-err")
            .map(|n| strip_ansi_codes(n.all_text().trim()))
            .filter(|s| !s.is_empty());

        let (status, failure) = if let Some(fail_node) = failure_el {
            (
                TestStatus::Failed,
                Some(parse_junit_failure_node(
                    fail_node,
                    framework,
                    workspace_root,
                )),
            )
        } else if let Some(err_node) = error_el {
            (
                TestStatus::Error,
                Some(parse_junit_failure_node(
                    err_node,
                    framework,
                    workspace_root,
                )),
            )
        } else if skipped_el.is_some() {
            (TestStatus::Skipped, None)
        } else {
            (TestStatus::Passed, None)
        };

        let (test_id, full_name, resolved_file) = build_junit_case_identity(
            framework,
            classname,
            name,
            file_attr.as_deref(),
            workspace_root,
            failure.as_ref(),
        );
        let line = line_attr.or_else(|| failure.as_ref().and_then(|f| f.line));

        results.push(TestCaseResult {
            test_id,
            full_name,
            file_path: resolved_file,
            line,
            status,
            duration_ms,
            failure,
            stdout: sys_out,
            stderr: sys_err,
        });
    }

    Ok(build_parsed_run_ext(
        run_id,
        framework,
        results,
        total_duration_ms,
    ))
}

fn build_junit_case_identity(
    framework: TestFramework,
    classname: &str,
    name: &str,
    file_attr: Option<&str>,
    workspace_root: Option<&Path>,
    failure: Option<&TestFailureDetail>,
) -> (String, String, Option<String>) {
    match framework {
        TestFramework::Pytest | TestFramework::Unittest => {
            // pytest writes classname like `tests.test_math` or `tests.test_math.TestCalc`
            let (rel_file, cls_part) =
                resolve_python_junit_classname(classname, file_attr, workspace_root);
            let full_name = match (&rel_file, &cls_part) {
                (Some(fp), Some(cls)) => format!("{fp}::{cls}::{name}"),
                (Some(fp), None) => format!("{fp}::{name}"),
                (None, Some(cls)) => format!("{cls}::{name}"),
                (None, None) => name.to_string(),
            };
            let prefix = if framework == TestFramework::Unittest {
                "unittest"
            } else {
                "pytest"
            };
            let test_id = format!("{prefix}:{full_name}");
            let file_path = rel_file.or_else(|| {
                failure
                    .and_then(|f| f.stack_frames.first())
                    .map(|sf| sf.file_path.clone())
            });
            (test_id, full_name, file_path)
        }
        TestFramework::JunitMaven | TestFramework::JunitGradle => {
            // JUnit 5 Gradle sometimes appends `()` to method name (`testAdd()`).
            let clean_name = name.strip_suffix("()").unwrap_or(name);
            let full_name = if classname.is_empty() {
                clean_name.to_string()
            } else {
                format!("{classname}#{clean_name}")
            };
            let test_id = format!("junit:{full_name}");
            let file_path = file_attr
                .map(ToString::to_string)
                .or_else(|| resolve_java_class_to_file(classname, workspace_root))
                .or_else(|| {
                    failure
                        .and_then(|f| f.stack_frames.first())
                        .map(|sf| sf.file_path.clone())
                });
            (test_id, full_name, file_path)
        }
        TestFramework::Phpunit => {
            let full_name = if classname.is_empty() {
                name.to_string()
            } else {
                format!("{classname}::{name}")
            };
            let test_id = format!("phpunit:{full_name}");
            let file_path = file_attr.map(ToString::to_string).or_else(|| {
                failure
                    .and_then(|f| f.stack_frames.first())
                    .map(|sf| sf.file_path.clone())
            });
            (test_id, full_name, file_path)
        }
        _ => {
            let full_name = if classname.is_empty() {
                name.to_string()
            } else {
                format!("{classname}.{name}")
            };
            let test_id = format!("test:{full_name}");
            (test_id, full_name, file_attr.map(ToString::to_string))
        }
    }
}

fn resolve_python_junit_classname(
    classname: &str,
    file_attr: Option<&str>,
    workspace_root: Option<&Path>,
) -> (Option<String>, Option<String>) {
    if let Some(fp) = file_attr
        && !fp.trim().is_empty()
    {
        let cls = classname
            .rsplit('.')
            .next()
            .filter(|seg| seg.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            .map(ToString::to_string);
        return (Some(normalize_rel_path(fp)), cls);
    }
    if classname.is_empty() {
        return (None, None);
    }
    if classname.contains('/') || classname.ends_with(".py") {
        return (Some(normalize_rel_path(classname)), None);
    }
    let parts: Vec<&str> = classname.split('.').collect();
    // Try longest module prefix that exists as `<prefix>.py` on disk.
    if let Some(root) = workspace_root {
        for split_idx in (1..=parts.len()).rev() {
            let candidate_rel = format!("{}.py", parts[..split_idx].join("/"));
            if root.join(&candidate_rel).is_file() {
                let cls = if split_idx < parts.len() {
                    Some(parts[split_idx..].join("."))
                } else {
                    None
                };
                return (Some(candidate_rel), cls);
            }
        }
    }
    // Heuristic: trailing CamelCase segment is a test class name.
    if parts.len() >= 2
        && parts
            .last()
            .and_then(|s| s.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase())
    {
        let mod_path = format!("{}.py", parts[..parts.len() - 1].join("/"));
        let cls = parts.last().map(|s| (*s).to_string());
        return (Some(mod_path), cls);
    }
    (Some(format!("{}.py", parts.join("/"))), None)
}

fn resolve_java_class_to_file(classname: &str, workspace_root: Option<&Path>) -> Option<String> {
    if classname.is_empty() {
        return None;
    }
    // Strip inner class suffix (`com.example.CalcTest$Nested` -> `com.example.CalcTest`)
    let outer = classname.split('$').next().unwrap_or(classname);
    let rel = format!("{}.java", outer.replace('.', "/"));
    if let Some(root) = workspace_root {
        for base in [
            "src/test/java",
            "src/main/java",
            "src/test/kotlin",
            "src/main/kotlin",
        ] {
            let cand = root.join(base).join(&rel);
            if cand.is_file() {
                return Some(normalize_rel_path(&format!("{base}/{rel}")));
            }
        }
    }
    Some(format!("src/test/java/{rel}"))
}

fn parse_junit_failure_node(
    node: &XmlNode,
    framework: TestFramework,
    workspace_root: Option<&Path>,
) -> TestFailureDetail {
    let attr_msg = node
        .attr("message")
        .map(strip_ansi_codes)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let body = strip_ansi_codes(node.all_text().trim());
    let combined = match (&attr_msg, body.is_empty()) {
        (Some(m), false) if !body.contains(m.as_str()) => format!("{m}\n{body}"),
        (Some(m), true) => m.clone(),
        _ => body.clone(),
    };

    let diff = match framework {
        TestFramework::Pytest | TestFramework::Unittest => extract_python_assertion_diff(&combined),
        TestFramework::JunitMaven | TestFramework::JunitGradle => {
            extract_java_assertion_diff(&combined)
        }
        TestFramework::Phpunit => extract_php_assertion_diff(&combined),
        _ => extract_java_assertion_diff(&combined)
            .or_else(|| extract_python_assertion_diff(&combined)),
    };

    let stack_frames = match framework {
        TestFramework::Pytest | TestFramework::Unittest => extract_python_stack_frames(&combined),
        TestFramework::JunitMaven | TestFramework::JunitGradle => {
            extract_java_stack_frames(&combined, workspace_root)
        }
        TestFramework::Phpunit => extract_php_stack_frames(&combined),
        _ => extract_java_stack_frames(&combined, workspace_root),
    };

    let line = stack_frames.first().and_then(|f| f.line);
    let message = attr_msg
        .or_else(|| {
            combined
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| "Test failed".to_string());

    TestFailureDetail {
        message,
        diff,
        stack_frames,
        line,
        raw_trace: if combined.is_empty() {
            None
        } else {
            Some(combined)
        },
    }
}

// ---------------------------------------------------------------------------
// Python `pytest` Verbose Text Fallback & `unittest` Output Parser
// ---------------------------------------------------------------------------

/// Parses `pytest -v` human-readable output (fallback when `--junitxml` was not emitted).
pub fn parse_pytest_text_output(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let clean = strip_ansi_codes(raw_output);
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut index_by_name: HashMap<String, usize> = HashMap::new();

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if let Some((nodeid, status)) = parse_pytest_status_line(trimmed) {
            if let Some(&existing_idx) = index_by_name.get(nodeid) {
                results[existing_idx].status = status;
                continue;
            }
            let file_path = nodeid
                .split("::")
                .next()
                .filter(|s| s.ends_with(".py"))
                .map(normalize_rel_path);
            let test_id = format!("pytest:{nodeid}");
            let idx = results.len();
            index_by_name.insert(nodeid.to_string(), idx);
            if let Some(short) = nodeid.rsplit("::").next() {
                index_by_name.entry(short.to_string()).or_insert(idx);
            }
            results.push(TestCaseResult {
                test_id,
                full_name: nodeid.to_string(),
                file_path,
                line: None,
                status,
                duration_ms: 0,
                failure: None,
                stdout: None,
                stderr: None,
            });
        }
    }

    // Attach failure details from `_____ test_name _____` blocks.
    let mut cur_name: Option<String> = None;
    let mut cur_lines: Vec<String> = Vec::new();
    let flush_block = |name: Option<String>,
                       lines: &mut Vec<String>,
                       results: &mut [TestCaseResult],
                       idx_map: &HashMap<String, usize>| {
        let Some(test_key) = name else {
            lines.clear();
            return;
        };
        let block = lines.join("\n");
        lines.clear();
        if block.trim().is_empty() {
            return;
        }
        let target_idx = idx_map.get(&test_key).copied().or_else(|| {
            let normalized = test_key.replace('.', "::");
            results.iter().position(|r| {
                r.full_name == normalized
                    || r.full_name.ends_with(&format!("::{normalized}"))
                    || r.full_name.ends_with(&format!("::{test_key}"))
            })
        });
        if let Some(idx) = target_idx {
            let detail = build_python_failure_detail(&block);
            if results[idx].line.is_none() {
                results[idx].line = detail.line;
            }
            if results[idx].file_path.is_none() {
                results[idx].file_path = detail.stack_frames.first().map(|sf| sf.file_path.clone());
            }
            results[idx].failure = Some(detail);
        }
    };

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("___") && trimmed.ends_with("___") && trimmed.len() > 8 {
            flush_block(
                cur_name.take(),
                &mut cur_lines,
                &mut results,
                &index_by_name,
            );
            let inner = trimmed.trim_matches('_').trim();
            if !inner.is_empty() {
                cur_name = Some(inner.to_string());
            }
            continue;
        }
        if trimmed.starts_with("===") && trimmed.ends_with("===") {
            flush_block(
                cur_name.take(),
                &mut cur_lines,
                &mut results,
                &index_by_name,
            );
            continue;
        }
        if cur_name.is_some() {
            cur_lines.push(raw_line.to_string());
        }
    }
    flush_block(
        cur_name.take(),
        &mut cur_lines,
        &mut results,
        &index_by_name,
    );

    if results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no pytest test results found in output",
        ));
    }

    Ok(build_parsed_run_ext(
        run_id,
        TestFramework::Pytest,
        results,
        0,
    ))
}

/// Attempts to parse a single streaming line from `pytest -v`.
pub fn parse_pytest_stream_line(line: &str) -> Option<StreamLineEvent> {
    let clean = strip_ansi_codes(line);
    let (nodeid, status) = parse_pytest_status_line(clean.trim())?;
    let file_path = nodeid
        .split("::")
        .next()
        .filter(|s| s.ends_with(".py"))
        .map(normalize_rel_path);
    Some(StreamLineEvent::TestFinished(Box::new(TestCaseResult {
        test_id: format!("pytest:{nodeid}"),
        full_name: nodeid.to_string(),
        file_path,
        line: None,
        status,
        duration_ms: 0,
        failure: None,
        stdout: None,
        stderr: None,
    })))
}

fn parse_pytest_status_line(trimmed: &str) -> Option<(&str, TestStatus)> {
    // Handles `tests/test_math.py::test_add PASSED [ 50%]` or `PASSED tests/test_math.py::test_add`
    for (token, status) in [
        (" PASSED", TestStatus::Passed),
        (" FAILED", TestStatus::Failed),
        (" SKIPPED", TestStatus::Skipped),
        (" XFAIL", TestStatus::Skipped),
        (" XPASS", TestStatus::Passed),
        (" ERROR", TestStatus::Error),
    ] {
        if let Some((left, _)) = trimmed.split_once(token) {
            let nodeid = left.trim();
            if nodeid.contains("::") {
                return Some((nodeid, status));
            }
        }
    }
    for (prefix, status) in [
        ("PASSED ", TestStatus::Passed),
        ("FAILED ", TestStatus::Failed),
        ("SKIPPED ", TestStatus::Skipped),
        ("ERROR ", TestStatus::Error),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let nodeid = rest.split(" - ").next().unwrap_or(rest).trim();
            if nodeid.contains("::") {
                return Some((nodeid, status));
            }
        }
    }
    None
}

/// Parses `python -m unittest -v` output (emitted primarily on stderr).
pub fn parse_unittest_output(run_id: &str, raw_output: &str) -> DcResult<ParsedTestRun> {
    let clean = strip_ansi_codes(raw_output);
    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut index_by_label: HashMap<String, usize> = HashMap::new();

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        // Format: `test_add (tests.test_math.TestMath.test_add) ... ok` or `test_add (test_math.TestMath) ... FAIL`
        let Some((lhs, rhs)) = trimmed.rsplit_once(" ... ") else {
            continue;
        };
        let status = match rhs.trim() {
            "ok" | "expected failure" => TestStatus::Passed,
            "FAIL" | "unexpected success" => TestStatus::Failed,
            "ERROR" => TestStatus::Error,
            other if other.starts_with("skipped") => TestStatus::Skipped,
            _ => continue,
        };
        let full_name = normalize_unittest_name(lhs.trim());
        let file_path = infer_python_file_from_unittest_name(&full_name);
        let idx = results.len();
        index_by_label.insert(lhs.trim().to_string(), idx);
        index_by_label.insert(full_name.clone(), idx);
        results.push(TestCaseResult {
            test_id: format!("unittest:{full_name}"),
            full_name,
            file_path,
            line: None,
            status,
            duration_ms: 0,
            failure: None,
            stdout: None,
            stderr: None,
        });
    }

    // Parse `======================================================================`
    // `FAIL: test_sub (test_math.TestMath)` / `ERROR: ...` traceback blocks.
    let lines: Vec<&str> = clean.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(rest) = trimmed
            .strip_prefix("FAIL: ")
            .or_else(|| trimmed.strip_prefix("ERROR: "))
        {
            let key = rest.trim();
            let norm_key = normalize_unittest_name(key);
            i += 1;
            let mut body_lines = Vec::new();
            while i < lines.len() {
                let l = lines[i].trim();
                if l.starts_with("======")
                    || l.starts_with("Ran ")
                    || l.starts_with("FAIL: ")
                    || l.starts_with("ERROR: ")
                {
                    break;
                }
                if !l.starts_with("------") {
                    body_lines.push(lines[i]);
                }
                i += 1;
            }
            let body = body_lines.join("\n");
            let detail = build_python_failure_detail(&body);
            if let Some(&idx) = index_by_label
                .get(key)
                .or_else(|| index_by_label.get(&norm_key))
            {
                if results[idx].line.is_none() {
                    results[idx].line = detail.line;
                }
                if let Some(frame_file) = detail.stack_frames.first().map(|f| f.file_path.clone()) {
                    results[idx].file_path = Some(frame_file);
                }
                results[idx].failure = Some(detail);
            }
            continue;
        }
        i += 1;
    }

    let duration_ms = clean
        .lines()
        .find_map(|l| {
            let t = l.trim();
            if t.starts_with("Ran ")
                && let Some((_, after_in)) = t.split_once(" in ")
                && let Some(secs) = after_in.trim_end_matches('s').trim().parse::<f64>().ok()
            {
                return Some((secs * 1000.0).max(0.0).round() as u64);
            }
            None
        })
        .unwrap_or(0);

    if results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no unittest results found in output",
        ));
    }

    Ok(build_parsed_run_ext(
        run_id,
        TestFramework::Unittest,
        results,
        duration_ms,
    ))
}

fn normalize_unittest_name(raw: &str) -> String {
    // `test_add (tests.test_math.TestMath)` -> `tests.test_math.TestMath.test_add`
    if let Some((method, rest)) = raw.split_once('(') {
        let method = method.trim();
        let inside = rest.trim_end_matches(')').trim();
        if inside.ends_with(&format!(".{method}")) {
            return inside.to_string();
        }
        if !inside.is_empty() {
            return format!("{inside}.{method}");
        }
    }
    raw.to_string()
}

fn infer_python_file_from_unittest_name(full_name: &str) -> Option<String> {
    let parts: Vec<&str> = full_name.split('.').collect();
    if parts.len() >= 3 {
        Some(format!("{}.py", parts[..parts.len() - 2].join("/")))
    } else {
        None
    }
}

fn build_python_failure_detail(raw: &str) -> TestFailureDetail {
    let clean = strip_ansi_codes(raw);
    let diff = extract_python_assertion_diff(&clean);
    let stack_frames = extract_python_stack_frames(&clean);
    let line = stack_frames.first().and_then(|f| f.line);
    let message = clean
        .lines()
        .map(str::trim)
        .find(|l| {
            l.starts_with("E   ")
                || l.starts_with("AssertionError")
                || l.contains("Error:")
                || l.contains("Exception:")
        })
        .map(|l| l.trim_start_matches("E   ").trim().to_string())
        .or_else(|| {
            clean
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| "Python test failed".to_string());

    TestFailureDetail {
        message,
        diff,
        stack_frames,
        line,
        raw_trace: if clean.trim().is_empty() {
            None
        } else {
            Some(clean)
        },
    }
}

// ---------------------------------------------------------------------------
// Assertion Diff & Stack Frame Extractors (Python, Java, Go, C#, PHP)
// ---------------------------------------------------------------------------

/// Extracts Expected/Actual diffs from Python `pytest` and `unittest` assertion messages.
/// Prioritizes evaluated `E   ` / `AssertionError:` lines ahead of raw source `assert` lines.
pub fn extract_python_assertion_diff(clean: &str) -> Option<AssertionDiff> {
    let mut fallback: Option<AssertionDiff> = None;
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        let is_eval_line = trimmed.starts_with("E   ")
            || trimmed.starts_with("AssertionError:")
            || trimmed.starts_with("E\t");
        let body = trimmed
            .strip_prefix("E   ")
            .or_else(|| trimmed.strip_prefix("E\t"))
            .map(str::trim)
            .unwrap_or(trimmed);

        // unittest: `AssertionError: 4 != 5`
        if let Some(rest) = body.strip_prefix("AssertionError:") {
            let expr = rest.trim();
            if let Some((lhs, rhs)) = expr.split_once(" != ") {
                let actual = lhs.trim();
                let expected = rhs.split(" : ").next().unwrap_or(rhs).trim();
                if !actual.is_empty() && !expected.is_empty() {
                    return Some(AssertionDiff {
                        expected: expected.to_string(),
                        actual: actual.to_string(),
                        operator: Some("==".to_string()),
                    });
                }
            }
        }

        // `assert 4 == 5` or `AssertionError: assert 'a' == 'b'`
        let assert_body = body
            .strip_prefix("AssertionError:")
            .map(str::trim)
            .unwrap_or(body);
        if let Some(expr) = assert_body.strip_prefix("assert ")
            && let Some((lhs, rhs)) = expr.split_once(" == ")
        {
            let actual = lhs.trim();
            let rhs_clean = rhs.split(" # ").next().unwrap_or(rhs);
            let expected = rhs_clean.split(", ").next().unwrap_or(rhs_clean).trim();
            if !actual.is_empty() && !expected.is_empty() {
                let parsed = AssertionDiff {
                    expected: expected.to_string(),
                    actual: actual.to_string(),
                    operator: Some("==".to_string()),
                };
                if is_eval_line {
                    return Some(parsed);
                }
                if fallback.is_none() {
                    fallback = Some(parsed);
                }
            }
        }
    }
    fallback
}

/// Extracts Python traceback frames (`File "path.py", line 12, in fn` and pytest `path.py:12:`).
pub fn extract_python_stack_frames(clean: &str) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        // Standard Python traceback: `File "/ws/tests/test_math.py", line 14, in test_sub`
        if let Some(rest) = trimmed.strip_prefix("File \"")
            && let Some((file_part, after_file)) = rest.split_once("\", line ")
        {
            let mut parts = after_file.splitn(2, ", in ");
            let line_str = parts.next().unwrap_or("").trim().trim_end_matches(',');
            let fn_name = parts.next().map(|s| s.trim().to_string());
            if let Ok(line_num) = line_str.parse::<u32>() {
                frames.push(StackFrame {
                    function_name: fn_name,
                    file_path: normalize_rel_path(file_part),
                    line: Some(line_num),
                    column: None,
                    raw: trimmed.to_string(),
                });
                continue;
            }
        }

        // pytest short traceback: `tests/test_math.py:14: AssertionError` or `tests/test_math.py:14: in test_sub`
        if let Some((path_part, after_colon)) = trimmed.split_once(':')
            && path_part.ends_with(".py")
            && !path_part.contains(' ')
            && let Some((line_part, rest)) = after_colon.split_once(':')
            && let Ok(line_num) = line_part.trim().parse::<u32>()
        {
            let fn_name = rest
                .trim()
                .strip_prefix("in ")
                .map(|s| s.trim().to_string());
            frames.push(StackFrame {
                function_name: fn_name,
                file_path: normalize_rel_path(path_part),
                line: Some(line_num),
                column: None,
                raw: trimmed.to_string(),
            });
        }
    }
    // Python tracebacks are outermost-first ("most recent call last"); reverse so `frames[0]` is
    // the innermost failure site, matching JS/Java/Go/C# stack frame order.
    frames.reverse();
    frames
}

/// Extracts Expected/Actual diffs from JUnit 5, AssertJ, and Hamcrest failure messages.
pub fn extract_java_assertion_diff(clean: &str) -> Option<AssertionDiff> {
    // JUnit 5: `expected: <5> but was: <4>`
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if let Some(pos) = trimmed.find("expected: <") {
            let after_exp = &trimmed[pos + "expected: <".len()..];
            if let Some((expected, rest)) = after_exp.split_once("> but was: <")
                && let Some((actual, _)) = rest.split_once('>')
            {
                return Some(AssertionDiff {
                    expected: expected.to_string(),
                    actual: actual.to_string(),
                    operator: Some("assertEquals".to_string()),
                });
            }
        }
        // JUnit 4: `expected:<5> but was:<4>`
        if let Some(pos) = trimmed.find("expected:<") {
            let after_exp = &trimmed[pos + "expected:<".len()..];
            if let Some((expected, rest)) = after_exp.split_once("> but was:<")
                && let Some((actual, _)) = rest.split_once('>')
            {
                return Some(AssertionDiff {
                    expected: expected.to_string(),
                    actual: actual.to_string(),
                    operator: Some("assertEquals".to_string()),
                });
            }
        }
    }
    None
}

/// Extracts Java stack frames (`at com.example.CalcTest.testAdd(CalcTest.java:24)`).
pub fn extract_java_stack_frames(clean: &str, workspace_root: Option<&Path>) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        let Some(rest) = trimmed.strip_prefix("at ") else {
            continue;
        };
        let Some(open) = rest.rfind('(') else {
            continue;
        };
        if !rest.ends_with(')') {
            continue;
        }
        let fq_method = rest[..open].trim();
        let loc = &rest[open + 1..rest.len() - 1];
        let Some((file_name, line_str)) = loc.rsplit_once(':') else {
            continue;
        };
        let Ok(line_num) = line_str.parse::<u32>() else {
            continue;
        };
        let class_name = fq_method.rsplit_once('.').map(|(cls, _)| cls).unwrap_or("");
        let resolved = resolve_java_class_to_file(class_name, workspace_root)
            .unwrap_or_else(|| normalize_rel_path(file_name));
        frames.push(StackFrame {
            function_name: Some(fq_method.to_string()),
            file_path: resolved,
            line: Some(line_num),
            column: None,
            raw: trimmed.to_string(),
        });
    }
    frames
}

fn extract_php_assertion_diff(clean: &str) -> Option<AssertionDiff> {
    // PHPUnit: `Failed asserting that 4 matches expected 5.` or `Failed asserting that 4 is identical to 5.`
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("Failed asserting that ") {
            for sep in [" matches expected ", " is identical to "] {
                if let Some((act, exp)) = rest.split_once(sep) {
                    let actual = act.trim();
                    let expected = exp.trim().trim_end_matches('.');
                    if !actual.is_empty() && !expected.is_empty() {
                        return Some(AssertionDiff {
                            expected: expected.to_string(),
                            actual: actual.to_string(),
                            operator: Some("assertEquals".to_string()),
                        });
                    }
                }
            }
        }
    }
    None
}

fn extract_php_stack_frames(clean: &str) -> Vec<StackFrame> {
    let mut frames = Vec::new();
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if let Some((file_part, line_part)) = trimmed.rsplit_once(':')
            && file_part.ends_with(".php")
            && !file_part.contains(' ')
            && let Ok(line_num) = line_part.trim().parse::<u32>()
        {
            frames.push(StackFrame {
                function_name: None,
                file_path: normalize_rel_path(file_part),
                line: Some(line_num),
                column: None,
                raw: trimmed.to_string(),
            });
        }
    }
    frames
}
