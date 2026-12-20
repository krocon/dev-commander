use super::util::{
    derive_file_group, join_posix, parent_dir, resolve_relative_posix, rust_crate_src_dir,
};
use super::workspace::{
    discover_cargo_crate_src_map, discover_js_package_entry_map, discover_js_workspace_dirs,
};
use crate::algorithms::{finalize_graph_report, is_test_path, load_arch_rules};
use crate::models::{
    ArchEdge, ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode, ArchNodeKind, LayoutMode,
};
use crate::polyglot::validate_root_dir;
use dc_core::{DcResult, strip_jsonc};
use dc_index::{
    collect_workspace_text_files, detect_language, extract_imports, normalize_rel_path,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Extracts a file & module import graph resolving TS/JS relative imports, `tsconfig.json` `paths`
/// aliases, workspace package imports, and Rust `mod` / `use` relationships.
pub fn extract_file_import_graph(root: &Path) -> DcResult<ArchGraphReport> {
    validate_root_dir(root)?;

    let ts_aliases = load_tsconfig_paths(root);
    let pkg_entries = discover_js_package_entry_map(root);
    let all_text_files = collect_workspace_text_files(root)?;

    let source_files: Vec<(String, String, &'static str)> = all_text_files
        .into_iter()
        .filter_map(|(rel, content)| {
            let lang = detect_language(&rel);
            crate::polyglot::is_graph_source_language(lang).then_some((rel, content, lang))
        })
        .collect();

    let file_set: HashSet<String> = source_files.iter().map(|(p, _, _)| p.clone()).collect();
    let mut nodes = Vec::with_capacity(source_files.len());

    for (rel, _, lang) in &source_files {
        let label = rel.rsplit('/').next().unwrap_or(rel).to_string();
        nodes.push(ArchNode {
            id: rel.clone(),
            label,
            kind: ArchNodeKind::File,
            group: derive_file_group(rel),
            path: Some(rel.clone()),
            line: Some(1),
            language: Some((*lang).to_string()),
            is_external: false,
            is_test: is_test_path(rel),
            in_cycle: false,
            x: 0.0,
            y: 0.0,
            layer: 0,
            metadata: BTreeMap::new(),
        });
    }

    let crate_src_map = discover_cargo_crate_src_map(root);

    let mut edges = Vec::new();
    let mut seen_edges: HashSet<(String, String, u32)> = HashSet::new();
    crate::polyglot::append_all_polyglot_edges(
        root,
        &source_files,
        &file_set,
        &mut seen_edges,
        &mut edges,
    );

    for (rel, content, lang) in &source_files {
        let imports = extract_imports(rel, lang, content);
        for imp in imports {
            let targets = resolve_file_imports(
                rel,
                &imp.specifier,
                &imp.kind,
                &file_set,
                &ts_aliases,
                &pkg_entries,
                &crate_src_map,
            );
            for target in targets {
                if target == *rel {
                    continue;
                }
                if !seen_edges.insert((rel.clone(), target.clone(), imp.line)) {
                    continue;
                }
                let edge_kind = match imp.kind.as_str() {
                    "exportFrom" => ArchEdgeKind::ReExport,
                    "rustMod" => ArchEdgeKind::RustMod,
                    "rustUse" => ArchEdgeKind::RustUse,
                    _ => ArchEdgeKind::Import,
                };
                edges.push(ArchEdge {
                    id: format!("{rel}->{target}:{}", imp.line),
                    source: rel.clone(),
                    target,
                    kind: edge_kind,
                    label: Some(imp.specifier.clone()),
                    source_file: Some(rel.clone()),
                    line: Some(imp.line),
                    is_cycle: false,
                    is_violation: false,
                });
            }
        }
    }

    let rules = load_arch_rules(root)?;
    Ok(finalize_graph_report(
        ArchGraphLevel::FileImports,
        LayoutMode::Layered,
        nodes,
        edges,
        &rules,
    ))
}

#[derive(Debug, Default)]
struct TsConfigPaths {
    base_url: String,
    mappings: Vec<(String, Vec<String>)>,
}

/// Loads `tsconfig.json` & `tsconfig.base.json` (plus package-level tsconfigs), following
/// recursive `extends` chains with exact child-overrides-parent precedence.
fn load_tsconfig_paths(root: &Path) -> TsConfigPaths {
    let mut merged: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut base_url = String::new();

    // Load parent/base configs first, then root tsconfig.json, then package tsconfigs so child overrides win.
    let mut config_files: Vec<std::path::PathBuf> =
        vec![root.join("tsconfig.base.json"), root.join("tsconfig.json")];
    for rel_dir in discover_js_workspace_dirs(root) {
        if rel_dir.is_empty() {
            continue;
        }
        for name in ["tsconfig.json", "tsconfig.app.json", "tsconfig.lib.json"] {
            let p = root.join(&rel_dir).join(name);
            if p.is_file() {
                config_files.push(p);
            }
        }
    }

    for cfg_path in config_files {
        if !cfg_path.is_file() {
            continue;
        }
        let mut visited = HashSet::new();
        let (cfg_base, cfg_paths) = load_tsconfig_chain(root, &cfg_path, &mut visited);
        if !cfg_base.is_empty() {
            base_url = cfg_base;
        }
        for (alias, targets) in cfg_paths {
            merged.insert(alias, targets);
        }
    }

    TsConfigPaths {
        base_url,
        mappings: merged.into_iter().collect(),
    }
}

fn load_tsconfig_chain(
    root: &Path,
    cfg_path: &Path,
    visited: &mut HashSet<std::path::PathBuf>,
) -> (String, BTreeMap<String, Vec<String>>) {
    let canon = dc_core::canonicalize(cfg_path).unwrap_or_else(|_| cfg_path.to_path_buf());
    if !visited.insert(canon) {
        return (String::new(), BTreeMap::new());
    }
    let Ok(raw) = std::fs::read_to_string(cfg_path) else {
        return (String::new(), BTreeMap::new());
    };
    let stripped = strip_jsonc(&raw);
    let Ok(json) = serde_json::from_str::<Value>(&stripped) else {
        return (String::new(), BTreeMap::new());
    };

    let cfg_dir = cfg_path.parent().unwrap_or(root);
    let mut base_url = String::new();
    let mut paths_map: BTreeMap<String, Vec<String>> = BTreeMap::new();

    // 1. Resolve parent `extends` first (string or array of strings).
    let mut parents: Vec<String> = Vec::new();
    match json.get("extends") {
        Some(Value::String(s)) => parents.push(s.clone()),
        Some(Value::Array(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    parents.push(s.to_string());
                }
            }
        }
        _ => {}
    }
    for parent_spec in parents {
        if let Some(parent_path) = resolve_tsconfig_extends_path(cfg_dir, &parent_spec) {
            let (p_base, p_paths) = load_tsconfig_chain(root, &parent_path, visited);
            if !p_base.is_empty() {
                base_url = p_base;
            }
            for (k, v) in p_paths {
                paths_map.insert(k, v);
            }
        }
    }

    // 2. Apply child `compilerOptions` overrides on top of parent.
    let rel_cfg_dir = cfg_dir
        .strip_prefix(root)
        .ok()
        .map(|p| normalize_rel_path(&p.to_string_lossy()))
        .unwrap_or_default();

    if let Some(opts) = json.get("compilerOptions") {
        if let Some(base) = opts.get("baseUrl").and_then(Value::as_str) {
            let norm = normalize_rel_path(base);
            let combined = if norm == "." || norm.is_empty() {
                rel_cfg_dir.clone()
            } else if rel_cfg_dir.is_empty() {
                norm
            } else {
                resolve_relative_posix(&rel_cfg_dir, &norm)
            };
            base_url = combined;
        }
        if let Some(paths_obj) = opts.get("paths").and_then(Value::as_object) {
            let effective_base = if !base_url.is_empty() {
                base_url.clone()
            } else {
                rel_cfg_dir
            };
            for (alias, targets_val) in paths_obj {
                if let Some(arr) = targets_val.as_array() {
                    let targets: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|t| {
                            let clean = normalize_rel_path(t);
                            if effective_base.is_empty() {
                                clean
                            } else {
                                resolve_relative_posix(&effective_base, &clean)
                            }
                        })
                        .collect();
                    if !targets.is_empty() {
                        paths_map.insert(alias.clone(), targets);
                    }
                }
            }
        }
    }

    (base_url, paths_map)
}

fn resolve_tsconfig_extends_path(cfg_dir: &Path, spec: &str) -> Option<std::path::PathBuf> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = cfg_dir.join(trimmed);
    if direct.is_file() {
        return Some(direct);
    }
    let with_json = cfg_dir.join(format!("{trimmed}.json"));
    if with_json.is_file() {
        return Some(with_json);
    }
    None
}

fn resolve_file_imports(
    source_path: &str,
    specifier: &str,
    kind: &str,
    all_files: &HashSet<String>,
    ts_aliases: &TsConfigPaths,
    pkg_entries: &HashMap<String, Vec<String>>,
    crate_src_map: &HashMap<String, String>,
) -> Vec<String> {
    if kind == "rustMod" {
        let dir = parent_dir(source_path);
        let file_name = source_path.rsplit('/').next().unwrap_or(source_path);
        let stem = file_name.strip_suffix(".rs").unwrap_or(file_name);
        let mut candidates = Vec::new();
        // Rust 2018 submodules: `foo.rs` can declare `mod bar;` -> `foo/bar.rs` or `foo/bar/mod.rs`!
        if !matches!(stem, "lib" | "main" | "mod") {
            let sub_base = join_posix(dir, stem);
            candidates.push(join_posix(&sub_base, &format!("{specifier}.rs")));
            candidates.push(join_posix(&sub_base, &format!("{specifier}/mod.rs")));
        }
        candidates.push(join_posix(dir, &format!("{specifier}.rs")));
        candidates.push(join_posix(dir, &format!("{specifier}/mod.rs")));
        return candidates
            .into_iter()
            .find(|c| all_files.contains(c))
            .into_iter()
            .collect();
    }

    if kind == "rustUse" {
        let mut out = Vec::new();
        let crate_src = rust_crate_src_dir(source_path);
        for expanded in expand_rust_use_braces(specifier) {
            if let Some(rest) = expanded.strip_prefix("crate::") {
                if let Some(found) = resolve_rust_segments(crate_src, rest, all_files) {
                    out.push(found);
                }
            } else if let Some(rest) = expanded.strip_prefix("self::") {
                let dir = parent_dir(source_path);
                let file_name = source_path.rsplit('/').next().unwrap_or(source_path);
                let stem = file_name.strip_suffix(".rs").unwrap_or(file_name);
                let self_base = if matches!(stem, "lib" | "main" | "mod") {
                    dir.to_string()
                } else {
                    join_posix(dir, stem)
                };
                if let Some(found) = resolve_rust_segments(&self_base, rest, all_files)
                    .or_else(|| resolve_rust_segments(dir, rest, all_files))
                {
                    out.push(found);
                }
            } else if let Some(rest) = expanded.strip_prefix("super::") {
                let dir = parent_dir(source_path);
                let parent = parent_dir(dir);
                if let Some(found) = resolve_rust_segments(parent, rest, all_files)
                    .or_else(|| resolve_rust_segments(dir, rest, all_files))
                {
                    out.push(found);
                }
            } else {
                // Cross-crate workspace imports (`use dc_core::security::...` -> `crates/dc-core/src/security.rs` or `lib.rs`).
                let mut segs = expanded.split("::");
                if let Some(first_crate) = segs.next()
                    && let Some(other_src) = crate_src_map.get(first_crate.trim())
                {
                    let rest: String = segs.collect::<Vec<_>>().join("::");
                    if let Some(found) = (!rest.is_empty())
                        .then(|| resolve_rust_segments(other_src, &rest, all_files))
                        .flatten()
                        .or_else(|| {
                            let lib_rs = join_posix(other_src, "lib.rs");
                            all_files.contains(&lib_rs).then_some(lib_rs)
                        })
                    {
                        out.push(found);
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        return out;
    }

    // 1. Relative TS/JS import
    if specifier.starts_with('.') {
        let base = resolve_relative_posix(parent_dir(source_path), specifier);
        return probe_ts_js_candidates(&base, all_files)
            .into_iter()
            .collect();
    }

    // 2. tsconfig.json `paths` aliases (already resolved against each tsconfig's baseUrl/dir)
    for (alias_pat, targets) in &ts_aliases.mappings {
        if let Some(wildcard) = match_alias_pattern(alias_pat, specifier) {
            for target_pat in targets {
                let substituted = normalize_rel_path(&target_pat.replace('*', wildcard));
                if let Some(found) = probe_ts_js_candidates(&substituted, all_files) {
                    return vec![found];
                }
            }
        }
    }

    // 3. Workspace package & subpath `exports` import
    if let Some(entries) = pkg_entries.get(specifier) {
        for entry in entries {
            if let Some(found) = probe_ts_js_candidates(entry, all_files) {
                return vec![found];
            }
        }
    }
    // Check wildcard/prefix subpath match for workspace packages (e.g. `@scope/pkg/utils`)
    for (pkg_key, entries) in pkg_entries {
        if let Some(sub) = specifier.strip_prefix(&format!("{pkg_key}/")) {
            for entry in entries {
                let pkg_base = parent_dir(entry);
                let cand = join_posix(pkg_base, sub);
                if let Some(found) = probe_ts_js_candidates(&cand, all_files) {
                    return vec![found];
                }
            }
        }
    }

    // 4. Fallback `tsconfig.json` `baseUrl` bare module resolution
    if !ts_aliases.base_url.is_empty() && !specifier.starts_with('.') {
        let base_candidate = join_posix(&ts_aliases.base_url, specifier);
        if let Some(found) = probe_ts_js_candidates(&base_candidate, all_files) {
            return vec![found];
        }
    }

    Vec::new()
}

fn expand_rust_use_braces(specifier: &str) -> Vec<String> {
    let trimmed = specifier.trim();
    if let Some(open) = trimmed.find('{')
        && let Some(close) = trimmed.rfind('}')
        && close > open
    {
        let prefix = trimmed[..open].trim();
        let inner = &trimmed[open + 1..close];
        let mut expanded = Vec::new();
        for item in inner.split(',') {
            let clean = item.trim().split(" as ").next().unwrap_or("").trim();
            if clean.is_empty() || clean == "self" {
                let bare = prefix.trim_end_matches("::");
                if !bare.is_empty() {
                    expanded.push(bare.to_string());
                }
            } else {
                expanded.push(format!("{prefix}{clean}"));
            }
        }
        return expanded;
    }
    vec![
        trimmed
            .split(" as ")
            .next()
            .unwrap_or(trimmed)
            .trim()
            .to_string(),
    ]
}

fn resolve_rust_segments(
    base_dir: &str,
    rest: &str,
    all_files: &HashSet<String>,
) -> Option<String> {
    let segments: Vec<&str> = rest
        .split("::")
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "*" && !s.starts_with('{'))
        .collect();
    if segments.is_empty() {
        return None;
    }
    // Walk deepest module prefix first (`crate::a::b::Item` -> try `a/b.rs`, `a/b/mod.rs`, then `a.rs`, `a/mod.rs`).
    for depth in (1..=segments.len()).rev() {
        let joined = segments[..depth].join("/");
        for cand in [
            join_posix(base_dir, &format!("{joined}.rs")),
            join_posix(base_dir, &format!("{joined}/mod.rs")),
        ] {
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn match_alias_pattern<'a>(pattern: &str, specifier: &'a str) -> Option<&'a str> {
    if let Some((prefix, suffix)) = pattern.split_once('*') {
        let rest = specifier.strip_prefix(prefix)?;
        let mid = rest.strip_suffix(suffix)?;
        Some(mid)
    } else if pattern == specifier {
        Some("")
    } else {
        None
    }
}

fn probe_ts_js_candidates(base: &str, all_files: &HashSet<String>) -> Option<String> {
    let mut candidates = vec![
        base.to_string(),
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
    candidates.into_iter().find(|c| all_files.contains(c))
}
