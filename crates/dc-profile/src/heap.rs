use crate::models::{HeapConstructorRow, HeapSnapshotDeltaRow, HeapSnapshotReport};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

const UNDEF_NODE: usize = usize::MAX;
const MAX_DOMINATOR_ROUNDS: usize = 64;

#[derive(Debug, Deserialize)]
struct RawHeapSnapshot {
    snapshot: RawHeapHeader,
    #[serde(default)]
    nodes: Vec<u64>,
    #[serde(default)]
    edges: Vec<u64>,
    #[serde(default)]
    strings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawHeapHeader {
    meta: RawHeapMeta,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawHeapMeta {
    node_fields: Vec<String>,
    node_types: Vec<Value>,
    #[serde(default)]
    edge_fields: Vec<String>,
    #[serde(default)]
    edge_types: Vec<Value>,
}

/// Parses a V8 `.heapsnapshot` JSON payload and aggregates shallow & retained bytes per constructor.
pub fn parse_v8_heapsnapshot(json: &str) -> DcResult<HeapSnapshotReport> {
    let raw: RawHeapSnapshot = serde_json::from_str(json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid V8 .heapsnapshot JSON: {err}"),
        )
    })?;

    let node_stride = raw.snapshot.meta.node_fields.len();
    if node_stride == 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "V8 .heapsnapshot snapshot.meta.node_fields is empty",
        ));
    }
    if !raw.nodes.len().is_multiple_of(node_stride) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "V8 .heapsnapshot nodes array length ({}) is not divisible by node_fields count ({node_stride})",
                raw.nodes.len()
            ),
        ));
    }

    let type_offset = find_field_offset(&raw.snapshot.meta.node_fields, "type")?;
    let name_offset = find_field_offset(&raw.snapshot.meta.node_fields, "name")?;
    let self_size_offset = find_field_offset(&raw.snapshot.meta.node_fields, "self_size")?;
    let edge_count_offset = raw
        .snapshot
        .meta
        .node_fields
        .iter()
        .position(|f| f == "edge_count");

    let node_type_names: Vec<String> = raw
        .snapshot
        .meta
        .node_types
        .first()
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| v.as_str().unwrap_or("unknown").to_owned())
                .collect()
        })
        .unwrap_or_default();

    let node_count = raw.nodes.len() / node_stride;
    if node_count == 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "V8 .heapsnapshot contains no heap nodes",
        ));
    }

    let mut shallow_sizes = vec![0u64; node_count];
    let mut constructors = Vec::with_capacity(node_count);
    let mut node_edge_counts = vec![0usize; node_count];
    let mut is_synthetic_root = false;

    for i in 0..node_count {
        let base = i * node_stride;
        let type_idx = raw.nodes[base + type_offset] as usize;
        let name_idx = raw.nodes[base + name_offset] as usize;
        let self_size = raw.nodes[base + self_size_offset];
        let type_name = node_type_names
            .get(type_idx)
            .map(String::as_str)
            .unwrap_or("unknown");
        let raw_name = raw.strings.get(name_idx).map(String::as_str).unwrap_or("");

        if i == 0 && type_name == "synthetic" && self_size == 0 {
            is_synthetic_root = true;
        }

        shallow_sizes[i] = self_size;
        constructors.push(resolve_constructor_name(type_name, raw_name));
        if let Some(ec_off) = edge_count_offset {
            node_edge_counts[i] = raw.nodes[base + ec_off] as usize;
        }
    }

    let (retained_sizes, idom) = compute_retained_sizes(
        node_count,
        node_stride,
        &shallow_sizes,
        &node_edge_counts,
        &raw.edges,
        &raw.snapshot.meta.edge_fields,
        &raw.snapshot.meta.edge_types,
    );

    let dominated_by_same_ctor = compute_same_constructor_dominator_flags(&constructors, &idom);
    let mut agg: HashMap<&str, (u64, u64, u64)> = HashMap::new();
    let mut total_shallow_bytes = 0u64;
    let mut counted_nodes = 0u64;

    for i in 0..node_count {
        if i == 0 && is_synthetic_root {
            continue;
        }
        let ctor = constructors[i].as_str();
        let shallow = shallow_sizes[i];
        let retained = retained_sizes[i];
        total_shallow_bytes = total_shallow_bytes.saturating_add(shallow);
        counted_nodes += 1;

        let entry = agg.entry(ctor).or_insert((0, 0, 0));
        entry.0 = entry.0.saturating_add(shallow);
        if !dominated_by_same_ctor[i] {
            entry.1 = entry.1.saturating_add(retained);
        }
        entry.2 = entry.2.saturating_add(1);
    }

    let mut rows: Vec<HeapConstructorRow> = agg
        .into_iter()
        .map(
            |(name, (shallow_bytes, retained_bytes, object_count))| HeapConstructorRow {
                constructor_name: name.to_owned(),
                shallow_bytes,
                retained_bytes,
                object_count,
            },
        )
        .collect();

    rows.sort_by(|a, b| {
        b.retained_bytes
            .cmp(&a.retained_bytes)
            .then_with(|| b.shallow_bytes.cmp(&a.shallow_bytes))
            .then_with(|| a.constructor_name.cmp(&b.constructor_name))
    });

    let total_retained_bytes = if is_synthetic_root {
        retained_sizes[0].max(total_shallow_bytes)
    } else {
        total_shallow_bytes
    };

    Ok(HeapSnapshotReport {
        title: raw
            .snapshot
            .title
            .unwrap_or_else(|| "V8 Heap Snapshot".to_owned()),
        total_nodes: counted_nodes,
        total_shallow_bytes,
        total_retained_bytes,
        constructors: rows,
    })
}

/// Compares two heap snapshots (`after - before`) and flags suspected memory leaks
/// whenever a constructor shows both positive `delta_retained_bytes` and growing `delta_objects`.
#[must_use]
pub fn compare_heap_snapshots(
    before: &HeapSnapshotReport,
    after: &HeapSnapshotReport,
) -> Vec<HeapSnapshotDeltaRow> {
    let before_map: BTreeMap<&str, &HeapConstructorRow> = before
        .constructors
        .iter()
        .map(|row| (row.constructor_name.as_str(), row))
        .collect();
    let after_map: BTreeMap<&str, &HeapConstructorRow> = after
        .constructors
        .iter()
        .map(|row| (row.constructor_name.as_str(), row))
        .collect();

    let mut names: Vec<&str> = before_map.keys().chain(after_map.keys()).copied().collect();
    names.sort_unstable();
    names.dedup();

    let mut deltas: Vec<HeapSnapshotDeltaRow> = names
        .into_iter()
        .map(|name| {
            let b = before_map.get(name).copied();
            let a = after_map.get(name).copied();
            let b_obj = b.map_or(0, |r| r.object_count) as i64;
            let a_obj = a.map_or(0, |r| r.object_count) as i64;
            let b_shallow = b.map_or(0, |r| r.shallow_bytes) as i64;
            let a_shallow = a.map_or(0, |r| r.shallow_bytes) as i64;
            let b_retained = b.map_or(0, |r| r.retained_bytes) as i64;
            let a_retained = a.map_or(0, |r| r.retained_bytes) as i64;

            let delta_objects = a_obj - b_obj;
            let delta_shallow_bytes = a_shallow - b_shallow;
            let delta_retained_bytes = a_retained - b_retained;
            let is_suspected_leak = delta_retained_bytes > 0 && delta_objects > 0;

            HeapSnapshotDeltaRow {
                constructor_name: name.to_owned(),
                delta_objects,
                delta_shallow_bytes,
                delta_retained_bytes,
                is_suspected_leak,
            }
        })
        .collect();

    deltas.sort_by(|a, b| {
        b.is_suspected_leak
            .cmp(&a.is_suspected_leak)
            .then_with(|| b.delta_retained_bytes.cmp(&a.delta_retained_bytes))
            .then_with(|| b.delta_objects.cmp(&a.delta_objects))
            .then_with(|| a.constructor_name.cmp(&b.constructor_name))
    });

    deltas
}

/// Returns a deterministic before/after heap snapshot pair illustrating suspected leak detection.
#[must_use]
pub fn mock_heap_snapshot_pair() -> (HeapSnapshotReport, HeapSnapshotReport) {
    let before = HeapSnapshotReport {
        title: "Snapshot A (Baseline)".to_owned(),
        total_nodes: 1_540,
        total_shallow_bytes: 1_842_000,
        total_retained_bytes: 4_120_000,
        constructors: vec![
            HeapConstructorRow {
                constructor_name: "RopeChunk".to_owned(),
                shallow_bytes: 980_000,
                retained_bytes: 2_100_000,
                object_count: 620,
            },
            HeapConstructorRow {
                constructor_name: "DetachedDomNode".to_owned(),
                shallow_bytes: 24_000,
                retained_bytes: 180_000,
                object_count: 15,
            },
            HeapConstructorRow {
                constructor_name: "EventListenerClosure".to_owned(),
                shallow_bytes: 16_000,
                retained_bytes: 96_000,
                object_count: 40,
            },
            HeapConstructorRow {
                constructor_name: "TempParseBuffer".to_owned(),
                shallow_bytes: 512_000,
                retained_bytes: 1_024_000,
                object_count: 64,
            },
            HeapConstructorRow {
                constructor_name: "(string)".to_owned(),
                shallow_bytes: 310_000,
                retained_bytes: 720_000,
                object_count: 801,
            },
        ],
    };

    let after = HeapSnapshotReport {
        title: "Snapshot B (After 50 Tab Switches)".to_owned(),
        total_nodes: 1_908,
        total_shallow_bytes: 2_014_000,
        total_retained_bytes: 5_290_000,
        constructors: vec![
            HeapConstructorRow {
                constructor_name: "RopeChunk".to_owned(),
                shallow_bytes: 980_000,
                retained_bytes: 2_100_000,
                object_count: 620,
            },
            HeapConstructorRow {
                constructor_name: "DetachedDomNode".to_owned(),
                shallow_bytes: 264_000,
                retained_bytes: 1_620_000,
                object_count: 165,
            },
            HeapConstructorRow {
                constructor_name: "EventListenerClosure".to_owned(),
                shallow_bytes: 120_000,
                retained_bytes: 616_000,
                object_count: 290,
            },
            HeapConstructorRow {
                constructor_name: "TempParseBuffer".to_owned(),
                shallow_bytes: 340_000,
                retained_bytes: 512_000,
                object_count: 32,
            },
            HeapConstructorRow {
                constructor_name: "(string)".to_owned(),
                shallow_bytes: 310_000,
                retained_bytes: 720_000,
                object_count: 801,
            },
        ],
    };

    (before, after)
}

fn find_field_offset(fields: &[String], target: &str) -> DcResult<usize> {
    fields.iter().position(|f| f == target).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("V8 .heapsnapshot snapshot.meta.node_fields missing '{target}'"),
        )
    })
}

fn resolve_constructor_name(type_name: &str, raw_name: &str) -> String {
    match type_name {
        "string" | "concatenated string" | "sliced string" => "(string)".to_owned(),
        "code" => "(compiled code)".to_owned(),
        "array" => {
            if raw_name.trim().is_empty() {
                "(array)".to_owned()
            } else {
                raw_name.to_owned()
            }
        }
        _ => {
            if raw_name.trim().is_empty() {
                format!("({type_name})")
            } else {
                raw_name.to_owned()
            }
        }
    }
}

fn compute_retained_sizes(
    node_count: usize,
    node_stride: usize,
    shallow_sizes: &[u64],
    node_edge_counts: &[usize],
    edges: &[u64],
    edge_fields: &[String],
    edge_types: &[Value],
) -> (Vec<u64>, Vec<usize>) {
    let mut retained = shallow_sizes.to_vec();
    let mut idom = vec![UNDEF_NODE; node_count];

    let edge_stride = edge_fields.len();
    if edges.is_empty() || edge_stride == 0 || !edges.len().is_multiple_of(edge_stride) {
        return (retained, idom);
    }

    let Some(edge_type_off) = edge_fields.iter().position(|f| f == "type") else {
        return (retained, idom);
    };
    let Some(to_node_off) = edge_fields.iter().position(|f| f == "to_node") else {
        return (retained, idom);
    };

    let weak_type_idx = edge_types
        .first()
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().position(|v| v.as_str() == Some("weak")));

    // Build outgoing adjacency lists from flat V8 edges array.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut edge_cursor = 0usize;
    let total_edges = edges.len() / edge_stride;

    for (u, &count) in node_edge_counts.iter().enumerate() {
        for _ in 0..count {
            if edge_cursor >= total_edges {
                break;
            }
            let base = edge_cursor * edge_stride;
            edge_cursor += 1;

            let etype = edges[base + edge_type_off] as usize;
            if weak_type_idx == Some(etype) {
                continue;
            }
            let raw_to = edges[base + to_node_off] as usize;
            if raw_to.is_multiple_of(node_stride) {
                let target = raw_to / node_stride;
                if target < node_count && target != u {
                    adj[u].push(target);
                }
            }
        }
    }

    // Iterative DFS from root node 0 to obtain postorder -> reverse postorder (RPO).
    let mut visited = vec![false; node_count];
    let mut postorder = Vec::with_capacity(node_count);
    let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
    visited[0] = true;

    while let Some((u, next_child)) = stack.pop() {
        if next_child < adj[u].len() {
            stack.push((u, next_child + 1));
            let v = adj[u][next_child];
            if !visited[v] {
                visited[v] = true;
                stack.push((v, 0));
            }
        } else {
            postorder.push(u);
        }
    }

    let mut rpo = postorder;
    rpo.reverse();

    let mut rpo_rank = vec![UNDEF_NODE; node_count];
    for (rank, &node) in rpo.iter().enumerate() {
        rpo_rank[node] = rank;
    }

    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for &u in &rpo {
        for &v in &adj[u] {
            if rpo_rank[v] != UNDEF_NODE {
                preds[v].push(u);
            }
        }
    }

    // Cooper-Harvey-Kennedy iterative dominator algorithm (converges cleanly on arbitrary depths).
    idom[0] = 0;
    let max_rounds = node_count.saturating_add(2).max(MAX_DOMINATOR_ROUNDS);
    for _ in 0..max_rounds {
        let mut changed = false;
        for &b in rpo.iter().skip(1) {
            let mut new_idom = UNDEF_NODE;
            for &p in &preds[b] {
                if idom[p] != UNDEF_NODE {
                    new_idom = if new_idom == UNDEF_NODE {
                        p
                    } else {
                        intersect_dominators(p, new_idom, &idom, &rpo_rank)
                    };
                }
            }
            if new_idom != UNDEF_NODE && idom[b] != new_idom {
                idom[b] = new_idom;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Accumulate retained sizes bottom-up along the dominator tree (reverse RPO = postorder).
    for &u in rpo.iter().rev() {
        if u != 0 {
            let parent = idom[u];
            if parent != UNDEF_NODE && parent != u {
                retained[parent] = retained[parent].saturating_add(retained[u]);
            }
        }
    }

    (retained, idom)
}

fn intersect_dominators(mut b1: usize, mut b2: usize, idom: &[usize], rpo_rank: &[usize]) -> usize {
    let mut guard = 0usize;
    let limit = idom.len().saturating_add(1);
    while b1 != b2 && guard < limit {
        guard += 1;
        while rpo_rank[b1] > rpo_rank[b2] {
            let next = idom[b1];
            if next == UNDEF_NODE || next == b1 {
                return 0;
            }
            b1 = next;
        }
        while rpo_rank[b2] > rpo_rank[b1] {
            let next = idom[b2];
            if next == UNDEF_NODE || next == b2 {
                return 0;
            }
            b2 = next;
        }
    }
    b1
}

/// Computes `dominated_by_same_ctor[node]` for all nodes in a single O(N) iterative DFS
/// over the dominator tree instead of an O(N^2) upward walk per node.
fn compute_same_constructor_dominator_flags(constructors: &[String], idom: &[usize]) -> Vec<bool> {
    let n = constructors.len();
    let mut flags = vec![false; n];
    if n == 0 {
        return flags;
    }

    let mut dom_children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (node, &parent) in idom.iter().enumerate().take(n).skip(1) {
        if parent != UNDEF_NODE && parent != node && parent < n {
            dom_children[parent].push(node);
        }
    }

    // Iterative enter/exit DFS starting from root `0` (excluding root `0` itself from same-ctor matching).
    let mut ancestor_counts: HashMap<&str, usize> = HashMap::new();
    let mut stack: Vec<(usize, bool)> = Vec::with_capacity(n.min(256));
    for &child in dom_children[0].iter().rev() {
        stack.push((child, false));
    }

    while let Some((node, exiting)) = stack.pop() {
        let ctor = constructors[node].as_str();
        if exiting {
            if let Some(cnt) = ancestor_counts.get_mut(ctor) {
                if *cnt <= 1 {
                    ancestor_counts.remove(ctor);
                } else {
                    *cnt -= 1;
                }
            }
            continue;
        }

        if ancestor_counts.contains_key(ctor) {
            flags[node] = true;
        }
        *ancestor_counts.entry(ctor).or_insert(0) += 1;
        stack.push((node, true));
        for &child in dom_children[node].iter().rev() {
            stack.push((child, false));
        }
    }

    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_V8_HEAPSNAPSHOT: &str = r#"{
        "snapshot": {
            "meta": {
                "node_fields": ["type", "name", "id", "self_size", "edge_count", "trace_node_id", "detachedness"],
                "node_types": [
                    ["hidden", "array", "string", "object", "code", "closure", "regexp", "number", "native", "synthetic"],
                    "string", "number", "number", "number", "number", "number"
                ],
                "edge_fields": ["type", "name_or_index", "to_node"],
                "edge_types": [
                    ["context", "element", "property", "internal", "hidden", "shortcut", "weak"],
                    "string_or_number",
                    "node"
                ]
            },
            "title": "Editor Tab Heap"
        },
        "nodes": [
            9, 0, 1, 0,   2, 0, 0,
            3, 1, 2, 128, 1, 0, 0,
            2, 2, 3, 4096, 0, 0, 0,
            3, 3, 4, 64,  0, 0, 0
        ],
        "edges": [
            1, 0, 7,
            1, 1, 21,
            2, 4, 14
        ],
        "strings": [
            "(GC roots)",
            "EditorBuffer",
            "large rope text",
            "DetachedDomNode",
            "content"
        ]
    }"#;

    #[test]
    fn parses_v8_heapsnapshot_and_computes_dominator_retained_sizes() {
        let report = parse_v8_heapsnapshot(SAMPLE_V8_HEAPSNAPSHOT).expect("parse heapsnapshot");
        assert_eq!(report.title, "Editor Tab Heap");
        assert_eq!(report.total_nodes, 3);
        assert_eq!(report.total_shallow_bytes, 128 + 4096 + 64);

        // EditorBuffer (shallow 128) exclusively retains the 4096-byte string -> retained = 4224
        let buffer = report
            .constructors
            .iter()
            .find(|c| c.constructor_name == "EditorBuffer")
            .expect("EditorBuffer row");
        assert_eq!(buffer.object_count, 1);
        assert_eq!(buffer.shallow_bytes, 128);
        assert_eq!(buffer.retained_bytes, 4224);

        let string_row = report
            .constructors
            .iter()
            .find(|c| c.constructor_name == "(string)")
            .expect("(string) row");
        assert_eq!(string_row.shallow_bytes, 4096);
        assert_eq!(string_row.retained_bytes, 4096);

        let detached = report
            .constructors
            .iter()
            .find(|c| c.constructor_name == "DetachedDomNode")
            .expect("DetachedDomNode row");
        assert_eq!(detached.retained_bytes, 64);
    }

    #[test]
    fn compares_heap_snapshots_and_flags_suspected_leaks() {
        let (before, after) = mock_heap_snapshot_pair();
        let deltas = compare_heap_snapshots(&before, &after);

        let detached = deltas
            .iter()
            .find(|d| d.constructor_name == "DetachedDomNode")
            .expect("DetachedDomNode delta");
        assert_eq!(detached.delta_objects, 150);
        assert_eq!(detached.delta_retained_bytes, 1_440_000);
        assert!(detached.is_suspected_leak);

        let closure = deltas
            .iter()
            .find(|d| d.constructor_name == "EventListenerClosure")
            .expect("EventListenerClosure delta");
        assert!(closure.is_suspected_leak);

        let rope = deltas
            .iter()
            .find(|d| d.constructor_name == "RopeChunk")
            .expect("RopeChunk delta");
        assert_eq!(rope.delta_objects, 0);
        assert!(!rope.is_suspected_leak);

        let temp = deltas
            .iter()
            .find(|d| d.constructor_name == "TempParseBuffer")
            .expect("TempParseBuffer delta");
        assert!(temp.delta_retained_bytes < 0);
        assert!(!temp.is_suspected_leak);

        // Suspected leaks must be sorted first
        assert!(deltas[0].is_suspected_leak);
        assert_eq!(deltas[0].constructor_name, "DetachedDomNode");
    }

    #[test]
    fn handles_shared_diamond_references_weak_edges_and_node_only_snapshots() {
        // Diamond graph: root(0) -> HolderA(1) & HolderB(2), both strongly reference SharedBuf(3).
        // HolderA also has a weak edge to WeakTarget(4), while root holds WeakTarget strongly.
        // Dominator of SharedBuf is root(0), so neither HolderA nor HolderB retains SharedBuf!
        let diamond = r#"{
            "snapshot": {
                "meta": {
                    "node_fields": ["type", "name", "id", "self_size", "edge_count"],
                    "node_types": [
                        ["synthetic", "object", "string"],
                        "string", "number", "number", "number"
                    ],
                    "edge_fields": ["type", "name_or_index", "to_node"],
                    "edge_types": [
                        ["property", "weak"],
                        "string_or_number",
                        "node"
                    ]
                }
            },
            "nodes": [
                0, 0, 1, 0,    3,
                1, 1, 2, 100,  2,
                1, 2, 3, 200,  1,
                2, 3, 4, 1000, 0,
                1, 4, 5, 50,   0
            ],
            "edges": [
                0, 0, 5,
                0, 0, 10,
                0, 0, 20,
                0, 0, 15,
                1, 0, 20,
                0, 0, 15
            ],
            "strings": ["(root)", "HolderA", "HolderB", "shared", "WeakTarget"]
        }"#;
        let report = parse_v8_heapsnapshot(diamond).expect("parse diamond snapshot");
        let a = report
            .constructors
            .iter()
            .find(|c| c.constructor_name == "HolderA")
            .expect("HolderA");
        let b = report
            .constructors
            .iter()
            .find(|c| c.constructor_name == "HolderB")
            .expect("HolderB");
        assert_eq!(
            a.retained_bytes, 100,
            "shared child must not be retained by HolderA"
        );
        assert_eq!(
            b.retained_bytes, 200,
            "shared child must not be retained by HolderB"
        );

        // Node-only snapshot (no edges) falls back cleanly to shallow == retained
        let node_only = r#"{
            "snapshot": {
                "meta": {
                    "node_fields": ["type", "name", "self_size"],
                    "node_types": [["object", "string"], "string", "number"]
                }
            },
            "nodes": [0, 0, 256, 1, 1, 512],
            "strings": ["CacheEntry", "payload"]
        }"#;
        let fallback = parse_v8_heapsnapshot(node_only).expect("parse node-only snapshot");
        assert_eq!(fallback.total_nodes, 2);
        assert_eq!(fallback.total_shallow_bytes, 768);
    }

    #[test]
    fn rejects_malformed_heapsnapshot_inputs() {
        assert!(parse_v8_heapsnapshot("not json").is_err());
        assert!(
            parse_v8_heapsnapshot(
                r#"{"snapshot":{"meta":{"node_fields":["type","name","self_size"],"node_types":[[]]}},"nodes":[0,0]}"#
            )
            .is_err()
        );
    }
}
