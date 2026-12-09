use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported test runner frameworks across JS/TS, Rust, Python, Java, Go, .NET, and PHP workspaces.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum TestFramework {
    Vitest,
    Jest,
    Playwright,
    Node,
    Cargo,
    Nextest,
    Pytest,
    Unittest,
    JunitMaven,
    JunitGradle,
    GoTest,
    Dotnet,
    Phpunit,
}

impl TestFramework {
    /// Returns the canonical camelCase identifier for the framework.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vitest => "vitest",
            Self::Jest => "jest",
            Self::Playwright => "playwright",
            Self::Node => "node",
            Self::Cargo => "cargo",
            Self::Nextest => "nextest",
            Self::Pytest => "pytest",
            Self::Unittest => "unittest",
            Self::JunitMaven => "junitMaven",
            Self::JunitGradle => "junitGradle",
            Self::GoTest => "goTest",
            Self::Dotnet => "dotnet",
            Self::Phpunit => "phpunit",
        }
    }

    /// Parses a user/agent framework hint (case-insensitive, aliases supported).
    pub fn from_hint(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "vitest" => Some(Self::Vitest),
            "jest" => Some(Self::Jest),
            "playwright" | "pw" => Some(Self::Playwright),
            "node" | "node-test" | "nodetest" | "node_test" => Some(Self::Node),
            "cargo" | "rust" | "cargo-test" => Some(Self::Cargo),
            "nextest" | "cargo-nextest" => Some(Self::Nextest),
            "pytest" | "python" | "py" => Some(Self::Pytest),
            "unittest" | "py-unittest" | "python-unittest" => Some(Self::Unittest),
            "junit" | "junit5" | "junit-maven" | "junitmaven" | "maven" | "mvn" | "surefire" => {
                Some(Self::JunitMaven)
            }
            "junit-gradle" | "junitgradle" | "gradle" => Some(Self::JunitGradle),
            "go" | "gotest" | "go-test" | "go_test" | "golang" => Some(Self::GoTest),
            "dotnet" | "dotnet-test" | "xunit" | "nunit" | "mstest" | "csharp" | "c#" => {
                Some(Self::Dotnet)
            }
            "phpunit" | "php" => Some(Self::Phpunit),
            _ => None,
        }
    }

    /// Returns true if this framework executes Rust tests.
    pub fn is_rust(self) -> bool {
        matches!(self, Self::Cargo | Self::Nextest)
    }

    /// Returns true if this framework executes JavaScript/TypeScript tests.
    pub fn is_js_ts(self) -> bool {
        matches!(
            self,
            Self::Vitest | Self::Jest | Self::Playwright | Self::Node
        )
    }

    /// Returns true if this framework executes Python tests.
    pub fn is_python(self) -> bool {
        matches!(self, Self::Pytest | Self::Unittest)
    }

    /// Returns true if this framework executes Java JUnit tests.
    pub fn is_java(self) -> bool {
        matches!(self, Self::JunitMaven | Self::JunitGradle)
    }

    /// Returns true if this framework executes Go tests.
    pub fn is_go(self) -> bool {
        matches!(self, Self::GoTest)
    }

    /// Returns true if this framework executes .NET tests.
    pub fn is_dotnet(self) -> bool {
        matches!(self, Self::Dotnet)
    }

    /// Returns true if this framework executes PHPUnit tests.
    pub fn is_php(self) -> bool {
        matches!(self, Self::Phpunit)
    }

    /// Returns true if this runner supports a native `--watch` / `--continuous` mode.
    pub fn supports_watch(self) -> bool {
        matches!(
            self,
            Self::Vitest | Self::Jest | Self::Node | Self::JunitGradle | Self::Dotnet
        )
    }
}

impl fmt::Display for TestFramework {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Hierarchical level of a node in the Test Explorer tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TestNodeKind {
    Workspace,
    Package,
    File,
    Suite,
    Test,
}

/// Execution state of a discovered test or suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TestStatus {
    Pending,
    Running,
    Passed,
    Failed,
    Skipped,
    Error,
}

/// Structured stack frame extracted from a test failure or panic trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "TestStackFrame")]
#[serde(rename_all = "camelCase")]
pub struct StackFrame {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub function_name: Option<String>,
    pub file_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub column: Option<u32>,
    pub raw: String,
}

/// Structured expected vs. actual assertion diff for `<dc-file-compare>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AssertionDiff {
    pub expected: String,
    pub actual: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub operator: Option<String>,
}

/// Detailed failure information attached to a failed test result or node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestFailureDetail {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub diff: Option<AssertionDiff>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack_frames: Vec<StackFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub raw_trace: Option<String>,
}

/// A hierarchical node in the Test Explorer (`Workspace > Package > File > Suite > Test`).
///
/// `line` and `column` are 1-based source positions used for editor gutter icons and CodeLens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestNode {
    pub id: String,
    pub label: String,
    pub full_name: String,
    pub kind: TestNodeKind,
    pub framework: TestFramework,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub runner_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub column: Option<u32>,
    pub status: TestStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub failure: Option<TestFailureDetail>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TestNode>,
}

impl TestNode {
    /// Counts all leaf `TestNodeKind::Test` descendants (including `self`).
    pub fn count_tests(&self) -> usize {
        let own = usize::from(self.kind == TestNodeKind::Test);
        own + self
            .children
            .iter()
            .map(TestNode::count_tests)
            .sum::<usize>()
    }

    /// Counts all `TestNodeKind::Suite` descendants (including `self`).
    pub fn count_suites(&self) -> usize {
        let own = usize::from(self.kind == TestNodeKind::Suite);
        own + self
            .children
            .iter()
            .map(TestNode::count_suites)
            .sum::<usize>()
    }

    /// Collects references to all leaf `TestNodeKind::Test` nodes in tree order.
    pub fn collect_tests<'a>(&'a self, out: &mut Vec<&'a TestNode>) {
        if self.kind == TestNodeKind::Test {
            out.push(self);
        }
        for child in &self.children {
            child.collect_tests(out);
        }
    }
}

/// Framework detected during workspace scanning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DetectedFramework {
    pub framework: TestFramework,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub runner_id: Option<String>,
    pub config_path: String,
    pub root_dir: String,
}

/// Complete static test discovery snapshot for a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestDiscoveryResult {
    pub workspace_root: String,
    pub frameworks: Vec<DetectedFramework>,
    pub roots: Vec<TestNode>,
    pub total_files: usize,
    pub total_suites: usize,
    pub total_tests: usize,
}

/// Execution scope requested by the UI or Live Unit Testing engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TestRunScope {
    All,
    File,
    Suite,
    SingleTest,
    FailedOnly,
    Affected,
}

/// Parameters for launching a test run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestRunRequest {
    pub run_id: String,
    pub workspace_root: String,
    pub framework: TestFramework,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub runner_id: Option<String>,
    pub scope: TestRunScope,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub test_name_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_ids: Vec<String>,
    #[serde(default)]
    pub collect_coverage: bool,
    #[serde(default)]
    pub watch: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_args: Vec<String>,
}

/// Stream identifier for raw test runner output lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

/// Aggregate counters for a completed or cancelled test run.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestRunSummary {
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub framework: Option<TestFramework>,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub errors: usize,
    pub duration_ms: u64,
    pub cancelled: bool,
}

/// Streaming event emitted during a test run (mapped to `tauri::ipc::Channel<TestRunEvent>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TestRunEvent {
    RunStarted {
        run_id: String,
        framework: TestFramework,
        #[serde(skip_serializing_if = "Option::is_none")]
        total_planned: Option<usize>,
    },
    TestStarted {
        run_id: String,
        test_id: String,
        full_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    TestFinished {
        run_id: String,
        test_id: String,
        full_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        status: TestStatus,
        duration_ms: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        failure: Option<TestFailureDetail>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stdout: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stderr: Option<String>,
    },
    Output {
        run_id: String,
        stream: OutputStream,
        line: String,
    },
    CoverageReady {
        run_id: String,
        report: CoverageReport,
    },
    RunFinished {
        run_id: String,
        summary: TestRunSummary,
    },
    RunCancelled {
        run_id: String,
        summary: TestRunSummary,
    },
}

/// Individual test outcome recorded by a parser or runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCaseResult {
    pub test_id: String,
    pub full_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub status: TestStatus,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<TestFailureDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
}

/// Persisted snapshot of one historical test run for trend and flaky analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestHistoryEntry {
    pub run_id: String,
    pub timestamp: String,
    pub framework: TestFramework,
    pub summary: TestRunSummary,
    pub results: Vec<TestCaseResult>,
}

/// Stability classification derived across multiple `TestHistoryEntry` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TestStability {
    StablePass,
    StableFail,
    Regression,
    Fixed,
    Flaky,
    Unknown,
}

/// Stability metrics for a single test across recent runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlakyTestEntry {
    pub test_id: String,
    pub full_name: String,
    pub total_runs: usize,
    pub pass_count: usize,
    pub fail_count: usize,
    pub transitions: usize,
    pub flake_rate: f64,
    pub stability: TestStability,
    pub latest_status: TestStatus,
}

/// Visual coverage state for an individual source line in the editor gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LineCoverageStatus {
    Covered,
    Partial,
    Uncovered,
}

/// Per-line hit count and branch status used for editor gutter decorations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LineCoverageHit {
    pub line: u32,
    pub hits: u64,
    pub status: LineCoverageStatus,
    pub branches_total: u32,
    pub branches_covered: u32,
}

/// Individual branch execution record (`BRDA` / Istanbul branch arm / LLVM branch region).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchCoverageHit {
    pub line: u32,
    pub block: u32,
    pub branch: u32,
    pub hits: u64,
}

/// Detailed line, branch, and function coverage for a single source file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FileCoverage {
    pub file_path: String,
    pub lines: Vec<LineCoverageHit>,
    pub branches: Vec<BranchCoverageHit>,
    pub lines_total: usize,
    pub lines_covered: usize,
    pub lines_partial: usize,
    pub branches_total: usize,
    pub branches_covered: usize,
    pub functions_total: usize,
    pub functions_covered: usize,
    pub line_pct: f64,
    pub branch_pct: f64,
    pub function_pct: f64,
    pub uncovered_lines: Vec<u32>,
}

/// Flat row DTO optimized for the virtualized GuiExpert Table Coverage grid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CoverageSummaryRow {
    pub file_path: String,
    pub lines_covered: usize,
    pub lines_total: usize,
    pub line_pct: f64,
    pub branches_covered: usize,
    pub branches_total: usize,
    pub branch_pct: f64,
    pub functions_covered: usize,
    pub functions_total: usize,
    pub function_pct: f64,
    pub uncovered_lines: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub first_uncovered_line: Option<u32>,
}

/// Source format parsed into a unified `CoverageReport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CoverageFormat {
    Lcov,
    IstanbulJson,
    LlvmCovJson,
    CoveragePyJson,
    CoberturaXml,
    JacocoXml,
    GoCoverProfile,
}

/// Unified code coverage report across LCOV, Istanbul/V8 JSON, and `cargo-llvm-cov` JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CoverageReport {
    pub format: CoverageFormat,
    pub files: Vec<FileCoverage>,
    pub summary_rows: Vec<CoverageSummaryRow>,
    pub total_lines: usize,
    pub covered_lines: usize,
    pub total_branches: usize,
    pub covered_branches: usize,
    pub total_functions: usize,
    pub covered_functions: usize,
    pub line_pct: f64,
    pub branch_pct: f64,
    pub function_pct: f64,
}

/// Reason a test file was selected by the Live Unit Testing planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImpactReason {
    TestFileModified,
    NamingConvention,
    ImportDependency,
    ArchImportGraph,
    RustModuleOwnership,
    RustCrateMembership,
    ConfigFallback,
}

/// A single test file target scheduled by Live Unit Testing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedTestTarget {
    pub test_file: String,
    pub framework: TestFramework,
    pub test_ids: Vec<String>,
    pub reason: ImpactReason,
    pub triggered_by: Vec<String>,
}

/// Minimal test re-run plan computed from saved/changed workspace files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTestingPlan {
    pub changed_files: Vec<String>,
    pub affected_files: Vec<String>,
    pub affected_test_ids: Vec<String>,
    pub targets: Vec<AffectedTestTarget>,
    pub frameworks: Vec<TestFramework>,
    pub full_rerun_required: bool,
    pub debounce_ms: u64,
}

/// Normalizes a filesystem path string to forward slashes for deterministic cross-platform IDs.
pub fn normalize_rel_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

/// Computes a percentage rounded to two decimal places; returns `100.0` when `total == 0`.
pub fn round_percentage(covered: usize, total: usize) -> f64 {
    if total == 0 {
        return 100.0;
    }
    ((covered as f64 * 10_000.0) / total as f64).round() / 100.0
}
