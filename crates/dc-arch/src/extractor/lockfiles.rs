use super::util::find_line_containing;
use super::workspace::{
    discover_cargo_workspace_dirs, discover_js_workspace_dirs, parse_cargo_toml,
};
use crate::algorithms::finalize_graph_report;
use crate::models::{
    ArchEdge, ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode, ArchNodeKind, LayoutMode,
};
use crate::polyglot::validate_root_dir;
use dc_core::DcResult;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Extracts an external dependency graph from `package.json`, `Cargo.toml`, `Cargo.lock`,
/// `pnpm-lock.yaml`, and `package-lock.json`.
pub fn extract_external_lockfile_graph(root: &Path) -> DcResult<ArchGraphReport> {
    validate_root_dir(root)?;

    let mut nodes_by_id: BTreeMap<String, ArchNode> = BTreeMap::new();
    let mut edges: Vec<ArchEdge> = Vec::new();
    let mut seen_edges: HashSet<(String, String, ArchEdgeKind)> = HashSet::new();

    // 1. Root + workspace member package.json manifests
    let mut js_manifest_dirs = discover_js_workspace_dirs(root);
    if root.join("package.json").exists() && !js_manifest_dirs.iter().any(String::is_empty) {
        js_manifest_dirs.insert(0, String::new());
    }
    for rel_dir in js_manifest_dirs {
        let pkg_path = if rel_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&rel_dir).join("package.json")
        };
        let rel_manifest = if rel_dir.is_empty() {
            "package.json".to_string()
        } else {
            format!("{rel_dir}/package.json")
        };
        if pkg_path.exists()
            && let Ok(raw) = std::fs::read_to_string(&pkg_path)
            && let Ok(json) = serde_json::from_str::<Value>(&raw)
        {
            let pkg_name = json
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("npm-workspace")
                .to_string();
            let root_id = format!("root:npm:{pkg_name}");
            nodes_by_id
                .entry(root_id.clone())
                .or_insert_with(|| ArchNode {
                    id: root_id.clone(),
                    label: pkg_name,
                    kind: ArchNodeKind::WorkspacePackage,
                    group: "workspace".to_string(),
                    path: Some(rel_manifest.clone()),
                    line: Some(1),
                    language: Some("typescript".to_string()),
                    is_external: false,
                    is_test: false,
                    in_cycle: false,
                    x: 0.0,
                    y: 0.0,
                    layer: 0,
                    metadata: BTreeMap::new(),
                });
            for (section, kind) in [
                ("dependencies", ArchEdgeKind::RuntimeDep),
                ("devDependencies", ArchEdgeKind::DevDep),
            ] {
                if let Some(obj) = json.get(section).and_then(Value::as_object) {
                    for (name, ver) in obj {
                        let target_id = format!("npm:{name}");
                        ensure_ext_node(
                            &mut nodes_by_id,
                            &target_id,
                            name,
                            ver.as_str(),
                            "npm",
                            "typescript",
                        );
                        if seen_edges.insert((root_id.clone(), target_id.clone(), kind)) {
                            edges.push(ArchEdge {
                                id: format!("{root_id}->{target_id}"),
                                source: root_id.clone(),
                                target: target_id,
                                kind,
                                label: None,
                                source_file: Some(rel_manifest.clone()),
                                line: Some(find_line_containing(&raw, &format!("\"{name}\""))),
                                is_cycle: false,
                                is_violation: false,
                            });
                        }
                    }
                }
            }
        }
    }

    // 2. pnpm-lock.yaml transitive dependencies
    let pnpm_lock = root.join("pnpm-lock.yaml");
    if pnpm_lock.exists()
        && let Ok(raw) = std::fs::read_to_string(&pnpm_lock)
    {
        parse_pnpm_lock_into_graph(&raw, &mut nodes_by_id, &mut edges, &mut seen_edges);
    }

    // 3. package-lock.json transitive dependencies
    let npm_lock = root.join("package-lock.json");
    if npm_lock.exists()
        && let Ok(raw) = std::fs::read_to_string(&npm_lock)
        && let Ok(json) = serde_json::from_str::<Value>(&raw)
    {
        parse_package_lock_into_graph(&json, &mut nodes_by_id, &mut edges, &mut seen_edges);
    }

    // 4. Root + member Cargo.toml manifests + Cargo.lock
    let mut cargo_dirs = discover_cargo_workspace_dirs(root);
    if root.join("Cargo.toml").exists() && !cargo_dirs.iter().any(String::is_empty) {
        cargo_dirs.insert(0, String::new());
    }
    for rel_dir in cargo_dirs {
        let cargo_toml = if rel_dir.is_empty() {
            root.join("Cargo.toml")
        } else {
            root.join(&rel_dir).join("Cargo.toml")
        };
        let rel_manifest = if rel_dir.is_empty() {
            "Cargo.toml".to_string()
        } else {
            format!("{rel_dir}/Cargo.toml")
        };
        if cargo_toml.exists()
            && let Ok(raw) = std::fs::read_to_string(&cargo_toml)
        {
            let parsed = parse_cargo_toml(&raw);
            let root_name = parsed
                .package_name
                .unwrap_or_else(|| "cargo-workspace".to_string());
            let root_id = format!("root:cargo:{root_name}");
            nodes_by_id
                .entry(root_id.clone())
                .or_insert_with(|| ArchNode {
                    id: root_id.clone(),
                    label: root_name,
                    kind: ArchNodeKind::RustCrate,
                    group: "workspace".to_string(),
                    path: Some(rel_manifest.clone()),
                    line: Some(1),
                    language: Some("rust".to_string()),
                    is_external: false,
                    is_test: false,
                    in_cycle: false,
                    x: 0.0,
                    y: 0.0,
                    layer: 0,
                    metadata: BTreeMap::new(),
                });
            for dep in parsed.deps {
                let kind = if dep.is_dev {
                    ArchEdgeKind::DevDep
                } else {
                    ArchEdgeKind::RuntimeDep
                };
                let target_id = format!("cargo:{}", dep.name);
                ensure_ext_node(
                    &mut nodes_by_id,
                    &target_id,
                    &dep.name,
                    dep.version.as_deref(),
                    "cargo",
                    "rust",
                );
                if seen_edges.insert((root_id.clone(), target_id.clone(), kind)) {
                    edges.push(ArchEdge {
                        id: format!("{root_id}->{target_id}"),
                        source: root_id.clone(),
                        target: target_id,
                        kind,
                        label: None,
                        source_file: Some(rel_manifest.clone()),
                        line: Some(dep.line),
                        is_cycle: false,
                        is_violation: false,
                    });
                }
            }
        }
    }

    let cargo_lock = root.join("Cargo.lock");
    if cargo_lock.exists()
        && let Ok(raw) = std::fs::read_to_string(&cargo_lock)
    {
        parse_cargo_lock_into_graph(&raw, &mut nodes_by_id, &mut edges, &mut seen_edges);
    }

    let nodes: Vec<ArchNode> = nodes_by_id.into_values().collect();
    Ok(finalize_graph_report(
        ArchGraphLevel::ExternalDeps,
        LayoutMode::Layered,
        nodes,
        edges,
        &[],
    ))
}

fn ensure_ext_node(
    nodes: &mut BTreeMap<String, ArchNode>,
    id: &str,
    label: &str,
    version: Option<&str>,
    ecosystem: &str,
    language: &str,
) {
    let entry = nodes.entry(id.to_string()).or_insert_with(|| ArchNode {
        id: id.to_string(),
        label: label.to_string(),
        kind: ArchNodeKind::ExternalPackage,
        group: ecosystem.to_string(),
        path: None,
        line: None,
        language: Some(language.to_string()),
        is_external: true,
        is_test: false,
        in_cycle: false,
        x: 0.0,
        y: 0.0,
        layer: 0,
        metadata: BTreeMap::new(),
    });
    if let Some(v) = version
        && !v.is_empty()
    {
        entry.metadata.insert("version".to_string(), v.to_string());
    }
}

fn parse_cargo_lock_into_graph(
    raw: &str,
    nodes: &mut BTreeMap<String, ArchNode>,
    edges: &mut Vec<ArchEdge>,
    seen_edges: &mut HashSet<(String, String, ArchEdgeKind)>,
) {
    #[derive(Default)]
    struct LockPkg {
        name: String,
        version: Option<String>,
        deps: Vec<String>,
    }

    let mut packages: Vec<LockPkg> = Vec::new();
    if let Ok(doc) = toml::from_str::<toml::Value>(raw)
        && let Some(pkg_arr) = doc.get("package").and_then(toml::Value::as_array)
    {
        for entry in pkg_arr {
            let Some(tbl) = entry.as_table() else {
                continue;
            };
            let Some(name) = tbl.get("name").and_then(toml::Value::as_str) else {
                continue;
            };
            let version = tbl
                .get("version")
                .and_then(toml::Value::as_str)
                .map(ToOwned::to_owned);
            let deps = tbl
                .get("dependencies")
                .and_then(toml::Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(toml::Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            packages.push(LockPkg {
                name: name.to_string(),
                version,
                deps,
            });
        }
    }

    // Count how many distinct versions exist per crate name so multi-version crates (`syn 1.x` & `syn 2.x`)
    // are kept as separate `cargo:syn@1.0.109` vs `cargo:syn@2.0.90` nodes without collapsing transitive edges!
    let mut versions_by_name: HashMap<String, Vec<String>> = HashMap::new();
    for pkg in &packages {
        if let Some(v) = &pkg.version {
            versions_by_name
                .entry(pkg.name.clone())
                .or_default()
                .push(v.clone());
        }
    }

    let make_cargo_id = |name: &str, ver: Option<&str>| -> (String, String) {
        let multi = versions_by_name.get(name).is_some_and(|vs| vs.len() > 1);
        match (multi, ver) {
            (true, Some(v)) if !v.is_empty() => {
                (format!("cargo:{name}@{v}"), format!("{name}@{v}"))
            }
            _ => (format!("cargo:{name}"), name.to_string()),
        }
    };

    for pkg in &packages {
        let (src_id, src_label) = make_cargo_id(&pkg.name, pkg.version.as_deref());
        ensure_ext_node(
            nodes,
            &src_id,
            &src_label,
            pkg.version.as_deref(),
            "cargo",
            "rust",
        );
        for dep_entry in &pkg.deps {
            // Entries in Cargo.lock may be `"serde"` or `"syn 2.0.90"` or `"syn 2.0.90 (registry+...)"`.
            let mut parts = dep_entry.split_whitespace();
            let dep_name = parts.next().unwrap_or("");
            let dep_ver = parts.next().filter(|tok| !tok.starts_with('('));
            if dep_name.is_empty() {
                continue;
            }
            let resolved_ver = dep_ver.or_else(|| {
                versions_by_name
                    .get(dep_name)
                    .filter(|vs| vs.len() == 1)
                    .and_then(|vs| vs.first().map(String::as_str))
            });
            let (target_id, target_label) = make_cargo_id(dep_name, resolved_ver);
            if target_id == src_id {
                continue;
            }
            ensure_ext_node(
                nodes,
                &target_id,
                &target_label,
                resolved_ver,
                "cargo",
                "rust",
            );
            if seen_edges.insert((
                src_id.clone(),
                target_id.clone(),
                ArchEdgeKind::ExternalTransitive,
            )) {
                edges.push(ArchEdge {
                    id: format!("{src_id}->{target_id}:lock"),
                    source: src_id.clone(),
                    target: target_id,
                    kind: ArchEdgeKind::ExternalTransitive,
                    label: None,
                    source_file: Some("Cargo.lock".to_string()),
                    line: None,
                    is_cycle: false,
                    is_violation: false,
                });
            }
        }
    }
}

fn parse_pnpm_lock_into_graph(
    raw: &str,
    nodes: &mut BTreeMap<String, ArchNode>,
    edges: &mut Vec<ArchEdge>,
    seen_edges: &mut HashSet<(String, String, ArchEdgeKind)>,
) {
    // First pass: detect multi-version packages so duplicate versions get distinct `npm:name@ver` IDs.
    let mut versions_by_name: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut section = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            section = trimmed.trim_end_matches(':').to_string();
            continue;
        }
        if matches!(section.as_str(), "packages" | "snapshots")
            && indent == 2
            && trimmed.ends_with(':')
        {
            let raw_key = trimmed
                .trim_end_matches(':')
                .trim_matches(|c| c == '\'' || c == '"');
            let (name, version) = split_pnpm_pkg_key(raw_key);
            if !name.is_empty()
                && let Some(ver) = version
            {
                versions_by_name.entry(name).or_default().insert(ver);
            }
        }
    }

    let make_npm_id = |name: &str, ver: Option<&str>| -> (String, String) {
        let multi = versions_by_name.get(name).is_some_and(|vs| vs.len() > 1);
        match (multi, ver) {
            (true, Some(v)) if !v.is_empty() => (format!("npm:{name}@{v}"), format!("{name}@{v}")),
            _ => (format!("npm:{name}"), name.to_string()),
        }
    };

    section.clear();
    let mut current_pkg: Option<String> = None;
    let mut in_deps = false;

    for (idx, line) in raw.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();

        if indent == 0 {
            section = trimmed.trim_end_matches(':').to_string();
            current_pkg = None;
            in_deps = false;
            continue;
        }

        if matches!(section.as_str(), "packages" | "snapshots") {
            if indent == 2 && trimmed.ends_with(':') {
                let raw_key = trimmed
                    .trim_end_matches(':')
                    .trim_matches(|c| c == '\'' || c == '"');
                let (name, version) = split_pnpm_pkg_key(raw_key);
                if !name.is_empty() {
                    let (node_id, label) = make_npm_id(&name, version.as_deref());
                    ensure_ext_node(
                        nodes,
                        &node_id,
                        &label,
                        version.as_deref(),
                        "npm",
                        "typescript",
                    );
                    current_pkg = Some(node_id);
                } else {
                    current_pkg = None;
                }
                in_deps = false;
            } else if indent == 4
                && (trimmed == "dependencies:" || trimmed == "optionalDependencies:")
            {
                in_deps = true;
            } else if indent == 4 && trimmed.ends_with(':') {
                in_deps = false;
            } else if indent >= 6
                && in_deps
                && let Some(ref src_id) = current_pkg
                && let Some((k, v)) = trimmed.split_once(':')
            {
                let dep_name = k.trim().trim_matches(|c| c == '\'' || c == '"');
                let dep_ver = v
                    .trim()
                    .trim_matches(|c| c == '\'' || c == '"')
                    .split('(')
                    .next()
                    .unwrap_or("")
                    .trim();
                if !dep_name.is_empty() {
                    let (target_id, target_label) =
                        make_npm_id(dep_name, (!dep_ver.is_empty()).then_some(dep_ver));
                    ensure_ext_node(
                        nodes,
                        &target_id,
                        &target_label,
                        Some(dep_ver),
                        "npm",
                        "typescript",
                    );
                    if src_id != &target_id
                        && seen_edges.insert((
                            src_id.clone(),
                            target_id.clone(),
                            ArchEdgeKind::ExternalTransitive,
                        ))
                    {
                        edges.push(ArchEdge {
                            id: format!("{src_id}->{target_id}:pnpm"),
                            source: src_id.clone(),
                            target: target_id,
                            kind: ArchEdgeKind::ExternalTransitive,
                            label: None,
                            source_file: Some("pnpm-lock.yaml".to_string()),
                            line: Some(line_no),
                            is_cycle: false,
                            is_violation: false,
                        });
                    }
                }
            }
        }
    }
}

fn split_pnpm_pkg_key(raw: &str) -> (String, Option<String>) {
    let clean = raw.trim_start_matches('/').split('(').next().unwrap_or(raw);
    if let Some(rest) = clean.strip_prefix('@') {
        // Scoped package `@scope/name@version` or `@scope/name/version`
        if let Some(at_pos) = rest.find('@') {
            let name = format!("@{}", &rest[..at_pos]);
            let ver = rest[at_pos + 1..].to_string();
            return (name, if ver.is_empty() { None } else { Some(ver) });
        }
    } else if let Some((name, ver)) = clean.split_once('@') {
        return (
            name.to_string(),
            if ver.is_empty() {
                None
            } else {
                Some(ver.to_string())
            },
        );
    }
    (clean.to_string(), None)
}

fn parse_package_lock_into_graph(
    json: &Value,
    nodes: &mut BTreeMap<String, ArchNode>,
    edges: &mut Vec<ArchEdge>,
    seen_edges: &mut HashSet<(String, String, ArchEdgeKind)>,
) {
    let Some(packages) = json.get("packages").and_then(Value::as_object) else {
        return;
    };
    for (pkg_path, meta) in packages {
        if pkg_path.is_empty() {
            continue;
        }
        let name = pkg_path.rsplit("node_modules/").next().unwrap_or(pkg_path);
        if name.is_empty() {
            continue;
        }
        let version = meta.get("version").and_then(Value::as_str);
        let src_id = format!("npm:{name}");
        ensure_ext_node(nodes, &src_id, name, version, "npm", "typescript");

        if let Some(deps) = meta.get("dependencies").and_then(Value::as_object) {
            for (dep_name, dep_ver) in deps {
                let target_id = format!("npm:{dep_name}");
                ensure_ext_node(
                    nodes,
                    &target_id,
                    dep_name,
                    dep_ver.as_str(),
                    "npm",
                    "typescript",
                );
                if src_id != target_id
                    && seen_edges.insert((
                        src_id.clone(),
                        target_id.clone(),
                        ArchEdgeKind::ExternalTransitive,
                    ))
                {
                    edges.push(ArchEdge {
                        id: format!("{src_id}->{target_id}:npmlock"),
                        source: src_id.clone(),
                        target: target_id,
                        kind: ArchEdgeKind::ExternalTransitive,
                        label: None,
                        source_file: Some("package-lock.json".to_string()),
                        line: None,
                        is_cycle: false,
                        is_violation: false,
                    });
                }
            }
        }
    }
}
