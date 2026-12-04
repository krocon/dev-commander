//! File-Compare and merge engine foundation for Dev Commander (`crates/dc-diff`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Equal,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSummary {
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub lines: Vec<DiffLine>,
}

/// Computes a deterministic line-level diff using longest common subsequence (LCS)
/// as a zero-dependency foundation; Prompt 010 expands this with histogram/patience + 3-way merge.
pub fn compute_line_diff(left: &str, right: &str) -> DiffSummary {
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();
    let n = left_lines.len();
    let m = right_lines.len();

    let mut dp = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if left_lines[i] == right_lines[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut lines = Vec::with_capacity(n + m);
    let mut i = 0;
    let mut j = 0;
    let mut added = 0;
    let mut removed = 0;
    let mut unchanged = 0;

    while i < n && j < m {
        if left_lines[i] == right_lines[j] {
            unchanged += 1;
            lines.push(DiffLine {
                kind: DiffLineKind::Equal,
                left_line: Some(i + 1),
                right_line: Some(j + 1),
                text: left_lines[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            removed += 1;
            lines.push(DiffLine {
                kind: DiffLineKind::Removed,
                left_line: Some(i + 1),
                right_line: None,
                text: left_lines[i].to_string(),
            });
            i += 1;
        } else {
            added += 1;
            lines.push(DiffLine {
                kind: DiffLineKind::Added,
                left_line: None,
                right_line: Some(j + 1),
                text: right_lines[j].to_string(),
            });
            j += 1;
        }
    }

    while i < n {
        removed += 1;
        lines.push(DiffLine {
            kind: DiffLineKind::Removed,
            left_line: Some(i + 1),
            right_line: None,
            text: left_lines[i].to_string(),
        });
        i += 1;
    }

    while j < m {
        added += 1;
        lines.push(DiffLine {
            kind: DiffLineKind::Added,
            left_line: None,
            right_line: Some(j + 1),
            text: right_lines[j].to_string(),
        });
        j += 1;
    }

    DiffSummary {
        added,
        removed,
        unchanged,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_added_removed_and_unchanged_lines() {
        let diff = compute_line_diff("alpha\nbeta\ngamma\n", "alpha\nBETA\ngamma\ndelta\n");
        assert_eq!(diff.unchanged, 2);
        assert_eq!(diff.removed, 1);
        assert_eq!(diff.added, 2);
    }
}
