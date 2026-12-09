//! Polyglot file-import extraction and test-path classification for `dc-arch` impact analysis
//! across Python, Java, Go, C#, and PHP (in addition to TS/JS and Rust).

use crate::models::{ArchEdge, ArchEdgeKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashSet;
use std::path::Path;

/// Validates that a workspace root exists and is a directory.
pub(crate) fn validate_root_dir(root: &Path) -> DcResult<()> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace directory does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace path is not a directory",
            root,
        ));
    }
    Ok(())
}

/// Appends resolved polyglot import edges for a single file into `edges`.
pub(crate) fn append_polyglot_edges(
    rel: &str,
    lang: &str,
    content: &str,
    file_set: &HashSet<String>,
    go_module: Option<&str>,
    seen_edges: &mut HashSet<(String, String, u32)>,
    edges: &mut Vec<ArchEdge>,
) {
    for (target, line_no, spec) in resolve_polyglot_imports(rel, lang, content, file_set, go_module)
    {
        if target != rel && seen_edges.insert((rel.to_string(), target.clone(), line_no)) {
            edges.push(ArchEdge {
                id: format!("{rel}->{target}:{line_no}"),
                source: rel.to_string(),
                target,
                kind: ArchEdgeKind::Import,
                label: Some(spec),
                source_file: Some(rel.to_string()),
                line: Some(line_no),
                is_cycle: false,
                is_violation: false,
            });
        }
    }
}

/// Returns `true` if `lang` participates in `extract_file_import_graph`.
pub(crate) fn is_graph_source_language(lang: &str) -> bool {
    matches!(
        lang,
        "typescript" | "javascript" | "rust" | "python" | "java" | "go" | "csharp" | "php"
    )
}

/// Returns `true` if `path` matches test-file naming conventions across TS/JS, Rust, Python,
/// Java, Go, C#, and PHP.
pub(crate) fn is_polyglot_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    file_name.contains(".spec.")
        || file_name.contains(".test.")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_tests.rs")
        || (file_name.ends_with(".py")
            && (file_name.starts_with("test_")
                || file_name.ends_with("_test.py")
                || file_name == "tests.py"))
        || file_name.ends_with("_test.go")
        || (file_name.ends_with(".java")
            && (file_name.ends_with("test.java")
                || file_name.ends_with("tests.java")
                || file_name.ends_with("it.java")))
        || (file_name.ends_with(".cs")
            && (file_name.ends_with("test.cs") || file_name.ends_with("tests.cs")))
        || file_name.ends_with("test.php")
        || lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.starts_with("src/test/")
        || lower.contains("/src/test/")
        || lower.starts_with("e2e/")
        || lower.contains("/e2e/")
}

/// Reads the `module <name>` path from `<root>/go.mod` if present.
pub(crate) fn read_go_module(root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(root.join("go.mod")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("module ") {
            let m = rest.split_whitespace().next()?.trim_matches('"');
            if !m.is_empty() {
                return Some(m.to_string());
            }
        }
    }
    None
}

/// Extracts and resolves intra-workspace file import edges `(target_rel, line_1based, specifier)`
/// for Python, Java, Go, C#, and PHP source files.
pub(crate) fn resolve_polyglot_imports(
    rel_path: &str,
    lang: &str,
    content: &str,
    file_set: &HashSet<String>,
    go_module: Option<&str>,
) -> Vec<(String, u32, String)> {
    match lang {
        "python" => resolve_python_imports(rel_path, content, file_set),
        "java" => resolve_java_imports(rel_path, content, file_set),
        "go" => resolve_go_imports(rel_path, content, file_set, go_module),
        "csharp" => resolve_csharp_imports(rel_path, content, file_set),
        "php" => resolve_php_imports(rel_path, content, file_set),
        _ => Vec::new(),
    }
}

fn resolve_python_imports(
    rel_path: &str,
    content: &str,
    file_set: &HashSet<String>,
) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    let cur_dir = Path::new(rel_path)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    for (idx, raw) in content.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut specs: Vec<String> = Vec::new();
        if let Some(rest) = line.strip_prefix("from ")
            && let Some((mod_part, _)) = rest.split_once(" import ")
        {
            specs.push(mod_part.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("import ") {
            for item in rest.split(',') {
                let name = item.split_whitespace().next().unwrap_or("").trim();
                if !name.is_empty() {
                    specs.push(name.to_string());
                }
            }
        }

        for spec in specs {
            if let Some(target) = match_python_module(&cur_dir, &spec, file_set) {
                out.push((target, line_no, spec));
            }
        }
    }
    out
}

fn match_python_module(cur_dir: &str, spec: &str, file_set: &HashSet<String>) -> Option<String> {
    let dots = spec.chars().take_while(|&c| c == '.').count();
    let remainder = &spec[dots..];
    let mut candidates = Vec::new();

    if dots > 0 {
        let mut base = Path::new(cur_dir).to_path_buf();
        for _ in 1..dots {
            base.pop();
        }
        let sub = remainder.replace('.', "/");
        let joined = if sub.is_empty() {
            base.to_string_lossy().replace('\\', "/")
        } else if base.as_os_str().is_empty() {
            sub
        } else {
            format!("{}/{sub}", base.to_string_lossy().replace('\\', "/"))
        };
        candidates.push(format!("{joined}.py"));
        candidates.push(format!("{joined}/__init__.py"));
    } else {
        let slashed = remainder.replace('.', "/");
        candidates.push(format!("{slashed}.py"));
        candidates.push(format!("{slashed}/__init__.py"));
        candidates.push(format!("src/{slashed}.py"));
        candidates.push(format!("src/{slashed}/__init__.py"));
        if !cur_dir.is_empty() {
            candidates.push(format!("{cur_dir}/{slashed}.py"));
        }
        // Handle `from pkg.mod import fn` where `mod` is `pkg.py`
        if let Some((parent_mod, _)) = slashed.rsplit_once('/') {
            candidates.push(format!("{parent_mod}.py"));
            candidates.push(format!("src/{parent_mod}.py"));
        }
    }

    candidates.into_iter().find(|c| file_set.contains(c))
}

fn resolve_java_imports(
    rel_path: &str,
    content: &str,
    file_set: &HashSet<String>,
) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    let mut own_pkg = String::new();

    for (idx, raw) in content.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("package ") {
            own_pkg = rest.trim_end_matches(';').trim().to_string();
        } else if let Some(rest) = line.strip_prefix("import ") {
            let cleaned = rest
                .trim_start_matches("static ")
                .trim_end_matches(';')
                .trim();
            let class_path = if rest.starts_with("static ") {
                cleaned
                    .rsplit_once('.')
                    .map(|(cls, _)| cls)
                    .unwrap_or(cleaned)
            } else {
                cleaned
            };
            let rel_java = format!("{}.java", class_path.replace('.', "/"));
            for base in ["src/main/java", "src/test/java", "src"] {
                let cand = format!("{base}/{rel_java}");
                if file_set.contains(&cand) {
                    out.push((cand, line_no, cleaned.to_string()));
                    break;
                }
            }
        }
    }

    // Java same-package convention: `src/test/java/pkg/CalcTest.java` implicitly references
    // `src/main/java/pkg/Calc.java` (and any same-package class referenced by name).
    if !own_pkg.is_empty() && is_polyglot_test_path(rel_path) {
        let pkg_dir = own_pkg.replace('.', "/");
        let main_prefix = format!("src/main/java/{pkg_dir}/");
        for candidate in file_set {
            if let Some(fname) = candidate.strip_prefix(&main_prefix)
                && !fname.contains('/')
                && let Some(cls_name) = fname.strip_suffix(".java")
                && content.contains(cls_name)
            {
                out.push((candidate.clone(), 1, format!("{own_pkg}.{cls_name}")));
            }
        }
    }

    out
}

fn resolve_go_imports(
    rel_path: &str,
    content: &str,
    file_set: &HashSet<String>,
    go_module: Option<&str>,
) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    let cur_dir = Path::new(rel_path)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    // Go test files in the same package implicitly depend on non-test `.go` files in that directory.
    if rel_path.ends_with("_test.go") {
        for cand in file_set {
            if cand == rel_path || !cand.ends_with(".go") || cand.ends_with("_test.go") {
                continue;
            }
            let cand_dir = Path::new(cand)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if cand_dir == cur_dir {
                out.push((cand.clone(), 1, "same-package".to_string()));
            }
        }
    }

    let Some(module) = go_module else {
        return out;
    };
    let mod_prefix = format!("{}/", module.trim_end_matches('/'));
    let mut in_import_block = false;

    for (idx, raw) in content.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw.trim();
        if line.starts_with("import (") {
            in_import_block = true;
            continue;
        }
        if in_import_block && line.starts_with(')') {
            in_import_block = false;
            continue;
        }
        let quoted = if in_import_block || line.starts_with("import ") {
            extract_quoted_str(line)
        } else {
            None
        };
        if let Some(pkg_path) = quoted
            && let Some(rel_dir) = pkg_path.strip_prefix(&mod_prefix)
        {
            for cand in file_set {
                if !cand.ends_with(".go") || cand.ends_with("_test.go") {
                    continue;
                }
                let cand_dir = Path::new(cand)
                    .parent()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if cand_dir == rel_dir {
                    out.push((cand.clone(), line_no, pkg_path.to_string()));
                }
            }
        }
    }

    out
}

fn resolve_csharp_imports(
    rel_path: &str,
    content: &str,
    file_set: &HashSet<String>,
) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    if is_polyglot_test_path(rel_path) {
        for cand in file_set {
            if cand == rel_path || !cand.ends_with(".cs") || is_polyglot_test_path(cand) {
                continue;
            }
            if let Some(stem) = Path::new(cand).file_stem().and_then(|s| s.to_str())
                && !stem.is_empty()
                && content.contains(stem)
            {
                out.push((cand.clone(), 1, stem.to_string()));
            }
        }
    }
    out
}

fn resolve_php_imports(
    rel_path: &str,
    content: &str,
    file_set: &HashSet<String>,
) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("use ") {
            let fqn = rest
                .trim_end_matches(';')
                .split_whitespace()
                .next()
                .unwrap_or("");
            if let Some(cls) = fqn.rsplit('\\').next() {
                let target_file = format!("{cls}.php");
                for cand in file_set {
                    if cand != rel_path
                        && cand.ends_with(&target_file)
                        && !is_polyglot_test_path(cand)
                    {
                        out.push((cand.clone(), line_no, fqn.to_string()));
                        break;
                    }
                }
            }
        }
    }
    out
}

fn extract_quoted_str(line: &str) -> Option<&str> {
    let start = line.find('"')?;
    let rest = &line[start + 1..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Appends polyglot edges for every source file in `source_files` in one call.
pub(crate) fn append_all_polyglot_edges(
    root: &Path,
    source_files: &[(String, String, &str)],
    file_set: &HashSet<String>,
    seen_edges: &mut HashSet<(String, String, u32)>,
    edges: &mut Vec<ArchEdge>,
) {
    let go_module = read_go_module(root);
    for (rel, content, lang) in source_files {
        append_polyglot_edges(
            rel,
            lang,
            content,
            file_set,
            go_module.as_deref(),
            seen_edges,
            edges,
        );
    }
}
