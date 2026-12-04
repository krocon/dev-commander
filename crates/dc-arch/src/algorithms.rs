use crate::models::{
    ArchBoundaryRule, ArchBoundaryViolation, ArchEdge, ArchGraphLevel, ArchGraphReport, ArchNode,
    CouplingMetric, CycleGroup, ImpactAnalysisReport, LayoutMode,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::f64::consts::TAU;
use std::path::Path;

/// Workspace-relative location of declarative architecture boundary rules.
pub const ARCH_RULES_REL_PATH: &str = ".dev-commander/arch-rules.json";

const LAYER_SPACING_X: f64 = 260.0;
const NODE_SPACING_Y: f64 = 96.0;
const CANVAS_MARGIN: f64 = 60.0;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ArchRulesFile {
    List(Vec<ArchBoundaryRule>),
    Wrapped { rules: Vec<ArchBoundaryRule> },
}

/// Detects all strongly connected cyclic components using iterative Tarjan's SCC algorithm
/// and computes a concrete closed cycle path (`A -> B -> ... -> A`) for each cycle group.
pub fn detect_cycles(nodes: &[ArchNode], edges: &[ArchEdge]) -> Vec<CycleGroup> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }

    let id_to_idx: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut has_self_loop = vec![false; n];
    for edge in edges {
        if let (Some(&u), Some(&v)) = (
            id_to_idx.get(edge.source.as_str()),
            id_to_idx.get(edge.target.as_str()),
        ) {
            if u == v {
                has_self_loop[u] = true;
            }
            adj[u].push(v);
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_unstable();
        neighbors.dedup();
    }

    let sccs = tarjan_scc_iterative(n, &adj);
    let mut cycles: Vec<CycleGroup> = Vec::new();

    for mut scc in sccs {
        let is_cycle = scc.len() > 1 || (scc.len() == 1 && has_self_loop[scc[0]]);
        if !is_cycle {
            continue;
        }
        scc.sort_by(|&a, &b| nodes[a].id.cmp(&nodes[b].id));
        let scc_set: HashSet<usize> = scc.iter().copied().collect();
        let start = scc[0];
        let cycle_indices = find_shortest_cycle_in_scc(start, &scc_set, &adj);

        let member_ids: Vec<String> = scc.iter().map(|&idx| nodes[idx].id.clone()).collect();
        let path: Vec<String> = cycle_indices
            .iter()
            .map(|&idx| nodes[idx].id.clone())
            .collect();
        let length = path.len().saturating_sub(1);

        cycles.push(CycleGroup {
            id: String::new(),
            nodes: member_ids,
            path,
            length,
        });
    }

    cycles.sort_by(|a, b| a.length.cmp(&b.length).then_with(|| a.nodes.cmp(&b.nodes)));
    for (idx, cycle) in cycles.iter_mut().enumerate() {
        cycle.id = format!("cycle-{}", idx + 1);
    }
    cycles
}

/// Computes Fan-In (`Ca`), Fan-Out (`Ce`), Instability (`Ce / (Ca + Ce)`), topological depth,
/// and hub classification for every node in the graph.
pub fn compute_coupling_metrics(nodes: &[ArchNode], edges: &[ArchEdge]) -> Vec<CouplingMetric> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }

    let id_to_idx: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();

    let mut outgoing: Vec<HashSet<usize>> = vec![HashSet::new(); n];
    let mut incoming: Vec<HashSet<usize>> = vec![HashSet::new(); n];

    for edge in edges {
        if let (Some(&u), Some(&v)) = (
            id_to_idx.get(edge.source.as_str()),
            id_to_idx.get(edge.target.as_str()),
        ) && u != v
        {
            outgoing[u].insert(v);
            incoming[v].insert(u);
        }
    }

    let adj_vec: Vec<Vec<usize>> = outgoing
        .iter()
        .map(|set| {
            let mut v: Vec<usize> = set.iter().copied().collect();
            v.sort_unstable();
            v
        })
        .collect();
    let depths = compute_condensed_depths(n, &adj_vec);

    let totals: Vec<usize> = (0..n)
        .map(|i| incoming[i].len() + outgoing[i].len())
        .collect();
    let mean = totals.iter().sum::<usize>() as f64 / n as f64;
    let variance = totals
        .iter()
        .map(|&t| {
            let d = t as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n as f64;
    let stddev = variance.sqrt();
    let statistical_hub_threshold = (mean + 1.5 * stddev).ceil().max(6.0) as usize;

    let mut metrics = Vec::with_capacity(n);
    for (i, node) in nodes.iter().enumerate() {
        let fan_in = incoming[i].len();
        let fan_out = outgoing[i].len();
        let total = fan_in + fan_out;
        let instability = if total == 0 {
            0.0
        } else {
            ((fan_out as f64 / total as f64) * 10_000.0).round() / 10_000.0
        };
        let is_hub =
            (fan_in >= 2 && fan_out >= 2 && total >= 5) || total >= statistical_hub_threshold;
        metrics.push(CouplingMetric {
            node_id: node.id.clone(),
            label: node.label.clone(),
            fan_in,
            fan_out,
            instability,
            depth: depths[i],
            is_hub,
        });
    }

    metrics.sort_by(|a, b| {
        (b.fan_in + b.fan_out)
            .cmp(&(a.fan_in + a.fan_out))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    metrics
}

/// Computes direct and transitive upstream dependents and affected test files for `target_node_id`.
pub fn compute_impact_analysis(
    target_node_id: &str,
    nodes: &[ArchNode],
    edges: &[ArchEdge],
) -> ImpactAnalysisReport {
    let node_map: HashMap<&str, &ArchNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    // Reverse graph: `depended_on -> [dependents]`.
    let mut reverse_adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in edges {
        if edge.source != edge.target {
            reverse_adj
                .entry(edge.target.as_str())
                .or_default()
                .push(edge.source.as_str());
        }
    }

    let mut direct_set: BTreeSet<String> = BTreeSet::new();
    if let Some(preds) = reverse_adj.get(target_node_id) {
        for &p in preds {
            direct_set.insert(p.to_string());
        }
    }

    let mut visited: HashSet<&str> = HashSet::new();
    visited.insert(target_node_id);
    let mut queue: VecDeque<&str> = VecDeque::new();
    queue.push_back(target_node_id);

    let mut transitive_set: BTreeSet<String> = BTreeSet::new();
    while let Some(curr) = queue.pop_front() {
        if let Some(preds) = reverse_adj.get(curr) {
            for &pred in preds {
                if visited.insert(pred) {
                    transitive_set.insert(pred.to_string());
                    queue.push_back(pred);
                }
            }
        }
    }

    let mut affected_packages: BTreeSet<String> = BTreeSet::new();
    let mut affected_tests: BTreeSet<String> = BTreeSet::new();

    if let Some(target_node) = node_map.get(target_node_id) {
        if !target_node.group.is_empty() {
            affected_packages.insert(target_node.group.clone());
        }
        if is_test_node(target_node) {
            affected_tests.insert(target_node.id.clone());
        }
    }

    for dep_id in &transitive_set {
        if let Some(node) = node_map.get(dep_id.as_str()) {
            if !node.group.is_empty() {
                affected_packages.insert(node.group.clone());
            }
            if is_test_node(node) {
                affected_tests.insert(node.id.clone());
            }
        } else if is_test_path(dep_id) {
            affected_tests.insert(dep_id.clone());
        }
    }

    let denom = nodes.len().saturating_sub(1).max(1) as f64;
    let impact_score = ((transitive_set.len() as f64 / denom) * 10_000.0).round() / 100.0;

    ImpactAnalysisReport {
        target_node_id: target_node_id.to_string(),
        direct_dependents: direct_set.into_iter().collect(),
        transitive_dependents: transitive_set.into_iter().collect(),
        affected_packages: affected_packages.into_iter().collect(),
        affected_tests: affected_tests.into_iter().collect(),
        impact_score,
    }
}

/// Loads declarative architecture boundary rules from `<root>/.dev-commander/arch-rules.json`.
///
/// Returns an empty vector if the rules file does not exist.
pub fn load_arch_rules(root: &Path) -> DcResult<Vec<ArchBoundaryRule>> {
    let rules_path = root.join(ARCH_RULES_REL_PATH);
    if !rules_path.exists() {
        return Ok(Vec::new());
    }
    let raw =
        std::fs::read_to_string(&rules_path).map_err(|err| DcError::from_io(err, &rules_path))?;
    let parsed: ArchRulesFile = serde_json::from_str(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid architecture rules JSON: {err}"),
            &rules_path,
        )
    })?;
    Ok(match parsed {
        ArchRulesFile::List(rules) => rules,
        ArchRulesFile::Wrapped { rules } => rules,
    })
}

/// Validates all graph edges against declarative boundary rules.
///
/// An edge matching a forbid rule (`allow == false`) produces a violation unless explicitly
/// exempted by a matching allow rule (`allow == true`).
pub fn validate_boundaries(
    nodes: &[ArchNode],
    edges: &[ArchEdge],
    rules: &[ArchBoundaryRule],
) -> Vec<ArchBoundaryViolation> {
    if rules.is_empty() || edges.is_empty() {
        return Vec::new();
    }

    let node_map: HashMap<&str, &ArchNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let allow_rules: Vec<&ArchBoundaryRule> = rules.iter().filter(|r| r.allow).collect();
    let forbid_rules: Vec<&ArchBoundaryRule> = rules.iter().filter(|r| !r.allow).collect();

    let mut violations = Vec::new();
    for edge in edges {
        let src_node = node_map.get(edge.source.as_str()).copied();
        let dst_node = node_map.get(edge.target.as_str()).copied();

        let is_explicitly_allowed = allow_rules.iter().any(|rule| {
            node_matches_pattern(&edge.source, src_node, &rule.from_pattern)
                && node_matches_pattern(&edge.target, dst_node, &rule.to_pattern)
        });
        if is_explicitly_allowed {
            continue;
        }

        for rule in &forbid_rules {
            if node_matches_pattern(&edge.source, src_node, &rule.from_pattern)
                && node_matches_pattern(&edge.target, dst_node, &rule.to_pattern)
            {
                let desc = rule
                    .description
                    .as_deref()
                    .filter(|d| !d.is_empty())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                violations.push(ArchBoundaryViolation {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    severity: rule.severity.clone(),
                    source: edge.source.clone(),
                    target: edge.target.clone(),
                    source_file: edge.source_file.clone(),
                    line: edge.line,
                    message: format!(
                        "Boundary violation [{}]: `{}` must not depend on `{}`{desc}",
                        rule.name, edge.source, edge.target
                    ),
                });
            }
        }
    }

    violations.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    violations
}

/// Assigns deterministic Sugiyama-style layered `(x, y)` coordinates and `layer` indices
/// using Tarjan SCC condensation, longest-path layering, and 2-pass barycenter crossing reduction.
pub fn compute_layered_positions(nodes: &mut [ArchNode], edges: &[ArchEdge]) {
    let n = nodes.len();
    if n == 0 {
        return;
    }

    let id_to_idx: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.clone(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut rev_adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(&edge.source), id_to_idx.get(&edge.target))
            && u != v
        {
            adj[u].push(v);
            rev_adj[v].push(u);
        }
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }
    for list in &mut rev_adj {
        list.sort_unstable();
        list.dedup();
    }

    let depths = compute_condensed_depths(n, &adj);
    let max_layer = depths.iter().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_layer + 1];
    for (idx, &layer) in depths.iter().enumerate() {
        nodes[idx].layer = layer;
        layers[layer].push(idx);
    }

    // Initial deterministic order inside each layer.
    for layer_nodes in &mut layers {
        layer_nodes.sort_by(|&a, &b| {
            nodes[a]
                .group
                .cmp(&nodes[b].group)
                .then_with(|| nodes[a].id.cmp(&nodes[b].id))
        });
    }

    // Track per-node slot index for barycenter ordering.
    let mut slot_pos = vec![0usize; n];
    let update_slots = |layers: &[Vec<usize>], slot_pos: &mut [usize]| {
        for layer_nodes in layers {
            for (slot, &node_idx) in layer_nodes.iter().enumerate() {
                slot_pos[node_idx] = slot;
            }
        }
    };
    update_slots(&layers, &mut slot_pos);

    // 2-pass barycenter crossing reduction (forward sweep then backward sweep).
    for _pass in 0..2 {
        for (layer, layer_nodes) in layers.iter_mut().enumerate().skip(1) {
            let mut scored: Vec<(f64, usize)> = layer_nodes
                .iter()
                .map(|&u| {
                    let preds: Vec<usize> = rev_adj[u]
                        .iter()
                        .copied()
                        .filter(|&p| depths[p] < layer)
                        .collect();
                    let bary = if preds.is_empty() {
                        slot_pos[u] as f64
                    } else {
                        preds.iter().map(|&p| slot_pos[p] as f64).sum::<f64>() / preds.len() as f64
                    };
                    (bary, u)
                })
                .collect();
            scored.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| nodes[a.1].group.cmp(&nodes[b.1].group))
                    .then_with(|| nodes[a.1].id.cmp(&nodes[b.1].id))
            });
            *layer_nodes = scored.into_iter().map(|(_, u)| u).collect();
            for (slot, &u) in layer_nodes.iter().enumerate() {
                slot_pos[u] = slot;
            }
        }

        let num_layers = layers.len();
        for (layer, layer_nodes) in layers
            .iter_mut()
            .enumerate()
            .take(num_layers.saturating_sub(1))
            .rev()
        {
            let mut scored: Vec<(f64, usize)> = layer_nodes
                .iter()
                .map(|&u| {
                    let succs: Vec<usize> = adj[u]
                        .iter()
                        .copied()
                        .filter(|&s| depths[s] > layer)
                        .collect();
                    let bary = if succs.is_empty() {
                        slot_pos[u] as f64
                    } else {
                        succs.iter().map(|&s| slot_pos[s] as f64).sum::<f64>() / succs.len() as f64
                    };
                    (bary, u)
                })
                .collect();
            scored.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| nodes[a.1].group.cmp(&nodes[b.1].group))
                    .then_with(|| nodes[a.1].id.cmp(&nodes[b.1].id))
            });
            *layer_nodes = scored.into_iter().map(|(_, u)| u).collect();
            for (slot, &u) in layer_nodes.iter().enumerate() {
                slot_pos[u] = slot;
            }
        }
    }

    let max_layer_height = layers.iter().map(Vec::len).max().unwrap_or(1) as f64;
    let total_height = (max_layer_height - 1.0).max(0.0) * NODE_SPACING_Y;

    for (layer_idx, layer_nodes) in layers.iter().enumerate() {
        let count = layer_nodes.len();
        let layer_height = (count.saturating_sub(1) as f64) * NODE_SPACING_Y;
        let y_offset = CANVAS_MARGIN + (total_height - layer_height) * 0.5;
        let x = CANVAS_MARGIN + (layer_idx as f64) * LAYER_SPACING_X;

        for (slot, &node_idx) in layer_nodes.iter().enumerate() {
            nodes[node_idx].x = (x * 10.0).round() / 10.0;
            nodes[node_idx].y = ((y_offset + (slot as f64) * NODE_SPACING_Y) * 10.0).round() / 10.0;
        }
    }
}

/// Assigns deterministic cluster-grid coordinates grouped by `node.group`.
pub fn compute_clustered_positions(nodes: &mut [ArchNode], edges: &[ArchEdge]) {
    compute_layered_positions(nodes, edges);
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        groups.entry(node.group.clone()).or_default().push(i);
    }

    let group_cols = (groups.len() as f64).sqrt().ceil().max(1.0) as usize;
    let cluster_width = 540.0;
    let cluster_height = 420.0;

    for (g_idx, indices) in groups.values().enumerate() {
        let col = g_idx % group_cols;
        let row = g_idx / group_cols;
        let origin_x = CANVAS_MARGIN + (col as f64) * cluster_width;
        let origin_y = CANVAS_MARGIN + (row as f64) * cluster_height;

        let inner_cols = (indices.len() as f64).sqrt().ceil().max(1.0) as usize;
        for (slot, &node_idx) in indices.iter().enumerate() {
            let ic = slot % inner_cols;
            let ir = slot / inner_cols;
            nodes[node_idx].x = origin_x + (ic as f64) * 210.0;
            nodes[node_idx].y = origin_y + (ir as f64) * 84.0;
        }
    }
}

/// Assigns concentric radial coordinates centered on `center_id` (or the highest-degree node).
pub fn compute_radial_positions(
    nodes: &mut [ArchNode],
    edges: &[ArchEdge],
    center_id: Option<&str>,
) {
    let n = nodes.len();
    if n == 0 {
        return;
    }

    let id_to_idx: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.clone(), i))
        .collect();
    let mut undirected: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(&edge.source), id_to_idx.get(&edge.target))
            && u != v
        {
            undirected[u].push(v);
            undirected[v].push(u);
        }
    }

    let center_idx = center_id
        .and_then(|id| id_to_idx.get(id).copied())
        .unwrap_or_else(|| (0..n).max_by_key(|&i| undirected[i].len()).unwrap_or(0));

    let mut ring: Vec<Option<usize>> = vec![None; n];
    let mut queue = VecDeque::new();
    ring[center_idx] = Some(0);
    queue.push_back(center_idx);
    while let Some(u) = queue.pop_front() {
        let next_ring = ring[u].unwrap_or(0) + 1;
        for &v in &undirected[u] {
            if ring[v].is_none() {
                ring[v] = Some(next_ring);
                queue.push_back(v);
            }
        }
    }

    let max_connected_ring = ring.iter().flatten().copied().max().unwrap_or(0);
    let disconnected_ring = max_connected_ring + 1;
    let mut rings: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, r) in ring.into_iter().enumerate() {
        let level = r.unwrap_or(disconnected_ring);
        nodes[i].layer = level;
        rings.entry(level).or_default().push(i);
    }

    let center_xy = 600.0;
    for (r, members) in rings {
        if r == 0 {
            for idx in members {
                nodes[idx].x = center_xy;
                nodes[idx].y = center_xy;
            }
            continue;
        }
        let radius = (r as f64) * 220.0;
        let count = members.len().max(1) as f64;
        for (pos, idx) in members.into_iter().enumerate() {
            let angle = (pos as f64 / count) * TAU;
            nodes[idx].x = ((center_xy + radius * angle.cos()) * 10.0).round() / 10.0;
            nodes[idx].y = ((center_xy + radius * angle.sin()) * 10.0).round() / 10.0;
        }
    }
}

/// Runs cycle detection, boundary validation, coupling metrics, and layout over raw nodes & edges.
pub fn finalize_graph_report(
    level: ArchGraphLevel,
    layout: LayoutMode,
    mut nodes: Vec<ArchNode>,
    mut edges: Vec<ArchEdge>,
    rules: &[ArchBoundaryRule],
) -> ArchGraphReport {
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    edges.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.id.cmp(&b.id))
    });

    let cycles = detect_cycles(&nodes, &edges);
    let mut cycle_node_set: HashSet<&str> = HashSet::new();
    let mut cycle_scc_of: HashMap<&str, usize> = HashMap::new();
    for (scc_idx, cycle) in cycles.iter().enumerate() {
        for node_id in &cycle.nodes {
            cycle_node_set.insert(node_id.as_str());
            cycle_scc_of.insert(node_id.as_str(), scc_idx);
        }
    }

    for node in &mut nodes {
        node.in_cycle = cycle_node_set.contains(node.id.as_str());
    }
    for edge in &mut edges {
        edge.is_cycle = match (
            cycle_scc_of.get(edge.source.as_str()),
            cycle_scc_of.get(edge.target.as_str()),
        ) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
    }

    let violations = validate_boundaries(&nodes, &edges, rules);
    let violation_pairs: HashSet<(&str, &str)> = violations
        .iter()
        .map(|v| (v.source.as_str(), v.target.as_str()))
        .collect();
    for edge in &mut edges {
        edge.is_violation = violation_pairs.contains(&(edge.source.as_str(), edge.target.as_str()));
    }

    let coupling = compute_coupling_metrics(&nodes, &edges);

    match layout {
        LayoutMode::Layered => compute_layered_positions(&mut nodes, &edges),
        LayoutMode::Clustered => compute_clustered_positions(&mut nodes, &edges),
        LayoutMode::Radial => compute_radial_positions(&mut nodes, &edges, None),
    }

    ArchGraphReport {
        level,
        layout,
        nodes,
        edges,
        cycles,
        coupling,
        violations,
    }
}

// ============================================================================
// Internal graph algorithm helpers
// ============================================================================

/// Iterative Tarjan's Strongly Connected Components algorithm (`O(V + E)`, stack-safe).
fn tarjan_scc_iterative(n: usize, adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut index_counter = 0usize;
    let mut indices: Vec<Option<usize>> = vec![None; n];
    let mut lowlink = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut tarjan_stack: Vec<usize> = Vec::with_capacity(n);
    let mut sccs: Vec<Vec<usize>> = Vec::new();

    // Explicit DFS call stack: `(node, next_neighbor_idx)`
    let mut call_stack: Vec<(usize, usize)> = Vec::new();

    for root in 0..n {
        if indices[root].is_some() {
            continue;
        }
        indices[root] = Some(index_counter);
        lowlink[root] = index_counter;
        index_counter += 1;
        tarjan_stack.push(root);
        on_stack[root] = true;
        call_stack.push((root, 0));

        while let Some((v, next_i)) = call_stack.pop() {
            if next_i < adj[v].len() {
                let w = adj[v][next_i];
                call_stack.push((v, next_i + 1));

                if indices[w].is_none() {
                    indices[w] = Some(index_counter);
                    lowlink[w] = index_counter;
                    index_counter += 1;
                    tarjan_stack.push(w);
                    on_stack[w] = true;
                    call_stack.push((w, 0));
                } else if on_stack[w]
                    && let Some(w_idx) = indices[w]
                {
                    lowlink[v] = lowlink[v].min(w_idx);
                }
            } else {
                // Finished all outgoing neighbors of `v`.
                if let Some(&(parent, _)) = call_stack.last() {
                    lowlink[parent] = lowlink[parent].min(lowlink[v]);
                }

                if Some(lowlink[v]) == indices[v] {
                    let mut component = Vec::new();
                    while let Some(w) = tarjan_stack.pop() {
                        on_stack[w] = false;
                        component.push(w);
                        if w == v {
                            break;
                        }
                    }
                    sccs.push(component);
                }
            }
        }
    }

    sccs
}

fn find_shortest_cycle_in_scc(
    start: usize,
    scc_set: &HashSet<usize>,
    adj: &[Vec<usize>],
) -> Vec<usize> {
    if adj[start].contains(&start) {
        return vec![start, start];
    }
    let mut parent: HashMap<usize, usize> = HashMap::new();
    let mut queue: VecDeque<usize> = VecDeque::new();

    for &next in &adj[start] {
        if scc_set.contains(&next) && !parent.contains_key(&next) {
            parent.insert(next, start);
            queue.push_back(next);
        }
    }

    while let Some(curr) = queue.pop_front() {
        for &next in &adj[curr] {
            if !scc_set.contains(&next) {
                continue;
            }
            if next == start {
                let mut rev_path = vec![start, curr];
                let mut trace = curr;
                while let Some(&prev) = parent.get(&trace) {
                    rev_path.push(prev);
                    if prev == start {
                        break;
                    }
                    trace = prev;
                }
                rev_path.reverse();
                return rev_path;
            }
            if let std::collections::hash_map::Entry::Vacant(entry) = parent.entry(next) {
                entry.insert(curr);
                queue.push_back(next);
            }
        }
    }

    vec![start, start]
}

fn compute_condensed_depths(n: usize, adj: &[Vec<usize>]) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    let sccs = tarjan_scc_iterative(n, adj);
    let num_sccs = sccs.len();
    let mut node_to_scc = vec![0usize; n];
    for (scc_id, comp) in sccs.iter().enumerate() {
        for &u in comp {
            node_to_scc[u] = scc_id;
        }
    }

    let mut dag_adj: Vec<Vec<usize>> = vec![Vec::new(); num_sccs];
    let mut in_degree = vec![0usize; num_sccs];
    for (u, neighbors) in adj.iter().enumerate() {
        let su = node_to_scc[u];
        for &v in neighbors {
            let sv = node_to_scc[v];
            if su != sv {
                dag_adj[su].push(sv);
            }
        }
    }
    for neighbors in &mut dag_adj {
        neighbors.sort_unstable();
        neighbors.dedup();
        for &sv in neighbors.iter() {
            in_degree[sv] += 1;
        }
    }

    let mut queue = VecDeque::new();
    let mut scc_depth = vec![0usize; num_sccs];
    for (s, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            queue.push_back(s);
        }
    }

    while let Some(su) = queue.pop_front() {
        let next_depth = scc_depth[su] + 1;
        for &sv in &dag_adj[su] {
            if next_depth > scc_depth[sv] {
                scc_depth[sv] = next_depth;
            }
            in_degree[sv] = in_degree[sv].saturating_sub(1);
            if in_degree[sv] == 0 {
                queue.push_back(sv);
            }
        }
    }

    (0..n).map(|u| scc_depth[node_to_scc[u]]).collect()
}

fn is_test_node(node: &ArchNode) -> bool {
    if node.is_test {
        return true;
    }
    if is_test_path(&node.id) {
        return true;
    }
    node.path.as_deref().is_some_and(is_test_path)
}

pub(crate) fn is_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    file_name.contains(".spec.")
        || file_name.contains(".test.")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_tests.rs")
        || lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.starts_with("e2e/")
        || lower.contains("/e2e/")
}

fn node_matches_pattern(node_id: &str, node: Option<&ArchNode>, pattern: &str) -> bool {
    if matches_glob(pattern, node_id) {
        return true;
    }
    if let Some(n) = node {
        if matches_glob(pattern, &n.label) || matches_glob(pattern, &n.group) {
            return true;
        }
        if let Some(ref p) = n.path
            && matches_glob(pattern, p)
        {
            return true;
        }
    }
    false
}

/// Matches a glob pattern supporting `*` (single segment), `**` (any depth), and `?` (single char).
pub fn matches_glob(pattern: &str, candidate: &str) -> bool {
    let p_chars: Vec<char> = pattern.chars().collect();
    let c_chars: Vec<char> = candidate.chars().collect();
    glob_match_dp(&p_chars, &c_chars)
}

fn glob_match_dp(pat: &[char], text: &[char]) -> bool {
    let m = pat.len();
    let n = text.len();
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;

    for i in 1..=m {
        if pat[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        } else if pat[i - 1] == '/' && i >= 3 && pat[i - 2] == '*' && pat[i - 3] == '*' {
            dp[i][0] = dp[i - 3][0];
        }
    }

    for i in 1..=m {
        let is_double_star = i >= 2 && pat[i - 1] == '*' && pat[i - 2] == '*';
        for j in 1..=n {
            if pat[i - 1] == '*' {
                if is_double_star {
                    // `**` matches zero or more of any character (including `/`).
                    dp[i][j] = dp[i - 2][j] || dp[i - 1][j] || dp[i][j - 1];
                } else if i < m && pat[i] == '*' {
                    // First `*` of a `**` pair; carry over smoothly.
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                } else {
                    // Single `*` matches anything except `/`.
                    dp[i][j] = dp[i - 1][j] || (text[j - 1] != '/' && dp[i][j - 1]);
                }
            } else if pat[i - 1] == '?' {
                dp[i][j] = text[j - 1] != '/' && dp[i - 1][j - 1];
            } else {
                dp[i][j] = pat[i - 1] == text[j - 1] && dp[i - 1][j - 1];
            }
        }
    }

    dp[m][n]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ArchEdgeKind, ArchNodeKind};
    use tempfile::TempDir;

    fn make_node(id: &str, group: &str, is_test: bool) -> ArchNode {
        ArchNode {
            id: id.to_string(),
            label: id.to_string(),
            kind: ArchNodeKind::File,
            group: group.to_string(),
            path: Some(id.to_string()),
            line: None,
            language: Some("typescript".to_string()),
            is_external: false,
            is_test,
            in_cycle: false,
            x: 0.0,
            y: 0.0,
            layer: 0,
            metadata: BTreeMap::new(),
        }
    }

    fn make_edge(src: &str, dst: &str) -> ArchEdge {
        ArchEdge {
            id: format!("{src}->{dst}"),
            source: src.to_string(),
            target: dst.to_string(),
            kind: ArchEdgeKind::Import,
            label: None,
            source_file: Some(src.to_string()),
            line: Some(1),
            is_cycle: false,
            is_violation: false,
        }
    }

    #[test]
    fn detects_tarjan_scc_cycles_and_shortest_cycle_paths() {
        let nodes = vec![
            make_node("a.ts", "pkg", false),
            make_node("b.ts", "pkg", false),
            make_node("c.ts", "pkg", false),
            make_node("d.ts", "pkg", false),
            make_node("self.ts", "pkg", false),
        ];
        let edges = vec![
            make_edge("a.ts", "b.ts"),
            make_edge("b.ts", "c.ts"),
            make_edge("c.ts", "a.ts"),
            make_edge("c.ts", "d.ts"),
            make_edge("self.ts", "self.ts"),
        ];

        let cycles = detect_cycles(&nodes, &edges);
        assert_eq!(cycles.len(), 2);

        let self_cycle = cycles.iter().find(|c| c.length == 1).expect("self loop");
        assert_eq!(self_cycle.path, vec!["self.ts", "self.ts"]);

        let tri_cycle = cycles.iter().find(|c| c.length == 3).expect("3-node cycle");
        assert_eq!(tri_cycle.nodes, vec!["a.ts", "b.ts", "c.ts"]);
        assert_eq!(tri_cycle.path, vec!["a.ts", "b.ts", "c.ts", "a.ts"]);
    }

    #[test]
    fn computes_coupling_instability_and_impact_with_tests() {
        let nodes = vec![
            make_node("core.ts", "core", false),
            make_node("svc.ts", "svc", false),
            make_node("ui.ts", "ui", false),
            make_node("ui.spec.ts", "ui", true),
            make_node("svc.spec.ts", "svc", true),
        ];
        let edges = vec![
            make_edge("svc.ts", "core.ts"),
            make_edge("ui.ts", "svc.ts"),
            make_edge("ui.spec.ts", "ui.ts"),
            make_edge("svc.spec.ts", "svc.ts"),
        ];

        let metrics = compute_coupling_metrics(&nodes, &edges);
        let core = metrics
            .iter()
            .find(|m| m.node_id == "core.ts")
            .expect("core metric");
        assert_eq!(core.fan_in, 1);
        assert_eq!(core.fan_out, 0);
        assert!((core.instability - 0.0).abs() < 1e-6);

        let ui_spec = metrics
            .iter()
            .find(|m| m.node_id == "ui.spec.ts")
            .expect("spec metric");
        assert_eq!(ui_spec.fan_in, 0);
        assert_eq!(ui_spec.fan_out, 1);
        assert!((ui_spec.instability - 1.0).abs() < 1e-6);

        let impact = compute_impact_analysis("core.ts", &nodes, &edges);
        assert_eq!(impact.direct_dependents, vec!["svc.ts"]);
        assert_eq!(
            impact.transitive_dependents,
            vec!["svc.spec.ts", "svc.ts", "ui.spec.ts", "ui.ts"]
        );
        assert_eq!(impact.affected_tests, vec!["svc.spec.ts", "ui.spec.ts"]);
        assert_eq!(impact.affected_packages, vec!["core", "svc", "ui"]);
        assert!((impact.impact_score - 100.0).abs() < 1e-6);
    }

    #[test]
    fn loads_and_validates_arch_boundary_rules() {
        let tmp = TempDir::new().expect("tempdir");
        let rules_dir = tmp.path().join(".dev-commander");
        std::fs::create_dir_all(&rules_dir).expect("mkdir .dev-commander");
        std::fs::write(
            rules_dir.join("arch-rules.json"),
            r#"{
  "rules": [
    {
      "id": "no-editor-to-workbench",
      "name": "Super-Editor must not import IDE Workbench",
      "fromPattern": "packages/super-editor/**",
      "toPattern": "packages/ide-workbench/**",
      "allow": false,
      "severity": "error"
    },
    {
      "id": "no-core-tauri",
      "name": "Core crates must be Tauri-free",
      "fromPattern": "crates/dc-*",
      "toPattern": "external:tauri",
      "allow": false,
      "severity": "error"
    }
  ]
}"#,
        )
        .expect("write rules");

        let rules = load_arch_rules(tmp.path()).expect("load rules");
        assert_eq!(rules.len(), 2);

        let nodes = vec![
            make_node(
                "packages/super-editor/src/ed.ts",
                "packages/super-editor",
                false,
            ),
            make_node(
                "packages/ide-workbench/src/wb.ts",
                "packages/ide-workbench",
                false,
            ),
            make_node("crates/dc-index", "crates", false),
            make_node("external:tauri", "external", false),
        ];
        let edges = vec![
            make_edge(
                "packages/super-editor/src/ed.ts",
                "packages/ide-workbench/src/wb.ts",
            ),
            make_edge("crates/dc-index", "external:tauri"),
        ];

        let violations = validate_boundaries(&nodes, &edges, &rules);
        assert_eq!(violations.len(), 2);
        assert_eq!(violations[0].rule_id, "no-core-tauri");
        assert_eq!(violations[1].rule_id, "no-editor-to-workbench");
    }

    #[test]
    fn computes_deterministic_layered_positions() {
        let mut nodes = vec![
            make_node("app", "apps", false),
            make_node("feature", "packages", false),
            make_node("ui-kit", "packages", false),
        ];
        let edges = vec![
            make_edge("app", "feature"),
            make_edge("feature", "ui-kit"),
            make_edge("app", "ui-kit"),
        ];

        compute_layered_positions(&mut nodes, &edges);
        let app = nodes.iter().find(|n| n.id == "app").expect("app");
        let feature = nodes.iter().find(|n| n.id == "feature").expect("feature");
        let ui_kit = nodes.iter().find(|n| n.id == "ui-kit").expect("ui-kit");

        assert_eq!(app.layer, 0);
        assert_eq!(feature.layer, 1);
        assert_eq!(ui_kit.layer, 2);
        assert!(app.x < feature.x && feature.x < ui_kit.x);
    }

    #[test]
    fn allow_rule_exempts_forbid_and_supports_clustered_radial_and_camel_case() {
        let nodes = vec![
            make_node("packages/a/src/x.ts", "packages/a", false),
            make_node("packages/b/src/y.ts", "packages/b", false),
            make_node("packages/a/src/z.ts", "packages/a", false),
        ];
        let edges = vec![
            make_edge("packages/a/src/x.ts", "packages/b/src/y.ts"),
            make_edge("packages/a/src/z.ts", "packages/b/src/y.ts"),
        ];
        let rules = vec![
            ArchBoundaryRule {
                id: "forbid-a-to-b".to_string(),
                name: "Forbid A -> B".to_string(),
                description: None,
                from_pattern: "packages/a/**".to_string(),
                to_pattern: "packages/b/**".to_string(),
                allow: false,
                severity: "error".to_string(),
            },
            ArchBoundaryRule {
                id: "allow-x-to-y".to_string(),
                name: "Allow explicit facade".to_string(),
                description: None,
                from_pattern: "packages/a/src/x.ts".to_string(),
                to_pattern: "packages/b/src/y.ts".to_string(),
                allow: true,
                severity: "info".to_string(),
            },
        ];

        let violations = validate_boundaries(&nodes, &edges, &rules);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].source, "packages/a/src/z.ts");

        let mut clustered = nodes.clone();
        compute_clustered_positions(&mut clustered, &edges);
        assert!(clustered.iter().all(|n| n.x.is_finite() && n.y.is_finite()));

        let mut radial = nodes.clone();
        compute_radial_positions(&mut radial, &edges, Some("packages/b/src/y.ts"));
        let center = radial
            .iter()
            .find(|n| n.id == "packages/b/src/y.ts")
            .expect("center");
        assert_eq!(center.layer, 0);

        let report = finalize_graph_report(
            ArchGraphLevel::FileImports,
            LayoutMode::Layered,
            nodes,
            edges,
            &rules,
        );
        let json = serde_json::to_string(&report).expect("serialize report");
        assert!(json.contains("\"level\":\"fileImports\""));
        assert!(json.contains("\"isViolation\":true"));
    }
}
