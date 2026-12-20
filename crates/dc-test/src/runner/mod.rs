mod command;
mod simulate;

pub use command::{TestCommandSpec, build_test_command, build_test_command_with_context};
pub use simulate::{simulate_test_run, simulate_test_run_with_overrides};

use crate::coverage::load_coverage_file_in_workspace;
use crate::models::{
    CoverageReport, OutputStream, TestCaseResult, TestFailureDetail, TestFramework, TestRunEvent,
    TestRunRequest, TestRunSummary, TestStatus,
};
use crate::parsers::{
    CargoStreamLine, ParsedTestRun, parse_cargo_test_line, parse_cargo_test_output,
    parse_jest_json, parse_nextest_line, parse_nextest_output, parse_node_test_line,
    parse_node_test_output, parse_playwright_json, parse_vitest_json,
};
use crate::registry::{
    RawTestOutput, RunnerExecutionContext, TestRunnerAdapter, resolve_custom_test_runner,
};
use crate::runners_artifacts::{
    discover_extended_coverage, emit_case_finished, emit_extended_stream_line,
    export_unittest_coverage_json_if_needed, finalize_test_run_blocking, is_watch_cycle_boundary,
    parse_extended_output, prepare_test_run_blocking, resolve_vitest_json_payload,
};
use crate::runners_ext::format_spawn_error;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// Rolling cap on captured stdout/stderr per test run so watch-mode or chatty suites never OOM.
const MAX_CAPTURED_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
pub(super) const CARGO_LLVM_COV_REPORT_REL: &str = "target/dc-llvm-cov.json";

/// Runs the framework command specified by `request` asynchronously, streaming `TestRunEvent`
/// updates to `emit` and honoring cooperative cancellation via `cancel`.
pub async fn run_tests_streaming<F>(
    request: &TestRunRequest,
    cancel: Arc<AtomicBool>,
    emit: F,
) -> DcResult<TestRunSummary>
where
    F: FnMut(TestRunEvent),
{
    let ctx = RunnerExecutionContext {
        workspace_trusted: true,
        ..Default::default()
    };
    run_tests_streaming_with_context(request, &ctx, cancel, emit).await
}

/// Runs `request` with explicit [`RunnerExecutionContext`] (trust, source worktree venv, artifacts).
pub async fn run_tests_streaming_with_context<F>(
    request: &TestRunRequest,
    ctx: &RunnerExecutionContext,
    cancel: Arc<AtomicBool>,
    emit: F,
) -> DcResult<TestRunSummary>
where
    F: FnMut(TestRunEvent),
{
    if !ctx.workspace_trusted {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to execute tests in Restricted Mode: trust this workspace first",
            &request.workspace_root,
        ));
    }
    let custom_adapter = request
        .runner_id
        .as_deref()
        .and_then(resolve_custom_test_runner);
    let (spec, guard, artifact_dir, go_module) =
        prepare_test_run_blocking(request.clone(), ctx.clone(), custom_adapter.is_some()).await?;
    let res = run_command_streaming_inner(
        request,
        &spec,
        artifact_dir.as_deref(),
        go_module.as_deref(),
        custom_adapter,
        cancel,
        emit,
    )
    .await;
    guard.cleanup_async().await;
    res
}

fn push_bounded_line(buf: &mut String, line: &str) {
    let needed = line.len() + 1;
    if needed >= MAX_CAPTURED_OUTPUT_BYTES {
        buf.clear();
        let keep_start = line.len().saturating_sub(MAX_CAPTURED_OUTPUT_BYTES / 2);
        let safe_start = line.ceil_char_boundary(keep_start);
        buf.push_str(&line[safe_start..]);
        buf.push('\n');
        return;
    }
    if buf.len() + needed > MAX_CAPTURED_OUTPUT_BYTES {
        let drop_target = (buf.len() + needed) - (MAX_CAPTURED_OUTPUT_BYTES / 2);
        let safe_drop = buf.ceil_char_boundary(drop_target.min(buf.len()));
        buf.drain(..safe_drop);
    }
    buf.push_str(line);
    buf.push('\n');
}

#[cfg(unix)]
async fn terminate_child_tree(child: &mut Child) {
    if let Some(pid) = child.id()
        && let Ok(pgid) = i32::try_from(pid)
        && pgid > 0
    {
        // SAFETY: `pgid` is the process group leader created by `process_group(0)` on spawn.
        unsafe {
            libc::kill(-pgid, libc::SIGTERM);
        }
        let exited = tokio::time::timeout(Duration::from_millis(150), child.wait()).await;
        if exited.is_ok() {
            return;
        }
        // SAFETY: Escalate to SIGKILL for stubborn grandchildren in the isolated process group.
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(windows)]
async fn terminate_child_tree(child: &mut Child) {
    if let Some(pid) = child.id() {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(not(any(unix, windows)))]
async fn terminate_child_tree(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[allow(clippy::too_many_arguments)]
fn emit_streaming_line_events<F>(
    run_id: &str,
    framework: TestFramework,
    watch: bool,
    go_module: Option<&str>,
    custom_adapter: Option<&dyn TestRunnerAdapter>,
    line: &str,
    streamed_cases: &mut Vec<TestCaseResult>,
    emit: &mut F,
) where
    F: FnMut(TestRunEvent),
{
    if custom_adapter.is_some() {
        emit_extended_stream_line(
            run_id,
            framework,
            go_module,
            custom_adapter,
            line,
            streamed_cases,
            emit,
        );
        return;
    }
    match framework {
        TestFramework::Cargo => {
            if let Some(item) = parse_cargo_test_line(line) {
                match item {
                    CargoStreamLine::TestStarted { name } => {
                        emit(TestRunEvent::TestStarted {
                            run_id: run_id.to_string(),
                            test_id: format!("cargo:{name}"),
                            full_name: name,
                            file_path: None,
                            line: None,
                        });
                    }
                    CargoStreamLine::TestFinished(case) if watch => {
                        emit_case_finished(run_id, &case, emit);
                        streamed_cases.push(*case);
                    }
                    CargoStreamLine::TestFinished(_) => {}
                }
            }
        }
        TestFramework::Nextest => {
            if let Some(item) = parse_nextest_line(line) {
                match item {
                    CargoStreamLine::TestStarted { name } => {
                        emit(TestRunEvent::TestStarted {
                            run_id: run_id.to_string(),
                            test_id: format!("nextest:{name}"),
                            full_name: name,
                            file_path: None,
                            line: None,
                        });
                    }
                    CargoStreamLine::TestFinished(case) => {
                        emit_case_finished(run_id, &case, emit);
                        streamed_cases.push(*case);
                    }
                }
            }
        }
        TestFramework::Node => {
            if watch && let Some(case) = parse_node_test_line(line) {
                emit_case_finished(run_id, &case, emit);
                streamed_cases.push(case);
            }
        }
        TestFramework::Vitest | TestFramework::Jest | TestFramework::Playwright => {
            if watch && let Some(case) = parse_node_test_line(line) {
                emit_case_finished(run_id, &case, emit);
                streamed_cases.push(case);
            }
        }
        _ => emit_extended_stream_line(
            run_id,
            framework,
            go_module,
            None,
            line,
            streamed_cases,
            emit,
        ),
    }
}

/// Discovers and parses the most recent coverage report present in a workspace.
pub fn discover_workspace_coverage(workspace_root: &Path) -> DcResult<Option<CoverageReport>> {
    let candidates = [
        workspace_root.join(CARGO_LLVM_COV_REPORT_REL),
        workspace_root.join("coverage/lcov.info"),
        workspace_root.join("coverage/coverage-final.json"),
        workspace_root.join("lcov.info"),
        workspace_root.join("target/llvm-cov/lcov.info"),
    ];
    for candidate in candidates {
        if candidate.is_file() {
            let report = load_coverage_file_in_workspace(&candidate, workspace_root)?;
            return Ok(Some(report));
        }
    }
    discover_extended_coverage(workspace_root, None)
}

/// Executes an explicit `TestCommandSpec` asynchronously with line streaming, bounded watch-mode
/// memory, process-group cancellation, and real coverage report emission.
pub async fn run_command_streaming<F>(
    request: &TestRunRequest,
    spec: &TestCommandSpec,
    cancel: Arc<AtomicBool>,
    emit: F,
) -> DcResult<TestRunSummary>
where
    F: FnMut(TestRunEvent),
{
    let custom_adapter = request
        .runner_id
        .as_deref()
        .and_then(resolve_custom_test_runner);
    run_command_streaming_inner(request, spec, None, None, custom_adapter, cancel, emit).await
}

#[allow(clippy::too_many_arguments)]
async fn run_command_streaming_inner<F>(
    request: &TestRunRequest,
    spec: &TestCommandSpec,
    artifact_dir: Option<&Path>,
    go_module: Option<&str>,
    custom_adapter: Option<Arc<dyn TestRunnerAdapter>>,
    cancel: Arc<AtomicBool>,
    mut emit: F,
) -> DcResult<TestRunSummary>
where
    F: FnMut(TestRunEvent),
{
    let run_started_sys = SystemTime::now();
    if cancel.load(Ordering::Relaxed) {
        let summary = cancelled_summary(&request.run_id, request.framework, 0);
        emit(TestRunEvent::RunCancelled {
            run_id: request.run_id.clone(),
            summary: summary.clone(),
        });
        return Ok(summary);
    }

    let started_at = Instant::now();
    emit(TestRunEvent::RunStarted {
        run_id: request.run_id.clone(),
        framework: request.framework,
        total_planned: None,
    });

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .map_err(|err| format_spawn_error(request.framework, &spec.program, err))?;

    let mut stdout_lines = child.stdout.take().map(|s| BufReader::new(s).lines());
    let mut stderr_lines = child.stderr.take().map(|s| BufReader::new(s).lines());

    let mut stdout_buf = String::new();
    let mut stderr_buf = String::new();
    let mut streamed_cases: Vec<TestCaseResult> = Vec::new();
    let mut cancel_tick = tokio::time::interval(Duration::from_millis(40));

    loop {
        if cancel.load(Ordering::Relaxed) {
            terminate_child_tree(&mut child).await;
            let elapsed = started_at.elapsed().as_millis() as u64;
            let summary = cancelled_summary(&request.run_id, request.framework, elapsed);
            emit(TestRunEvent::RunCancelled {
                run_id: request.run_id.clone(),
                summary: summary.clone(),
            });
            return Ok(summary);
        }

        if stdout_lines.is_none() && stderr_lines.is_none() {
            break;
        }

        tokio::select! {
            _ = cancel_tick.tick() => {
                // Loop top checks `cancel` flag promptly.
            }
            next_out = async {
                match stdout_lines.as_mut() {
                    Some(lines) => lines.next_line().await,
                    None => std::future::pending().await,
                }
            } => {
                match next_out {
                    Ok(Some(line)) => {
                        emit_streaming_line_events(
                            &request.run_id,
                            request.framework,
                            request.watch,
                            go_module,
                            custom_adapter.as_deref(),
                            &line,
                            &mut streamed_cases,
                            &mut emit,
                        );
                        if request.watch {
                            if is_watch_cycle_boundary(&line) {
                                stdout_buf.clear();
                                stderr_buf.clear();
                            }
                        } else {
                            push_bounded_line(&mut stdout_buf, &line);
                        }
                        emit(TestRunEvent::Output {
                            run_id: request.run_id.clone(),
                            stream: OutputStream::Stdout,
                            line,
                        });
                    }
                    Ok(None) | Err(_) => {
                        stdout_lines = None;
                    }
                }
            }
            next_err = async {
                match stderr_lines.as_mut() {
                    Some(lines) => lines.next_line().await,
                    None => std::future::pending().await,
                }
            } => {
                match next_err {
                    Ok(Some(line)) => {
                        // Cargo Nextest emits PASS/FAIL/START lines to stderr by default.
                        if request.framework == TestFramework::Nextest || request.watch {
                            emit_streaming_line_events(
                                &request.run_id,
                                request.framework,
                                request.watch,
                                go_module,
                                custom_adapter.as_deref(),
                                &line,
                                &mut streamed_cases,
                                &mut emit,
                            );
                        }
                        if request.watch {
                            if is_watch_cycle_boundary(&line) {
                                stdout_buf.clear();
                                stderr_buf.clear();
                            }
                        } else {
                            push_bounded_line(&mut stderr_buf, &line);
                        }
                        emit(TestRunEvent::Output {
                            run_id: request.run_id.clone(),
                            stream: OutputStream::Stderr,
                            line,
                        });
                    }
                    Ok(None) | Err(_) => {
                        stderr_lines = None;
                    }
                }
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|err| DcError::from_io(err, &spec.program))?;
    let elapsed_ms = started_at.elapsed().as_millis() as u64;
    if request.collect_coverage && request.framework == TestFramework::Unittest {
        export_unittest_coverage_json_if_needed(&spec.program, &spec.env, &spec.cwd, artifact_dir)
            .await;
    }

    let parsed = if request.watch && !streamed_cases.is_empty() {
        let (mut passed, mut failed, mut skipped) = (0usize, 0usize, 0usize);
        for c in &streamed_cases {
            match c.status {
                TestStatus::Passed => passed += 1,
                TestStatus::Failed | TestStatus::Error => failed += 1,
                TestStatus::Skipped => skipped += 1,
                _ => {}
            }
        }
        ParsedTestRun {
            summary: TestRunSummary {
                run_id: request.run_id.clone(),
                framework: Some(request.framework),
                total: streamed_cases.len(),
                passed,
                failed,
                skipped,
                errors: 0,
                duration_ms: elapsed_ms,
                cancelled: false,
            },
            results: Vec::new(),
            events: Vec::new(),
        }
    } else {
        let (cov_opt, _inline_only, parsed_run) = finalize_test_run_blocking(
            request.run_id.clone(),
            request.framework,
            request.collect_coverage,
            spec.cwd.clone(),
            stdout_buf,
            stderr_buf,
            status.success(),
            elapsed_ms,
            artifact_dir.map(Path::to_path_buf),
            run_started_sys,
            custom_adapter,
        )
        .await;
        if let Some(report) = cov_opt {
            emit(TestRunEvent::CoverageReady {
                run_id: request.run_id.clone(),
                report,
            });
        }
        parsed_run
    };

    // For Nextest, streaming already emitted raw PASS/FAIL lines, but we still emit enriched
    // failure details / final results when not already streamed identically.
    let skip_batch_emit = request.framework == TestFramework::Nextest
        && !streamed_cases.is_empty()
        && parsed.results.iter().all(|r| r.failure.is_none());
    if !skip_batch_emit {
        for case in &parsed.results {
            emit_case_finished(&request.run_id, case, &mut emit);
        }
    }

    let mut summary = parsed.summary;
    if summary.duration_ms == 0 {
        summary.duration_ms = elapsed_ms;
    }

    emit(TestRunEvent::RunFinished {
        run_id: request.run_id.clone(),
        summary: summary.clone(),
    });

    Ok(summary)
}

pub(crate) fn parse_output_for_framework(
    framework: TestFramework,
    raw: &RawTestOutput<'_>,
    run_started_sys: SystemTime,
) -> ParsedTestRun {
    let RawTestOutput {
        run_id,
        cwd,
        stdout,
        stderr,
        artifact_dir,
        ..
    } = *raw;
    let parsed_result = match framework {
        TestFramework::Vitest => parse_vitest_json(run_id, stdout).or_else(|err| {
            resolve_vitest_json_payload(cwd, stdout, stderr)
                .map(|payload| parse_vitest_json(run_id, &payload))
                .unwrap_or(Err(err))
        }),
        TestFramework::Jest => parse_jest_json(run_id, stdout),
        TestFramework::Playwright => parse_playwright_json(run_id, stdout),
        TestFramework::Cargo => parse_cargo_test_output(run_id, stdout),
        TestFramework::Nextest => {
            let combined = if stderr.is_empty() {
                stdout.to_string()
            } else if stdout.is_empty() {
                stderr.to_string()
            } else {
                format!("{stdout}\n{stderr}")
            };
            parse_nextest_output(run_id, &combined)
        }
        TestFramework::Node => parse_node_test_output(run_id, stdout)
            .or_else(|_| parse_node_test_output(run_id, stderr)),
        _ => parse_extended_output(
            run_id,
            framework,
            cwd,
            stdout,
            stderr,
            artifact_dir,
            run_started_sys,
        ),
    };

    if let Ok(parsed) = parsed_result
        && !parsed.results.is_empty()
    {
        return parsed;
    }

    build_fallback_error_run(framework, raw)
}

pub(crate) fn build_fallback_error_run(
    framework: TestFramework,
    raw: &RawTestOutput<'_>,
) -> ParsedTestRun {
    let RawTestOutput {
        run_id,
        stdout,
        stderr,
        exit_ok,
        elapsed_ms,
        ..
    } = *raw;
    let summary = TestRunSummary {
        run_id: run_id.to_string(),
        framework: Some(framework),
        total: usize::from(!exit_ok),
        passed: 0,
        failed: 0,
        skipped: 0,
        errors: usize::from(!exit_ok),
        duration_ms: elapsed_ms,
        cancelled: false,
    };
    let mut results = Vec::new();
    if !exit_ok {
        let message = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Test command exited with non-zero status")
            .to_string();
        results.push(TestCaseResult {
            test_id: format!("runner-error:{}", framework.as_str()),
            full_name: format!("{} runner", framework.as_str()),
            file_path: None,
            line: None,
            status: TestStatus::Error,
            duration_ms: elapsed_ms,
            failure: Some(TestFailureDetail {
                message,
                diff: None,
                stack_frames: Vec::new(),
                line: None,
                raw_trace: Some(format!("{stdout}\n{stderr}").trim().to_string()),
            }),
            stdout: (!stdout.is_empty()).then(|| stdout.to_string()),
            stderr: (!stderr.is_empty()).then(|| stderr.to_string()),
        });
    }
    ParsedTestRun {
        summary,
        results,
        events: Vec::new(),
    }
}

fn cancelled_summary(run_id: &str, framework: TestFramework, duration_ms: u64) -> TestRunSummary {
    TestRunSummary {
        run_id: run_id.to_string(),
        framework: Some(framework),
        total: 0,
        passed: 0,
        failed: 0,
        skipped: 0,
        errors: 0,
        duration_ms,
        cancelled: true,
    }
}
