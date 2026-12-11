//! Zero-configuration DAP test launch builders for all supported runners (`020` + `025`):
//! Vitest, Jest, Playwright, Node, Cargo, Nextest, pytest (with `.venv`), unittest,
//! JUnit 5 (Maven Surefire & Gradle), Go (`go test` incl. subtests & benchmarks), .NET, PHPUnit.

use crate::models::{CargoLaunchSpec, LaunchConfiguration, LaunchRequestKind};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use serde_json::json;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Resolves and verifies that `file_path` stays confined inside `workspace_root` (rejecting
/// `..` traversal or symlinks escaping the workspace before reading any Java/Cargo files).
fn confine_test_file_path(workspace_root: &Path, file_path: &Path) -> DcResult<PathBuf> {
    if file_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "test file path escapes workspace root via parent traversal",
            file_path,
        ));
    }
    let joined = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        workspace_root.join(file_path)
    };
    if workspace_root.exists() && joined.exists() {
        return resolve_confined_path(workspace_root, &joined);
    }
    // Lexical check when file/workspace is virtual (e.g. unit test paths not yet on disk).
    if file_path.is_absolute() {
        let canon_ws =
            dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        if !joined.starts_with(workspace_root) && !joined.starts_with(&canon_ws) {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "test file path is outside workspace root",
                file_path,
            ));
        }
    }
    Ok(joined)
}

/// Generates a zero-configuration [`LaunchConfiguration`] for debugging a test file or single test
/// across all languages with a registered DAP adapter in `dc-debug`.
pub fn build_zero_config_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    runner_hint: Option<&str>,
) -> DcResult<LaunchConfiguration> {
    let confined_file = confine_test_file_path(workspace_root, file_path)?;
    let ext = confined_file
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let runner = runner_hint.unwrap_or_default().to_ascii_lowercase();
    let trimmed_test = test_name.map(str::trim).filter(|s| !s.is_empty());
    let label = trimmed_test.unwrap_or_else(|| {
        confined_file
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("test")
    });

    if matches!(runner.as_str(), "cargo" | "nextest") || ext == "rs" {
        return Ok(build_cargo_test_launch(
            workspace_root,
            &confined_file,
            trimmed_test,
            label,
        ));
    }

    if matches!(runner.as_str(), "unittest" | "pytest") || ext == "py" {
        let is_unittest =
            runner == "unittest" || (runner.is_empty() && !has_pytest_marker(workspace_root));
        return Ok(build_python_test_launch(
            workspace_root,
            &confined_file,
            trimmed_test,
            label,
            is_unittest,
        ));
    }

    if matches!(
        runner.as_str(),
        "junitmaven" | "junitgradle" | "junit" | "maven" | "gradle"
    ) || ext == "java"
    {
        return Ok(build_java_test_launch(
            workspace_root,
            &confined_file,
            trimmed_test,
            label,
            &runner,
        ));
    }

    if matches!(runner.as_str(), "go" | "gotest") || ext == "go" {
        return Ok(build_go_test_launch(
            workspace_root,
            &confined_file,
            trimmed_test,
            label,
        ));
    }

    if runner == "dotnet" || ext == "cs" || ext == "fs" {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No DAP debug adapter is registered for .NET tests (dotnet test supports Run/Coverage only).",
        ));
    }

    if runner == "phpunit" || ext == "php" {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No DAP debug adapter is registered for PHPUnit tests (PHPUnit supports Run/Coverage only).",
        ));
    }

    Ok(build_js_ts_test_launch(
        workspace_root,
        &confined_file,
        trimmed_test,
        label,
        &runner,
    ))
}

fn build_cargo_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    label: &str,
) -> LaunchConfiguration {
    let pkg = find_nearest_cargo_package(file_path, workspace_root)
        .or_else(|| read_cargo_package_name(workspace_root));
    let mut cargo_args = vec!["test".to_owned(), "--no-run".to_owned()];
    if let Some(ref p) = pkg {
        cargo_args.push("--package".to_owned());
        cargo_args.push(p.clone());
    }
    let mut test_args = Vec::new();
    if let Some(name) = test_name {
        test_args.push(name.to_owned());
        test_args.push("--exact".to_owned());
        test_args.push("--nocapture".to_owned());
    }
    LaunchConfiguration {
        name: format!("Debug Cargo Test: {label}"),
        r#type: "lldb".to_owned(),
        request: LaunchRequestKind::Launch,
        args: test_args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        cargo: Some(CargoLaunchSpec {
            args: cargo_args,
            package: pkg,
            bin: None,
            test: Some(label.to_owned()),
        }),
        ..LaunchConfiguration::default()
    }
}

fn build_python_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    label: &str,
    is_unittest: bool,
) -> LaunchConfiguration {
    let rel = normalize_rel(file_path, workspace_root);
    let venv_python = find_workspace_venv_python(workspace_root);
    let mut extra = BTreeMap::from([
        (
            "module".to_owned(),
            json!(if is_unittest { "unittest" } else { "pytest" }),
        ),
        ("justMyCode".to_owned(), json!(true)),
    ]);
    if let Some(ref py) = venv_python {
        extra.insert(
            "python".to_owned(),
            json!(py.to_string_lossy().into_owned()),
        );
    }

    let args = if is_unittest {
        let dotted_mod = rel.strip_suffix(".py").unwrap_or(&rel).replace('/', ".");
        let target = match test_name {
            Some(name) if name.contains('.') => name.to_owned(),
            Some(name) => format!("{dotted_mod}.{name}"),
            None => dotted_mod,
        };
        vec!["-v".to_owned(), target]
    } else if let Some(name) = test_name {
        if name.contains("::") {
            vec![name.to_owned(), "-s".to_owned()]
        } else {
            vec![rel, "-k".to_owned(), name.to_owned(), "-s".to_owned()]
        }
    } else {
        vec![rel, "-s".to_owned()]
    };

    LaunchConfiguration {
        name: format!(
            "Debug {}: {label}",
            if is_unittest { "Unittest" } else { "Pytest" }
        ),
        r#type: "debugpy".to_owned(),
        request: LaunchRequestKind::Launch,
        runtime_executable: venv_python.map(|p| p.to_string_lossy().into_owned()),
        args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        console: Some("integratedTerminal".to_owned()),
        extra,
        ..LaunchConfiguration::default()
    }
}

fn build_java_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    label: &str,
    runner: &str,
) -> LaunchConfiguration {
    let build_tool = if runner == "junitgradle"
        || runner == "gradle"
        || workspace_root.join("build.gradle").is_file()
        || workspace_root.join("build.gradle.kts").is_file()
    {
        "gradle"
    } else {
        "maven"
    };

    let abs_file = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        workspace_root.join(file_path)
    };
    let inferred_class = infer_java_fqcn(&abs_file);
    let (test_class, test_method) = split_java_test_selector(test_name, inferred_class.as_deref());
    let project_name = workspace_root
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("java-project")
        .to_owned();

    let mut extra = BTreeMap::from([
        ("buildTool".to_owned(), json!(build_tool)),
        ("projectName".to_owned(), json!(project_name)),
        ("testKind".to_owned(), json!("junit5")),
    ]);
    if let Some(ref cls) = test_class {
        extra.insert("mainClass".to_owned(), json!(cls));
        extra.insert("testClass".to_owned(), json!(cls));
    }
    if let Some(ref method) = test_method {
        extra.insert("testMethod".to_owned(), json!(method));
    }

    let mut args = Vec::new();
    if let Some(ref cls) = test_class {
        let selector = match test_method {
            Some(ref m) => format!("{cls}#{m}"),
            None => cls.clone(),
        };
        args.push(selector);
    }

    LaunchConfiguration {
        name: format!("Debug JUnit Test: {label}"),
        r#type: "java".to_owned(),
        request: LaunchRequestKind::Launch,
        args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        console: Some("integratedTerminal".to_owned()),
        extra,
        ..LaunchConfiguration::default()
    }
}

fn build_go_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    label: &str,
) -> LaunchConfiguration {
    let abs_file = if file_path.is_absolute() {
        file_path.to_path_buf()
    } else {
        workspace_root.join(file_path)
    };
    let pkg_dir = abs_file.parent().unwrap_or(workspace_root);
    let mut args = Vec::new();
    if let Some(name) = test_name {
        let anchored = build_go_test_anchored_regex(name);
        if name.starts_with("Benchmark") {
            args.push("-test.run".to_owned());
            args.push("^$".to_owned());
            args.push("-test.bench".to_owned());
            args.push(anchored);
        } else {
            args.push("-test.run".to_owned());
            args.push(anchored);
        }
    }
    LaunchConfiguration {
        name: format!("Debug Go Test: {label}"),
        r#type: "go".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(pkg_dir.to_string_lossy().into_owned()),
        args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        extra: BTreeMap::from([("mode".to_owned(), json!("test"))]),
        ..LaunchConfiguration::default()
    }
}

fn build_js_ts_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    label: &str,
    runner: &str,
) -> LaunchConfiguration {
    let relative = normalize_rel(file_path, workspace_root);
    if runner == "node" {
        let mut runtime_args = vec!["--test".to_owned()];
        if let Some(name) = test_name {
            runtime_args.push("--test-name-pattern".to_owned());
            runtime_args.push(name.to_owned());
        }
        runtime_args.push(relative);
        return LaunchConfiguration {
            name: format!("Debug Node Test: {label}"),
            r#type: "pwa-node".to_owned(),
            request: LaunchRequestKind::Launch,
            runtime_executable: Some("node".to_owned()),
            runtime_args,
            cwd: Some(workspace_root.to_string_lossy().into_owned()),
            source_maps: Some(true),
            console: Some("integratedTerminal".to_owned()),
            ..LaunchConfiguration::default()
        };
    }

    let pm = if workspace_root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else {
        "npx"
    };
    let mut runtime_args = if pm == "pnpm" {
        vec!["exec".to_owned()]
    } else {
        Vec::new()
    };
    match runner {
        "jest" => {
            runtime_args.extend(["jest".to_owned(), "--runInBand".to_owned(), relative]);
            if let Some(name) = test_name {
                runtime_args.extend(["-t".to_owned(), name.to_owned()]);
            }
        }
        "playwright" => {
            runtime_args.extend(["playwright".to_owned(), "test".to_owned(), relative]);
            if let Some(name) = test_name {
                runtime_args.extend(["-g".to_owned(), name.to_owned()]);
            }
        }
        _ => {
            runtime_args.extend(["vitest".to_owned(), "run".to_owned(), relative]);
            if let Some(name) = test_name {
                runtime_args.extend(["-t".to_owned(), name.to_owned()]);
            }
        }
    }

    LaunchConfiguration {
        name: format!("Debug Test: {label}"),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        runtime_executable: Some(pm.to_owned()),
        runtime_args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        source_maps: Some(true),
        console: Some("integratedTerminal".to_owned()),
        extra: BTreeMap::from([
            ("autoAttachChildProcesses".to_owned(), json!(true)),
            (
                "skipFiles".to_owned(),
                json!(["<node_internals>/**", "**/node_modules/**"]),
            ),
        ]),
        ..LaunchConfiguration::default()
    }
}

fn normalize_rel(file_path: &Path, workspace_root: &Path) -> String {
    file_path
        .strip_prefix(workspace_root)
        .unwrap_or(file_path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn has_pytest_marker(workspace_root: &Path) -> bool {
    workspace_root.join("pytest.ini").is_file()
        || workspace_root.join("conftest.py").is_file()
        || workspace_root.join("pyproject.toml").is_file()
}

fn find_workspace_venv_python(workspace_root: &Path) -> Option<PathBuf> {
    for dir_name in [".venv", "venv", ".env"] {
        let root = workspace_root.join(dir_name);
        #[cfg(windows)]
        let candidates = [root.join("Scripts").join("python.exe")];
        #[cfg(not(windows))]
        let candidates = [
            root.join("bin").join("python3"),
            root.join("bin").join("python"),
        ];
        for cand in candidates {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn infer_java_fqcn(file_path: &Path) -> Option<String> {
    let stem = file_path.file_stem().and_then(OsStr::to_str)?;
    if let Ok(content) = fs::read_to_string(file_path) {
        for line in content.lines().take(40) {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("package ") {
                let pkg = rest.trim_end_matches(';').trim();
                if !pkg.is_empty() {
                    return Some(format!("{pkg}.{stem}"));
                }
            }
        }
    }
    Some(stem.to_owned())
}

fn split_java_test_selector(
    test_name: Option<&str>,
    fallback_class: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(raw) = test_name else {
        return (fallback_class.map(str::to_owned), None);
    };
    let clean = raw.trim_end_matches("()");
    if let Some((cls, method)) = clean.split_once('#') {
        return (Some(cls.trim().to_owned()), Some(method.trim().to_owned()));
    }
    if let Some(cls) = fallback_class {
        if clean == cls || cls.ends_with(&format!(".{clean}")) {
            return (Some(cls.to_owned()), None);
        }
        return (Some(cls.to_owned()), Some(clean.to_owned()));
    }
    (None, Some(clean.to_owned()))
}

fn build_go_test_anchored_regex(name: &str) -> String {
    name.split('/')
        .map(|seg| format!("^{}$", escape_go_regex_segment(seg)))
        .collect::<Vec<_>>()
        .join("/")
}

fn escape_go_regex_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for ch in seg.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn find_nearest_cargo_package(file_path: &Path, workspace_root: &Path) -> Option<String> {
    let canon_ws =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let canon_file = dc_core::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if !canon_file.starts_with(&canon_ws) && !file_path.starts_with(workspace_root) {
        return None;
    }
    let mut cursor = canon_file.parent()?;
    while cursor.starts_with(&canon_ws) {
        if let Some(name) = read_cargo_package_name(cursor) {
            return Some(name);
        }
        if cursor == canon_ws {
            break;
        }
        cursor = cursor.parent()?;
    }
    None
}

fn read_cargo_package_name(dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let mut in_package = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if in_package && let Some(rest) = trimmed.strip_prefix("name") {
            let value = rest.trim().strip_prefix('=')?.trim();
            let unquoted = value.trim_matches('"').trim_matches('\'');
            if !unquoted.is_empty() {
                return Some(unquoted.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn builds_pytest_launch_with_workspace_venv() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("pytest.ini"), "[pytest]\n").expect("write pytest.ini");
        // Joined per component: a single "a/b" literal keeps the forward slashes on Windows, and
        // the launch config reports the interpreter with native separators.
        #[cfg(windows)]
        let py = dir.path().join(".venv").join("Scripts").join("python.exe");
        #[cfg(not(windows))]
        let py = dir.path().join(".venv").join("bin").join("python3");
        fs::create_dir_all(py.parent().expect("parent")).expect("mkdir");
        fs::write(&py, "").expect("write py");

        let cfg = build_zero_config_test_launch(
            dir.path(),
            &dir.path().join("tests/test_calc.py"),
            Some("tests/test_calc.py::test_add"),
            Some("pytest"),
        )
        .expect("pytest launch");
        assert_eq!(cfg.r#type, "debugpy");
        assert_eq!(cfg.extra.get("module"), Some(&json!("pytest")));
        assert_eq!(
            cfg.extra.get("python"),
            Some(&json!(py.to_string_lossy().into_owned()))
        );
        assert!(
            cfg.args
                .contains(&"tests/test_calc.py::test_add".to_owned())
        );
    }

    #[test]
    fn builds_junit_maven_and_gradle_test_launches() {
        let dir = TempDir::new().expect("tempdir");
        let java_file = dir.path().join("src/test/java/com/acme/CalcTest.java");
        fs::create_dir_all(java_file.parent().expect("parent")).expect("mkdir");
        fs::write(&java_file, "package com.acme;\nclass CalcTest {}\n").expect("write java");

        let cfg = build_zero_config_test_launch(
            dir.path(),
            &java_file,
            Some("com.acme.CalcTest#testAdd"),
            Some("junitMaven"),
        )
        .expect("java launch");
        assert_eq!(cfg.r#type, "java");
        assert_eq!(
            cfg.extra.get("mainClass"),
            Some(&json!("com.acme.CalcTest"))
        );
        assert_eq!(cfg.extra.get("testMethod"), Some(&json!("testAdd")));
        assert_eq!(cfg.extra.get("buildTool"), Some(&json!("maven")));
    }

    #[test]
    fn builds_go_subtest_and_benchmark_launches() {
        let dir = TempDir::new().expect("tempdir");
        let go_file = dir.path().join("calc/calc_test.go");

        let sub = build_zero_config_test_launch(
            dir.path(),
            &go_file,
            Some("TestMath/add_case"),
            Some("goTest"),
        )
        .expect("go subtest launch");
        assert_eq!(sub.r#type, "go");
        assert_eq!(sub.extra.get("mode"), Some(&json!("test")));
        assert_eq!(sub.args, vec!["-test.run", "^TestMath$/^add_case$"]);

        let bench = build_zero_config_test_launch(
            dir.path(),
            &go_file,
            Some("BenchmarkAdd"),
            Some("goTest"),
        )
        .expect("go bench launch");
        assert_eq!(
            bench.args,
            vec!["-test.run", "^$", "-test.bench", "^BenchmarkAdd$"]
        );
    }

    #[test]
    fn rejects_unregistered_dotnet_phpunit_and_enforces_workspace_confinement() {
        let dir = TempDir::new().expect("tempdir");

        // Mittel-5: dotnet and phpunit have no registered DAP adapter in dc-debug.
        let dotnet_err = build_zero_config_test_launch(
            dir.path(),
            &dir.path().join("Tests/CalcTests.cs"),
            Some("CalcTests.TestAdd"),
            Some("dotnet"),
        )
        .expect_err("dotnet debug launch must return honest unsupported error");
        assert_eq!(dotnet_err.code, DcErrorCode::InvalidInput);

        let php_err = build_zero_config_test_launch(
            dir.path(),
            &dir.path().join("tests/CalcTest.php"),
            Some("testAdd"),
            Some("phpunit"),
        )
        .expect_err("phpunit debug launch must return honest unsupported error");
        assert_eq!(php_err.code, DcErrorCode::InvalidInput);

        // Niedrig-4: path traversal and outside-workspace absolute paths are rejected.
        let trav_err = build_zero_config_test_launch(
            dir.path(),
            Path::new("../escape/EvilTest.java"),
            Some("testEvil"),
            Some("junitMaven"),
        )
        .expect_err("parent traversal must be rejected");
        assert_eq!(trav_err.code, DcErrorCode::InvalidPath);

        let outside = TempDir::new().expect("outside tempdir");
        let outside_file = outside.path().join("OutsideTest.java");
        fs::write(&outside_file, "package evil;\nclass OutsideTest {}\n").expect("write outside");
        let abs_err = build_zero_config_test_launch(
            dir.path(),
            &outside_file,
            Some("testOutside"),
            Some("junitMaven"),
        )
        .expect_err("outside absolute path must be rejected");
        assert_eq!(abs_err.code, DcErrorCode::PermissionDenied);

        // Every supported language produces a launch type recognized by dc-debug's adapter registry.
        for (rel, hint) in [
            ("src/math.spec.ts", "vitest"),
            ("src/math.test.mjs", "node"),
            ("crates/demo/src/lib.rs", "cargo"),
            ("tests/test_calc.py", "pytest"),
            ("tests/test_calc.py", "unittest"),
            ("src/test/java/CalcTest.java", "junitMaven"),
            ("src/test/java/CalcTest.java", "junitGradle"),
            ("calc/calc_test.go", "goTest"),
        ] {
            let cfg = build_zero_config_test_launch(
                dir.path(),
                &dir.path().join(rel),
                Some("test_case"),
                Some(hint),
            )
            .unwrap_or_else(|e| panic!("expected supported launch for {hint}: {e}"));
            let adapter = crate::models::DebugAdapterKind::from_launch_type(&cfg.r#type);
            assert!(
                adapter.is_some(),
                "launch type '{}' for runner '{hint}' must be registered in DebugAdapterKind",
                cfg.r#type
            );
        }
    }
}
