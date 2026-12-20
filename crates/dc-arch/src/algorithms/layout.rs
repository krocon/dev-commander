use super::analysis::compute_condensed_depths;
use crate::models::{ArchEdge, ArchNode};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::f64::consts::TAU;

const LAYER_SPACING_X: f64 = 260.0;
const NODE_SPACING_Y: f64 = 96.0;
const CANVAS_MARGIN: f64 = 60.0;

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
