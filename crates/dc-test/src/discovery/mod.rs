mod js_parser;
mod rust_parser;

pub use js_parser::parse_ts_js_tests;
pub use rust_parser::parse_rust_tests;

use crate::discovery_ext::validate_workspace_root;
use crate::models::{
    DetectedFramework, TestDiscoveryResult, TestFramework, TestNode, TestNodeKind, TestStatus,
    normalize_rel_path,
};
use dc_core::DcResult;
use ignore::WalkBuilder;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    ".angular",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".gradle",
    "vendor",
    "obj",
];

const VITEST_CONFIGS: &[&str] = &[
    "vitest.config.ts",
    "vitest.config.mts",
    "vitest.config.cts",
    "vitest.config.js",
    "vitest.config.mjs",
    "vitest.config.cjs",
];

const VITE_CONFIGS: &[&str] = &[
    "vite.config.ts",
    "vite.config.mts",
    "vite.config.cts",
    "vite.config.js",
    "vite.config.mjs",
    "vite.config.cjs",
];

const JEST_CONFIGS: &[&str] = &[
    "jest.config.ts",
    "jest.config.mts",
    "jest.config.cts",
    "jest.config.js",
    "jest.config.mjs",
    "jest.config.cjs",
    "jest.config.json",
];

const PLAYWRIGHT_CONFIGS: &[&str] = &[
    "playwright.config.ts",
    "playwright.config.mts",
    "playwright.config.cts",
    "playwright.config.js",
    "playwright.config.mjs",
    "playwright.config.cjs",
];

/// Returns true if a directory name should always be skipped during workspace scanning.
pub(crate) fn is_ignored_dir_name(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

/// Builds a configured `ignore::WalkBuilder` skipping build/dependency directories.
pub(crate) fn workspace_walker(workspace_root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(workspace_root);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .parents(false)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir())
                && let Some(name) = entry.file_name().to_str()
            {
                return !is_ignored_dir_name(name);
            }
            true
        });
    builder
}

/// Detects all configured test frameworks (`vitest`, `jest`, `playwright`, `node`, `cargo`, `nextest`)
/// within `workspace_root`.
pub fn detect_frameworks(workspace_root: &Path) -> DcResult<Vec<DetectedFramework>> {
    validate_workspace_root(workspace_root)?;

    let mut found: BTreeMap<(String, TestFramework), DetectedFramework> = BTreeMap::new();

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let rel_config = rel_path_string(workspace_root, path);
        let parent_rel = path
            .parent()
            .map(|p| rel_path_string(workspace_root, p))
            .unwrap_or_default();

        if VITEST_CONFIGS.contains(&file_name) {
            record_framework(&mut found, TestFramework::Vitest, &rel_config, &parent_rel);
        } else if VITE_CONFIGS.contains(&file_name) {
            if let Ok(content) = fs::read_to_string(path)
                && (content.contains("vitest") || content.contains("test:"))
            {
                record_framework(&mut found, TestFramework::Vitest, &rel_config, &parent_rel);
            }
        } else if JEST_CONFIGS.contains(&file_name) {
            record_framework(&mut found, TestFramework::Jest, &rel_config, &parent_rel);
        } else if PLAYWRIGHT_CONFIGS.contains(&file_name) {
            record_framework(
                &mut found,
                TestFramework::Playwright,
                &rel_config,
                &parent_rel,
            );
        } else if file_name == "Cargo.toml" {
            record_framework(&mut found, TestFramework::Cargo, &rel_config, &parent_rel);
        } else if file_name == "nextest.toml" {
            let root = if path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some(".config")
            {
                path.parent()
                    .and_then(Path::parent)
                    .map(|p| rel_path_string(workspace_root, p))
                    .unwrap_or_default()
            } else {
                parent_rel.clone()
            };
            record_framework(&mut found, TestFramework::Nextest, &rel_config, &root);
        } else if file_name == "package.json" {
            if let Ok(content) = fs::read_to_string(path) {
                detect_frameworks_in_package_json(&content, &rel_config, &parent_rel, &mut found);
            }
        } else if is_js_ts_test_path(path)
            && let Ok(content) = fs::read_to_string(path)
        {
            if content.contains("node:test") {
                record_framework(&mut found, TestFramework::Node, &rel_config, &parent_rel);
            }
            if content.contains("@playwright/test") {
                record_framework(
                    &mut found,
                    TestFramework::Playwright,
                    &rel_config,
                    &parent_rel,
                );
            }
        }
    }

    crate::discovery_ext::detect_extended_frameworks(workspace_root, &mut found);
    Ok(found.into_values().collect())
}

fn detect_frameworks_in_package_json(
    content: &str,
    rel_config: &str,
    parent_rel: &str,
    found: &mut BTreeMap<(String, TestFramework), DetectedFramework>,
) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(content) else {
        return;
    };

    let has_dep = |name: &str| -> bool {
        ["dependencies", "devDependencies", "peerDependencies"]
            .iter()
            .any(|section| {
                val.get(*section)
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(|map| map.contains_key(name))
            })
    };

    let scripts_contain = |needle: &str| -> bool {
        val.get("scripts")
            .and_then(serde_json::Value::as_object)
            .is_some_and(|scripts| {
                scripts
                    .values()
                    .any(|v| v.as_str().is_some_and(|script| script.contains(needle)))
            })
    };

    if has_dep("vitest") || scripts_contain("vitest") {
        record_framework(found, TestFramework::Vitest, rel_config, parent_rel);
    }
    if has_dep("jest") || val.get("jest").is_some() || scripts_contain("jest") {
        record_framework(found, TestFramework::Jest, rel_config, parent_rel);
    }
    if has_dep("@playwright/test") || scripts_contain("playwright") {
        record_framework(found, TestFramework::Playwright, rel_config, parent_rel);
    }
    if scripts_contain("node --test") {
        record_framework(found, TestFramework::Node, rel_config, parent_rel);
    }
}

fn record_framework(
    found: &mut BTreeMap<(String, TestFramework), DetectedFramework>,
    framework: TestFramework,
    config_path: &str,
    root_dir: &str,
) {
    let key = (root_dir.to_string(), framework);
    found.entry(key).or_insert_with(|| DetectedFramework {
        framework,
        runner_id: None,
        config_path: config_path.to_string(),
        root_dir: root_dir.to_string(),
    });
}

/// Scans `workspace_root`, detects frameworks, and parses TS/JS and Rust tests into a
/// deterministic `Package > File > Suite > Test` tree with exact 1-based line numbers.
pub fn discover_workspace_tests(workspace_root: &Path) -> DcResult<TestDiscoveryResult> {
    validate_workspace_root(workspace_root)?;

    let frameworks = detect_frameworks(workspace_root)?;
    let has_nextest = frameworks
        .iter()
        .any(|f| f.framework == TestFramework::Nextest);
    let default_js_framework = preferred_js_framework(&frameworks, "");

    let mut package_files: BTreeMap<(String, TestFramework), Vec<TestNode>> = BTreeMap::new();
    let mut candidate_paths: Vec<PathBuf> = Vec::new();

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if is_rust_source_file(path) || is_js_ts_test_path(path) {
            candidate_paths.push(path.to_path_buf());
        }
    }
    candidate_paths.sort();

    for path in candidate_paths {
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        let rel_path = rel_path_string(workspace_root, &path);

        let (framework, children, pkg_name) = if is_rust_source_file(&path) {
            let fw = if has_nextest {
                TestFramework::Nextest
            } else {
                TestFramework::Cargo
            };
            let (crate_name, crate_root) = find_enclosing_cargo_package(&path, workspace_root);
            let mod_prefix = derive_rust_module_prefix(&path, &crate_root);
            let nodes = parse_rust_tests(&source, &rel_path, fw, mod_prefix.as_deref());
            (fw, nodes, crate_name)
        } else {
            let (pkg_name, pkg_root_rel) = find_enclosing_js_package(&path, workspace_root);
            let fw = resolve_js_file_framework(
                &path,
                &source,
                &frameworks,
                &pkg_root_rel,
                default_js_framework,
            );
            let nodes = parse_ts_js_tests(&source, &rel_path, fw);
            (fw, nodes, pkg_name)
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
            framework,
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
            .entry((pkg_name, framework))
            .or_default()
            .push(file_node);
    }

    let mut roots = Vec::with_capacity(package_files.len());
    let mut total_files = 0usize;
    let mut total_suites = 0usize;
    let mut total_tests = 0usize;

    for ((pkg_name, framework), mut files) in package_files {
        files.sort_by(|a, b| a.full_name.cmp(&b.full_name));
        total_files += files.len();
        for f in &files {
            total_suites += f.count_suites();
            total_tests += f.count_tests();
        }
        roots.push(TestNode {
            id: format!("pkg:{pkg_name}:{}", framework.as_str()),
            label: pkg_name.clone(),
            full_name: pkg_name,
            kind: TestNodeKind::Package,
            framework,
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

    Ok(TestDiscoveryResult {
        workspace_root: normalize_rel_path(&workspace_root.to_string_lossy()),
        frameworks,
        roots,
        total_files,
        total_suites,
        total_tests,
    })
}

fn rel_path_string(workspace_root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(workspace_root).unwrap_or(path);
    normalize_rel_path(&rel.to_string_lossy())
}

fn preferred_js_framework(frameworks: &[DetectedFramework], dir_rel: &str) -> TestFramework {
    let candidates: Vec<TestFramework> = frameworks
        .iter()
        .filter(|f| {
            f.framework.is_js_ts()
                && (f.root_dir.is_empty()
                    || dir_rel == f.root_dir
                    || dir_rel.starts_with(&format!("{}/", f.root_dir)))
        })
        .map(|f| f.framework)
        .collect();

    for preferred in [
        TestFramework::Vitest,
        TestFramework::Jest,
        TestFramework::Playwright,
        TestFramework::Node,
    ] {
        if candidates.contains(&preferred) {
            return preferred;
        }
    }
    TestFramework::Vitest
}

fn resolve_js_file_framework(
    path: &Path,
    source: &str,
    frameworks: &[DetectedFramework],
    pkg_root_rel: &str,
    default_fw: TestFramework,
) -> TestFramework {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if source.contains("@playwright/test")
        || file_name.contains(".e2e.")
        || path
            .components()
            .any(|c| c.as_os_str().to_str() == Some("e2e"))
    {
        return TestFramework::Playwright;
    }
    if source.contains("node:test") {
        return TestFramework::Node;
    }
    if source.contains("from 'vitest'") || source.contains("from \"vitest\"") {
        return TestFramework::Vitest;
    }
    if source.contains("@jest/globals") {
        return TestFramework::Jest;
    }
    let local = preferred_js_framework(frameworks, pkg_root_rel);
    if frameworks.iter().any(|f| f.framework == local) {
        local
    } else {
        default_fw
    }
}

pub(crate) fn is_rust_source_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("rs")
}

pub(crate) fn is_js_ts_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs")
    )
}

pub(crate) fn is_js_ts_test_path(path: &Path) -> bool {
    if !is_js_ts_file(path) {
        return false;
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if file_name.ends_with(".d.ts") {
        return false;
    }
    if file_name.contains(".spec.") || file_name.contains(".test.") || file_name.contains(".e2e.") {
        return true;
    }
    path.components()
        .any(|c| matches!(c.as_os_str().to_str(), Some("__tests__" | "e2e" | "tests")))
}

fn find_enclosing_js_package(file_path: &Path, workspace_root: &Path) -> (String, String) {
    let mut cur = file_path.parent();
    while let Some(dir) = cur {
        let pkg_json = dir.join("package.json");
        if pkg_json.is_file()
            && let Ok(content) = fs::read_to_string(&pkg_json)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content)
            && let Some(name) = val.get("name").and_then(serde_json::Value::as_str)
            && !name.trim().is_empty()
        {
            return (name.to_string(), rel_path_string(workspace_root, dir));
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    let fallback = workspace_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace")
        .to_string();
    (fallback, String::new())
}

fn find_enclosing_cargo_package(file_path: &Path, workspace_root: &Path) -> (String, PathBuf) {
    let mut cur = file_path.parent();
    while let Some(dir) = cur {
        let cargo_toml = dir.join("Cargo.toml");
        if cargo_toml.is_file()
            && let Ok(content) = fs::read_to_string(&cargo_toml)
            && let Some(name) = extract_cargo_package_name(&content)
        {
            return (name, dir.to_path_buf());
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    let fallback = workspace_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace")
        .to_string();
    (fallback, workspace_root.to_path_buf())
}

pub(crate) fn extract_cargo_package_name(cargo_toml: &str) -> Option<String> {
    let mut in_package = false;
    for raw_line in cargo_toml.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package && let Some(rest) = line.strip_prefix("name") {
            let rest = rest.trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                let value = after_eq.trim().trim_matches('"').trim_matches('\'');
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn derive_rust_module_prefix(file_path: &Path, crate_root: &Path) -> Option<String> {
    let src_dir = crate_root.join("src");
    let rel = file_path.strip_prefix(&src_dir).ok()?;
    let mut parts: Vec<String> = Vec::new();

    for component in rel.components() {
        let seg = component.as_os_str().to_str()?;
        parts.push(seg.to_string());
    }
    let last = parts.pop()?;
    let stem = last.strip_suffix(".rs").unwrap_or(&last);
    if stem != "lib" && stem != "main" && stem != "mod" {
        parts.push(stem.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("::"))
    }
}
