//! Comprehensive Prompt 025 integration tests covering:
//! - Multi-language discovery, parsing, command building, and coverage (`pytest`, `unittest`,
//!   JUnit 5 Maven Surefire & Gradle, `go test -json` incl. subtests & benchmarks, `.NET`, `PHPUnit`)
//! - Data-/trait-driven `TestRunnerRegistry` + declarative language-pack runners (`019`)
//! - Restricted Mode safety (untrusted workspaces never execute `.venv`, `./mvnw`, `./gradlew`,
//!   `vendor/bin/phpunit`, or `pytest --collect-only`)
//! - Multi-language `dc-arch` impact analysis (`plan_affected_tests_with_arch`)
//! - Structured Agent Test Loop (`execute_structured_test_run`)
//! - Real toolchain execution where available (`go test -json` + `-coverprofile`, `python3 -m unittest`,
//!   and `python3` in an isolated TempDir `.venv` executing a real stdlib pytest runner)

use dc_test::{
    CoverageFormat, DeclarativeRunnerCommands, DeclarativeTestRunnerAdapter, DiscoveryOptions,
    ImpactReason, RawTestOutput, RunnerExecutionContext, StructuredTestRunRequest,
    TestOutputFormat, TestRunEvent, TestRunRequest, TestRunScope, TestRunnerAdapter,
    TestRunnerDescriptor, TestRunnerRegistry, TestRunnerSource, TestStatus,
    build_test_command_with_context, collect_pytest_nodeids, discover_workspace_coverage,
    discover_workspace_tests_with_options, execute_structured_test_run,
    list_registered_test_runners, parse_cobertura_xml, parse_coverage_auto_in_workspace,
    parse_coverage_py_json, parse_dotnet_trx_xml, parse_go_coverprofile, parse_go_test_json_output,
    parse_jacoco_xml, parse_junit_xml, parse_pytest_collect_output, parse_pytest_stream_line,
    parse_pytest_text_output, parse_unittest_output, plan_affected_tests_with_arch,
    run_command_streaming, run_tests_streaming_with_context,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;

fn write_fixture(root: &Path, rel: &str, content: &str) -> PathBuf {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create fixture parent dir");
    }
    fs::write(&full, content).expect("write fixture file");
    full
}

fn which_binary(names: &[&str]) -> Option<String> {
    for name in names {
        for flag in ["--version", "version"] {
            if StdCommand::new(name)
                .arg(flag)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
            {
                return Some((*name).to_string());
            }
        }
    }
    None
}

/// Creates a real stdlib-only `pytest` module in a temporary directory and wires `.venv` to host
/// `python3` so we execute real Python code end-to-end without requiring global `pytest` on host.
fn create_venv_with_stdlib_pytest(ws: &Path, host_python: &str) -> PathBuf {
    let venv_dir = ws.join(".venv");
    #[cfg(windows)]
    let bin_dir = venv_dir.join("Scripts");
    #[cfg(not(windows))]
    let bin_dir = venv_dir.join("bin");
    fs::create_dir_all(&bin_dir).expect("create venv bin dir");
    fs::write(venv_dir.join("pyvenv.cfg"), "home = /usr/bin\n").expect("write pyvenv.cfg");

    let site_pkg = venv_dir.join("site-packages");
    fs::create_dir_all(&site_pkg).expect("create site-packages");

    // Minimal stdlib-only pytest implementation that actually imports & runs test_*.py functions,
    // supports `--collect-only -q`, `-k <expr>`, `--lf`, `-v`, and `--junitxml=<path>`.
    let pytest_impl = r#"import importlib.util, json, os, sys, traceback, xml.etree.ElementTree as ET
from pathlib import Path

CACHE_FILE = ".pytest_lastfailed.json"

def load_module(path: Path):
    spec = importlib.util.spec_from_file_location(path.stem, str(path))
    mod = importlib.util.module_from_spec(spec)
    sys.path.insert(0, os.getcwd())
    spec.loader.exec_module(mod)
    return mod

def discover(targets):
    root = Path(os.getcwd())
    files = []
    if targets:
        for t in targets:
            base = t.split("::")[0]
            p = root / base
            if p.is_file():
                files.append((p, t if "::" in t else None))
    else:
        for p in sorted(root.rglob("test_*.py")):
            if ".venv" not in p.parts:
                files.append((p, None))
    items = []
    for fpath, exact_nodeid in files:
        rel = fpath.relative_to(root).as_posix()
        mod = load_module(fpath)
        for name in sorted(dir(mod)):
            obj = getattr(mod, name)
            if name.startswith("test_") and callable(obj):
                nodeid = f"{rel}::{name}"
                if exact_nodeid is None or exact_nodeid == nodeid:
                    items.append((nodeid, rel, "", name, obj))
            elif name.startswith("Test") and isinstance(obj, type):
                for mname in sorted(dir(obj)):
                    if mname.startswith("test_") and callable(getattr(obj, mname)):
                        nodeid = f"{rel}::{name}::{mname}"
                        if exact_nodeid is None or exact_nodeid == nodeid:
                            items.append((nodeid, rel, name, mname, (obj, mname)))
    return items

def main(argv):
    collect_only = False
    lf = False
    k_filter = None
    junit_path = None
    targets = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--collect-only":
            collect_only = True
        elif a == "--lf":
            lf = True
        elif a == "-k" and i + 1 < len(argv):
            i += 1
            k_filter = argv[i]
        elif a.startswith("--junitxml="):
            junit_path = a.split("=", 1)[1]
        elif a.startswith("-"):
            pass
        else:
            targets.append(a)
        i += 1

    items = discover(targets)
    if k_filter:
        items = [it for it in items if k_filter in it[0]]
    if lf and Path(CACHE_FILE).is_file():
        prev = set(json.loads(Path(CACHE_FILE).read_text()))
        items = [it for it in items if it[0] in prev]

    if collect_only:
        for it in items:
            print(it[0])
        return 0

    suite = ET.Element("testsuite", name="pytest", tests=str(len(items)), failures="0", errors="0", skipped="0")
    failed_ids = []
    for nodeid, rel, cls, name, target in items:
        classname = rel[:-3].replace("/", ".") + (f".{cls}" if cls else "")
        tc = ET.SubElement(suite, "testcase", classname=classname, name=name, file=rel, time="0.005")
        try:
            if isinstance(target, tuple):
                inst = target[0]()
                getattr(inst, target[1])()
            else:
                target()
            print(f"{nodeid} PASSED [100%]")
        except AssertionError as exc:
            failed_ids.append(nodeid)
            tb = traceback.format_exc()
            msg = str(exc) or "AssertionError"
            fail = ET.SubElement(tc, "failure", message=msg)
            fail.text = tb
            print(f"{nodeid} FAILED [100%]")
        except Exception as exc:
            failed_ids.append(nodeid)
            tb = traceback.format_exc()
            fail = ET.SubElement(tc, "failure", message=str(exc))
            fail.text = tb
            print(f"{nodeid} FAILED [100%]")

    suite.set("failures", str(len(failed_ids)))
    Path(CACHE_FILE).write_text(json.dumps(failed_ids))
    if junit_path:
        ET.ElementTree(suite).write(junit_path, encoding="utf-8", xml_declaration=True)
    return 1 if failed_ids else 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
"#;
    fs::write(site_pkg.join("pytest.py"), pytest_impl).expect("write pytest.py");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let py_wrapper = bin_dir.join("python");
        let script = format!(
            "#!/bin/sh\nPYTHONPATH=\"{}:$PYTHONPATH\" exec \"{}\" \"$@\"\n",
            site_pkg.display(),
            host_python
        );
        fs::write(&py_wrapper, script).expect("write venv python wrapper");
        let mut perms = fs::metadata(&py_wrapper).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&py_wrapper, perms).expect("chmod");
        py_wrapper
    }
    #[cfg(windows)]
    {
        let py_wrapper = bin_dir.join("python.cmd");
        let script = format!(
            "@echo off\r\nset PYTHONPATH={};%PYTHONPATH%\r\n\"{}\" %*\r\n",
            site_pkg.display(),
            host_python
        );
        fs::write(&py_wrapper, script).expect("write venv python wrapper");
        py_wrapper
    }
}

#[test]
fn registry_lists_all_builtin_runners_and_supports_declarative_language_pack_runners() {
    let builtins = list_registered_test_runners();
    let ids: Vec<&str> = builtins.iter().map(|d| d.id.as_str()).collect();
    for expected in [
        "vitest",
        "jest",
        "playwright",
        "node",
        "cargo",
        "nextest",
        "pytest",
        "unittest",
        "junitMaven",
        "junitGradle",
        "goTest",
        "dotnet",
        "phpunit",
    ] {
        assert!(
            ids.contains(&expected),
            "missing built-in runner `{expected}` in {ids:?}"
        );
    }

    let mut reg = TestRunnerRegistry::new();
    let custom = TestRunnerDescriptor {
        id: "ruby-rspec".to_string(),
        display_name: "RSpec".to_string(),
        language: "ruby".to_string(),
        framework: None,
        config_markers: vec![".rspec".to_string()],
        file_patterns: vec!["*_spec.rb".to_string()],
        supports_watch: false,
        supports_coverage: false,
        supports_debug: false,
        supports_single_test: true,
        supports_failed_only: true,
        debug_adapter_id: None,
        output_format: TestOutputFormat::JunitXml,
        coverage_formats: Vec::new(),
        source: TestRunnerSource::LanguagePack,
        language_pack_id: Some("lang-ruby".to_string()),
        commands: Some(DeclarativeRunnerCommands {
            program: "bundle".to_string(),
            run_args: vec![
                "exec".into(),
                "rspec".into(),
                "--format".into(),
                "junit".into(),
            ],
            discover_args: vec![],
            single_test_args: vec!["-e".into(), "{filter}".into(), "{file}".into()],
            failed_only_args: vec!["--only-failures".into()],
            watch_args: vec![],
            coverage_args: vec![],
            test_fn_regex: Some(r"it\s+['\x22]([^'\x22]+)['\x22]".into()),
        }),
    };
    reg.register_declarative(custom.clone());
    assert!(reg.get_descriptor("ruby-rspec").is_some());

    let adapter = DeclarativeTestRunnerAdapter::new(custom);
    let req = TestRunRequest {
        run_id: "rspec-1".into(),
        workspace_root: "/tmp/ruby-app".into(),
        framework: dc_test::TestFramework::Pytest,
        scope: TestRunScope::SingleTest,
        target_files: vec!["spec/calc_spec.rb".into()],
        test_ids: vec![],
        test_name_pattern: Some("adds numbers".into()),
        watch: false,
        collect_coverage: false,
        extra_args: vec![],
    };
    let spec = adapter
        .build_command(&req, &RunnerExecutionContext::default())
        .expect("build declarative command");
    assert_eq!(spec.program, "bundle");
    assert!(spec.args.contains(&"adds numbers".to_string()));
    assert!(spec.args.contains(&"spec/calc_spec.rb".to_string()));

    let junit = r#"<testsuite name="rspec" tests="1" failures="0">
        <testcase classname="spec.calc_spec" name="adds numbers" file="spec/calc_spec.rb" time="0.01"/>
    </testsuite>"#;
    let parsed = adapter
        .parse_output(&RawTestOutput {
            run_id: "rspec-1",
            cwd: Path::new("/tmp/ruby-app"),
            stdout: junit,
            stderr: "",
            exit_ok: true,
            elapsed_ms: 10,
            artifact_dir: None,
        })
        .expect("parse declarative junit");
    assert_eq!(parsed.summary.passed, 1);

    reg.sync_language_pack_runners(Vec::new());
    assert!(reg.get_descriptor("ruby-rspec").is_none());
    assert!(reg.get_descriptor("pytest").is_some());
}

#[test]
fn pytest_and_unittest_discovery_trust_boundary_and_parsing() {
    // 1. pytest workspace with `.venv`
    let dir = TempDir::new().expect("tempdir");
    write_fixture(dir.path(), "pytest.ini", "[pytest]\ntestpaths = tests\n");
    write_fixture(
        dir.path(),
        "pkg/calc.py",
        "def add(a, b):\n    return a + b\n",
    );
    write_fixture(
        dir.path(),
        "tests/test_calc.py",
        "from pkg.calc import add\n\nclass TestCalc:\n    def test_add(self):\n        assert add(2, 3) == 5\n\ndef test_standalone():\n    assert 1 == 1\n",
    );
    write_fixture(dir.path(), ".venv/pyvenv.cfg", "home = /usr/bin\n");
    #[cfg(windows)]
    let fake_venv_py = write_fixture(dir.path(), ".venv/Scripts/python.exe", "");
    #[cfg(not(windows))]
    let fake_venv_py = {
        use std::os::unix::fs::PermissionsExt;
        let p = write_fixture(dir.path(), ".venv/bin/python", "#!/bin/sh\n");
        let mut perms = fs::metadata(&p).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).expect("chmod");
        p
    };

    // Untrusted discovery must stay strictly static and never spawn `.venv`
    let discovered = discover_workspace_tests_with_options(
        dir.path(),
        &DiscoveryOptions {
            workspace_trusted: false,
            allow_live_collect: false,
            explicit_python_path: None,
        },
    )
    .expect("discover pytest workspace");
    assert!(
        discovered
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::Pytest)
    );
    assert_eq!(discovered.total_tests, 2);

    // Command building: trusted uses `.venv`, untrusted refuses `.venv`!
    let req = TestRunRequest {
        run_id: "py-1".into(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::Pytest,
        scope: TestRunScope::SingleTest,
        target_files: vec!["tests/test_calc.py".into()],
        test_ids: vec!["pytest:tests/test_calc.py::TestCalc::test_add".into()],
        test_name_pattern: Some("test_add".into()),
        watch: false,
        collect_coverage: true,
        extra_args: vec![],
    };
    let trusted_spec = build_test_command_with_context(
        &req,
        &RunnerExecutionContext {
            workspace_trusted: true,
            artifact_dir: Some(dir.path().join(".artifacts")),
            ..Default::default()
        },
    )
    .expect("trusted pytest cmd");
    assert_eq!(
        PathBuf::from(&trusted_spec.program),
        fake_venv_py,
        "trusted pytest run must resolve workspace .venv interpreter"
    );
    assert!(
        trusted_spec
            .args
            .iter()
            .any(|a| a.starts_with("--junitxml="))
    );
    assert!(
        trusted_spec
            .args
            .iter()
            .any(|a| a.starts_with("--cov-report=json:"))
    );

    let untrusted_spec = build_test_command_with_context(
        &req,
        &RunnerExecutionContext {
            workspace_trusted: false,
            ..Default::default()
        },
    )
    .expect("untrusted pytest cmd");
    assert_ne!(
        PathBuf::from(&untrusted_spec.program),
        fake_venv_py,
        "untrusted workspace must NOT execute workspace .venv interpreter"
    );

    // FailedOnly uses `--lf`
    let mut lf_req = req.clone();
    lf_req.scope = TestRunScope::FailedOnly;
    lf_req.test_ids.clear();
    lf_req.test_name_pattern = None;
    let lf_spec = build_test_command_with_context(&lf_req, &RunnerExecutionContext::default())
        .expect("pytest --lf cmd");
    assert!(lf_spec.args.contains(&"--lf".to_string()));

    // Parse `--collect-only -q` including parametrized test IDs
    let collect_out = "\
tests/test_calc.py::TestCalc::test_add
tests/test_calc.py::test_param[1-2]
tests/test_calc.py::test_param[3-4]

3 tests collected in 0.02s
";
    let nodeids = parse_pytest_collect_output(collect_out);
    let calc_ids = nodeids
        .get("tests/test_calc.py")
        .expect("tests/test_calc.py nodeids");
    assert_eq!(calc_ids.len(), 3);
    assert_eq!(calc_ids[1], "tests/test_calc.py::test_param[1-2]");

    // Parse pytest stream line & text failure output with Expected/Actual diff + stacktrace
    let stream_ev = parse_pytest_stream_line("tests/test_calc.py::test_sub FAILED [ 50%]");
    assert!(stream_ev.is_some());
    let pytest_out = "\
tests/test_calc.py::test_add PASSED [ 50%]
tests/test_calc.py::test_sub FAILED [100%]
=================================== FAILURES ===================================
___________________________________ test_sub ___________________________________

    def test_sub():
>       assert 4 == 5
E       assert 4 == 5

tests/test_calc.py:11: AssertionError
=========================== short test summary info ============================
FAILED tests/test_calc.py::test_sub - assert 4 == 5
";
    let parsed = parse_pytest_text_output("py-text", pytest_out).expect("parse pytest text");
    assert_eq!(parsed.summary.passed, 1);
    assert_eq!(parsed.summary.failed, 1);
    let failed = parsed
        .results
        .iter()
        .find(|r| r.status == TestStatus::Failed)
        .expect("failed test");
    let detail = failed.failure.as_ref().expect("failure detail");
    let diff = detail.diff.as_ref().expect("expected/actual diff");
    assert_eq!(diff.actual, "4");
    assert_eq!(diff.expected, "5");
    assert!(
        detail
            .stack_frames
            .iter()
            .any(|f| f.file_path == "tests/test_calc.py" && f.line == Some(11))
    );

    // 2. unittest fallback (NO pytest markers)
    let unit_dir = TempDir::new().expect("unittest tempdir");
    write_fixture(
        unit_dir.path(),
        "tests/test_math.py",
        "import unittest\n\nclass TestMath(unittest.TestCase):\n    def test_ok(self):\n        self.assertEqual(2 + 2, 4)\n",
    );
    let unit_disc =
        discover_workspace_tests_with_options(unit_dir.path(), &DiscoveryOptions::default())
            .expect("discover unittest");
    assert!(
        unit_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::Unittest)
    );
    assert!(
        !unit_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::Pytest)
    );

    let unit_stderr = "\
test_fail (tests.test_math.TestMath) ... FAIL
test_ok (tests.test_math.TestMath) ... ok

======================================================================
FAIL: test_fail (tests.test_math.TestMath)
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"tests/test_math.py\", line 9, in test_fail
    self.assertEqual(2 + 2, 5)
AssertionError: 4 != 5

----------------------------------------------------------------------
Ran 2 tests in 0.002s

FAILED (failures=1)
";
    let parsed_unit = parse_unittest_output("unit-1", unit_stderr).expect("parse unittest");
    assert_eq!(parsed_unit.summary.passed, 1);
    assert_eq!(parsed_unit.summary.failed, 1);
    let ufail = parsed_unit
        .results
        .iter()
        .find(|r| r.status == TestStatus::Failed)
        .expect("unittest failed");
    let udetail = ufail.failure.as_ref().expect("unittest failure detail");
    assert_eq!(
        udetail.diff.as_ref().map(|d| d.expected.as_str()),
        Some("5")
    );
    assert_eq!(udetail.diff.as_ref().map(|d| d.actual.as_str()), Some("4"));
    assert!(
        udetail
            .stack_frames
            .iter()
            .any(|f| f.file_path == "tests/test_math.py" && f.line == Some(9))
    );
}

#[test]
fn junit_maven_and_gradle_discovery_commands_xml_and_trust_guards() {
    // Maven Surefire fixture
    let mvn_dir = TempDir::new().expect("maven tempdir");
    write_fixture(
        mvn_dir.path(),
        "pom.xml",
        "<project><artifactId>demo</artifactId><dependencies><dependency><artifactId>junit-jupiter</artifactId></dependency></dependencies></project>",
    );
    write_fixture(mvn_dir.path(), "mvnw", "#!/bin/sh\n");
    write_fixture(
        mvn_dir.path(),
        "src/test/java/com/example/CalcTest.java",
        "package com.example;\nimport org.junit.jupiter.api.Test;\nimport org.junit.jupiter.api.Disabled;\nclass CalcTest {\n    @Test\n    void testAdd() {}\n    @Disabled\n    @Test\n    void testSlow() {}\n}\n",
    );

    let mvn_disc =
        discover_workspace_tests_with_options(mvn_dir.path(), &DiscoveryOptions::default())
            .expect("discover maven");
    assert!(
        mvn_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::JunitMaven)
    );
    assert_eq!(mvn_disc.total_tests, 2);

    let mvn_req = TestRunRequest {
        run_id: "mvn-1".into(),
        workspace_root: mvn_dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::JunitMaven,
        scope: TestRunScope::SingleTest,
        target_files: vec!["src/test/java/com/example/CalcTest.java".into()],
        test_ids: vec!["junit:com.example.CalcTest#testAdd".into()],
        test_name_pattern: Some("com.example.CalcTest#testAdd".into()),
        watch: false,
        collect_coverage: false,
        extra_args: vec![],
    };
    let trusted_mvn = build_test_command_with_context(
        &mvn_req,
        &RunnerExecutionContext {
            workspace_trusted: true,
            ..Default::default()
        },
    )
    .expect("trusted maven cmd");
    assert!(trusted_mvn.program.ends_with("mvnw") || trusted_mvn.program.ends_with("mvnw.cmd"));
    assert!(
        trusted_mvn
            .args
            .contains(&"-Dtest=com.example.CalcTest#testAdd".to_string())
    );

    let untrusted_mvn = build_test_command_with_context(
        &mvn_req,
        &RunnerExecutionContext {
            workspace_trusted: false,
            ..Default::default()
        },
    )
    .expect("untrusted maven cmd");
    assert!(
        untrusted_mvn.program == "mvn" || untrusted_mvn.program == "mvn.cmd",
        "untrusted workspace must NOT invoke ./mvnw"
    );

    let surefire_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="com.example.CalcTest" tests="2" failures="1" errors="0" skipped="0" time="0.120">
  <testcase classname="com.example.CalcTest" name="testAdd()" time="0.015"/>
  <testcase classname="com.example.CalcTest" name="testSub()" time="0.025">
    <failure message="expected: &lt;5&gt; but was: &lt;4&gt;" type="org.opentest4j.AssertionFailedError">org.opentest4j.AssertionFailedError: expected: &lt;5&gt; but was: &lt;4&gt;
	at org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:545)
	at com.example.CalcTest.testSub(CalcTest.java:24)
    </failure>
  </testcase>
</testsuite>"#;
    let parsed = parse_junit_xml(
        "mvn-1",
        dc_test::TestFramework::JunitMaven,
        surefire_xml,
        Some(mvn_dir.path()),
    )
    .expect("parse surefire xml");
    assert_eq!(parsed.summary.passed, 1);
    assert_eq!(parsed.summary.failed, 1);
    let fail = parsed
        .results
        .iter()
        .find(|r| r.status == TestStatus::Failed)
        .expect("maven failure");
    let diff = fail
        .failure
        .as_ref()
        .and_then(|f| f.diff.as_ref())
        .expect("junit diff");
    assert_eq!(diff.expected, "5");
    assert_eq!(diff.actual, "4");
    assert!(
        fail.failure
            .as_ref()
            .expect("detail")
            .stack_frames
            .iter()
            .any(|sf| sf.file_path.ends_with("CalcTest.java") && sf.line == Some(24))
    );

    // Gradle fixture
    let gr_dir = TempDir::new().expect("gradle tempdir");
    write_fixture(gr_dir.path(), "build.gradle.kts", "plugins { java }\n");
    write_fixture(gr_dir.path(), "gradlew", "#!/bin/sh\n");
    write_fixture(
        gr_dir.path(),
        "src/test/java/com/example/OrderTest.java",
        "package com.example;\nclass OrderTest {\n    @Test\n    void testOrder() {}\n}\n",
    );
    let gr_req = TestRunRequest {
        run_id: "gr-1".into(),
        workspace_root: gr_dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::JunitGradle,
        scope: TestRunScope::SingleTest,
        target_files: vec!["src/test/java/com/example/OrderTest.java".into()],
        test_ids: vec![],
        test_name_pattern: Some("com.example.OrderTest#testOrder".into()),
        watch: true,
        collect_coverage: false,
        extra_args: vec![],
    };
    let gr_spec = build_test_command_with_context(
        &gr_req,
        &RunnerExecutionContext {
            workspace_trusted: true,
            ..Default::default()
        },
    )
    .expect("gradle cmd");
    assert!(gr_spec.args.contains(&"--tests".to_string()));
    assert!(
        gr_spec
            .args
            .contains(&"com.example.OrderTest.testOrder".to_string())
    );
    assert!(gr_spec.args.contains(&"--continuous".to_string()));
}

#[test]
fn go_dotnet_phpunit_discovery_commands_and_parsers() {
    // 1. Go discovery & JSON parsing (subtests + benchmarks)
    let go_dir = TempDir::new().expect("go tempdir");
    write_fixture(
        go_dir.path(),
        "go.mod",
        "module example.com/demo\n\ngo 1.22\n",
    );
    write_fixture(
        go_dir.path(),
        "calc/calc_test.go",
        "package calc\nimport \"testing\"\nfunc TestMath(t *testing.T) {\n    t.Run(\"add\", func(t *testing.T) {})\n    t.Run(\"sub\", func(t *testing.T) {})\n}\nfunc BenchmarkMath(b *testing.B) {}\n",
    );
    let go_disc =
        discover_workspace_tests_with_options(go_dir.path(), &DiscoveryOptions::default())
            .expect("discover go");
    assert!(
        go_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::GoTest)
    );
    assert_eq!(go_disc.total_tests, 3); // TestMath/add, TestMath/sub, BenchmarkMath

    let sub_req = TestRunRequest {
        run_id: "go-sub".into(),
        workspace_root: go_dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::GoTest,
        scope: TestRunScope::SingleTest,
        target_files: vec!["calc/calc_test.go".into()],
        test_ids: vec![],
        test_name_pattern: Some("TestMath/sub".into()),
        watch: false,
        collect_coverage: false,
        extra_args: vec![],
    };
    let sub_spec = build_test_command_with_context(&sub_req, &RunnerExecutionContext::default())
        .expect("go subtest cmd");
    assert!(sub_spec.args.contains(&"-json".to_string()));
    assert!(sub_spec.args.contains(&"^TestMath$/^sub$".to_string()));

    let bench_req = TestRunRequest {
        test_name_pattern: Some("BenchmarkMath".into()),
        ..sub_req.clone()
    };
    let bench_spec =
        build_test_command_with_context(&bench_req, &RunnerExecutionContext::default())
            .expect("go bench cmd");
    assert!(bench_spec.args.contains(&"-bench".to_string()));
    assert!(bench_spec.args.contains(&"^BenchmarkMath$".to_string()));

    let go_json = "\
{\"Action\":\"run\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath\"}\n\
{\"Action\":\"run\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath/add\"}\n\
{\"Action\":\"pass\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath/add\",\"Elapsed\":0.01}\n\
{\"Action\":\"run\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath/sub\"}\n\
{\"Action\":\"output\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath/sub\",\"Output\":\"    calc_test.go:12: got 4, want 5\\n\"}\n\
{\"Action\":\"fail\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath/sub\",\"Elapsed\":0.02}\n\
{\"Action\":\"fail\",\"Package\":\"example.com/demo/calc\",\"Test\":\"TestMath\",\"Elapsed\":0.03}\n";
    let go_parsed =
        parse_go_test_json_output("go-1", go_json, Some(go_dir.path())).expect("parse go json");
    assert_eq!(go_parsed.summary.passed, 1);
    assert_eq!(go_parsed.summary.failed, 1);
    let go_fail = go_parsed
        .results
        .iter()
        .find(|r| r.full_name.ends_with("TestMath/sub"))
        .expect("subtest fail");
    let go_detail = go_fail.failure.as_ref().expect("go detail");
    assert_eq!(
        go_detail.diff.as_ref().map(|d| d.expected.as_str()),
        Some("5")
    );
    assert_eq!(
        go_detail.diff.as_ref().map(|d| d.actual.as_str()),
        Some("4")
    );
    assert!(
        go_detail
            .stack_frames
            .iter()
            .any(|sf| sf.file_path.ends_with("calc_test.go") && sf.line == Some(12))
    );

    // 2. .NET TRX parsing + discovery
    let net_dir = TempDir::new().expect("dotnet tempdir");
    write_fixture(
        net_dir.path(),
        "Demo.Tests.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>",
    );
    write_fixture(
        net_dir.path(),
        "CalcTests.cs",
        "namespace Demo.Tests;\npublic class CalcTests {\n    [Fact]\n    public void AddsNumbers() {}\n}\n",
    );
    let net_disc =
        discover_workspace_tests_with_options(net_dir.path(), &DiscoveryOptions::default())
            .expect("discover dotnet");
    assert!(
        net_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::Dotnet)
    );
    let trx = r#"<?xml version="1.0" encoding="utf-8"?>
<TestRun>
  <Results>
    <UnitTestResult testName="Demo.Tests.CalcTests.AddsNumbers" outcome="Failed" duration="00:00:00.0150000">
      <Output>
        <ErrorInfo>
          <Message>Assert.Equal() Failure
Expected: 5
Actual:   4</Message>
          <StackTrace>   at Demo.Tests.CalcTests.AddsNumbers() in CalcTests.cs:line 8</StackTrace>
        </ErrorInfo>
      </Output>
    </UnitTestResult>
  </Results>
</TestRun>"#;
    let trx_parsed = parse_dotnet_trx_xml("net-1", trx).expect("parse trx");
    assert_eq!(trx_parsed.summary.failed, 1);
    let net_diff = trx_parsed.results[0]
        .failure
        .as_ref()
        .and_then(|f| f.diff.as_ref())
        .expect("dotnet diff");
    assert_eq!(net_diff.expected, "5");
    assert_eq!(net_diff.actual, "4");

    // 3. PHPUnit discovery + command trust boundary
    let php_dir = TempDir::new().expect("php tempdir");
    write_fixture(php_dir.path(), "phpunit.xml", "<phpunit></phpunit>");
    write_fixture(php_dir.path(), "vendor/bin/phpunit", "#!/bin/sh\n");
    write_fixture(
        php_dir.path(),
        "tests/CalcTest.php",
        "<?php\nclass CalcTest extends TestCase {\n    public function testAdds(): void {}\n}\n",
    );
    let php_disc =
        discover_workspace_tests_with_options(php_dir.path(), &DiscoveryOptions::default())
            .expect("discover phpunit");
    assert!(
        php_disc
            .frameworks
            .iter()
            .any(|f| f.framework == dc_test::TestFramework::Phpunit)
    );
    let php_req = TestRunRequest {
        run_id: "php-1".into(),
        workspace_root: php_dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::Phpunit,
        scope: TestRunScope::All,
        target_files: vec![],
        test_ids: vec![],
        test_name_pattern: None,
        watch: false,
        collect_coverage: false,
        extra_args: vec![],
    };
    let untrusted_php = build_test_command_with_context(
        &php_req,
        &RunnerExecutionContext {
            workspace_trusted: false,
            ..Default::default()
        },
    )
    .expect("untrusted phpunit cmd");
    assert_eq!(untrusted_php.program, "phpunit");
}

#[test]
fn parses_coverage_py_jacoco_cobertura_and_go_coverprofile() {
    // 1. coverage.py JSON
    let cov_py = r#"{
        "meta": { "version": "7.6.0" },
        "files": {
            "pkg/calc.py": {
                "executed_lines": [1, 2, 5],
                "missing_lines": [6],
                "excluded_lines": [],
                "executed_branches": [[5, 6]],
                "missing_branches": [[5, 7]]
            }
        }
    }"#;
    let py_rep = parse_coverage_py_json(cov_py, None).expect("coverage.py json");
    assert_eq!(py_rep.format, CoverageFormat::CoveragePyJson);
    assert_eq!(py_rep.files.len(), 1);
    assert_eq!(py_rep.files[0].file_path, "pkg/calc.py");
    assert_eq!(py_rep.files[0].lines_covered, 3);
    assert_eq!(py_rep.files[0].lines_total, 4);

    // 2. JaCoCo XML
    let jacoco = r#"<?xml version="1.0" encoding="UTF-8"?>
<report name="demo">
  <package name="com/example">
    <sourcefile name="Calc.java">
      <line nr="10" mi="0" ci="3" mb="0" cb="0"/>
      <line nr="11" mi="2" ci="0" mb="0" cb="0"/>
      <line nr="12" mi="0" ci="2" mb="1" cb="1"/>
    </sourcefile>
  </package>
</report>"#;
    let java_rep = parse_jacoco_xml(jacoco, None).expect("jacoco xml");
    assert_eq!(java_rep.format, CoverageFormat::JacocoXml);
    assert_eq!(java_rep.files.len(), 1);
    assert_eq!(java_rep.files[0].lines_covered, 2);
    assert_eq!(java_rep.files[0].lines_total, 3);
    assert_eq!(java_rep.files[0].branches_covered, 1);
    assert_eq!(java_rep.files[0].branches_total, 2);

    // 3. Cobertura XML
    let cobertura = r#"<?xml version="1.0" ?>
<coverage version="7.6">
  <packages>
    <package name="pkg">
      <classes>
        <class name="calc.py" filename="pkg/calc.py">
          <lines>
            <line number="1" hits="2"/>
            <line number="2" hits="0"/>
          </lines>
        </class>
      </classes>
    </package>
  </packages>
</coverage>"#;
    let cob_rep = parse_cobertura_xml(cobertura, None).expect("cobertura xml");
    assert_eq!(cob_rep.format, CoverageFormat::CoberturaXml);
    assert_eq!(cob_rep.files[0].lines_covered, 1);
    assert_eq!(cob_rep.files[0].lines_total, 2);

    // 4. Go coverprofile with go.mod module stripping + auto-detect
    let go_dir = TempDir::new().expect("go cov dir");
    write_fixture(
        go_dir.path(),
        "go.mod",
        "module example.com/demo\n\ngo 1.22\n",
    );
    let cover = "\
mode: atomic
example.com/demo/calc/calc.go:3.25,5.2 2 1
example.com/demo/calc/calc.go:7.25,8.2 1 0
";
    let go_rep = parse_go_coverprofile(cover, Some(go_dir.path())).expect("go coverprofile");
    assert_eq!(go_rep.format, CoverageFormat::GoCoverProfile);
    assert_eq!(go_rep.files[0].file_path, "calc/calc.go");
    assert!(go_rep.files[0].lines_covered >= 2);

    let auto =
        parse_coverage_auto_in_workspace(None, cover, Some(go_dir.path())).expect("auto cover");
    assert_eq!(auto.format, CoverageFormat::GoCoverProfile);
}

#[test]
fn plans_affected_tests_via_dc_arch_for_python_java_and_go() {
    let dir = TempDir::new().expect("polyglot impact tempdir");
    write_fixture(dir.path(), "pytest.ini", "[pytest]\n");
    write_fixture(dir.path(), "pkg/__init__.py", "");
    write_fixture(
        dir.path(),
        "pkg/calc.py",
        "def add(a, b):\n    return a + b\n",
    );
    write_fixture(dir.path(), "pkg/other.py", "def noop():\n    return 0\n");
    write_fixture(
        dir.path(),
        "tests/test_calc.py",
        "from pkg.calc import add\n\ndef test_add():\n    assert add(1, 2) == 3\n",
    );
    write_fixture(
        dir.path(),
        "tests/test_other.py",
        "from pkg.other import noop\n\ndef test_noop():\n    assert noop() == 0\n",
    );

    write_fixture(dir.path(), "go.mod", "module example.com/poly\n\ngo 1.22\n");
    write_fixture(
        dir.path(),
        "gocalc/calc.go",
        "package gocalc\nfunc Add(a, b int) int { return a + b }\n",
    );
    write_fixture(
        dir.path(),
        "gocalc/calc_test.go",
        "package gocalc\nimport \"testing\"\nfunc TestAdd(t *testing.T) {}\n",
    );

    let discovered =
        discover_workspace_tests_with_options(dir.path(), &DiscoveryOptions::default())
            .expect("discover polyglot");
    let py_plan =
        plan_affected_tests_with_arch(&["pkg/calc.py".to_string()], dir.path(), &discovered.roots)
            .expect("plan python affected");
    assert!(
        py_plan
            .affected_files
            .iter()
            .any(|f| f == "tests/test_calc.py"),
        "expected tests/test_calc.py in {:?}",
        py_plan.affected_files
    );
    assert!(
        !py_plan
            .affected_files
            .iter()
            .any(|f| f == "tests/test_other.py"),
        "unrelated test_other.py should not be impacted: {:?}",
        py_plan.affected_files
    );
    assert!(
        py_plan
            .targets
            .iter()
            .any(|t| t.test_file == "tests/test_calc.py"
                && (t.reason == ImpactReason::ArchImportGraph
                    || t.reason == ImpactReason::NamingConvention))
    );

    let go_plan = plan_affected_tests_with_arch(
        &["gocalc/calc.go".to_string()],
        dir.path(),
        &discovered.roots,
    )
    .expect("plan go affected");
    assert!(
        go_plan
            .affected_files
            .iter()
            .any(|f| f == "gocalc/calc_test.go"),
        "expected gocalc/calc_test.go in {:?}",
        go_plan.affected_files
    );
}

#[tokio::test]
async fn reports_actionable_error_when_runner_binary_is_missing() {
    let dir = TempDir::new().expect("missing runner tempdir");
    let req = TestRunRequest {
        run_id: "missing-1".into(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::JunitMaven,
        scope: TestRunScope::All,
        target_files: vec![],
        test_ids: vec![],
        test_name_pattern: None,
        watch: false,
        collect_coverage: false,
        extra_args: vec![],
    };
    let spec = dc_test::TestCommandSpec {
        program: "dc-nonexistent-test-runner-binary-xyz".to_string(),
        args: vec!["test".to_string()],
        cwd: dir.path().to_path_buf(),
        env: vec![],
    };
    let err = run_command_streaming(&req, &spec, Arc::new(AtomicBool::new(false)), |_| {})
        .await
        .expect_err("missing binary must fail cleanly");
    assert_eq!(err.code, dc_core::DcErrorCode::NotFound);
    assert!(
        err.message
            .contains("dc-nonexistent-test-runner-binary-xyz"),
        "unexpected error: {}",
        err.message
    );
}

#[tokio::test]
async fn real_go_test_json_subtests_benchmarks_and_coverprofile_when_go_installed() {
    let Some(_go_bin) = which_binary(&["go"]) else {
        eprintln!("SKIP real_go_test_json: `go` toolchain not found on PATH");
        return;
    };

    let dir = TempDir::new().expect("real go tempdir");
    write_fixture(
        dir.path(),
        "go.mod",
        "module example.com/realcalc\n\ngo 1.22\n",
    );
    write_fixture(
        dir.path(),
        "calc/calc.go",
        "package calc\n\nfunc Add(a, b int) int {\n\treturn a + b\n}\n\nfunc Sub(a, b int) int {\n\treturn a - b\n}\n",
    );
    write_fixture(
        dir.path(),
        "calc/calc_test.go",
        r#"package calc

import "testing"

func TestArithmetic(t *testing.T) {
	t.Run("add_ok", func(t *testing.T) {
		if got := Add(2, 3); got != 5 {
			t.Fatalf("got %d, want %d", got, 5)
		}
	})
	t.Run("sub_fail", func(t *testing.T) {
		if got := Sub(10, 6); got != 5 {
			t.Fatalf("got %d, want %d", got, 5)
		}
	})
}

func BenchmarkAdd(b *testing.B) {
	for i := 0; i < b.N; i++ {
		_ = Add(1, 2)
	}
}
"#,
    );

    let req = TestRunRequest {
        run_id: "real-go-1".into(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::GoTest,
        scope: TestRunScope::All,
        target_files: vec![],
        test_ids: vec![],
        test_name_pattern: None,
        watch: false,
        collect_coverage: true,
        extra_args: vec![],
    };

    let mut events = Vec::new();
    let summary = run_tests_streaming_with_context(
        &req,
        &RunnerExecutionContext {
            workspace_trusted: true,
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
        |ev| events.push(ev),
    )
    .await
    .expect("real go test -json run");

    assert!(
        summary.passed >= 1,
        "expected passing Go subtest: {summary:?}"
    );
    assert!(
        summary.failed >= 1,
        "expected failing Go subtest: {summary:?}"
    );

    let coverage_ev = events.iter().find_map(|ev| match ev {
        TestRunEvent::CoverageReady { report, .. } => Some(report),
        _ => None,
    });
    let report = coverage_ev.expect("real go -coverprofile must emit CoverageReady");
    assert_eq!(report.format, CoverageFormat::GoCoverProfile);
    assert!(
        report
            .files
            .iter()
            .any(|f| f.file_path == "calc/calc.go" && f.lines_covered > 0),
        "expected calc/calc.go coverage in {:?}",
        report.files
    );

    // Also run structured agent test loop with `affected: true`!
    let structured = execute_structured_test_run(
        &StructuredTestRunRequest {
            framework: Some(dc_test::TestFramework::GoTest),
            affected: true,
            changed_files: vec!["calc/calc.go".into()],
            max_failures: 10,
            max_stack_frames: 6,
            ..StructuredTestRunRequest::new(dir.path().to_path_buf())
        },
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .expect("structured go test run");

    assert_eq!(structured.framework, dc_test::TestFramework::GoTest);
    assert!(!structured.passed);
    assert_eq!(
        structured.affected_files,
        vec!["calc/calc_test.go".to_string()]
    );
    assert!(!structured.failures.is_empty());
    let f0 = &structured.failures[0];
    assert!(f0.name.contains("sub_fail"), "unexpected failure: {f0:?}");
    assert_eq!(f0.diff.as_ref().map(|d| d.expected.as_str()), Some("5"));
    assert_eq!(f0.diff.as_ref().map(|d| d.actual.as_str()), Some("4"));
    assert!(f0.stack_trace.len() <= 6);

    // Run real Go benchmark via single-test filter
    let bench_req = TestRunRequest {
        run_id: "real-go-bench".into(),
        workspace_root: dir.path().to_string_lossy().into_owned(),
        framework: dc_test::TestFramework::GoTest,
        scope: TestRunScope::SingleTest,
        target_files: vec!["calc/calc_test.go".into()],
        test_ids: vec![],
        test_name_pattern: Some("BenchmarkAdd".into()),
        watch: false,
        collect_coverage: false,
        extra_args: vec!["-benchtime=1x".into()],
    };
    let bench_summary = run_tests_streaming_with_context(
        &bench_req,
        &RunnerExecutionContext::default(),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .await
    .expect("real go benchmark");
    assert_eq!(bench_summary.failed, 0);
}

#[tokio::test]
async fn real_python_unittest_and_venv_pytest_structured_loop() {
    let Some(python_bin) = which_binary(&["python3", "python"]) else {
        eprintln!("SKIP real_python: `python3` not found on PATH");
        return;
    };

    // 1. Real `python3 -m unittest` execution
    let unit_dir = TempDir::new().expect("real unittest tempdir");
    write_fixture(
        unit_dir.path(),
        "tests/test_unit_calc.py",
        r#"import unittest

class TestUnitCalc(unittest.TestCase):
    def test_add(self):
        self.assertEqual(2 + 3, 5)

    def test_sub_fail(self):
        self.assertEqual(10 - 6, 5)
"#,
    );
    let unit_report = execute_structured_test_run(
        &StructuredTestRunRequest {
            framework: Some(dc_test::TestFramework::Unittest),
            max_failures: 10,
            max_stack_frames: 6,
            ..StructuredTestRunRequest::new(unit_dir.path().to_path_buf())
        },
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .expect("real unittest structured run");
    assert_eq!(unit_report.summary.passed, 1);
    assert_eq!(unit_report.summary.failed, 1);
    assert_eq!(unit_report.failures.len(), 1);
    assert_eq!(
        unit_report.failures[0]
            .diff
            .as_ref()
            .map(|d| d.expected.as_str()),
        Some("5")
    );
    assert_eq!(
        unit_report.failures[0]
            .diff
            .as_ref()
            .map(|d| d.actual.as_str()),
        Some("4")
    );

    // 2. Real Python `.venv` pytest execution (with stdlib pytest runner in TempDir `.venv`)
    let py_dir = TempDir::new().expect("real pytest venv tempdir");
    write_fixture(py_dir.path(), "pytest.ini", "[pytest]\ntestpaths = tests\n");
    write_fixture(
        py_dir.path(),
        "pkg/calc.py",
        "def add(a, b):\n    return a + b\n\ndef sub(a, b):\n    return a - b\n",
    );
    write_fixture(
        py_dir.path(),
        "tests/test_calc.py",
        r#"from pkg.calc import add, sub

def test_add():
    assert add(2, 3) == 5

def test_sub():
    got = sub(10, 6)
    assert got == 5, f"assert {got} == 5"
"#,
    );
    let venv_py = create_venv_with_stdlib_pytest(py_dir.path(), &python_bin);

    // Verify real `--collect-only -q` discovery through `.venv`
    let collected = collect_pytest_nodeids(py_dir.path(), &venv_py).expect("collect pytest");
    let collected_calc = collected
        .get("tests/test_calc.py")
        .expect("collected tests/test_calc.py");
    assert_eq!(collected_calc.len(), 2);

    // Verify full workspace discovery with live collect enabled
    let discovered = discover_workspace_tests_with_options(
        py_dir.path(),
        &DiscoveryOptions {
            workspace_trusted: true,
            allow_live_collect: true,
            explicit_python_path: None,
        },
    )
    .expect("discover live pytest");
    assert_eq!(discovered.total_tests, 2);

    // Verify structured agent run via `affected: true` -> `dc-arch` picks `tests/test_calc.py`
    let py_report = execute_structured_test_run(
        &StructuredTestRunRequest {
            framework: Some(dc_test::TestFramework::Pytest),
            affected: true,
            changed_files: vec!["pkg/calc.py".into()],
            max_failures: 10,
            max_stack_frames: 6,
            ..StructuredTestRunRequest::new(py_dir.path().to_path_buf())
        },
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .expect("real pytest structured run");
    assert_eq!(py_report.framework, dc_test::TestFramework::Pytest);
    assert_eq!(
        py_report.affected_files,
        vec!["tests/test_calc.py".to_string()]
    );
    assert_eq!(py_report.summary.passed, 1);
    assert_eq!(py_report.summary.failed, 1);
    assert_eq!(py_report.failures.len(), 1);
    assert_eq!(
        py_report.failures[0]
            .diff
            .as_ref()
            .map(|d| d.expected.as_str()),
        Some("5")
    );
    assert_eq!(
        py_report.failures[0]
            .diff
            .as_ref()
            .map(|d| d.actual.as_str()),
        Some("4")
    );
    assert!(
        py_report.failures[0]
            .stack_trace
            .iter()
            .any(|sf| sf.file_path.ends_with("test_calc.py"))
    );

    // Verify `discover_workspace_coverage` picks up coverage.py JSON automatically
    write_fixture(
        py_dir.path(),
        "coverage.json",
        r#"{"meta":{"version":"7.6.0"},"files":{"pkg/calc.py":{"executed_lines":[1,2,4,5],"missing_lines":[]}}}"#,
    );
    let cov = discover_workspace_coverage(py_dir.path())
        .expect("discover workspace coverage")
        .expect("coverage.json present");
    assert_eq!(cov.format, CoverageFormat::CoveragePyJson);
    assert_eq!(cov.files[0].file_path, "pkg/calc.py");
}
