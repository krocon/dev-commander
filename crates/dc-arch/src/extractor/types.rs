use super::util::{derive_file_group, edge_kind_label, empty_report, parent_dir};
use crate::algorithms::{finalize_graph_report, is_test_path};
use crate::models::{
    ArchEdge, ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode, ArchNodeKind, LayoutMode,
};
use dc_index::{detect_language, normalize_rel_path};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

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
    let mut name_to_ids: HashMap<String, Vec<String>> = HashMap::new();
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
            let mut in_ctor_parens: i32 = 0;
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
                    name_to_ids
                        .entry(name.clone())
                        .or_default()
                        .push(node_id.clone());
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
                    in_ctor_parens = 0;
                } else if let Some(cap) = ts_iface_re.captures(trimmed)
                    && let Some(name_m) = cap.name("name")
                {
                    pending_decorator = None;
                    pending_selector = None;
                    let name = name_m.as_str().to_string();
                    let node_id = format!("{rel_path}::{name}");
                    name_to_ids
                        .entry(name.clone())
                        .or_default()
                        .push(node_id.clone());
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
                    // Handle single-line AND multi-line Angular DI constructors (`constructor(\n private foo: FooService\n)`).
                    let starts_ctor = trimmed.contains("constructor(")
                        || (trimmed.starts_with("constructor") && trimmed.contains('('));
                    if starts_ctor || in_ctor_parens > 0 {
                        let scan_slice = if starts_ctor {
                            trimmed
                                .find('(')
                                .map(|idx| &trimmed[idx..])
                                .unwrap_or(trimmed)
                        } else {
                            trimmed
                        };
                        for cap in ts_ctor_param_re.captures_iter(scan_slice) {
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
                        for ch in scan_slice.chars() {
                            if ch == '(' {
                                in_ctor_parens += 1;
                            } else if ch == ')' {
                                in_ctor_parens = (in_ctor_parens - 1).max(0);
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
                    in_ctor_parens = 0;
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
                    name_to_ids
                        .entry(name.clone())
                        .or_default()
                        .push(node_id.clone());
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
                    name_to_ids
                        .entry(name.clone())
                        .or_default()
                        .push(node_id.clone());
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
            let Some(found) = resolve_qualified_type_id(name, &pe.source_file, &name_to_ids) else {
                continue;
            };
            found.clone()
        } else {
            pe.source_id
        };
        let Some(target_id) =
            resolve_qualified_type_id(&pe.target_name, &pe.source_file, &name_to_ids)
        else {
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

fn resolve_qualified_type_id<'a>(
    type_name: &str,
    source_file: &str,
    name_to_ids: &'a HashMap<String, Vec<String>>,
) -> Option<&'a String> {
    let candidates = name_to_ids.get(type_name)?;
    if candidates.len() == 1 {
        return candidates.first();
    }
    // 1. Exact same file match (`source_file::TypeName`)
    let same_file = format!("{source_file}::{type_name}");
    if let Some(exact) = candidates.iter().find(|id| **id == same_file) {
        return Some(exact);
    }
    // 2. Same parent directory / workspace package group match
    let src_dir = parent_dir(source_file);
    if !src_dir.is_empty()
        && let Some(sibling) = candidates
            .iter()
            .find(|id| id.starts_with(&format!("{src_dir}/")))
    {
        return Some(sibling);
    }
    let src_group = derive_file_group(source_file);
    if let Some(same_group) = candidates
        .iter()
        .find(|id| derive_file_group(id.split("::").next().unwrap_or("")) == src_group)
    {
        return Some(same_group);
    }
    // Ambiguous identically named type across unrelated modules: refuse false conflation!
    None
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
