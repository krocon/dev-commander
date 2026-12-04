//! Git-Browser domain model and graph lane layout foundation (`crates/dc-git`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BranchKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchRef {
    pub name: String,
    pub kind: BranchKind,
    pub is_head: bool,
    pub target_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitEntry {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    pub timestamp: String,
    pub subject: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub lane: usize,
}

/// Assigns deterministic visual graph lanes to a topologically sorted list of commits.
pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {
    let mut active_lanes: Vec<Option<String>> = Vec::new();

    for commit in commits.iter_mut() {
        let lane = if let Some(pos) = active_lanes
            .iter()
            .position(|slot| slot.as_deref() == Some(commit.hash.as_str()))
        {
            pos
        } else if let Some(empty) = active_lanes.iter().position(Option::is_none) {
            empty
        } else {
            active_lanes.push(None);
            active_lanes.len() - 1
        };

        commit.lane = lane;

        // First parent continues the current lane; additional parents reserve new lanes.
        active_lanes[lane] = commit.parents.first().cloned();
        for parent in commit.parents.iter().skip(1) {
            if !active_lanes
                .iter()
                .any(|slot| slot.as_deref() == Some(parent.as_str()))
            {
                if let Some(empty) = active_lanes.iter().position(Option::is_none) {
                    active_lanes[empty] = Some(parent.clone());
                } else {
                    active_lanes.push(Some(parent.clone()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigns_lanes_for_merge_and_branch_commits() {
        let mut commits = vec![
            CommitEntry {
                hash: "c3".into(),
                short_hash: "c3".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Merge feat".into(),
                parents: vec!["c2".into(), "f1".into()],
                refs: vec!["main".into()],
                lane: 0,
            },
            CommitEntry {
                hash: "f1".into(),
                short_hash: "f1".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Feature work".into(),
                parents: vec!["c1".into()],
                refs: vec!["feat/ui".into()],
                lane: 0,
            },
            CommitEntry {
                hash: "c2".into(),
                short_hash: "c2".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Main work".into(),
                parents: vec!["c1".into()],
                refs: vec![],
                lane: 0,
            },
        ];

        assign_commit_lanes(&mut commits);
        assert_eq!(commits[0].lane, 0);
        assert_eq!(commits[1].lane, 1);
        assert_eq!(commits[2].lane, 0);
    }
}
