//! Line-level and inline word/character diff engine (`crates/dc-diff`).

use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};
use std::borrow::Cow;

const MAX_INLINE_DIFF_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffAlgorithm {
    #[default]
    Myers,
    Patience,
    Histogram,
}

impl DiffAlgorithm {
    fn to_similar(self) -> Algorithm {
        match self {
            Self::Myers => Algorithm::Myers,
            // Git's Histogram diff is a refinement of Patience diff's low-frequency anchoring.
            Self::Patience | Self::Histogram => Algorithm::Patience,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhitespaceMode {
    #[default]
    Exact,
    IgnoreTrim,
    IgnoreAll,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineSegment {
    pub text: String,
    pub emphasized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Equal,
    Added,
    Removed,
    Modified,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub id: usize,
    pub left_start: usize,
    pub left_count: usize,
    pub right_start: usize,
    pub right_count: usize,
    pub kind: DiffLineKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

struct ParsedLine<'a> {
    display: &'a str,
    eol: &'a str,
}

fn parse_lines(input: &str) -> Vec<ParsedLine<'_>> {
    if input.is_empty() {
        return Vec::new();
    }
    input
        .split_inclusive('\n')
        .map(|raw| {
            if let Some(body) = raw.strip_suffix("\r\n") {
                ParsedLine {
                    display: body,
                    eol: "\r\n",
                }
            } else if let Some(body) = raw.strip_suffix('\n') {
                ParsedLine {
                    display: body,
                    eol: "\n",
                }
            } else if let Some(body) = raw.strip_suffix('\r') {
                ParsedLine {
                    display: body,
                    eol: "\r",
                }
            } else {
                ParsedLine {
                    display: raw,
                    eol: "",
                }
            }
        })
        .collect()
}

pub(crate) fn split_display_lines(input: &str) -> Vec<&str> {
    parse_lines(input).into_iter().map(|l| l.display).collect()
}

fn normalize_for_compare<'a>(line: &ParsedLine<'a>, options: &DiffOptions) -> Cow<'a, str> {
    let body: Cow<'a, str> = match options.whitespace {
        WhitespaceMode::Exact => Cow::Borrowed(line.display),
        WhitespaceMode::IgnoreTrim => Cow::Borrowed(line.display.trim()),
        WhitespaceMode::IgnoreAll => {
            if line.display.chars().any(char::is_whitespace) {
                Cow::Owned(
                    line.display
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect(),
                )
            } else {
                Cow::Borrowed(line.display)
            }
        }
    };

    let cased: Cow<'a, str> = if options.ignore_case {
        if body.chars().any(|c| c.is_uppercase()) {
            Cow::Owned(body.to_lowercase())
        } else {
            body
        }
    } else {
        body
    };

    if options.ignore_eol || line.eol.is_empty() {
        cased
    } else {
        let mut owned = cased.into_owned();
        owned.push_str(line.eol);
        Cow::Owned(owned)
    }
}

fn tokenize_inline(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut iter = text.char_indices().peekable();

    while let Some((start, ch)) = iter.next() {
        if ch.is_alphanumeric() || ch == '_' {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if next_ch.is_alphanumeric() || next_ch == '_' {
                    end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            tokens.push(&text[start..end]);
        } else if ch.is_whitespace() {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if next_ch.is_whitespace() {
                    end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            tokens.push(&text[start..end]);
        } else {
            tokens.push(&text[start..start + ch.len_utf8()]);
        }
    }

    tokens
}

fn push_segment(segments: &mut Vec<InlineSegment>, text: &str, emphasized: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = segments.last_mut()
        && last.emphasized == emphasized
    {
        last.text.push_str(text);
        return;
    }
    segments.push(InlineSegment {
        text: text.to_owned(),
        emphasized,
    });
}

fn normalize_token<'a>(token: &'a str, options: &DiffOptions) -> Cow<'a, str> {
    let ws = match options.whitespace {
        WhitespaceMode::Exact => token,
        WhitespaceMode::IgnoreTrim => token,
        WhitespaceMode::IgnoreAll => {
            if token.chars().all(char::is_whitespace) {
                ""
            } else {
                token
            }
        }
    };
    if options.ignore_case && ws.chars().any(|c| c.is_uppercase()) {
        Cow::Owned(ws.to_lowercase())
    } else {
        Cow::Borrowed(ws)
    }
}

/// Computes word/character-level inline diff segments for a modified line pair.
pub fn compute_inline_segments(
    left: &str,
    right: &str,
    options: &DiffOptions,
) -> (Vec<InlineSegment>, Vec<InlineSegment>) {
    if left.is_empty() && right.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if left.len() > MAX_INLINE_DIFF_BYTES || right.len() > MAX_INLINE_DIFF_BYTES {
        return (
            vec![InlineSegment {
                text: left.to_owned(),
                emphasized: left != right,
            }],
            vec![InlineSegment {
                text: right.to_owned(),
                emphasized: left != right,
            }],
        );
    }

    let left_tokens = tokenize_inline(left);
    let right_tokens = tokenize_inline(right);
    let left_keys: Vec<Cow<'_, str>> = left_tokens
        .iter()
        .map(|t| normalize_token(t, options))
        .collect();
    let right_keys: Vec<Cow<'_, str>> = right_tokens
        .iter()
        .map(|t| normalize_token(t, options))
        .collect();
    let left_refs: Vec<&str> = left_keys.iter().map(Cow::as_ref).collect();
    let right_refs: Vec<&str> = right_keys.iter().map(Cow::as_ref).collect();

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(&left_refs, &right_refs);

    let mut left_segments = Vec::new();
    let mut right_segments = Vec::new();

    for op in diff.ops() {
        match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for offset in 0..len {
                    push_segment(&mut left_segments, left_tokens[old_index + offset], false);
                    push_segment(&mut right_segments, right_tokens[new_index + offset], false);
                }
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => {
                for token in &left_tokens[old_index..old_index + old_len] {
                    push_segment(&mut left_segments, token, true);
                }
            }
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                for token in &right_tokens[new_index..new_index + new_len] {
                    push_segment(&mut right_segments, token, true);
                }
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                for token in &left_tokens[old_index..old_index + old_len] {
                    push_segment(&mut left_segments, token, true);
                }
                for token in &right_tokens[new_index..new_index + new_len] {
                    push_segment(&mut right_segments, token, true);
                }
            }
        }
    }

    (left_segments, right_segments)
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
        TextDiff::configure()
            .algorithm(options.algorithm.to_similar())
            .diff_slices(&left_keys, &right_keys)
            .ops()
            .to_vec()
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
        TextDiff::configure()
            .algorithm(options.algorithm.to_similar())
            .diff_slices(&left_refs, &right_refs)
            .ops()
            .to_vec()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_all_diff_algorithms() {
        let left = "fn a() {}\nfn b() {}\nfn c() {}\n";
        let right = "fn a() {}\nfn b_v2() {}\nfn c() {}\nfn d() {}\n";
        for alg in [
            DiffAlgorithm::Myers,
            DiffAlgorithm::Patience,
            DiffAlgorithm::Histogram,
        ] {
            let res = compute_diff(
                left,
                right,
                &DiffOptions {
                    algorithm: alg,
                    ..DiffOptions::default()
                },
            );
            assert_eq!(res.unchanged, 2);
            assert_eq!(res.modified, 1);
            assert_eq!(res.added, 1);
            assert_eq!(res.removed, 0);
            assert_eq!(res.hunks.len(), 2);
        }
    }

    #[test]
    fn honors_whitespace_case_and_eol_options() {
        let left = "  Hello World  \r\nfoo = 1\r\n";
        let right = "hello   world\nfoo=1\n";

        let strict = compute_diff(left, right, &DiffOptions::default());
        assert_eq!(strict.unchanged, 0);
        assert_eq!(strict.modified, 2);

        let relaxed = compute_diff(
            left,
            right,
            &DiffOptions {
                algorithm: DiffAlgorithm::Histogram,
                whitespace: WhitespaceMode::IgnoreAll,
                ignore_eol: true,
                ignore_case: true,
            },
        );
        assert_eq!(relaxed.unchanged, 2);
        assert_eq!(relaxed.modified, 0);
        assert!(relaxed.hunks.is_empty());

        let trim_only = compute_diff(
            "  alpha  \n",
            "alpha\n",
            &DiffOptions {
                whitespace: WhitespaceMode::IgnoreTrim,
                ignore_eol: true,
                ..DiffOptions::default()
            },
        );
        assert_eq!(trim_only.unchanged, 1);
        assert!(trim_only.hunks.is_empty());
    }

    #[test]
    fn computes_utf8_safe_inline_segments_on_modified_lines() {
        let left = "const greeting = \"Hallo Welt!\";\n";
        let right = "const greeting = \"Hallo Dev-Commander 🚀!\";\n";
        let res = compute_diff(left, right, &DiffOptions::default());
        assert_eq!(res.rows.len(), 1);
        let row = &res.rows[0];
        assert_eq!(row.kind, DiffLineKind::Modified);

        let left_joined: String = row.left_segments.iter().map(|s| s.text.as_str()).collect();
        let right_joined: String = row.right_segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(left_joined, "const greeting = \"Hallo Welt!\";");
        assert_eq!(
            right_joined,
            "const greeting = \"Hallo Dev-Commander 🚀!\";"
        );

        assert!(
            row.left_segments
                .iter()
                .any(|s| s.emphasized && s.text == "Welt")
        );
        assert!(
            row.right_segments
                .iter()
                .any(|s| s.emphasized && s.text.contains("Commander"))
        );
        assert!(
            row.left_segments
                .iter()
                .any(|s| !s.emphasized && s.text.contains("const greeting"))
        );
    }

    #[test]
    fn applies_hunks_to_left_and_right_cleanly() {
        let left = "line1\nold_line2\nline3\n";
        let right = "line1\nnew_line2\nline3\nextra4\n";
        let res = compute_diff(left, right, &DiffOptions::default());
        assert_eq!(res.hunks.len(), 2);

        let updated_left = apply_hunk_to_left(left, right, &res.hunks[0]);
        assert_eq!(updated_left, "line1\nnew_line2\nline3\n");

        let updated_left_all = apply_hunk_to_left(&updated_left, right, &res.hunks[1]);
        assert_eq!(updated_left_all, right);

        let updated_right = apply_hunk_to_right(left, right, &res.hunks[0]);
        assert_eq!(updated_right, "line1\nold_line2\nline3\nextra4\n");

        let updated_right_all = apply_hunk_to_right(left, &updated_right, &res.hunks[1]);
        assert_eq!(updated_right_all, left);
    }

    #[test]
    fn handles_empty_inputs() {
        let res = compute_diff("", "one\ntwo\n", &DiffOptions::default());
        assert_eq!(res.added, 2);
        assert_eq!(res.hunks.len(), 1);
        assert_eq!(
            apply_hunk_to_left("", "one\ntwo\n", &res.hunks[0]),
            "one\ntwo\n"
        );
        assert_eq!(apply_hunk_to_right("", "one\ntwo\n", &res.hunks[0]), "");
    }
}
