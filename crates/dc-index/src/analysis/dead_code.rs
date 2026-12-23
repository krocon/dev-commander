use crate::models::{DeadCodeIssue, DeadCodeIssueKind};
use crate::parser::{
    count_brace_delta, detect_language, extract_imports, extract_symbols, normalize_rel_path,
    strip_c_style_comments_line,
};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Detects unreachable statements, unused exports, orphan files, and unused `package.json` dependencies.
pub fn detect_dead_code(
    files: &[(String, String)],
    package_json: Option<&str>,
) -> Vec<DeadCodeIssue> {
    let normalized_files: Vec<(String, String, &'static str)> = files
        .iter()
        .map(|(p, text)| {
            let norm = normalize_rel_path(p);
            let lang = detect_language(&norm);
            (norm, text.clone(), lang)
        })
        .collect();

    let mut issues = Vec::new();

    // 1. Unreachable code after terminating statements.
    for (rel_path, text, lang) in &normalized_files {
        if matches!(*lang, "typescript" | "javascript" | "rust") {
            detect_unreachable_in_file(rel_path, text, *lang == "rust", &mut issues);
        }
    }

    // Build shared symbol/import/reference indices across all files.
    let file_path_set: HashSet<String> =
        normalized_files.iter().map(|(p, _, _)| p.clone()).collect();
    let mut incoming_refs: HashMap<String, usize> = HashMap::new();
    let mut wildcard_imported_files: HashSet<String> = HashSet::new();
    let mut imported_packages: HashSet<String> = HashSet::new();
    let mut file_identifiers: HashMap<String, HashSet<String>> = HashMap::new();
    let mut html_contents = String::new();

    let ts_aliases = extract_tsconfig_aliases_from_files(&normalized_files);

    for (rel_path, text, lang) in &normalized_files {
        if *lang == "html" {
            html_contents.push_str(text);
            html_contents.push('\n');
        }
        file_identifiers.insert(rel_path.clone(), collect_identifier_set(text));

        let imports = extract_imports(rel_path, lang, text);
        for imp in &imports {
            if let Some(pkg) = extract_npm_package_name(&imp.specifier) {
                imported_packages.insert(pkg);
            }
            let target =
                resolve_internal_import(rel_path, &imp.specifier, &imp.kind, &file_path_set)
                    .or_else(|| {
                        resolve_tsconfig_alias_import(&imp.specifier, &ts_aliases, &file_path_set)
                    });
            if let Some(target) = target {
                *incoming_refs.entry(target.clone()).or_insert(0) += 1;
                if imp.imported_names.iter().any(|n| n == "*") {
                    wildcard_imported_files.insert(target);
                }
            }
        }

        // Track Angular templateUrl/styleUrl references so companion files aren't marked orphan.
        for linked in extract_angular_asset_refs(rel_path, text, &file_path_set) {
            *incoming_refs.entry(linked).or_insert(0) += 1;
        }
    }

    // 2. Unused exports (excluding entry points & test files).
    for (rel_path, text, lang) in &normalized_files {
        if !matches!(*lang, "typescript" | "javascript" | "rust") {
            continue;
        }
        if is_entry_or_test_file(rel_path) {
            continue;
        }
        if wildcard_imported_files.contains(rel_path) {
            continue;
        }

        let symbols = extract_symbols(rel_path, lang, text);
        let selectors = extract_component_selectors(text);

        for sym in symbols.into_iter().filter(|s| s.exported) {
            let referenced_elsewhere = file_identifiers
                .iter()
                .any(|(other_path, idents)| other_path != rel_path && idents.contains(&sym.name));

            let used_in_template = selectors.iter().any(|sel| html_contents.contains(sel));
            if !referenced_elsewhere && !used_in_template {
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnusedExport,
                    rel_path: rel_path.clone(),
                    symbol: Some(sym.name.clone()),
                    line: sym.line,
                    message: format!(
                        "Exported {} `{}` is never referenced outside `{}`",
                        sym.kind, sym.name, rel_path
                    ),
                    confidence: 0.85,
                });
            }
        }
    }

    // 3. Orphan files (non-entry source files with zero incoming imports).
    for (rel_path, _, lang) in &normalized_files {
        if !matches!(*lang, "typescript" | "javascript" | "rust") {
            continue;
        }
        if is_entry_or_test_file(rel_path) {
            continue;
        }
        if incoming_refs.get(rel_path).copied().unwrap_or(0) == 0 {
            issues.push(DeadCodeIssue {
                kind: DeadCodeIssueKind::OrphanFile,
                rel_path: rel_path.clone(),
                symbol: None,
                line: 1,
                message: format!("File `{rel_path}` has no incoming imports in the workspace"),
                confidence: 0.8,
            });
        }
    }

    // 4. Unused runtime dependencies from `package.json`.
    if let Some(pkg_raw) = package_json
        && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(pkg_raw)
        && let Some(deps) = parsed.get("dependencies").and_then(|v| v.as_object())
    {
        let mut dep_names: Vec<&String> = deps.keys().collect();
        dep_names.sort();
        for dep in dep_names {
            if !imported_packages.contains(dep.as_str()) {
                let line = find_json_key_line(pkg_raw, dep);
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnusedDependency,
                    rel_path: "package.json".to_string(),
                    symbol: Some(dep.clone()),
                    line,
                    message: format!(
                        "Dependency `{dep}` listed in package.json is not imported by any source file"
                    ),
                    confidence: 0.75,
                });
            }
        }
    }

    issues.sort_by(|a, b| {
        a.rel_path
            .cmp(&b.rel_path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    issues
}

fn detect_unreachable_in_file(
    rel_path: &str,
    text: &str,
    is_rust: bool,
    issues: &mut Vec<DeadCodeIssue>,
) {
    let mut in_block_comment = false;
    // Stack indexed by brace depth: `true` if an unconditional terminator already executed in this block.
    let mut terminated_stack: Vec<bool> = vec![false];
    let mut reported_at_depth: Vec<bool> = vec![false];

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, is_rust);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Handle leading closing braces before checking current statement.
        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        for _ in 0..leading_closes {
            if terminated_stack.len() > 1 {
                terminated_stack.pop();
                reported_at_depth.pop();
            }
        }

        let after_closes = trimmed.trim_start_matches('}').trim();
        let cur_depth = terminated_stack.len() - 1;

        if !after_closes.is_empty() && cur_depth > 0 {
            let resets_flow = after_closes.starts_with("case ")
                || after_closes.starts_with("default:")
                || after_closes.starts_with("else")
                || after_closes.starts_with("catch")
                || after_closes.starts_with("finally")
                || after_closes.starts_with(");")
                || after_closes.starts_with("),")
                || after_closes == ";";

            if resets_flow {
                terminated_stack[cur_depth] = false;
                reported_at_depth[cur_depth] = false;
            } else if terminated_stack[cur_depth]
                && !reported_at_depth[cur_depth]
                && !is_non_executable_item(after_closes, is_rust)
            {
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnreachableCode,
                    rel_path: rel_path.to_string(),
                    symbol: None,
                    line: line_no,
                    message: format!("Unreachable statement detected at `{rel_path}:{line_no}`"),
                    confidence: 0.9,
                });
                reported_at_depth[cur_depth] = true;
            } else if is_unconditional_terminator(after_closes, is_rust) {
                terminated_stack[cur_depth] = true;
            }
        }

        // Apply net brace changes for the remainder of the line.
        let delta = count_brace_delta(after_closes, is_rust);
        if delta > 0 {
            for _ in 0..delta {
                terminated_stack.push(false);
                reported_at_depth.push(false);
            }
        } else if delta < 0 {
            for _ in 0..(-delta) {
                if terminated_stack.len() > 1 {
                    terminated_stack.pop();
                    reported_at_depth.pop();
                }
            }
        }
    }
}

fn is_non_executable_item(stmt: &str, is_rust: bool) -> bool {
    if stmt.starts_with("#[") || stmt.starts_with('@') {
        return true;
    }
    if is_rust {
        stmt.starts_with("fn ")
            || stmt.starts_with("pub ")
            || stmt.starts_with("struct ")
            || stmt.starts_with("enum ")
            || stmt.starts_with("trait ")
            || stmt.starts_with("impl ")
            || stmt.starts_with("type ")
            || stmt.starts_with("const ")
            || stmt.starts_with("static ")
            || stmt.starts_with("use ")
            || stmt.starts_with("mod ")
    } else {
        stmt.starts_with("function ")
            || stmt.starts_with("async function ")
            || stmt.starts_with("type ")
            || stmt.starts_with("interface ")
    }
}

fn is_unconditional_terminator(stmt: &str, is_rust: bool) -> bool {
    // Ignore guarded single-line branches like `if (x) return;` or match arms `Foo => return,`.
    if stmt.contains("=>")
        || stmt.starts_with("if ")
        || stmt.starts_with("if(")
        || stmt.starts_with("else ")
        || stmt.starts_with("while ")
        || stmt.starts_with("for ")
        || stmt.contains('{')
    {
        return false;
    }
    let ends_stmt = stmt.ends_with(';');
    if !ends_stmt {
        return false;
    }
    if stmt == "return;"
        || stmt.starts_with("return ")
        || stmt.starts_with("return(")
        || stmt == "break;"
        || stmt.starts_with("break ")
        || stmt == "continue;"
        || stmt.starts_with("continue ")
    {
        return true;
    }
    if is_rust {
        stmt.starts_with("panic!(")
            || stmt.starts_with("unreachable!(")
            || stmt.starts_with("std::process::exit(")
    } else {
        stmt.starts_with("throw ") || stmt.starts_with("throw(")
    }
}

fn extract_tsconfig_aliases_from_files(
    files: &[(String, String, &str)],
) -> Vec<(String, Vec<String>)> {
    let mut mappings = Vec::new();
    for (rel_path, text, _) in files {
        if !rel_path.ends_with("tsconfig.json") && !rel_path.ends_with("tsconfig.base.json") {
            continue;
        }
        let stripped = dc_core::strip_jsonc(text);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&stripped) else {
            continue;
        };
        let Some(opts) = val.get("compilerOptions") else {
            continue;
        };
        let base_url = opts
            .get("baseUrl")
            .and_then(serde_json::Value::as_str)
            .map(normalize_rel_path)
            .filter(|s| s != ".")
            .unwrap_or_default();
        if let Some(paths_obj) = opts.get("paths").and_then(serde_json::Value::as_object) {
            for (alias, targets_val) in paths_obj {
                if let Some(arr) = targets_val.as_array() {
                    let targets: Vec<String> = arr
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|t| {
                            let norm = normalize_rel_path(t);
                            if base_url.is_empty() {
                                norm
                            } else {
                                format!("{base_url}/{norm}")
                            }
                        })
                        .collect();
                    if !targets.is_empty() {
                        mappings.push((alias.clone(), targets));
                    }
                }
            }
        }
    }
    mappings
}

fn resolve_tsconfig_alias_import(
    specifier: &str,
    aliases: &[(String, Vec<String>)],
    all_files: &HashSet<String>,
) -> Option<String> {
    for (pattern, targets) in aliases {
        let matched = if let Some((prefix, suffix)) = pattern.split_once('*') {
            specifier
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(suffix))
        } else if pattern == specifier {
            Some("")
        } else {
            None
        };
        if let Some(wildcard) = matched {
            for target_pat in targets {
                let substituted = normalize_rel_path(&target_pat.replace('*', wildcard));
                for cand in [
                    substituted.clone(),
                    format!("{substituted}.ts"),
                    format!("{substituted}.tsx"),
                    format!("{substituted}.js"),
                    format!("{substituted}/index.ts"),
                    format!("{substituted}/index.js"),
                ] {
                    if all_files.contains(&cand) {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

/// Extracts identifier tokens strictly from code, skipping line/block comments and string/template
/// literals so comments or strings cannot mask unused exported symbols.
fn collect_identifier_set(text: &str) -> HashSet<String> {
    let mut idents = HashSet::new();
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        // Line comment `// ...`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // Rust raw string literal `r#"..."#`
        if b == b'r' && i + 1 < len && (bytes[i + 1] == b'#' || bytes[i + 1] == b'"') {
            let mut hashes = 0usize;
            let mut j = i + 1;
            while j < len && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < len && bytes[j] == b'"' {
                i = j + 1;
                while i < len {
                    if bytes[i] == b'"' {
                        let mut closing = 0usize;
                        while closing < hashes
                            && i + 1 + closing < len
                            && bytes[i + 1 + closing] == b'#'
                        {
                            closing += 1;
                        }
                        if closing == hashes {
                            i += 1 + hashes;
                            break;
                        }
                    }
                    i += 1;
                }
                continue;
            }
        }
        // Quoted string / template literal (`"`, `'`, `` ` ``)
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..i]) {
                idents.insert(word.to_string());
            }
        } else {
            i += 1;
        }
    }
    idents
}

fn is_entry_or_test_file(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if matches!(
        file_name,
        "main.ts"
            | "main.tsx"
            | "main.js"
            | "main.jsx"
            | "index.ts"
            | "index.tsx"
            | "index.js"
            | "index.jsx"
            | "public-api.ts"
            | "lib.rs"
            | "main.rs"
            | "mod.rs"
            | "build.rs"
    ) {
        return true;
    }
    if file_name.contains(".spec.")
        || file_name.contains(".test.")
        || file_name.contains(".config.")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_tests.rs")
    {
        return true;
    }
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.starts_with("e2e/")
        || lower.contains("/e2e/")
        || lower.contains("/benches/")
}

fn extract_npm_package_name(specifier: &str) -> Option<String> {
    let spec = specifier.trim();
    if spec.is_empty()
        || spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with("node:")
        || spec.starts_with("crate::")
        || spec.starts_with("super::")
        || spec.starts_with("self::")
        || spec.contains("::")
    {
        return None;
    }
    if let Some(rest) = spec.strip_prefix('@') {
        let mut parts = rest.split('/');
        let scope = parts.next()?;
        let pkg = parts.next()?;
        if scope.is_empty() || pkg.is_empty() {
            return None;
        }
        return Some(format!("@{scope}/{pkg}"));
    }
    let root = spec.split('/').next()?;
    if root.is_empty() {
        None
    } else {
        Some(root.to_string())
    }
}

fn resolve_internal_import(
    source_path: &str,
    specifier: &str,
    kind: &str,
    all_files: &HashSet<String>,
) -> Option<String> {
    if kind == "rustMod" {
        let dir = parent_dir(source_path);
        let candidates = [
            join_rel(dir, &format!("{specifier}.rs")),
            join_rel(dir, &format!("{specifier}/mod.rs")),
        ];
        return candidates.into_iter().find(|c| all_files.contains(c));
    }

    if kind == "rustUse" {
        let crate_src = rust_crate_src_prefix(source_path);
        if let Some(rest) = specifier.strip_prefix("crate::") {
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                let candidates = [
                    join_rel(crate_src, &format!("{first}.rs")),
                    join_rel(crate_src, &format!("{first}/mod.rs")),
                ];
                return candidates.into_iter().find(|c| all_files.contains(c));
            }
        } else if let Some(rest) = specifier.strip_prefix("super::") {
            let dir = parent_dir(source_path);
            let parent = parent_dir(dir);
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                let candidates = [
                    join_rel(dir, &format!("{first}.rs")),
                    join_rel(parent, &format!("{first}.rs")),
                    join_rel(parent, &format!("{first}/mod.rs")),
                ];
                return candidates.into_iter().find(|c| all_files.contains(c));
            }
        }
        return None;
    }

    if specifier.starts_with('.') {
        let dir = parent_dir(source_path);
        let base = resolve_relative_posix(dir, specifier);
        let mut candidates = vec![
            base.clone(),
            format!("{base}.ts"),
            format!("{base}.tsx"),
            format!("{base}.mts"),
            format!("{base}.js"),
            format!("{base}.jsx"),
            format!("{base}.mjs"),
            format!("{base}/index.ts"),
            format!("{base}/index.tsx"),
            format!("{base}/index.js"),
        ];
        if let Some(stem) = base.strip_suffix(".js") {
            candidates.push(format!("{stem}.ts"));
            candidates.push(format!("{stem}.tsx"));
        }
        return candidates.into_iter().find(|c| all_files.contains(c));
    }

    None
}

fn extract_angular_asset_refs(
    source_path: &str,
    text: &str,
    all_files: &HashSet<String>,
) -> Vec<String> {
    static ASSET_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(re) = ASSET_RE
        .get_or_init(|| Regex::new(r#"(?:templateUrl|styleUrl)\s*:\s*['"](?P<path>[^'"]+)['"]"#))
    else {
        return Vec::new();
    };
    let dir = parent_dir(source_path);
    let mut out = Vec::new();
    for cap in re.captures_iter(text) {
        if let Some(m) = cap.name("path") {
            let resolved = resolve_relative_posix(dir, m.as_str());
            if all_files.contains(&resolved) {
                out.push(resolved);
            }
        }
    }
    out
}

fn extract_component_selectors(text: &str) -> Vec<String> {
    static SEL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(re) =
        SEL_RE.get_or_init(|| Regex::new(r#"selector\s*:\s*['"](?P<sel>[A-Za-z0-9_-]+)['"]"#))
    else {
        return Vec::new();
    };
    re.captures_iter(text)
        .filter_map(|cap| cap.name("sel").map(|m| m.as_str().to_string()))
        .collect()
}

fn find_json_key_line(raw_json: &str, key: &str) -> u32 {
    let needle = format!("\"{key}\"");
    for (idx, line) in raw_json.lines().enumerate() {
        if line.contains(&needle) {
            return u32::try_from(idx + 1).unwrap_or(1);
        }
    }
    1
}

fn parent_dir(rel_path: &str) -> &str {
    match rel_path.rfind('/') {
        Some(idx) => &rel_path[..idx],
        None => "",
    }
}

fn join_rel(dir: &str, file: &str) -> String {
    if dir.is_empty() {
        file.to_string()
    } else {
        format!("{dir}/{file}")
    }
}

fn rust_crate_src_prefix(rel_path: &str) -> &str {
    if let Some(idx) = rel_path.find("/src/") {
        &rel_path[..idx + 4]
    } else if rel_path.starts_with("src/") {
        "src"
    } else {
        parent_dir(rel_path)
    }
}

fn resolve_relative_posix(base_dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}
