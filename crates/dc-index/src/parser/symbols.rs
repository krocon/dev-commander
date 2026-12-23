use super::comments::{count_brace_delta, strip_c_style_comments_line};
use crate::models::IndexedSymbol;
use regex::Regex;
use std::sync::OnceLock;

/// Extracts top-level and class/impl symbols from a source file.
pub fn extract_symbols(rel_path: &str, language: &str, text: &str) -> Vec<IndexedSymbol> {
    if let Some(ast_symbols) =
        crate::ts_symbols::extract_symbols_treesitter(rel_path, language, text)
        && !ast_symbols.is_empty()
    {
        return ast_symbols;
    }
    match language {
        "typescript" | "javascript" => extract_ts_js_symbols(rel_path, text),
        "rust" => extract_rust_symbols(rel_path, text),
        "sql" => extract_sql_symbols(rel_path, text),
        _ => Vec::new(),
    }
}

fn extract_ts_js_symbols(rel_path: &str, text: &str) -> Vec<IndexedSymbol> {
    static DECL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static CONST_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    let Ok(decl_re) = DECL_RE.get_or_init(|| {
        Regex::new(
            r"^(?P<export>export\s+(?:default\s+)?)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(?P<kind>class|interface|type|enum|function)\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)",
        )
    }) else {
        return Vec::new();
    };
    let Ok(const_re) = CONST_RE.get_or_init(|| {
        Regex::new(
            r"^(?P<export>export\s+)?(?P<kind>const|let|var)\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\b",
        )
    }) else {
        return Vec::new();
    };

    let mut symbols = Vec::new();
    let mut in_block_comment = false;
    let mut brace_depth: i32 = 0;
    let mut current_class: Option<(String, i32)> = None;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, false);
        let trimmed = code.trim();
        let indent_col = raw_line
            .find(|c: char| !c.is_whitespace())
            .map(|c| u32::try_from(c + 1).unwrap_or(1))
            .unwrap_or(1);

        if !trimmed.is_empty() {
            if let Some(cap) = decl_re.captures(trimmed) {
                let exported = cap.name("export").is_some();
                let kind = cap.name("kind").map(|m| m.as_str()).unwrap_or("function");
                let name = cap.name("name").map(|m| m.as_str()).unwrap_or("");
                if !name.is_empty() {
                    if kind == "class" || kind == "interface" {
                        current_class = Some((name.to_string(), brace_depth));
                    }
                    symbols.push(IndexedSymbol {
                        rel_path: rel_path.to_string(),
                        name: name.to_string(),
                        kind: kind.to_string(),
                        container: None,
                        signature: truncate_signature(trimmed),
                        line: line_no,
                        column: indent_col,
                        exported,
                    });
                }
            } else if brace_depth == 0
                && let Some(cap) = const_re.captures(trimmed)
            {
                let exported = cap.name("export").is_some();
                let name = cap.name("name").map(|m| m.as_str()).unwrap_or("");
                let kind = if trimmed.contains("=>") {
                    "function"
                } else {
                    "const"
                };
                if !name.is_empty() && (exported || kind == "function") {
                    symbols.push(IndexedSymbol {
                        rel_path: rel_path.to_string(),
                        name: name.to_string(),
                        kind: kind.to_string(),
                        container: None,
                        signature: truncate_signature(trimmed),
                        line: line_no,
                        column: indent_col,
                        exported,
                    });
                }
            } else if let Some((ref cls_name, cls_depth)) = current_class
                && brace_depth == cls_depth + 1
                && let Some(method_name) = extract_ts_method_name(trimmed)
            {
                symbols.push(IndexedSymbol {
                    rel_path: rel_path.to_string(),
                    name: method_name,
                    kind: "method".to_string(),
                    container: Some(cls_name.clone()),
                    signature: truncate_signature(trimmed),
                    line: line_no,
                    column: indent_col,
                    exported: false,
                });
            }
        }

        brace_depth += count_brace_delta(&code, false);
        if brace_depth < 0 {
            brace_depth = 0;
        }
        if let Some((_, cls_depth)) = current_class
            && brace_depth <= cls_depth
        {
            current_class = None;
        }
    }

    symbols
}

fn extract_ts_method_name(trimmed: &str) -> Option<String> {
    static METHOD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let re = METHOD_RE
        .get_or_init(|| {
            Regex::new(
                r"^(?:(?:public|private|protected|readonly|static|override|async|get|set)\s+)*(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\(",
            )
        })
        .as_ref()
        .ok()?;
    let cap = re.captures(trimmed)?;
    let name = cap.name("name")?.as_str();
    if matches!(
        name,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "super" | "new"
    ) {
        return None;
    }
    if trimmed.contains('{') || trimmed.ends_with(';') {
        Some(name.to_string())
    } else {
        None
    }
}

fn extract_rust_symbols(rel_path: &str, text: &str) -> Vec<IndexedSymbol> {
    static RS_DECL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_IMPL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    let Ok(decl_re) = RS_DECL_RE.get_or_init(|| {
        Regex::new(
            r"^(?P<vis>pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\S+\s+)?(?P<kind>fn|struct|enum|trait|type|const|static|mod)\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)",
        )
    }) else {
        return Vec::new();
    };
    let Ok(impl_re) = RS_IMPL_RE.get_or_init(|| {
        Regex::new(
            r"^(?:unsafe\s+)?impl(?:<[^>]*>)?\s+(?:[A-Za-z0-9_:<>,\s]+\s+for\s+)?(?P<target>[A-Za-z_][A-Za-z0-9_]*)",
        )
    }) else {
        return Vec::new();
    };

    let mut symbols = Vec::new();
    let mut in_block_comment = false;
    let mut brace_depth: i32 = 0;
    let mut current_impl: Option<(String, i32)> = None;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, true);
        let trimmed = code.trim();
        let indent_col = raw_line
            .find(|c: char| !c.is_whitespace())
            .map(|c| u32::try_from(c + 1).unwrap_or(1))
            .unwrap_or(1);

        if !trimmed.is_empty() {
            if brace_depth == 0
                && let Some(cap) = impl_re.captures(trimmed)
                && let Some(target) = cap.name("target")
            {
                current_impl = Some((target.as_str().to_string(), brace_depth));
            } else if let Some(cap) = decl_re.captures(trimmed) {
                let vis = cap.name("vis").map(|m| m.as_str()).unwrap_or("");
                let exported = vis.starts_with("pub")
                    && !vis.contains("pub(crate)")
                    && !vis.contains("pub(super)");
                let raw_kind = cap.name("kind").map(|m| m.as_str()).unwrap_or("fn");
                let name = cap.name("name").map(|m| m.as_str()).unwrap_or("");
                if !name.is_empty() {
                    let container = current_impl
                        .as_ref()
                        .filter(|(_, d)| brace_depth == *d + 1)
                        .map(|(n, _)| n.clone());
                    let kind = match (raw_kind, container.is_some()) {
                        ("fn", true) => "method",
                        ("fn", false) => "function",
                        (other, _) => other,
                    };
                    symbols.push(IndexedSymbol {
                        rel_path: rel_path.to_string(),
                        name: name.to_string(),
                        kind: kind.to_string(),
                        container,
                        signature: truncate_signature(trimmed),
                        line: line_no,
                        column: indent_col,
                        exported,
                    });
                }
            }
        }

        brace_depth += count_brace_delta(&code, true);
        if brace_depth < 0 {
            brace_depth = 0;
        }
        if let Some((_, impl_depth)) = current_impl
            && brace_depth <= impl_depth
        {
            current_impl = None;
        }
    }

    symbols
}

fn extract_sql_symbols(rel_path: &str, text: &str) -> Vec<IndexedSymbol> {
    static SQL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(sql_re) = SQL_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^CREATE\s+(?:OR\s+REPLACE\s+)?(?:TEMP(?:ORARY)?\s+)?(?P<kind>TABLE|VIEW|FUNCTION|PROCEDURE|INDEX|TRIGGER)\s+(?:IF\s+NOT\s+EXISTS\s+)?(?P<name>[A-Za-z_][A-Za-z0-9_.\x22`]*)",
        )
    }) else {
        return Vec::new();
    };

    let mut symbols = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("--") {
            continue;
        }
        if let Some(cap) = sql_re.captures(trimmed) {
            let kind = cap
                .name("kind")
                .map(|m| m.as_str().to_ascii_lowercase())
                .unwrap_or_else(|| "table".to_string());
            let name = cap
                .name("name")
                .map(|m| m.as_str().trim_matches(|c| c == '"' || c == '`'))
                .unwrap_or("");
            if !name.is_empty() {
                symbols.push(IndexedSymbol {
                    rel_path: rel_path.to_string(),
                    name: name.to_string(),
                    kind,
                    container: None,
                    signature: truncate_signature(trimmed),
                    line: u32::try_from(idx + 1).unwrap_or(u32::MAX),
                    column: 1,
                    exported: true,
                });
            }
        }
    }
    symbols
}

fn truncate_signature(trimmed: &str) -> String {
    let compact: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= 140 {
        compact
    } else {
        let mut s: String = compact.chars().take(137).collect();
        s.push_str("...");
        s
    }
}
