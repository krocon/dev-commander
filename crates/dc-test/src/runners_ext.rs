//! Command construction, temp-artifact management, streaming parsers, and coverage discovery
//! for extended test runners (`pytest`, `unittest`, JUnit 5 Maven Surefire, JUnit 5 Gradle,
//! `go test -json`, `.NET`, `PHPUnit`) plus improved `FailedOnly` filtering across all runners.

use crate::models::{TestFramework, TestRunRequest, TestRunScope, normalize_rel_path};
use crate::registry::RunnerExecutionContext;
use crate::runner::TestCommandSpec;
use crate::runners_artifacts::{
    DOTNET_TRX_FILE, GO_COVER_FILE, PHPUNIT_COV_FILE, PHPUNIT_JUNIT_FILE, PYTEST_COV_JSON_FILE,
    PYTEST_JUNIT_FILE, UNITTEST_COV_DATA_FILE,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::python_env::{detect_python_environment, venv_bin_dir};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Derives a fallback name-filter pattern from `request.test_ids` when `test_name_pattern` is empty
/// (used for `SingleTest` / `FailedOnly` in Vitest, Jest, Playwright, Node, Cargo, Nextest).
pub fn derive_fallback_name_pattern(request: &TestRunRequest) -> Option<String> {
    if let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        return Some(pat.trim().to_string());
    }
    if request.test_ids.is_empty()
        || !matches!(
            request.scope,
            TestRunScope::SingleTest | TestRunScope::FailedOnly | TestRunScope::Suite
        )
    {
        return None;
    }
    let names: Vec<String> = request
        .test_ids
        .iter()
        .filter_map(|id| {
            if let Some(rest) = id
                .strip_prefix("cargo:")
                .or_else(|| id.strip_prefix("nextest:"))
            {
                return Some(rest.to_string());
            }
            if let Some(rest) = id.strip_prefix("test:")
                && let Some((_, name)) = rest.split_once(':')
                && !name.is_empty()
            {
                return Some(name.to_string());
            }
            None
        })
        .collect();
    if names.is_empty() {
        return None;
    }
    if request.framework.is_rust() {
        return Some(names[0].clone());
    }
    if names.len() == 1 {
        Some(regex::escape(&names[0]))
    } else {
        let escaped: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
        Some(format!("({})", escaped.join("|")))
    }
}

/// Formats an actionable missing-runner spawn error for `std::io::ErrorKind::NotFound`.
pub fn format_spawn_error(framework: TestFramework, program: &str, err: std::io::Error) -> DcError {
    if err.kind() == std::io::ErrorKind::NotFound {
        let hint = match framework {
            TestFramework::Pytest => {
                "Install pytest in your workspace virtualenv (`pip install pytest`) or switch to unittest."
            }
            TestFramework::Unittest => "Install Python 3 (`python3`) and ensure it is on PATH.",
            TestFramework::JunitMaven => {
                "Install Apache Maven (`mvn`) or add Maven Wrapper (`./mvnw`)."
            }
            TestFramework::JunitGradle => {
                "Install Gradle (`gradle`) or add Gradle Wrapper (`./gradlew`)."
            }
            TestFramework::GoTest => "Install the Go toolchain (`go`) and ensure it is on PATH.",
            TestFramework::Dotnet => "Install the .NET SDK (`dotnet`) and ensure it is on PATH.",
            TestFramework::Phpunit => {
                "Install PHPUnit (`composer require --dev phpunit/phpunit`) or ensure `phpunit` is on PATH."
            }
            _ => "Ensure the test runner binary is installed and available on PATH.",
        };
        return DcError::new(
            DcErrorCode::NotFound,
            format!(
                "Test runner '{}' executable '{}' was not found. {hint}",
                framework.as_str(),
                program
            ),
        );
    }
    DcError::from_io(err, program)
}

/// Resolves the best trusted Python interpreter for `workspace_root` (reusing Prompt `005`
/// `dc_lsp::python_env::detect_python_environment`), optionally falling back to a trusted
/// `source_workspace_root` `.venv` when running inside an isolated Agent Git worktree.
pub fn resolve_python_interpreter(
    workspace_root: &Path,
    ctx: &RunnerExecutionContext,
) -> (String, Vec<(String, String)>) {
    let mut env_vars = Vec::new();
    let mut env_res = detect_python_environment(
        workspace_root,
        ctx.explicit_python_path.as_deref(),
        ctx.workspace_trusted,
    );

    // In isolated worktrees without their own `.venv`, check the trusted source workspace's `.venv`.
    if env_res.selected.as_ref().is_none_or(|e| !e.is_virtual_env)
        && ctx.workspace_trusted
        && let Some(ref src_ws) = ctx.source_workspace_root
    {
        let src_res = detect_python_environment(src_ws, ctx.explicit_python_path.as_deref(), true);
        if src_res.selected.as_ref().is_some_and(|e| e.is_virtual_env) {
            env_res = src_res;
        }
    }

    if let Some(selected) = env_res.selected {
        let py_path = PathBuf::from(&selected.python_path);
        if selected.is_virtual_env
            && let Some(bin_dir) = py_path.parent()
            && let Some(venv_root) = bin_dir.parent()
        {
            env_vars.push((
                "VIRTUAL_ENV".to_string(),
                venv_root.to_string_lossy().into_owned(),
            ));
            let venv_bin = venv_bin_dir(venv_root);
            if let Some(existing_path) = std::env::var_os("PATH") {
                let mut paths = vec![venv_bin];
                paths.extend(std::env::split_paths(&existing_path));
                if let Ok(joined) = std::env::join_paths(paths) {
                    env_vars.push(("PATH".to_string(), joined.to_string_lossy().into_owned()));
                }
            }
        }
        return (selected.python_path, env_vars);
    }

    (default_python_program().to_string(), env_vars)
}

#[cfg(windows)]
fn default_python_program() -> &'static str {
    "python.exe"
}

#[cfg(not(windows))]
fn default_python_program() -> &'static str {
    "python3"
}

/// Builds a [`TestCommandSpec`] for any extended framework (`Pytest`, `Unittest`, `JunitMaven`,
/// `JunitGradle`, `GoTest`, `Dotnet`, `Phpunit`).
pub fn build_extended_test_command(
    request: &TestRunRequest,
    cwd: &Path,
    ctx: &RunnerExecutionContext,
) -> DcResult<TestCommandSpec> {
    let mut env = vec![
        ("CI".to_string(), "true".to_string()),
        ("NO_COLOR".to_string(), "1".to_string()),
    ];

    let (program, args) = match request.framework {
        TestFramework::Pytest => {
            env.push(("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string()));
            let (py, py_env) = resolve_python_interpreter(cwd, ctx);
            env.extend(py_env);
            (py, build_pytest_args(request, ctx))
        }
        TestFramework::Unittest => {
            env.push(("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string()));
            if request.collect_coverage
                && let Some(ref dir) = ctx.artifact_dir
            {
                env.push((
                    "COVERAGE_FILE".to_string(),
                    dir.join(UNITTEST_COV_DATA_FILE)
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            let (py, py_env) = resolve_python_interpreter(cwd, ctx);
            env.extend(py_env);
            (py, build_unittest_args(request, cwd))
        }
        TestFramework::JunitMaven => build_maven_args(request, cwd, ctx.workspace_trusted),
        TestFramework::JunitGradle => build_gradle_args(request, cwd, ctx.workspace_trusted),
        TestFramework::GoTest => build_go_test_args(request, cwd, ctx),
        TestFramework::Dotnet => build_dotnet_args(request, ctx),
        TestFramework::Phpunit => build_phpunit_args(request, cwd, ctx),
        _ => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "framework '{}' is handled by core runner",
                    request.framework.as_str()
                ),
            ));
        }
    };

    Ok(TestCommandSpec {
        program,
        args,
        cwd: cwd.to_path_buf(),
        env,
    })
}

fn build_pytest_args(request: &TestRunRequest, ctx: &RunnerExecutionContext) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        "pytest".to_string(),
        "-v".to_string(),
        "--tb=short".to_string(),
    ];

    if let Some(ref dir) = ctx.artifact_dir {
        args.push(format!(
            "--junitxml={}",
            dir.join(PYTEST_JUNIT_FILE).display()
        ));
    }

    if request.collect_coverage {
        args.push("--cov=.".to_string());
        if let Some(ref dir) = ctx.artifact_dir {
            args.push(format!(
                "--cov-report=json:{}",
                dir.join(PYTEST_COV_JSON_FILE).display()
            ));
        } else {
            args.push("--cov-report=json:coverage.json".to_string());
        }
    }

    let explicit_nodeids: Vec<String> = request
        .test_ids
        .iter()
        .filter_map(|id| {
            id.strip_prefix("pytest:")
                .or_else(|| id.strip_prefix("suite:pytest:"))
        })
        .filter(|s| s.contains("::"))
        .map(ToString::to_string)
        .collect();

    if request.scope == TestRunScope::FailedOnly {
        if !explicit_nodeids.is_empty() {
            args.extend(explicit_nodeids);
        } else {
            args.push("--lf".to_string());
        }
    } else if matches!(
        request.scope,
        TestRunScope::SingleTest | TestRunScope::Suite
    ) && !explicit_nodeids.is_empty()
    {
        args.extend(explicit_nodeids);
    } else {
        let pattern_trimmed = request
            .test_name_pattern
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(pat) = pattern_trimmed
            && (pat.contains("::") || pat.ends_with(".py"))
        {
            // NodeIDs (`tests/test_calc.py::TestCalc` or `tests/test_calc.py::test_add`) are
            // passed positionally; pytest rejects `/` and `::` inside `-k` expressions.
            args.push(pat.to_string());
        } else {
            if let Some(pat) = pattern_trimmed {
                args.push("-k".to_string());
                args.push(pat.to_string());
            }
            for file in &request.target_files {
                args.push(normalize_rel_path(file));
            }
        }
    }

    args.extend(request.extra_args.iter().cloned());
    args
}

fn build_unittest_args(request: &TestRunRequest, cwd: &Path) -> Vec<String> {
    let mut args = vec!["-m".to_string()];
    if request.collect_coverage {
        args.extend(["coverage".to_string(), "run".to_string(), "-m".to_string()]);
    }
    args.push("unittest".to_string());

    let explicit_targets: Vec<String> = request
        .test_ids
        .iter()
        .filter_map(|id| id.strip_prefix("unittest:"))
        .map(ToString::to_string)
        .collect();

    if matches!(
        request.scope,
        TestRunScope::SingleTest | TestRunScope::FailedOnly | TestRunScope::Suite
    ) && !explicit_targets.is_empty()
    {
        args.push("-v".to_string());
        args.extend(explicit_targets);
    } else if !request.target_files.is_empty() {
        args.push("-v".to_string());
        for file in &request.target_files {
            let norm = normalize_rel_path(file);
            let dotted = norm.strip_suffix(".py").unwrap_or(&norm).replace('/', ".");
            if cwd.join(&norm).is_file() {
                args.push(dotted);
            } else {
                args.push(norm);
            }
        }
    } else {
        args.extend(["discover".to_string(), "-v".to_string()]);
        let tests_dir = cwd.join("tests");
        let root_has_py_tests = fs::read_dir(cwd)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("test_") && n.ends_with(".py"))
            });
        if !root_has_py_tests && tests_dir.is_dir() && !tests_dir.join("__init__.py").is_file() {
            args.extend(["-s".to_string(), "tests".to_string()]);
        }
        if let Some(ref pattern) = request.test_name_pattern
            && !pattern.trim().is_empty()
        {
            args.extend(["-k".to_string(), pattern.trim().to_string()]);
        }
    }

    args.extend(request.extra_args.iter().cloned());
    args
}

fn build_maven_args(
    request: &TestRunRequest,
    cwd: &Path,
    workspace_trusted: bool,
) -> (String, Vec<String>) {
    let program = resolve_maven_program(cwd, workspace_trusted);
    let mut args = vec!["test".to_string(), "--batch-mode".to_string()];

    let mut selectors: Vec<String> = Vec::new();
    if matches!(
        request.scope,
        TestRunScope::SingleTest | TestRunScope::Suite | TestRunScope::FailedOnly
    ) {
        for id in &request.test_ids {
            if let Some(spec) = id.strip_prefix("junit:") {
                selectors.push(spec.to_string());
            } else if let Some(spec) = id.strip_prefix("suite:junit:") {
                selectors.push(spec.to_string());
            }
        }
    }
    if selectors.is_empty()
        && let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        selectors.push(pat.trim().to_string());
    }
    if selectors.is_empty() && !request.target_files.is_empty() {
        for file in &request.target_files {
            if let Some(stem) = Path::new(file).file_stem().and_then(|s| s.to_str()) {
                selectors.push(stem.to_string());
            }
        }
    }

    if !selectors.is_empty() {
        args.push("-DfailIfNoTests=false".to_string());
        args.push(format!("-Dtest={}", selectors.join(",")));
    }
    if request.collect_coverage {
        args.push("jacoco:report".to_string());
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_gradle_args(
    request: &TestRunRequest,
    cwd: &Path,
    workspace_trusted: bool,
) -> (String, Vec<String>) {
    let program = resolve_gradle_program(cwd, workspace_trusted);
    let mut args = vec![
        "test".to_string(),
        "--console=plain".to_string(),
        "--rerun-tasks".to_string(),
    ];

    if request.watch {
        args.push("--continuous".to_string());
    }

    let mut filters: Vec<String> = Vec::new();
    if matches!(
        request.scope,
        TestRunScope::SingleTest | TestRunScope::Suite | TestRunScope::FailedOnly
    ) {
        for id in &request.test_ids {
            if let Some(spec) = id.strip_prefix("junit:") {
                filters.push(spec.replace('#', "."));
            } else if let Some(spec) = id.strip_prefix("suite:junit:") {
                filters.push(spec.to_string());
            }
        }
    }
    if filters.is_empty()
        && let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        filters.push(pat.trim().replace('#', "."));
    }
    if filters.is_empty() && !request.target_files.is_empty() {
        for file in &request.target_files {
            if let Some(stem) = Path::new(file).file_stem().and_then(|s| s.to_str()) {
                filters.push(format!("*{stem}"));
            }
        }
    }
    for f in filters {
        args.push("--tests".to_string());
        args.push(f);
    }

    if request.collect_coverage {
        args.push("jacocoTestReport".to_string());
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_go_test_args(
    request: &TestRunRequest,
    _cwd: &Path,
    ctx: &RunnerExecutionContext,
) -> (String, Vec<String>) {
    let mut args = vec![
        "test".to_string(),
        "-json".to_string(),
        "-count=1".to_string(),
    ];

    if request.collect_coverage {
        let cov_path = ctx
            .artifact_dir
            .as_ref()
            .map(|d| d.join(GO_COVER_FILE))
            .unwrap_or_else(|| PathBuf::from(".dc-test-coverage.out"));
        args.push(format!("-coverprofile={}", cov_path.display()));
    }

    // Collect explicit Go test names from test_ids (`go:<pkg>:<TestName>[/<Sub>]`) or pattern.
    let mut selected_names: Vec<String> = Vec::new();
    if matches!(
        request.scope,
        TestRunScope::SingleTest | TestRunScope::Suite | TestRunScope::FailedOnly
    ) {
        for id in &request.test_ids {
            if let Some(rest) = id.strip_prefix("go:")
                && let Some((_, test_name)) = rest.split_once(':')
                && !test_name.is_empty()
            {
                selected_names.push(test_name.to_string());
            }
        }
    }
    if selected_names.is_empty()
        && let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        selected_names.push(pat.trim().to_string());
    }

    let all_benchmarks =
        !selected_names.is_empty() && selected_names.iter().all(|n| n.starts_with("Benchmark"));

    if all_benchmarks {
        let regex = build_go_anchored_regex(&selected_names);
        args.push("-run".to_string());
        args.push("^$".to_string());
        args.push("-bench".to_string());
        args.push(regex);
        args.push("-benchmem".to_string());
    } else if !selected_names.is_empty() {
        args.push("-run".to_string());
        args.push(build_go_anchored_regex(&selected_names));
    }

    // Target Go packages derived from `target_files` (or `./...` for whole module).
    let mut pkg_dirs: BTreeSet<String> = BTreeSet::new();
    for file in &request.target_files {
        let norm = normalize_rel_path(file);
        let dir = Path::new(&norm)
            .parent()
            .map(|p| normalize_rel_path(&p.to_string_lossy()))
            .unwrap_or_default();
        if dir.is_empty() || dir == "." {
            pkg_dirs.insert(".".to_string());
        } else {
            pkg_dirs.insert(format!("./{dir}"));
        }
    }
    if pkg_dirs.is_empty() {
        args.push("./...".to_string());
    } else {
        args.extend(pkg_dirs);
    }

    args.extend(request.extra_args.iter().cloned());
    (go_program().to_string(), args)
}

/// Builds a Go `-run` / `-bench` anchored regex supporting subtests (`TestA/sub_1` -> `^TestA$/^sub_1$`).
pub fn build_go_anchored_regex(names: &[String]) -> String {
    if names.len() == 1 {
        let escaped_parts: Vec<String> = names[0]
            .split('/')
            .map(|seg| format!("^{}$", regex::escape(seg)))
            .collect();
        return escaped_parts.join("/");
    }
    let alts: Vec<String> = names
        .iter()
        .map(|n| {
            // For multi-test alternation, use top-level test names or escaped segments.
            let top = n.split('/').next().unwrap_or(n);
            regex::escape(top)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    format!("^({})$", alts.join("|"))
}

fn build_dotnet_args(
    request: &TestRunRequest,
    ctx: &RunnerExecutionContext,
) -> (String, Vec<String>) {
    let mut args = if request.watch {
        vec!["watch".to_string(), "test".to_string()]
    } else {
        vec!["test".to_string()]
    };

    if !request.watch
        && let Some(ref dir) = ctx.artifact_dir
    {
        args.push("--results-directory".to_string());
        args.push(dir.to_string_lossy().into_owned());
        args.push("--logger".to_string());
        args.push(format!("trx;LogFileName={DOTNET_TRX_FILE}"));
    }

    if request.collect_coverage {
        args.push("--collect:XPlat Code Coverage".to_string());
    }

    let mut filters: Vec<String> = Vec::new();
    for id in &request.test_ids {
        if let Some(fqn) = id.strip_prefix("dotnet:") {
            filters.push(format!("FullyQualifiedName~{fqn}"));
        }
    }
    if filters.is_empty()
        && let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        filters.push(format!("FullyQualifiedName~{}", pat.trim()));
    }
    if !filters.is_empty() {
        args.push("--filter".to_string());
        args.push(filters.join("|"));
    }

    args.extend(request.extra_args.iter().cloned());
    (dotnet_program().to_string(), args)
}

fn build_phpunit_args(
    request: &TestRunRequest,
    cwd: &Path,
    ctx: &RunnerExecutionContext,
) -> (String, Vec<String>) {
    let program = resolve_phpunit_program(cwd, ctx.workspace_trusted);
    let mut args = Vec::new();

    if let Some(ref dir) = ctx.artifact_dir {
        args.push("--log-junit".to_string());
        args.push(dir.join(PHPUNIT_JUNIT_FILE).to_string_lossy().into_owned());
    }
    if request.collect_coverage {
        args.push("--coverage-cobertura".to_string());
        let cov = ctx
            .artifact_dir
            .as_ref()
            .map(|d| d.join(PHPUNIT_COV_FILE))
            .unwrap_or_else(|| PathBuf::from("coverage.xml"));
        args.push(cov.to_string_lossy().into_owned());
    }

    let mut patterns: Vec<String> = Vec::new();
    for id in &request.test_ids {
        if let Some(spec) = id.strip_prefix("phpunit:") {
            patterns.push(regex::escape(spec));
        }
    }
    if patterns.is_empty()
        && let Some(ref pat) = request.test_name_pattern
        && !pat.trim().is_empty()
    {
        patterns.push(pat.trim().to_string());
    }
    if !patterns.is_empty() {
        args.push("--filter".to_string());
        args.push(patterns.join("|"));
    }
    for file in &request.target_files {
        args.push(normalize_rel_path(file));
    }

    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn resolve_maven_program(cwd: &Path, workspace_trusted: bool) -> String {
    if workspace_trusted {
        #[cfg(windows)]
        let wrapper = cwd.join("mvnw.cmd");
        #[cfg(not(windows))]
        let wrapper = cwd.join("mvnw");
        if wrapper.is_file() {
            return wrapper.to_string_lossy().into_owned();
        }
    }
    #[cfg(windows)]
    {
        "mvn.cmd".to_string()
    }
    #[cfg(not(windows))]
    {
        "mvn".to_string()
    }
}

fn resolve_gradle_program(cwd: &Path, workspace_trusted: bool) -> String {
    if workspace_trusted {
        #[cfg(windows)]
        let wrapper = cwd.join("gradlew.bat");
        #[cfg(not(windows))]
        let wrapper = cwd.join("gradlew");
        if wrapper.is_file() {
            return wrapper.to_string_lossy().into_owned();
        }
    }
    #[cfg(windows)]
    {
        "gradle.bat".to_string()
    }
    #[cfg(not(windows))]
    {
        "gradle".to_string()
    }
}

fn resolve_phpunit_program(cwd: &Path, workspace_trusted: bool) -> String {
    if workspace_trusted {
        #[cfg(windows)]
        let local = cwd.join("vendor").join("bin").join("phpunit.bat");
        #[cfg(not(windows))]
        let local = cwd.join("vendor").join("bin").join("phpunit");
        if local.is_file() {
            return local.to_string_lossy().into_owned();
        }
    }
    #[cfg(windows)]
    {
        "phpunit.bat".to_string()
    }
    #[cfg(not(windows))]
    {
        "phpunit".to_string()
    }
}

#[cfg(windows)]
fn go_program() -> &'static str {
    "go.exe"
}

#[cfg(not(windows))]
fn go_program() -> &'static str {
    "go"
}

#[cfg(windows)]
fn dotnet_program() -> &'static str {
    "dotnet.exe"
}

#[cfg(not(windows))]
fn dotnet_program() -> &'static str {
    "dotnet"
}
