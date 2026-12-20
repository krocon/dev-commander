//! Line-level and inline word/character diff engine (`crates/dc-diff`).

mod histogram;
mod inline;
#[cfg(test)]
mod tests;

pub use inline::compute_inline_segments;
pub(crate) use inline::split_display_lines;

use histogram::compute_diff_ops_histogram;
use inline::{normalize_for_compare, parse_lines};
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DiffAlgorithm {
    #[default]
    Myers,
    Patience,
    Histogram,
}

impl DiffAlgorithm {
    fn compute_ops(self, left: &[&str], right: &[&str]) -> Vec<DiffOp> {
        match self {
            Self::Myers => TextDiff::configure()
                .algorithm(Algorithm::Myers)
                .diff_slices(left, right)
                .ops()
                .to_vec(),
            Self::Patience => TextDiff::configure()
                .algorithm(Algorithm::Patience)
                .diff_slices(left, right)
                .ops()
                .to_vec(),
            Self::Histogram => compute_diff_ops_histogram(left, right),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum WhitespaceMode {
    #[default]
    Exact,
    IgnoreTrim,
    IgnoreAll,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffOptions {
    #[serde(default)]
    pub algorithm: DiffAlgorithm,
    #[serde(default)]
    pub whitespace: WhitespaceMode,
    #[serde(default)]
    pub ignore_eol: bool,
    #[serde(default)]
    pub ignore_case: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineSegment {
    pub text: String,
    pub emphasized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Equal,
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SideBySideRow {
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub left_text: Option<String>,
    pub right_text: Option<String>,
    pub kind: DiffLineKind,
    pub left_segments: Vec<InlineSegment>,
    pub right_segments: Vec<InlineSegment>,
    pub hunk_id: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub id: usize,
    pub left_start: usize,
    pub left_count: usize,
    pub right_start: usize,
    pub right_count: usize,
    pub kind: DiffLineKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FullDiffResult {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub unchanged: usize,
    pub hunks: Vec<DiffHunk>,
    pub rows: Vec<SideBySideRow>,
    pub unified_lines: Vec<DiffLine>,
}

/// Computes a full 2-way diff with hunks, side-by-side rows, inline diff segments, and unified lines.
pub fn compute_diff(left: &str, right: &str, options: &DiffOptions) -> FullDiffResult {
    let left_lines = parse_lines(left);
    let right_lines = parse_lines(right);

    let needs_owned_keys =
        options.whitespace != WhitespaceMode::Exact || options.ignore_case || !options.ignore_eol;

    let ops: Vec<DiffOp> = if !needs_owned_keys {
        let left_keys: Vec<&str> = left_lines.iter().map(|l| l.display).collect();
        let right_keys: Vec<&str> = right_lines.iter().map(|l| l.display).collect();
        options.algorithm.compute_ops(&left_keys, &right_keys)
    } else {
        let left_keys: Vec<Cow<'_, str>> = left_lines
            .iter()
            .map(|l| normalize_for_compare(l, options))
            .collect();
        let right_keys: Vec<Cow<'_, str>> = right_lines
            .iter()
            .map(|l| normalize_for_compare(l, options))
            .collect();
        let left_refs: Vec<&str> = left_keys.iter().map(Cow::as_ref).collect();
        let right_refs: Vec<&str> = right_keys.iter().map(Cow::as_ref).collect();
        options.algorithm.compute_ops(&left_refs, &right_refs)
    };

    let estimated_rows = left_lines.len().max(right_lines.len());
    let mut rows = Vec::with_capacity(estimated_rows);
    let mut unified_lines = Vec::with_capacity(left_lines.len() + right_lines.len());
    let mut hunks = Vec::new();

    let mut added = 0_usize;
    let mut removed = 0_usize;
    let mut modified = 0_usize;
    let mut unchanged = 0_usize;

    for op in ops {
        match op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                unchanged += len;
                for offset in 0..len {
                    let l_idx = old_index + offset;
                    let r_idx = new_index + offset;
                    let l_text = left_lines[l_idx].display;
                    let r_text = right_lines[r_idx].display;
                    rows.push(SideBySideRow {
                        left_line: Some(l_idx + 1),
                        right_line: Some(r_idx + 1),
                        left_text: Some(l_text.to_owned()),
                        right_text: Some(r_text.to_owned()),
                        kind: DiffLineKind::Equal,
                        left_segments: Vec::new(),
                        right_segments: Vec::new(),
                        hunk_id: None,
                    });
                    unified_lines.push(DiffLine {
                        kind: DiffLineKind::Equal,
                        left_line: Some(l_idx + 1),
                        right_line: Some(r_idx + 1),
                        text: l_text.to_owned(),
                    });
                }
            }
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => {
                let hunk_id = hunks.len();
                hunks.push(DiffHunk {
                    id: hunk_id,
                    left_start: old_index + 1,
                    left_count: old_len,
                    right_start: new_index + 1,
                    right_count: 0,
                    kind: DiffLineKind::Removed,
                });
                removed += old_len;
                for offset in 0..old_len {
                    let l_idx = old_index + offset;
                    let l_text = left_lines[l_idx].display;
                    rows.push(SideBySideRow {
                        left_line: Some(l_idx + 1),
                        right_line: None,
                        left_text: Some(l_text.to_owned()),
                        right_text: None,
                        kind: DiffLineKind::Removed,
                        left_segments: Vec::new(),
                        right_segments: Vec::new(),
                        hunk_id: Some(hunk_id),
                    });
                    unified_lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        left_line: Some(l_idx + 1),
                        right_line: None,
                        text: l_text.to_owned(),
                    });
                }
            }
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => {
                let hunk_id = hunks.len();
                hunks.push(DiffHunk {
                    id: hunk_id,
                    left_start: old_index + 1,
                    left_count: 0,
                    right_start: new_index + 1,
                    right_count: new_len,
                    kind: DiffLineKind::Added,
                });
                added += new_len;
                for offset in 0..new_len {
                    let r_idx = new_index + offset;
                    let r_text = right_lines[r_idx].display;
                    rows.push(SideBySideRow {
                        left_line: None,
                        right_line: Some(r_idx + 1),
                        left_text: None,
                        right_text: Some(r_text.to_owned()),
                        kind: DiffLineKind::Added,
                        left_segments: Vec::new(),
                        right_segments: Vec::new(),
                        hunk_id: Some(hunk_id),
                    });
                    unified_lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        left_line: None,
                        right_line: Some(r_idx + 1),
                        text: r_text.to_owned(),
                    });
                }
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let hunk_id = hunks.len();
                hunks.push(DiffHunk {
                    id: hunk_id,
                    left_start: old_index + 1,
                    left_count: old_len,
                    right_start: new_index + 1,
                    right_count: new_len,
                    kind: DiffLineKind::Modified,
                });

                let paired = old_len.min(new_len);
                modified += paired;
                removed += old_len - paired;
                added += new_len - paired;

                for offset in 0..paired {
                    let l_idx = old_index + offset;
                    let r_idx = new_index + offset;
                    let l_text = left_lines[l_idx].display;
                    let r_text = right_lines[r_idx].display;
                    let (left_segments, right_segments) =
                        compute_inline_segments(l_text, r_text, options);
                    rows.push(SideBySideRow {
                        left_line: Some(l_idx + 1),
                        right_line: Some(r_idx + 1),
                        left_text: Some(l_text.to_owned()),
                        right_text: Some(r_text.to_owned()),
                        kind: DiffLineKind::Modified,
                        left_segments,
                        right_segments,
                        hunk_id: Some(hunk_id),
                    });
                }

                for offset in paired..old_len {
                    let l_idx = old_index + offset;
                    let l_text = left_lines[l_idx].display;
                    rows.push(SideBySideRow {
                        left_line: Some(l_idx + 1),
                        right_line: None,
                        left_text: Some(l_text.to_owned()),
                        right_text: None,
                        kind: DiffLineKind::Removed,
                        left_segments: Vec::new(),
                        right_segments: Vec::new(),
                        hunk_id: Some(hunk_id),
                    });
                }

                for offset in paired..new_len {
                    let r_idx = new_index + offset;
                    let r_text = right_lines[r_idx].display;
                    rows.push(SideBySideRow {
                        left_line: None,
                        right_line: Some(r_idx + 1),
                        left_text: None,
                        right_text: Some(r_text.to_owned()),
                        kind: DiffLineKind::Added,
                        left_segments: Vec::new(),
                        right_segments: Vec::new(),
                        hunk_id: Some(hunk_id),
                    });
                }

                for offset in 0..old_len {
                    let l_idx = old_index + offset;
                    unified_lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        left_line: Some(l_idx + 1),
                        right_line: None,
                        text: left_lines[l_idx].display.to_owned(),
                    });
                }
                for offset in 0..new_len {
                    let r_idx = new_index + offset;
                    unified_lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        left_line: None,
                        right_line: Some(r_idx + 1),
                        text: right_lines[r_idx].display.to_owned(),
                    });
                }
            }
        }
    }

    FullDiffResult {
        added,
        removed,
        modified,
        unchanged,
        hunks,
        rows,
        unified_lines,
    }
}

fn join_lines_preserving_style(lines: &[&str], prefer_trailing_newline: bool, eol: &str) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = lines.join(eol);
    if prefer_trailing_newline {
        out.push_str(eol);
    }
    out
}

fn detect_eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// Applies the right side's hunk content into `left` (copy right -> left, `<<`).
pub fn apply_hunk_to_left(left: &str, right: &str, hunk: &DiffHunk) -> String {
    let mut left_lines = split_display_lines(left);
    let right_lines = split_display_lines(right);

    let l_start = hunk.left_start.saturating_sub(1).min(left_lines.len());
    let l_end = (l_start + hunk.left_count).min(left_lines.len());

    let r_start = hunk.right_start.saturating_sub(1).min(right_lines.len());
    let r_end = (r_start + hunk.right_count).min(right_lines.len());

    left_lines.splice(l_start..l_end, right_lines[r_start..r_end].iter().copied());

    let trailing = if left.is_empty() {
        right.ends_with('\n')
    } else {
        left.ends_with('\n')
    };
    let eol = if left.is_empty() {
        detect_eol(right)
    } else {
        detect_eol(left)
    };
    join_lines_preserving_style(&left_lines, trailing, eol)
}

/// Applies the left side's hunk content into `right` (copy left -> right, `>>`).
pub fn apply_hunk_to_right(left: &str, right: &str, hunk: &DiffHunk) -> String {
    let left_lines = split_display_lines(left);
    let mut right_lines = split_display_lines(right);

    let l_start = hunk.left_start.saturating_sub(1).min(left_lines.len());
    let l_end = (l_start + hunk.left_count).min(left_lines.len());

    let r_start = hunk.right_start.saturating_sub(1).min(right_lines.len());
    let r_end = (r_start + hunk.right_count).min(right_lines.len());

    right_lines.splice(r_start..r_end, left_lines[l_start..l_end].iter().copied());

    let trailing = if right.is_empty() {
        left.ends_with('\n')
    } else {
        right.ends_with('\n')
    };
    let eol = if right.is_empty() {
        detect_eol(left)
    } else {
        detect_eol(right)
    };
    join_lines_preserving_style(&right_lines, trailing, eol)
}

/// Backwards-compatible line-level diff returning a flat `DiffSummary`.
pub fn compute_line_diff(left: &str, right: &str) -> DiffSummary {
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(&left_lines, &right_lines);

    let mut lines = Vec::with_capacity(left_lines.len() + right_lines.len());
    let mut added = 0_usize;
    let mut removed = 0_usize;
    let mut unchanged = 0_usize;

    for op in diff.ops() {
        match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                unchanged += len;
                for offset in 0..len {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Equal,
                        left_line: Some(old_index + offset + 1),
                        right_line: Some(new_index + offset + 1),
                        text: left_lines[old_index + offset].to_owned(),
                    });
                }
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => {
                removed += old_len;
                for offset in 0..old_len {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        left_line: Some(old_index + offset + 1),
                        right_line: None,
                        text: left_lines[old_index + offset].to_owned(),
                    });
                }
            }
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                added += new_len;
                for offset in 0..new_len {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        left_line: None,
                        right_line: Some(new_index + offset + 1),
                        text: right_lines[new_index + offset].to_owned(),
                    });
                }
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                removed += old_len;
                added += new_len;
                for offset in 0..old_len {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        left_line: Some(old_index + offset + 1),
                        right_line: None,
                        text: left_lines[old_index + offset].to_owned(),
                    });
                }
                for offset in 0..new_len {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        left_line: None,
                        right_line: Some(new_index + offset + 1),
                        text: right_lines[new_index + offset].to_owned(),
                    });
                }
            }
        }
    }

    DiffSummary {
        added,
        removed,
        unchanged,
        lines,
    }
}
