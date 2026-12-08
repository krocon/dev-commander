//! 3-way merge engine (Base / Left / Right -> Result) with conflict detection (`crates/dc-diff`).

use crate::diff::split_display_lines;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum MergeChunkKind {
    Clean,
    AutoMergedLeft,
    AutoMergedRight,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MergeChunk {
    pub id: usize,
    pub kind: MergeChunkKind,
    pub base_lines: Vec<String>,
    pub left_lines: Vec<String>,
    pub right_lines: Vec<String>,
    pub resolved_lines: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "lines")]
pub enum ConflictResolution {
    AcceptLeft,
    AcceptRight,
    AcceptBoth,
    AcceptBase,
    Custom(Vec<String>),
}

fn default_lf() -> String {
    "\n".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    pub chunks: Vec<MergeChunk>,
    pub conflict_count: usize,
    pub auto_merged_count: usize,
    pub has_conflicts: bool,
    #[serde(default = "default_lf")]
    pub line_ending: String,
    #[serde(default = "default_true")]
    pub trailing_newline: bool,
}

fn detect_eol_and_trailing(input: &str) -> (Option<&'static str>, bool) {
    let eol = if input.contains("\r\n") {
        Some("\r\n")
    } else if input.contains('\n') {
        Some("\n")
    } else if input.contains('\r') {
        Some("\r")
    } else {
        None
    };
    let trailing = input.ends_with("\r\n") || input.ends_with('\n') || input.ends_with('\r');
    (eol, trailing)
}

#[derive(Debug, Clone, Copy)]
struct EditSpan {
    base_start: usize,
    base_end: usize,
    side_start: usize,
    side_end: usize,
}

fn extract_edits(base: &[&str], side: &[&str]) -> Vec<EditSpan> {
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(base, side);

    let mut edits = Vec::new();
    for op in diff.ops() {
        match *op {
            DiffOp::Equal { .. } => {}
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => edits.push(EditSpan {
                base_start: old_index,
                base_end: old_index + old_len,
                side_start: new_index,
                side_end: new_index,
            }),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => edits.push(EditSpan {
                base_start: old_index,
                base_end: old_index,
                side_start: new_index,
                side_end: new_index + new_len,
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => edits.push(EditSpan {
                base_start: old_index,
                base_end: old_index + old_len,
                side_start: new_index,
                side_end: new_index + new_len,
            }),
        }
    }
    edits
}

fn materialize_side_window(
    base: &[&str],
    side: &[&str],
    edits: &[EditSpan],
    win_start: usize,
    win_end: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = win_start;
    for edit in edits {
        if edit.base_start > cursor {
            out.extend(
                base[cursor..edit.base_start]
                    .iter()
                    .map(|s| (*s).to_owned()),
            );
        }
        out.extend(
            side[edit.side_start..edit.side_end]
                .iter()
                .map(|s| (*s).to_owned()),
        );
        cursor = edit.base_end;
    }
    if cursor < win_end {
        out.extend(base[cursor..win_end].iter().map(|s| (*s).to_owned()));
    }
    out
}

fn push_clean_chunk(chunks: &mut Vec<MergeChunk>, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    if let Some(last) = chunks.last_mut()
        && last.kind == MergeChunkKind::Clean
    {
        last.base_lines.extend(lines.iter().cloned());
        last.left_lines.extend(lines.iter().cloned());
        last.right_lines.extend(lines.iter().cloned());
        if let Some(resolved) = last.resolved_lines.as_mut() {
            resolved.extend(lines);
        }
        return;
    }
    let id = chunks.len();
    chunks.push(MergeChunk {
        id,
        kind: MergeChunkKind::Clean,
        base_lines: lines.clone(),
        left_lines: lines.clone(),
        right_lines: lines.clone(),
        resolved_lines: Some(lines),
    });
}

fn recompute_counts(result: &mut MergeResult) {
    result.conflict_count = result
        .chunks
        .iter()
        .filter(|c| c.kind == MergeChunkKind::Conflict && c.resolved_lines.is_none())
        .count();
    result.auto_merged_count = result
        .chunks
        .iter()
        .filter(|c| {
            matches!(
                c.kind,
                MergeChunkKind::AutoMergedLeft | MergeChunkKind::AutoMergedRight
            )
        })
        .count();
    result.has_conflicts = result.conflict_count > 0;
}

/// Performs a deterministic 3-way merge of `left` and `right` relative to common ancestor `base`.
pub fn merge_three_way(base: &str, left: &str, right: &str) -> MergeResult {
    let base_lines = split_display_lines(base);
    let left_lines = split_display_lines(left);
    let right_lines = split_display_lines(right);

    let left_edits = extract_edits(&base_lines, &left_lines);
    let right_edits = extract_edits(&base_lines, &right_lines);

    let mut chunks = Vec::new();
    let mut li = 0_usize;
    let mut ri = 0_usize;
    let mut base_cursor = 0_usize;

    while li < left_edits.len() || ri < right_edits.len() {
        let next_start = match (left_edits.get(li), right_edits.get(ri)) {
            (Some(l), Some(r)) => l.base_start.min(r.base_start),
            (Some(l), None) => l.base_start,
            (None, Some(r)) => r.base_start,
            (None, None) => break,
        };

        if next_start > base_cursor {
            let clean: Vec<String> = base_lines[base_cursor..next_start]
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
            push_clean_chunk(&mut chunks, clean);
        }

        let win_start = next_start;
        let mut win_end = win_start;
        let l_start_idx = li;
        let r_start_idx = ri;

        // Seed the window with all edits starting exactly at `win_start`.
        while let Some(l) = left_edits.get(li)
            && l.base_start == win_start
        {
            win_end = win_end.max(l.base_end);
            li += 1;
        }
        while let Some(r) = right_edits.get(ri)
            && r.base_start == win_start
        {
            win_end = win_end.max(r.base_end);
            ri += 1;
        }

        // Transitively absorb any edits overlapping [win_start, win_end).
        loop {
            let mut expanded = false;
            while let Some(l) = left_edits.get(li)
                && l.base_start < win_end
            {
                win_end = win_end.max(l.base_end);
                li += 1;
                expanded = true;
            }
            while let Some(r) = right_edits.get(ri)
                && r.base_start < win_end
            {
                win_end = win_end.max(r.base_end);
                ri += 1;
                expanded = true;
            }
            if !expanded {
                break;
            }
        }

        let base_slice: Vec<String> = base_lines[win_start..win_end]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let left_slice = materialize_side_window(
            &base_lines,
            &left_lines,
            &left_edits[l_start_idx..li],
            win_start,
            win_end,
        );
        let right_slice = materialize_side_window(
            &base_lines,
            &right_lines,
            &right_edits[r_start_idx..ri],
            win_start,
            win_end,
        );

        if left_slice == base_slice && right_slice == base_slice {
            push_clean_chunk(&mut chunks, base_slice);
        } else if left_slice == right_slice || right_slice == base_slice {
            let id = chunks.len();
            let resolved = left_slice.clone();
            chunks.push(MergeChunk {
                id,
                kind: MergeChunkKind::AutoMergedLeft,
                base_lines: base_slice,
                left_lines: left_slice,
                right_lines: right_slice,
                resolved_lines: Some(resolved),
            });
        } else if left_slice == base_slice {
            let id = chunks.len();
            let resolved = right_slice.clone();
            chunks.push(MergeChunk {
                id,
                kind: MergeChunkKind::AutoMergedRight,
                base_lines: base_slice,
                left_lines: left_slice,
                right_lines: right_slice,
                resolved_lines: Some(resolved),
            });
        } else {
            let id = chunks.len();
            chunks.push(MergeChunk {
                id,
                kind: MergeChunkKind::Conflict,
                base_lines: base_slice,
                left_lines: left_slice,
                right_lines: right_slice,
                resolved_lines: None,
            });
        }

        base_cursor = win_end;
    }

    if base_cursor < base_lines.len() {
        let trailing: Vec<String> = base_lines[base_cursor..]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        push_clean_chunk(&mut chunks, trailing);
    }

    let (left_eol, left_trailing) = detect_eol_and_trailing(left);
    let (base_eol, base_trailing) = detect_eol_and_trailing(base);
    let (right_eol, right_trailing) = detect_eol_and_trailing(right);
    let line_ending = left_eol
        .or(base_eol)
        .or(right_eol)
        .unwrap_or("\n")
        .to_string();
    let trailing_newline = if !left.is_empty() {
        left_trailing
    } else if !base.is_empty() {
        base_trailing
    } else {
        right_trailing
    };

    let mut result = MergeResult {
        chunks,
        conflict_count: 0,
        auto_merged_count: 0,
        has_conflicts: false,
        line_ending,
        trailing_newline,
    };
    recompute_counts(&mut result);
    result
}

/// Renders the merged text, preserving original line endings and trailing newline status,
/// and emitting Git-style conflict markers for unresolved conflict chunks.
pub fn apply_non_conflicting(result: &MergeResult) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for chunk in &result.chunks {
        if let Some(resolved) = &chunk.resolved_lines {
            lines.extend(resolved.iter().map(String::as_str));
        } else {
            lines.push("<<<<<<< LEFT");
            lines.extend(chunk.left_lines.iter().map(String::as_str));
            lines.push("=======");
            lines.extend(chunk.right_lines.iter().map(String::as_str));
            lines.push(">>>>>>> RIGHT");
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        let eol = if result.line_ending.is_empty() {
            "\n"
        } else {
            result.line_ending.as_str()
        };
        let mut out = lines.join(eol);
        if result.trailing_newline {
            out.push_str(eol);
        }
        out
    }
}

/// Resolves a specific chunk in `result` using the chosen `ConflictResolution`.
/// Returns `true` if `chunk_id` existed and was updated.
pub fn resolve_conflict(
    result: &mut MergeResult,
    chunk_id: usize,
    resolution: ConflictResolution,
) -> bool {
    let Some(chunk) = result.chunks.iter_mut().find(|c| c.id == chunk_id) else {
        return false;
    };

    let resolved = match resolution {
        ConflictResolution::AcceptLeft => chunk.left_lines.clone(),
        ConflictResolution::AcceptRight => chunk.right_lines.clone(),
        ConflictResolution::AcceptBoth => {
            let mut combined = Vec::with_capacity(chunk.left_lines.len() + chunk.right_lines.len());
            combined.extend(chunk.left_lines.iter().cloned());
            combined.extend(chunk.right_lines.iter().cloned());
            combined
        }
        ConflictResolution::AcceptBase => chunk.base_lines.clone(),
        ConflictResolution::Custom(custom) => custom,
    };

    chunk.resolved_lines = Some(resolved);
    recompute_counts(result);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MergeCase {
        name: &'static str,
        base: &'static str,
        left: &'static str,
        right: &'static str,
        expect_conflicts: usize,
        expect_output: &'static str,
    }

    #[test]
    fn data_driven_three_way_merge_cases() {
        let cases = [
            MergeCase {
                name: "clean_no_changes",
                base: "a\nb\nc\n",
                left: "a\nb\nc\n",
                right: "a\nb\nc\n",
                expect_conflicts: 0,
                expect_output: "a\nb\nc\n",
            },
            MergeCase {
                name: "disjoint_auto_merge_left_and_right",
                base: "line1\nline2\nline3\nline4\n",
                left: "LINE1\nline2\nline3\nline4\n",
                right: "line1\nline2\nline3\nLINE4\n",
                expect_conflicts: 0,
                expect_output: "LINE1\nline2\nline3\nLINE4\n",
            },
            MergeCase {
                name: "adjacent_disjoint_edits_auto_merge",
                base: "one\ntwo\nthree\n",
                left: "ONE\ntwo\nthree\n",
                right: "one\nTWO\nthree\n",
                expect_conflicts: 0,
                expect_output: "ONE\nTWO\nthree\n",
            },
            MergeCase {
                name: "identical_edits_on_both_sides_converge",
                base: "alpha\nbeta\ngamma\n",
                left: "alpha\nBETA_SHARED\ngamma\n",
                right: "alpha\nBETA_SHARED\ngamma\n",
                expect_conflicts: 0,
                expect_output: "alpha\nBETA_SHARED\ngamma\n",
            },
            MergeCase {
                name: "true_conflict_emits_markers",
                base: "header\nvalue = 1\nfooter\n",
                left: "header\nvalue = 2\nfooter\n",
                right: "header\nvalue = 3\nfooter\n",
                expect_conflicts: 1,
                expect_output: "header\n<<<<<<< LEFT\nvalue = 2\n=======\nvalue = 3\n>>>>>>> RIGHT\nfooter\n",
            },
            MergeCase {
                name: "same_position_divergent_insertions_conflict",
                base: "top\nbottom\n",
                left: "top\nfrom_left\nbottom\n",
                right: "top\nfrom_right\nbottom\n",
                expect_conflicts: 1,
                expect_output: "top\n<<<<<<< LEFT\nfrom_left\n=======\nfrom_right\n>>>>>>> RIGHT\nbottom\n",
            },
        ];

        for case in cases {
            let merged = merge_three_way(case.base, case.left, case.right);
            assert_eq!(
                merged.conflict_count, case.expect_conflicts,
                "case {} conflict_count mismatch",
                case.name
            );
            assert_eq!(
                merged.has_conflicts,
                case.expect_conflicts > 0,
                "case {} has_conflicts mismatch",
                case.name
            );
            assert_eq!(
                apply_non_conflicting(&merged),
                case.expect_output,
                "case {} output mismatch",
                case.name
            );
        }
    }

    #[test]
    fn resolves_partial_and_full_conflicts_with_all_strategies() {
        let base = "a\nb\nc\nd\ne\n";
        let left = "a\nB_LEFT\nc\nD_LEFT\ne\n";
        let right = "a\nB_RIGHT\nc\nD_RIGHT\ne\n";

        let mut merged = merge_three_way(base, left, right);
        assert_eq!(merged.conflict_count, 2);
        assert!(merged.has_conflicts);

        let conflict_ids: Vec<usize> = merged
            .chunks
            .iter()
            .filter(|c| c.kind == MergeChunkKind::Conflict)
            .map(|c| c.id)
            .collect();
        assert_eq!(conflict_ids.len(), 2);

        // Partial resolution: resolve first conflict with AcceptBoth.
        assert!(resolve_conflict(
            &mut merged,
            conflict_ids[0],
            ConflictResolution::AcceptBoth
        ));
        assert_eq!(merged.conflict_count, 1);
        assert!(merged.has_conflicts);

        let partial = apply_non_conflicting(&merged);
        assert!(partial.contains("B_LEFT\nB_RIGHT\n"));
        assert!(partial.contains("<<<<<<< LEFT\nD_LEFT\n=======\nD_RIGHT\n>>>>>>> RIGHT\n"));

        // Resolve second conflict with Custom lines.
        assert!(resolve_conflict(
            &mut merged,
            conflict_ids[1],
            ConflictResolution::Custom(vec!["D_CUSTOM".to_owned()])
        ));
        assert_eq!(merged.conflict_count, 0);
        assert!(!merged.has_conflicts);
        assert_eq!(
            apply_non_conflicting(&merged),
            "a\nB_LEFT\nB_RIGHT\nc\nD_CUSTOM\ne\n"
        );

        // Re-resolve first conflict with AcceptBase, AcceptLeft, AcceptRight.
        assert!(resolve_conflict(
            &mut merged,
            conflict_ids[0],
            ConflictResolution::AcceptBase
        ));
        assert_eq!(apply_non_conflicting(&merged), "a\nb\nc\nD_CUSTOM\ne\n");

        assert!(resolve_conflict(
            &mut merged,
            conflict_ids[0],
            ConflictResolution::AcceptLeft
        ));
        assert_eq!(
            apply_non_conflicting(&merged),
            "a\nB_LEFT\nc\nD_CUSTOM\ne\n"
        );

        assert!(resolve_conflict(
            &mut merged,
            conflict_ids[0],
            ConflictResolution::AcceptRight
        ));
        assert_eq!(
            apply_non_conflicting(&merged),
            "a\nB_RIGHT\nc\nD_CUSTOM\ne\n"
        );

        // Invalid chunk ID returns false cleanly.
        assert!(!resolve_conflict(
            &mut merged,
            9999,
            ConflictResolution::AcceptLeft
        ));
    }

    #[test]
    fn preserves_crlf_and_missing_trailing_newline() {
        let crlf_merged = merge_three_way("a\r\nb\r\nc\r\n", "A\r\nb\r\nc\r\n", "a\r\nb\r\nC\r\n");
        assert_eq!(crlf_merged.line_ending, "\r\n");
        assert!(crlf_merged.trailing_newline);
        assert_eq!(apply_non_conflicting(&crlf_merged), "A\r\nb\r\nC\r\n");

        let no_eof_nl = merge_three_way("one\ntwo", "ONE\ntwo", "one\nTWO");
        assert_eq!(no_eof_nl.line_ending, "\n");
        assert!(!no_eof_nl.trailing_newline);
        assert_eq!(apply_non_conflicting(&no_eof_nl), "ONE\nTWO");
    }
}
