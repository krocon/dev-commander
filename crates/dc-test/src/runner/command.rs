use super::CARGO_LLVM_COV_REPORT_REL;
use crate::discovery::extract_cargo_package_name;
use crate::models::{TestFramework, TestRunRequest, normalize_rel_path};
use crate::registry::{RunnerExecutionContext, resolve_custom_test_runner};
use crate::runners_ext::{build_extended_test_command, derive_fallback_name_pattern};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Fully resolved OS process specification for executing a test framework.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

/// Builds a cross-platform command specification for any supported test framework.
pub fn build_test_command(request: &TestRunRequest) -> DcResult<TestCommandSpec> {
    build_test_command_with_context(request, &RunnerExecutionContext::default())
}

/// Builds a cross-platform command specification with explicit trust, venv, and artifact context.
pub fn build_test_command_with_context(
    request: &TestRunRequest,
    ctx: &RunnerExecutionContext,
) -> DcResult<TestCommandSpec> {
    if request.run_id.trim().is_empty() || request.workspace_root.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "test run request requires non-empty runId and workspaceRoot",
        ));
    }
    let cwd = PathBuf::from(&request.workspace_root);
    if let Some(ref runner_id) = request.runner_id
        && let Some(adapter) = resolve_custom_test_runner(runner_id)
    {
        return adapter.build_command(request, ctx);
    }
    if !request.framework.is_js_ts() && !request.framework.is_rust() {
        return build_extended_test_command(request, &cwd, ctx);
    }
    let mut env = vec![
        ("CI".to_string(), "true".to_string()),
        ("NO_COLOR".to_string(), "1".to_string()),
    ];
    let (program, args) = match request.framework {
        TestFramework::Vitest => build_vitest_args(request, &cwd, ctx.workspace_trusted),
        TestFramework::Jest => build_jest_args(request, &cwd, ctx.workspace_trusted),
        TestFramework::Playwright => build_playwright_args(request, &cwd, ctx.workspace_trusted),
        TestFramework::Node => build_node_args(request),
        TestFramework::Cargo => {
            env.push(("CARGO_TERM_COLOR".to_string(), "never".to_string()));
            build_cargo_args(request, &cwd)
        }
        TestFramework::Nextest => {
            env.push(("CARGO_TERM_COLOR".to_string(), "never".to_string()));
            build_nextest_args(request, &cwd)
        }
        _ => return build_extended_test_command(request, &cwd, ctx),
    };
    Ok(TestCommandSpec {
        program,
        args,
        cwd,
        env,
    })
}

fn build_vitest_args(
    request: &TestRunRequest,
    cwd: &Path,
    workspace_trusted: bool,
) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "vitest", workspace_trusted);
    if request.watch {
        args.push("--watch".to_string());
    } else {
        args.push("run".to_string());
        args.push("--reporter=json".to_string());
    }
    if request.collect_coverage {
        args.push("--coverage".to_string());
    }
    if let Some(pattern) = derive_fallback_name_pattern(request) {
        args.push("-t".to_string());
        args.push(pattern);
    }
    for file in &request.target_files {
        args.push(normalize_rel_path(file));
    }
    args.extend(request.extra_args.iter().cloned());
    (program, args)
}

fn build_jest_args(
    request: &TestRunRequest,
    cwd: &Path,
    workspace_trusted: bool,
) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "jest", workspace_trusted);
    if request.watch {
        args.push("--watch".to_string());
    } else {
        args.push("--json".to_string());
    }
    if request.collect_coverage {
        args.push("--coverage".to_string());
    }
    if let Some(pattern) = derive_fallback_name_pattern(request) {
        args.push("-t".to_string());
        args.push(pattern);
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

fn build_playwright_args(
    request: &TestRunRequest,
    cwd: &Path,
    workspace_trusted: bool,
) -> (String, Vec<String>) {
    let (program, mut args) = resolve_node_bin(cwd, "playwright", workspace_trusted);
    args.push("test".to_string());
    args.push("--reporter=json".to_string());
    if let Some(pattern) = derive_fallback_name_pattern(request) {
        args.push("-g".to_string());
        args.push(pattern);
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
    if let Some(pattern) = derive_fallback_name_pattern(request) {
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

fn resolve_node_bin(cwd: &Path, bin_name: &str, workspace_trusted: bool) -> (String, Vec<String>) {
    if workspace_trusted {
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
