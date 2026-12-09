//! Static test parsers and package resolvers for Java (JUnit 5), Go (tests, subtests,
//! benchmarks), .NET (C# xUnit/NUnit/MSTest), and PHPUnit.

use crate::models::{TestFramework, TestNode, TestNodeKind, TestStatus, normalize_rel_path};
use std::fs;
use std::path::Path;

fn rel_path_str(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    normalize_rel_path(&rel.to_string_lossy())
}

// ---------------------------------------------------------------------------
// Java JUnit 5 Static Test Parser
// ---------------------------------------------------------------------------

/// Statically parses JUnit 5 Java test classes and methods (`@Test`, `@ParameterizedTest`,
/// `@RepeatedTest`, `@TestFactory`, `@TestTemplate`, `@Disabled`, `@DisplayName`, `@Nested`).
pub fn parse_java_tests(source: &str, rel_path: &str, framework: TestFramework) -> Vec<TestNode> {
    let mut package_name = String::new();
    let mut class_name: Option<(String, u32)> = None;
    let mut tests: Vec<TestNode> = Vec::new();

    let mut in_block_comment = false;
    let mut saw_test_anno = false;
    let mut saw_disabled = false;
    let mut display_name: Option<String> = None;
    let mut pending_tags: Vec<String> = Vec::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let mut line = raw_line.trim();

        if in_block_comment {
            if let Some(end) = line.find("*/") {
                in_block_comment = false;
                line = line[end + 2..].trim();
            } else {
                continue;
            }
        }
        if let Some(start) = line.find("/*") {
            if let Some(end) = line[start + 2..].find("*/") {
                let after = &line[start + 2 + end + 2..];
                if start == 0 {
                    line = after.trim();
                }
            } else {
                in_block_comment = true;
                line = line[..start].trim();
            }
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        if let Some(rest) = line.strip_prefix("package ") {
            package_name = rest.trim_end_matches(';').trim().to_string();
            continue;
        }

        if class_name.is_none()
            && let Some(pos) = line.find("class ")
        {
            let after = &line[pos + 6..];
            let name = after
                .split([' ', '{', '<', '('])
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                class_name = Some((name.to_string(), line_no));
            }
            continue;
        }

        if line.starts_with('@') {
            let anno = line.split('(').next().unwrap_or(line).trim();
            match anno {
                "@Test" | "@org.junit.jupiter.api.Test" | "@org.junit.Test" => {
                    saw_test_anno = true;
                }
                "@ParameterizedTest" => {
                    saw_test_anno = true;
                    pending_tags.push("parameterized".to_string());
                }
                "@RepeatedTest" => {
                    saw_test_anno = true;
                    pending_tags.push("repeated".to_string());
                }
                "@TestFactory" | "@TestTemplate" => {
                    saw_test_anno = true;
                }
                "@Disabled" | "@Ignore" => {
                    saw_disabled = true;
                    pending_tags.push("disabled".to_string());
                }
                "@DisplayName" => {
                    if let Some(q1) = line.find('"')
                        && let Some(q2) = line[q1 + 1..].rfind('"')
                    {
                        display_name = Some(line[q1 + 1..q1 + 1 + q2].to_string());
                    }
                }
                _ => {}
            }
            continue;
        }

        if saw_test_anno && let Some(method_name) = extract_java_method_name(line) {
            let cls = class_name
                .as_ref()
                .map(|(n, _)| n.as_str())
                .unwrap_or("Test");
            let fqcn = if package_name.is_empty() {
                cls.to_string()
            } else {
                format!("{package_name}.{cls}")
            };
            let full_name = format!("{fqcn}#{method_name}");
            let label = display_name.take().unwrap_or_else(|| method_name.clone());
            tests.push(TestNode {
                id: format!("junit:{full_name}"),
                label,
                full_name,
                kind: TestNodeKind::Test,
                framework,
                runner_id: None,
                file_path: Some(rel_path.to_string()),
                line: Some(line_no),
                column: Some(1),
                status: if saw_disabled {
                    TestStatus::Skipped
                } else {
                    TestStatus::Pending
                },
                duration_ms: None,
                tags: std::mem::take(&mut pending_tags),
                failure: None,
                children: Vec::new(),
            });
            saw_test_anno = false;
            saw_disabled = false;
            display_name = None;
            continue;
        }

        if line.ends_with(';') || line.ends_with('{') || line.ends_with('}') {
            saw_test_anno = false;
            saw_disabled = false;
            display_name = None;
            pending_tags.clear();
        }
    }

    if tests.is_empty() {
        return Vec::new();
    }

    let (cls_label, cls_line) = class_name.unwrap_or_else(|| ("Test".to_string(), 1));
    let fqcn = if package_name.is_empty() {
        cls_label.clone()
    } else {
        format!("{package_name}.{cls_label}")
    };

    vec![TestNode {
        id: format!("suite:junit:{fqcn}"),
        label: cls_label,
        full_name: fqcn,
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
        children: tests,
    }]
}

fn extract_java_method_name(line: &str) -> Option<String> {
    let before_paren = line.split('(').next()?.trim();
    let token = before_paren.split_whitespace().last()?;
    if token.is_empty()
        || !token
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || matches!(token, "if" | "for" | "while" | "switch" | "catch" | "class")
    {
        return None;
    }
    Some(token.to_string())
}

// ---------------------------------------------------------------------------
// Go Static Test Parser (`func Test*`, `Benchmark*`, `Fuzz*`, `t.Run` Subtests)
// ---------------------------------------------------------------------------

/// Statically parses Go `*_test.go` files into test, benchmark, fuzz, and nested `t.Run` subtest
/// nodes with exact 1-based line numbers.
pub fn parse_go_tests(source: &str, rel_path: &str) -> Vec<TestNode> {
    let pkg_rel = Path::new(rel_path)
        .parent()
        .map(|p| normalize_rel_path(&p.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| ".".to_string());

    let mut nodes: Vec<TestNode> = Vec::new();
    let mut current_test: Option<(TestNode, i32)> = None;
    let mut in_block_comment = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let mut line = raw_line.trim();

        if in_block_comment {
            if let Some(end) = line.find("*/") {
                in_block_comment = false;
                line = line[end + 2..].trim();
            } else {
                continue;
            }
        }
        if line.starts_with("/*") {
            if let Some(end) = line[2..].find("*/") {
                line = line[2 + end + 2..].trim();
            } else {
                in_block_comment = true;
                continue;
            }
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        if let Some(rest) = line.strip_prefix("func ")
            && let Some(open_paren) = rest.find('(')
        {
            let fn_name = rest[..open_paren].trim();
            let is_valid_go_test = (fn_name.starts_with("Test") && fn_name.len() > 4)
                || (fn_name.starts_with("Benchmark") && fn_name.len() > 9)
                || (fn_name.starts_with("Fuzz") && fn_name.len() > 4)
                || (fn_name.starts_with("Example") && fn_name.len() >= 7);

            if is_valid_go_test && !fn_name.contains(' ') && fn_name != "TestMain" {
                if let Some((prev_node, _)) = current_test.take() {
                    nodes.push(finalize_go_node(prev_node));
                }
                let mut tags = Vec::new();
                if fn_name.starts_with("Benchmark") {
                    tags.push("benchmark".to_string());
                } else if fn_name.starts_with("Fuzz") {
                    tags.push("fuzz".to_string());
                } else if fn_name.starts_with("Example") {
                    tags.push("example".to_string());
                }
                let brace_delta = count_braces_outside_strings(line);
                let node = TestNode {
                    id: format!("go:{pkg_rel}:{fn_name}"),
                    label: fn_name.to_string(),
                    full_name: fn_name.to_string(),
                    kind: TestNodeKind::Test,
                    framework: TestFramework::GoTest,
                    runner_id: None,
                    file_path: Some(rel_path.to_string()),
                    line: Some(line_no),
                    column: Some(1),
                    status: TestStatus::Pending,
                    duration_ms: None,
                    tags,
                    failure: None,
                    children: Vec::new(),
                };
                current_test = Some((node, brace_delta));
                continue;
            }
        }

        if let Some((ref mut parent, ref mut depth)) = current_test {
            if let Some(sub_name) = extract_go_subtest_name(line) {
                let go_sub_id = sub_name.replace(' ', "_");
                let full_sub = format!("{}/{go_sub_id}", parent.full_name);
                parent.children.push(TestNode {
                    id: format!("go:{pkg_rel}:{full_sub}"),
                    label: sub_name,
                    full_name: full_sub,
                    kind: TestNodeKind::Test,
                    framework: TestFramework::GoTest,
                    runner_id: None,
                    file_path: Some(rel_path.to_string()),
                    line: Some(line_no),
                    column: Some(1),
                    status: TestStatus::Pending,
                    duration_ms: None,
                    tags: vec!["subtest".to_string()],
                    failure: None,
                    children: Vec::new(),
                });
            }
            *depth += count_braces_outside_strings(line);
            if *depth <= 0
                && let Some((done, _)) = current_test.take()
            {
                nodes.push(finalize_go_node(done));
            }
        }
    }

    if let Some((done, _)) = current_test.take() {
        nodes.push(finalize_go_node(done));
    }
    nodes
}

fn finalize_go_node(mut node: TestNode) -> TestNode {
    if !node.children.is_empty() {
        node.kind = TestNodeKind::Suite;
    }
    node
}

fn extract_go_subtest_name(line: &str) -> Option<String> {
    for needle in [".Run(\"", ".Run(`"] {
        if let Some(pos) = line.find(needle) {
            let quote = needle.chars().last()?;
            let after = &line[pos + needle.len()..];
            if let Some(end) = after.find(quote) {
                let name = &after[..end];
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn count_braces_outside_strings(line: &str) -> i32 {
    let mut delta = 0i32;
    let mut in_str: Option<char> = None;
    let mut escaped = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q != '`' {
                escaped = true;
            } else if ch == q {
                in_str = None;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            in_str = Some(ch);
            continue;
        }
        if ch == '{' {
            delta += 1;
        } else if ch == '}' {
            delta -= 1;
        }
    }
    delta
}

// ---------------------------------------------------------------------------
// .NET (C#) & PHPUnit Static Test Parsers
// ---------------------------------------------------------------------------

/// Statically parses C# xUnit/NUnit/MSTest tests (`[Fact]`, `[Theory]`, `[Test]`, `[TestMethod]`).
pub fn parse_csharp_tests(source: &str, rel_path: &str) -> Vec<TestNode> {
    let mut namespace = String::new();
    let mut class_name: Option<(String, u32)> = None;
    let mut tests = Vec::new();
    let mut saw_attr = false;
    let mut saw_skip = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("namespace ") {
            namespace = rest.trim_end_matches([';', '{']).trim().to_string();
            continue;
        }
        if class_name.is_none()
            && let Some(pos) = line.find("class ")
        {
            let name = line[pos + 6..]
                .split([' ', ':', '{', '<'])
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                class_name = Some((name.to_string(), line_no));
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let inner = &line[1..line.len() - 1];
            if inner.starts_with("Fact")
                || inner.starts_with("Theory")
                || inner.starts_with("Test")
                || inner.starts_with("TestMethod")
            {
                saw_attr = true;
                if inner.contains("Skip") {
                    saw_skip = true;
                }
            }
            continue;
        }
        if saw_attr && let Some(method) = extract_java_method_name(line) {
            let cls = class_name
                .as_ref()
                .map(|(n, _)| n.as_str())
                .unwrap_or("Tests");
            let full_name = if namespace.is_empty() {
                format!("{cls}.{method}")
            } else {
                format!("{namespace}.{cls}.{method}")
            };
            tests.push(TestNode {
                id: format!("dotnet:{full_name}"),
                label: method,
                full_name,
                kind: TestNodeKind::Test,
                framework: TestFramework::Dotnet,
                runner_id: None,
                file_path: Some(rel_path.to_string()),
                line: Some(line_no),
                column: Some(1),
                status: if saw_skip {
                    TestStatus::Skipped
                } else {
                    TestStatus::Pending
                },
                duration_ms: None,
                tags: Vec::new(),
                failure: None,
                children: Vec::new(),
            });
            saw_attr = false;
            saw_skip = false;
        }
    }

    if tests.is_empty() {
        return Vec::new();
    }
    let (cls_label, cls_line) = class_name.unwrap_or_else(|| ("Tests".to_string(), 1));
    let full = if namespace.is_empty() {
        cls_label.clone()
    } else {
        format!("{namespace}.{cls_label}")
    };
    vec![TestNode {
        id: format!("suite:dotnet:{full}"),
        label: cls_label,
        full_name: full,
        kind: TestNodeKind::Suite,
        framework: TestFramework::Dotnet,
        runner_id: None,
        file_path: Some(rel_path.to_string()),
        line: Some(cls_line),
        column: Some(1),
        status: TestStatus::Pending,
        duration_ms: None,
        tags: Vec::new(),
        failure: None,
        children: tests,
    }]
}

/// Statically parses PHPUnit test classes and methods (`function test*`, `#[Test]`, `@test`).
pub fn parse_php_tests(source: &str, rel_path: &str) -> Vec<TestNode> {
    let mut class_name: Option<(String, u32)> = None;
    let mut tests = Vec::new();
    let mut saw_test_attr = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.contains("#[Test]") || line.contains("@test") {
            saw_test_attr = true;
            continue;
        }
        if class_name.is_none()
            && let Some(pos) = line.find("class ")
        {
            let name = line[pos + 6..]
                .split([' ', '{'])
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                class_name = Some((name.to_string(), line_no));
            }
            continue;
        }
        if let Some(pos) = line.find("function ") {
            let fn_name = line[pos + 9..]
                .split(['(', ' '])
                .next()
                .unwrap_or("")
                .trim();
            if !fn_name.is_empty() && (fn_name.starts_with("test") || saw_test_attr) {
                let cls = class_name
                    .as_ref()
                    .map(|(n, _)| n.as_str())
                    .unwrap_or("TestCase");
                let full_name = format!("{cls}::{fn_name}");
                tests.push(TestNode {
                    id: format!("phpunit:{full_name}"),
                    label: fn_name.to_string(),
                    full_name,
                    kind: TestNodeKind::Test,
                    framework: TestFramework::Phpunit,
                    runner_id: None,
                    file_path: Some(rel_path.to_string()),
                    line: Some(line_no),
                    column: Some(1),
                    status: TestStatus::Pending,
                    duration_ms: None,
                    tags: Vec::new(),
                    failure: None,
                    children: Vec::new(),
                });
            }
            saw_test_attr = false;
        }
    }

    if tests.is_empty() {
        return Vec::new();
    }
    let (cls_label, cls_line) = class_name.unwrap_or_else(|| ("TestCase".to_string(), 1));
    vec![TestNode {
        id: format!("suite:phpunit:{cls_label}"),
        label: cls_label.clone(),
        full_name: cls_label,
        kind: TestNodeKind::Suite,
        framework: TestFramework::Phpunit,
        runner_id: None,
        file_path: Some(rel_path.to_string()),
        line: Some(cls_line),
        column: Some(1),
        status: TestStatus::Pending,
        duration_ms: None,
        tags: Vec::new(),
        failure: None,
        children: tests,
    }]
}

pub(crate) fn resolve_java_file_framework(
    path: &Path,
    workspace_root: &Path,
    has_maven: bool,
    has_gradle: bool,
) -> TestFramework {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir.join("pom.xml").is_file() {
            return TestFramework::JunitMaven;
        }
        if dir.join("build.gradle").is_file() || dir.join("build.gradle.kts").is_file() {
            return TestFramework::JunitGradle;
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    if has_gradle && !has_maven {
        TestFramework::JunitGradle
    } else {
        TestFramework::JunitMaven
    }
}

pub(crate) fn infer_java_package_display(source: &str, fallback: &str) -> String {
    for raw in source.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("package ") {
            let pkg = rest.trim_end_matches(';').trim();
            if !pkg.is_empty() {
                return pkg.to_string();
            }
        }
    }
    fallback.to_string()
}

pub(crate) fn infer_go_package_name(path: &Path, workspace_root: &Path, fallback: &str) -> String {
    let rel_dir = path
        .parent()
        .map(|p| rel_path_str(workspace_root, p))
        .unwrap_or_default();
    if let Some(module) = crate::coverage_ext::read_go_module_path(workspace_root) {
        if rel_dir.is_empty() {
            return module;
        }
        return format!("{module}/{rel_dir}");
    }
    if rel_dir.is_empty() {
        fallback.to_string()
    } else {
        rel_dir
    }
}

pub(crate) fn infer_dotnet_project_name(
    path: &Path,
    workspace_root: &Path,
    fallback: &str,
) -> String {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if let Ok(entries) = fs::read_dir(dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("csproj" | "fsproj")
                ) && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                {
                    return stem.to_string();
                }
            }
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    fallback.to_string()
}

pub(crate) fn infer_php_package_name(path: &Path, workspace_root: &Path, fallback: &str) -> String {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        let composer = dir.join("composer.json");
        if composer.is_file()
            && let Ok(raw) = fs::read_to_string(&composer)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(name) = val.get("name").and_then(serde_json::Value::as_str)
            && !name.trim().is_empty()
        {
            return name.to_string();
        }
        if dir == workspace_root {
            break;
        }
        cur = dir.parent();
    }
    fallback.to_string()
}
