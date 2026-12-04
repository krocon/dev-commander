use crate::discovery::{
    extract_cargo_package_name, is_js_ts_file, is_rust_source_file, workspace_walker,
};
use crate::models::{
    AffectedTestTarget, ImpactReason, LiveTestingPlan, TestFramework, TestNode, TestNodeKind,
    normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Default file-save debounce window for Live Unit Testing background runs.
pub const DEFAULT_LIVE_DEBOUNCE_MS: u64 = 300;

struct DiscoveredFileInfo {
    framework: TestFramework,
    test_ids: Vec<String>,
}

struct MatchRecord {
    reason: ImpactReason,
    triggered_by: BTreeSet<String>,
}

/// Computes the minimal set of tests to re-run when `changed_files` are saved in `workspace_root`.
///
/// Traces:
/// 1. Direct edits to test files (`TestFileModified`),
/// 2. Naming conventions such as `foo.ts` -> `foo.spec.ts` / `foo.test.ts` (`NamingConvention`),
/// 3. Transitive ES/TS import and re-export dependency graphs (`ImportDependency`),
/// 4. Rust module references (`use crate::...`, `use <crate>::...`) and crate ownership
///    (`RustModuleOwnership`, `RustCrateMembership`),
/// 5. Root test configuration edits (`ConfigFallback`).
pub fn plan_affected_tests(
    changed_files: &[String],
    workspace_root: &Path,
    discovered_tests: &[TestNode],
) -> DcResult<LiveTestingPlan> {
    if !workspace_root.exists() || !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "workspace root does not exist or is not a directory",
            workspace_root,
        ));
    }

    let normalized_changed: Vec<String> = changed_files
        .iter()
        .map(|p| to_workspace_rel_path(p, workspace_root))
        .filter(|p| !p.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut discovered_by_file: BTreeMap<String, DiscoveredFileInfo> = BTreeMap::new();
    collect_discovered_files(discovered_tests, &mut discovered_by_file);

    if normalized_changed.is_empty() || discovered_by_file.is_empty() {
        return Ok(LiveTestingPlan {
            changed_files: normalized_changed,
            affected_files: Vec::new(),
            affected_test_ids: Vec::new(),
            targets: Vec::new(),
            frameworks: Vec::new(),
            full_rerun_required: false,
            debounce_ms: DEFAULT_LIVE_DEBOUNCE_MS,
        });
    }

    let mut matches: BTreeMap<String, MatchRecord> = BTreeMap::new();
    let mut full_rerun_required = false;

    // Step 1: Config-file fallback + Direct test file modifications
    for changed in &normalized_changed {
        if let Some(config_kind) = classify_config_file(changed) {
            full_rerun_required = true;
            for (test_file, info) in &discovered_by_file {
                let applies = match config_kind {
                    ConfigScope::JsTs => info.framework.is_js_ts(),
                    ConfigScope::Rust => info.framework.is_rust(),
                    ConfigScope::All => true,
                };
                if applies {
                    record_match(
                        &mut matches,
                        test_file,
                        ImpactReason::ConfigFallback,
                        changed,
                    );
                }
            }
        }

        if discovered_by_file.contains_key(changed) {
            record_match(
                &mut matches,
                changed,
                ImpactReason::TestFileModified,
                changed,
            );
        }
    }

    // Step 2: Naming conventions (`foo.ts` -> `foo.spec.ts` / `foo.test.ts` / `__tests__/foo.spec.ts`)
    let js_changed: Vec<&String> = normalized_changed
        .iter()
        .filter(|p| is_js_ts_file(Path::new(p)))
        .collect();
    if !js_changed.is_empty() {
        for changed in &js_changed {
            for (test_file, info) in &discovered_by_file {
                if !info.framework.is_js_ts() {
                    continue;
                }
                if matches_js_naming_convention(changed, test_file) {
                    record_match(
                        &mut matches,
                        test_file,
                        ImpactReason::NamingConvention,
                        changed,
                    );
                }
            }
        }

        // Step 3: Transitive ES/TS import graph tracing
        let reverse_graph = build_js_reverse_import_graph(workspace_root);
        for changed in &js_changed {
            let mut visited: HashSet<String> = HashSet::new();
            let mut queue: VecDeque<String> = VecDeque::new();
            visited.insert((*changed).clone());
            queue.push_back((*changed).clone());

            while let Some(current) = queue.pop_front() {
                if let Some(importers) = reverse_graph.get(&current) {
                    for importer in importers {
                        if visited.insert(importer.clone()) {
                            if discovered_by_file.contains_key(importer) {
                                record_match(
                                    &mut matches,
                                    importer,
                                    ImpactReason::ImportDependency,
                                    changed,
                                );
                            }
                            queue.push_back(importer.clone());
                        }
                    }
                }
            }
        }
    }

    // Step 4: Rust module ownership & crate membership
    let rust_changed: Vec<&String> = normalized_changed
        .iter()
        .filter(|p| is_rust_source_file(Path::new(p)))
        .collect();
    if !rust_changed.is_empty() {
        let rust_crates = index_workspace_rust_crates(workspace_root);
        let rust_test_files: Vec<(&String, &DiscoveredFileInfo)> = discovered_by_file
            .iter()
            .filter(|(_, info)| info.framework.is_rust())
            .collect();

        for changed in &rust_changed {
            let changed_crate = find_crate_for_rel_path(changed, &rust_crates);
            let changed_mod = changed_crate
                .as_ref()
                .and_then(|c| derive_rust_module_from_rel(changed, &c.root_rel));

            for (test_file, _) in &rust_test_files {
                if *test_file == *changed {
                    continue;
                }
                let test_crate = find_crate_for_rel_path(test_file, &rust_crates);
                let test_source = fs::read_to_string(workspace_root.join(test_file)).ok();

                if let (Some(cc), Some(tc)) = (&changed_crate, &test_crate) {
                    if cc.root_rel == tc.root_rel {
                        let explicitly_uses_mod = test_source.as_deref().is_some_and(|src| {
                            rust_source_references_module(
                                src,
                                &cc.crate_ident,
                                changed_mod.as_deref(),
                            )
                        });
                        if explicitly_uses_mod {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustModuleOwnership,
                                changed,
                            );
                        } else if is_crate_integration_test(test_file, &cc.root_rel) {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustCrateMembership,
                                changed,
                            );
                        }
                    } else if tc.dependencies.contains(&cc.package_name) {
                        let references_upstream = test_source.as_deref().is_some_and(|src| {
                            rust_source_references_crate(
                                src,
                                &cc.crate_ident,
                                changed_mod.as_deref(),
                            )
                        });
                        if references_upstream {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustCrateMembership,
                                changed,
                            );
                        }
                    }
                }
            }
        }
    }

    // Step 5: Build deterministic minimal LiveTestingPlan
    let mut affected_files: Vec<String> = Vec::with_capacity(matches.len());
    let mut affected_test_id_set: BTreeSet<String> = BTreeSet::new();
    let mut framework_set: BTreeSet<TestFramework> = BTreeSet::new();
    let mut targets: Vec<AffectedTestTarget> = Vec::with_capacity(matches.len());

    for (test_file, record) in matches {
        let Some(info) = discovered_by_file.get(&test_file) else {
            continue;
        };
        affected_files.push(test_file.clone());
        framework_set.insert(info.framework);
        for id in &info.test_ids {
            affected_test_id_set.insert(id.clone());
        }
        targets.push(AffectedTestTarget {
            test_file,
            framework: info.framework,
            test_ids: info.test_ids.clone(),
            reason: record.reason,
            triggered_by: record.triggered_by.into_iter().collect(),
        });
    }

    Ok(LiveTestingPlan {
        changed_files: normalized_changed,
        affected_files,
        affected_test_ids: affected_test_id_set.into_iter().collect(),
        targets,
        frameworks: framework_set.into_iter().collect(),
        full_rerun_required,
        debounce_ms: DEFAULT_LIVE_DEBOUNCE_MS,
    })
}

fn record_match(
    matches: &mut BTreeMap<String, MatchRecord>,
    test_file: &str,
    reason: ImpactReason,
    triggered_by: &str,
) {
    let entry = matches
        .entry(test_file.to_string())
        .or_insert_with(|| MatchRecord {
            reason,
            triggered_by: BTreeSet::new(),
        });
    // Keep highest-priority (lowest enum discriminant) impact reason.
    if reason < entry.reason {
        entry.reason = reason;
    }
    entry.triggered_by.insert(triggered_by.to_string());
}

fn collect_discovered_files(nodes: &[TestNode], out: &mut BTreeMap<String, DiscoveredFileInfo>) {
    for node in nodes {
        match node.kind {
            TestNodeKind::File => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let mut tests = Vec::new();
                    node.collect_tests(&mut tests);
                    let entry = out.entry(norm).or_insert_with(|| DiscoveredFileInfo {
                        framework: node.framework,
                        test_ids: Vec::new(),
                    });
                    for t in tests {
                        if !entry.test_ids.contains(&t.id) {
                            entry.test_ids.push(t.id.clone());
                        }
                    }
                }
            }
            TestNodeKind::Test => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let entry = out.entry(norm).or_insert_with(|| DiscoveredFileInfo {
                        framework: node.framework,
                        test_ids: Vec::new(),
                    });
                    if !entry.test_ids.contains(&node.id) {
                        entry.test_ids.push(node.id.clone());
                    }
                }
            }
            TestNodeKind::Workspace | TestNodeKind::Package | TestNodeKind::Suite => {
                collect_discovered_files(&node.children, out);
            }
        }
    }
}

fn to_workspace_rel_path(input: &str, workspace_root: &Path) -> String {
    let raw_path = Path::new(input);
    if raw_path.is_absolute()
        && let Ok(stripped) = raw_path.strip_prefix(workspace_root)
    {
        return normalize_rel_path(&stripped.to_string_lossy());
    }
    normalize_rel_path(input)
}

#[derive(Clone, Copy)]
enum ConfigScope {
    JsTs,
    Rust,
    All,
}

fn classify_config_file(rel_path: &str) -> Option<ConfigScope> {
    let file_name = Path::new(rel_path).file_name()?.to_str()?;
    if file_name.starts_with("vitest.config.")
        || file_name.starts_with("jest.config.")
        || file_name.starts_with("playwright.config.")
        || file_name == "tsconfig.json"
    {
        return Some(ConfigScope::JsTs);
    }
    if file_name == "nextest.toml" || rel_path == "Cargo.toml" {
        return Some(ConfigScope::Rust);
    }
    if file_name == "pnpm-workspace.yaml" {
        return Some(ConfigScope::All);
    }
    None
}

// ---------------------------------------------------------------------------
// JS / TS Naming Conventions & Import Dependency Graph
// ---------------------------------------------------------------------------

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

fn matches_js_naming_convention(changed_rel: &str, test_rel: &str) -> bool {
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

fn build_js_reverse_import_graph(workspace_root: &Path) -> HashMap<String, Vec<String>> {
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

    let mut reverse_graph: HashMap<String, Vec<String>> = HashMap::new();

    for (rel_file, abs_path) in file_paths {
        let Ok(content) = fs::read_to_string(&abs_path) else {
            continue;
        };
        for spec in extract_ts_js_imports(&content) {
            if let Some(target) = resolve_js_import(&rel_file, &spec, &js_files, &pkg_entries) {
                reverse_graph
                    .entry(target)
                    .or_default()
                    .push(rel_file.clone());
            }
        }
    }

    reverse_graph
}

fn resolve_js_import(
    from_rel: &str,
    specifier: &str,
    known_files: &HashSet<String>,
    pkg_entries: &HashMap<String, String>,
) -> Option<String> {
    if specifier.starts_with("./") || specifier.starts_with("../") {
        let base_dir = Path::new(from_rel)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let joined = normalize_joined_path(base_dir, specifier)?;
        return match_js_candidate(&joined, known_files);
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

// ---------------------------------------------------------------------------
// Rust Crate & Module Ownership Indexing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RustCrateInfo {
    root_rel: String,
    package_name: String,
    crate_ident: String,
    dependencies: HashSet<String>,
}

fn index_workspace_rust_crates(workspace_root: &Path) -> Vec<RustCrateInfo> {
    let mut crates = Vec::new();

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if path.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml") {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let Some(pkg_name) = extract_cargo_package_name(&content) else {
            continue;
        };
        let root_rel = path
            .parent()
            .and_then(|p| p.strip_prefix(workspace_root).ok())
            .map(|p| normalize_rel_path(&p.to_string_lossy()))
            .unwrap_or_default();
        let deps = extract_cargo_dependency_names(&content);

        crates.push(RustCrateInfo {
            root_rel,
            crate_ident: pkg_name.replace('-', "_"),
            package_name: pkg_name,
            dependencies: deps,
        });
    }

    // Sort deepest crate roots first so nested sub-crates match before root.
    crates.sort_by_key(|a| std::cmp::Reverse(a.root_rel.len()));
    crates
}

fn extract_cargo_dependency_names(cargo_toml: &str) -> HashSet<String> {
    let mut deps = HashSet::new();
    let mut in_deps = false;
    for raw_line in cargo_toml.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_deps = line == "[dependencies]"
                || line == "[dev-dependencies]"
                || line == "[build-dependencies]"
                || line.ends_with(".dependencies]")
                || line.ends_with(".dev-dependencies]");
            continue;
        }
        if in_deps && let Some((lhs, _rhs)) = line.split_once('=') {
            let key = lhs.trim();
            let dep_name = key.split('.').next().unwrap_or(key).trim();
            if !dep_name.is_empty() {
                deps.insert(dep_name.to_string());
            }
        }
    }
    deps
}

fn find_crate_for_rel_path<'a>(
    rel_path: &str,
    crates: &'a [RustCrateInfo],
) -> Option<&'a RustCrateInfo> {
    crates.iter().find(|c| {
        if c.root_rel.is_empty() {
            true
        } else {
            rel_path == c.root_rel || rel_path.starts_with(&format!("{}/", c.root_rel))
        }
    })
}

fn derive_rust_module_from_rel(rel_path: &str, crate_root_rel: &str) -> Option<String> {
    let within_crate = if crate_root_rel.is_empty() {
        rel_path
    } else {
        rel_path.strip_prefix(&format!("{crate_root_rel}/"))?
    };
    let within_src = within_crate.strip_prefix("src/")?;
    let no_ext = within_src.strip_suffix(".rs")?;
    let mut segments: Vec<&str> = no_ext.split('/').collect();
    if let Some(&last) = segments.last()
        && matches!(last, "lib" | "main" | "mod")
    {
        segments.pop();
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("::"))
    }
}

fn is_crate_integration_test(test_rel: &str, crate_root_rel: &str) -> bool {
    let within_crate = if crate_root_rel.is_empty() {
        test_rel
    } else {
        let Some(rest) = test_rel.strip_prefix(&format!("{crate_root_rel}/")) else {
            return false;
        };
        rest
    };
    within_crate.starts_with("tests/")
}

fn rust_source_references_module(
    source: &str,
    crate_ident: &str,
    module_path: Option<&str>,
) -> bool {
    let Some(mod_path) = module_path else {
        // `lib.rs` or `main.rs` changed: match tests importing `crate::` or `<crate_ident>::`
        return source.contains(&format!("{crate_ident}::")) || source.contains("crate::");
    };

    let leaf = mod_path.rsplit("::").next().unwrap_or(mod_path);
    let patterns = [
        format!("crate::{mod_path}"),
        format!("{crate_ident}::{mod_path}"),
        format!("super::{leaf}"),
        format!("self::{leaf}"),
        format!("mod {leaf};"),
    ];
    patterns.iter().any(|p| source.contains(p.as_str()))
}

fn rust_source_references_crate(
    source: &str,
    crate_ident: &str,
    module_path: Option<&str>,
) -> bool {
    if let Some(mod_path) = module_path
        && source.contains(&format!("{crate_ident}::{mod_path}"))
    {
        return true;
    }
    source.contains(&format!("{crate_ident}::")) || source.contains(&format!("use {crate_ident};"))
}
