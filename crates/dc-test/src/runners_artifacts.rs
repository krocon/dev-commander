//! Streaming line parsers, temp-artifact cleanup, JUnit/TRX/Go output aggregation,
//! and multi-language coverage report discovery for extended test runners.

use crate::coverage::load_coverage_file_in_workspace;
use crate::models::{CoverageReport, TestCaseResult, TestFramework, TestRunEvent};
use crate::parsers::ParsedTestRun;
use crate::parsers_ext::{
    parse_junit_xml, parse_pytest_stream_line, parse_pytest_text_output, parse_unittest_output,
};
use crate::parsers_go_dotnet::{
    parse_dotnet_trx_xml, parse_go_test_json_line_with_module, parse_go_test_json_output,
};
use crate::registry::{StreamLineEvent, TestRunnerAdapter};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

static ARTIFACT_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(crate) const PYTEST_JUNIT_FILE: &str = "pytest-junit.xml";
pub(crate) const PYTEST_COV_JSON_FILE: &str = "pytest-coverage.json";
pub(crate) const UNITTEST_COV_DATA_FILE: &str = ".coverage";
pub(crate) const GO_COVER_FILE: &str = "go-coverage.out";
pub(crate) const DOTNET_TRX_FILE: &str = "dotnet-results.trx";
pub(crate) const PHPUNIT_JUNIT_FILE: &str = "phpunit-junit.xml";
pub(crate) const PHPUNIT_COV_FILE: &str = "phpunit-cobertura.xml";

/// Creates an isolated temporary directory for per-run machine-readable test reports & coverage.
pub(crate) fn create_run_artifact_dir(run_id: &str) -> DcResult<PathBuf> {
    let seq = ARTIFACT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let safe_id: String = run_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let folder = format!("dc-test-{}-{}-{seq}", std::process::id(), safe_id);
    let dir = std::env::temp_dir()
        .join("dev-commander-test-runs")
        .join(folder);
    fs::create_dir_all(&dir).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!(
                "failed to create test artifact dir {}: {err}",
                dir.display()
            ),
        )
    })?;
    Ok(dir)
}

/// Emits a `TestRunEvent::TestFinished` event from a parsed [`TestCaseResult`].
pub(crate) fn emit_case_finished<F>(run_id: &str, case: &TestCaseResult, emit: &mut F)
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

/// Detects watch-mode cycle boundary lines across Vitest/Jest/Gradle/Cargo.
pub(crate) fn is_watch_cycle_boundary(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains("Waiting for file changes")
        || trimmed.starts_with("Watch Usage")
        || trimmed.starts_with("Test Files ")
        || trimmed.starts_with("Test Suites:")
}

/// RAII cleanup guard for temporary per-run test report artifact directories.
pub(crate) struct TempArtifactGuard(pub(crate) Option<PathBuf>);

impl TempArtifactGuard {
    /// Removes the temporary artifact directory on a blocking worker thread so normal async
    /// completion never performs synchronous disk I/O on the Tokio runtime.
    pub(crate) async fn cleanup_async(mut self) {
        if let Some(dir) = self.0.take() {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = fs::remove_dir_all(&dir);
            })
            .await;
        }
    }
}

impl Drop for TempArtifactGuard {
    fn drop(&mut self) {
        if let Some(ref dir) = self.0 {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Exports `unittest` coverage data (`<artifact_dir>/.coverage`) to `pytest-coverage.json` using
/// `python -m coverage json` asynchronously so `discover_extended_coverage` reads a real report.
pub(crate) async fn export_unittest_coverage_json_if_needed(
    program: &str,
    env: &[(String, String)],
    cwd: &Path,
    artifact_dir: Option<&Path>,
) {
    let Some(dir) = artifact_dir else {
        return;
    };
    let data_file = dir.join(UNITTEST_COV_DATA_FILE);
    let data_check = data_file.clone();
    let has_data = tokio::task::spawn_blocking(move || data_check.is_file())
        .await
        .unwrap_or(false);
    if !has_data {
        return;
    }
    let out_json = dir.join(PYTEST_COV_JSON_FILE);
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(["-m", "coverage", "json", "-o", &out_json.to_string_lossy()])
        .current_dir(cwd)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let _ = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.status()).await;
}

/// Resolves Vitest 5+ JSON report file paths announced in stdout/stderr or `.vitest/json/output.json`.
pub(crate) fn resolve_vitest_json_payload(
    cwd: &Path,
    stdout: &str,
    stderr: &str,
) -> Option<String> {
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

// ---------------------------------------------------------------------------
// Extended Streaming, Result Collection & Coverage Discovery
// ---------------------------------------------------------------------------

/// Emits live streaming events for extended and custom language-pack runners.
pub fn emit_extended_stream_line<F>(
    run_id: &str,
    framework: TestFramework,
    go_module: Option<&str>,
    custom_adapter: Option<&dyn TestRunnerAdapter>,
    line: &str,
    streamed_cases: &mut Vec<TestCaseResult>,
    emit: &mut F,
) where
    F: FnMut(TestRunEvent),
{
    let maybe_ev = if let Some(adapter) = custom_adapter {
        adapter.parse_stream_line(line)
    } else {
        match framework {
            TestFramework::GoTest => parse_go_test_json_line_with_module(line, go_module),
            TestFramework::Pytest => parse_pytest_stream_line(line),
            _ => None,
        }
    };

    if let Some(ev) = maybe_ev {
        match ev {
            StreamLineEvent::TestStarted {
                test_id,
                full_name,
                file_path,
                line,
            } => {
                emit(TestRunEvent::TestStarted {
                    run_id: run_id.to_string(),
                    test_id,
                    full_name,
                    file_path,
                    line,
                });
            }
            StreamLineEvent::TestFinished(case) => {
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
                streamed_cases.push(*case);
            }
        }
    }
}

/// Parses test results for an extended framework from machine-readable artifact files
/// (JUnit XML, Surefire/Gradle reports, TRX XML) or stdout/stderr.
pub fn parse_extended_output(
    run_id: &str,
    framework: TestFramework,
    cwd: &Path,
    stdout: &str,
    stderr: &str,
    artifact_dir: Option<&Path>,
    run_started_sys: SystemTime,
) -> DcResult<ParsedTestRun> {
    match framework {
        TestFramework::Pytest => {
            if let Some(dir) = artifact_dir {
                let xml_path = dir.join(PYTEST_JUNIT_FILE);
                if xml_path.is_file()
                    && let Ok(xml) = fs::read_to_string(&xml_path)
                    && let Ok(parsed) =
                        parse_junit_xml(run_id, TestFramework::Pytest, &xml, Some(cwd))
                {
                    return Ok(parsed);
                }
            }
            parse_pytest_text_output(run_id, stdout)
                .or_else(|_| parse_pytest_text_output(run_id, &format!("{stdout}\n{stderr}")))
        }
        TestFramework::Unittest => {
            let combined = format!("{stderr}\n{stdout}");
            parse_unittest_output(run_id, &combined)
        }
        TestFramework::JunitMaven => {
            let xml_files = collect_java_junit_xml_reports(
                cwd,
                &["target/surefire-reports", "target/failsafe-reports"],
                run_started_sys,
            );
            parse_combined_junit_xml_files(run_id, TestFramework::JunitMaven, &xml_files, cwd)
        }
        TestFramework::JunitGradle => {
            let xml_files = collect_java_junit_xml_reports(
                cwd,
                &["build/test-results/test", "build/test-results"],
                run_started_sys,
            );
            parse_combined_junit_xml_files(run_id, TestFramework::JunitGradle, &xml_files, cwd)
        }
        TestFramework::GoTest => {
            parse_go_test_json_output(run_id, stdout, Some(cwd)).or_else(|_| {
                parse_go_test_json_output(run_id, &format!("{stdout}\n{stderr}"), Some(cwd))
            })
        }
        TestFramework::Dotnet => {
            if let Some(dir) = artifact_dir {
                let trx = dir.join(DOTNET_TRX_FILE);
                if trx.is_file()
                    && let Ok(xml) = fs::read_to_string(&trx)
                {
                    return parse_dotnet_trx_xml(run_id, &xml);
                }
            }
            parse_dotnet_trx_xml(run_id, stdout)
        }
        TestFramework::Phpunit => {
            if let Some(dir) = artifact_dir {
                let xml_path = dir.join(PHPUNIT_JUNIT_FILE);
                if xml_path.is_file()
                    && let Ok(xml) = fs::read_to_string(&xml_path)
                {
                    return parse_junit_xml(run_id, TestFramework::Phpunit, &xml, Some(cwd));
                }
            }
            parse_junit_xml(run_id, TestFramework::Phpunit, stdout, Some(cwd))
        }
        _ => Err(DcError::new(
            DcErrorCode::InvalidInput,
            "not an extended framework",
        )),
    }
}

fn collect_java_junit_xml_reports(
    cwd: &Path,
    rel_dirs: &[&str],
    run_started_sys: SystemTime,
) -> Vec<PathBuf> {
    let mut fresh = Vec::new();
    // Allow 2s filesystem mtime granularity slack; NEVER fall back to stale XMLs from prior
    // runs so Maven/Gradle compile failures surface honestly as errors instead of green passes.
    let threshold = run_started_sys
        .checked_sub(std::time::Duration::from_secs(2))
        .unwrap_or(run_started_sys);

    for rel in rel_dirs {
        let dir = cwd.join(rel);
        collect_junit_xmls_in_dir(&dir, threshold, &mut fresh);
    }

    // Also inspect immediate submodule directories for multi-module Maven/Gradle projects.
    if let Ok(entries) = fs::read_dir(cwd) {
        for ent in entries.flatten() {
            let sub = ent.path();
            if sub.is_dir() {
                for rel in rel_dirs {
                    collect_junit_xmls_in_dir(&sub.join(rel), threshold, &mut fresh);
                }
            }
        }
    }

    fresh
}

fn collect_junit_xmls_in_dir(dir: &Path, threshold: SystemTime, fresh: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with("TEST-")
            && name.ends_with(".xml")
            && fs::metadata(&p)
                .and_then(|m| m.modified())
                .is_ok_and(|mtime| mtime >= threshold)
        {
            fresh.push(p);
        }
    }
}

fn parse_combined_junit_xml_files(
    run_id: &str,
    framework: TestFramework,
    files: &[PathBuf],
    cwd: &Path,
) -> DcResult<ParsedTestRun> {
    if files.is_empty() {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "no JUnit XML report files found",
        ));
    }
    let mut combined_results = Vec::new();
    let mut total_duration = 0u64;
    for path in files {
        if let Ok(xml) = fs::read_to_string(path)
            && let Ok(parsed) = parse_junit_xml(run_id, framework, &xml, Some(cwd))
        {
            total_duration = total_duration.saturating_add(parsed.summary.duration_ms);
            combined_results.extend(parsed.results);
        }
    }
    if combined_results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "JUnit XML report files contained no test cases",
        ));
    }
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;
    for r in &combined_results {
        match r.status {
            crate::models::TestStatus::Passed => passed += 1,
            crate::models::TestStatus::Failed => failed += 1,
            crate::models::TestStatus::Skipped => skipped += 1,
            crate::models::TestStatus::Error => errors += 1,
            _ => {}
        }
    }
    Ok(ParsedTestRun {
        summary: crate::models::TestRunSummary {
            run_id: run_id.to_string(),
            framework: Some(framework),
            total: combined_results.len(),
            passed,
            failed,
            skipped,
            errors,
            duration_ms: total_duration,
            cancelled: false,
        },
        results: combined_results,
        events: Vec::new(),
    })
}

/// Discovers coverage files produced by Python (`coverage.py`), Java (`JaCoCo`), Go (`coverprofile`),
/// .NET (`Coverlet`), and PHPUnit in both `artifact_dir` and standard workspace locations.
pub fn discover_extended_coverage(
    workspace_root: &Path,
    artifact_dir: Option<&Path>,
) -> DcResult<Option<CoverageReport>> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = artifact_dir {
        candidates.push(dir.join(GO_COVER_FILE));
        candidates.push(dir.join(PYTEST_COV_JSON_FILE));
        candidates.push(dir.join(PHPUNIT_COV_FILE));
        // Coverlet drops `coverage.cobertura.xml` inside a GUID subfolder of `--results-directory`.
        if let Ok(entries) = fs::read_dir(dir) {
            for ent in entries.flatten() {
                let p = ent.path().join("coverage.cobertura.xml");
                if p.is_file() {
                    candidates.push(p);
                }
            }
        }
    }

    candidates.extend([
        workspace_root.join("coverage.json"),
        workspace_root.join("coverage.xml"),
        workspace_root.join("target/site/jacoco/jacoco.xml"),
        workspace_root.join("build/reports/jacoco/test/jacocoTestReport.xml"),
        workspace_root.join("jacoco.xml"),
        workspace_root.join("coverage.out"),
        workspace_root.join(".dc-test-coverage.out"),
        workspace_root.join("clover.xml"),
    ]);

    for candidate in candidates {
        if candidate.is_file()
            && let Ok(report) = load_coverage_file_in_workspace(&candidate, workspace_root)
        {
            return Ok(Some(report));
        }
    }

    Ok(None)
}

/// Prepares temporary artifact directory, resolved `TestCommandSpec`, and optional `go.mod`
/// module path off the Tokio async executor thread (`tokio::task::spawn_blocking`).
pub(crate) async fn prepare_test_run_blocking(
    request: crate::models::TestRunRequest,
    mut ctx: crate::registry::RunnerExecutionContext,
    has_custom_adapter: bool,
) -> DcResult<(
    crate::runner::TestCommandSpec,
    TempArtifactGuard,
    Option<PathBuf>,
    Option<String>,
)> {
    let needs_artifacts = has_custom_adapter
        || matches!(
            request.framework,
            TestFramework::Pytest
                | TestFramework::Unittest
                | TestFramework::GoTest
                | TestFramework::Dotnet
                | TestFramework::Phpunit
        );
    tokio::task::spawn_blocking(move || {
        let guard = if ctx.artifact_dir.is_none() && needs_artifacts {
            let dir = create_run_artifact_dir(&request.run_id)?;
            ctx.artifact_dir = Some(dir.clone());
            TempArtifactGuard(Some(dir))
        } else {
            TempArtifactGuard(None)
        };
        let spec = crate::runner::build_test_command_with_context(&request, &ctx)?;
        let go_module = if request.framework == TestFramework::GoTest {
            crate::coverage_ext::read_go_module_path(&spec.cwd)
        } else {
            None
        };
        if request.collect_coverage && request.framework == TestFramework::Cargo {
            let report_path = spec.cwd.join("target/dc-llvm-cov.json");
            if let Some(parent) = report_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::remove_file(&report_path);
        }
        if request.framework == TestFramework::Vitest && !request.watch {
            let _ = fs::remove_file(spec.cwd.join(".vitest/json/output.json"));
        }
        let art_dir = ctx.artifact_dir.clone();
        Ok((spec, guard, art_dir, go_module))
    })
    .await
    .map_err(|e| DcError::new(DcErrorCode::Internal, format!("test prep join error: {e}")))?
}

/// Runs post-execution coverage discovery and output parsing off the Tokio async executor thread.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn finalize_test_run_blocking(
    run_id: String,
    framework: TestFramework,
    collect_coverage: bool,
    cwd: PathBuf,
    stdout: String,
    stderr: String,
    exit_ok: bool,
    elapsed_ms: u64,
    artifact_dir: Option<PathBuf>,
    run_started_sys: SystemTime,
    custom_adapter: Option<std::sync::Arc<dyn TestRunnerAdapter>>,
) -> (Option<CoverageReport>, bool, ParsedTestRun) {
    tokio::task::spawn_blocking(move || {
        let mut cov_report = None;
        let mut inline_llvm_cov_only = false;
        if collect_coverage {
            if let Ok(report) = crate::coverage::parse_llvm_cov_json(&stdout) {
                inline_llvm_cov_only = true;
                cov_report = Some(report);
            } else if let Ok(Some(report)) =
                discover_extended_coverage(&cwd, artifact_dir.as_deref())
            {
                cov_report = Some(report);
            } else if let Ok(Some(report)) = crate::runner::discover_workspace_coverage(&cwd) {
                cov_report = Some(report);
            }
        }
        let raw = crate::registry::RawTestOutput {
            run_id: &run_id,
            cwd: &cwd,
            stdout: &stdout,
            stderr: &stderr,
            exit_ok,
            elapsed_ms,
            artifact_dir: artifact_dir.as_deref(),
        };
        let parsed = if inline_llvm_cov_only && exit_ok {
            ParsedTestRun {
                summary: crate::models::TestRunSummary {
                    run_id: run_id.clone(),
                    framework: Some(framework),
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
        } else if let Some(ref adapter) = custom_adapter {
            adapter
                .parse_output(&raw)
                .unwrap_or_else(|_| crate::runner::build_fallback_error_run(framework, &raw))
        } else {
            crate::runner::parse_output_for_framework(framework, &raw, run_started_sys)
        };
        (cov_report, inline_llvm_cov_only, parsed)
    })
    .await
    .unwrap_or_else(|_| {
        (
            None,
            false,
            ParsedTestRun {
                summary: crate::models::TestRunSummary {
                    run_id: String::new(),
                    framework: Some(framework),
                    total: 0,
                    passed: 0,
                    failed: 0,
                    skipped: 0,
                    errors: 1,
                    duration_ms: elapsed_ms,
                    cancelled: false,
                },
                results: Vec::new(),
                events: Vec::new(),
            },
        )
    })
}
