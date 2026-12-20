use super::is_test_path;
use crate::models::{ArchEdge, ArchNode, CouplingMetric, CycleGroup, ImpactAnalysisReport};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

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

pub(super) fn compute_condensed_depths(n: usize, adj: &[Vec<usize>]) -> Vec<usize> {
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
