use super::js::extract_js_stack_frames;
use super::{ParsedTestRun, build_parsed_run, strip_ansi_codes};
use crate::models::{AssertionDiff, TestCaseResult, TestFailureDetail, TestFramework, TestStatus};
use dc_core::{DcError, DcErrorCode, DcResult};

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
