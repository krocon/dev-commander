use super::{DiffOptions, InlineSegment, WhitespaceMode};
use similar::{Algorithm, DiffOp, TextDiff};
use std::borrow::Cow;

const MAX_INLINE_DIFF_BYTES: usize = 4096;

pub(super) struct ParsedLine<'a> {
    pub(super) display: &'a str,
    pub(super) eol: &'a str,
}

pub(super) fn parse_lines(input: &str) -> Vec<ParsedLine<'_>> {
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

pub(super) fn normalize_for_compare<'a>(
    line: &ParsedLine<'a>,
    options: &DiffOptions,
) -> Cow<'a, str> {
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
