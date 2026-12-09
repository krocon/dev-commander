//! Unified test discovery, runner registry, streaming runner parsing, Live Unit Testing,
//! code coverage, and structured agent test-loop engine (`crates/dc-test`).

pub mod coverage;
pub mod coverage_ext;
pub mod declarative_runner;
pub mod discovery;
pub mod discovery_ext;
pub mod discovery_polyglot;
pub mod live;
pub mod models;
pub mod parsers;
pub mod parsers_ext;
pub mod parsers_go_dotnet;
pub mod registry;
pub mod runner;
pub mod runners_artifacts;
pub mod runners_ext;
pub mod structured;
pub mod xml_util;

pub use coverage::{
    load_coverage_file, load_coverage_file_in_workspace, parse_coverage_auto,
    parse_coverage_auto_in_workspace, parse_istanbul_json, parse_lcov, parse_llvm_cov_json,
};
pub use coverage_ext::{
    parse_cobertura_xml, parse_coverage_py_json, parse_go_coverprofile, parse_jacoco_xml,
    read_go_module_path,
};
pub use declarative_runner::{
    discover_declarative_pack_tests, is_ignored_polyglot_watch_dir, should_rediscover_on_change,
    validate_declarative_descriptor, validate_declarative_program, validate_declarative_runner_id,
};
pub use discovery::{
    detect_frameworks, discover_workspace_tests, parse_rust_tests, parse_ts_js_tests,
};
pub use discovery_ext::{
    DiscoveryOptions, collect_pytest_nodeids, detect_extended_frameworks,
    discover_workspace_tests_with_options, parse_pytest_collect_output, parse_python_tests,
};
pub use discovery_polyglot::{
    parse_csharp_tests, parse_go_tests, parse_java_tests, parse_php_tests,
};
pub use live::{
    DEFAULT_LIVE_DEBOUNCE_MS, IncrementalImportGraph, LiveTestWatcher, extract_ts_js_imports,
    plan_affected_tests, plan_affected_tests_incremental,
};
pub use models::{
    AffectedTestTarget, AssertionDiff, BranchCoverageHit, CoverageFormat, CoverageReport,
    CoverageSummaryRow, DetectedFramework, FileCoverage, FlakyTestEntry, ImpactReason,
    LineCoverageHit, LineCoverageStatus, LiveTestingPlan, OutputStream, StackFrame, TestCaseResult,
    TestDiscoveryResult, TestFailureDetail, TestFramework, TestHistoryEntry, TestNode,
    TestNodeKind, TestRunEvent, TestRunRequest, TestRunScope, TestRunSummary, TestStability,
    TestStatus, normalize_rel_path, round_percentage,
};
pub use parsers::{
    CargoStreamLine, ParsedTestRun, analyze_test_history, append_history_entry, detect_flaky_tests,
    detect_regressions, extract_js_assertion_diff, extract_rust_assertion_diff,
    parse_cargo_test_line, parse_cargo_test_output, parse_jest_json, parse_nextest_line,
    parse_nextest_output, parse_node_test_line, parse_node_test_output, parse_playwright_json,
    parse_rust_failure_block, parse_vitest_json, strip_ansi_codes,
};
pub use parsers_ext::{
    extract_java_assertion_diff, extract_java_stack_frames, extract_python_assertion_diff,
    extract_python_stack_frames, parse_junit_xml, parse_pytest_stream_line,
    parse_pytest_text_output, parse_unittest_output,
};
pub use parsers_go_dotnet::{
    extract_go_assertion_diff, extract_go_stack_frames, parse_dotnet_trx_xml,
    parse_go_test_json_line, parse_go_test_json_line_with_module, parse_go_test_json_output,
};
pub use registry::{
    DeclarativeRunnerCommands, DeclarativeTestRunnerAdapter, RawTestOutput, RunnerExecutionContext,
    StreamLineEvent, TestOutputFormat, TestRunnerAdapter, TestRunnerDescriptor, TestRunnerRegistry,
    TestRunnerSource, builtin_runner_descriptors, global_test_runner_registry,
    list_registered_test_runners, resolve_custom_test_runner,
};
pub use runner::{
    TestCommandSpec, build_test_command, build_test_command_with_context,
    discover_workspace_coverage, run_command_streaming, run_tests_streaming,
    run_tests_streaming_with_context, simulate_test_run, simulate_test_run_with_overrides,
};
pub use runners_artifacts::discover_extended_coverage;
pub use runners_ext::{
    build_extended_test_command, build_go_anchored_regex, resolve_python_interpreter,
};
pub use structured::{
    DEFAULT_MAX_STACK_FRAMES, DEFAULT_MAX_STRUCTURED_FAILURES, StructuredTestFailure,
    StructuredTestRunReport, StructuredTestRunRequest, build_structured_failure,
    execute_structured_test_run, format_structured_report_summary, plan_affected_tests_with_arch,
};

#[cfg(test)]
mod tests;
