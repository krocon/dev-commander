use super::write_file;
use crate::*;
use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

#[test]
fn parses_lcov_with_partial_branches_and_duplicate_sf_merge() {
    let lcov = r#"TN:unit
SF:src/math.ts
FN:1,add
FN:5,clamp
FNDA:3,add
FNDA:0,clamp
DA:1,3
DA:2,3
DA:6,2
DA:7,0
BRDA:2,0,0,3
BRDA:2,0,1,-
BRDA:6,1,0,1
BRDA:6,1,1,1
end_of_record
SF:src/math.ts
FNDA:2,clamp
DA:1,2
end_of_record
"#;

    let report = parse_lcov(lcov).expect("parse lcov");
    assert_eq!(report.format, CoverageFormat::Lcov);
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.summary_rows.len(), 1);

    let file = &report.files[0];
    assert_eq!(file.file_path, "src/math.ts");
    assert_eq!(file.lines_total, 4);
    assert_eq!(file.lines_covered, 3);
    assert_eq!(file.lines_partial, 1);
    assert_eq!(file.line_pct, 75.0);
    assert_eq!(file.branches_total, 4);
    assert_eq!(file.branches_covered, 3);
    assert_eq!(file.branch_pct, 75.0);
    assert_eq!(file.functions_total, 2);
    assert_eq!(file.functions_covered, 2); // merged FNDA for clamp
    assert_eq!(file.uncovered_lines, vec![7]);

    // Duplicate SF merged DA:1 (3 + 2 = 5)
    let line1 = file.lines.iter().find(|l| l.line == 1).expect("line 1");
    assert_eq!(line1.hits, 5);
    assert_eq!(line1.status, LineCoverageStatus::Covered);

    // Line 2 has 1/2 branches covered -> Partial
    let line2 = file.lines.iter().find(|l| l.line == 2).expect("line 2");
    assert_eq!(line2.status, LineCoverageStatus::Partial);
    assert_eq!(line2.branches_total, 2);
    assert_eq!(line2.branches_covered, 1);

    // Line 7 has 0 hits -> Uncovered
    let line7 = file.lines.iter().find(|l| l.line == 7).expect("line 7");
    assert_eq!(line7.status, LineCoverageStatus::Uncovered);

    // GuiExpert Table summary row
    let row = &report.summary_rows[0];
    assert_eq!(row.file_path, "src/math.ts");
    assert_eq!(row.first_uncovered_line, Some(7));
    assert_eq!(row.line_pct, 75.0);
}

#[test]
fn parses_istanbul_v8_coverage_final_json() {
    let istanbul = r#"{
          "/workspace/src/pricing.ts": {
            "path": "/workspace/src/pricing.ts",
            "statementMap": {
              "0": { "start": { "line": 2, "column": 2 }, "end": { "line": 2, "column": 20 } },
              "1": { "start": { "line": 3, "column": 4 }, "end": { "line": 3, "column": 18 } },
              "2": { "start": { "line": 5, "column": 4 }, "end": { "line": 5, "column": 18 } }
            },
            "s": { "0": 10, "1": 10, "2": 0 },
            "branchMap": {
              "0": {
                "line": 2,
                "type": "if",
                "locations": [
                  { "start": { "line": 2, "column": 2 }, "end": { "line": 3, "column": 18 } },
                  { "start": { "line": 4, "column": 2 }, "end": { "line": 5, "column": 18 } }
                ]
              }
            },
            "b": { "0": [10, 0] },
            "fnMap": {
              "0": { "name": "calculateDiscount", "line": 1 },
              "1": { "name": "unusedHelper", "line": 8 }
            },
            "f": { "0": 10, "1": 0 }
          }
        }"#;

    let report = parse_istanbul_json(istanbul).expect("parse istanbul json");
    assert_eq!(report.format, CoverageFormat::IstanbulJson);
    assert_eq!(report.files.len(), 1);

    let file = &report.files[0];
    assert_eq!(file.lines_total, 3);
    assert_eq!(file.lines_covered, 2);
    assert_eq!(file.lines_partial, 1);
    assert_eq!(file.branches_total, 2);
    assert_eq!(file.branches_covered, 1);
    assert_eq!(file.branch_pct, 50.0);
    assert_eq!(file.functions_total, 2);
    assert_eq!(file.functions_covered, 1);
    assert_eq!(file.function_pct, 50.0);
    assert_eq!(file.uncovered_lines, vec![5]);

    let line2 = file.lines.iter().find(|l| l.line == 2).expect("line 2");
    assert_eq!(line2.status, LineCoverageStatus::Partial);
    assert_eq!(line2.branches_covered, 1);
    assert_eq!(line2.branches_total, 2);
}

#[test]
fn parses_cargo_llvm_cov_json_and_auto_loads_from_disk() {
    let llvm_cov = r#"{
          "type": "llvm.coverage.json.export",
          "version": "2.0.1",
          "data": [
            {
              "files": [
                {
                  "filename": "/workspace/crates/dc-core/src/calc.rs",
                  "segments": [
                    [1, 1, 6, true, true, false],
                    [2, 5, 6, true, true, false],
                    [3, 9, 0, true, true, false],
                    [5, 2, 0, false, false, false]
                  ],
                  "branches": [
                    [2, 8, 2, 18, 6, 0, 0, 0, 4]
                  ],
                  "summary": {
                    "lines": { "count": 3, "covered": 2, "percent": 66.67 },
                    "branches": { "count": 2, "covered": 1, "percent": 50.0 },
                    "functions": { "count": 2, "covered": 1, "percent": 50.0 }
                  }
                }
              ],
              "functions": [
                {
                  "name": "dc_core::calc::abs",
                  "count": 6,
                  "filenames": ["/workspace/crates/dc-core/src/calc.rs"]
                },
                {
                  "name": "dc_core::calc::unused",
                  "count": 0,
                  "filenames": ["/workspace/crates/dc-core/src/calc.rs"]
                }
              ]
            }
          ]
        }"#;

    let dir = TempDir::new().expect("create temp coverage dir");
    let cov_path = dir.path().join("llvm-cov.json");
    fs::write(&cov_path, llvm_cov).expect("write llvm-cov.json");

    let report = load_coverage_file(&cov_path).expect("auto-load llvm-cov json");
    assert_eq!(report.format, CoverageFormat::LlvmCovJson);
    assert_eq!(report.files.len(), 1);

    let file = &report.files[0];
    assert_eq!(file.lines_total, 3);
    assert_eq!(file.lines_covered, 2);
    assert_eq!(file.lines_partial, 1);
    assert_eq!(file.branches_total, 2);
    assert_eq!(file.branches_covered, 1);
    assert_eq!(file.functions_total, 2);
    assert_eq!(file.functions_covered, 1);
    assert_eq!(file.uncovered_lines, vec![3]);
    assert_eq!(report.summary_rows[0].first_uncovered_line, Some(3));
}

#[test]
fn plans_live_unit_tests_across_naming_imports_and_rust_crates() {
    let dir = TempDir::new().expect("create temp live workspace");
    write_file(dir.path(), "vitest.config.ts", "export default {};");
    write_file(
        dir.path(),
        "package.json",
        r#"{"name":"live-demo","devDependencies":{"vitest":"^3.0.0"}}"#,
    );

    // Naming convention pair (`src/math.ts` -> `src/math.spec.ts`)
    write_file(
        dir.path(),
        "src/math.ts",
        "export const add = (a: number, b: number) => a + b;\n",
    );
    write_file(
        dir.path(),
        "src/math.spec.ts",
        "describe('math', () => { it('adds', () => {}); });\n",
    );

    // Transitive ES/TS import chain + cycle: `core.ts` <- `formatter.ts` <- `report.spec.ts`
    write_file(
        dir.path(),
        "src/core.ts",
        "import { helper } from './cycle';\nexport const core = () => helper();\n",
    );
    write_file(
        dir.path(),
        "src/cycle.ts",
        "import { core } from './core';\nexport const helper = () => Boolean(core);\n",
    );
    write_file(
        dir.path(),
        "src/formatter.ts",
        "import { core } from './core.js';\nexport const fmt = () => String(core());\n",
    );
    write_file(
        dir.path(),
        "src/report.spec.ts",
        "import { fmt } from './formatter';\ndescribe('report', () => { it('formats', () => { fmt(); }); });\n",
    );
    write_file(
        dir.path(),
        "src/unrelated.spec.ts",
        "describe('unrelated', () => { it('stays untouched', () => {}); });\n",
    );

    // Rust crates: dc-alpha (changed), dc-beta (depends on dc-alpha), dc-gamma (unrelated)
    write_file(
        dir.path(),
        "crates/dc-alpha/Cargo.toml",
        "[package]\nname = \"dc-alpha\"\nversion = \"0.1.0\"\n",
    );
    write_file(
        dir.path(),
        "crates/dc-alpha/src/calc.rs",
        "pub fn sum(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn inline_sum_test() {}\n}\n",
    );
    write_file(
        dir.path(),
        "crates/dc-alpha/tests/integration.rs",
        "use dc_alpha::calc;\n#[test]\nfn integration_uses_calc() { let _ = calc::sum(1, 2); }\n",
    );
    write_file(
        dir.path(),
        "crates/dc-beta/Cargo.toml",
        "[package]\nname = \"dc-beta\"\nversion = \"0.1.0\"\n[dependencies]\ndc-alpha = { path = \"../dc-alpha\" }\n",
    );
    write_file(
        dir.path(),
        "crates/dc-beta/src/lib.rs",
        "use dc_alpha::calc;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn beta_uses_alpha() { let _ = super::calc::sum(1, 1); }\n}\n",
    );
    write_file(
        dir.path(),
        "crates/dc-gamma/Cargo.toml",
        "[package]\nname = \"dc-gamma\"\nversion = \"0.1.0\"\n",
    );
    write_file(
        dir.path(),
        "crates/dc-gamma/src/lib.rs",
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn gamma_unrelated() {}\n}\n",
    );

    let discovery = discover_workspace_tests(dir.path()).expect("discover tests");

    // 1. Naming convention (`src/math.ts` -> `src/math.spec.ts`)
    let math_plan = plan_affected_tests(&["src/math.ts".to_string()], dir.path(), &discovery.roots)
        .expect("plan math");
    assert_eq!(math_plan.affected_files, vec!["src/math.spec.ts"]);
    assert_eq!(math_plan.targets[0].reason, ImpactReason::NamingConvention);
    assert!(!math_plan.full_rerun_required);

    // 2. Transitive ES/TS import (`src/core.ts` -> `src/formatter.ts` -> `src/report.spec.ts`)
    let import_plan =
        plan_affected_tests(&["src/core.ts".to_string()], dir.path(), &discovery.roots)
            .expect("plan import chain");
    assert_eq!(import_plan.affected_files, vec!["src/report.spec.ts"]);
    assert_eq!(
        import_plan.targets[0].reason,
        ImpactReason::ImportDependency
    );
    assert!(
        !import_plan
            .affected_files
            .contains(&"src/unrelated.spec.ts".to_string())
    );

    // 3. Rust module/crate ownership (`dc-alpha/src/calc.rs` affects inline + integration + dependent dc-beta, NOT dc-gamma)
    let rust_plan = plan_affected_tests(
        &["crates/dc-alpha/src/calc.rs".to_string()],
        dir.path(),
        &discovery.roots,
    )
    .expect("plan rust impact");
    assert!(
        rust_plan
            .affected_files
            .contains(&"crates/dc-alpha/src/calc.rs".to_string())
    );
    assert!(
        rust_plan
            .affected_files
            .contains(&"crates/dc-alpha/tests/integration.rs".to_string())
    );
    assert!(
        rust_plan
            .affected_files
            .contains(&"crates/dc-beta/src/lib.rs".to_string())
    );
    assert!(
        !rust_plan
            .affected_files
            .contains(&"crates/dc-gamma/src/lib.rs".to_string())
    );
    let integration_target = rust_plan
        .targets
        .iter()
        .find(|t| t.test_file == "crates/dc-alpha/tests/integration.rs")
        .expect("integration target");
    assert_eq!(integration_target.reason, ImpactReason::RustModuleOwnership);

    // 4. Config edit (`vitest.config.ts` -> full JS rerun, not Rust)
    let cfg_plan = plan_affected_tests(
        &["vitest.config.ts".to_string()],
        dir.path(),
        &discovery.roots,
    )
    .expect("plan config fallback");
    assert!(cfg_plan.full_rerun_required);
    assert_eq!(cfg_plan.frameworks, vec![TestFramework::Vitest]);
    assert!(
        cfg_plan
            .affected_files
            .contains(&"src/math.spec.ts".to_string())
    );
    assert!(
        cfg_plan
            .affected_files
            .contains(&"src/unrelated.spec.ts".to_string())
    );
    assert!(
        !cfg_plan
            .affected_files
            .contains(&"crates/dc-gamma/src/lib.rs".to_string())
    );
}

#[test]
fn builds_commands_for_all_six_frameworks() {
    let dir = TempDir::new().expect("create temp workspace");
    write_file(
        dir.path(),
        "crates/dc-demo/Cargo.toml",
        "[package]\nname = \"dc-demo\"\nversion = \"0.1.0\"\n",
    );
    write_file(dir.path(), "crates/dc-demo/src/lib.rs", "");
    let ws = dir.path().to_string_lossy().into_owned();

    let vitest = build_test_command(&TestRunRequest {
        run_id: "r1".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Vitest,
        runner_id: None,
        scope: TestRunScope::File,
        target_files: vec!["src/a.spec.ts".to_string()],
        test_name_pattern: Some("adds".to_string()),
        test_ids: Vec::new(),
        collect_coverage: true,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("vitest cmd");
    assert!(vitest.args.contains(&"run".to_string()));
    assert!(vitest.args.contains(&"--reporter=json".to_string()));
    assert!(vitest.args.contains(&"--coverage".to_string()));
    assert!(vitest.args.contains(&"-t".to_string()));
    assert!(vitest.args.contains(&"src/a.spec.ts".to_string()));

    let jest = build_test_command(&TestRunRequest {
        run_id: "r2".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Jest,
        runner_id: None,
        scope: TestRunScope::File,
        target_files: vec!["src/a.test.ts".to_string()],
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("jest cmd");
    assert!(jest.args.contains(&"--json".to_string()));
    assert!(jest.args.contains(&"--runTestsByPath".to_string()));

    let pw = build_test_command(&TestRunRequest {
        run_id: "r3".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Playwright,
        runner_id: None,
        scope: TestRunScope::Suite,
        target_files: vec!["e2e/login.spec.ts".to_string()],
        test_name_pattern: Some("Login".to_string()),
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("playwright cmd");
    assert!(pw.args.contains(&"test".to_string()));
    assert!(pw.args.contains(&"-g".to_string()));

    let node = build_test_command(&TestRunRequest {
        run_id: "r4".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Node,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: Some("smoke".to_string()),
        test_ids: Vec::new(),
        collect_coverage: true,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("node cmd");
    assert!(node.args.contains(&"--test".to_string()));
    assert!(
        node.args
            .contains(&"--experimental-test-coverage".to_string())
    );
    assert!(node.args.contains(&"--test-name-pattern=smoke".to_string()));

    let cargo = build_test_command(&TestRunRequest {
        run_id: "r5".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Cargo,
        runner_id: None,
        scope: TestRunScope::SingleTest,
        target_files: vec!["crates/dc-demo/src/lib.rs".to_string()],
        test_name_pattern: Some("tests::my_test".to_string()),
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: vec!["--nocapture".to_string()],
    })
    .expect("cargo cmd");
    assert_eq!(cargo.args[0], "test");
    assert!(cargo.args.windows(2).any(|w| w == ["-p", "dc-demo"]));
    assert!(cargo.args.contains(&"tests::my_test".to_string()));
    assert!(cargo.args.contains(&"--nocapture".to_string()));

    let cargo_cov = build_test_command(&TestRunRequest {
        run_id: "r5b".to_string(),
        workspace_root: ws.clone(),
        framework: TestFramework::Cargo,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: true,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("cargo cov cmd");
    assert_eq!(cargo_cov.args[0], "llvm-cov");
    assert_eq!(cargo_cov.args[1], "--json");

    let nextest = build_test_command(&TestRunRequest {
        run_id: "r6".to_string(),
        workspace_root: ws,
        framework: TestFramework::Nextest,
        runner_id: None,
        scope: TestRunScope::File,
        target_files: vec!["crates/dc-demo/src/lib.rs".to_string()],
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    })
    .expect("nextest cmd");
    assert_eq!(nextest.args[0], "nextest");
    assert_eq!(nextest.args[1], "run");
    assert!(nextest.args.windows(2).any(|w| w == ["-p", "dc-demo"]));
}

#[test]
fn simulates_test_run_with_filters_overrides_and_cancellation() {
    let source = r#"describe('Suite', () => {
  it('passes normally', () => {});
  it('should_fail deterministically', () => {});
  it.skip('is skipped', () => {});
});
"#;
    let nodes = parse_ts_js_tests(source, "src/sim.spec.ts", TestFramework::Vitest);
    let req = TestRunRequest {
        run_id: "sim-1".to_string(),
        workspace_root: "/workspace".to_string(),
        framework: TestFramework::Vitest,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };

    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let summary = simulate_test_run(&req, &nodes, &cancel, |evt| events.push(evt));
    assert_eq!(summary.total, 3);
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.failed, 1);
    assert_eq!(summary.skipped, 1);
    assert!(!summary.cancelled);
    assert!(matches!(
        events.first(),
        Some(TestRunEvent::RunStarted { .. })
    ));
    assert!(matches!(
        events.last(),
        Some(TestRunEvent::RunFinished { .. })
    ));

    // Cancel midway after first test finishes
    let cancel_mid = Arc::new(AtomicBool::new(false));
    let cancel_handle = Arc::clone(&cancel_mid);
    let mut cancelled_events = Vec::new();
    let cancelled_summary =
        simulate_test_run_with_overrides(&req, &nodes, &HashMap::new(), &cancel_mid, |evt| {
            if matches!(evt, TestRunEvent::TestFinished { .. }) {
                cancel_handle.store(true, Ordering::Relaxed);
            }
            cancelled_events.push(evt);
        });
    assert!(cancelled_summary.cancelled);
    assert_eq!(cancelled_summary.total, 1);
    assert!(matches!(
        cancelled_events.last(),
        Some(TestRunEvent::RunCancelled { .. })
    ));
}

#[tokio::test]
async fn streams_process_output_and_honors_cancellation() {
    let dir = TempDir::new().expect("temp dir");
    let req = TestRunRequest {
        run_id: "stream-1".to_string(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: TestFramework::Cargo,
        runner_id: None,
        scope: TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };

    // 1. Pre-cancelled token immediately emits RunCancelled without spawning
    let pre_cancel = Arc::new(AtomicBool::new(true));
    let mut pre_events = Vec::new();
    let spec_unused = TestCommandSpec {
        program: "nonexistent-binary-never-spawned".to_string(),
        args: Vec::new(),
        cwd: dir.path().to_path_buf(),
        env: Vec::new(),
    };
    let pre_summary = run_command_streaming(&req, &spec_unused, pre_cancel, |e| {
        pre_events.push(e);
    })
    .await
    .expect("pre-cancelled run returns Ok");
    assert!(pre_summary.cancelled);
    assert!(matches!(
        pre_events.last(),
        Some(TestRunEvent::RunCancelled { .. })
    ));

    // 2. Real subprocess emitting cargo-test output streamed and parsed into TestFinished
    #[cfg(unix)]
        let spec = TestCommandSpec {
            program: "sh".to_string(),
            args: vec![
                "-c".to_string(),
                "printf 'running 1 test\\ntest demo::works ... ok\\ntest result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.02s\\n'".to_string(),
            ],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };
    #[cfg(windows)]
        let spec = TestCommandSpec {
            program: "cmd".to_string(),
            args: vec![
                "/C".to_string(),
                "echo running 1 test& echo test demo::works ... ok& echo test result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.02s".to_string(),
            ],
            cwd: dir.path().to_path_buf(),
            env: Vec::new(),
        };

    let active_cancel = Arc::new(AtomicBool::new(false));
    let mut live_events = Vec::new();
    let summary = run_command_streaming(&req, &spec, active_cancel, |e| {
        live_events.push(e);
    })
    .await
    .expect("streaming run succeeds");
    assert!(!summary.cancelled);
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.total, 1);
    assert!(
        live_events
            .iter()
            .any(|e| matches!(e, TestRunEvent::Output { .. }))
    );
    assert!(live_events.iter().any(|e| matches!(
        e,
        TestRunEvent::TestFinished {
            full_name,
            status: TestStatus::Passed,
            ..
        } if full_name == "demo::works"
    )));

    // 3. Mid-flight cooperative cancellation terminates an in-progress child process promptly
    #[cfg(unix)]
    let slow_spec = TestCommandSpec {
        program: "sh".to_string(),
        args: vec!["-c".to_string(), "sleep 5".to_string()],
        cwd: dir.path().to_path_buf(),
        env: Vec::new(),
    };
    #[cfg(windows)]
    let slow_spec = TestCommandSpec {
        program: "cmd".to_string(),
        args: vec!["/C".to_string(), "ping -n 6 127.0.0.1 > nul".to_string()],
        cwd: dir.path().to_path_buf(),
        env: Vec::new(),
    };
    let mid_cancel = Arc::new(AtomicBool::new(false));
    let trigger = Arc::clone(&mid_cancel);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        trigger.store(true, Ordering::Relaxed);
    });
    let mut mid_events = Vec::new();
    let mid_summary = run_command_streaming(&req, &slow_spec, mid_cancel, |e| {
        mid_events.push(e);
    })
    .await
    .expect("mid-flight cancel returns Ok");
    assert!(mid_summary.cancelled);
    assert!(matches!(
        mid_events.last(),
        Some(TestRunEvent::RunCancelled { .. })
    ));
}
