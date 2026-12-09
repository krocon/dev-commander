//! Unified structured test execution and `dc-arch`-backed affected-test planning for the
//! AI Agent Test Loop (`crates/dc-ai` `run_tests`, `crates/dc-mcp` `ide_run_tests`, and
//! Agent Sessions `015` Tests-Gate).

use crate::discovery_ext::{DiscoveryOptions, discover_workspace_tests_with_options};
use crate::live::{DEFAULT_LIVE_DEBOUNCE_MS, plan_affected_tests};
use crate::models::{
    AffectedTestTarget, AssertionDiff, ImpactReason, LiveTestingPlan, StackFrame, TestCaseResult,
    TestFramework, TestNode, TestNodeKind, TestRunEvent, TestRunRequest, TestRunScope,
    TestRunSummary, TestStatus, normalize_rel_path,
};
use crate::parsers::strip_ansi_codes;
use crate::registry::RunnerExecutionContext;
use crate::runner::run_tests_streaming_with_context;
use dc_arch::{compute_impact_analysis, extract_file_import_graph};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Default maximum number of detailed failures included in a [`StructuredTestRunReport`].
pub const DEFAULT_MAX_STRUCTURED_FAILURES: usize = 25;
/// Default maximum number of stack frames retained per failed test.
pub const DEFAULT_MAX_STACK_FRAMES: usize = 8;
/// Maximum character length for a fallback failure excerpt when no stack frames exist.
const MAX_FAILURE_EXCERPT_CHARS: usize = 600;

/// Input specification for [`execute_structured_test_run`], shared across Built-in Agent
/// `run_tests`, IDE-MCP `ide_run_tests`, and Agent Sessions `015` Tests-Gate.
#[derive(Debug, Clone)]
pub struct StructuredTestRunRequest {
    pub workspace_root: PathBuf,
    pub filter: Option<String>,
    pub file_path: Option<String>,
    pub framework: Option<TestFramework>,
    pub runner_id: Option<String>,
    pub scope: Option<TestRunScope>,
    pub changed_files: Vec<String>,
    pub affected: bool,
    pub failed_only: bool,
    pub max_failures: usize,
    pub max_stack_frames: usize,
    pub workspace_trusted: bool,
    pub source_workspace_root: Option<PathBuf>,
}

impl StructuredTestRunRequest {
    pub fn new(workspace_root: PathBuf) -> Self {
        Self {
            workspace_root,
            filter: None,
            file_path: None,
            framework: None,
            runner_id: None,
            scope: None,
            changed_files: Vec::new(),
            affected: false,
            failed_only: false,
            max_failures: DEFAULT_MAX_STRUCTURED_FAILURES,
            max_stack_frames: DEFAULT_MAX_STACK_FRAMES,
            workspace_trusted: true,
            source_workspace_root: None,
        }
    }
}

/// Compact, structured representation of a single test failure for AI agents and quality gates
/// (message, Expected/Actual diff, truncated stack trace — never raw console dumps).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StructuredTestFailure {
    pub test_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    pub status: TestStatus,
    pub duration_ms: u64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub diff: Option<AssertionDiff>,
    #[serde(default)]
    pub stack_trace: Vec<StackFrame>,
    pub stack_trace_truncated: bool,
    pub omitted_frames: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub excerpt: Option<String>,
}

/// Structured test-run outcome returned identically by Built-in Agent `run_tests`,
/// IDE-MCP `ide_run_tests`, and Agent Sessions `015` Tests-Gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StructuredTestRunReport {
    pub run_id: String,
    pub framework: TestFramework,
    pub scope: TestRunScope,
    pub passed: bool,
    pub summary: TestRunSummary,
    #[serde(default)]
    pub affected_files: Vec<String>,
    #[serde(default)]
    pub failures: Vec<StructuredTestFailure>,
    pub omitted_failures: usize,
}

/// Computes affected tests for `changed_files` by combining `dc-arch`'s multi-language file
/// import graph (`compute_impact_analysis`) with `dc-test::plan_affected_tests` and polyglot
/// naming conventions (Python, Java, Go, C#, PHP, TS/JS, Rust).
pub fn plan_affected_tests_with_arch(
    changed_files: &[String],
    workspace_root: &Path,
    discovered_tests: &[TestNode],
) -> DcResult<LiveTestingPlan> {
    let mut base = plan_affected_tests(changed_files, workspace_root, discovered_tests)?;
    if base.changed_files.is_empty() || discovered_tests.is_empty() {
        return Ok(base);
    }

    let mut discovered_by_file: BTreeMap<String, (TestFramework, Vec<String>)> = BTreeMap::new();
    collect_test_files_map(discovered_tests, &mut discovered_by_file);
    if discovered_by_file.is_empty() {
        return Ok(base);
    }

    let mut targets_by_file: BTreeMap<String, AffectedTestTarget> = base
        .targets
        .into_iter()
        .map(|t| (t.test_file.clone(), t))
        .collect();

    let mut add_target = |test_file: &str, reason: ImpactReason, trigger: &str| {
        let Some((fw, ids)) = discovered_by_file.get(test_file) else {
            return;
        };
        let entry = targets_by_file
            .entry(test_file.to_string())
            .or_insert_with(|| AffectedTestTarget {
                test_file: test_file.to_string(),
                framework: *fw,
                test_ids: ids.clone(),
                reason,
                triggered_by: Vec::new(),
            });
        if reason < entry.reason {
            entry.reason = reason;
        }
        if !entry.triggered_by.iter().any(|t| t == trigger) {
            entry.triggered_by.push(trigger.to_string());
        }
    };

    // 1. Run `dc-arch` file-import graph impact analysis across all supported languages.
    if let Ok(arch_graph) = extract_file_import_graph(workspace_root) {
        for changed in &base.changed_files {
            let impact = compute_impact_analysis(changed, &arch_graph.nodes, &arch_graph.edges);
            for candidate in impact
                .affected_tests
                .iter()
                .chain(impact.transitive_dependents.iter())
            {
                let norm = normalize_rel_path(candidate);
                if discovered_by_file.contains_key(&norm) {
                    add_target(&norm, ImpactReason::ArchImportGraph, changed);
                }
            }
        }
    }

    // 2. Polyglot naming conventions & same-directory package rules (Python, Java, Go, C#, PHP).
    for changed in &base.changed_files {
        for test_file in discovered_by_file.keys() {
            if test_file == changed {
                continue;
            }
            if matches_polyglot_test_convention(changed, test_file) {
                add_target(test_file, ImpactReason::NamingConvention, changed);
            }
        }
    }

    let mut affected_files = Vec::with_capacity(targets_by_file.len());
    let mut affected_test_ids = BTreeSet::new();
    let mut frameworks = BTreeSet::new();
    let mut targets = Vec::with_capacity(targets_by_file.len());

    for (test_file, mut target) in targets_by_file {
        target.triggered_by.sort();
        affected_files.push(test_file);
        frameworks.insert(target.framework);
        for id in &target.test_ids {
            affected_test_ids.insert(id.clone());
        }
        targets.push(target);
    }

    base.affected_files = affected_files;
    base.affected_test_ids = affected_test_ids.into_iter().collect();
    base.frameworks = frameworks.into_iter().collect();
    base.targets = targets;
    base.debounce_ms = DEFAULT_LIVE_DEBOUNCE_MS;
    Ok(base)
}

fn collect_test_files_map(
    nodes: &[TestNode],
    out: &mut BTreeMap<String, (TestFramework, Vec<String>)>,
) {
    for node in nodes {
        match node.kind {
            TestNodeKind::File => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let mut leafs = Vec::new();
                    node.collect_tests(&mut leafs);
                    let entry = out
                        .entry(norm)
                        .or_insert_with(|| (node.framework, Vec::new()));
                    for leaf in leafs {
                        if !entry.1.contains(&leaf.id) {
                            entry.1.push(leaf.id.clone());
                        }
                    }
                }
            }
            TestNodeKind::Test => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let entry = out
                        .entry(norm)
                        .or_insert_with(|| (node.framework, Vec::new()));
                    if !entry.1.contains(&node.id) {
                        entry.1.push(node.id.clone());
                    }
                }
            }
            _ => collect_test_files_map(&node.children, out),
        }
    }
}

fn matches_polyglot_test_convention(changed: &str, test_file: &str) -> bool {
    let c_path = Path::new(changed);
    let t_path = Path::new(test_file);
    let c_ext = c_path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let t_ext = t_path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if c_ext != t_ext {
        return false;
    }
    let Some(c_stem) = c_path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some(t_stem) = t_path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };

    match c_ext {
        // Python: `pkg/calc.py` -> `tests/test_calc.py` or `pkg/calc_test.py`
        "py" => t_stem == format!("test_{c_stem}") || t_stem == format!("{c_stem}_test"),
        // Java: `src/main/java/com/x/Calc.java` -> `src/test/java/com/x/CalcTest.java` / `CalcTests.java`
        "java" => {
            t_stem == format!("{c_stem}Test")
                || t_stem == format!("{c_stem}Tests")
                || t_stem == format!("{c_stem}IT")
        }
        // Go: same directory `calc.go` -> `*_test.go` in same package directory
        "go" => !changed.ends_with("_test.go") && c_path.parent() == t_path.parent(),
        // C#: `Calc.cs` -> `CalcTest.cs` / `CalcTests.cs`
        "cs" => t_stem == format!("{c_stem}Test") || t_stem == format!("{c_stem}Tests"),
        // PHP: `Calc.php` -> `CalcTest.php`
        "php" => t_stem == format!("{c_stem}Test"),
        _ => false,
    }
}

/// Converts a raw [`TestCaseResult`] into a bounded [`StructuredTestFailure`] with truncated
/// stack trace (prioritizing workspace-local frames) and no raw console spam.
pub fn build_structured_failure(
    case: &TestCaseResult,
    workspace_root: &Path,
    max_stack_frames: usize,
) -> StructuredTestFailure {
    let max_frames = max_stack_frames.max(1);
    let ws_norm = normalize_rel_path(&workspace_root.to_string_lossy())
        .trim_end_matches('/')
        .to_string();

    let (message, diff, raw_frames, detail_line, raw_trace) = match &case.failure {
        Some(f) => (
            strip_ansi_codes(&f.message),
            f.diff.clone(),
            f.stack_frames.clone(),
            f.line,
            f.raw_trace.clone(),
        ),
        None => (
            "Test failed".to_string(),
            None,
            Vec::new(),
            None,
            case.stderr.clone().or_else(|| case.stdout.clone()),
        ),
    };

    // Prioritize workspace frames ahead of stdlib/site-packages/node_modules frames.
    let mut workspace_frames = Vec::new();
    let mut external_frames = Vec::new();
    for mut frame in raw_frames {
        if !ws_norm.is_empty() {
            let prefix = format!("{ws_norm}/");
            if let Some(rel) = frame.file_path.strip_prefix(&prefix) {
                frame.file_path = normalize_rel_path(rel);
            }
        }
        let is_external = frame.file_path.contains("node_modules/")
            || frame.file_path.contains("site-packages/")
            || frame.file_path.contains("/usr/lib/")
            || frame.file_path.starts_with("node:")
            || frame.file_path.starts_with("java.")
            || frame.file_path.starts_with("org.junit.");
        if is_external {
            external_frames.push(frame);
        } else {
            workspace_frames.push(frame);
        }
    }

    let total_frames = workspace_frames.len() + external_frames.len();
    let mut selected_frames = Vec::with_capacity(total_frames.min(max_frames));
    for f in workspace_frames.into_iter().chain(external_frames) {
        if selected_frames.len() >= max_frames {
            break;
        }
        selected_frames.push(f);
    }
    let omitted_frames = total_frames.saturating_sub(selected_frames.len());
    let stack_trace_truncated = omitted_frames > 0;

    // Only emit a short excerpt when no structured frames AND no diff were extracted.
    let excerpt = if selected_frames.is_empty() && diff.is_none() {
        raw_trace
            .map(|t| strip_ansi_codes(&t))
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && t != message.trim())
            .map(|t| truncate_chars(&t, MAX_FAILURE_EXCERPT_CHARS))
    } else {
        None
    };

    let line = case
        .line
        .or(detail_line)
        .or_else(|| selected_frames.first().and_then(|f| f.line));
    let file_path = case
        .file_path
        .clone()
        .or_else(|| selected_frames.first().map(|f| f.file_path.clone()));

    StructuredTestFailure {
        test_id: case.test_id.clone(),
        name: case.full_name.clone(),
        file_path,
        line,
        status: case.status,
        duration_ms: case.duration_ms,
        message,
        diff,
        stack_trace: selected_frames,
        stack_trace_truncated,
        omitted_frames,
        excerpt,
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push_str(" ... [truncated]");
        s
    }
}

/// Runs workspace tests and returns a unified [`StructuredTestRunReport`] with structured
/// failures (message, Expected/Actual diff, truncated stack trace) and optional `dc-arch`
/// affected-test selection.
///
/// This is the single canonical execution engine used by:
/// - Built-in Agent tool `run_tests` (`dc-ai` / `ai_commands.rs`)
/// - IDE-MCP-Server tool `ide_run_tests` (`dc-mcp` / `mcp_commands.rs`)
/// - Agent Sessions `015` Tests-Gate (`session_commands.rs`)
pub async fn execute_structured_test_run(
    req: &StructuredTestRunRequest,
    cancel: Arc<AtomicBool>,
) -> DcResult<StructuredTestRunReport> {
    if !req.workspace_trusted {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to execute tests in Restricted Mode: trust this workspace first",
            &req.workspace_root,
        ));
    }
    let ws = req.workspace_root.clone();
    let opts = DiscoveryOptions {
        workspace_trusted: req.workspace_trusted,
        allow_live_collect: req.workspace_trusted,
        explicit_python_path: None,
    };

    let discovery = {
        let ws_disc = ws.clone();
        tokio::task::spawn_blocking(move || discover_workspace_tests_with_options(&ws_disc, &opts))
            .await
            .map_err(|e| {
                DcError::new(DcErrorCode::Internal, format!("discovery join error: {e}"))
            })??
    };

    // Determine affected files when `affected == true` or `changed_files` is non-empty.
    let mut affected_files: Vec<String> = Vec::new();
    let mut affected_framework: Option<TestFramework> = None;
    let use_affected =
        req.affected || req.scope == Some(TestRunScope::Affected) || !req.changed_files.is_empty();

    if use_affected && !req.changed_files.is_empty() {
        let changed = req.changed_files.clone();
        let ws_plan = ws.clone();
        let roots = discovery.roots.clone();
        let plan = tokio::task::spawn_blocking(move || {
            plan_affected_tests_with_arch(&changed, &ws_plan, &roots)
        })
        .await
        .map_err(|e| DcError::new(DcErrorCode::Internal, format!("affected plan error: {e}")))??;

        affected_files = plan.affected_files;
        affected_framework = plan.frameworks.first().copied();
    }

    // Resolve target framework: explicit > file_path language > affected > framework with tests > first detected.
    let chosen_framework = req
        .framework
        .or_else(|| {
            req.file_path
                .as_deref()
                .and_then(|fp| infer_framework_for_file(fp, &discovery.frameworks))
        })
        .or(affected_framework)
        .or_else(|| {
            discovery
                .roots
                .iter()
                .find(|r| r.count_tests() > 0)
                .map(|r| r.framework)
        })
        .or_else(|| discovery.frameworks.first().map(|f| f.framework))
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No supported test framework detected in workspace",
            )
        })?;

    let mut target_files = Vec::new();
    if let Some(ref fp) = req.file_path
        && !fp.trim().is_empty()
    {
        target_files.push(normalize_rel_path(fp));
    } else if !affected_files.is_empty() {
        target_files = affected_files.clone();
    }

    let scope = if let Some(explicit_scope) = req.scope {
        explicit_scope
    } else if req.failed_only {
        TestRunScope::FailedOnly
    } else if use_affected && !target_files.is_empty() {
        TestRunScope::Affected
    } else if !target_files.is_empty() {
        TestRunScope::File
    } else if req.filter.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        TestRunScope::SingleTest
    } else {
        TestRunScope::All
    };

    let run_id = format!(
        "structured-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );

    // If caller explicitly requested affected tests for changed files and `dc-arch` found 0 affected
    // test files (and no explicit file/filter override), return an honest empty pass immediately.
    if use_affected
        && !req.changed_files.is_empty()
        && affected_files.is_empty()
        && req.file_path.is_none()
        && req.filter.is_none()
    {
        let summary = TestRunSummary {
            run_id: run_id.clone(),
            framework: Some(chosen_framework),
            total: 0,
            passed: 0,
            failed: 0,
            skipped: 0,
            errors: 0,
            duration_ms: 0,
            cancelled: false,
        };
        return Ok(StructuredTestRunReport {
            run_id,
            framework: chosen_framework,
            scope: TestRunScope::Affected,
            passed: true,
            summary,
            affected_files: Vec::new(),
            failures: Vec::new(),
            omitted_failures: 0,
        });
    }

    let test_req = TestRunRequest {
        run_id: run_id.clone(),
        workspace_root: ws.to_string_lossy().into_owned(),
        framework: chosen_framework,
        runner_id: req.runner_id.clone(),
        scope,
        target_files,
        test_name_pattern: req
            .filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };

    let exec_ctx = RunnerExecutionContext {
        workspace_trusted: req.workspace_trusted,
        artifact_dir: None,
        source_workspace_root: req.source_workspace_root.clone(),
        explicit_python_path: None,
    };

    let mut failed_cases: Vec<TestCaseResult> = Vec::new();
    let summary = run_tests_streaming_with_context(&test_req, &exec_ctx, cancel, |ev| {
        if let TestRunEvent::TestFinished {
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
        } = ev
            && matches!(status, TestStatus::Failed | TestStatus::Error)
        {
            let case = TestCaseResult {
                test_id,
                full_name,
                file_path,
                line,
                status,
                duration_ms,
                failure,
                stdout,
                stderr,
            };
            if let Some(existing) = failed_cases.iter_mut().find(|c| {
                c.test_id == case.test_id
                    || (c.full_name == case.full_name
                        && (c.file_path == case.file_path
                            || c.file_path.is_none()
                            || case.file_path.is_none())
                        && c.test_id
                            .split(':')
                            .take(2)
                            .eq(case.test_id.split(':').take(2)))
            }) {
                if case.failure.is_some() || existing.failure.is_none() {
                    *existing = case;
                }
            } else {
                failed_cases.push(case);
            }
        }
    })
    .await?;

    // Drop bare streaming container failures (e.g. Go parent test) when a subtest failed with detail.
    let subtest_parents: BTreeSet<String> = failed_cases
        .iter()
        .filter_map(|c| c.full_name.rsplit_once('/').map(|(p, _)| p.to_string()))
        .collect();
    failed_cases.retain(|c| !(c.failure.is_none() && subtest_parents.contains(&c.full_name)));

    // Sort detailed failures ahead of bare failures so agent reports always surface actionable diffs first.
    failed_cases.sort_by_key(|c| u8::from(c.failure.is_none()));

    let max_failures = req.max_failures.max(1);
    let max_frames = req.max_stack_frames.max(1);
    let total_failed_cases = failed_cases.len();
    let failures: Vec<StructuredTestFailure> = failed_cases
        .into_iter()
        .take(max_failures)
        .map(|case| build_structured_failure(&case, &ws, max_frames))
        .collect();
    let omitted_failures = total_failed_cases.saturating_sub(failures.len());

    let passed = !summary.cancelled
        && summary.failed == 0
        && summary.errors == 0
        && failures.is_empty()
        && (summary.passed > 0 || summary.total > 0 || scope == TestRunScope::Affected);

    Ok(StructuredTestRunReport {
        run_id,
        framework: chosen_framework,
        scope,
        passed,
        summary,
        affected_files,
        failures,
        omitted_failures,
    })
}

fn infer_framework_for_file(
    rel_file: &str,
    detected: &[crate::models::DetectedFramework],
) -> Option<TestFramework> {
    let ext = Path::new(rel_file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "py" => detected
            .iter()
            .find(|d| d.framework.is_python())
            .map(|d| d.framework)
            .or(Some(TestFramework::Pytest)),
        "java" => detected
            .iter()
            .find(|d| d.framework.is_java())
            .map(|d| d.framework)
            .or(Some(TestFramework::JunitMaven)),
        "go" => Some(TestFramework::GoTest),
        "rs" => detected
            .iter()
            .find(|d| d.framework.is_rust())
            .map(|d| d.framework)
            .or(Some(TestFramework::Cargo)),
        "cs" | "fs" => Some(TestFramework::Dotnet),
        "php" => Some(TestFramework::Phpunit),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => detected
            .iter()
            .find(|d| d.framework.is_js_ts())
            .map(|d| d.framework),
        _ => None,
    }
}

/// Formats a compact, readable summary string for gate logs (never raw multi-page console dumps).
pub fn format_structured_report_summary(report: &StructuredTestRunReport) -> String {
    if report.failures.is_empty() {
        return format!(
            "{}: {} passed, {} failed, {} skipped (total {}, {}ms)",
            report.framework.as_str(),
            report.summary.passed,
            report.summary.failed,
            report.summary.skipped,
            report.summary.total,
            report.summary.duration_ms
        );
    }

    let mut lines = Vec::new();
    for f in &report.failures {
        let loc = match (&f.file_path, f.line) {
            (Some(fp), Some(ln)) => format!(" ({fp}:{ln})"),
            (Some(fp), None) => format!(" ({fp})"),
            _ => String::new(),
        };
        lines.push(format!("FAIL {}{}: {}", f.name, loc, f.message));
        if let Some(ref diff) = f.diff {
            lines.push(format!(
                "  expected: {} | actual: {}",
                diff.expected, diff.actual
            ));
        }
        for frame in f.stack_trace.iter().take(4) {
            lines.push(format!(
                "    at {} ({}:{})",
                frame.function_name.as_deref().unwrap_or("<frame>"),
                frame.file_path,
                frame.line.unwrap_or(1)
            ));
        }
    }
    if report.omitted_failures > 0 {
        lines.push(format!("... +{} more failure(s)", report.omitted_failures));
    }
    lines.join("\n")
}
