//! Editor extras: language comments, snippet tab-stop expansion, CSS color swatches,
//! buffer word completion, and runnable script detection.
//!
//! Derived from `krocon/editlicious` (MIT) (`comment.rs`, `snippet.rs`, `colors.rs`, `complete.rs`).

use crate::document::{CoalesceKind, Document};
use crate::highlight::LanguageId;
use crate::language_pack::editor_config_for_pack;
use crate::session::EditorSession;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Line and block comment delimiters for a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommentStyle {
    pub line: Option<&'static str>,
    pub block: Option<(&'static str, &'static str)>,
}

/// Owned comment delimiters resolved dynamically from a language pack's `manifest.editor_config`
/// (with static fallback to [`comment_style_for`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedCommentStyle {
    pub line: Option<String>,
    pub block: Option<(String, String)>,
}

/// Resolves comment delimiters for `session`, preferring the active language pack's
/// `manifest.editor_config` (including dynamic `dc-ext` language packs with `PlainText` fallback).
#[must_use]
pub fn comment_style_for_session(session: &EditorSession) -> OwnedCommentStyle {
    if let Some(pack_id) = session.language_pack_id()
        && let Some(cfg) = editor_config_for_pack(pack_id)
        && (cfg.line_comment.is_some() || cfg.block_comment.is_some())
    {
        return OwnedCommentStyle {
            line: cfg.line_comment,
            block: cfg.block_comment.map(|[a, b]| (a, b)),
        };
    }
    let fallback = comment_style_for(session.language());
    OwnedCommentStyle {
        line: fallback.line.map(str::to_owned),
        block: fallback.block.map(|(a, b)| (a.to_owned(), b.to_owned())),
    }
}

/// Returns the comment syntax for `language`.
pub fn comment_style_for(language: LanguageId) -> CommentStyle {
    match language {
        LanguageId::JavaScript
        | LanguageId::TypeScript
        | LanguageId::Java
        | LanguageId::Rust
        | LanguageId::Json
        | LanguageId::Go
        | LanguageId::C
        | LanguageId::Cpp
        | LanguageId::CSharp
        | LanguageId::Php
        | LanguageId::Kotlin
        | LanguageId::Swift
        | LanguageId::Protobuf => CommentStyle {
            line: Some("//"),
            block: Some(("/*", "*/")),
        },
        LanguageId::Zig => CommentStyle {
            line: Some("//"),
            block: None,
        },
        LanguageId::Lua => CommentStyle {
            line: Some("--"),
            block: Some(("--[[", "]]")),
        },
        LanguageId::Sql => CommentStyle {
            line: Some("--"),
            block: Some(("/*", "*/")),
        },
        LanguageId::Css => CommentStyle {
            line: None,
            block: Some(("/*", "*/")),
        },
        LanguageId::Html
        | LanguageId::Xml
        | LanguageId::Markdown
        | LanguageId::Svelte
        | LanguageId::Vue => CommentStyle {
            line: None,
            block: Some(("<!--", "-->")),
        },
        LanguageId::Ruby => CommentStyle {
            line: Some("#"),
            block: Some(("=begin", "=end")),
        },
        LanguageId::Hcl => CommentStyle {
            line: Some("#"),
            block: Some(("/*", "*/")),
        },
        LanguageId::Python
        | LanguageId::Dockerfile
        | LanguageId::Toml
        | LanguageId::Yaml
        | LanguageId::Bash
        | LanguageId::GraphQl
        | LanguageId::Http => CommentStyle {
            line: Some("#"),
            block: None,
        },
        LanguageId::PlainText => CommentStyle {
            line: Some("#"),
            block: None,
        },
    }
}

/// Toggles line comments across all lines touched by active carets/selections.
pub fn toggle_line_comment(session: &mut EditorSession) -> bool {
    let style = comment_style_for_session(session);
    let Some(prefix) = style.line.as_deref() else {
        return toggle_block_comment(session);
    };

    let line_indices = session.selected_line_indices();
    if line_indices.is_empty() {
        return false;
    }

    let prefix_with_space = format!("{prefix} ");
    let all_commented = line_indices.iter().all(|&line_idx| {
        let text = session.document().line_text(line_idx);
        let trimmed = text.trim_start();
        trimmed.is_empty() || trimmed.starts_with(prefix)
    });

    let mut edits = Vec::new();
    for line_idx in line_indices {
        let text = session.document().line_text(line_idx);
        let trimmed = text.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        let indent_chars = text.chars().count() - trimmed.chars().count();
        let (line_start, _) = session.document().line_char_range(line_idx);

        if all_commented {
            let remove_len = if trimmed.starts_with(&prefix_with_space) {
                prefix_with_space.chars().count()
            } else if trimmed.starts_with(prefix) {
                prefix.chars().count()
            } else {
                0
            };
            if remove_len > 0 {
                edits.push((
                    line_start + indent_chars,
                    line_start + indent_chars + remove_len,
                    String::new(),
                ));
            }
        } else {
            edits.push((
                line_start + indent_chars,
                line_start + indent_chars,
                prefix_with_space.clone(),
            ));
        }
    }

    if edits.is_empty() {
        return false;
    }
    session.apply_document_edits(edits, CoalesceKind::None);
    true
}

/// Toggles block comments around the active selection(s) or current line.
pub fn toggle_block_comment(session: &mut EditorSession) -> bool {
    let style = comment_style_for_session(session);
    let Some((open, close)) = style.block.as_ref() else {
        return false;
    };
    let open = open.as_str();
    let close = close.as_str();

    let open_chars = open.chars().count();
    let close_chars = close.chars().count();

    let mut ranges: Vec<(usize, usize)> = session
        .carets()
        .iter()
        .map(|caret| {
            let (a, b) = caret.char_range(session.document());
            if a == b {
                session
                    .document()
                    .line_char_range(caret.head.line.saturating_sub(1))
            } else {
                (a, b)
            }
        })
        .collect();

    ranges.sort_by_key(|&(a, b)| (a, b));
    ranges.dedup();

    let mut edits = Vec::new();
    for (start, end) in ranges {
        let selected = session.document().slice_chars(start, end);
        let trimmed = selected.trim();
        if trimmed.starts_with(open)
            && trimmed.ends_with(close)
            && trimmed.chars().count() >= open_chars + close_chars
        {
            let inner: String = trimmed
                .chars()
                .skip(open_chars)
                .take(trimmed.chars().count() - open_chars - close_chars)
                .collect();
            let unwrapped = inner
                .strip_prefix(' ')
                .and_then(|s| s.strip_suffix(' '))
                .unwrap_or(&inner)
                .to_owned();
            edits.push((start, end, unwrapped));
        } else {
            edits.push((start, end, format!("{open} {selected} {close}")));
        }
    }

    if edits.is_empty() {
        return false;
    }
    session.apply_document_edits(edits, CoalesceKind::None);
    true
}

/// A tab stop inside an expanded snippet (character offsets relative to expanded text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabStop {
    pub index: u32,
    pub start: usize,
    pub end: usize,
    pub placeholder: String,
}

/// Result of expanding a VS Code / TextMate-style snippet template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetExpansion {
    pub text: String,
    pub tab_stops: Vec<TabStop>,
}

/// Expands a snippet supporting `$0`, `$1`, `${1:placeholder}`, and `$$` while indenting newlines.
pub fn expand_snippet(template: &str, indent: &str) -> SnippetExpansion {
    let chars: Vec<char> = template.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(template.len());
    let mut tab_stops = Vec::new();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        if ch == '\n' {
            out.push('\n');
            out.push_str(indent);
            i += 1;
            continue;
        }
        if ch == '$' && i + 1 < len {
            if chars[i + 1] == '$' {
                out.push('$');
                i += 2;
                continue;
            }
            if chars[i + 1].is_ascii_digit() {
                let mut j = i + 1;
                while j < len && chars[j].is_ascii_digit() {
                    j += 1;
                }
                let digits: String = chars[i + 1..j].iter().collect();
                if let Ok(index) = digits.parse::<u32>() {
                    let pos = out.chars().count();
                    tab_stops.push(TabStop {
                        index,
                        start: pos,
                        end: pos,
                        placeholder: String::new(),
                    });
                    i = j;
                    continue;
                }
            }
            if chars[i + 1] == '{'
                && let Some((index, placeholder, next_idx)) = parse_braced_tab_stop(&chars, i + 2)
            {
                let start = out.chars().count();
                out.push_str(&placeholder);
                let end = out.chars().count();
                tab_stops.push(TabStop {
                    index,
                    start,
                    end,
                    placeholder,
                });
                i = next_idx;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }

    // Order tab stops: 1, 2, ... then 0 (final cursor stop) at the end.
    tab_stops.sort_by_key(|stop| (stop.index == 0, stop.index, stop.start));

    SnippetExpansion {
        text: out,
        tab_stops,
    }
}

fn parse_braced_tab_stop(chars: &[char], start: usize) -> Option<(u32, String, usize)> {
    let len = chars.len();
    let mut i = start;
    while i < len && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    let digits: String = chars[start..i].iter().collect();
    let index = digits.parse::<u32>().ok()?;
    if i < len && chars[i] == '}' {
        return Some((index, String::new(), i + 1));
    }
    if i < len && chars[i] == ':' {
        i += 1;
        let mut placeholder = String::new();
        while i < len {
            if chars[i] == '\\' && i + 1 < len {
                placeholder.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if chars[i] == '}' {
                return Some((index, placeholder, i + 1));
            }
            placeholder.push(chars[i]);
            i += 1;
        }
    }
    None
}

/// Detected CSS color swatch within a single line (0-based Unicode scalar columns).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorSwatch {
    pub start_col: usize,
    pub end_col: usize,
    pub hex: String,
    pub raw: String,
}

/// Viewport-projected CSS color swatch carrying its 1-based `line_number`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FrameColorSwatch {
    pub line_number: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub hex: String,
    pub raw: String,
}

/// Extracts CSS hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`) and `rgb(...)`/`rgba(...)` color literals.
pub fn extract_css_colors(line: &str) -> Vec<ColorSwatch> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut swatches = Vec::new();
    let mut i = 0;

    while i < len {
        if chars[i] == '#' {
            let prev_is_ident =
                i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_');
            if !prev_is_ident {
                let mut j = i + 1;
                while j < len && chars[j].is_ascii_hexdigit() {
                    j += 1;
                }
                let hex_digits = j - (i + 1);
                let next_is_ident =
                    j < len && (chars[j].is_ascii_alphanumeric() || chars[j] == '_');
                if !next_is_ident && matches!(hex_digits, 3 | 4 | 6 | 8) {
                    let raw: String = chars[i..j].iter().collect();
                    if let Some(hex) = normalize_hex_color(&raw) {
                        swatches.push(ColorSwatch {
                            start_col: i,
                            end_col: j,
                            hex,
                            raw,
                        });
                    }
                    i = j;
                    continue;
                }
            }
        }

        if (chars[i] == 'r' || chars[i] == 'R')
            && let Some((end_idx, hex, raw)) = parse_rgb_literal(&chars, i)
        {
            swatches.push(ColorSwatch {
                start_col: i,
                end_col: end_idx,
                hex,
                raw,
            });
            i = end_idx;
            continue;
        }

        i += 1;
    }

    swatches
}

fn normalize_hex_color(raw: &str) -> Option<String> {
    let digits = raw.strip_prefix('#')?;
    let bytes = digits.as_bytes();
    if !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    match bytes.len() {
        3 | 4 => {
            let r = bytes[0] as char;
            let g = bytes[1] as char;
            let b = bytes[2] as char;
            Some(format!("#{r}{r}{g}{g}{b}{b}").to_ascii_lowercase())
        }
        6 | 8 => Some(format!("#{}", &digits[..6]).to_ascii_lowercase()),
        _ => None,
    }
}

fn parse_rgb_literal(chars: &[char], start: usize) -> Option<(usize, String, String)> {
    let remaining: String = chars[start..chars.len().min(start + 64)].iter().collect();
    let lower = remaining.to_ascii_lowercase();
    let prefix_len = if lower.starts_with("rgba(") {
        5
    } else if lower.starts_with("rgb(") {
        4
    } else {
        return None;
    };
    let close_rel = remaining[prefix_len..].find(')')?;
    let inner = &remaining[prefix_len..prefix_len + close_rel];
    let parts: Vec<&str> = inner
        .split([',', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let r = parts[0].parse::<u8>().ok()?;
    let g = parts[1].parse::<u8>().ok()?;
    let b = parts[2].parse::<u8>().ok()?;
    // Convert byte offset `close_rel` to Unicode scalar count before indexing `chars`.
    let inner_chars = inner.chars().count();
    let end_idx = (start + prefix_len + inner_chars + 1).min(chars.len());
    let raw: String = chars[start..end_idx].iter().collect();
    Some((end_idx, format!("#{r:02x}{g:02x}{b:02x}"), raw))
}

/// Buffer word completion suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionItem {
    pub label: String,
    pub count: usize,
}

/// Suggests identifier words from `doc` matching `prefix` (case-insensitive, exact prefix ranked first).
pub fn complete_words(doc: &Document, prefix: &str, limit: usize) -> Vec<CompletionItem> {
    if prefix.is_empty() || limit == 0 {
        return Vec::new();
    }
    let lower_prefix = prefix.to_ascii_lowercase();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut current = String::new();

    // Cap scan at 2 MiB to remain snappy on giant log files.
    let mut scanned_bytes = 0_usize;
    const MAX_SCAN_BYTES: usize = 2 * 1024 * 1024;

    for chunk in doc.rope().chunks() {
        for ch in chunk.chars() {
            if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                current.push(ch);
            } else if !current.is_empty() {
                record_word(&mut counts, &current, prefix, &lower_prefix);
                current.clear();
            }
        }
        scanned_bytes += chunk.len();
        if scanned_bytes >= MAX_SCAN_BYTES {
            break;
        }
    }
    if !current.is_empty() {
        record_word(&mut counts, &current, prefix, &lower_prefix);
    }

    let mut items: Vec<CompletionItem> = counts
        .into_iter()
        .map(|(label, count)| CompletionItem { label, count })
        .collect();

    items.sort_by(|a, b| {
        let a_exact = a.label.starts_with(prefix);
        let b_exact = b.label.starts_with(prefix);
        b_exact
            .cmp(&a_exact)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.label.cmp(&b.label))
    });
    items.truncate(limit);
    items
}

fn record_word(counts: &mut HashMap<String, usize>, word: &str, prefix: &str, lower_prefix: &str) {
    if word.len() <= prefix.len() {
        return;
    }
    if word.to_ascii_lowercase().starts_with(lower_prefix) {
        *counts.entry(word.to_owned()).or_insert(0) += 1;
    }
}

/// Detects a runnable script name inside a `package.json` `"scripts"` block line.
pub fn detect_runnable_script(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix('"')?;
    let key_end = rest.find('"')?;
    let script_name = &rest[..key_end];
    if script_name.is_empty() || script_name == "scripts" {
        return None;
    }
    let after_key = rest[key_end + 1..].trim_start();
    let after_colon = after_key.strip_prefix(':')?.trim_start();
    if after_colon.starts_with('"') {
        Some(script_name.to_owned())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::EditorPosition;

    #[test]
    fn toggles_line_and_block_comments_per_language() {
        let mut ts = EditorSession::from_text("const a = 1;\nconst b = 2;");
        ts.set_language(LanguageId::TypeScript);
        ts.set_selection(EditorPosition::new(1, 1), EditorPosition::new(2, 5));

        assert!(toggle_line_comment(&mut ts));
        assert_eq!(ts.text(), "// const a = 1;\n// const b = 2;");

        assert!(toggle_line_comment(&mut ts));
        assert_eq!(ts.text(), "const a = 1;\nconst b = 2;");

        let mut html = EditorSession::from_text("<div>hello</div>");
        html.set_language(LanguageId::Html);
        html.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 17));
        assert!(toggle_block_comment(&mut html));
        assert_eq!(html.text(), "<!-- <div>hello</div> -->");

        html.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 26));
        assert!(toggle_block_comment(&mut html));
        assert_eq!(html.text(), "<div>hello</div>");
    }

    #[test]
    fn expands_snippets_with_tab_stops_and_indent() {
        let expanded = expand_snippet("fn ${1:name}($2) {\n    $0\n}", "  ");
        assert_eq!(expanded.text, "fn name() {\n      \n  }");
        assert_eq!(expanded.tab_stops.len(), 3);
        assert_eq!(expanded.tab_stops[0].index, 1);
        assert_eq!(expanded.tab_stops[0].placeholder, "name");
        assert_eq!(expanded.tab_stops[1].index, 2);
        assert_eq!(expanded.tab_stops[2].index, 0);
    }

    #[test]
    fn extracts_css_hex_and_rgb_color_swatches() {
        let line = "border: 1px solid #2563eb; background: #fff; box-shadow: 0 0 4px rgba(16, 24, 40, 0.5);";
        let swatches = extract_css_colors(line);
        assert_eq!(swatches.len(), 3);
        assert_eq!(swatches[0].hex, "#2563eb");
        assert_eq!(swatches[1].hex, "#ffffff");
        assert_eq!(swatches[2].hex, "#101828");
    }

    #[test]
    fn completes_words_from_document_ranked_by_frequency() {
        let doc = Document::from_text(
            "viewport_frame viewport_frame viewport_height ViewportFrame vertical",
        );
        let items = complete_words(&doc, "view", 5);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].label, "viewport_frame");
        assert_eq!(items[0].count, 2);
        assert_eq!(items[1].label, "viewport_height");
        assert_eq!(items[2].label, "ViewportFrame");
    }

    #[test]
    fn parse_rgb_literal_handles_multibyte_utf8_without_panicking() {
        let swatches =
            extract_css_colors("color: rgba(1,2,3,\u{00E4}); background: #\u{20AC}\u{20AC};");
        assert_eq!(swatches.len(), 1);
        assert_eq!(swatches[0].hex, "#010203");
    }
}
