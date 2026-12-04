//! Deterministic $O(N)$ Metro branch-graph lane and edge layout engine.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::models::{CommitEntry, CommitGraphRow, GraphEdge};

/// Number of distinct lane colors cycled deterministically across branches.
pub const GRAPH_COLOR_PALETTE_SIZE: usize = 8;

/// Assigns deterministic visual graph lanes in-place to a topologically sorted slice of commits.
///
/// Preserves the public API from the initial `dc-git` foundation while running in $O(N)$ amortized
/// time via hash-indexed lane tracking and min-heap slot recycling.
pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {
    let mut state = GraphLayoutState::new();
    for commit in commits.iter_mut() {
        let (lane, _color, _edges, _active) = state.step(commit, false);
        commit.lane = lane;
    }
}

/// Assigns deterministic lanes to `commits` and produces full [`CommitGraphRow`] descriptors
/// including color indices, active rails, and fork/merge [`GraphEdge`] segments.
///
/// Designed to process 50,000+ commits in well under 300 ms.
pub fn build_commit_graph_rows(commits: &mut [CommitEntry]) -> Vec<CommitGraphRow> {
    let mut state = GraphLayoutState::new();
    let mut rows = Vec::with_capacity(commits.len());

    for commit in commits.iter_mut() {
        let (lane, color_index, edges, active_lanes) = state.step(commit, true);
        commit.lane = lane;
        rows.push(CommitGraphRow {
            commit: commit.clone(),
            lane,
            color_index,
            edges,
            active_lanes,
        });
    }

    rows
}

struct GraphLayoutState {
    lane_expected: Vec<Option<String>>,
    lane_colors: Vec<usize>,
    /// Maps an expected parent commit hash to the primary lane waiting for it.
    hash_to_lane: HashMap<String, usize>,
    /// Min-heap of freed lane indices for compact horizontal layout.
    free_lanes: BinaryHeap<Reverse<usize>>,
    next_color: usize,
}

impl GraphLayoutState {
    fn new() -> Self {
        Self {
            lane_expected: Vec::new(),
            lane_colors: Vec::new(),
            hash_to_lane: HashMap::new(),
            free_lanes: BinaryHeap::new(),
            next_color: 0,
        }
    }

    fn allocate_lane(&mut self) -> (usize, usize) {
        let color = self.next_color % GRAPH_COLOR_PALETTE_SIZE;
        self.next_color = self.next_color.wrapping_add(1);

        while let Some(Reverse(idx)) = self.free_lanes.pop() {
            if idx < self.lane_expected.len() && self.lane_expected[idx].is_none() {
                self.lane_colors[idx] = color;
                return (idx, color);
            }
        }

        let idx = self.lane_expected.len();
        self.lane_expected.push(None);
        self.lane_colors.push(color);
        (idx, color)
    }

    fn release_lane(&mut self, lane: usize) {
        if lane < self.lane_expected.len() {
            self.lane_expected[lane] = None;
            self.free_lanes.push(Reverse(lane));
        }
        // Trim trailing empty slots so active lane scans remain tight.
        while matches!(self.lane_expected.last(), Some(None)) {
            self.lane_expected.pop();
            self.lane_colors.pop();
        }
    }

    fn step(
        &mut self,
        commit: &CommitEntry,
        record_geometry: bool,
    ) -> (usize, usize, Vec<GraphEdge>, Vec<usize>) {
        // 1. Resolve the lane for this commit.
        let (commit_lane, commit_color) = if let Some(lane) = self.hash_to_lane.remove(&commit.hash)
        {
            let color = self.lane_colors.get(lane).copied().unwrap_or(0);
            (lane, color)
        } else {
            self.allocate_lane()
        };

        // Mark this lane occupied during the row even if it was just allocated.
        let mut active_lanes = Vec::new();
        let mut edges = Vec::new();

        if record_geometry {
            active_lanes.reserve(self.lane_expected.len());
            edges.reserve(self.lane_expected.len() + commit.parents.len());

            for (idx, slot) in self.lane_expected.iter().enumerate() {
                if idx == commit_lane {
                    active_lanes.push(idx);
                } else if slot.is_some() {
                    active_lanes.push(idx);
                    edges.push(GraphEdge {
                        from_lane: idx,
                        to_lane: idx,
                        color_index: self.lane_colors[idx],
                    });
                }
            }
        }

        // 2. Wire parent connections downwards.
        let mut parents = commit.parents.iter();
        if let Some(first_parent) = parents.next() {
            if let Some(&existing_lane) = self.hash_to_lane.get(first_parent.as_str()) {
                // Branch converges into an ancestor already tracked on `existing_lane`.
                if record_geometry {
                    edges.push(GraphEdge {
                        from_lane: commit_lane,
                        to_lane: existing_lane,
                        color_index: commit_color,
                    });
                }
                self.release_lane(commit_lane);
            } else {
                // First parent continues straight along `commit_lane`.
                self.lane_expected[commit_lane] = Some(first_parent.clone());
                self.hash_to_lane.insert(first_parent.clone(), commit_lane);
                if record_geometry {
                    edges.push(GraphEdge {
                        from_lane: commit_lane,
                        to_lane: commit_lane,
                        color_index: commit_color,
                    });
                }
            }

            // Additional parents (merge commits) spawn or connect to side lanes.
            for parent in parents {
                if let Some(&existing_lane) = self.hash_to_lane.get(parent.as_str()) {
                    if record_geometry {
                        let edge_color = self
                            .lane_colors
                            .get(existing_lane)
                            .copied()
                            .unwrap_or(commit_color);
                        edges.push(GraphEdge {
                            from_lane: commit_lane,
                            to_lane: existing_lane,
                            color_index: edge_color,
                        });
                    }
                } else {
                    let (branch_lane, branch_color) = self.allocate_lane();
                    self.lane_expected[branch_lane] = Some(parent.clone());
                    self.hash_to_lane.insert(parent.clone(), branch_lane);
                    if record_geometry {
                        edges.push(GraphEdge {
                            from_lane: commit_lane,
                            to_lane: branch_lane,
                            color_index: branch_color,
                        });
                    }
                }
            }
        } else {
            // Root commit terminates this lane.
            self.release_lane(commit_lane);
        }

        (commit_lane, commit_color, edges, active_lanes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_commit(hash: &str, parents: &[&str]) -> CommitEntry {
        CommitEntry {
            hash: hash.to_string(),
            short_hash: hash.chars().take(7).collect(),
            author: "Tester".to_string(),
            timestamp: "2026-12-04T12:00:00Z".to_string(),
            subject: format!("Commit {hash}"),
            parents: parents.iter().map(|p| (*p).to_string()).collect(),
            refs: Vec::new(),
            lane: 0,
        }
    }

    #[test]
    fn assigns_lanes_and_edges_for_merge_and_fork() {
        let mut commits = vec![
            make_commit("c4", &["c3", "f2"]),
            make_commit("f2", &["f1"]),
            make_commit("f1", &["c1"]),
            make_commit("c3", &["c2"]),
            make_commit("c2", &["c1"]),
            make_commit("c1", &[]),
        ];

        let rows = build_commit_graph_rows(&mut commits);
        assert_eq!(rows.len(), 6);

        // Merge commit c4 is on lane 0 and spawns edge 0 -> 1 for f2.
        assert_eq!(rows[0].lane, 0);
        assert!(
            rows[0]
                .edges
                .iter()
                .any(|e| e.from_lane == 0 && e.to_lane == 0)
        );
        assert!(
            rows[0]
                .edges
                .iter()
                .any(|e| e.from_lane == 0 && e.to_lane == 1)
        );

        // Feature branch stays on lane 1.
        assert_eq!(rows[1].lane, 1);
        assert_eq!(rows[2].lane, 1);

        // Main branch stays on lane 0 and converges to c1 on lane 1.
        assert_eq!(rows[3].lane, 0);
        assert_eq!(rows[4].lane, 0);
        assert!(
            rows[4]
                .edges
                .iter()
                .any(|e| e.from_lane == 0 && e.to_lane == 1)
        );

        // Root commit c1 closes its lane cleanly.
        assert_eq!(rows[5].lane, 1);
        assert!(rows[5].edges.is_empty());
    }

    #[test]
    fn handles_octopus_merge_without_panicking() {
        let mut commits = vec![
            make_commit("m", &["a", "b", "c"]),
            make_commit("a", &["root"]),
            make_commit("b", &["root"]),
            make_commit("c", &["root"]),
            make_commit("root", &[]),
        ];

        let rows = build_commit_graph_rows(&mut commits);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(rows[1].lane, 0);
        assert_eq!(rows[2].lane, 1);
        assert_eq!(rows[3].lane, 2);
        assert_eq!(rows[4].lane, 0);
    }
}
