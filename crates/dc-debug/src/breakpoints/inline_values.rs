use crate::models::{DebugVariable, InlineDebugValue};
use std::collections::BTreeMap;

pub(super) const MAX_INLINE_VALUE_CHARS: usize = 80;

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

/// Strips single-line comments, multi-line `/* ... */` block comments, and string/template/raw
/// literals across `source_lines` while tracking block-comment state across lines and computing
/// per-line brace scope stacks so inline variable extraction avoids comments, strings, property
/// accesses, and closed inner blocks.
struct CleanedLine {
    code: String,
    scope_id_path: Vec<u32>,
}

fn preprocess_source_for_inline_values(source_lines: &[&str]) -> Vec<CleanedLine> {
    let mut cleaned = Vec::with_capacity(source_lines.len());
    let mut in_block_comment = false;
    let mut in_template_string = false;
    let mut next_scope_id: u32 = 1;
    let mut scope_stack: Vec<u32> = vec![0];

    for line in source_lines {
        let mut out = String::with_capacity(line.len());
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let line_scope_before = scope_stack.clone();

        while i < chars.len() {
            let ch = chars[i];
            if in_block_comment {
                if ch == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    in_block_comment = false;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                    continue;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            if in_template_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '`' {
                    in_template_string = false;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            if let Some(active_quote) = quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == active_quote {
                    quote = None;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            // Line comment `//`
            if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
                break;
            }
            // Block comment `/*`
            if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                in_block_comment = true;
                out.push(' ');
                out.push(' ');
                i += 2;
                continue;
            }
            // Rust raw string literal `r#"..."#`
            if ch == 'r' && i + 1 < chars.len() && (chars[i + 1] == '#' || chars[i + 1] == '"') {
                let mut hashes = 0usize;
                let mut j = i + 1;
                while j < chars.len() && chars[j] == '#' {
                    hashes += 1;
                    j += 1;
                }
                if j < chars.len() && chars[j] == '"' {
                    let prev_ok = i == 0 || !is_ident_char(chars[i - 1]);
                    if prev_ok {
                        j += 1;
                        while j < chars.len() {
                            if chars[j] == '"' {
                                let mut matched_hashes = 0usize;
                                while matched_hashes < hashes
                                    && j + 1 + matched_hashes < chars.len()
                                    && chars[j + 1 + matched_hashes] == '#'
                                {
                                    matched_hashes += 1;
                                }
                                if matched_hashes == hashes {
                                    j += 1 + hashes;
                                    break;
                                }
                            }
                            j += 1;
                        }
                        for _ in i..j {
                            out.push(' ');
                        }
                        i = j;
                        continue;
                    }
                }
            }

            if ch == '`' {
                in_template_string = true;
                out.push(' ');
                i += 1;
                continue;
            }
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                out.push(' ');
                i += 1;
                continue;
            }

            if ch == '{' {
                let id = next_scope_id;
                next_scope_id = next_scope_id.saturating_add(1);
                scope_stack.push(id);
            } else if ch == '}' && scope_stack.len() > 1 {
                scope_stack.pop();
            }

            out.push(ch);
            i += 1;
        }

        // Anchor lines with `{` (e.g. `if (x > 0) {`) in their enclosing scope so variables read
        // in the header stay visible outside the block body.
        let scope_id_path = if line_scope_before.len() <= scope_stack.len() {
            line_scope_before
        } else {
            scope_stack.clone()
        };
        cleaned.push(CleanedLine {
            code: out,
            scope_id_path,
        });
    }

    cleaned
}

fn cleaned_line_contains_identifier(cleaned: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let mut start = 0;

    while let Some(rel_idx) = cleaned[start..].find(ident) {
        let abs_start = start + rel_idx;
        let abs_end = abs_start + ident.len();

        let prev_char = cleaned[..abs_start].chars().next_back();
        let prev_ok = prev_char.is_none_or(|c| !is_ident_char(c) && c != '.' && c != ':');
        let next_ok = cleaned[abs_end..]
            .chars()
            .next()
            .is_none_or(|c| !is_ident_char(c));

        // Skip object literal keys like `{ total: 10 }` where `:` immediately follows (ignoring whitespace),
        // unless it's a TypeScript type annotation after `const`/`let`/`var`/parameter declaration.
        let trimmed_after = cleaned[abs_end..].trim_start();
        let is_object_key = trimmed_after.starts_with(':')
            && !trimmed_after.starts_with("::")
            && !cleaned[..abs_start].contains("let ")
            && !cleaned[..abs_start].contains("const ")
            && !cleaned[..abs_start].contains("var ")
            && !cleaned[..abs_start].contains("fn ")
            && !cleaned[..abs_start].contains("function ");

        if prev_ok && next_ok && !is_object_key {
            return true;
        }
        start = abs_end;
    }

    false
}

fn is_scope_ancestor(candidate: &[u32], active: &[u32]) -> bool {
    candidate.len() <= active.len() && active.starts_with(candidate)
}

fn truncate_display_value(value: &str, max_chars: usize) -> String {
    let count = value.chars().count();
    if count <= max_chars {
        return value.to_owned();
    }
    let prefix: String = value.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{prefix}...")
}

/// Extracts WebStorm-style inline variable annotations for lines up to `active_line` (1-based).
///
/// Scope- and lexer-aware: ignores single-line and multi-line block comments, string/template/raw
/// literals, property accesses (`obj.x`), and references confined to closed sibling/inner blocks
/// that are not in the active lexical scope chain.
pub fn extract_inline_values(
    file_path: &str,
    source_lines: &[&str],
    active_line: u32,
    variables: &[DebugVariable],
    previous_values: &BTreeMap<String, String>,
) -> Vec<InlineDebugValue> {
    if source_lines.is_empty() || active_line == 0 || variables.is_empty() {
        return Vec::new();
    }

    let max_idx = (active_line as usize).min(source_lines.len());
    let preprocessed = preprocess_source_for_inline_values(&source_lines[..max_idx]);
    let active_scope = preprocessed
        .last()
        .map(|l| l.scope_id_path.as_slice())
        .unwrap_or(&[0]);
    let mut results = Vec::new();

    for var in variables {
        if var.name.trim().is_empty() || !var.name.chars().all(is_ident_char) {
            continue;
        }

        // Prefer the most recent line <= active_line in an active enclosing scope, falling back
        // to any non-comment code line if the adapter reports a hoisted/closure variable.
        let mut matched_line: Option<u32> = None;
        for idx in (0..preprocessed.len()).rev() {
            if is_scope_ancestor(&preprocessed[idx].scope_id_path, active_scope)
                && cleaned_line_contains_identifier(&preprocessed[idx].code, &var.name)
            {
                matched_line = Some((idx + 1) as u32);
                break;
            }
        }

        if let Some(line) = matched_line {
            let changed = var.changed
                || previous_values
                    .get(&var.name)
                    .is_some_and(|prev| prev != &var.value);
            results.push(InlineDebugValue {
                file_path: file_path.to_owned(),
                line,
                name: var.name.clone(),
                value: truncate_display_value(&var.value, MAX_INLINE_VALUE_CHARS),
                var_type: var.var_type.clone(),
                changed,
            });
        }
    }

    results.sort_by(|a, b| a.line.cmp(&b.line).then_with(|| a.name.cmp(&b.name)));
    results
}
