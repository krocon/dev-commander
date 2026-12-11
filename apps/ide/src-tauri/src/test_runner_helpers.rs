//! Shared Prompt `025` Tauri helpers for:
//! - Syncing declarative `test_runners` from Prompt `019` language packs into `dc-test`'s registry
//! - Unified structured test loop (`dc_test::execute_structured_test_run`) across:
//!   1. Built-in Agent `run_tests` (`ai_commands.rs`)
//!   2. IDE-MCP Server `ide_run_tests` (`mcp_commands.rs`)
//!   3. Agent Sessions `015` Tests-Gate (`session_commands.rs`)
//! - Rust-serialized IPC contract fixtures for `export_ipc_types`.

use dc_ai::agent_test_args::AgentRunTestsArgs;
use dc_ai::{
    AiIgnoreRules, CancellationHandle, GateCheckResult, SessionGateKind, SessionGateStatus,
};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use dc_editor_core::{LanguagePackTestRunnerSpec, list_language_packs};
use dc_test::{
    AssertionDiff, DeclarativeRunnerCommands, DiscoveryOptions, StackFrame, StructuredTestFailure,
    StructuredTestRunReport, StructuredTestRunRequest, TestFramework, TestOutputFormat,
    TestRunScope, TestRunSummary, TestRunnerDescriptor, TestRunnerSource, TestStatus,
    builtin_runner_descriptors, discover_workspace_tests_with_options, execute_structured_test_run,
    format_structured_report_summary, global_test_runner_registry,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn rel_display_path(workspace_root: &Path, target: &Path) -> String {
    let ws_canon =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let target_canon = dc_core::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    target_canon
        .strip_prefix(&ws_canon)
        .unwrap_or(&target_canon)
        .to_string_lossy()
        .replace('\\', "/")
}

fn resolve_confined_not_ignored(workspace_root: &Path, raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Empty path is not allowed",
        ));
    }
    let confined = resolve_confined_path(workspace_root, Path::new(trimmed))?;
    let rel = rel_display_path(workspace_root, &confined);
    let rules = AiIgnoreRules::load_from_workspace(workspace_root).unwrap_or_default();
    if rules.is_ignored(&rel) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Path '{rel}' is excluded by .dcaiignore / .aiignore"),
        ));
    }
    Ok(rel)
}

/// Converts a Prompt `019` language-pack test runner spec into a `dc-test` [`TestRunnerDescriptor`].
pub fn descriptor_from_pack_runner(
    pack_id: &str,
    spec: &LanguagePackTestRunnerSpec,
) -> TestRunnerDescriptor {
    let output_format = match spec
        .output_format
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "junitxml" | "junit" => TestOutputFormat::JunitXml,
        "gotestjson" | "go" => TestOutputFormat::GoTestJson,
        "dotnettrx" | "trx" => TestOutputFormat::DotnetTrx,
        "pytesttext" | "pytest" => TestOutputFormat::PytestText,
        "unittesttext" | "unittest" => TestOutputFormat::UnittestText,
        _ => TestOutputFormat::GenericLine,
    };
    TestRunnerDescriptor {
        id: spec.id.clone(),
        display_name: spec.display_name.clone(),
        language: pack_id.to_string(),
        framework: TestFramework::from_hint(&spec.id),
        config_markers: spec.config_markers.clone(),
        file_patterns: spec.file_patterns.clone(),
        supports_watch: spec.supports_watch && !spec.watch_args.is_empty(),
        supports_coverage: spec.supports_coverage,
        supports_debug: spec.supports_debug,
        supports_single_test: !spec.single_test_args.is_empty(),
        supports_failed_only: !spec.failed_only_args.is_empty(),
        debug_adapter_id: spec.debug_adapter_id.clone(),
        output_format,
        coverage_formats: Vec::new(),
        source: TestRunnerSource::LanguagePack,
        language_pack_id: Some(pack_id.to_string()),
        commands: Some(DeclarativeRunnerCommands {
            program: spec.program.clone(),
            run_args: spec.run_args.clone(),
            discover_args: spec.discover_args.clone(),
            single_test_args: spec.single_test_args.clone(),
            failed_only_args: spec.failed_only_args.clone(),
            watch_args: spec.watch_args.clone(),
            coverage_args: spec.coverage_args.clone(),
            test_fn_regex: spec.test_fn_regex.clone(),
        }),
    }
}

/// Syncs declarative `test_runners` from all enabled Prompt `019` language packs into `dc-test`'s
/// process-wide [`dc_test::TestRunnerRegistry`].
pub fn sync_language_pack_test_runners() {
    let packs = list_language_packs();
    let mut descriptors = Vec::new();
    for status in packs {
        if !status.manifest.enabled {
            continue;
        }
        for spec in &status.manifest.test_runners {
            if !spec.id.trim().is_empty() && !spec.program.trim().is_empty() {
                descriptors.push(descriptor_from_pack_runner(&status.manifest.id, spec));
            }
        }
    }
    if let Ok(mut reg) = global_test_runner_registry().write() {
        reg.sync_language_pack_runners(descriptors);
    }
}

/// Executes the built-in AI Agent `run_tests` tool via `dc-test`'s structured engine.
/// Returns compact structured JSON (failures with message, Expected/Actual diff, truncated stacktrace).
pub async fn execute_agent_run_tests(
    workspace_root: &Path,
    args: &AgentRunTestsArgs<'_>,
    cancel: &CancellationHandle,
) -> Result<String, String> {
    let ws = workspace_root.to_path_buf();
    let file_path_owned = args.file_path.map(ToString::to_string);
    let changed_owned = args.changed_files.to_vec();

    // Confinement, `.dcaiignore`, and Workspace Trust validation off the async executor thread.
    let (validated_file, validated_changed, trusted) = tokio::task::spawn_blocking(move || {
        let vf = match file_path_owned
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(fp) => Some(resolve_confined_not_ignored(&ws, fp).map_err(|e| e.message)?),
            None => None,
        };
        let mut vc = Vec::with_capacity(changed_owned.len());
        for ch in &changed_owned {
            if !ch.trim().is_empty() {
                vc.push(resolve_confined_not_ignored(&ws, ch).map_err(|e| e.message)?);
            }
        }
        let is_trusted = crate::trust::is_workspace_trusted(&ws);
        Ok::<_, String>((vf, vc, is_trusted))
    })
    .await
    .map_err(|e| format!("Path validation join error: {e}"))??;

    let atomic_cancel = Arc::new(AtomicBool::new(cancel.is_cancelled()));
    let bridge_flag = Arc::clone(&atomic_cancel);
    let bridge_handle = cancel.clone();
    let cancel_bridge = tokio::spawn(async move {
        bridge_handle.cancelled().await;
        bridge_flag.store(true, Ordering::Relaxed);
    });

    let mut req = StructuredTestRunRequest::new(workspace_root.to_path_buf());
    req.filter = args
        .filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    req.file_path = validated_file;
    req.framework = args.framework.and_then(TestFramework::from_hint);
    req.affected = args.affected;
    req.changed_files = validated_changed;
    req.failed_only = args.failed_only;
    req.workspace_trusted = trusted;

    let report_res = execute_structured_test_run(&req, Arc::clone(&atomic_cancel)).await;
    cancel_bridge.abort();

    let mut report = report_res.map_err(|e| e.message)?;
    let ws_redact = workspace_root.to_path_buf();
    report = tokio::task::spawn_blocking(move || {
        redact_ignored_test_report(&ws_redact, &mut report);
        report
    })
    .await
    .map_err(|e| format!("Report redaction join error: {e}"))?;
    serde_json::to_string_pretty(&report)
        .map_err(|e| format!("Failed to serialize structured test report: {e}"))
}

/// Executes the IDE-MCP-Server `ide_run_tests` tool via `dc-test`'s structured engine.
pub async fn execute_mcp_run_tests(ws_root: &Path, arguments: &Value) -> DcResult<Value> {
    let filter = arguments
        .get("filter")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let file_path_raw = arguments
        .get("filePath")
        .or_else(|| arguments.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let framework = arguments
        .get("framework")
        .and_then(Value::as_str)
        .and_then(TestFramework::from_hint);
    let affected = arguments
        .get("affected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let failed_only = arguments
        .get("failedOnly")
        .or_else(|| arguments.get("failed_only"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let changed_raw: Vec<String> = arguments
        .get("changedFiles")
        .or_else(|| arguments.get("changed_files"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let runner_id = arguments
        .get("runnerId")
        .or_else(|| arguments.get("runner_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let ws_val = ws_root.to_path_buf();
    let (validated_file, validated_changed, trusted) = tokio::task::spawn_blocking(move || {
        let vf = match file_path_raw.as_deref() {
            Some(fp) => Some(resolve_confined_not_ignored(&ws_val, fp)?),
            None => None,
        };
        let mut vc = Vec::with_capacity(changed_raw.len());
        for ch in &changed_raw {
            vc.push(resolve_confined_not_ignored(&ws_val, ch)?);
        }
        let is_trusted = crate::trust::is_workspace_trusted(&ws_val);
        Ok::<_, DcError>((vf, vc, is_trusted))
    })
    .await
    .map_err(|e| DcError::new(DcErrorCode::Internal, format!("task join error: {e}")))??;

    let mut req = StructuredTestRunRequest::new(ws_root.to_path_buf());
    req.filter = filter;
    req.file_path = validated_file;
    req.framework = framework;
    req.runner_id = runner_id;
    req.affected = affected;
    req.changed_files = validated_changed;
    req.failed_only = failed_only;
    req.workspace_trusted = trusted;

    let mut report = execute_structured_test_run(&req, Arc::new(AtomicBool::new(false))).await?;
    let ws_redact = ws_root.to_path_buf();
    report = tokio::task::spawn_blocking(move || {
        redact_ignored_test_report(&ws_redact, &mut report);
        report
    })
    .await
    .map_err(|e| DcError::new(DcErrorCode::Internal, format!("task join error: {e}")))?;
    serde_json::to_value(&report).map_err(|e| {
        DcError::new(
            DcErrorCode::Internal,
            format!("serialize report failed: {e}"),
        )
    })
}

/// Executes the Agent Sessions `015` Tests-Gate using the exact same structured `dc-test` engine
/// as built-in Agent `run_tests` and IDE-MCP `ide_run_tests`.
pub async fn run_structured_session_tests_gate(
    effective_root: &Path,
    source_workspace_root: &Path,
) -> GateCheckResult {
    let started = Instant::now();
    let now_ms = now_epoch_ms();
    let src_ws = source_workspace_root.to_path_buf();
    let trusted = tokio::task::spawn_blocking(move || crate::trust::is_workspace_trusted(&src_ws))
        .await
        .unwrap_or(false);

    let mut req = StructuredTestRunRequest::new(effective_root.to_path_buf());
    req.workspace_trusted = trusted;
    req.source_workspace_root = Some(source_workspace_root.to_path_buf());

    match execute_structured_test_run(&req, Arc::new(AtomicBool::new(false))).await {
        Ok(report) => {
            let duration_ms = started.elapsed().as_millis() as u64;
            let status = if report.passed {
                SessionGateStatus::Passed
            } else {
                SessionGateStatus::Failed
            };
            let summary = format!(
                "{}: {} passed, {} failed (total {})",
                report.framework.as_str(),
                report.summary.passed,
                report.summary.failed,
                report.summary.total
            );
            let output_tail = format_structured_report_summary(&report);
            GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status,
                duration_ms,
                summary,
                output_tail,
                ran_at_ms: Some(now_ms),
                test_report: Some(Box::new(report)),
            }
        }
        Err(err)
            if err.code == DcErrorCode::NotFound
                && err.message.contains("No supported test framework") =>
        {
            GateCheckResult {
                kind: SessionGateKind::Tests,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: started.elapsed().as_millis() as u64,
                summary: err.message,
                output_tail: String::new(),
                ran_at_ms: Some(now_ms),
                test_report: None,
            }
        }
        Err(err) => GateCheckResult {
            kind: SessionGateKind::Tests,
            enabled: true,
            status: SessionGateStatus::Failed,
            duration_ms: started.elapsed().as_millis() as u64,
            summary: format!("Test runner error: {}", err.message),
            output_tail: err.message,
            ran_at_ms: Some(now_ms),
            test_report: None,
        },
    }
}

/// Records a streamed [`dc_test::TestRunEvent`] into accumulated results/output/coverage buffers,
/// deduplicating streaming vs. batch events by `test_id` or `full_name` (preferring failure details).
pub fn record_streamed_test_event(
    event: &dc_test::TestRunEvent,
    results: &mut Vec<dc_test::TestCaseResult>,
    output_lines: &mut Vec<String>,
    coverage: &mut Option<dc_test::CoverageReport>,
    max_output_lines: usize,
) {
    match event {
        dc_test::TestRunEvent::TestFinished {
            test_id,
            full_name,
            file_path,
            line,
            status,
            duration_ms,
            failure,
            stdout,
            stderr,
            ..
        } => {
            let item = dc_test::TestCaseResult {
                test_id: test_id.clone(),
                full_name: full_name.clone(),
                file_path: file_path.clone(),
                line: *line,
                status: *status,
                duration_ms: *duration_ms,
                failure: failure.clone(),
                stdout: stdout.clone(),
                stderr: stderr.clone(),
            };
            if let Some(existing) = results.iter_mut().find(|r| {
                r.test_id == item.test_id
                    || (r.full_name == item.full_name
                        && (r.file_path == item.file_path
                            || r.file_path.is_none()
                            || item.file_path.is_none())
                        && r.test_id
                            .split(':')
                            .take(2)
                            .eq(item.test_id.split(':').take(2)))
            }) {
                if item.failure.is_some() || existing.failure.is_none() {
                    *existing = item;
                }
            } else {
                results.push(item);
            }
        }
        dc_test::TestRunEvent::Output { line, .. } => {
            if output_lines.len() >= max_output_lines {
                output_lines.remove(0);
            }
            output_lines.push(line.clone());
        }
        dc_test::TestRunEvent::CoverageReady { report, .. } => {
            *coverage = Some(report.clone());
        }
        _ => {}
    }
}

/// Drops bare Go parent container failures (e.g. `go:gocalc:TestGoCalc` with no failure detail)
/// when a subtest in the same package (`go:gocalc:TestGoCalc/add_fail`) already reported a failure.
pub fn prune_redundant_go_parent_failures(results: &mut Vec<dc_test::TestCaseResult>) {
    let subtest_parent_ids: std::collections::BTreeSet<String> = results
        .iter()
        .filter(|r| {
            matches!(
                r.status,
                dc_test::TestStatus::Failed | dc_test::TestStatus::Error
            )
        })
        .filter_map(|r| r.test_id.rsplit_once('/').map(|(p, _)| p.to_string()))
        .collect();
    if subtest_parent_ids.is_empty() {
        return;
    }
    results.retain(|r| !(r.failure.is_none() && subtest_parent_ids.contains(&r.test_id)));
}

/// Filters `.dcaiignore`-matched files and stack frames out of a [`dc_test::StructuredTestRunReport`]
/// before returning it to built-in AI agents or external IDE-MCP clients.
pub fn redact_ignored_test_report(
    workspace_root: &Path,
    report: &mut dc_test::StructuredTestRunReport,
) {
    let rules = AiIgnoreRules::load_from_workspace(workspace_root).unwrap_or_default();
    let is_ignored_path = |raw: &str| -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let p = Path::new(trimmed);
        let rel = if p.is_absolute() {
            rel_display_path(workspace_root, p)
        } else {
            trimmed
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_string()
        };
        rules.is_ignored(&rel)
    };

    report.affected_files.retain(|f| !is_ignored_path(f));
    for failure in &mut report.failures {
        let mut dropped_frames = 0usize;
        failure.stack_trace.retain(|frame| {
            if is_ignored_path(&frame.file_path) {
                dropped_frames += 1;
                false
            } else {
                true
            }
        });
        if dropped_frames > 0 {
            failure.omitted_frames = failure.omitted_frames.saturating_add(dropped_frames);
            failure.stack_trace_truncated = true;
        }
        let file_ignored = failure.file_path.as_deref().is_some_and(&is_ignored_path);
        if file_ignored || dropped_frames > 0 {
            if file_ignored {
                failure.file_path = None;
                failure.line = None;
                failure.diff = None;
                failure.message = "[redacted: path excluded by .dcaiignore]".to_string();
            }
            failure.excerpt = None;
        }
    }
}

/// Discovers workspace tests respecting Restricted Mode (`workspace_trusted`).
pub fn discover_tests_for_workspace(root: &Path) -> DcResult<dc_test::TestDiscoveryResult> {
    let trusted = crate::trust::is_workspace_trusted(root);
    discover_workspace_tests_with_options(
        root,
        &DiscoveryOptions {
            workspace_trusted: trusted,
            allow_live_collect: trusted,
            explicit_python_path: None,
        },
    )
}

/// Builds real Rust-serialized IPC contract fixtures for Prompt `025` (`export_ipc_types`).
pub fn build_prompt025_test_fixtures() -> Result<Value, String> {
    let runners = builtin_runner_descriptors();
    let sample_report = StructuredTestRunReport {
        run_id: "structured-pytest-1".to_string(),
        framework: TestFramework::Pytest,
        scope: TestRunScope::Affected,
        passed: false,
        summary: TestRunSummary {
            run_id: "structured-pytest-1".to_string(),
            framework: Some(TestFramework::Pytest),
            total: 2,
            passed: 1,
            failed: 1,
            skipped: 0,
            errors: 0,
            duration_ms: 42,
            cancelled: false,
        },
        affected_files: vec!["tests/test_calc.py".to_string()],
        failures: vec![StructuredTestFailure {
            test_id: "pytest:tests/test_calc.py::test_sub".to_string(),
            name: "tests/test_calc.py::test_sub".to_string(),
            file_path: Some("tests/test_calc.py".to_string()),
            line: Some(9),
            status: TestStatus::Failed,
            duration_ms: 12,
            message: "assert 4 == 5".to_string(),
            diff: Some(AssertionDiff {
                expected: "5".to_string(),
                actual: "4".to_string(),
                operator: Some("==".to_string()),
            }),
            stack_trace: vec![StackFrame {
                function_name: Some("test_sub".to_string()),
                file_path: "tests/test_calc.py".to_string(),
                line: Some(9),
                column: None,
                raw: "tests/test_calc.py:9: AssertionError".to_string(),
            }],
            stack_trace_truncated: false,
            omitted_frames: 0,
            excerpt: None,
        }],
        omitted_failures: 0,
    };
    Ok(json!({
        "runners": serde_json::to_value(&runners).map_err(|e| e.to_string())?,
        "structuredReport": serde_json::to_value(&sample_report).map_err(|e| e.to_string())?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn restricted_mode_discovery_never_executes_workspace_venv() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join("pytest.ini"), "[pytest]\n").expect("write pytest.ini");
        std::fs::create_dir_all(dir.path().join("tests")).expect("mkdir tests");
        std::fs::write(
            dir.path().join("tests/test_safe.py"),
            "def test_ok():\n    assert 1 == 1\n",
        )
        .expect("write test");

        // Plant a sentinel `.venv/bin/python` that creates a marker file if ever executed!
        let marker = dir.path().join("PWNED_MARKER");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bin = dir.path().join(".venv/bin");
            std::fs::create_dir_all(&bin).expect("mkdir venv bin");
            let py = bin.join("python");
            std::fs::write(
                &py,
                format!(
                    "#!/bin/sh\ntouch \"{}\"\necho tests/test_safe.py::test_ok\n",
                    marker.display()
                ),
            )
            .expect("write trap python");
            let mut perms = std::fs::metadata(&py).expect("meta").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&py, perms).expect("chmod");
        }

        // Untrusted TempDir is NOT in trust store -> Restricted Mode!
        assert!(!crate::trust::is_workspace_trusted(dir.path()));
        let disc = discover_tests_for_workspace(dir.path()).expect("static discovery works");
        assert_eq!(disc.total_tests, 1);
        assert!(
            !marker.exists(),
            "Restricted Mode discovery MUST NEVER execute workspace .venv/bin/python"
        );
    }

    #[test]
    fn sync_language_pack_test_runners_preserves_all_builtins() {
        // Replaces the runners in the process-wide registry the extension sync tests check.
        let _guard = crate::extension_contributions_sync::tests::SYNC_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        sync_language_pack_test_runners();
        let list = dc_test::list_registered_test_runners();
        assert!(list.iter().any(|d| d.id == "pytest"));
        assert!(list.iter().any(|d| d.id == "junitMaven"));
        assert!(list.iter().any(|d| d.id == "junitGradle"));
        assert!(list.iter().any(|d| d.id == "goTest"));
    }

    #[test]
    fn redact_ignored_test_report_strips_dcaiignore_paths_and_frames() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join(".dcaiignore"), "secrets/**\n.env*\n")
            .expect("write .dcaiignore");

        let mut report = StructuredTestRunReport {
            run_id: "r-redact".into(),
            framework: TestFramework::Pytest,
            scope: TestRunScope::All,
            passed: false,
            summary: TestRunSummary {
                run_id: "r-redact".into(),
                framework: Some(TestFramework::Pytest),
                total: 2,
                passed: 0,
                failed: 2,
                skipped: 0,
                errors: 0,
                duration_ms: 10,
                cancelled: false,
            },
            affected_files: vec!["tests/test_public.py".into(), "secrets/test_keys.py".into()],
            failures: vec![
                StructuredTestFailure {
                    test_id: "pytest:secrets/test_keys.py::test_secret".into(),
                    name: "test_secret".into(),
                    file_path: Some("secrets/test_keys.py".into()),
                    line: Some(12),
                    status: TestStatus::Failed,
                    duration_ms: 5,
                    message: "assert 'API_KEY_LEAK' == 'x'".into(),
                    diff: Some(AssertionDiff {
                        expected: "x".into(),
                        actual: "API_KEY_LEAK".into(),
                        operator: Some("==".into()),
                    }),
                    stack_trace: vec![StackFrame {
                        function_name: Some("test_secret".into()),
                        file_path: "secrets/test_keys.py".into(),
                        line: Some(12),
                        column: None,
                        raw: "secrets/test_keys.py:12".into(),
                    }],
                    stack_trace_truncated: false,
                    omitted_frames: 0,
                    excerpt: Some("API_KEY_LEAK".into()),
                },
                StructuredTestFailure {
                    test_id: "pytest:tests/test_public.py::test_pub".into(),
                    name: "test_pub".into(),
                    file_path: Some("tests/test_public.py".into()),
                    line: Some(4),
                    status: TestStatus::Failed,
                    duration_ms: 5,
                    message: "assert 4 == 5".into(),
                    diff: Some(AssertionDiff {
                        expected: "5".into(),
                        actual: "4".into(),
                        operator: Some("==".into()),
                    }),
                    stack_trace: vec![
                        StackFrame {
                            function_name: Some("test_pub".into()),
                            file_path: "tests/test_public.py".into(),
                            line: Some(4),
                            column: None,
                            raw: "tests/test_public.py:4".into(),
                        },
                        StackFrame {
                            function_name: Some("load_secret".into()),
                            file_path: "secrets/loader.py".into(),
                            line: Some(9),
                            column: None,
                            raw: "secrets/loader.py:9".into(),
                        },
                    ],
                    stack_trace_truncated: false,
                    omitted_frames: 0,
                    excerpt: Some("secret_excerpt".into()),
                },
            ],
            omitted_failures: 0,
        };

        redact_ignored_test_report(dir.path(), &mut report);
        assert_eq!(report.affected_files, vec!["tests/test_public.py"]);
        // Ignored test file failure is completely redacted (no secret leak!).
        assert!(report.failures[0].file_path.is_none());
        assert!(report.failures[0].diff.is_none());
        assert!(report.failures[0].excerpt.is_none());
        assert!(report.failures[0].stack_trace.is_empty());
        assert!(report.failures[0].message.contains(".dcaiignore"));
        assert!(!report.failures[0].message.contains("API_KEY_LEAK"));
        // Public test keeps its public frame/diff but drops the ignored helper frame & excerpt.
        assert_eq!(report.failures[1].stack_trace.len(), 1);
        assert_eq!(
            report.failures[1].stack_trace[0].file_path,
            "tests/test_public.py"
        );
        assert!(report.failures[1].stack_trace_truncated);
        assert_eq!(report.failures[1].omitted_frames, 1);
        assert!(report.failures[1].excerpt.is_none());
    }

    #[test]
    fn record_streamed_events_keeps_distinct_go_packages_and_prunes_parent_container() {
        let mut results = Vec::new();
        let mut out = Vec::new();
        let mut cov = None;

        // Two distinct Go packages with the same test name `TestAdd` must NOT collapse!
        for (tid, fp) in [
            ("go:pkg_a:TestAdd", Some("pkg_a/calc_test.go".to_string())),
            ("go:pkg_b:TestAdd", Some("pkg_b/calc_test.go".to_string())),
            ("go:pkg_a:TestSuite", None),
            (
                "go:pkg_a:TestSuite/sub_fail",
                Some("pkg_a/suite_test.go".to_string()),
            ),
        ] {
            let is_sub_fail = tid.ends_with("sub_fail");
            let is_parent = tid.ends_with("TestSuite");
            let ev = dc_test::TestRunEvent::TestFinished {
                run_id: "r1".into(),
                test_id: tid.into(),
                full_name: tid.rsplit(':').next().unwrap_or(tid).into(),
                file_path: fp,
                line: None,
                status: if is_sub_fail || is_parent {
                    TestStatus::Failed
                } else {
                    TestStatus::Passed
                },
                duration_ms: 1,
                failure: is_sub_fail.then(|| dc_test::TestFailureDetail {
                    message: "got 4 want 5".into(),
                    diff: None,
                    stack_frames: Vec::new(),
                    line: None,
                    raw_trace: None,
                }),
                stdout: None,
                stderr: None,
            };
            record_streamed_test_event(&ev, &mut results, &mut out, &mut cov, 50);
        }

        prune_redundant_go_parent_failures(&mut results);
        assert_eq!(results.len(), 3);
        assert!(results.iter().any(|r| r.test_id == "go:pkg_a:TestAdd"));
        assert!(results.iter().any(|r| r.test_id == "go:pkg_b:TestAdd"));
        assert!(
            results
                .iter()
                .any(|r| r.test_id == "go:pkg_a:TestSuite/sub_fail")
        );
        assert!(!results.iter().any(|r| r.test_id == "go:pkg_a:TestSuite"));
    }

    #[tokio::test]
    async fn mcp_and_active_workspace_trust_guards_block_untrusted_test_runs() {
        use tauri::Manager;
        let trust_dir = TempDir::new().expect("trust dir");
        let _guard = crate::trust::TestTrustDirGuard::new(trust_dir.path());
        let untrusted_ws = TempDir::new().expect("untrusted ws");
        let trusted_ws = TempDir::new().expect("trusted ws");
        dc_core::trust_folder(trust_dir.path(), trusted_ws.path()).expect("trust ws");

        // 1. MCP execute_mcp_run_tests fails with PermissionDenied in Restricted Mode.
        let mcp_err = execute_mcp_run_tests(untrusted_ws.path(), &json!({ "framework": "pytest" }))
            .await
            .expect_err("MCP run_tests must fail in Restricted Mode");
        assert_eq!(mcp_err.code, DcErrorCode::PermissionDenied);

        // 2. When active workspace is untrusted, passing an unrelated trusted explicit workspace
        //    to `test_run_suite` or `test_start_live_watch` MUST STILL fail with PermissionDenied!
        let app = tauri::test::mock_app();
        let backend = crate::commands::BackendState::default();
        backend.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));
        app.manage(backend);
        let state = app.state::<crate::commands::BackendState>();

        let run_err = crate::debug_test_http_commands::test_run_suite(
            dc_test::TestRunRequest {
                run_id: "r-bypass".into(),
                workspace_root: trusted_ws.path().to_string_lossy().into_owned(),
                framework: TestFramework::Pytest,
                runner_id: None,
                scope: TestRunScope::All,
                target_files: Vec::new(),
                test_name_pattern: None,
                test_ids: Vec::new(),
                collect_coverage: false,
                watch: false,
                extra_args: Vec::new(),
            },
            tauri::ipc::Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err(
            "test_run_suite must reject untrusted active workspace even with trusted explicit_root",
        );
        assert_eq!(run_err.code, DcErrorCode::PermissionDenied);

        let watch_err = crate::debug_test_http_commands::test_start_live_watch(
            trusted_ws.path().to_string_lossy().into_owned(),
            Some(100),
            tauri::ipc::Channel::new(|_| Ok(())),
            state,
        )
        .await
        .expect_err("test_start_live_watch must reject untrusted active workspace");
        assert_eq!(watch_err.code, DcErrorCode::PermissionDenied);
    }
}
