use crate::models::{CssVariableRecord, ImportEdgeRecord, IndexedSymbol};
use dc_core::{DcError, DcErrorCode, DcResult};
use ignore::WalkBuilder;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Maximum file size indexed by default (2 MiB).
pub const DEFAULT_MAX_INDEX_FILE_BYTES: u64 = 2 * 1024 * 1024;

const IGNORED_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".angular",
    ".cache",
    "coverage",
];

/// Normalizes a workspace-relative path to forward-slash separators without leading `./` or `/`.
pub fn normalize_rel_path(rel: &str) -> String {
    let replaced = rel.replace('\\', "/");
    let mut trimmed = replaced.as_str();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    while let Some(rest) = trimmed.strip_prefix('/') {
        trimmed = rest;
    }
    trimmed.to_string()
}

/// Converts an absolute file path inside `workspace_root` into a normalized relative path.
pub fn to_rel_path(workspace_root: &Path, abs_path: &Path) -> Option<String> {
    let rel = abs_path.strip_prefix(workspace_root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        if !s.is_empty() && s != "." {
            parts.push(s.into_owned());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// Detects a canonical language identifier from a file path or extension.
pub fn detect_language(rel_path: &str) -> &'static str {
    let lower = rel_path.to_ascii_lowercase();
    let path = Path::new(&lower);
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if name == "dockerfile"
            || name.starts_with("dockerfile.")
            || name == "containerfile"
            || name.starts_with("containerfile.")
        {
            return "dockerfile";
        }
        if matches!(name, "gemfile" | "rakefile" | "guardfile" | "vagrantfile") {
            return "ruby";
        }
        if matches!(name, "go.mod" | "go.work") {
            return "go";
        }
        if name == "package.swift" {
            return "swift";
        }
        if name == "build.zig" || name == "build.zig.zon" {
            return "zig";
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match ext {
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "rs" => "rust",
        "java" => "java",
        "sql" | "ddl" | "dml" => "sql",
        "css" => "css",
        "scss" | "sass" | "less" => "scss",
        "html" | "htm" => "html",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" | "svg" => "xml",
        "md" | "markdown" | "mdx" => "markdown",
        "sh" | "bash" | "zsh" | "ksh" => "bash",
        "py" | "pyi" | "pyw" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" | "csx" => "csharp",
        "php" | "phtml" => "php",
        "rb" | "rake" | "gemspec" => "ruby",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "dockerfile" | "containerfile" => "dockerfile",
        "vue" => "vue",
        "svelte" => "svelte",
        "graphql" | "gql" => "graphql",
        "lua" => "lua",
        "zig" | "zon" => "zig",
        "tf" | "tfvars" | "hcl" => "hcl",
        "proto" => "protobuf",
        _ => "text",
    }
}

/// Returns `true` if the byte slice appears to be binary (contains NUL bytes or invalid UTF-8).
pub fn is_binary_bytes(bytes: &[u8]) -> bool {
    let probe_len = bytes.len().min(8192);
    if bytes[..probe_len].contains(&0) {
        return true;
    }
    std::str::from_utf8(bytes).is_err()
}

/// Computes a lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Counts lines in `text` (0 for empty string).
pub fn count_lines(text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    let newlines = text.bytes().filter(|&b| b == b'\n').count();
    let total = if text.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    };
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// Walks `workspace_root` respecting `.gitignore` and skipping common build/VCS directories.
pub fn walk_workspace_paths(workspace_root: &Path) -> DcResult<Vec<(String, PathBuf)>> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            workspace_root,
        ));
    }

    let mut builder = WalkBuilder::new(workspace_root);
    builder
        .standard_filters(true)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .require_git(false)
        .hidden(true)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir())
                && let Some(name) = entry.file_name().to_str()
                && IGNORED_DIR_NAMES.contains(&name)
            {
                return false;
            }
            true
        });

    let mut results = Vec::new();
    for entry_res in builder.build() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if let Some(rel) = to_rel_path(workspace_root, &path) {
            results.push((rel, path));
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(results)
}

/// Collects readable, non-binary workspace text files as `(rel_path, content)` pairs.
pub fn collect_workspace_text_files(workspace_root: &Path) -> DcResult<Vec<(String, String)>> {
    let entries = walk_workspace_paths(workspace_root)?;
    let mut out = Vec::with_capacity(entries.len());
    for (rel, abs) in entries {
        let Ok(meta) = std::fs::metadata(&abs) else {
            continue;
        };
        if meta.len() > DEFAULT_MAX_INDEX_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&abs) else {
            continue;
        };
        if is_binary_bytes(&bytes) {
            continue;
        }
        if let Ok(text) = String::from_utf8(bytes) {
            out.push((rel, text));
        }
    }
    Ok(out)
}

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

/// Extracts CSS custom property (`--name: value;`) declarations from CSS/SCSS files.
pub fn extract_css_variables(rel_path: &str, language: &str, text: &str) -> Vec<CssVariableRecord> {
    if language != "css" && language != "scss" {
        return Vec::new();
    }
    static CSS_VAR_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(var_re) = CSS_VAR_RE.get_or_init(|| Regex::new(r"(--[A-Za-z0-9_-]+)\s*:\s*([^;{}]+)"))
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut in_block_comment = false;
    let mut selector_stack: Vec<String> = Vec::new();
    let mut pending_selector = String::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let cleaned = strip_css_comments_line(raw_line, &mut in_block_comment);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(cap) = var_re.captures(trimmed) {
            let name = cap.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let value = cap
                .get(2)
                .map(|m| m.as_str().trim())
                .unwrap_or("")
                .to_string();
            if !name.is_empty() && !value.is_empty() {
                let selector = selector_stack.last().cloned().filter(|s| !s.is_empty());
                out.push(CssVariableRecord {
                    name,
                    value,
                    rel_path: rel_path.to_string(),
                    line: line_no,
                    selector,
                });
            }
        }

        for ch in trimmed.chars() {
            match ch {
                '{' => {
                    let sel = pending_selector.trim().to_string();
                    selector_stack.push(sel);
                    pending_selector.clear();
                }
                '}' => {
                    selector_stack.pop();
                    pending_selector.clear();
                }
                ';' => {
                    pending_selector.clear();
                }
                _ => {
                    pending_selector.push(ch);
                }
            }
        }
        if !pending_selector.is_empty() {
            pending_selector.push(' ');
        }
    }

    out
}

fn strip_css_comments_line(line: &str, in_block_comment: &mut bool) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);
    while i < len {
        if *in_block_comment {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
        } else if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        } else {
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    out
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

pub(crate) fn strip_c_style_comments_line(
    line: &str,
    in_block_comment: &mut bool,
    is_rust: bool,
) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);
    let mut quote: Option<u8> = None;

    while i < len {
        if *in_block_comment {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == b'\\' && i + 1 < len {
                out.push(bytes[i] as char);
                if let Some(ch) = line[i + 1..].chars().next() {
                    out.push(ch);
                    i += 1 + ch.len_utf8();
                } else {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if is_rust {
            if bytes[i] == b'"' {
                quote = Some(b'"');
            } else if bytes[i] == b'\''
                && let Some(char_lit_end) = rust_char_literal_end(bytes, i)
            {
                out.push_str(&line[i..char_lit_end]);
                i = char_lit_end;
                continue;
            }
        } else if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            quote = Some(bytes[i]);
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// If `bytes[start]` is `'` and starts a Rust char literal (not a lifetime), returns the byte index after the closing `'`.
pub(crate) fn rust_char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 2 >= len || bytes[start] != b'\'' {
        return None;
    }
    if bytes[start + 1] == b'\\' {
        let mut j = start + 2;
        while j < len && j <= start + 12 {
            if bytes[j] == b'\'' && j > start + 2 {
                return Some(j + 1);
            }
            if bytes[j] == b'\n' || bytes[j] == b'\r' {
                return None;
            }
            j += 1;
        }
        return None;
    }
    let j = start + 1;
    if bytes[j] != b'\'' && bytes[j] != b'\n' && bytes[j] != b'\r' {
        let char_len = if bytes[j] < 0x80 {
            1
        } else if bytes[j] & 0xE0 == 0xC0 {
            2
        } else if bytes[j] & 0xF0 == 0xE0 {
            3
        } else {
            4
        };
        let end = j + char_len;
        if end < len && bytes[end] == b'\'' {
            return Some(end + 1);
        }
    }
    None
}

pub(crate) fn strip_c_style_comments_preserve_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_block = false;
    for (idx, line) in text.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&strip_c_style_comments_line(line, &mut in_block, false));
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

pub(crate) fn count_brace_delta(code_without_comments: &str, is_rust: bool) -> i32 {
    let bytes = code_without_comments.as_bytes();
    let mut delta: i32 = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if is_rust && b == b'\'' {
            if let Some(end) = rust_char_literal_end(bytes, i) {
                i = end;
                continue;
            }
        } else {
            match b {
                b'"' => quote = Some(b),
                b'\'' | b'`' if !is_rust => quote = Some(b),
                b'{' => delta += 1,
                b'}' => delta -= 1,
                _ => {}
            }
        }
        i += 1;
    }
    delta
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
