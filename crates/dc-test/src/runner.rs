use crate::coverage::{load_coverage_file, parse_llvm_cov_json};
use crate::discovery::extract_cargo_package_name;
use crate::models::{
    AssertionDiff, CoverageReport, OutputStream, TestCaseResult, TestFailureDetail, TestFramework,
    TestNode, TestRunEvent, TestRunRequest, TestRunScope, TestRunSummary, TestStatus,
    normalize_rel_path,
};
use crate::parsers::{
    CargoStreamLine, ParsedTestRun, parse_cargo_test_line, parse_cargo_test_output,
    parse_jest_json, parse_nextest_line, parse_nextest_output, parse_node_test_line,
    parse_node_test_output, parse_playwright_json, parse_vitest_json,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// Rolling cap on captured stdout/stderr per test run so watch-mode or chatty suites never OOM.
const MAX_CAPTURED_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
const CARGO_LLVM_COV_REPORT_REL: &str = "target/dc-llvm-cov.json";

/// Fully resolved OS process specification for executing a test framework.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

/// Builds a cross-platform command specification for Vitest, Jest, Playwright, Node, Cargo,
/// or Cargo Nextest based on `request`.
pub fn build_test_command(request: &TestRunRequest) -> DcResult<TestCommandSpec> {
    if request.run_id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "test run request requires a non-empty runId",
        ));
    }
    if request.workspace_root.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "test run request requires a non-empty workspaceRoot",
        ));
    }

    let cwd = PathBuf::from(&request.workspace_root);
    let mut env = vec![
        ("CI".to_string(), "true".to_string()),
        ("NO_COLOR".to_string(), "1".to_string()),
    ];

    let (program, args) = match request.framework {
        TestFramework::Vitest => build_vitest_args(request, &cwd),
        TestFramework::Jest => build_jest_args(request, &cwd),
        TestFramework::Playwright => build_playwright_args(request, &cwd),
        TestFramework::Node => build_node_args(request),
        TestFramework::Cargo => {
            env.push(("CARGO_TERM_COLOR".to_string(), "never".to_string()));
            build_cargo_args(request, &cwd)
        }
        TestFramework::Nextest => {
            env.push(("CARGO_TERM_COLOR".to_string(), "never".to_string()));
            build_nextest_args(request, &cwd)
        }
    };

    Ok(TestCommandSpec {
        program,
        args,
        cwd,
        env,
    })
}

fn build_vitest_args(request: &TestRunRequest, cwd: &Path) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "vitest");
    if request.watch {
        args.push("--watch".to_string());
    } else {
        args.push("run".to_string());
        args.push("--reporter=json".to_string());
    }
    if request.collect_coverage {
        args.push("--coverage".to_string());
    }
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
    {
        args.push("-t".to_string());
        args.push(pattern.clone());
    }
    for file in &request.target_files {
        args.push(normalize_rel_path(file));
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_jest_args(request: &TestRunRequest, cwd: &Path) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "jest");
    if request.watch {
        args.push("--watch".to_string());
    } else {
        args.push("--json".to_string());
    }
    if request.collect_coverage {
        args.push("--coverage".to_string());
    }
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
    {
        args.push("-t".to_string());
        args.push(pattern.clone());
    }
    if !request.target_files.is_empty() {
        args.push("--runTestsByPath".to_string());
        for file in &request.target_files {
            args.push(normalize_rel_path(file));
        }
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_playwright_args(request: &TestRunRequest, cwd: &Path) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "playwright");
    args.push("test".to_string());
    args.push("--reporter=json".to_string());
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
    {
        args.push("-g".to_string());
        args.push(pattern.clone());
    }
    for file in &request.target_files {
        args.push(normalize_rel_path(file));
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_node_args(request: &TestRunRequest) -> (String, Vec<String>) {
    let mut args = vec!["--test".to_string()];
    if request.watch {
        args.push("--watch".to_string());
    }
    if request.collect_coverage {
        args.push("--experimental-test-coverage".to_string());
    }
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
    {
        args.push(format!("--test-name-pattern={pattern}"));
    }
    for file in &request.target_files {
        args.push(normalize_rel_path(file));
    }
    args.extend(request.extra_args.iter().cloned());
    (node_program().to_string(), args)
}

fn build_cargo_args(request: &TestRunRequest, cwd: &Path) -> (String, Vec<String>) {
    let mut args = Vec::new();
    if request.collect_coverage {
        args.push("llvm-cov".to_string());
        args.push("--json".to_string());
        args.push("--output-path".to_string());
        args.push(
            cwd.join(CARGO_LLVM_COV_REPORT_REL)
                .to_string_lossy()
                .into_owned(),
        );
    } else {
        args.push("test".to_string());
        args.push("--no-fail-fast".to_string());
    }

    if let Some(pkg) = infer_single_cargo_package(cwd, &request.target_files) {
        args.push("-p".to_string());
        args.push(pkg);
    }

    if request.collect_coverage {
        // `cargo llvm-cov` forwards test-name filters and libtest args after `--`.
        let has_pattern = request
            .test_name_pattern
            .as_ref()
            .is_some_and(|p| !p.trim().is_empty());
        if has_pattern || !request.extra_args.is_empty() {
            args.push("--".to_string());
            if let Some(ref pattern) = request.test_name_pattern
                && !pattern.trim().is_empty()
            {
                args.push(pattern.clone());
            }
            args.extend(request.extra_args.iter().cloned());
        }
    } else {
        if let Some(ref pattern) = request.test_name_pattern
            && !pattern.trim().is_empty()
        {
            args.push(pattern.clone());
        }

        if !request.extra_args.is_empty() {
            args.push("--".to_string());
            args.extend(request.extra_args.iter().cloned());
        }
    }

    (cargo_program().to_string(), args)
}

fn build_nextest_args(request: &TestRunRequest, cwd: &Path) -> (String, Vec<String>) {
    let mut args = vec!["nextest".to_string(), "run".to_string()];

    if let Some(pkg) = infer_single_cargo_package(cwd, &request.target_files) {
        args.push("-p".to_string());
        args.push(pkg);
    }

    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
    {
        args.push(pattern.clone());
    }

    args.extend(request.extra_args.iter().cloned());
    (cargo_program().to_string(), args)
}

fn resolve_node_bin(cwd: &Path, bin_name: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    let local_bin = cwd
        .join("node_modules")
        .join(".bin")
        .join(format!("{bin_name}.cmd"));
    #[cfg(not(windows))]
    let local_bin = cwd.join("node_modules").join(".bin").join(bin_name);

    if local_bin.is_file() {
        return (local_bin.to_string_lossy().into_owned(), Vec::new());
    }
    (npx_program().to_string(), vec![bin_name.to_string()])
}

#[cfg(windows)]
fn npx_program() -> &'static str {
    "npx.cmd"
}

#[cfg(not(windows))]
fn npx_program() -> &'static str {
    "npx"
}

#[cfg(windows)]
fn node_program() -> &'static str {
    "node.exe"
}

#[cfg(not(windows))]
fn node_program() -> &'static str {
    "node"
}

#[cfg(windows)]
fn cargo_program() -> &'static str {
    "cargo.exe"
}

#[cfg(not(windows))]
fn cargo_program() -> &'static str {
    "cargo"
}

fn infer_single_cargo_package(cwd: &Path, target_files: &[String]) -> Option<String> {
    if target_files.is_empty() {
        return None;
    }
    let mut packages: BTreeSet<String> = BTreeSet::new();
    for rel in target_files {
        let abs = cwd.join(rel);
        let mut cur = abs.parent();
        let mut found = None;
        while let Some(dir) = cur {
            let cargo_toml = dir.join("Cargo.toml");
            if cargo_toml.is_file()
                && let Ok(content) = fs::read_to_string(&cargo_toml)
                && let Some(name) = extract_cargo_package_name(&content)
            {
                found = Some(name);
                break;
            }
            if dir == cwd {
                break;
            }
            cur = dir.parent();
        }
        if let Some(pkg) = found {
            packages.insert(pkg);
        }
    }
    if packages.len() == 1 {
        packages.into_iter().next()
    } else {
        None
    }
}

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
    let spec = build_test_command(request)?;
    run_command_streaming(request, &spec, cancel, emit).await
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

fn emit_streaming_line_events<F>(
    run_id: &str,
    framework: TestFramework,
    watch: bool,
    line: &str,
    streamed_cases: &mut Vec<TestCaseResult>,
    emit: &mut F,
) where
    F: FnMut(TestRunEvent),
{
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
    }
}

fn emit_case_finished<F>(run_id: &str, case: &TestCaseResult, emit: &mut F)
where
    F: FnMut(TestRunEvent),
{
    emit(TestRunEvent::TestFinished {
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

fn is_watch_cycle_boundary(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains("Waiting for file changes")
        || trimmed.starts_with("Watch Usage")
        || trimmed.starts_with("Test Files ")
        || trimmed.starts_with("Test Suites:")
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
            let report = load_coverage_file(&candidate)?;
            return Ok(Some(report));
        }
    }
    Ok(None)
}

/// Executes an explicit `TestCommandSpec` asynchronously with line streaming, bounded watch-mode
/// memory, process-group cancellation, and real coverage report emission.
pub async fn run_command_streaming<F>(
    request: &TestRunRequest,
    spec: &TestCommandSpec,
    cancel: Arc<AtomicBool>,
    mut emit: F,
) -> DcResult<TestRunSummary>
where
    F: FnMut(TestRunEvent),
{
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

    if request.collect_coverage && request.framework == TestFramework::Cargo {
        let report_path = spec.cwd.join(CARGO_LLVM_COV_REPORT_REL);
        if let Some(parent) = report_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::remove_file(&report_path);
    }
    if request.framework == TestFramework::Vitest && !request.watch {
        let _ = fs::remove_file(spec.cwd.join(".vitest/json/output.json"));
    }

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
        .map_err(|err| DcError::from_io(err, &spec.program))?;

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

    // Emit CoverageReady if coverage collection was requested and either inline llvm-cov JSON or a
    // generated workspace coverage report exists on disk.
    let mut inline_llvm_cov_only = false;
    if request.collect_coverage {
        if let Ok(report) = parse_llvm_cov_json(&stdout_buf) {
            inline_llvm_cov_only = true;
            emit(TestRunEvent::CoverageReady {
                run_id: request.run_id.clone(),
                report,
            });
        } else if let Ok(Some(report)) = discover_workspace_coverage(&spec.cwd) {
            emit(TestRunEvent::CoverageReady {
                run_id: request.run_id.clone(),
                report,
            });
        }
    }

    let parsed = if request.watch && !streamed_cases.is_empty() {
        let mut passed = 0usize;
        let mut failed = 0usize;
        let mut skipped = 0usize;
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
    } else if inline_llvm_cov_only && status.success() {
        ParsedTestRun {
            summary: TestRunSummary {
                run_id: request.run_id.clone(),
                framework: Some(request.framework),
                total: 0,
                passed: 0,
                failed: 0,
                skipped: 0,
                errors: 0,
                duration_ms: elapsed_ms,
                cancelled: false,
            },
            results: Vec::new(),
            events: Vec::new(),
        }
    } else {
        parse_output_for_framework(
            &request.run_id,
            request.framework,
            &spec.cwd,
            &stdout_buf,
            &stderr_buf,
            status.success(),
            elapsed_ms,
        )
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

fn resolve_vitest_json_payload(cwd: &Path, stdout: &str, stderr: &str) -> Option<String> {
    const MARKER: &str = "JSON report written to ";
    for line in stdout.lines().chain(stderr.lines()) {
        if let Some(idx) = line.find(MARKER) {
            let raw_path = line[idx + MARKER.len()..].trim();
            if !raw_path.is_empty() {
                let candidate = PathBuf::from(raw_path);
                let resolved = if candidate.is_absolute() {
                    candidate
                } else {
                    cwd.join(candidate)
                };
                if resolved.is_file()
                    && let Ok(content) = fs::read_to_string(&resolved)
                {
                    return Some(content);
                }
            }
        }
    }
    let default_report = cwd.join(".vitest/json/output.json");
    if default_report.is_file() {
        return fs::read_to_string(&default_report).ok();
    }
    None
}

fn parse_output_for_framework(
    run_id: &str,
    framework: TestFramework,
    cwd: &Path,
    stdout: &str,
    stderr: &str,
    exit_ok: bool,
    elapsed_ms: u64,
) -> ParsedTestRun {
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
    };

    if let Ok(parsed) = parsed_result
        && !parsed.results.is_empty()
    {
        return parsed;
    }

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
            stdout: if stdout.is_empty() {
                None
            } else {
                Some(stdout.to_string())
            },
            stderr: if stderr.is_empty() {
                None
            } else {
                Some(stderr.to_string())
            },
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

// ---------------------------------------------------------------------------
// Deterministic Simulated Runner (Unit Tests & Browser-Fake Mode)
// ---------------------------------------------------------------------------

/// Executes a deterministic simulated test run over `discovered` tests without spawning
/// external processes. Honors scope filters, `target_files`, `test_ids`, `test_name_pattern`,
/// and cooperative cancellation via `cancel`.
pub fn simulate_test_run<F>(
    request: &TestRunRequest,
    discovered: &[TestNode],
    cancel: &AtomicBool,
    emit: F,
) -> TestRunSummary
where
    F: FnMut(TestRunEvent),
{
    let empty_overrides = HashMap::new();
    simulate_test_run_with_overrides(request, discovered, &empty_overrides, cancel, emit)
}

/// Executes a deterministic simulated test run with explicit per-`test_id` outcome overrides.
pub fn simulate_test_run_with_overrides<F>(
    request: &TestRunRequest,
    discovered: &[TestNode],
    overrides: &HashMap<String, TestCaseResult>,
    cancel: &AtomicBool,
    mut emit: F,
) -> TestRunSummary
where
    F: FnMut(TestRunEvent),
{
    let mut all_tests: Vec<&TestNode> = Vec::new();
    for root in discovered {
        root.collect_tests(&mut all_tests);
    }

    let normalized_targets: BTreeSet<String> = request
        .target_files
        .iter()
        .map(|f| normalize_rel_path(f))
        .collect();
    let requested_ids: BTreeSet<&str> = request.test_ids.iter().map(String::as_str).collect();

    let planned: Vec<&TestNode> = all_tests
        .into_iter()
        .filter(|node| matches_simulated_filter(node, request, &normalized_targets, &requested_ids))
        .collect();

    emit(TestRunEvent::RunStarted {
        run_id: request.run_id.clone(),
        framework: request.framework,
        total_planned: Some(planned.len()),
    });

    let mut summary = TestRunSummary {
        run_id: request.run_id.clone(),
        framework: Some(request.framework),
        total: 0,
        passed: 0,
        failed: 0,
        skipped: 0,
        errors: 0,
        duration_ms: 0,
        cancelled: false,
    };

    for (idx, node) in planned.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            emit(TestRunEvent::RunCancelled {
                run_id: request.run_id.clone(),
                summary: summary.clone(),
            });
            return summary;
        }

        emit(TestRunEvent::TestStarted {
            run_id: request.run_id.clone(),
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
        });

        let result = if let Some(custom) = overrides.get(&node.id) {
            custom.clone()
        } else {
            default_simulated_outcome(node, idx)
        };

        summary.total += 1;
        summary.duration_ms = summary.duration_ms.saturating_add(result.duration_ms);
        match result.status {
            TestStatus::Passed => summary.passed += 1,
            TestStatus::Failed => summary.failed += 1,
            TestStatus::Skipped => summary.skipped += 1,
            TestStatus::Error => summary.errors += 1,
            TestStatus::Pending | TestStatus::Running => {}
        }

        emit(TestRunEvent::TestFinished {
            run_id: request.run_id.clone(),
            test_id: result.test_id,
            full_name: result.full_name,
            file_path: result.file_path,
            line: result.line,
            status: result.status,
            duration_ms: result.duration_ms,
            failure: result.failure,
            stdout: result.stdout,
            stderr: result.stderr,
        });
    }

    emit(TestRunEvent::RunFinished {
        run_id: request.run_id.clone(),
        summary: summary.clone(),
    });
    summary
}

fn matches_simulated_filter(
    node: &TestNode,
    request: &TestRunRequest,
    normalized_targets: &BTreeSet<String>,
    requested_ids: &BTreeSet<&str>,
) -> bool {
    if node.framework != request.framework {
        return false;
    }
    if !requested_ids.is_empty() && !requested_ids.contains(node.id.as_str()) {
        return false;
    }
    if !normalized_targets.is_empty() {
        let Some(ref fp) = node.file_path else {
            return false;
        };
        if !normalized_targets.contains(&normalize_rel_path(fp)) {
            return false;
        }
    }
    if let Some(ref pattern) = request.test_name_pattern
        && !pattern.trim().is_empty()
        && !node.full_name.contains(pattern.as_str())
        && !node.label.contains(pattern.as_str())
    {
        return false;
    }
    if request.scope == TestRunScope::FailedOnly {
        return node.status == TestStatus::Failed || node.status == TestStatus::Error;
    }
    true
}

fn default_simulated_outcome(node: &TestNode, idx: usize) -> TestCaseResult {
    let is_skipped = node.status == TestStatus::Skipped
        || node
            .tags
            .iter()
            .any(|t| matches!(t.as_str(), "skip" | "todo" | "ignore" | "fixme"));

    if is_skipped {
        return TestCaseResult {
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
            status: TestStatus::Skipped,
            duration_ms: 0,
            failure: None,
            stdout: None,
            stderr: None,
        };
    }

    let duration_ms = 4 + ((idx as u64 % 7) * 3);
    let lowered = node.label.to_ascii_lowercase();
    if lowered.contains("should_fail") || lowered.contains("expected_failure") {
        let failure = TestFailureDetail {
            message: format!("Simulated assertion failure in `{}`", node.label),
            diff: Some(AssertionDiff {
                expected: "expected_value".to_string(),
                actual: "actual_value".to_string(),
                operator: Some("==".to_string()),
            }),
            stack_frames: Vec::new(),
            line: node.line,
            raw_trace: None,
        };
        return TestCaseResult {
            test_id: node.id.clone(),
            full_name: node.full_name.clone(),
            file_path: node.file_path.clone(),
            line: node.line,
            status: TestStatus::Failed,
            duration_ms,
            failure: Some(failure),
            stdout: None,
            stderr: None,
        };
    }

    TestCaseResult {
        test_id: node.id.clone(),
        full_name: node.full_name.clone(),
        file_path: node.file_path.clone(),
        line: node.line,
        status: TestStatus::Passed,
        duration_ms,
        failure: None,
        stdout: None,
        stderr: None,
    }
}

#[cfg(test)]
mod vitest_report_file_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_vitest_5_json_report_written_to_file() {
        let dir = TempDir::new().expect("temp dir");
        let report_dir = dir.path().join(".vitest/json");
        fs::create_dir_all(&report_dir).expect("create .vitest/json");
        let report_file = report_dir.join("output.json");
        fs::write(
            &report_file,
            r#"{
              "numTotalTests": 1,
              "numPassedTests": 1,
              "numFailedTests": 0,
              "numPendingTests": 0,
              "testResults": [
                {
                  "name": "src/math.spec.ts",
                  "status": "passed",
                  "assertionResults": [
                    { "title": "adds", "fullName": "math adds", "status": "passed", "duration": 2 }
                  ]
                }
              ]
            }"#,
        )
        .expect("write report");

        let stdout = format!("JSON report written to {}\n", report_file.display());
        let parsed = parse_output_for_framework(
            "run-vitest-5",
            TestFramework::Vitest,
            dir.path(),
            &stdout,
            "",
            true,
            15,
        );
        assert_eq!(parsed.summary.passed, 1);
        assert_eq!(parsed.results.len(), 1);
        assert_eq!(parsed.results[0].full_name, "math adds");
    }
}
