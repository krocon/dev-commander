use crate::discovery_ext::validate_workspace_root;
use crate::models::{
    DetectedFramework, TestDiscoveryResult, TestFramework, TestNode, TestNodeKind, TestStatus,
    normalize_rel_path,
};
use dc_core::DcResult;
use ignore::WalkBuilder;
use std::collections::{BTreeMap, BTreeSet};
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

// ---------------------------------------------------------------------------
// TS / JS Lexical Test Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsTokenKind {
    Ident(String),
    StringLit(String),
    TemplateLit(String),
    Dot,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Other(char),
}

#[derive(Debug, Clone)]
struct JsToken {
    kind: JsTokenKind,
    line: u32,
    column: u32,
}

fn tokenize_js(source: &str) -> Vec<JsToken> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut tokens: Vec<JsToken> = Vec::new();

    while i < len {
        let b = bytes[i];

        // Whitespace
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if b == b'\r' {
            i += 1;
            if i < len && bytes[i] == b'\n' {
                i += 1;
            }
            line += 1;
            col = 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            col += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            col += 2;
            while i < len {
                if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    i += 2;
                    col += 2;
                    break;
                }
                if bytes[i] == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Regex literal /pattern/flags when `/` cannot be division
        if b == b'/' && can_start_js_regex(tokens.last()) {
            let start_line = line;
            let start_col = col;
            let mut j = i + 1;
            let mut in_class = false;
            let mut closed = false;
            while j < len && bytes[j] != b'\n' && bytes[j] != b'\r' {
                let c = bytes[j];
                if c == b'\\' && j + 1 < len {
                    j += 2;
                    continue;
                }
                if c == b'[' {
                    in_class = true;
                } else if c == b']' {
                    in_class = false;
                } else if c == b'/' && !in_class {
                    j += 1;
                    while j < len && bytes[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                col += (j - i) as u32;
                i = j;
                tokens.push(JsToken {
                    kind: JsTokenKind::Other('/'),
                    line: start_line,
                    column: start_col,
                });
                continue;
            }
        }

        // Single or double quoted string
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut value = String::new();
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => value.push('\n'),
                        b'r' => value.push('\r'),
                        b't' => value.push('\t'),
                        b'\\' => value.push('\\'),
                        b'\'' => value.push('\''),
                        b'"' => value.push('"'),
                        _ => {
                            if let Some(ch) = source[i + 1..].chars().next() {
                                value.push(ch);
                                let step = ch.len_utf8();
                                i += 1 + step;
                                col += 2;
                                continue;
                            }
                        }
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == quote {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                    break;
                }
                if let Some(ch) = source[i..].chars().next() {
                    value.push(ch);
                    i += ch.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            tokens.push(JsToken {
                kind: JsTokenKind::StringLit(value),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Template literal `...`
        if b == b'`' {
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut value = String::new();
            let mut expr_depth = 0u32;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let next = bytes[i + 1];
                    value.push(next as char);
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    expr_depth += 1;
                    value.push_str("${");
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == b'}' && expr_depth > 0 {
                    expr_depth -= 1;
                    value.push('}');
                    i += 1;
                    col += 1;
                    continue;
                }
                if c == b'`' && expr_depth == 0 {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    value.push('\n');
                    i += 1;
                    line += 1;
                    col = 1;
                    continue;
                }
                if let Some(ch) = source[i..].chars().next() {
                    value.push(ch);
                    i += ch.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            tokens.push(JsToken {
                kind: JsTokenKind::TemplateLit(value),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Identifier
        if is_js_ident_start(b) {
            let start_line = line;
            let start_col = col;
            let start = i;
            i += 1;
            col += 1;
            while i < len && is_js_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(JsToken {
                kind: JsTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Punctuation and other characters
        let start_line = line;
        let start_col = col;
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        let kind = match ch {
            '.' => JsTokenKind::Dot,
            '(' => JsTokenKind::LParen,
            ')' => JsTokenKind::RParen,
            '{' => JsTokenKind::LBrace,
            '}' => JsTokenKind::RBrace,
            '[' => JsTokenKind::LBracket,
            ']' => JsTokenKind::RBracket,
            ',' => JsTokenKind::Comma,
            other => JsTokenKind::Other(other),
        };
        tokens.push(JsToken {
            kind,
            line: start_line,
            column: start_col,
        });
        i += ch.len_utf8();
        col += 1;
    }

    tokens
}

fn is_js_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_js_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn can_start_js_regex(prev: Option<&JsToken>) -> bool {
    match prev.map(|t| &t.kind) {
        None => true,
        Some(
            JsTokenKind::LParen | JsTokenKind::LBrace | JsTokenKind::LBracket | JsTokenKind::Comma,
        ) => true,
        Some(JsTokenKind::Other(c)) => matches!(
            c,
            '=' | ':' | ';' | '!' | '?' | '&' | '|' | '+' | '-' | '*' | '%' | '^' | '~' | '<' | '>'
        ),
        Some(JsTokenKind::Ident(word)) => matches!(
            word.as_str(),
            "return" | "throw" | "case" | "in" | "of" | "typeof" | "void" | "delete" | "await"
        ),
        _ => false,
    }
}

struct ActiveSuite {
    node: TestNode,
    end_token_idx: usize,
}

/// Statically parses a TypeScript or JavaScript test file into a hierarchical `TestNode` tree.
///
/// Recognizes `describe`, `it`, `test`, `test.describe` (Playwright), `suite`, `context`,
/// `fdescribe`/`xdescribe`/`fit`/`xit`, `.only`, `.skip`, `.todo`, `.concurrent`, `.sequential`,
/// `.fails`, `.fixme`, `.each(...)`, `` .each`...` ``, and `.for(...)` with exact 1-based lines.
pub fn parse_ts_js_tests(source: &str, file_path: &str, framework: TestFramework) -> Vec<TestNode> {
    let normalized_file = normalize_rel_path(file_path);
    let tokens = tokenize_js(source);
    let mut roots: Vec<TestNode> = Vec::new();
    let mut suite_stack: Vec<ActiveSuite> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        flush_closed_suites(&mut suite_stack, &mut roots, i);

        let JsTokenKind::Ident(ref root_name) = tokens[i].kind else {
            i += 1;
            continue;
        };

        let Some(base_is_suite) = classify_js_root(root_name) else {
            i += 1;
            continue;
        };

        // Ignore property access (`regex.test(...)`) or declarations (`function test(...)`).
        if i > 0 {
            match &tokens[i - 1].kind {
                JsTokenKind::Dot => {
                    i += 1;
                    continue;
                }
                JsTokenKind::Ident(prev)
                    if matches!(
                        prev.as_str(),
                        "function"
                            | "const"
                            | "let"
                            | "var"
                            | "class"
                            | "async"
                            | "import"
                            | "export"
                    ) =>
                {
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }

        let start_line = tokens[i].line;
        let start_col = tokens[i].column;
        let mut is_suite = base_is_suite;
        let mut tags: Vec<String> = Vec::new();
        let mut is_skipped = false;

        match root_name.as_str() {
            "fdescribe" | "fit" => tags.push("only".to_string()),
            "xdescribe" | "xit" => {
                tags.push("skip".to_string());
                is_skipped = true;
            }
            _ => {}
        }

        // Parse modifier chain: `.describe`, `.only`, `.skip`, `.todo`, `.each`, `.for`, ...
        let mut j = i + 1;
        let mut valid_chain = true;
        let mut saw_each = false;

        while j + 1 < tokens.len() && tokens[j].kind == JsTokenKind::Dot {
            let JsTokenKind::Ident(ref modifier) = tokens[j + 1].kind else {
                valid_chain = false;
                break;
            };
            match modifier.as_str() {
                "describe" if root_name == "test" => {
                    is_suite = true;
                }
                "only" => push_unique_tag(&mut tags, "only"),
                "skip" | "fixme" => {
                    push_unique_tag(&mut tags, modifier);
                    is_skipped = true;
                }
                "todo" => {
                    push_unique_tag(&mut tags, "todo");
                    is_skipped = true;
                }
                "concurrent" | "sequential" | "parallel" | "serial" | "fails" | "slow" => {
                    push_unique_tag(&mut tags, modifier);
                }
                "each" | "for" => {
                    push_unique_tag(&mut tags, "each");
                    saw_each = true;
                    j += 2;
                    break;
                }
                _ => {
                    valid_chain = false;
                    break;
                }
            }
            j += 2;
        }

        if !valid_chain {
            i += 1;
            continue;
        }

        // Consume `.each(...)` or `.each` template literal table before the actual test call `(...)`.
        if saw_each {
            if j < tokens.len() && tokens[j].kind == JsTokenKind::LParen {
                let Some(close_table) = find_matching_paren(&tokens, j) else {
                    i += 1;
                    continue;
                };
                j = close_table + 1;
            } else if j < tokens.len() && matches!(tokens[j].kind, JsTokenKind::TemplateLit(_)) {
                j += 1;
            } else {
                i += 1;
                continue;
            }
        }

        // Must be followed by `(` and a string/template literal title as the first argument.
        if j >= tokens.len() || tokens[j].kind != JsTokenKind::LParen {
            i += 1;
            continue;
        }
        let call_lparen = j;
        let Some(call_rparen) = find_matching_paren(&tokens, call_lparen) else {
            i += 1;
            continue;
        };

        let title = match tokens.get(call_lparen + 1).map(|t| &t.kind) {
            Some(JsTokenKind::StringLit(s)) | Some(JsTokenKind::TemplateLit(s)) => s.clone(),
            _ => {
                i += 1;
                continue;
            }
        };

        let full_name = build_js_full_name(&suite_stack, &title);
        let status = if is_skipped {
            TestStatus::Skipped
        } else {
            TestStatus::Pending
        };

        if is_suite {
            let node = TestNode {
                id: format!("suite:{normalized_file}:{full_name}"),
                label: title,
                full_name,
                kind: TestNodeKind::Suite,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(start_line),
                column: Some(start_col),
                status,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            };
            suite_stack.push(ActiveSuite {
                node,
                end_token_idx: call_rparen,
            });
            // Continue scanning inside the suite callback body right after the title argument.
            i = call_lparen + 2;
        } else {
            let node = TestNode {
                id: format!("test:{normalized_file}:{full_name}"),
                label: title,
                full_name,
                kind: TestNodeKind::Test,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(start_line),
                column: Some(start_col),
                status,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            };
            if let Some(parent) = suite_stack.last_mut() {
                parent.node.children.push(node);
            } else {
                roots.push(node);
            }
            // Jump past the leaf test call so helpers/strings inside the test body are skipped.
            i = call_rparen + 1;
        }
    }

    flush_closed_suites(&mut suite_stack, &mut roots, usize::MAX);
    roots
}

fn classify_js_root(name: &str) -> Option<bool> {
    match name {
        "describe" | "fdescribe" | "xdescribe" | "suite" | "context" => Some(true),
        "it" | "fit" | "xit" | "test" => Some(false),
        _ => None,
    }
}

fn push_unique_tag(tags: &mut Vec<String>, tag: &str) {
    if !tags.iter().any(|existing| existing == tag) {
        tags.push(tag.to_string());
    }
}

fn find_matching_paren(tokens: &[JsToken], open_idx: usize) -> Option<usize> {
    if tokens.get(open_idx)?.kind != JsTokenKind::LParen {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            JsTokenKind::LParen => depth += 1,
            JsTokenKind::RParen => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn build_js_full_name(stack: &[ActiveSuite], title: &str) -> String {
    if stack.is_empty() {
        return title.to_string();
    }
    let mut parts: Vec<&str> = stack.iter().map(|s| s.node.label.as_str()).collect();
    parts.push(title);
    parts.join(" ")
}

fn flush_closed_suites(
    stack: &mut Vec<ActiveSuite>,
    roots: &mut Vec<TestNode>,
    current_idx: usize,
) {
    while let Some(top) = stack.last() {
        if current_idx > top.end_token_idx {
            if let Some(finished) = stack.pop() {
                if let Some(parent) = stack.last_mut() {
                    parent.node.children.push(finished.node);
                } else {
                    roots.push(finished.node);
                }
            }
        } else {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Rust Lexical Test Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum RustTokenKind {
    Ident(String),
    Hash,
    Bang,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Semi,
    ColonColon,
    Other(char),
}

#[derive(Debug, Clone)]
struct RustToken {
    kind: RustTokenKind,
    line: u32,
    column: u32,
}

fn tokenize_rust(source: &str) -> Vec<RustToken> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut tokens: Vec<RustToken> = Vec::new();

    while i < len {
        let b = bytes[i];

        // Newlines and whitespace
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if b == b'\r' {
            i += 1;
            if i < len && bytes[i] == b'\n' {
                i += 1;
            }
            line += 1;
            col = 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            col += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Nested block comments /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let mut depth = 1u32;
            i += 2;
            col += 2;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                    col += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    col += 2;
                } else if bytes[i] == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        if let Some((next_i, next_line, next_col)) = try_skip_rust_raw_string(bytes, i, line, col) {
            i = next_i;
            line = next_line;
            col = next_col;
            continue;
        }

        // Normal string literal "..." (or b"..." / c"...")
        if b == b'"' || ((b == b'b' || b == b'c') && i + 1 < len && bytes[i + 1] == b'"') {
            if b != b'"' {
                i += 1;
                col += 1;
            }
            i += 1;
            col += 1;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    if bytes[i + 1] == b'\n' {
                        i += 2;
                        line += 1;
                        col = 1;
                    } else {
                        i += 2;
                        col += 2;
                    }
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Char literals ('a', '\n', '\u{...}') vs lifetimes ('a, 'static)
        if b == b'\'' || (b == b'b' && i + 1 < len && bytes[i + 1] == b'\'') {
            let quote_idx = if b == b'\'' { i } else { i + 1 };
            if let Some(after_char_lit) = try_skip_rust_char_literal(source, quote_idx) {
                col += (after_char_lit - i) as u32;
                i = after_char_lit;
                continue;
            }
            // Otherwise it is a lifetime (`'a` / `'static`); consume `'` as punctuation.
            tokens.push(RustToken {
                kind: RustTokenKind::Other('\''),
                line,
                column: col,
            });
            i += 1;
            col += 1;
            continue;
        }

        // Path separator ::
        if b == b':' && i + 1 < len && bytes[i + 1] == b':' {
            tokens.push(RustToken {
                kind: RustTokenKind::ColonColon,
                line,
                column: col,
            });
            i += 2;
            col += 2;
            continue;
        }

        // Identifiers (including raw identifiers r#ident)
        if b == b'r' && i + 2 < len && bytes[i + 1] == b'#' && is_rust_ident_start(bytes[i + 2]) {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let start = i;
            while i < len && is_rust_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(RustToken {
                kind: RustTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        if is_rust_ident_start(b) {
            let start_line = line;
            let start_col = col;
            let start = i;
            i += 1;
            col += 1;
            while i < len && is_rust_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(RustToken {
                kind: RustTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        let start_line = line;
        let start_col = col;
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        let kind = match ch {
            '#' => RustTokenKind::Hash,
            '!' => RustTokenKind::Bang,
            '[' => RustTokenKind::LBracket,
            ']' => RustTokenKind::RBracket,
            '{' => RustTokenKind::LBrace,
            '}' => RustTokenKind::RBrace,
            '(' => RustTokenKind::LParen,
            ')' => RustTokenKind::RParen,
            ';' => RustTokenKind::Semi,
            other => RustTokenKind::Other(other),
        };
        tokens.push(RustToken {
            kind,
            line: start_line,
            column: start_col,
        });
        i += ch.len_utf8();
        col += 1;
    }

    tokens
}

fn is_rust_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_rust_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn try_skip_rust_raw_string(
    bytes: &[u8],
    start: usize,
    mut line: u32,
    mut col: u32,
) -> Option<(usize, u32, u32)> {
    let len = bytes.len();
    let mut j = start;
    if bytes[j] == b'b' || bytes[j] == b'c' {
        j += 1;
        if j >= len || bytes[j] != b'r' {
            return None;
        }
    } else if bytes[j] != b'r' {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while j < len && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j >= len || bytes[j] != b'"' {
        return None;
    }
    j += 1;
    col += (j - start) as u32;

    while j < len {
        if bytes[j] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && j + 1 + matched < len && bytes[j + 1 + matched] == b'#' {
                matched += 1;
            }
            if matched == hashes {
                let end = j + 1 + hashes;
                col += (1 + hashes) as u32;
                return Some((end, line, col));
            }
        }
        if bytes[j] == b'\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
        j += 1;
    }
    Some((len, line, col))
}

fn try_skip_rust_char_literal(source: &str, quote_idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    if quote_idx + 1 >= len {
        return None;
    }
    if bytes[quote_idx + 1] == b'\\' {
        // Escaped char literal like '\n', '\'', '\x7f', '\u{1234}'
        let mut j = quote_idx + 2;
        while j < len && bytes[j] != b'\n' && bytes[j] != b'\r' {
            if bytes[j] == b'\'' {
                return Some(j + 1);
            }
            j += 1;
        }
        return None;
    }
    let ch = source[quote_idx + 1..].chars().next()?;
    let close_idx = quote_idx + 1 + ch.len_utf8();
    if close_idx < len && bytes[close_idx] == b'\'' {
        Some(close_idx + 1)
    } else {
        None
    }
}

struct ActiveRustMod {
    name: String,
    line: u32,
    column: u32,
    inner_brace_depth: usize,
    children: Vec<TestNode>,
}

/// Statically parses a Rust source file into hierarchical `TestNode` trees (`mod` suites -> `fn` tests).
///
/// Recognizes `#[test]`, `#[tokio::test]`, `#[rstest]`, `#[async_std::test]`, `#[actix_rt::test]`,
/// `#[sqlx::test]`, `#[wasm_bindgen_test]`, `#[ignore]`, `#[should_panic]`, and nested `mod tests`.
/// `line` and `column` are 1-based positions of each `mod` or `fn` declaration.
pub fn parse_rust_tests(
    source: &str,
    file_path: &str,
    framework: TestFramework,
    module_prefix: Option<&str>,
) -> Vec<TestNode> {
    let normalized_file = normalize_rel_path(file_path);
    let tokens = tokenize_rust(source);
    let mut roots: Vec<TestNode> = Vec::new();
    let mut mod_stack: Vec<ActiveRustMod> = Vec::new();
    let mut pending_attrs: Vec<String> = Vec::new();
    let mut brace_depth = 0usize;
    let mut i = 0usize;

    while i < tokens.len() {
        match &tokens[i].kind {
            RustTokenKind::Hash => {
                // Skip inner attributes `#![...]`; parse outer attributes `#[...]`.
                if tokens.get(i + 1).map(|t| &t.kind) == Some(&RustTokenKind::Bang) {
                    if let Some(close) = find_matching_rust_bracket(&tokens, i + 2) {
                        i = close + 1;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if tokens.get(i + 1).map(|t| &t.kind) == Some(&RustTokenKind::LBracket)
                    && let Some(close) = find_matching_rust_bracket(&tokens, i + 1)
                {
                    if let Some(attr_path) = extract_rust_attr_path(&tokens[i + 2..close]) {
                        pending_attrs.push(attr_path);
                    }
                    i = close + 1;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::LBrace => {
                brace_depth += 1;
                pending_attrs.clear();
                i += 1;
            }
            RustTokenKind::RBrace => {
                brace_depth = brace_depth.saturating_sub(1);
                pending_attrs.clear();
                while let Some(top) = mod_stack.last() {
                    if brace_depth < top.inner_brace_depth {
                        if let Some(finished) = mod_stack.pop()
                            && !finished.children.is_empty()
                        {
                            let full_name =
                                build_rust_full_name(module_prefix, &mod_stack, &finished.name);
                            let suite = TestNode {
                                id: format!("suite:{normalized_file}:{full_name}"),
                                label: finished.name,
                                full_name,
                                kind: TestNodeKind::Suite,
                                framework,
                                runner_id: None,
                                file_path: Some(normalized_file.clone()),
                                line: Some(finished.line),
                                column: Some(finished.column),
                                status: TestStatus::Pending,
                                duration_ms: None,
                                tags: Vec::new(),
                                failure: None,
                                children: finished.children,
                            };
                            if let Some(parent) = mod_stack.last_mut() {
                                parent.children.push(suite);
                            } else {
                                roots.push(suite);
                            }
                        }
                    } else {
                        break;
                    }
                }
                i += 1;
            }
            RustTokenKind::Ident(kw) if kw == "mod" => {
                let mod_line = tokens[i].line;
                let mod_col = tokens[i].column;
                pending_attrs.clear();
                if let Some(RustTokenKind::Ident(mod_name)) = tokens.get(i + 1).map(|t| &t.kind)
                    && tokens.get(i + 2).map(|t| &t.kind) == Some(&RustTokenKind::LBrace)
                {
                    brace_depth += 1;
                    mod_stack.push(ActiveRustMod {
                        name: mod_name.clone(),
                        line: mod_line,
                        column: mod_col,
                        inner_brace_depth: brace_depth,
                        children: Vec::new(),
                    });
                    i += 3;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::Ident(kw) if kw == "fn" => {
                let fn_line = tokens[i].line;
                let fn_col = tokens[i].column;
                let test_attrs = classify_rust_test_attrs(&pending_attrs);
                pending_attrs.clear();

                if let Some((tags, is_ignored)) = test_attrs
                    && let Some(RustTokenKind::Ident(fn_name)) = tokens.get(i + 1).map(|t| &t.kind)
                {
                    let full_name = build_rust_full_name(module_prefix, &mod_stack, fn_name);
                    let mut final_tags = tags;
                    if i > 0
                        && matches!(&tokens[i - 1].kind, RustTokenKind::Ident(prev) if prev == "async")
                    {
                        push_unique_tag(&mut final_tags, "async");
                    }
                    let node = TestNode {
                        id: format!("test:{normalized_file}:{full_name}"),
                        label: fn_name.clone(),
                        full_name,
                        kind: TestNodeKind::Test,
                        framework,
                        runner_id: None,
                        file_path: Some(normalized_file.clone()),
                        line: Some(fn_line),
                        column: Some(fn_col),
                        status: if is_ignored {
                            TestStatus::Skipped
                        } else {
                            TestStatus::Pending
                        },
                        duration_ms: None,
                        tags: final_tags,
                        failure: None,
                        children: Vec::new(),
                    };
                    if let Some(parent) = mod_stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        roots.push(node);
                    }
                    i += 2;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::Ident(kw)
                if matches!(
                    kw.as_str(),
                    "struct" | "enum" | "trait" | "impl" | "type" | "static" | "use" | "extern"
                ) =>
            {
                if kw != "extern" {
                    pending_attrs.clear();
                }
                i += 1;
            }
            RustTokenKind::Semi => {
                pending_attrs.clear();
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    // Drain any unclosed module blocks defensively.
    while let Some(finished) = mod_stack.pop() {
        if !finished.children.is_empty() {
            let full_name = build_rust_full_name(module_prefix, &mod_stack, &finished.name);
            let suite = TestNode {
                id: format!("suite:{normalized_file}:{full_name}"),
                label: finished.name,
                full_name,
                kind: TestNodeKind::Suite,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(finished.line),
                column: Some(finished.column),
                status: TestStatus::Pending,
                duration_ms: None,
                tags: Vec::new(),
                failure: None,
                children: finished.children,
            };
            if let Some(parent) = mod_stack.last_mut() {
                parent.children.push(suite);
            } else {
                roots.push(suite);
            }
        }
    }

    roots
}

fn find_matching_rust_bracket(tokens: &[RustToken], open_idx: usize) -> Option<usize> {
    if tokens.get(open_idx)?.kind != RustTokenKind::LBracket {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            RustTokenKind::LBracket => depth += 1,
            RustTokenKind::RBracket => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_rust_attr_path(inner: &[RustToken]) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let mut idx = 0usize;
    while idx < inner.len() {
        match &inner[idx].kind {
            RustTokenKind::Ident(seg) => {
                parts.push(seg.as_str());
                idx += 1;
                if inner.get(idx).map(|t| &t.kind) == Some(&RustTokenKind::ColonColon) {
                    idx += 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("::"))
    }
}

fn classify_rust_test_attrs(attrs: &[String]) -> Option<(Vec<String>, bool)> {
    let mut is_test = false;
    let mut is_ignored = false;
    let mut tags: BTreeSet<String> = BTreeSet::new();

    for attr in attrs {
        match attr.as_str() {
            "test" | "core::prelude::v1::test" | "std::prelude::v1::test" => {
                is_test = true;
            }
            "tokio::test" => {
                is_test = true;
                tags.insert("tokio".to_string());
            }
            "rstest" | "rstest::rstest" => {
                is_test = true;
                tags.insert("rstest".to_string());
            }
            "async_std::test"
            | "actix_rt::test"
            | "sqlx::test"
            | "wasm_bindgen_test"
            | "wasm_bindgen_test::wasm_bindgen_test" => {
                is_test = true;
                tags.insert(attr.clone());
            }
            other if other.ends_with("::test") => {
                is_test = true;
                tags.insert(other.to_string());
            }
            "ignore" => {
                is_ignored = true;
                tags.insert("ignore".to_string());
            }
            "should_panic" => {
                tags.insert("should_panic".to_string());
            }
            "case" => {
                tags.insert("case".to_string());
            }
            _ => {}
        }
    }

    if is_test {
        Some((tags.into_iter().collect(), is_ignored))
    } else {
        None
    }
}

fn build_rust_full_name(
    module_prefix: Option<&str>,
    mod_stack: &[ActiveRustMod],
    leaf: &str,
) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(prefix) = module_prefix
        && !prefix.is_empty()
    {
        parts.push(prefix);
    }
    for m in mod_stack {
        parts.push(m.name.as_str());
    }
    parts.push(leaf);
    parts.join("::")
}
