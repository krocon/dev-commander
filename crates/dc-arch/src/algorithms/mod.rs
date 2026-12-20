mod analysis;
mod boundaries;
mod layout;

#[cfg(test)]
mod tests;

pub use analysis::{compute_coupling_metrics, compute_impact_analysis, detect_cycles};
pub use boundaries::{ARCH_RULES_REL_PATH, load_arch_rules, matches_glob, validate_boundaries};
pub use layout::{
    compute_clustered_positions, compute_layered_positions, compute_radial_positions,
};

use crate::models::{
    ArchBoundaryRule, ArchEdge, ArchGraphLevel, ArchGraphReport, ArchNode, LayoutMode,
};
use std::collections::{HashMap, HashSet};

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

pub(crate) fn is_test_path(path: &str) -> bool {
    crate::polyglot::is_polyglot_test_path(path)
}
