use crate::discovery::{is_js_ts_file, workspace_walker};
use crate::models::normalize_rel_path;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

fn strip_js_ts_extension(file_name: &str) -> Option<&str> {
    for ext in [".tsx", ".ts", ".mts", ".cts", ".jsx", ".js", ".mjs", ".cjs"] {
        if let Some(stem) = file_name.strip_suffix(ext) {
            return Some(stem);
        }
    }
    None
}

fn strip_test_suffix(stem: &str) -> Option<&str> {
    for suffix in [".spec", ".test", ".e2e", "_test", "_spec"] {
        if let Some(base) = stem.strip_suffix(suffix) {
            return Some(base);
        }
    }
    None
}

pub(super) fn matches_js_naming_convention(changed_rel: &str, test_rel: &str) -> bool {
    let changed_path = Path::new(changed_rel);
    let test_path = Path::new(test_rel);

    let Some(changed_name) = changed_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(test_name) = test_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };

    let Some(changed_stem) = strip_js_ts_extension(changed_name) else {
        return false;
    };
    // Skip if changed file itself is already a test file.
    if strip_test_suffix(changed_stem).is_some() {
        return false;
    }

    let Some(test_stem) = strip_js_ts_extension(test_name) else {
        return false;
    };
    let Some(test_base) = strip_test_suffix(test_stem) else {
        return false;
    };

    if changed_stem != test_base {
        return false;
    }

    let changed_dir = changed_path.parent().unwrap_or_else(|| Path::new(""));
    let test_dir = test_path.parent().unwrap_or_else(|| Path::new(""));

    // 1. Co-located: `src/foo.ts` -> `src/foo.spec.ts`
    if changed_dir == test_dir {
        return true;
    }

    // 2. Sibling `__tests__` or `tests` folder: `src/foo.ts` -> `src/__tests__/foo.spec.ts`
    if test_dir.parent() == Some(changed_dir)
        && matches!(
            test_dir.file_name().and_then(|n| n.to_str()),
            Some("__tests__" | "tests" | "test" | "spec")
        )
    {
        return true;
    }

    // 3. Mirrored `src/...` -> `tests/...` or `__tests__/...`
    let changed_dir_str = normalize_rel_path(&changed_dir.to_string_lossy());
    let test_dir_str = normalize_rel_path(&test_dir.to_string_lossy());
    if let Some(sub) = changed_dir_str
        .strip_prefix("src/")
        .or_else(|| (changed_dir_str == "src").then_some(""))
    {
        for root in ["tests", "test", "__tests__", "spec"] {
            let expected = if sub.is_empty() {
                root.to_string()
            } else {
                format!("{root}/{sub}")
            };
            if test_dir_str == expected || test_dir_str == root {
                return true;
            }
        }
    }

    false
}

/// Extracts ES/TS/CommonJS import and re-export specifiers from JS/TS source code.
pub fn extract_ts_js_imports(source: &str) -> Vec<String> {
    let mut specifiers: Vec<String> = Vec::new();
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        // Skip line comments
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Skip block comments
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // Skip standalone string literals not following import/from/require
        if bytes[i] == b'\'' || bytes[i] == b'"' || bytes[i] == b'`' {
            i = skip_quoted_literal(bytes, i);
            continue;
        }

        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            let preceded_by_ident_or_dot = start > 0
                && (bytes[start - 1].is_ascii_alphanumeric()
                    || bytes[start - 1] == b'_'
                    || bytes[start - 1] == b'.');
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if preceded_by_ident_or_dot {
                continue;
            }
            let kw = &source[start..i];
            if kw == "from" {
                let next = skip_ws(bytes, i);
                if let Some((spec, end_idx)) = read_string_literal(source, next) {
                    specifiers.push(spec);
                    i = end_idx;
                }
            } else if kw == "import" {
                let next = skip_ws(bytes, i);
                if next < len && (bytes[next] == b'\'' || bytes[next] == b'"') {
                    // Side-effect import: `import './setup';`
                    if let Some((spec, end_idx)) = read_string_literal(source, next) {
                        specifiers.push(spec);
                        i = end_idx;
                    }
                } else if next < len && bytes[next] == b'(' {
                    // Dynamic import: `import('./lazy')`
                    let arg = skip_ws(bytes, next + 1);
                    if let Some((spec, end_idx)) = read_string_literal(source, arg) {
                        specifiers.push(spec);
                        i = end_idx;
                    }
                }
            } else if kw == "require" {
                let next = skip_ws(bytes, i);
                if next < len && bytes[next] == b'(' {
                    let arg = skip_ws(bytes, next + 1);
                    if let Some((spec, end_idx)) = read_string_literal(source, arg) {
                        specifiers.push(spec);
                        i = end_idx;
                    }
                }
            }
            continue;
        }

        i += 1;
    }

    specifiers
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_quoted_literal(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn read_string_literal(source: &str, start: usize) -> Option<(String, usize)> {
    let bytes = source.as_bytes();
    if start >= bytes.len() {
        return None;
    }
    let quote = bytes[start];
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return Some((source[start + 1..i].to_string(), i + 1));
        }
        if bytes[i] == b'\n' {
            return None;
        }
        i += 1;
    }
    None
}

#[derive(Debug, Clone)]
struct TsPathAlias {
    pattern: String,
    targets: Vec<String>,
}

/// Incremental reverse-import graph supporting relative imports, workspace packages,
/// and `tsconfig.json` / `tsconfig.base.json` `compilerOptions.paths` + `baseUrl`.
#[derive(Debug, Clone)]
pub struct IncrementalImportGraph {
    workspace_root: PathBuf,
    js_files: HashSet<String>,
    pkg_entries: HashMap<String, String>,
    tsconfig_base_url: String,
    tsconfig_paths: Vec<TsPathAlias>,
    forward_edges: HashMap<String, Vec<String>>,
    reverse_edges: HashMap<String, Vec<String>>,
}

impl IncrementalImportGraph {
    /// Builds an initial import graph by scanning `workspace_root` once.
    pub fn build(workspace_root: &Path) -> Self {
        let mut js_files: HashSet<String> = HashSet::new();
        let mut pkg_entries: HashMap<String, String> = HashMap::new();
        let mut file_paths: Vec<(String, PathBuf)> = Vec::new();

        for entry in workspace_walker(workspace_root).build().flatten() {
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.path();
            let rel = path
                .strip_prefix(workspace_root)
                .map(|p| normalize_rel_path(&p.to_string_lossy()))
                .unwrap_or_default();
            if rel.is_empty() {
                continue;
            }

            if path.file_name().and_then(|n| n.to_str()) == Some("package.json") {
                if let Ok(content) = fs::read_to_string(path)
                    && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content)
                    && let Some(pkg_name) = val.get("name").and_then(serde_json::Value::as_str)
                {
                    let pkg_dir = path
                        .parent()
                        .and_then(|d| d.strip_prefix(workspace_root).ok())
                        .map(|p| normalize_rel_path(&p.to_string_lossy()))
                        .unwrap_or_default();
                    pkg_entries.insert(pkg_name.to_string(), pkg_dir);
                }
                continue;
            }

            if is_js_ts_file(path) {
                js_files.insert(rel.clone());
                file_paths.push((rel, path.to_path_buf()));
            }
        }

        let (tsconfig_base_url, tsconfig_paths) = load_tsconfig_paths(workspace_root);
        let mut graph = Self {
            workspace_root: workspace_root.to_path_buf(),
            js_files,
            pkg_entries,
            tsconfig_base_url,
            tsconfig_paths,
            forward_edges: HashMap::new(),
            reverse_edges: HashMap::new(),
        };

        for (rel_file, abs_path) in file_paths {
            graph.reindex_single_file(&rel_file, &abs_path);
        }

        graph
    }

    /// Incrementally refreshes forward and reverse import edges for only the modified `changed_rels`.
    pub fn update_files(&mut self, changed_rels: &[String]) {
        let mut reload_tsconfig = false;
        for rel in changed_rels {
            let norm = normalize_rel_path(rel);
            if norm.ends_with("tsconfig.json") || norm.ends_with("tsconfig.base.json") {
                reload_tsconfig = true;
            }
            let abs = self.workspace_root.join(&norm);
            if !is_js_ts_file(&abs) {
                continue;
            }
            if abs.is_file() {
                self.js_files.insert(norm.clone());
                self.reindex_single_file(&norm, &abs);
            } else {
                self.js_files.remove(&norm);
                self.remove_edges_for(&norm);
            }
        }
        if reload_tsconfig {
            let (base_url, paths) = load_tsconfig_paths(&self.workspace_root);
            self.tsconfig_base_url = base_url;
            self.tsconfig_paths = paths;
            let all_files: Vec<String> = self.js_files.iter().cloned().collect();
            for rel in all_files {
                let abs = self.workspace_root.join(&rel);
                self.reindex_single_file(&rel, &abs);
            }
        }
    }

    /// Returns the reverse dependency map (`imported_file -> Vec<importing_files>`).
    pub fn reverse_edges(&self) -> &HashMap<String, Vec<String>> {
        &self.reverse_edges
    }

    fn remove_edges_for(&mut self, importer_rel: &str) {
        if let Some(old_targets) = self.forward_edges.remove(importer_rel) {
            for target in old_targets {
                if let Some(importers) = self.reverse_edges.get_mut(&target) {
                    importers.retain(|entry| entry != importer_rel);
                    if importers.is_empty() {
                        self.reverse_edges.remove(&target);
                    }
                }
            }
        }
    }

    fn reindex_single_file(&mut self, rel_file: &str, abs_path: &Path) {
        self.remove_edges_for(rel_file);
        let Ok(content) = fs::read_to_string(abs_path) else {
            return;
        };
        let mut resolved_targets = Vec::new();
        for spec in extract_ts_js_imports(&content) {
            if let Some(target) = resolve_js_import_with_tsconfig(
                rel_file,
                &spec,
                &self.js_files,
                &self.pkg_entries,
                &self.tsconfig_base_url,
                &self.tsconfig_paths,
            ) && !resolved_targets.contains(&target)
            {
                resolved_targets.push(target);
            }
        }
        for target in &resolved_targets {
            self.reverse_edges
                .entry(target.clone())
                .or_default()
                .push(rel_file.to_string());
        }
        if !resolved_targets.is_empty() {
            self.forward_edges
                .insert(rel_file.to_string(), resolved_targets);
        }
    }
}

fn strip_jsonc_comments_and_trailing_commas(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            out.push(b as char);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    // Strip trailing commas before `}` or `]`.
    let mut cleaned = String::with_capacity(out.len());
    let chars: Vec<char> = out.chars().collect();
    let mut j = 0;
    in_str = false;
    escaped = false;
    while j < chars.len() {
        let ch = chars[j];
        if in_str {
            cleaned.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            cleaned.push(ch);
            j += 1;
            continue;
        }
        if ch == ',' {
            let mut k = j + 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && (chars[k] == '}' || chars[k] == ']') {
                j += 1;
                continue;
            }
        }
        cleaned.push(ch);
        j += 1;
    }
    cleaned
}

fn load_tsconfig_paths(workspace_root: &Path) -> (String, Vec<TsPathAlias>) {
    let mut base_url = String::new();
    let mut aliases = Vec::new();
    for name in ["tsconfig.base.json", "tsconfig.json"] {
        let path = workspace_root.join(name);
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let cleaned = strip_jsonc_comments_and_trailing_commas(&raw);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&cleaned) else {
            continue;
        };
        let Some(opts) = val.get("compilerOptions") else {
            continue;
        };
        if let Some(bu) = opts.get("baseUrl").and_then(serde_json::Value::as_str) {
            let norm = normalize_rel_path(bu.trim_start_matches("./"));
            if norm != "." {
                base_url = norm;
            }
        }
        if let Some(paths_obj) = opts.get("paths").and_then(serde_json::Value::as_object) {
            for (pattern, targets_val) in paths_obj {
                let targets: Vec<String> = targets_val
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(|s| normalize_rel_path(s.trim_start_matches("./")))
                            .collect()
                    })
                    .unwrap_or_default();
                if !targets.is_empty() {
                    aliases.push(TsPathAlias {
                        pattern: pattern.clone(),
                        targets,
                    });
                }
            }
        }
    }
    (base_url, aliases)
}

fn resolve_js_import_with_tsconfig(
    from_rel: &str,
    specifier: &str,
    known_files: &HashSet<String>,
    pkg_entries: &HashMap<String, String>,
    tsconfig_base_url: &str,
    tsconfig_paths: &[TsPathAlias],
) -> Option<String> {
    if specifier.starts_with("./") || specifier.starts_with("../") {
        let base_dir = Path::new(from_rel)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let joined = normalize_joined_path(base_dir, specifier)?;
        return match_js_candidate(&joined, known_files);
    }

    // Check `tsconfig.json` `compilerOptions.paths` aliases first (supports wildcard `*` and exact).
    for alias in tsconfig_paths {
        if let Some((prefix, suffix)) = alias.pattern.split_once('*') {
            if let Some(rest) = specifier.strip_prefix(prefix)
                && let Some(captured) = rest.strip_suffix(suffix)
            {
                for target_pat in &alias.targets {
                    let expanded = target_pat.replace('*', captured);
                    let joined = if tsconfig_base_url.is_empty() {
                        normalize_rel_path(&expanded)
                    } else {
                        normalize_rel_path(&format!("{tsconfig_base_url}/{expanded}"))
                    };
                    if let Some(found) = match_js_candidate(&joined, known_files) {
                        return Some(found);
                    }
                }
            }
        } else if specifier == alias.pattern {
            for target in &alias.targets {
                let joined = if tsconfig_base_url.is_empty() {
                    normalize_rel_path(target)
                } else {
                    normalize_rel_path(&format!("{tsconfig_base_url}/{target}"))
                };
                if let Some(found) = match_js_candidate(&joined, known_files) {
                    return Some(found);
                }
            }
        }
    }

    // Check `baseUrl`-relative bare specifier if configured.
    if !tsconfig_base_url.is_empty() {
        let candidate = normalize_rel_path(&format!("{tsconfig_base_url}/{specifier}"));
        if let Some(found) = match_js_candidate(&candidate, known_files) {
            return Some(found);
        }
    }

    // Workspace package import (for example `@dev-commander/ui-kit` or `@dev-commander/ui-kit/foo`)
    for (pkg_name, pkg_dir) in pkg_entries {
        if specifier == pkg_name {
            for entry in ["src/index", "src/public-api", "index"] {
                let candidate = if pkg_dir.is_empty() {
                    entry.to_string()
                } else {
                    format!("{pkg_dir}/{entry}")
                };
                if let Some(found) = match_js_candidate(&candidate, known_files) {
                    return Some(found);
                }
            }
        } else if let Some(subpath) = specifier.strip_prefix(&format!("{pkg_name}/")) {
            let candidate = if pkg_dir.is_empty() {
                subpath.to_string()
            } else {
                format!("{pkg_dir}/{subpath}")
            };
            if let Some(found) = match_js_candidate(&candidate, known_files) {
                return Some(found);
            }
            let src_candidate = if pkg_dir.is_empty() {
                format!("src/{subpath}")
            } else {
                format!("{pkg_dir}/src/{subpath}")
            };
            if let Some(found) = match_js_candidate(&src_candidate, known_files) {
                return Some(found);
            }
        }
    }

    None
}

fn match_js_candidate(candidate: &str, known_files: &HashSet<String>) -> Option<String> {
    if known_files.contains(candidate) {
        return Some(candidate.to_string());
    }

    // TypeScript ESM convention: `./foo.js` -> `./foo.ts` / `./foo.tsx`
    for js_ext in [".js", ".mjs", ".cjs", ".jsx"] {
        if let Some(stem) = candidate.strip_suffix(js_ext) {
            for ts_ext in [".ts", ".tsx", ".mts", ".cts"] {
                let mapped = format!("{stem}{ts_ext}");
                if known_files.contains(&mapped) {
                    return Some(mapped);
                }
            }
        }
    }

    // Extensionless file import
    for ext in [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"] {
        let with_ext = format!("{candidate}{ext}");
        if known_files.contains(&with_ext) {
            return Some(with_ext);
        }
    }

    // Directory barrel index import
    for index_name in [
        "/index.ts",
        "/index.tsx",
        "/index.mts",
        "/index.js",
        "/index.mjs",
    ] {
        let with_index = format!("{candidate}{index_name}");
        if known_files.contains(&with_index) {
            return Some(with_index);
        }
    }

    None
}

fn normalize_joined_path(base_dir: &Path, relative_spec: &str) -> Option<String> {
    let mut stack: Vec<String> = Vec::new();
    for comp in base_dir.components() {
        if let Component::Normal(seg) = comp {
            stack.push(seg.to_string_lossy().into_owned());
        }
    }
    for segment in relative_spec.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other.to_string()),
        }
    }
    Some(stack.join("/"))
}
