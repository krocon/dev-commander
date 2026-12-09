//! Extended workspace test framework detection and test discovery for Python (`pytest` via
//! static parsing + trusted `--collect-only`, `unittest` fallback), Java (JUnit 5 via Maven
//! Surefire & Gradle), Go (`*_test.go` incl. `t.Run` subtests & `Benchmark*`), .NET (`*.cs`),
//! PHPUnit (`*Test.php`), and declarative language-pack runners.

use crate::declarative_runner::discover_declarative_pack_tests;
use crate::discovery::{discover_workspace_tests, workspace_walker};
use crate::discovery_polyglot::{
    infer_dotnet_project_name, infer_go_package_name, infer_java_package_display,
    infer_php_package_name, parse_csharp_tests, parse_go_tests, parse_java_tests, parse_php_tests,
    resolve_java_file_framework,
};
use crate::models::{
    DetectedFramework, TestDiscoveryResult, TestFramework, TestNode, TestNodeKind, TestStatus,
    normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::python_env::detect_python_environment;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PYTEST_COLLECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Validates that `workspace_root` exists and is a directory.
pub(crate) fn validate_workspace_root(workspace_root: &Path) -> DcResult<()> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "workspace root is not a directory",
            workspace_root,
        ));
    }
    Ok(())
}

/// Options controlling live vs. purely static workspace test discovery.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryOptions {
    /// Only when `true` may discovery execute trusted workspace tooling (e.g. `pytest --collect-only`
    /// inside the workspace's `.venv`). In Restricted Mode (`false`), discovery is strictly static.
    pub workspace_trusted: bool,
    /// Enables running `pytest --collect-only -q` when `workspace_trusted == true`.
    pub allow_live_collect: bool,
    /// Optional explicit Python interpreter override from user settings.
    pub explicit_python_path: Option<PathBuf>,
}

/// Detects extended test frameworks (`Pytest`, `Unittest`, `JunitMaven`, `JunitGradle`,
/// `GoTest`, `Dotnet`, `Phpunit`) across `workspace_root` purely via passive filesystem reads.
pub fn detect_extended_frameworks(
    workspace_root: &Path,
    found: &mut BTreeMap<(String, TestFramework), DetectedFramework>,
) {
    let mut python_test_dirs: Vec<(String, String, bool)> = Vec::new(); // (rel_file, parent_rel, looks_unittest)

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let rel = rel_path_str(workspace_root, path);
        let parent_rel = path
            .parent()
            .map(|p| rel_path_str(workspace_root, p))
            .unwrap_or_default();

        // Python markers
        if matches!(file_name, "pytest.ini" | "conftest.py") {
            record_fw(found, TestFramework::Pytest, &rel, &parent_rel);
        } else if matches!(file_name, "pyproject.toml" | "setup.cfg" | "tox.ini") {
            if let Ok(content) = fs::read_to_string(path)
                && (content.contains("[tool.pytest")
                    || content.contains("[pytest]")
                    || content.contains("[tool:pytest]")
                    || content.contains("\"pytest\"")
                    || content.contains("'pytest'")
                    || content.contains("pytest>=")
                    || content.contains("pytest=="))
            {
                record_fw(found, TestFramework::Pytest, &rel, &parent_rel);
            }
        } else if is_python_test_path(path) {
            if let Ok(content) = fs::read_to_string(path) {
                let uses_pytest = content.contains("import pytest")
                    || content.contains("from pytest")
                    || content.contains("@pytest.");
                let uses_unittest =
                    content.contains("import unittest") || content.contains("unittest.TestCase");
                if uses_pytest {
                    record_fw(found, TestFramework::Pytest, &rel, &parent_rel);
                } else {
                    python_test_dirs.push((rel.clone(), parent_rel.clone(), uses_unittest));
                }
            }
        }
        // Java Maven / Gradle markers
        else if file_name == "pom.xml" {
            record_fw(found, TestFramework::JunitMaven, &rel, &parent_rel);
        } else if matches!(
            file_name,
            "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts"
        ) {
            record_fw(found, TestFramework::JunitGradle, &rel, &parent_rel);
        }
        // Go markers
        else if matches!(file_name, "go.mod" | "go.work") || file_name.ends_with("_test.go") {
            let root = if file_name.ends_with("_test.go") {
                find_nearest_marker_rel(path, workspace_root, &["go.mod", "go.work"])
                    .unwrap_or_else(|| parent_rel.clone())
            } else {
                parent_rel.clone()
            };
            record_fw(found, TestFramework::GoTest, &rel, &root);
        }
        // .NET markers
        else if file_name.ends_with(".csproj")
            || file_name.ends_with(".fsproj")
            || file_name.ends_with(".sln")
        {
            let lower_name = file_name.to_ascii_lowercase();
            let is_test_proj = file_name.ends_with(".sln")
                || lower_name.ends_with(".tests.csproj")
                || lower_name.ends_with(".test.csproj")
                || fs::read_to_string(path).is_ok_and(|c| {
                    c.contains("Microsoft.NET.Test.Sdk")
                        || c.contains("xunit")
                        || c.contains("NUnit")
                        || c.contains("MSTest")
                });
            if is_test_proj {
                record_fw(found, TestFramework::Dotnet, &rel, &parent_rel);
            }
        }
        // PHPUnit markers
        else if matches!(file_name, "phpunit.xml" | "phpunit.xml.dist") {
            record_fw(found, TestFramework::Phpunit, &rel, &parent_rel);
        } else if file_name == "composer.json"
            && let Ok(content) = fs::read_to_string(path)
            && content.contains("phpunit/phpunit")
        {
            record_fw(found, TestFramework::Phpunit, &rel, &parent_rel);
        }
    }

    // For Python test files without explicit pytest config, select `Unittest` if unittest.TestCase
    // is used and no pytest marker exists in the workspace; otherwise default to `Pytest`.
    let has_pytest = found.keys().any(|(_, fw)| *fw == TestFramework::Pytest);
    for (rel, parent_rel, looks_unittest) in python_test_dirs {
        if looks_unittest && !has_pytest {
            record_fw(found, TestFramework::Unittest, &rel, &parent_rel);
        } else if !has_pytest {
            record_fw(found, TestFramework::Pytest, &rel, &parent_rel);
        }
    }
}

/// Discovers ALL workspace tests across JS/TS, Rust, Python (pytest + unittest), Java (Maven +
/// Gradle JUnit 5), Go (tests + subtests + benchmarks), .NET, and PHPUnit.
///
/// When `options.workspace_trusted && options.allow_live_collect` is true and a pytest project
/// is detected, runs `<venv_python> -m pytest --collect-only -q` to discover parametrized/dynamic
/// test nodeids and merges them with static line numbers.
pub fn discover_workspace_tests_with_options(
    workspace_root: &Path,
    options: &DiscoveryOptions,
) -> DcResult<TestDiscoveryResult> {
    if !workspace_root.exists() || !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "workspace root does not exist or is not a directory",
            workspace_root,
        ));
    }

    // 1. Run base JS/TS + Rust discovery (which already calls `detect_frameworks` including extended).
    let mut base = discover_workspace_tests(workspace_root)?;
    let frameworks = base.frameworks.clone();

    let has_pytest = frameworks
        .iter()
        .any(|f| f.framework == TestFramework::Pytest);
    let has_explicit_pytest_marker = frameworks.iter().any(|f| {
        f.framework == TestFramework::Pytest
            && !f.config_path.ends_with(".py")
            && !f.config_path.is_empty()
            || f.config_path.ends_with("conftest.py")
    });
    let has_unittest = frameworks
        .iter()
        .any(|f| f.framework == TestFramework::Unittest);
    let has_maven = frameworks
        .iter()
        .any(|f| f.framework == TestFramework::JunitMaven);
    let has_gradle = frameworks
        .iter()
        .any(|f| f.framework == TestFramework::JunitGradle);

    // Optional live pytest `--collect-only` in trusted workspaces ONLY.
    let live_pytest_nodeids: HashMap<String, Vec<String>> =
        if has_pytest && options.workspace_trusted && options.allow_live_collect {
            let py_env = detect_python_environment(
                workspace_root,
                options.explicit_python_path.as_deref(),
                true,
            );
            py_env
                .selected
                .and_then(|env| collect_pytest_nodeids(workspace_root, Path::new(&env.python_path)))
                .unwrap_or_default()
        } else {
            HashMap::new()
        };

    // When pytest was only inferred heuristically (no pytest.ini/pyproject/conftest marker)
    // and live collect yielded nothing, let `unittest.TestCase` files fall back to `Unittest`.
    let default_py_fw =
        if has_pytest && (has_explicit_pytest_marker || !live_pytest_nodeids.is_empty()) {
            TestFramework::Pytest
        } else if has_unittest {
            TestFramework::Unittest
        } else if has_pytest {
            TestFramework::Pytest
        } else {
            TestFramework::Unittest
        };

    let mut package_files: BTreeMap<(String, TestFramework), Vec<TestNode>> = BTreeMap::new();
    let mut candidate_paths: Vec<PathBuf> = Vec::new();

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if is_python_test_path(path)
            || is_java_test_path(path)
            || is_go_test_path(path)
            || is_csharp_test_path(path)
            || is_php_test_path(path)
        {
            candidate_paths.push(path.to_path_buf());
        }
    }
    candidate_paths.sort();

    let ws_name = workspace_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace")
        .to_string();

    for path in candidate_paths {
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        let rel_path = rel_path_str(workspace_root, &path);

        let (fw, children, pkg_name) = if is_python_test_path(&path) {
            let uses_unittest_only = (source.contains("unittest.TestCase")
                || source.contains("from unittest import TestCase"))
                && !source.contains("pytest")
                && (!has_explicit_pytest_marker && live_pytest_nodeids.is_empty());
            let fw = if uses_unittest_only {
                TestFramework::Unittest
            } else {
                default_py_fw
            };
            let mut nodes = parse_python_tests(&source, &rel_path, fw);
            if fw == TestFramework::Pytest
                && let Some(collected) = live_pytest_nodeids.get(&rel_path)
            {
                nodes = merge_pytest_collected_nodeids(&rel_path, nodes, collected);
            }
            let pkg = infer_python_package_name(&path, workspace_root, &ws_name);
            (fw, nodes, pkg)
        } else if is_java_test_path(&path) {
            let fw = resolve_java_file_framework(&path, workspace_root, has_maven, has_gradle);
            let nodes = parse_java_tests(&source, &rel_path, fw);
            let pkg = infer_java_package_display(&source, &ws_name);
            (fw, nodes, pkg)
        } else if is_go_test_path(&path) {
            let nodes = parse_go_tests(&source, &rel_path);
            let pkg = infer_go_package_name(&path, workspace_root, &ws_name);
            (TestFramework::GoTest, nodes, pkg)
        } else if is_csharp_test_path(&path) {
            let nodes = parse_csharp_tests(&source, &rel_path);
            let pkg = infer_dotnet_project_name(&path, workspace_root, &ws_name);
            (TestFramework::Dotnet, nodes, pkg)
        } else {
            let nodes = parse_php_tests(&source, &rel_path);
            let pkg = infer_php_package_name(&path, workspace_root, &ws_name);
            (TestFramework::Phpunit, nodes, pkg)
        };

        if children.is_empty() {
            continue;
        }

        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&rel_path)
            .to_string();

        let file_node = TestNode {
            id: format!("file:{rel_path}"),
            label: file_label,
            full_name: rel_path.clone(),
            kind: TestNodeKind::File,
            framework: fw,
            runner_id: None,
            file_path: Some(rel_path),
            line: Some(1),
            column: Some(1),
            status: TestStatus::Pending,
            duration_ms: None,
            tags: Vec::new(),
            failure: None,
            children,
        };

        package_files
            .entry((pkg_name, fw))
            .or_default()
            .push(file_node);
    }

    for ((pkg_name, fw), mut files) in package_files {
        files.sort_by(|a, b| a.full_name.cmp(&b.full_name));
        base.total_files += files.len();
        for f in &files {
            base.total_suites += f.count_suites();
            base.total_tests += f.count_tests();
        }
        base.roots.push(TestNode {
            id: format!("pkg:{pkg_name}:{}", fw.as_str()),
            label: pkg_name.clone(),
            full_name: pkg_name,
            kind: TestNodeKind::Package,
            framework: fw,
            runner_id: None,
            file_path: None,
            line: None,
            column: None,
            status: TestStatus::Pending,
            duration_ms: None,
            tags: Vec::new(),
            failure: None,
            children: files,
        });
    }

    // 3. Merge declarative language-pack (`019`) test runners registered in `TestRunnerRegistry`.
    let (pack_frameworks, pack_roots) = discover_declarative_pack_tests(workspace_root, options);
    for fw in pack_frameworks {
        if !base.frameworks.iter().any(|existing| {
            existing.runner_id == fw.runner_id
                && existing.framework == fw.framework
                && existing.config_path == fw.config_path
        }) {
            base.frameworks.push(fw);
        }
    }
    for root in pack_roots {
        base.total_files += root
            .children
            .iter()
            .filter(|c| c.kind == TestNodeKind::File)
            .count();
        base.total_suites += root.count_suites();
        base.total_tests += root.count_tests();
        base.roots.push(root);
    }

    Ok(base)
}

// ---------------------------------------------------------------------------
// Python `pytest --collect-only` Runner & Parser + Static Python Test Parser
// ---------------------------------------------------------------------------

/// Runs `<python_bin> -m pytest --collect-only -q` with a bounded 15s timeout (NEVER via shell).
///
/// Returns a map from normalized workspace-relative file path to collected pytest nodeids.
pub fn collect_pytest_nodeids(
    workspace_root: &Path,
    python_bin: &Path,
) -> Option<HashMap<String, Vec<String>>> {
    let mut cmd = Command::new(python_bin);
    cmd.args(["-m", "pytest", "--collect-only", "-q", "--no-header"])
        .current_dir(workspace_root)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + PYTEST_COLLECT_TIMEOUT;

    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }

    let output = child.wait_with_output().ok()?;
    // pytest exit code 0 = collected tests, 5 = no tests collected.
    if !matches!(output.status.code(), Some(0 | 5)) {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed = parse_pytest_collect_output(&stdout);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

/// Parses `pytest --collect-only -q` stdout into a map of `rel_file -> Vec<nodeid>`.
pub fn parse_pytest_collect_output(stdout: &str) -> HashMap<String, Vec<String>> {
    let mut by_file: HashMap<String, Vec<String>> = HashMap::new();
    for raw_line in stdout.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('=')
            || trimmed.starts_with('-')
            || trimmed.starts_with("ERROR")
            || !trimmed.contains("::")
        {
            continue;
        }
        let Some((file_part, _)) = trimmed.split_once("::") else {
            continue;
        };
        if !file_part.ends_with(".py") {
            continue;
        }
        let norm_file = normalize_rel_path(file_part);
        let norm_nodeid = format!("{norm_file}::{}", &trimmed[file_part.len() + 2..]);
        let list = by_file.entry(norm_file).or_default();
        if !list.contains(&norm_nodeid) {
            list.push(norm_nodeid);
        }
    }
    by_file
}

fn merge_pytest_collected_nodeids(
    rel_path: &str,
    static_nodes: Vec<TestNode>,
    collected_nodeids: &[String],
) -> Vec<TestNode> {
    // Index static line numbers by `(optional_class, fn_name)`.
    let mut line_map: HashMap<(Option<String>, String), u32> = HashMap::new();
    let mut class_lines: HashMap<String, u32> = HashMap::new();
    for node in &static_nodes {
        match node.kind {
            TestNodeKind::Suite => {
                if let Some(ln) = node.line {
                    class_lines.insert(node.label.clone(), ln);
                }
                for child in &node.children {
                    if let Some(ln) = child.line {
                        line_map.insert((Some(node.label.clone()), child.label.clone()), ln);
                    }
                }
            }
            TestNodeKind::Test => {
                if let Some(ln) = node.line {
                    line_map.insert((None, node.label.clone()), ln);
                }
            }
            _ => {}
        }
    }

    let mut top_tests: Vec<TestNode> = Vec::new();
    let mut suites: BTreeMap<String, Vec<TestNode>> = BTreeMap::new();

    for nodeid in collected_nodeids {
        let parts: Vec<&str> = nodeid.split("::").collect();
        if parts.len() < 2 {
            continue;
        }
        let raw_fn = *parts.last().unwrap_or(&"");
        let base_fn = raw_fn.split('[').next().unwrap_or(raw_fn);
        let is_param = raw_fn.contains('[');
        let tags = if is_param {
            vec!["parametrize".to_string()]
        } else {
            Vec::new()
        };

        if parts.len() >= 3 {
            let cls = parts[1].to_string();
            let line = line_map
                .get(&(Some(cls.clone()), base_fn.to_string()))
                .copied();
            suites.entry(cls).or_default().push(TestNode {
                id: format!("pytest:{nodeid}"),
                label: raw_fn.to_string(),
                full_name: nodeid.clone(),
                kind: TestNodeKind::Test,
                framework: TestFramework::Pytest,
                runner_id: None,
                file_path: Some(rel_path.to_string()),
                line,
                column: Some(1),
                status: TestStatus::Pending,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            });
        } else {
            let line = line_map.get(&(None, base_fn.to_string())).copied();
            top_tests.push(TestNode {
                id: format!("pytest:{nodeid}"),
                label: raw_fn.to_string(),
                full_name: nodeid.clone(),
                kind: TestNodeKind::Test,
                framework: TestFramework::Pytest,
                runner_id: None,
                file_path: Some(rel_path.to_string()),
                line,
                column: Some(1),
                status: TestStatus::Pending,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            });
        }
    }

    let mut out = top_tests;
    for (cls, children) in suites {
        let cls_line = class_lines.get(&cls).copied();
        let full = format!("{rel_path}::{cls}");
        out.push(TestNode {
            id: format!("suite:pytest:{full}"),
            label: cls,
            full_name: full,
            kind: TestNodeKind::Suite,
            framework: TestFramework::Pytest,
            runner_id: None,
            file_path: Some(rel_path.to_string()),
            line: cls_line,
            column: Some(1),
            status: TestStatus::Pending,
            duration_ms: None,
            tags: Vec::new(),
            failure: None,
            children,
        });
    }

    if out.is_empty() { static_nodes } else { out }
}

/// Statically parses Python `pytest` and `unittest` suites/tests with exact 1-based line numbers.
pub fn parse_python_tests(source: &str, rel_path: &str, framework: TestFramework) -> Vec<TestNode> {
    let mut top_nodes: Vec<TestNode> = Vec::new();
    let mut current_class: Option<(String, usize, u32, Vec<TestNode>)> = None;
    let mut pending_decorators: Vec<String> = Vec::new();
    let mut in_triple_quote: Option<&str> = None;
    let py_mod = rel_path
        .strip_suffix(".py")
        .unwrap_or(rel_path)
        .replace('/', ".");

    let flush_class = |cls_opt: &mut Option<(String, usize, u32, Vec<TestNode>)>,
                       out: &mut Vec<TestNode>| {
        if let Some((cls_name, _indent, cls_line, methods)) = cls_opt.take()
            && !methods.is_empty()
        {
            let full_name = if framework == TestFramework::Unittest {
                format!("{py_mod}.{cls_name}")
            } else {
                format!("{rel_path}::{cls_name}")
            };
            let prefix = framework.as_str();
            out.push(TestNode {
                id: format!("suite:{prefix}:{full_name}"),
                label: cls_name,
                full_name,
                kind: TestNodeKind::Suite,
                framework,
                runner_id: None,
                file_path: Some(rel_path.to_string()),
                line: Some(cls_line),
                column: Some(1),
                status: TestStatus::Pending,
                duration_ms: None,
                tags: Vec::new(),
                failure: None,
                children: methods,
            });
        }
    };

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let trimmed = raw_line.trim();

        // Track triple-quoted docstrings so `def test_fake` inside docstrings is ignored.
        if let Some(delim) = in_triple_quote {
            if trimmed.contains(delim) {
                in_triple_quote = None;
            }
            continue;
        }
        if trimmed.starts_with("\"\"\"") || trimmed.starts_with("'''") {
            let delim = if trimmed.starts_with("\"\"\"") {
                "\"\"\""
            } else {
                "'''"
            };
            if trimmed.matches(delim).count() == 1 {
                in_triple_quote = Some(delim);
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let indent = raw_line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();

        if trimmed.starts_with('@') {
            pending_decorators.push(trimmed.to_string());
            continue;
        }

        if let Some((_, cls_indent, _, _)) = &current_class
            && indent <= *cls_indent
        {
            flush_class(&mut current_class, &mut top_nodes);
        }

        if let Some(rest) = trimmed.strip_prefix("class ") {
            flush_class(&mut current_class, &mut top_nodes);
            let cls_name = rest.split(['(', ':', ' ']).next().unwrap_or("").trim();
            let inherits_testcase =
                rest.contains("TestCase") || rest.contains("IsolatedAsyncioTestCase");
            if !cls_name.is_empty() && (cls_name.starts_with("Test") || inherits_testcase) {
                current_class = Some((cls_name.to_string(), indent, line_no, Vec::new()));
            }
            pending_decorators.clear();
            continue;
        }

        let fn_rest = trimmed
            .strip_prefix("async def ")
            .or_else(|| trimmed.strip_prefix("def "));
        if let Some(rest) = fn_rest {
            let fn_name = rest.split(['(', ' ']).next().unwrap_or("").trim();
            if fn_name.starts_with("test_") || fn_name == "test" {
                let mut tags = Vec::new();
                let mut skipped = false;
                if trimmed.starts_with("async ") {
                    tags.push("async".to_string());
                }
                for dec in &pending_decorators {
                    if dec.contains("skip") || dec.contains("xfail") {
                        skipped = true;
                        tags.push("skip".to_string());
                    }
                    if dec.contains("parametrize") {
                        tags.push("parametrize".to_string());
                    }
                }
                let status = if skipped {
                    TestStatus::Skipped
                } else {
                    TestStatus::Pending
                };

                if let Some((ref cls_name, cls_indent, _, ref mut methods)) = current_class
                    && indent > cls_indent
                {
                    let full_name = if framework == TestFramework::Unittest {
                        format!("{py_mod}.{cls_name}.{fn_name}")
                    } else {
                        format!("{rel_path}::{cls_name}::{fn_name}")
                    };
                    let id = format!("{}:{full_name}", framework.as_str());
                    methods.push(TestNode {
                        id,
                        label: fn_name.to_string(),
                        full_name,
                        kind: TestNodeKind::Test,
                        framework,
                        runner_id: None,
                        file_path: Some(rel_path.to_string()),
                        line: Some(line_no),
                        column: Some((indent + 1) as u32),
                        status,
                        duration_ms: None,
                        tags,
                        failure: None,
                        children: Vec::new(),
                    });
                } else if indent == 0 {
                    let full_name = if framework == TestFramework::Unittest {
                        format!("{py_mod}.{fn_name}")
                    } else {
                        format!("{rel_path}::{fn_name}")
                    };
                    let id = format!("{}:{full_name}", framework.as_str());
                    top_nodes.push(TestNode {
                        id,
                        label: fn_name.to_string(),
                        full_name,
                        kind: TestNodeKind::Test,
                        framework,
                        runner_id: None,
                        file_path: Some(rel_path.to_string()),
                        line: Some(line_no),
                        column: Some(1),
                        status,
                        duration_ms: None,
                        tags,
                        failure: None,
                        children: Vec::new(),
                    });
                }
            }
            pending_decorators.clear();
            continue;
        }

        pending_decorators.clear();
    }

    flush_class(&mut current_class, &mut top_nodes);
    top_nodes
}

// ---------------------------------------------------------------------------
// Path Helpers
// ---------------------------------------------------------------------------

fn record_fw(
    found: &mut BTreeMap<(String, TestFramework), DetectedFramework>,
    framework: TestFramework,
    config_path: &str,
    root_dir: &str,
) {
    found
        .entry((root_dir.to_string(), framework))
        .or_insert_with(|| DetectedFramework {
            framework,
            runner_id: None,
            config_path: config_path.to_string(),
            root_dir: root_dir.to_string(),
        });
}

fn rel_path_str(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    normalize_rel_path(&rel.to_string_lossy())
}

fn find_nearest_marker_rel(
    file_path: &Path,
    workspace_root: &Path,
    markers: &[&str],
) -> Option<String> {
    let mut cur = file_path.parent();
    while let Some(dir) = cur {
        if markers.iter().any(|m| dir.join(m).is_file()) {
            return Some(rel_path_str(workspace_root, dir));
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    None
}

pub(crate) fn is_python_test_path(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("py") {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.starts_with("test_") || name.ends_with("_test.py") || name == "tests.py"
}

pub(crate) fn is_java_test_path(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("java") {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.ends_with("Test.java")
        || name.ends_with("Tests.java")
        || name.ends_with("IT.java")
        || path
            .to_string_lossy()
            .replace('\\', "/")
            .contains("src/test/java/")
}

pub(crate) fn is_go_test_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with("_test.go"))
}

pub(crate) fn is_csharp_test_path(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("cs") {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.ends_with("Test.cs") || name.ends_with("Tests.cs")
}

pub(crate) fn is_php_test_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with("Test.php"))
}

fn infer_python_package_name(path: &Path, workspace_root: &Path, fallback: &str) -> String {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        let pyproject = dir.join("pyproject.toml");
        if pyproject.is_file()
            && let Ok(content) = fs::read_to_string(&pyproject)
            && let Some(name) = extract_toml_project_name(&content)
        {
            return name;
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    fallback.to_string()
}

fn extract_toml_project_name(content: &str) -> Option<String> {
    let mut in_project = false;
    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_project = line == "[project]" || line == "[tool.poetry]";
            continue;
        }
        if in_project
            && let Some(rest) = line.strip_prefix("name")
            && let Some(after_eq) = rest.trim_start().strip_prefix('=')
        {
            let val = after_eq.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}
