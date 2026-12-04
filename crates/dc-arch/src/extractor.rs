use crate::algorithms::{finalize_graph_report, is_test_path, load_arch_rules};
use crate::models::{
    ArchEdge, ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode, ArchNodeKind, LayoutMode,
};
use dc_core::{DcError, DcErrorCode, DcResult, strip_jsonc};
use dc_index::{
    collect_workspace_text_files, detect_language, extract_imports, normalize_rel_path,
};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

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
            if matches!(lang, "typescript" | "javascript" | "rust") {
                Some((rel, content, lang))
            } else {
                None
            }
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

    let mut edges = Vec::new();
    let mut seen_edges: HashSet<(String, String, u32)> = HashSet::new();

    for (rel, content, lang) in &source_files {
        let imports = extract_imports(rel, lang, content);
        for imp in imports {
            let resolved = resolve_file_import(
                rel,
                &imp.specifier,
                &imp.kind,
                &file_set,
                &ts_aliases,
                &pkg_entries,
            );
            let Some(target) = resolved else {
                continue;
            };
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
                label: Some(imp.specifier),
                source_file: Some(rel.clone()),
                line: Some(imp.line),
                is_cycle: false,
                is_violation: false,
            });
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

/// Extracts a Type / Class / Component / Trait / Angular DI graph from in-memory `(rel_path, content)` pairs.
pub fn extract_type_component_graph(files: &[(String, String)]) -> ArchGraphReport {
    static TS_CLASS_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_IFACE_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_INJECT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_CTOR_PARAM_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_FIELD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_SELECTOR_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_STRUCT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_TRAIT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_IMPL_TRAIT_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_FIELD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    let Ok(ts_class_re) = TS_CLASS_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)(?:<[^>]*>)?(?:\s+extends\s+(?P<ext>[A-Za-z_$][A-Za-z0-9_$.]*))?(?:<[^>]*>)?(?:\s+implements\s+(?P<impls>[A-Za-z0-9_$,\s.<>]+))?",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(ts_iface_re) = TS_IFACE_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?interface\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)(?:<[^>]*>)?(?:\s+extends\s+(?P<exts>[A-Za-z0-9_$,\s.<>]+))?",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(ts_inject_re) =
        TS_INJECT_RE.get_or_init(|| Regex::new(r"\binject\s*\(\s*(?P<target>[A-Z][A-Za-z0-9_$]*)"))
    else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(ts_ctor_param_re) = TS_CTOR_PARAM_RE.get_or_init(|| {
        Regex::new(
            r"(?:private|public|protected|readonly)\s+(?:readonly\s+)?[A-Za-z_$][A-Za-z0-9_$]*\s*:\s*(?P<target>[A-Z][A-Za-z0-9_$]*)",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(ts_field_re) = TS_FIELD_RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?:private|public|protected|readonly|static)\s+)*[A-Za-z_$][A-Za-z0-9_$]*\??\s*:\s*(?P<target>[A-Z][A-Za-z0-9_$]*)",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(ts_selector_re) =
        TS_SELECTOR_RE.get_or_init(|| Regex::new(r#"selector\s*:\s*['"](?P<sel>[^'"]+)['"]"#))
    else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(rs_struct_re) = RS_STRUCT_RE.get_or_init(|| {
        Regex::new(r"^(?:pub(?:\s*\([^)]*\))?\s+)?struct\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)")
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(rs_trait_re) = RS_TRAIT_RE.get_or_init(|| {
        Regex::new(
            r"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:unsafe\s+)?trait\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)(?:<[^>]*>)?(?:\s*:\s*(?P<bounds>[A-Za-z0-9_+\s:<>]+))?",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(rs_impl_trait_re) = RS_IMPL_TRAIT_RE.get_or_init(|| {
        Regex::new(
            r"^(?:unsafe\s+)?impl(?:<[^>]*>)?\s+(?P<trait_name>[A-Za-z_][A-Za-z0-9_:]*)(?:<[^>]*>)?\s+for\s+(?P<struct_name>[A-Za-z_][A-Za-z0-9_]*)",
        )
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };
    let Ok(rs_field_re) = RS_FIELD_RE.get_or_init(|| {
        Regex::new(r"^(?:pub(?:\s*\([^)]*\))?\s+)?[A-Za-z_][A-Za-z0-9_]*\s*:\s*(?P<ty>[^,]+)")
    }) else {
        return empty_report(ArchGraphLevel::TypeComponent);
    };

    #[derive(Clone)]
    struct PendingEdge {
        source_id: String,
        target_name: String,
        kind: ArchEdgeKind,
        source_file: String,
        line: u32,
    }

    let mut nodes_by_id: BTreeMap<String, ArchNode> = BTreeMap::new();
    let mut name_to_id: HashMap<String, String> = HashMap::new();
    let mut pending_edges: Vec<PendingEdge> = Vec::new();

    for (raw_path, content) in files {
        let rel_path = normalize_rel_path(raw_path);
        let lang = detect_language(&rel_path);
        let group = derive_file_group(&rel_path);
        let is_test = is_test_path(&rel_path);

        if matches!(lang, "typescript" | "javascript") {
            let mut pending_decorator: Option<ArchNodeKind> = None;
            let mut pending_selector: Option<String> = None;
            let mut active_class: Option<(String, i32)> = None;
            let mut brace_depth = 0i32;

            for (idx, raw_line) in content.lines().enumerate() {
                let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
                let trimmed = raw_line.trim();
                if trimmed.is_empty() || trimmed.starts_with("//") {
                    continue;
                }

                if trimmed.starts_with("@Component") {
                    pending_decorator = Some(ArchNodeKind::Component);
                } else if trimmed.starts_with("@Injectable") {
                    pending_decorator = Some(ArchNodeKind::Service);
                }
                if pending_decorator == Some(ArchNodeKind::Component)
                    && let Some(cap) = ts_selector_re.captures(trimmed)
                    && let Some(sel) = cap.name("sel")
                {
                    pending_selector = Some(sel.as_str().to_string());
                }

                if let Some(cap) = ts_class_re.captures(trimmed)
                    && let Some(name_m) = cap.name("name")
                {
                    let name = name_m.as_str().to_string();
                    let kind = pending_decorator.take().unwrap_or(ArchNodeKind::Class);
                    let mut metadata = BTreeMap::new();
                    if let Some(sel) = pending_selector.take() {
                        metadata.insert("selector".to_string(), sel);
                    }
                    let node_id = format!("{rel_path}::{name}");
                    name_to_id
                        .entry(name.clone())
                        .or_insert_with(|| node_id.clone());
                    nodes_by_id.insert(
                        node_id.clone(),
                        ArchNode {
                            id: node_id.clone(),
                            label: name,
                            kind,
                            group: group.clone(),
                            path: Some(rel_path.clone()),
                            line: Some(line_no),
                            language: Some(lang.to_string()),
                            is_external: false,
                            is_test,
                            in_cycle: false,
                            x: 0.0,
                            y: 0.0,
                            layer: 0,
                            metadata,
                        },
                    );
                    if let Some(ext) = cap.name("ext") {
                        pending_edges.push(PendingEdge {
                            source_id: node_id.clone(),
                            target_name: strip_type_suffix(ext.as_str()),
                            kind: ArchEdgeKind::Extends,
                            source_file: rel_path.clone(),
                            line: line_no,
                        });
                    }
                    if let Some(impls) = cap.name("impls") {
                        for item in split_type_list(impls.as_str()) {
                            pending_edges.push(PendingEdge {
                                source_id: node_id.clone(),
                                target_name: item,
                                kind: ArchEdgeKind::Implements,
                                source_file: rel_path.clone(),
                                line: line_no,
                            });
                        }
                    }
                    active_class = Some((node_id, brace_depth));
                } else if let Some(cap) = ts_iface_re.captures(trimmed)
                    && let Some(name_m) = cap.name("name")
                {
                    pending_decorator = None;
                    pending_selector = None;
                    let name = name_m.as_str().to_string();
                    let node_id = format!("{rel_path}::{name}");
                    name_to_id
                        .entry(name.clone())
                        .or_insert_with(|| node_id.clone());
                    nodes_by_id.insert(
                        node_id.clone(),
                        ArchNode {
                            id: node_id.clone(),
                            label: name,
                            kind: ArchNodeKind::Interface,
                            group: group.clone(),
                            path: Some(rel_path.clone()),
                            line: Some(line_no),
                            language: Some(lang.to_string()),
                            is_external: false,
                            is_test,
                            in_cycle: false,
                            x: 0.0,
                            y: 0.0,
                            layer: 0,
                            metadata: BTreeMap::new(),
                        },
                    );
                    if let Some(exts) = cap.name("exts") {
                        for item in split_type_list(exts.as_str()) {
                            pending_edges.push(PendingEdge {
                                source_id: node_id.clone(),
                                target_name: item,
                                kind: ArchEdgeKind::Extends,
                                source_file: rel_path.clone(),
                                line: line_no,
                            });
                        }
                    }
                } else if let Some((ref cls_id, _)) = active_class {
                    for cap in ts_inject_re.captures_iter(trimmed) {
                        if let Some(t) = cap.name("target") {
                            pending_edges.push(PendingEdge {
                                source_id: cls_id.clone(),
                                target_name: t.as_str().to_string(),
                                kind: ArchEdgeKind::InjectDi,
                                source_file: rel_path.clone(),
                                line: line_no,
                            });
                        }
                    }
                    if trimmed.contains("constructor(") {
                        for cap in ts_ctor_param_re.captures_iter(trimmed) {
                            if let Some(t) = cap.name("target") {
                                pending_edges.push(PendingEdge {
                                    source_id: cls_id.clone(),
                                    target_name: t.as_str().to_string(),
                                    kind: ArchEdgeKind::InjectDi,
                                    source_file: rel_path.clone(),
                                    line: line_no,
                                });
                            }
                        }
                    } else if let Some(cap) = ts_field_re.captures(trimmed)
                        && let Some(t) = cap.name("target")
                    {
                        pending_edges.push(PendingEdge {
                            source_id: cls_id.clone(),
                            target_name: t.as_str().to_string(),
                            kind: ArchEdgeKind::Composition,
                            source_file: rel_path.clone(),
                            line: line_no,
                        });
                    }
                }

                brace_depth += simple_brace_delta(trimmed);
                if brace_depth < 0 {
                    brace_depth = 0;
                }
                if let Some((_, cls_depth)) = active_class
                    && brace_depth <= cls_depth
                {
                    active_class = None;
                }
            }
        } else if lang == "rust" {
            let mut active_struct: Option<(String, i32)> = None;
            let mut brace_depth = 0i32;

            for (idx, raw_line) in content.lines().enumerate() {
                let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
                let trimmed = raw_line.trim();
                if trimmed.is_empty() || trimmed.starts_with("//") {
                    continue;
                }

                if let Some(cap) = rs_struct_re.captures(trimmed)
                    && let Some(name_m) = cap.name("name")
                {
                    let name = name_m.as_str().to_string();
                    let node_id = format!("{rel_path}::{name}");
                    name_to_id
                        .entry(name.clone())
                        .or_insert_with(|| node_id.clone());
                    nodes_by_id.insert(
                        node_id.clone(),
                        ArchNode {
                            id: node_id.clone(),
                            label: name,
                            kind: ArchNodeKind::Struct,
                            group: group.clone(),
                            path: Some(rel_path.clone()),
                            line: Some(line_no),
                            language: Some("rust".to_string()),
                            is_external: false,
                            is_test,
                            in_cycle: false,
                            x: 0.0,
                            y: 0.0,
                            layer: 0,
                            metadata: BTreeMap::new(),
                        },
                    );
                    if trimmed.contains('{') {
                        active_struct = Some((node_id, brace_depth));
                    }
                } else if let Some(cap) = rs_trait_re.captures(trimmed)
                    && let Some(name_m) = cap.name("name")
                {
                    let name = name_m.as_str().to_string();
                    let node_id = format!("{rel_path}::{name}");
                    name_to_id
                        .entry(name.clone())
                        .or_insert_with(|| node_id.clone());
                    nodes_by_id.insert(
                        node_id.clone(),
                        ArchNode {
                            id: node_id.clone(),
                            label: name,
                            kind: ArchNodeKind::Trait,
                            group: group.clone(),
                            path: Some(rel_path.clone()),
                            line: Some(line_no),
                            language: Some("rust".to_string()),
                            is_external: false,
                            is_test,
                            in_cycle: false,
                            x: 0.0,
                            y: 0.0,
                            layer: 0,
                            metadata: BTreeMap::new(),
                        },
                    );
                    if let Some(bounds) = cap.name("bounds") {
                        for b in bounds.as_str().split('+') {
                            let clean = strip_type_suffix(b.trim());
                            if !clean.is_empty() {
                                pending_edges.push(PendingEdge {
                                    source_id: node_id.clone(),
                                    target_name: clean,
                                    kind: ArchEdgeKind::Extends,
                                    source_file: rel_path.clone(),
                                    line: line_no,
                                });
                            }
                        }
                    }
                } else if let Some(cap) = rs_impl_trait_re.captures(trimmed)
                    && let (Some(tr), Some(st)) = (cap.name("trait_name"), cap.name("struct_name"))
                {
                    let trait_short = tr.as_str().rsplit("::").next().unwrap_or(tr.as_str());
                    let struct_name = st.as_str().to_string();
                    pending_edges.push(PendingEdge {
                        source_id: format!("__LOOKUP__:{struct_name}"),
                        target_name: trait_short.to_string(),
                        kind: ArchEdgeKind::Implements,
                        source_file: rel_path.clone(),
                        line: line_no,
                    });
                } else if let Some((ref struct_id, st_depth)) = active_struct
                    && brace_depth == st_depth + 1
                    && let Some(cap) = rs_field_re.captures(trimmed)
                    && let Some(ty) = cap.name("ty")
                {
                    for ident in extract_capitalized_idents(ty.as_str()) {
                        pending_edges.push(PendingEdge {
                            source_id: struct_id.clone(),
                            target_name: ident,
                            kind: ArchEdgeKind::Composition,
                            source_file: rel_path.clone(),
                            line: line_no,
                        });
                    }
                }

                brace_depth += simple_brace_delta(trimmed);
                if brace_depth < 0 {
                    brace_depth = 0;
                }
                if let Some((_, st_depth)) = active_struct
                    && brace_depth <= st_depth
                {
                    active_struct = None;
                }
            }
        }
    }

    let mut edges = Vec::new();
    let mut seen: HashSet<(String, String, ArchEdgeKind)> = HashSet::new();

    for pe in pending_edges {
        let source_id = if let Some(name) = pe.source_id.strip_prefix("__LOOKUP__:") {
            let Some(found) = name_to_id.get(name) else {
                continue;
            };
            found.clone()
        } else {
            pe.source_id
        };
        let Some(target_id) = name_to_id.get(&pe.target_name) else {
            continue;
        };
        if source_id == *target_id {
            continue;
        }
        // Avoid duplicating a Composition edge when an InjectDi edge already exists.
        if pe.kind == ArchEdgeKind::Composition
            && seen.contains(&(source_id.clone(), target_id.clone(), ArchEdgeKind::InjectDi))
        {
            continue;
        }
        if seen.insert((source_id.clone(), target_id.clone(), pe.kind)) {
            edges.push(ArchEdge {
                id: format!("{source_id}->{target_id}:{:?}", pe.kind),
                source: source_id,
                target: target_id.clone(),
                kind: pe.kind,
                label: Some(edge_kind_label(pe.kind).to_string()),
                source_file: Some(pe.source_file),
                line: Some(pe.line),
                is_cycle: false,
                is_violation: false,
            });
        }
    }

    let nodes: Vec<ArchNode> = nodes_by_id.into_values().collect();
    finalize_graph_report(
        ArchGraphLevel::TypeComponent,
        LayoutMode::Layered,
        nodes,
        edges,
        &[],
    )
}

/// Extracts an external dependency graph from `package.json`, `Cargo.toml`, `Cargo.lock`,
/// `pnpm-lock.yaml`, and `package-lock.json`.
pub fn extract_external_lockfile_graph(root: &Path) -> DcResult<ArchGraphReport> {
    validate_root_dir(root)?;

    let mut nodes_by_id: BTreeMap<String, ArchNode> = BTreeMap::new();
    let mut edges: Vec<ArchEdge> = Vec::new();
    let mut seen_edges: HashSet<(String, String, ArchEdgeKind)> = HashSet::new();

    // 1. Root package.json
    let pkg_path = root.join("package.json");
    if pkg_path.exists()
        && let Ok(raw) = std::fs::read_to_string(&pkg_path)
        && let Ok(json) = serde_json::from_str::<Value>(&raw)
    {
        let root_name = json
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("npm-workspace")
            .to_string();
        let root_id = format!("root:npm:{root_name}");
        nodes_by_id.insert(
            root_id.clone(),
            ArchNode {
                id: root_id.clone(),
                label: root_name,
                kind: ArchNodeKind::WorkspacePackage,
                group: "workspace".to_string(),
                path: Some("package.json".to_string()),
                line: Some(1),
                language: Some("typescript".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata: BTreeMap::new(),
            },
        );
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
                            source_file: Some("package.json".to_string()),
                            line: Some(find_line_containing(&raw, &format!("\"{name}\""))),
                            is_cycle: false,
                            is_violation: false,
                        });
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

    // 4. Root Cargo.toml + Cargo.lock
    let cargo_toml = root.join("Cargo.toml");
    if cargo_toml.exists()
        && let Ok(raw) = std::fs::read_to_string(&cargo_toml)
    {
        let parsed = parse_cargo_toml(&raw);
        let root_name = parsed
            .package_name
            .unwrap_or_else(|| "cargo-workspace".to_string());
        let root_id = format!("root:cargo:{root_name}");
        nodes_by_id.insert(
            root_id.clone(),
            ArchNode {
                id: root_id.clone(),
                label: root_name,
                kind: ArchNodeKind::RustCrate,
                group: "workspace".to_string(),
                path: Some("Cargo.toml".to_string()),
                line: Some(1),
                language: Some("rust".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata: BTreeMap::new(),
            },
        );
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
                    source_file: Some("Cargo.toml".to_string()),
                    line: Some(dep.line),
                    is_cycle: false,
                    is_violation: false,
                });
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

// ============================================================================
// Workspace & Manifest Parsers
// ============================================================================

fn validate_root_dir(root: &Path) -> DcResult<()> {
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

fn empty_report(level: ArchGraphLevel) -> ArchGraphReport {
    ArchGraphReport {
        level,
        layout: LayoutMode::Layered,
        nodes: Vec::new(),
        edges: Vec::new(),
        cycles: Vec::new(),
        coupling: Vec::new(),
        violations: Vec::new(),
    }
}

fn discover_js_workspace_dirs(root: &Path) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();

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
                    if !clean.is_empty() && !clean.starts_with('!') {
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
                    if !clean.is_empty() && !clean.starts_with('!') {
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

fn discover_cargo_workspace_dirs(root: &Path) -> Vec<String> {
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
    if let Some(prefix) = norm.strip_suffix("/*") {
        let base = root.join(prefix);
        let Ok(entries) = std::fs::read_dir(&base) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ft| ft.is_dir())
                && let Some(name) = entry.file_name().to_str()
                && !name.starts_with('.')
            {
                out.push(format!("{prefix}/{name}"));
            }
        }
        out.sort();
        out
    } else if root.join(&norm).is_dir() {
        vec![norm]
    } else {
        Vec::new()
    }
}

#[derive(Debug, Default)]
struct ParsedCargoDep {
    name: String,
    version: Option<String>,
    is_dev: bool,
    line: u32,
}

#[derive(Debug, Default)]
struct ParsedCargoManifest {
    package_name: Option<String>,
    version: Option<String>,
    workspace_members: Vec<String>,
    deps: Vec<ParsedCargoDep>,
}

fn parse_cargo_toml(raw: &str) -> ParsedCargoManifest {
    let mut manifest = ParsedCargoManifest::default();
    let mut section = String::new();
    let mut collecting_members = false;

    for (idx, line) in raw.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let without_comment = line.split('#').next().unwrap_or("").trim();
        if without_comment.is_empty() {
            continue;
        }

        if without_comment.starts_with('[') && without_comment.ends_with(']') {
            collecting_members = false;
            section = without_comment[1..without_comment.len() - 1]
                .trim()
                .to_string();
            continue;
        }

        if section == "workspace" {
            if without_comment.starts_with("members")
                && let Some((_, rhs)) = without_comment.split_once('=')
            {
                collecting_members = !rhs.contains(']');
                extract_quoted_strings(rhs, &mut manifest.workspace_members);
                continue;
            }
            if collecting_members {
                extract_quoted_strings(without_comment, &mut manifest.workspace_members);
                if without_comment.contains(']') {
                    collecting_members = false;
                }
                continue;
            }
        }

        if section == "package"
            && let Some((k, v)) = without_comment.split_once('=')
        {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if key == "name" && manifest.package_name.is_none() {
                manifest.package_name = Some(val.to_string());
            } else if key == "version" && !v.trim().starts_with('{') && manifest.version.is_none() {
                manifest.version = Some(val.to_string());
            }
            continue;
        }

        let is_dep_section = matches!(
            section.as_str(),
            "dependencies" | "dev-dependencies" | "build-dependencies" | "workspace.dependencies"
        );
        if is_dep_section && let Some((lhs, rhs)) = without_comment.split_once('=') {
            let raw_key = lhs.trim().trim_matches('"');
            let dep_key = raw_key.split('.').next().unwrap_or(raw_key).trim();
            if dep_key.is_empty() {
                continue;
            }
            let rhs_trim = rhs.trim();
            let dep_name = extract_inline_toml_field(rhs_trim, "package")
                .unwrap_or_else(|| dep_key.to_string());
            let version = if rhs_trim.starts_with('"') || rhs_trim.starts_with('\'') {
                Some(rhs_trim.trim_matches(|c| c == '"' || c == '\'').to_string())
            } else {
                extract_inline_toml_field(rhs_trim, "version")
            };
            let is_dev = section == "dev-dependencies" || section == "build-dependencies";
            manifest.deps.push(ParsedCargoDep {
                name: dep_name,
                version,
                is_dev,
                line: line_no,
            });
        }
    }

    manifest
}

fn extract_quoted_strings(input: &str, out: &mut Vec<String>) {
    let mut in_quote = false;
    let mut quote_char = '"';
    let mut cur = String::new();
    for ch in input.chars() {
        if in_quote {
            if ch == quote_char {
                in_quote = false;
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = true;
            quote_char = ch;
        }
    }
}

fn extract_inline_toml_field(rhs: &str, field: &str) -> Option<String> {
    let pos = rhs.find(field)?;
    let rest = &rhs[pos + field.len()..];
    let eq = rest.find('=')?;
    let after_eq = rest[eq + 1..].trim_start();
    let quote = after_eq.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let body = &after_eq[1..];
    let end = body.find(quote)?;
    Some(body[..end].to_string())
}

// ============================================================================
// TSConfig Paths & Import Resolution
// ============================================================================

#[derive(Debug, Default)]
struct TsConfigPaths {
    base_url: String,
    mappings: Vec<(String, Vec<String>)>,
}

fn load_tsconfig_paths(root: &Path) -> TsConfigPaths {
    let mut result = TsConfigPaths::default();
    for candidate in ["tsconfig.base.json", "tsconfig.json"] {
        let path = root.join(candidate);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let stripped = strip_jsonc(&raw);
        let Ok(json) = serde_json::from_str::<Value>(&stripped) else {
            continue;
        };
        if let Some(opts) = json.get("compilerOptions") {
            if let Some(base) = opts.get("baseUrl").and_then(Value::as_str) {
                let norm = normalize_rel_path(base);
                result.base_url = if norm == "." { String::new() } else { norm };
            }
            if let Some(paths_obj) = opts.get("paths").and_then(Value::as_object) {
                for (alias, targets_val) in paths_obj {
                    if let Some(arr) = targets_val.as_array() {
                        let targets: Vec<String> = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .map(normalize_rel_path)
                            .collect();
                        if !targets.is_empty() {
                            result.mappings.push((alias.clone(), targets));
                        }
                    }
                }
            }
        }
    }
    result
}

fn discover_js_package_entry_map(root: &Path) -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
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
        entries.push(format!("{rel_dir}/src/public-api.ts"));
        entries.push(format!("{rel_dir}/src/index.ts"));
        entries.push(format!("{rel_dir}/index.ts"));
        map.insert(name.to_string(), entries);
    }
    map
}

fn resolve_file_import(
    source_path: &str,
    specifier: &str,
    kind: &str,
    all_files: &HashSet<String>,
    ts_aliases: &TsConfigPaths,
    pkg_entries: &HashMap<String, Vec<String>>,
) -> Option<String> {
    if kind == "rustMod" {
        let dir = parent_dir(source_path);
        for cand in [
            join_posix(dir, &format!("{specifier}.rs")),
            join_posix(dir, &format!("{specifier}/mod.rs")),
        ] {
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
        return None;
    }

    if kind == "rustUse" {
        let crate_src = rust_crate_src_dir(source_path);
        if let Some(rest) = specifier.strip_prefix("crate::") {
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                for cand in [
                    join_posix(crate_src, &format!("{first}.rs")),
                    join_posix(crate_src, &format!("{first}/mod.rs")),
                ] {
                    if all_files.contains(&cand) {
                        return Some(cand);
                    }
                }
            }
        } else if let Some(rest) = specifier.strip_prefix("super::") {
            let dir = parent_dir(source_path);
            let parent = parent_dir(dir);
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                for cand in [
                    join_posix(dir, &format!("{first}.rs")),
                    join_posix(parent, &format!("{first}.rs")),
                    join_posix(parent, &format!("{first}/mod.rs")),
                ] {
                    if all_files.contains(&cand) {
                        return Some(cand);
                    }
                }
            }
        }
        return None;
    }

    // 1. Relative TS/JS import
    if specifier.starts_with('.') {
        let base = resolve_relative_posix(parent_dir(source_path), specifier);
        return probe_ts_js_candidates(&base, all_files);
    }

    // 2. tsconfig.json `paths` aliases
    for (alias_pat, targets) in &ts_aliases.mappings {
        if let Some(wildcard) = match_alias_pattern(alias_pat, specifier) {
            for target_pat in targets {
                let substituted = target_pat.replace('*', wildcard);
                let full_base = if ts_aliases.base_url.is_empty() {
                    normalize_rel_path(&substituted)
                } else {
                    join_posix(&ts_aliases.base_url, &normalize_rel_path(&substituted))
                };
                if let Some(found) = probe_ts_js_candidates(&full_base, all_files) {
                    return Some(found);
                }
            }
        }
    }

    // 3. Workspace package import
    if let Some(entries) = pkg_entries.get(specifier) {
        for entry in entries {
            if let Some(found) = probe_ts_js_candidates(entry, all_files) {
                return Some(found);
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

// ============================================================================
// External Lockfile Parsers
// ============================================================================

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
    let mut current: Option<LockPkg> = None;
    let mut in_deps = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            if let Some(pkg) = current.take()
                && !pkg.name.is_empty()
            {
                packages.push(pkg);
            }
            current = Some(LockPkg::default());
            in_deps = false;
            continue;
        }
        let Some(pkg) = current.as_mut() else {
            continue;
        };
        if in_deps {
            extract_quoted_strings(trimmed, &mut pkg.deps);
            if trimmed.contains(']') {
                in_deps = false;
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key == "name" {
                pkg.name = val.trim_matches('"').to_string();
            } else if key == "version" {
                pkg.version = Some(val.trim_matches('"').to_string());
            } else if key == "dependencies" {
                extract_quoted_strings(val, &mut pkg.deps);
                in_deps = !val.contains(']');
            }
        }
    }
    if let Some(pkg) = current
        && !pkg.name.is_empty()
    {
        packages.push(pkg);
    }

    for pkg in &packages {
        let src_id = format!("cargo:{}", pkg.name);
        ensure_ext_node(
            nodes,
            &src_id,
            &pkg.name,
            pkg.version.as_deref(),
            "cargo",
            "rust",
        );
        for dep_entry in &pkg.deps {
            // Entries in Cargo.lock may be `"serde"` or `"serde 1.0.200 (registry+...)"`.
            let dep_name = dep_entry.split_whitespace().next().unwrap_or(dep_entry);
            if dep_name.is_empty() || dep_name == pkg.name {
                continue;
            }
            let target_id = format!("cargo:{dep_name}");
            ensure_ext_node(nodes, &target_id, dep_name, None, "cargo", "rust");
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
    let mut section = String::new();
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
                    let node_id = format!("npm:{name}");
                    ensure_ext_node(
                        nodes,
                        &node_id,
                        &name,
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
                let dep_ver = v.trim().trim_matches(|c| c == '\'' || c == '"');
                if !dep_name.is_empty() {
                    let target_id = format!("npm:{dep_name}");
                    ensure_ext_node(
                        nodes,
                        &target_id,
                        dep_name,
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

// ============================================================================
// Small string & path utilities
// ============================================================================

fn derive_file_group(rel_path: &str) -> String {
    let segs: Vec<&str> = rel_path.split('/').collect();
    if segs.len() >= 2 && matches!(segs[0], "packages" | "apps" | "crates") {
        format!("{}/{}", segs[0], segs[1])
    } else if segs.len() >= 2 {
        segs[0].to_string()
    } else {
        "root".to_string()
    }
}

fn parent_dir(rel_path: &str) -> &str {
    match rel_path.rfind('/') {
        Some(idx) => &rel_path[..idx],
        None => "",
    }
}

fn join_posix(dir: &str, child: &str) -> String {
    let d = if dir == "." { "" } else { dir };
    let c = if child == "." { "" } else { child };
    if d.is_empty() {
        c.to_string()
    } else if c.is_empty() {
        d.to_string()
    } else {
        format!("{d}/{c}")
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

fn rust_crate_src_dir(rel_path: &str) -> &str {
    if let Some(idx) = rel_path.find("/src/") {
        &rel_path[..idx + 4]
    } else if rel_path.starts_with("src/") {
        "src"
    } else {
        parent_dir(rel_path)
    }
}

fn find_line_containing(text: &str, needle: &str) -> u32 {
    for (idx, line) in text.lines().enumerate() {
        if line.contains(needle) {
            return u32::try_from(idx + 1).unwrap_or(1);
        }
    }
    1
}

fn strip_type_suffix(raw: &str) -> String {
    raw.split('<')
        .next()
        .unwrap_or(raw)
        .split('{')
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw)
        .trim()
        .to_string()
}

fn split_type_list(raw: &str) -> Vec<String> {
    let before_brace = raw.split('{').next().unwrap_or(raw);
    let mut items = Vec::new();
    let mut angle = 0i32;
    let mut start = 0usize;
    for (idx, ch) in before_brace.char_indices() {
        match ch {
            '<' => angle += 1,
            '>' => angle = (angle - 1).max(0),
            ',' if angle == 0 => {
                let clean = strip_type_suffix(&before_brace[start..idx]);
                if !clean.is_empty() {
                    items.push(clean);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let last = strip_type_suffix(&before_brace[start..]);
    if !last.is_empty() {
        items.push(last);
    }
    items
}

fn extract_capitalized_idents(ty: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in ty.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            if cur.starts_with(|c: char| c.is_ascii_uppercase()) {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.starts_with(|c: char| c.is_ascii_uppercase()) {
        out.push(cur);
    }
    out
}

fn simple_brace_delta(line: &str) -> i32 {
    let mut delta = 0i32;
    for ch in line.chars() {
        match ch {
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn edge_kind_label(kind: ArchEdgeKind) -> &'static str {
    match kind {
        ArchEdgeKind::RuntimeDep => "dep",
        ArchEdgeKind::DevDep => "devDep",
        ArchEdgeKind::PeerDep => "peerDep",
        ArchEdgeKind::Import => "import",
        ArchEdgeKind::ReExport => "re-export",
        ArchEdgeKind::RustUse => "use",
        ArchEdgeKind::RustMod => "mod",
        ArchEdgeKind::Extends => "extends",
        ArchEdgeKind::Implements => "implements",
        ArchEdgeKind::InjectDi => "inject",
        ArchEdgeKind::Composition => "has",
        ArchEdgeKind::ExternalTransitive => "transitive",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn extracts_workspace_graph_from_js_and_cargo_monorepo() {
        let tmp = TempDir::new().expect("create tempdir");
        std::fs::write(
            tmp.path().join("pnpm-workspace.yaml"),
            "packages:\n  - 'packages/*'\n  - 'apps/*'\n",
        )
        .expect("write pnpm-workspace");
        std::fs::create_dir_all(tmp.path().join("packages/ui-kit")).expect("mkdir ui-kit");
        std::fs::create_dir_all(tmp.path().join("apps/ide")).expect("mkdir ide");
        std::fs::write(
            tmp.path().join("packages/ui-kit/package.json"),
            r#"{"name":"@dc/ui-kit","version":"0.1.0","dependencies":{"lucide":"^1.0.0"}}"#,
        )
        .expect("write ui-kit pkg");
        std::fs::write(
            tmp.path().join("apps/ide/package.json"),
            r#"{"name":"@dc/ide","version":"0.1.0","dependencies":{"@dc/ui-kit":"workspace:*"}}"#,
        )
        .expect("write ide pkg");

        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\n  \"crates/core\",\n  \"crates/engine\"\n]\n",
        )
        .expect("write root Cargo.toml");
        std::fs::create_dir_all(tmp.path().join("crates/core")).expect("mkdir core");
        std::fs::create_dir_all(tmp.path().join("crates/engine")).expect("mkdir engine");
        std::fs::write(
            tmp.path().join("crates/core/Cargo.toml"),
            "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\n[dependencies]\nserde = \"1.0\"\n",
        )
        .expect("write core Cargo.toml");
        std::fs::write(
            tmp.path().join("crates/engine/Cargo.toml"),
            "[package]\nname = \"demo-engine\"\nversion = \"0.1.0\"\n[dependencies]\ndemo-core = { path = \"../core\" }\n",
        )
        .expect("write engine Cargo.toml");

        let report = extract_workspace_graph(tmp.path()).expect("extract workspace graph");
        assert_eq!(report.level, ArchGraphLevel::Workspace);
        assert!(report.nodes.iter().any(|n| n.id == "packages/ui-kit"));
        assert!(report.nodes.iter().any(|n| n.id == "apps/ide"));
        assert!(report.nodes.iter().any(|n| n.id == "crates/core"));
        assert!(report.nodes.iter().any(|n| n.id == "crates/engine"));
        assert!(
            report
                .edges
                .iter()
                .any(|e| e.source == "apps/ide" && e.target == "packages/ui-kit")
        );
        assert!(
            report
                .edges
                .iter()
                .any(|e| e.source == "crates/engine" && e.target == "crates/core")
        );
    }

    #[test]
    fn extracts_file_import_graph_with_tsconfig_paths_and_rust_mods() {
        let tmp = TempDir::new().expect("create tempdir");
        std::fs::create_dir_all(tmp.path().join("src/core")).expect("mkdir core");
        std::fs::create_dir_all(tmp.path().join("src/features")).expect("mkdir features");
        std::fs::create_dir_all(tmp.path().join("crates/app/src")).expect("mkdir rust src");

        std::fs::write(
            tmp.path().join("tsconfig.json"),
            r#"{
  // JSONC comment supported
  "compilerOptions": {
    "baseUrl": ".",
    "paths": {
      "@core/*": ["src/core/*"]
    }
  }
}"#,
        )
        .expect("write tsconfig");

        std::fs::write(
            tmp.path().join("src/core/config.ts"),
            "export const API_URL = '/api';\n",
        )
        .expect("write config.ts");
        std::fs::write(
            tmp.path().join("src/features/dashboard.ts"),
            "import { API_URL } from '@core/config';\nexport const endpoint = API_URL;\n",
        )
        .expect("write dashboard.ts");
        std::fs::write(
            tmp.path().join("src/features/dashboard.spec.ts"),
            "import { endpoint } from './dashboard';\nexport const ok = Boolean(endpoint);\n",
        )
        .expect("write dashboard.spec.ts");

        std::fs::write(
            tmp.path().join("crates/app/src/lib.rs"),
            "pub mod helper;\nuse crate::helper::run;\n",
        )
        .expect("write lib.rs");
        std::fs::write(
            tmp.path().join("crates/app/src/helper.rs"),
            "pub fn run() {}\n",
        )
        .expect("write helper.rs");

        let report = extract_file_import_graph(tmp.path()).expect("extract file imports");
        assert!(report.edges.iter().any(|e| {
            e.source == "src/features/dashboard.ts" && e.target == "src/core/config.ts"
        }));
        assert!(report.edges.iter().any(|e| {
            e.source == "src/features/dashboard.spec.ts" && e.target == "src/features/dashboard.ts"
        }));
        assert!(report.edges.iter().any(|e| {
            e.source == "crates/app/src/lib.rs" && e.target == "crates/app/src/helper.rs"
        }));
        let spec_node = report
            .nodes
            .iter()
            .find(|n| n.id == "src/features/dashboard.spec.ts")
            .expect("spec node");
        assert!(spec_node.is_test);
    }

    #[test]
    fn extracts_type_component_graph_for_angular_and_rust() {
        let files = vec![
            (
                "src/auth.service.ts".to_string(),
                r#"
export interface AuthProvider {
    token(): string;
}

@Injectable({ providedIn: 'root' })
export class AuthService implements AuthProvider {
    token(): string { return 'ok'; }
}
"#
                .to_string(),
            ),
            (
                "src/login.component.ts".to_string(),
                r#"
@Component({
    selector: 'dc-login',
    template: ''
})
export class LoginComponent {
    private readonly auth = inject(AuthService);
}
"#
                .to_string(),
            ),
            (
                "crates/core/src/store.rs".to_string(),
                r#"
pub trait Storage {}
pub struct MemoryCache;
pub struct DiskStore {
    pub cache: MemoryCache,
}
impl Storage for DiskStore {}
"#
                .to_string(),
            ),
        ];

        let report = extract_type_component_graph(&files);
        assert_eq!(report.level, ArchGraphLevel::TypeComponent);
        assert!(
            report
                .nodes
                .iter()
                .any(|n| n.label == "LoginComponent" && n.kind == ArchNodeKind::Component)
        );
        assert!(
            report
                .nodes
                .iter()
                .any(|n| n.label == "AuthService" && n.kind == ArchNodeKind::Service)
        );
        assert!(report.edges.iter().any(|e| {
            e.source.ends_with("::LoginComponent")
                && e.target.ends_with("::AuthService")
                && e.kind == ArchEdgeKind::InjectDi
        }));
        assert!(report.edges.iter().any(|e| {
            e.source.ends_with("::AuthService")
                && e.target.ends_with("::AuthProvider")
                && e.kind == ArchEdgeKind::Implements
        }));
        assert!(report.edges.iter().any(|e| {
            e.source.ends_with("::DiskStore")
                && e.target.ends_with("::Storage")
                && e.kind == ArchEdgeKind::Implements
        }));
        assert!(report.edges.iter().any(|e| {
            e.source.ends_with("::DiskStore")
                && e.target.ends_with("::MemoryCache")
                && e.kind == ArchEdgeKind::Composition
        }));
    }

    #[test]
    fn extracts_external_lockfile_graph_from_cargo_and_pnpm_locks() {
        let tmp = TempDir::new().expect("create tempdir");
        std::fs::write(
            tmp.path().join("package.json"),
            r#"{"name":"demo","dependencies":{"angular-core":"^22.0.0"}}"#,
        )
        .expect("write package.json");
        std::fs::write(
            tmp.path().join("pnpm-lock.yaml"),
            r#"lockfileVersion: '9.0'
snapshots:
  angular-core@22.0.0:
    dependencies:
      rxjs: 7.8.1
"#,
        )
        .expect("write pnpm-lock");
        std::fs::write(
            tmp.path().join("Cargo.lock"),
            r#"version = 3

[[package]]
name = "serde"
version = "1.0.210"
dependencies = [
 "serde_derive",
]

[[package]]
name = "serde_derive"
version = "1.0.210"
"#,
        )
        .expect("write Cargo.lock");

        let report = extract_external_lockfile_graph(tmp.path()).expect("extract lockfiles");
        assert_eq!(report.level, ArchGraphLevel::ExternalDeps);
        assert!(report.edges.iter().any(|e| {
            e.source == "npm:angular-core"
                && e.target == "npm:rxjs"
                && e.kind == ArchEdgeKind::ExternalTransitive
        }));
        assert!(report.edges.iter().any(|e| {
            e.source == "cargo:serde"
                && e.target == "cargo:serde_derive"
                && e.kind == ArchEdgeKind::ExternalTransitive
        }));
    }
}
