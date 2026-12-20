use super::util::{find_line_containing, join_posix};
use crate::algorithms::{finalize_graph_report, load_arch_rules};
use crate::models::{
    ArchEdge, ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode, ArchNodeKind, LayoutMode,
};
use crate::polyglot::validate_root_dir;
use dc_core::DcResult;
use dc_index::normalize_rel_path;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Extracts a monorepo/workspace architecture graph from `package.json` workspaces,
/// `pnpm-workspace.yaml`, and Rust `Cargo.toml` workspace members.
pub fn extract_workspace_graph(root: &Path) -> DcResult<ArchGraphReport> {
    validate_root_dir(root)?;

    let mut nodes_by_id: BTreeMap<String, ArchNode> = BTreeMap::new();
    let mut edges: Vec<ArchEdge> = Vec::new();
    let mut seen_edges: HashSet<(String, String, ArchEdgeKind)> = HashSet::new();

    // 1. JavaScript / TypeScript workspace packages
    let js_dirs = discover_js_workspace_dirs(root);
    let mut pkg_name_to_id: HashMap<String, String> = HashMap::new();
    let mut parsed_js_pkgs: Vec<(String, String, String, Value)> = Vec::new();

    for rel_dir in js_dirs {
        let pkg_path = if rel_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&rel_dir).join("package.json")
        };
        let Ok(raw) = std::fs::read_to_string(&pkg_path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let node_id = if rel_dir.is_empty() {
            "workspace-root".to_string()
        } else {
            rel_dir.clone()
        };
        let pkg_name = json
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&node_id)
            .to_string();
        let kind = if rel_dir.starts_with("apps/") {
            ArchNodeKind::App
        } else {
            ArchNodeKind::WorkspacePackage
        };
        let group = rel_dir
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("workspace")
            .to_string();
        let rel_manifest = if rel_dir.is_empty() {
            "package.json".to_string()
        } else {
            format!("{rel_dir}/package.json")
        };

        pkg_name_to_id.insert(pkg_name.clone(), node_id.clone());
        let mut metadata = BTreeMap::new();
        if let Some(ver) = json.get("version").and_then(Value::as_str) {
            metadata.insert("version".to_string(), ver.to_string());
        }
        nodes_by_id.insert(
            node_id.clone(),
            ArchNode {
                id: node_id.clone(),
                label: pkg_name,
                kind,
                group,
                path: Some(rel_manifest.clone()),
                line: Some(1),
                language: Some("typescript".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata,
            },
        );
        parsed_js_pkgs.push((node_id, rel_manifest, raw, json));
    }

    for (src_id, rel_manifest, raw, json) in &parsed_js_pkgs {
        let dep_sections = [
            ("dependencies", ArchEdgeKind::RuntimeDep),
            ("devDependencies", ArchEdgeKind::DevDep),
            ("peerDependencies", ArchEdgeKind::PeerDep),
        ];
        for (section, edge_kind) in dep_sections {
            if let Some(obj) = json.get(section).and_then(Value::as_object) {
                for (dep_name, ver_val) in obj {
                    let target_id = if let Some(internal_id) = pkg_name_to_id.get(dep_name) {
                        internal_id.clone()
                    } else {
                        let ext_id = format!("external:{dep_name}");
                        nodes_by_id.entry(ext_id.clone()).or_insert_with(|| {
                            let mut metadata = BTreeMap::new();
                            if let Some(v) = ver_val.as_str() {
                                metadata.insert("version".to_string(), v.to_string());
                            }
                            ArchNode {
                                id: ext_id.clone(),
                                label: dep_name.clone(),
                                kind: ArchNodeKind::ExternalPackage,
                                group: "external".to_string(),
                                path: None,
                                line: None,
                                language: Some("typescript".to_string()),
                                is_external: true,
                                is_test: false,
                                in_cycle: false,
                                x: 0.0,
                                y: 0.0,
                                layer: 0,
                                metadata,
                            }
                        });
                        ext_id
                    };
                    if target_id == *src_id {
                        continue;
                    }
                    if seen_edges.insert((src_id.clone(), target_id.clone(), edge_kind)) {
                        let line = find_line_containing(raw, &format!("\"{dep_name}\""));
                        edges.push(ArchEdge {
                            id: format!("{src_id}->{target_id}:{section}"),
                            source: src_id.clone(),
                            target: target_id,
                            kind: edge_kind,
                            label: Some(section.to_string()),
                            source_file: Some(rel_manifest.clone()),
                            line: Some(line),
                            is_cycle: false,
                            is_violation: false,
                        });
                    }
                }
            }
        }
    }

    // 2. Rust Cargo workspace crates
    let cargo_dirs = discover_cargo_workspace_dirs(root);
    let mut crate_name_to_id: HashMap<String, String> = HashMap::new();
    let mut parsed_crates: Vec<(String, String, ParsedCargoManifest)> = Vec::new();

    for rel_dir in cargo_dirs {
        let manifest_path = if rel_dir.is_empty() {
            root.join("Cargo.toml")
        } else {
            root.join(&rel_dir).join("Cargo.toml")
        };
        let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let parsed = parse_cargo_toml(&raw);
        let Some(crate_name) = parsed.package_name.clone() else {
            continue;
        };
        let node_id = if rel_dir.is_empty() {
            crate_name.clone()
        } else {
            rel_dir.clone()
        };
        let rel_manifest = if rel_dir.is_empty() {
            "Cargo.toml".to_string()
        } else {
            format!("{rel_dir}/Cargo.toml")
        };
        let group = rel_dir
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("crates")
            .to_string();
        let mut metadata = BTreeMap::new();
        if let Some(ref ver) = parsed.version {
            metadata.insert("version".to_string(), ver.clone());
        }
        crate_name_to_id.insert(crate_name.clone(), node_id.clone());
        nodes_by_id.insert(
            node_id.clone(),
            ArchNode {
                id: node_id.clone(),
                label: crate_name,
                kind: ArchNodeKind::RustCrate,
                group,
                path: Some(rel_manifest.clone()),
                line: Some(1),
                language: Some("rust".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata,
            },
        );
        parsed_crates.push((node_id, rel_manifest, parsed));
    }

    for (src_id, rel_manifest, parsed) in &parsed_crates {
        for dep in &parsed.deps {
            let edge_kind = if dep.is_dev {
                ArchEdgeKind::DevDep
            } else {
                ArchEdgeKind::RuntimeDep
            };
            let target_id = if let Some(internal_id) = crate_name_to_id.get(&dep.name) {
                internal_id.clone()
            } else {
                let ext_id = format!("external:{}", dep.name);
                nodes_by_id.entry(ext_id.clone()).or_insert_with(|| {
                    let mut metadata = BTreeMap::new();
                    if let Some(ref v) = dep.version {
                        metadata.insert("version".to_string(), v.clone());
                    }
                    ArchNode {
                        id: ext_id.clone(),
                        label: dep.name.clone(),
                        kind: ArchNodeKind::ExternalPackage,
                        group: "external".to_string(),
                        path: None,
                        line: None,
                        language: Some("rust".to_string()),
                        is_external: true,
                        is_test: false,
                        in_cycle: false,
                        x: 0.0,
                        y: 0.0,
                        layer: 0,
                        metadata,
                    }
                });
                ext_id
            };
            if target_id == *src_id {
                continue;
            }
            if seen_edges.insert((src_id.clone(), target_id.clone(), edge_kind)) {
                edges.push(ArchEdge {
                    id: format!(
                        "{src_id}->{target_id}:{}",
                        if dep.is_dev { "dev" } else { "runtime" }
                    ),
                    source: src_id.clone(),
                    target: target_id,
                    kind: edge_kind,
                    label: None,
                    source_file: Some(rel_manifest.clone()),
                    line: Some(dep.line),
                    is_cycle: false,
                    is_violation: false,
                });
            }
        }
    }

    let rules = load_arch_rules(root)?;
    let nodes: Vec<ArchNode> = nodes_by_id.into_values().collect();
    Ok(finalize_graph_report(
        ArchGraphLevel::Workspace,
        LayoutMode::Layered,
        nodes,
        edges,
        &rules,
    ))
}

pub(super) fn discover_js_workspace_dirs(root: &Path) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    let mut negations: Vec<String> = Vec::new();

    let pnpm_ws = root.join("pnpm-workspace.yaml");
    if pnpm_ws.exists()
        && let Ok(raw) = std::fs::read_to_string(&pnpm_ws)
    {
        let mut in_packages = false;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed == "packages:" {
                in_packages = true;
                continue;
            }
            if in_packages {
                if let Some(item) = trimmed.strip_prefix('-') {
                    let clean = item
                        .trim()
                        .trim_matches(|c| c == '\'' || c == '"')
                        .trim_end_matches('/');
                    if let Some(neg) = clean.strip_prefix('!') {
                        if !neg.trim().is_empty() {
                            negations.push(normalize_rel_path(neg));
                        }
                    } else if !clean.is_empty() {
                        patterns.push(clean.to_string());
                    }
                } else if !line.starts_with(' ') && !line.starts_with('\t') {
                    in_packages = false;
                }
            }
        }
    }

    let root_pkg = root.join("package.json");
    if root_pkg.exists()
        && let Ok(raw) = std::fs::read_to_string(&root_pkg)
        && let Ok(json) = serde_json::from_str::<Value>(&raw)
    {
        let ws_arr = json.get("workspaces").and_then(|v| {
            v.as_array()
                .or_else(|| v.get("packages").and_then(Value::as_array))
        });
        if let Some(arr) = ws_arr {
            for val in arr {
                if let Some(s) = val.as_str() {
                    let clean = s.trim().trim_end_matches('/');
                    if let Some(neg) = clean.strip_prefix('!') {
                        if !neg.trim().is_empty() {
                            negations.push(normalize_rel_path(neg));
                        }
                    } else if !clean.is_empty() {
                        patterns.push(clean.to_string());
                    }
                }
            }
        }
    }

    if patterns.is_empty() {
        patterns.push("packages/*".to_string());
        patterns.push("apps/*".to_string());
    }

    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for pat in patterns {
        for dir in expand_workspace_dir_pattern(root, &pat) {
            if negations
                .iter()
                .any(|neg| crate::algorithms::matches_glob(neg, &dir))
            {
                continue;
            }
            if root.join(&dir).join("package.json").exists() {
                dirs.insert(dir);
            }
        }
    }
    if dirs.is_empty() && root_pkg.exists() {
        dirs.insert(String::new());
    }
    dirs.into_iter().collect()
}

pub(super) fn discover_cargo_workspace_dirs(root: &Path) -> Vec<String> {
    let root_cargo = root.join("Cargo.toml");
    if !root_cargo.exists() {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read_to_string(&root_cargo) else {
        return Vec::new();
    };
    let parsed = parse_cargo_toml(&raw);
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    if !parsed.workspace_members.is_empty() {
        for pat in &parsed.workspace_members {
            for dir in expand_workspace_dir_pattern(root, pat) {
                if parsed
                    .workspace_exclude
                    .iter()
                    .any(|ex| crate::algorithms::matches_glob(ex, &dir))
                {
                    continue;
                }
                if root.join(&dir).join("Cargo.toml").exists() {
                    dirs.insert(dir);
                }
            }
        }
    } else if parsed.package_name.is_some() {
        dirs.insert(String::new());
    }
    dirs.into_iter().collect()
}

fn expand_workspace_dir_pattern(root: &Path, pattern: &str) -> Vec<String> {
    let norm = normalize_rel_path(pattern);
    if norm.contains("**") || norm.contains('*') {
        let mut out = Vec::new();
        collect_matching_dirs(root, root, &norm, 0, &mut out);
        out.sort();
        out.dedup();
        return out;
    }
    if root.join(&norm).is_dir() {
        vec![norm]
    } else {
        Vec::new()
    }
}

fn collect_matching_dirs(
    root: &Path,
    dir: &Path,
    glob_pattern: &str,
    depth: usize,
    out: &mut Vec<String>,
) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || matches!(
                name_str.as_ref(),
                "node_modules" | "target" | "dist" | "coverage"
            )
        {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = normalize_rel_path(&rel.to_string_lossy());
        if crate::algorithms::matches_glob(glob_pattern, &rel_str) {
            out.push(rel_str);
        }
        if glob_pattern.contains("**") || rel.components().count() < glob_pattern.split('/').count()
        {
            collect_matching_dirs(root, &path, glob_pattern, depth + 1, out);
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct ParsedCargoDep {
    pub(super) name: String,
    pub(super) version: Option<String>,
    pub(super) is_dev: bool,
    pub(super) line: u32,
}

#[derive(Debug, Default)]
pub(super) struct ParsedCargoManifest {
    pub(super) package_name: Option<String>,
    pub(super) version: Option<String>,
    workspace_members: Vec<String>,
    workspace_exclude: Vec<String>,
    pub(super) deps: Vec<ParsedCargoDep>,
}

/// Parses `Cargo.toml` using the standards-compliant `toml` crate, accurately handling
/// `[dependencies.foo]`, `[target.'cfg(...)'.dependencies]`, `workspace = true`, multi-line
/// inline tables, and `#` inside string values.
pub(super) fn parse_cargo_toml(raw: &str) -> ParsedCargoManifest {
    let mut manifest = ParsedCargoManifest::default();
    let Ok(doc) = toml::from_str::<toml::Value>(raw) else {
        return manifest;
    };

    if let Some(ws) = doc.get("workspace").and_then(toml::Value::as_table) {
        if let Some(members) = ws.get("members").and_then(toml::Value::as_array) {
            for m in members {
                if let Some(s) = m.as_str() {
                    manifest.workspace_members.push(s.to_string());
                }
            }
        }
        if let Some(exclude) = ws.get("exclude").and_then(toml::Value::as_array) {
            for e in exclude {
                if let Some(s) = e.as_str() {
                    manifest.workspace_exclude.push(normalize_rel_path(s));
                }
            }
        }
        if let Some(ws_deps) = ws.get("dependencies").and_then(toml::Value::as_table) {
            collect_toml_deps_table(raw, ws_deps, false, &mut manifest.deps);
        }
    }

    if let Some(pkg) = doc.get("package").and_then(toml::Value::as_table) {
        manifest.package_name = pkg
            .get("name")
            .and_then(toml::Value::as_str)
            .map(ToOwned::to_owned);
        manifest.version = pkg
            .get("version")
            .and_then(toml::Value::as_str)
            .map(ToOwned::to_owned);
    }

    for (section, is_dev) in [
        ("dependencies", false),
        ("dev-dependencies", true),
        ("build-dependencies", true),
    ] {
        if let Some(tbl) = doc.get(section).and_then(toml::Value::as_table) {
            collect_toml_deps_table(raw, tbl, is_dev, &mut manifest.deps);
        }
    }

    // Handle `[target.'cfg(...)'.dependencies]`, `dev-dependencies`, and `build-dependencies`.
    if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
        for target_val in targets.values() {
            if let Some(target_tbl) = target_val.as_table() {
                for (section, is_dev) in [
                    ("dependencies", false),
                    ("dev-dependencies", true),
                    ("build-dependencies", true),
                ] {
                    if let Some(tbl) = target_tbl.get(section).and_then(toml::Value::as_table) {
                        collect_toml_deps_table(raw, tbl, is_dev, &mut manifest.deps);
                    }
                }
            }
        }
    }

    manifest
}

fn collect_toml_deps_table(
    raw: &str,
    tbl: &toml::map::Map<String, toml::Value>,
    is_dev: bool,
    out: &mut Vec<ParsedCargoDep>,
) {
    for (dep_key, val) in tbl {
        let (dep_name, version) = match val {
            toml::Value::String(ver) => (dep_key.clone(), Some(ver.clone())),
            toml::Value::Table(sub) => {
                let pkg = sub
                    .get("package")
                    .and_then(toml::Value::as_str)
                    .unwrap_or(dep_key.as_str())
                    .to_string();
                let ver = sub
                    .get("version")
                    .and_then(toml::Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| {
                        sub.get("workspace")
                            .and_then(toml::Value::as_bool)
                            .filter(|&w| w)
                            .map(|_| "workspace".to_string())
                    });
                (pkg, ver)
            }
            _ => (dep_key.clone(), None),
        };
        let line = find_line_containing(raw, dep_key);
        out.push(ParsedCargoDep {
            name: dep_name,
            version,
            is_dev,
            line,
        });
    }
}

pub(super) fn discover_js_package_entry_map(root: &Path) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for rel_dir in discover_js_workspace_dirs(root) {
        if rel_dir.is_empty() {
            continue;
        }
        let pkg_path = root.join(&rel_dir).join("package.json");
        let Ok(raw) = std::fs::read_to_string(&pkg_path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(name) = json.get("name").and_then(Value::as_str) else {
            continue;
        };
        let mut entries = Vec::new();
        for key in ["source", "module", "main"] {
            if let Some(rel_entry) = json.get(key).and_then(Value::as_str) {
                entries.push(join_posix(&rel_dir, &normalize_rel_path(rel_entry)));
            }
        }
        // Parse Node/TS `exports` field (`.` root and `./subpath` entries!).
        if let Some(exports) = json.get("exports") {
            match exports {
                Value::String(s) => {
                    entries.push(join_posix(&rel_dir, &normalize_rel_path(s)));
                }
                Value::Object(obj) => {
                    let has_subpaths = obj.keys().any(|k| k.starts_with('.'));
                    if has_subpaths {
                        for (subkey, subval) in obj {
                            let mut sub_targets = Vec::new();
                            collect_export_target_strings(subval, &rel_dir, &mut sub_targets);
                            if subkey == "." {
                                entries.extend(sub_targets);
                            } else if let Some(clean_sub) = subkey.strip_prefix("./") {
                                let full_spec = format!("{name}/{clean_sub}");
                                map.entry(full_spec).or_default().extend(sub_targets);
                            }
                        }
                    } else {
                        collect_export_target_strings(exports, &rel_dir, &mut entries);
                    }
                }
                _ => {}
            }
        }
        entries.push(format!("{rel_dir}/src/public-api.ts"));
        entries.push(format!("{rel_dir}/src/index.ts"));
        entries.push(format!("{rel_dir}/index.ts"));
        map.entry(name.to_string()).or_default().extend(entries);
    }
    map
}

fn collect_export_target_strings(val: &Value, rel_dir: &str, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(join_posix(rel_dir, &normalize_rel_path(s))),
        Value::Array(arr) => {
            for item in arr {
                collect_export_target_strings(item, rel_dir, out);
            }
        }
        Value::Object(obj) => {
            for cond in ["source", "types", "import", "default", "require"] {
                if let Some(v) = obj.get(cond) {
                    collect_export_target_strings(v, rel_dir, out);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn discover_cargo_crate_src_map(root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for rel_dir in discover_cargo_workspace_dirs(root) {
        let cargo_path = if rel_dir.is_empty() {
            root.join("Cargo.toml")
        } else {
            root.join(&rel_dir).join("Cargo.toml")
        };
        let Ok(raw) = std::fs::read_to_string(&cargo_path) else {
            continue;
        };
        let parsed = parse_cargo_toml(&raw);
        if let Some(pkg) = parsed.package_name {
            let ident = pkg.replace('-', "_");
            let src_dir = if rel_dir.is_empty() {
                "src".to_string()
            } else {
                format!("{rel_dir}/src")
            };
            map.insert(ident, src_dir);
        }
    }
    map
}
