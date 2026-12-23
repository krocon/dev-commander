use super::comments::{strip_c_style_comments_line, strip_c_style_comments_preserve_lines};
use crate::models::ImportEdgeRecord;
use regex::Regex;
use std::sync::OnceLock;

/// Extracts import, re-export, require, and module edges from a source file.
pub fn extract_imports(rel_path: &str, language: &str, text: &str) -> Vec<ImportEdgeRecord> {
    match language {
        "typescript" | "javascript" => extract_ts_js_imports(rel_path, text),
        "java" => extract_java_imports(rel_path, text),
        "rust" => extract_rust_imports(rel_path, text),
        "python" => extract_python_imports(rel_path, text),
        "css" | "scss" => extract_css_imports(rel_path, text),
        _ => Vec::new(),
    }
}

fn extract_ts_js_imports(rel_path: &str, text: &str) -> Vec<ImportEdgeRecord> {
    static IMPORT_FROM_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static SIDE_EFFECT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static EXPORT_FROM_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static REQUIRE_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static DYNAMIC_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    let Ok(import_from_re) = IMPORT_FROM_RE.get_or_init(|| {
        Regex::new(
            r#"(?m)^\s*import\s+(?:type\s+)?(?P<clause>[^;]+?)\s+from\s+['"](?P<spec>[^'"]+)['"]"#,
        )
    }) else {
        return Vec::new();
    };
    let Ok(side_effect_re) =
        SIDE_EFFECT_RE.get_or_init(|| Regex::new(r#"(?m)^\s*import\s+['"](?P<spec>[^'"]+)['"]"#))
    else {
        return Vec::new();
    };
    let Ok(export_from_re) = EXPORT_FROM_RE.get_or_init(|| {
        Regex::new(
            r#"(?m)^\s*export\s+(?:type\s+)?(?P<clause>\*(?:\s+as\s+[A-Za-z_$][A-Za-z0-9_$]*)?|\{[^}]*\})\s+from\s+['"](?P<spec>[^'"]+)['"]"#,
        )
    }) else {
        return Vec::new();
    };
    let Ok(require_re) =
        REQUIRE_RE.get_or_init(|| Regex::new(r#"\brequire\s*\(\s*['"](?P<spec>[^'"]+)['"]\s*\)"#))
    else {
        return Vec::new();
    };
    let Ok(dynamic_re) =
        DYNAMIC_RE.get_or_init(|| Regex::new(r#"\bimport\s*\(\s*['"](?P<spec>[^'"]+)['"]\s*\)"#))
    else {
        return Vec::new();
    };

    let stripped = strip_c_style_comments_preserve_lines(text);
    let mut out = Vec::new();

    for cap in import_from_re.captures_iter(&stripped) {
        if let Some(m) = cap.name("spec") {
            let line = byte_offset_to_line(&stripped, m.start());
            let clause = cap.name("clause").map(|c| c.as_str()).unwrap_or("");
            let imported_names = parse_ts_import_clause(clause);
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "import".to_string(),
                line,
                imported_names,
            });
        }
    }

    for cap in side_effect_re.captures_iter(&stripped) {
        if let Some(m) = cap.name("spec") {
            let line = byte_offset_to_line(&stripped, m.start());
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "import".to_string(),
                line,
                imported_names: Vec::new(),
            });
        }
    }

    for cap in export_from_re.captures_iter(&stripped) {
        if let Some(m) = cap.name("spec") {
            let line = byte_offset_to_line(&stripped, m.start());
            let clause = cap.name("clause").map(|c| c.as_str()).unwrap_or("");
            let imported_names = parse_ts_import_clause(clause);
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "exportFrom".to_string(),
                line,
                imported_names,
            });
        }
    }

    for cap in require_re.captures_iter(&stripped) {
        if let Some(m) = cap.name("spec") {
            let line = byte_offset_to_line(&stripped, m.start());
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "require".to_string(),
                line,
                imported_names: Vec::new(),
            });
        }
    }

    for cap in dynamic_re.captures_iter(&stripped) {
        if let Some(m) = cap.name("spec") {
            let line = byte_offset_to_line(&stripped, m.start());
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "dynamicImport".to_string(),
                line,
                imported_names: Vec::new(),
            });
        }
    }

    out.sort_by(|a, b| {
        a.line
            .cmp(&b.line)
            .then_with(|| a.specifier.cmp(&b.specifier))
    });
    out
}

fn parse_ts_import_clause(clause: &str) -> Vec<String> {
    let trimmed = clause.trim();
    if trimmed.starts_with('*') {
        return vec!["*".to_string()];
    }
    let mut names = Vec::new();
    if let (Some(open), Some(close)) = (trimmed.find('{'), trimmed.rfind('}'))
        && close > open
    {
        let before = trimmed[..open].trim().trim_end_matches(',').trim();
        if !before.is_empty() && !before.starts_with('*') {
            names.push(before.to_string());
        }
        for item in trimmed[open + 1..close].split(',') {
            let piece = item.trim();
            if piece.is_empty() {
                continue;
            }
            let piece = piece.strip_prefix("type ").unwrap_or(piece).trim();
            // For `Foo as Bar`, the exported symbol name in the source module is `Foo`.
            let orig = piece.split_whitespace().next().unwrap_or("").trim();
            if !orig.is_empty() {
                names.push(orig.to_string());
            }
        }
    } else if !trimmed.is_empty() {
        let ident = trimmed.split_whitespace().next().unwrap_or("").trim();
        if !ident.is_empty() {
            names.push(ident.to_string());
        }
    }
    names
}

fn extract_java_imports(rel_path: &str, text: &str) -> Vec<ImportEdgeRecord> {
    static JAVA_IMPORT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(import_re) = JAVA_IMPORT_RE.get_or_init(|| {
        Regex::new(r"^import\s+(?P<static>static\s+)?(?P<path>[A-Za-z0-9_$.*]+)\s*;")
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, false);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(cap) = import_re.captures(trimmed)
            && let Some(path_match) = cap.name("path")
        {
            let spec = path_match.as_str().trim();
            let imported_names = spec
                .rsplit('.')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| vec![s.to_owned()])
                .unwrap_or_default();
            let kind = if cap.name("static").is_some() {
                "import-static"
            } else {
                "import"
            };
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: spec.to_string(),
                kind: kind.to_string(),
                line: line_no,
                imported_names,
            });
        }
    }
    out
}

fn extract_rust_imports(rel_path: &str, text: &str) -> Vec<ImportEdgeRecord> {
    static RS_USE_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_MOD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    let Ok(use_re) = RS_USE_RE
        .get_or_init(|| Regex::new(r"^(?:pub(?:\s*\([^)]*\))?\s+)?use\s+(?P<path>[^;]+);"))
    else {
        return Vec::new();
    };
    let Ok(mod_re) = RS_MOD_RE.get_or_init(|| {
        Regex::new(r"^(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)\s*;")
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, true);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(cap) = mod_re.captures(trimmed)
            && let Some(name) = cap.name("name")
        {
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: name.as_str().to_string(),
                kind: "rustMod".to_string(),
                line: line_no,
                imported_names: vec![name.as_str().to_string()],
            });
            continue;
        }
        if let Some(cap) = use_re.captures(trimmed)
            && let Some(path_m) = cap.name("path")
        {
            let spec = path_m.as_str().trim();
            let imported_names = parse_rust_use_names(spec);
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: spec.to_string(),
                kind: "rustUse".to_string(),
                line: line_no,
                imported_names,
            });
        }
    }
    out
}

fn extract_python_imports(rel_path: &str, text: &str) -> Vec<ImportEdgeRecord> {
    let mut out = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let trimmed = raw_line.split('#').next().unwrap_or("").trim();
        if let Some(rest) = trimmed.strip_prefix("import ") {
            for part in rest.split(',') {
                let item = part.trim();
                if item.is_empty() {
                    continue;
                }
                let mut pieces = item.split_whitespace();
                let Some(module) = pieces.next() else {
                    continue;
                };
                let alias = match (pieces.next(), pieces.next()) {
                    (Some("as"), Some(a)) => a.to_string(),
                    _ => module.split('.').next_back().unwrap_or(module).to_string(),
                };
                out.push(ImportEdgeRecord {
                    source_path: rel_path.to_string(),
                    specifier: module.to_string(),
                    kind: "pythonImport".to_string(),
                    line: line_no,
                    imported_names: vec![alias],
                });
            }
        } else if let Some(rest) = trimmed.strip_prefix("from ")
            && let Some((module_part, names_part)) = rest.split_once(" import ")
        {
            let module = module_part.trim();
            if module.is_empty() {
                continue;
            }
            let cleaned_names = names_part
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')');
            let imported_names: Vec<String> = cleaned_names
                .split(',')
                .filter_map(|part| {
                    let item = part.trim();
                    if item.is_empty() {
                        return None;
                    }
                    let mut pieces = item.split_whitespace();
                    let name = pieces.next()?;
                    match (pieces.next(), pieces.next()) {
                        (Some("as"), Some(alias)) => Some(alias.to_string()),
                        _ => Some(name.to_string()),
                    }
                })
                .collect();
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: module.to_string(),
                kind: "pythonFromImport".to_string(),
                line: line_no,
                imported_names,
            });
        }
    }
    out
}

fn parse_rust_use_names(spec: &str) -> Vec<String> {
    let trimmed = spec.trim();
    if trimmed.ends_with("::*") || trimmed == "*" {
        return vec!["*".to_string()];
    }
    if let (Some(open), Some(close)) = (trimmed.find('{'), trimmed.rfind('}'))
        && close > open
    {
        return trimmed[open + 1..close]
            .split(',')
            .filter_map(|part| {
                let p = part.trim();
                if p.is_empty() || p == "self" {
                    return None;
                }
                let before_as = p.split(" as ").next().unwrap_or(p).trim();
                let last = before_as.rsplit("::").next().unwrap_or(before_as).trim();
                if last.is_empty() {
                    None
                } else {
                    Some(last.to_string())
                }
            })
            .collect();
    }
    let before_as = trimmed.split(" as ").next().unwrap_or(trimmed).trim();
    let last = before_as.rsplit("::").next().unwrap_or(before_as).trim();
    if last.is_empty() {
        Vec::new()
    } else {
        vec![last.to_string()]
    }
}

fn extract_css_imports(rel_path: &str, text: &str) -> Vec<ImportEdgeRecord> {
    static CSS_IMP_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(re) = CSS_IMP_RE.get_or_init(|| {
        Regex::new(r#"@(?:import|use|forward)\s+(?:url\(\s*)?['"](?P<spec>[^'"]+)['"]"#)
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if let Some(cap) = re.captures(line)
            && let Some(m) = cap.name("spec")
        {
            out.push(ImportEdgeRecord {
                source_path: rel_path.to_string(),
                specifier: m.as_str().to_string(),
                kind: "cssImport".to_string(),
                line: u32::try_from(idx + 1).unwrap_or(u32::MAX),
                imported_names: Vec::new(),
            });
        }
    }
    out
}

fn byte_offset_to_line(text: &str, byte_offset: usize) -> u32 {
    let end = byte_offset.min(text.len());
    let newlines = text.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count();
    u32::try_from(newlines + 1).unwrap_or(u32::MAX)
}
