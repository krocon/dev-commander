//! Hippie Completion / Cyclic Expand Word engine (`Alt+/` & `Alt+Shift+/`, Prompt 004).
//!
//! Language-agnostic cyclic word expansion that works everywhere (code, comments, strings,
//! Markdown, YAML, large files, and without LSP).
//!
//! Ordering matches WebStorm / Emacs Hippie Expand:
//! 1. Active document words matching the prefix at caret, sorted by smallest line distance
//!    to the caret, breaking ties by preferring words above/before the caret over words below/after,
//!    and closest column distance within the same line.
//! 2. Words from other open editor buffers (in buffer order), deduplicated globally.

use crate::document::EditorPosition;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Single deduplicated candidate returned by [`collect_hippie_candidates`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HippieCandidate {
    pub word: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_buffer_id: Option<String>,
    pub line_distance: usize,
    pub above_caret: bool,
}

/// Complete prefix span and ordered candidate list for a Hippie Expand cycling session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HippieCompletionResult {
    pub prefix: String,
    pub replace_start: EditorPosition,
    pub replace_end: EditorPosition,
    pub candidates: Vec<HippieCandidate>,
}

/// Stateful cycling helper for forward (`Alt+/`) and backward (`Alt+Shift+/`) expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HippieCycleSession {
    pub prefix: String,
    pub candidates: Vec<String>,
    index: Option<usize>,
}

impl HippieCycleSession {
    /// Creates a new cycling session from a [`HippieCompletionResult`].
    #[must_use]
    pub fn from_result(result: &HippieCompletionResult) -> Self {
        Self {
            prefix: result.prefix.clone(),
            candidates: result.candidates.iter().map(|c| c.word.clone()).collect(),
            index: None,
        }
    }

    /// Advances forward (`direction > 0`) or backward (`direction < 0`) and returns the chosen word.
    pub fn step(&mut self, direction: i8) -> Option<&str> {
        let len = self.candidates.len();
        if len == 0 {
            return None;
        }
        let next_idx = match self.index {
            None => {
                if direction < 0 {
                    len - 1
                } else {
                    0
                }
            }
            Some(cur) => {
                if direction < 0 {
                    (cur + len - 1) % len
                } else {
                    (cur + 1) % len
                }
            }
        };
        self.index = Some(next_idx);
        self.candidates.get(next_idx).map(String::as_str)
    }

    /// Returns the current 0-based candidate index if cycling has started.
    #[must_use]
    pub const fn current_index(&self) -> Option<usize> {
        self.index
    }
}

/// Collects deduplicated, distance-ordered Hippie Expand word candidates for the prefix immediately
/// before 1-based `pos` in `active_text`, followed by words from `other_buffers`.
#[must_use]
pub fn collect_hippie_candidates(
    active_text: &str,
    pos: EditorPosition,
    other_buffers: &[(String, String)],
    max_candidates: usize,
) -> HippieCompletionResult {
    let limit = max_candidates.clamp(1, 500);
    let lines: Vec<&str> = active_text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let caret_line = pos.line.clamp(1, lines.len().max(1));
    let active_line = lines.get(caret_line - 1).copied().unwrap_or("");
    let line_chars: Vec<char> = active_line.chars().collect();
    let caret_col0 = pos.column.saturating_sub(1).min(line_chars.len());

    // Extract identifier prefix immediately before caret
    let mut start_col0 = caret_col0;
    while start_col0 > 0 && is_word_char(line_chars[start_col0 - 1]) {
        start_col0 -= 1;
    }
    let prefix: String = line_chars[start_col0..caret_col0].iter().collect();
    let replace_start = EditorPosition::new(caret_line, start_col0 + 1);
    let replace_end = EditorPosition::new(caret_line, caret_col0 + 1);

    if prefix.is_empty() {
        return HippieCompletionResult {
            prefix,
            replace_start,
            replace_end,
            candidates: Vec::new(),
        };
    }

    // Collect every occurrence in the active document with exact distance metadata
    struct RawHit<'a> {
        word: &'a str,
        line_distance: usize,
        is_above_or_before: bool,
        col_distance: usize,
        case_exact: bool,
    }

    let prefix_lower = prefix.to_ascii_lowercase();
    let mut active_hits: Vec<RawHit<'_>> = Vec::new();

    for (line_idx, &line_str) in lines.iter().enumerate() {
        let line_no = line_idx + 1;
        let line_distance = line_no.abs_diff(caret_line);

        for (tok_start_col0, tok_end_col0, word) in scan_line_words(line_str) {
            // Skip the exact token currently being edited at the caret
            if line_no == caret_line && tok_start_col0 == start_col0 && tok_end_col0 >= caret_col0 {
                continue;
            }
            if word == prefix || word.len() <= prefix.len() {
                continue;
            }

            let case_exact = word.starts_with(&prefix);
            let case_insensitive =
                !case_exact && word.to_ascii_lowercase().starts_with(&prefix_lower);
            if !case_exact && !case_insensitive {
                continue;
            }

            let is_above_or_before = if line_no < caret_line {
                true
            } else if line_no > caret_line {
                false
            } else {
                tok_end_col0 <= start_col0
            };

            let col_distance = if line_no == caret_line {
                if is_above_or_before {
                    start_col0.saturating_sub(tok_end_col0)
                } else {
                    tok_start_col0.saturating_sub(caret_col0)
                }
            } else if is_above_or_before {
                // On lines above caret, words nearer the end of the line are closer to caret
                usize::MAX.saturating_sub(tok_start_col0)
            } else {
                tok_start_col0
            };

            active_hits.push(RawHit {
                word,
                line_distance,
                is_above_or_before,
                col_distance,
                case_exact,
            });
        }
    }

    // Sort: exact-case prefix first, then smallest line_distance, then above/before before below/after,
    // then smallest col_distance within that line.
    active_hits.sort_by(|a, b| {
        b.case_exact
            .cmp(&a.case_exact)
            .then_with(|| a.line_distance.cmp(&b.line_distance))
            .then_with(|| b.is_above_or_before.cmp(&a.is_above_or_before))
            .then_with(|| a.col_distance.cmp(&b.col_distance))
    });

    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(prefix.clone());
    let mut candidates: Vec<HippieCandidate> = Vec::new();

    for hit in active_hits {
        if candidates.len() >= limit {
            break;
        }
        if seen.insert(hit.word.to_owned()) {
            candidates.push(HippieCandidate {
                word: hit.word.to_owned(),
                source_buffer_id: None,
                line_distance: hit.line_distance,
                above_caret: hit.is_above_or_before,
            });
        }
    }

    // Second pass: words from other open editor buffers (case-exact first, then case-insensitive)
    if candidates.len() < limit {
        let mut ci_fallback: Vec<(String, String)> = Vec::new();
        for (buf_id, buf_text) in other_buffers {
            if candidates.len() >= limit {
                break;
            }
            for line_str in buf_text.split('\n') {
                for (_, _, word) in scan_line_words(line_str) {
                    if word.len() <= prefix.len() || seen.contains(word) {
                        continue;
                    }
                    if word.starts_with(&prefix) {
                        if seen.insert(word.to_owned()) {
                            candidates.push(HippieCandidate {
                                word: word.to_owned(),
                                source_buffer_id: Some(buf_id.clone()),
                                line_distance: usize::MAX,
                                above_caret: false,
                            });
                            if candidates.len() >= limit {
                                break;
                            }
                        }
                    } else if word.to_ascii_lowercase().starts_with(&prefix_lower) {
                        ci_fallback.push((buf_id.clone(), word.to_owned()));
                    }
                }
                if candidates.len() >= limit {
                    break;
                }
            }
        }
        for (buf_id, word) in ci_fallback {
            if candidates.len() >= limit {
                break;
            }
            if seen.insert(word.clone()) {
                candidates.push(HippieCandidate {
                    word,
                    source_buffer_id: Some(buf_id),
                    line_distance: usize::MAX,
                    above_caret: false,
                });
            }
        }
    }

    HippieCompletionResult {
        prefix,
        replace_start,
        replace_end,
        candidates,
    }
}

fn scan_line_words(line: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut start_byte: Option<usize> = None;
    let mut start_col = 0_usize;
    let mut col = 0_usize;

    for (byte_idx, ch) in line.char_indices() {
        if is_word_char(ch) {
            if start_byte.is_none() {
                start_byte = Some(byte_idx);
                start_col = col;
            }
        } else if let Some(sb) = start_byte.take() {
            out.push((start_col, col, &line[sb..byte_idx]));
        }
        col += 1;
    }
    if let Some(sb) = start_byte {
        out.push((start_col, col, &line[sb..]));
    }
    out
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_nearest_above_before_below_and_deduplicates_across_buffers() {
        let active = [
            "const orderFarAbove = 1;",
            "const orderNearAbove = 2;",
            "const x = ord",
            "const orderNearBelow = 3;",
            "const orderNearAbove = 4;", // duplicate
            "const orderFarBelow = 5;",
        ]
        .join("\n");

        let other = vec![(
            "buf-2".to_owned(),
            "export function orderFromOtherTab() {}\nconst orderNearAbove = 9;".to_owned(),
        )];

        let res = collect_hippie_candidates(&active, EditorPosition::new(3, 14), &other, 50);
        assert_eq!(res.prefix, "ord");
        assert_eq!(res.replace_start, EditorPosition::new(3, 11));
        assert_eq!(res.replace_end, EditorPosition::new(3, 14));

        let words: Vec<&str> = res.candidates.iter().map(|c| c.word.as_str()).collect();
        assert_eq!(
            words,
            vec![
                "orderNearAbove",
                "orderNearBelow",
                "orderFarAbove",
                "orderFarBelow",
                "orderFromOtherTab",
            ]
        );
        assert!(res.candidates[0].above_caret);
        assert_eq!(res.candidates[0].line_distance, 1);
        assert_eq!(res.candidates[4].source_buffer_id.as_deref(), Some("buf-2"));
    }

    #[test]
    fn cycles_forward_and_backward_with_wraparound() {
        let active = "const alphaOne = 1;\nconst alphaTwo = 2;\nconst x = alp";
        let res = collect_hippie_candidates(active, EditorPosition::new(3, 14), &[], 50);
        let mut session = HippieCycleSession::from_result(&res);

        assert_eq!(session.step(1), Some("alphaTwo"));
        assert_eq!(session.step(1), Some("alphaOne"));
        assert_eq!(session.step(1), Some("alphaTwo")); // wraps around
        assert_eq!(session.step(-1), Some("alphaOne")); // backward wraps
    }
}
