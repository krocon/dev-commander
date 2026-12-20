use similar::{Algorithm, DiffOp, TextDiff};
use std::collections::HashMap;

const MAX_HISTOGRAM_CHAIN: usize = 64;
const MAX_HISTOGRAM_DEPTH: usize = 64;

/// Git-style Histogram diff: anchors recursively on the lowest-frequency common line
/// (count <= `MAX_HISTOGRAM_CHAIN`), expanding to the longest contiguous matching block,
/// falling back to Myers when no low-frequency common line exists.
pub(super) fn compute_diff_ops_histogram(left: &[&str], right: &[&str]) -> Vec<DiffOp> {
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
