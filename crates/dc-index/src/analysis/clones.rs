use super::{round2, strip_sql_comments_line};
use crate::models::{CodeCloneGroup, CodeCloneInstance};
use crate::parser::{
    detect_language, normalize_rel_path, rust_char_literal_end, strip_c_style_comments_line,
};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub(super) struct CloneToken {
    pub(super) raw: String,
    norm: String,
    line: u32,
}

/// Detects Type-1 (exact) and Type-2 (normalized identifier & literal) duplicate code blocks
/// across `files` using rolling hashes over comment-/whitespace-free token streams.
pub fn detect_code_clones(files: &[(String, String)], min_tokens: usize) -> Vec<CodeCloneGroup> {
    let window = min_tokens.max(5);
    let tokenized: Vec<(String, Vec<CloneToken>, Vec<String>)> = files
        .iter()
        .map(|(path, text)| {
            let norm_path = normalize_rel_path(path);
            let lang = detect_language(&norm_path);
            let tokens = tokenize_for_clones(text, lang);
            let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
            (norm_path, tokens, lines)
        })
        .collect();

    // Rolling hash over normalized tokens of length `window`.
    const BASE: u64 = 1_000_003;
    let mut base_pow: u64 = 1;
    for _ in 1..window {
        base_pow = base_pow.wrapping_mul(BASE);
    }

    let mut buckets: HashMap<u64, Vec<(usize, usize)>> = HashMap::new();
    let mut token_hashes: Vec<Vec<u64>> = Vec::with_capacity(tokenized.len());

    for (file_idx, (_, tokens, _)) in tokenized.iter().enumerate() {
        let hashes: Vec<u64> = tokens.iter().map(|t| fnv1a_64(t.norm.as_bytes())).collect();
        if hashes.len() >= window {
            let mut h: u64 = 0;
            for &val in &hashes[..window] {
                h = h.wrapping_mul(BASE).wrapping_add(val);
            }
            buckets.entry(h).or_default().push((file_idx, 0));

            for start in 1..=(hashes.len() - window) {
                let outgoing = hashes[start - 1].wrapping_mul(base_pow);
                h = h
                    .wrapping_sub(outgoing)
                    .wrapping_mul(BASE)
                    .wrapping_add(hashes[start + window - 1]);
                buckets.entry(h).or_default().push((file_idx, start));
            }
        }
        token_hashes.push(hashes);
    }

    // Track covered `(file_idx, start_tok..end_tok)` ranges so shifted windows are collapsed.
    let mut covered_spans: Vec<Vec<(usize, usize)>> = vec![Vec::new(); tokenized.len()];
    let mut raw_groups: Vec<CodeCloneGroup> = Vec::new();

    // Sort bucket keys deterministically by earliest (file_idx, start) occurrence.
    let mut candidate_buckets: Vec<Vec<(usize, usize)>> =
        buckets.into_values().filter(|occ| occ.len() >= 2).collect();
    candidate_buckets.sort_by(|a, b| a.first().cmp(&b.first()));

    for occurrences in candidate_buckets {
        // Partition bucket by exact normalized token sequence to eliminate hash collisions.
        let mut sub_groups: Vec<Vec<(usize, usize)>> = Vec::new();
        for &(f_idx, start) in &occurrences {
            let slice = &tokenized[f_idx].1[start..start + window];
            if let Some(group) = sub_groups.iter_mut().find(|g| {
                let (gf, gs) = g[0];
                norm_slices_equal(&tokenized[gf].1[gs..gs + window], slice)
            }) {
                // Prevent overlapping matches within the same file.
                let overlaps_same_file = group
                    .iter()
                    .any(|&(ef, es)| ef == f_idx && es.abs_diff(start) < window);
                if !overlaps_same_file {
                    group.push((f_idx, start));
                }
            } else {
                sub_groups.push(vec![(f_idx, start)]);
            }
        }

        for mut group in sub_groups {
            if group.len() < 2 {
                continue;
            }
            group.sort();

            // Skip if all occurrences in this group are already covered by an earlier maximal span.
            let all_covered = group
                .iter()
                .all(|&(f, s)| is_span_covered(&covered_spans[f], s, s + window));
            if all_covered {
                continue;
            }

            // Extend forward as far as every instance in the group continues to match identically.
            let mut match_len = window;
            while let Some(first_tok) = tokenized[group[0].0].1.get(group[0].1 + match_len) {
                let all_match = group[1..].iter().all(|&(f, s)| {
                    tokenized[f]
                        .1
                        .get(s + match_len)
                        .is_some_and(|t| t.norm == first_tok.norm)
                });
                if !all_match {
                    break;
                }
                // Stop before any two instances in the same file overlap.
                let would_overlap = group.iter().enumerate().any(|(i, &(fa, sa))| {
                    group[i + 1..]
                        .iter()
                        .any(|&(fb, sb)| fa == fb && sa + match_len + 1 > sb)
                });
                if would_overlap {
                    break;
                }
                match_len += 1;
            }

            // Record spans as covered.
            for &(f, s) in &group {
                covered_spans[f].push((s, s + match_len));
            }

            // Determine Type-1 vs Type-2 by comparing raw token streams against the first instance.
            let (f0, s0) = group[0];
            let base_raw = &tokenized[f0].1[s0..s0 + match_len];
            let mut min_raw_ratio = 1.0_f64;
            let mut all_exact = true;
            for &(f, s) in &group[1..] {
                let other = &tokenized[f].1[s..s + match_len];
                let matching = base_raw
                    .iter()
                    .zip(other.iter())
                    .filter(|(a, b)| a.raw == b.raw)
                    .count();
                if matching < match_len {
                    all_exact = false;
                }
                let ratio = matching as f64 / match_len.max(1) as f64;
                if ratio < min_raw_ratio {
                    min_raw_ratio = ratio;
                }
            }

            let clone_type = if all_exact { "type1" } else { "type2" }.to_string();
            let similarity = if all_exact {
                1.0
            } else {
                round2(min_raw_ratio.clamp(0.0, 0.99))
            };

            let mut instances = Vec::with_capacity(group.len());
            let mut max_line_span = 0u32;
            for &(f, s) in &group {
                let toks = &tokenized[f].1;
                let start_line = toks[s].line;
                let end_line = toks[s + match_len - 1].line;
                let span_lines = end_line.saturating_sub(start_line) + 1;
                if span_lines > max_line_span {
                    max_line_span = span_lines;
                }
                let snippet = build_snippet(&tokenized[f].2, start_line, end_line);
                instances.push(CodeCloneInstance {
                    rel_path: tokenized[f].0.clone(),
                    start_line,
                    end_line,
                    snippet,
                });
            }

            instances.sort_by(|a, b| {
                a.rel_path
                    .cmp(&b.rel_path)
                    .then_with(|| a.start_line.cmp(&b.start_line))
            });

            raw_groups.push(CodeCloneGroup {
                id: String::new(),
                clone_type,
                token_count: match_len,
                line_count: max_line_span,
                similarity,
                instances,
            });
        }
    }

    raw_groups.sort_by(|a, b| {
        b.token_count
            .cmp(&a.token_count)
            .then_with(|| b.instances.len().cmp(&a.instances.len()))
            .then_with(|| {
                a.instances
                    .first()
                    .map(|i| (&i.rel_path, i.start_line))
                    .cmp(&b.instances.first().map(|i| (&i.rel_path, i.start_line)))
            })
    });

    for (idx, group) in raw_groups.iter_mut().enumerate() {
        group.id = format!("clone-{}", idx + 1);
    }
    raw_groups
}

pub(super) fn tokenize_for_clones(text: &str, language: &str) -> Vec<CloneToken> {
    let is_rust = language == "rust";
    let is_sql = language == "sql";
    let mut tokens = Vec::new();
    let mut in_block = false;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(line_idx + 1).unwrap_or(u32::MAX);
        let code = if is_sql {
            strip_sql_comments_line(raw_line, &mut in_block)
        } else {
            strip_c_style_comments_line(raw_line, &mut in_block, is_rust)
        };
        let bytes = code.as_bytes();
        let len = bytes.len();
        let mut i = 0;

        while i < len {
            let b = bytes[i];
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            // String literal
            if b == b'"' || (!is_rust && (b == b'\'' || b == b'`')) {
                let start = i;
                let q = b;
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 1;
                        if let Some(escaped) = code[i..].chars().next() {
                            i += escaped.len_utf8();
                        }
                        continue;
                    }
                    if bytes[i] == q {
                        i += 1;
                        break;
                    }
                    if let Some(ch) = code[i..].chars().next() {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let raw = code[start..i].to_string();
                tokens.push(CloneToken {
                    raw,
                    norm: "$STR".to_string(),
                    line: line_no,
                });
                continue;
            }
            if is_rust
                && b == b'\''
                && let Some(end) = rust_char_literal_end(bytes, i)
            {
                tokens.push(CloneToken {
                    raw: code[i..end].to_string(),
                    norm: "$STR".to_string(),
                    line: line_no,
                });
                i = end;
                continue;
            }
            // Numeric literal
            if b.is_ascii_digit() {
                let start = i;
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                let raw = code[start..i].to_string();
                tokens.push(CloneToken {
                    raw,
                    norm: "$NUM".to_string(),
                    line: line_no,
                });
                continue;
            }
            // Identifier or keyword
            if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
                let start = i;
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
                {
                    i += 1;
                }
                let raw = code[start..i].to_string();
                let norm = if is_language_keyword(&raw) {
                    raw.clone()
                } else {
                    "$ID".to_string()
                };
                tokens.push(CloneToken {
                    raw,
                    norm,
                    line: line_no,
                });
                continue;
            }
            // Two-char operator or single punct (only slice ASCII pairs to preserve UTF-8 boundaries)
            if i + 1 < len && bytes[i].is_ascii() && bytes[i + 1].is_ascii() {
                let two = &code[i..i + 2];
                if matches!(
                    two,
                    "==" | "!="
                        | "<="
                        | ">="
                        | "&&"
                        | "||"
                        | "??"
                        | "=>"
                        | "->"
                        | "::"
                        | "+="
                        | "-="
                        | "*="
                        | "/="
                ) {
                    tokens.push(CloneToken {
                        raw: two.to_string(),
                        norm: two.to_string(),
                        line: line_no,
                    });
                    i += 2;
                    continue;
                }
            }
            if let Some(ch) = code[i..].chars().next() {
                let s = ch.to_string();
                tokens.push(CloneToken {
                    raw: s.clone(),
                    norm: s,
                    line: line_no,
                });
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    tokens
}

fn is_language_keyword(word: &str) -> bool {
    matches!(
        word,
        "abstract"
            | "as"
            | "async"
            | "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "crate"
            | "default"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "extern"
            | "false"
            | "finally"
            | "fn"
            | "for"
            | "from"
            | "function"
            | "if"
            | "impl"
            | "implements"
            | "import"
            | "in"
            | "interface"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "new"
            | "null"
            | "private"
            | "protected"
            | "pub"
            | "public"
            | "readonly"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "trait"
            | "true"
            | "try"
            | "type"
            | "typeof"
            | "undefined"
            | "unsafe"
            | "use"
            | "var"
            | "void"
            | "where"
            | "while"
            | "yield"
    )
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn norm_slices_equal(a: &[CloneToken], b: &[CloneToken]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.norm == y.norm)
}

fn is_span_covered(spans: &[(usize, usize)], start: usize, end: usize) -> bool {
    spans.iter().any(|&(cs, ce)| start >= cs && end <= ce)
}

fn build_snippet(lines: &[String], start_line: u32, end_line: u32) -> String {
    let start_idx = usize::try_from(start_line.saturating_sub(1)).unwrap_or(0);
    let end_idx = usize::try_from(end_line)
        .unwrap_or(lines.len())
        .min(lines.len());
    if start_idx >= end_idx {
        return String::new();
    }
    let slice = &lines[start_idx..end_idx.min(start_idx + 8)];
    let joined = slice.join("\n");
    if joined.chars().count() <= 400 {
        joined
    } else {
        let mut s: String = joined.chars().take(397).collect();
        s.push_str("...");
        s
    }
}
