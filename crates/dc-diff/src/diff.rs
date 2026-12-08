//! Line-level and inline word/character diff engine (`crates/dc-diff`).

use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, TextDiff};
use std::borrow::Cow;
use std::collections::HashMap;

const MAX_INLINE_DIFF_BYTES: usize = 4096;
const MAX_HISTOGRAM_CHAIN: usize = 64;
const MAX_HISTOGRAM_DEPTH: usize = 64;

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

/// Git-style Histogram diff: anchors recursively on the lowest-frequency common line
/// (count <= `MAX_HISTOGRAM_CHAIN`), expanding to the longest contiguous matching block,
/// falling back to Myers when no low-frequency common line exists.
fn compute_diff_ops_histogram(left: &[&str], right: &[&str]) -> Vec<DiffOp> {
    let mut raw_ops = Vec::new();
    histogram_recurse(left, right, 0, 0, 0, &mut raw_ops);
    coalesce_diff_ops(raw_ops)
}

fn histogram_recurse(
    left: &[&str],
    right: &[&str],
    left_off: usize,
    right_off: usize,
    depth: usize,
    out: &mut Vec<DiffOp>,
) {
    // Strip common prefix and suffix in O(N).
    let mut prefix = 0_usize;
    let min_len = left.len().min(right.len());
    while prefix < min_len && left[prefix] == right[prefix] {
        prefix += 1;
    }
    if prefix > 0 {
        out.push(DiffOp::Equal {
            old_index: left_off,
            new_index: right_off,
            len: prefix,
        });
    }

    let left_rem = &left[prefix..];
    let right_rem = &right[prefix..];
    let mut suffix = 0_usize;
    let rem_min = left_rem.len().min(right_rem.len());
    while suffix < rem_min
        && left_rem[left_rem.len() - 1 - suffix] == right_rem[right_rem.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let l_mid = &left_rem[..left_rem.len() - suffix];
    let r_mid = &right_rem[..right_rem.len() - suffix];
    let l_mid_off = left_off + prefix;
    let r_mid_off = right_off + prefix;

    if l_mid.is_empty() && r_mid.is_empty() {
        // Nothing between prefix and suffix.
    } else if l_mid.is_empty() {
        out.push(DiffOp::Insert {
            old_index: l_mid_off,
            new_index: r_mid_off,
            new_len: r_mid.len(),
        });
    } else if r_mid.is_empty() {
        out.push(DiffOp::Delete {
            old_index: l_mid_off,
            old_len: l_mid.len(),
            new_index: r_mid_off,
        });
    } else if depth >= MAX_HISTOGRAM_DEPTH {
        push_myers_ops(l_mid, r_mid, l_mid_off, r_mid_off, out);
    } else if let Some((l_anchor, r_anchor, anchor_len)) = find_histogram_anchor(l_mid, r_mid) {
        histogram_recurse(
            &l_mid[..l_anchor],
            &r_mid[..r_anchor],
            l_mid_off,
            r_mid_off,
            depth + 1,
            out,
        );
        out.push(DiffOp::Equal {
            old_index: l_mid_off + l_anchor,
            new_index: r_mid_off + r_anchor,
            len: anchor_len,
        });
        histogram_recurse(
            &l_mid[l_anchor + anchor_len..],
            &r_mid[r_anchor + anchor_len..],
            l_mid_off + l_anchor + anchor_len,
            r_mid_off + r_anchor + anchor_len,
            depth + 1,
            out,
        );
    } else {
        push_myers_ops(l_mid, r_mid, l_mid_off, r_mid_off, out);
    }

    if suffix > 0 {
        out.push(DiffOp::Equal {
            old_index: l_mid_off + l_mid.len(),
            new_index: r_mid_off + r_mid.len(),
            len: suffix,
        });
    }
}

fn find_histogram_anchor(left: &[&str], right: &[&str]) -> Option<(usize, usize, usize)> {
    let mut positions: HashMap<&str, Vec<usize>> = HashMap::with_capacity(left.len());
    for (idx, &line) in left.iter().enumerate() {
        let bucket = positions.entry(line).or_default();
        if bucket.len() <= MAX_HISTOGRAM_CHAIN {
            bucket.push(idx);
        }
    }

    let mut best: Option<(usize, usize, usize, usize)> = None; // (l_start, r_start, len, best_count)
    let mut r_idx = 0_usize;

    while r_idx < right.len() {
        let line = right[r_idx];
        let Some(left_hits) = positions.get(line) else {
            r_idx += 1;
            continue;
        };
        let count = left_hits.len();
        if count > MAX_HISTOGRAM_CHAIN {
            r_idx += 1;
            continue;
        }

        let mut next_r = r_idx + 1;
        for &l_hit in left_hits {
            let mut l_start = l_hit;
            let mut r_start = r_idx;
            let mut l_end = l_hit + 1;
            let mut r_end = r_idx + 1;
            let mut min_freq = count;

            while l_start > 0 && r_start > 0 && left[l_start - 1] == right[r_start - 1] {
                l_start -= 1;
                r_start -= 1;
                if let Some(hits) = positions.get(left[l_start]) {
                    min_freq = min_freq.min(hits.len());
                }
            }
            while l_end < left.len() && r_end < right.len() && left[l_end] == right[r_end] {
                if let Some(hits) = positions.get(left[l_end]) {
                    min_freq = min_freq.min(hits.len());
                }
                l_end += 1;
                r_end += 1;
            }

            if r_end > next_r {
                next_r = r_end;
            }

            let run_len = l_end - l_start;
            let is_better = match best {
                None => true,
                Some((_, _, best_len, best_freq)) => {
                    min_freq < best_freq || (min_freq == best_freq && run_len > best_len)
                }
            };
            if is_better {
                best = Some((l_start, r_start, run_len, min_freq));
            }
        }
        r_idx = next_r;
    }

    best.map(|(l, r, len, _)| (l, r, len))
}

fn push_myers_ops(
    left: &[&str],
    right: &[&str],
    left_off: usize,
    right_off: usize,
    out: &mut Vec<DiffOp>,
) {
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(left, right);
    for op in diff.ops() {
        let shifted = match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => DiffOp::Equal {
                old_index: old_index + left_off,
                new_index: new_index + right_off,
                len,
            },
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => DiffOp::Delete {
                old_index: old_index + left_off,
                old_len,
                new_index: new_index + right_off,
            },
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => DiffOp::Insert {
                old_index: old_index + left_off,
                new_index: new_index + right_off,
                new_len,
            },
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => DiffOp::Replace {
                old_index: old_index + left_off,
                old_len,
                new_index: new_index + right_off,
                new_len,
            },
        };
        out.push(shifted);
    }
}

fn coalesce_diff_ops(ops: Vec<DiffOp>) -> Vec<DiffOp> {
    let mut merged: Vec<DiffOp> = Vec::with_capacity(ops.len());
    for op in ops {
        match (merged.last_mut(), op) {
            (Some(DiffOp::Equal { len: prev_len, .. }), DiffOp::Equal { len, .. }) => {
                *prev_len += len;
            }
            (
                Some(DiffOp::Delete {
                    old_index,
                    old_len,
                    new_index,
                }),
                DiffOp::Insert { new_len, .. },
            ) => {
                let replaced = DiffOp::Replace {
                    old_index: *old_index,
                    old_len: *old_len,
                    new_index: *new_index,
                    new_len,
                };
                if let Some(last) = merged.last_mut() {
                    *last = replaced;
                }
            }
            (
                Some(DiffOp::Insert {
                    old_index,
                    new_index,
                    new_len,
                }),
                DiffOp::Delete { old_len, .. },
            ) => {
                let replaced = DiffOp::Replace {
                    old_index: *old_index,
                    old_len,
                    new_index: *new_index,
                    new_len: *new_len,
                };
                if let Some(last) = merged.last_mut() {
                    *last = replaced;
                }
            }
            (
                Some(DiffOp::Replace {
                    old_len: p_old,
                    new_len: p_new,
                    ..
                }),
                DiffOp::Delete { old_len, .. },
            ) => {
                *p_old += old_len;
                let _ = p_new;
            }
            (Some(DiffOp::Replace { new_len: p_new, .. }), DiffOp::Insert { new_len, .. }) => {
                *p_new += new_len;
            }
            (Some(DiffOp::Delete { old_len: p_old, .. }), DiffOp::Delete { old_len, .. }) => {
                *p_old += old_len;
            }
            (Some(DiffOp::Insert { new_len: p_new, .. }), DiffOp::Insert { new_len, .. }) => {
                *p_new += new_len;
            }
            _ => merged.push(op),
        }
    }
    merged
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

struct ParsedLine<'a> {
    display: &'a str,
    eol: &'a str,
}

fn parse_lines(input: &str) -> Vec<ParsedLine<'_>> {
    if input.is_empty() {
        return Vec::new();
    }
    let bytes = input.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0_usize;
    let mut idx = 0_usize;

    while idx < bytes.len() {
        match bytes[idx] {
            b'\r' => {
                if idx + 1 < bytes.len() && bytes[idx + 1] == b'\n' {
                    lines.push(ParsedLine {
                        display: &input[start..idx],
                        eol: "\r\n",
                    });
                    idx += 2;
                    start = idx;
                } else {
                    lines.push(ParsedLine {
                        display: &input[start..idx],
                        eol: "\r",
                    });
                    idx += 1;
                    start = idx;
                }
            }
            b'\n' => {
                lines.push(ParsedLine {
                    display: &input[start..idx],
                    eol: "\n",
                });
                idx += 1;
                start = idx;
            }
            _ => {
                idx += 1;
            }
        }
    }

    if start < bytes.len() {
        lines.push(ParsedLine {
            display: &input[start..],
            eol: "",
        });
    }

    lines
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

    let (l_lead, l_core, l_trail) = if options.whitespace == WhitespaceMode::IgnoreTrim {
        split_trim_tokens(&left_tokens)
    } else {
        (&[][..], left_tokens.as_slice(), &[][..])
    };
    let (r_lead, r_core, r_trail) = if options.whitespace == WhitespaceMode::IgnoreTrim {
        split_trim_tokens(&right_tokens)
    } else {
        (&[][..], right_tokens.as_slice(), &[][..])
    };

    let left_keys: Vec<Cow<'_, str>> = l_core.iter().map(|t| normalize_token(t, options)).collect();
    let right_keys: Vec<Cow<'_, str>> =
        r_core.iter().map(|t| normalize_token(t, options)).collect();
    let left_refs: Vec<&str> = left_keys.iter().map(Cow::as_ref).collect();
    let right_refs: Vec<&str> = right_keys.iter().map(Cow::as_ref).collect();

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(&left_refs, &right_refs);

    let mut left_segments = Vec::new();
    let mut right_segments = Vec::new();

    for token in l_lead {
        push_segment(&mut left_segments, token, false);
    }
    for token in r_lead {
        push_segment(&mut right_segments, token, false);
    }

    for op in diff.ops() {
        match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for offset in 0..len {
                    push_segment(&mut left_segments, l_core[old_index + offset], false);
                    push_segment(&mut right_segments, r_core[new_index + offset], false);
                }
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => {
                for token in &l_core[old_index..old_index + old_len] {
                    push_segment(&mut left_segments, token, true);
                }
            }
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                for token in &r_core[new_index..new_index + new_len] {
                    push_segment(&mut right_segments, token, true);
                }
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                for token in &l_core[old_index..old_index + old_len] {
                    push_segment(&mut left_segments, token, true);
                }
                for token in &r_core[new_index..new_index + new_len] {
                    push_segment(&mut right_segments, token, true);
                }
            }
        }
    }

    for token in l_trail {
        push_segment(&mut left_segments, token, false);
    }
    for token in r_trail {
        push_segment(&mut right_segments, token, false);
    }

    (left_segments, right_segments)
}

fn split_trim_tokens<'a>(tokens: &'a [&'a str]) -> (&'a [&'a str], &'a [&'a str], &'a [&'a str]) {
    let mut start = 0_usize;
    while start < tokens.len() && tokens[start].chars().all(char::is_whitespace) {
        start += 1;
    }
    let mut end = tokens.len();
    while end > start && tokens[end - 1].chars().all(char::is_whitespace) {
        end -= 1;
    }
    (&tokens[..start], &tokens[start..end], &tokens[end..])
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

    #[test]
    fn histogram_diff_anchors_low_frequency_repeated_blocks_and_splits_cr_lines() {
        // Standalone CR (`\r`) line endings must split into distinct lines.
        let cr_res = compute_diff(
            "alpha\rbeta\rgamma",
            "alpha\rBETA\rgamma",
            &DiffOptions::default(),
        );
        assert_eq!(cr_res.rows.len(), 3);
        assert_eq!(cr_res.unchanged, 2);
        assert_eq!(cr_res.modified, 1);

        // IgnoreTrim inline diff must not highlight leading/trailing indentation changes.
        let (l_seg, r_seg) = compute_inline_segments(
            "    const x = 1;  ",
            "  const x = 2;",
            &DiffOptions {
                whitespace: WhitespaceMode::IgnoreTrim,
                ..DiffOptions::default()
            },
        );
        assert!(
            l_seg
                .iter()
                .any(|s| !s.emphasized && s.text.starts_with("    "))
        );
        assert!(l_seg.iter().any(|s| s.emphasized && s.text == "1"));
        assert!(r_seg.iter().any(|s| s.emphasized && s.text == "2"));
        assert!(
            !l_seg
                .iter()
                .any(|s| s.emphasized && s.text.trim().is_empty())
        );

        // Histogram diff anchors on repeated low-frequency lines even when no line is unique (count == 2).
        let left = "sep\nsep\nsep\nanchor_a\nanchor_b\nsep\nanchor_a\nanchor_b\n";
        let right = "sep\nnew_block\nsep\nanchor_a\nanchor_b\nsep\nanchor_a\nanchor_b\n";
        let hist = compute_diff(
            left,
            right,
            &DiffOptions {
                algorithm: DiffAlgorithm::Histogram,
                ..DiffOptions::default()
            },
        );
        assert_eq!(hist.unchanged, 7);
        assert_eq!(hist.modified, 1);
    }
}
