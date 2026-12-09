//! Bracket pair colorization (6-level cycling depth, unmatched highlighting),
//! matching bracket lookup, and HTML/XML/JSX linked tag editing.

use crate::document::{Document, EditorPosition};
use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};

const MAX_FULL_SCAN_LINES: usize = 1_500;
const LARGE_FILE_CONTEXT_LINES: usize = 96;
const MAX_BRACKET_LINE_CHARS: usize = 4_096;

/// Single bracket occurrence with its 6-level cycling nesting depth (`0..=5`) and match status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BracketColorSpan {
    /// 1-based line number.
    pub line_number: usize,
    /// 0-based Unicode scalar column on the line.
    pub col: usize,
    pub ch: char,
    /// Cycling nesting depth in `0..=5`.
    pub depth: u8,
    pub unmatched: bool,
}

/// Matched pair of opening and closing bracket positions (1-based `EditorPosition`s).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingBracketPair {
    pub open: EditorPosition,
    pub close: EditorPosition,
}

#[derive(Debug, Clone, Copy)]
struct OpenEntry {
    span_idx: usize,
    open_ch: char,
    pos: EditorPosition,
    depth: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanMode {
    Normal,
    BlockComment,
    HtmlComment,
    TemplateString,
    PythonTripleDouble,
    PythonTripleSingle,
}

struct BracketScanResult {
    spans: Vec<BracketColorSpan>,
    pairs: Vec<MatchingBracketPair>,
}

/// Computes colorized bracket spans for lines `[first_line, first_line + visible_rows)` (1-based).
///
/// Ignores brackets inside strings (including template strings) and comments, assigns 6-level
/// cycling depths `0..=5`, and flags unmatched opening or closing brackets.
pub fn compute_bracket_color_spans(
    doc: &Document,
    first_line: usize,
    visible_rows: usize,
) -> Vec<BracketColorSpan> {
    if visible_rows == 0 || doc.line_count() == 0 {
        return Vec::new();
    }
    let total_lines = doc.line_count();
    let start_line_1 = first_line.clamp(1, total_lines);
    let end_line_1 = start_line_1.saturating_add(visible_rows);

    let (scan_start_idx, scan_end_idx) = if total_lines <= MAX_FULL_SCAN_LINES {
        (0, total_lines)
    } else {
        let s = start_line_1
            .saturating_sub(1)
            .saturating_sub(LARGE_FILE_CONTEXT_LINES);
        let e = end_line_1
            .saturating_sub(1)
            .saturating_add(LARGE_FILE_CONTEXT_LINES)
            .min(total_lines);
        (s, e)
    };

    let scanned = scan_brackets(doc, scan_start_idx, scan_end_idx);
    scanned
        .spans
        .into_iter()
        .filter(|span| span.line_number >= start_line_1 && span.line_number < end_line_1)
        .collect()
}

/// Finds the matching bracket pair for the bracket at (or immediately before) 1-based `pos`.
pub fn find_matching_bracket(doc: &Document, pos: EditorPosition) -> Option<MatchingBracketPair> {
    let total_lines = doc.line_count();
    if pos.line == 0 || pos.line > total_lines || pos.column == 0 {
        return None;
    }

    let (scan_start_idx, scan_end_idx) = if total_lines <= MAX_FULL_SCAN_LINES {
        (0, total_lines)
    } else {
        let center = pos.line - 1;
        let s = center.saturating_sub(LARGE_FILE_CONTEXT_LINES * 2);
        let e = center
            .saturating_add(LARGE_FILE_CONTEXT_LINES * 2)
            .min(total_lines);
        (s, e)
    };

    let scanned = scan_brackets(doc, scan_start_idx, scan_end_idx);

    // Prefer an exact bracket at `pos` first.
    if let Some(pair) = scanned
        .pairs
        .iter()
        .copied()
        .find(|p| p.open == pos || p.close == pos)
    {
        return Some(pair);
    }

    // Fall back to the bracket immediately before the caret (`pos.column - 1`).
    if pos.column > 1 {
        let prev = EditorPosition::new(pos.line, pos.column - 1);
        if let Some(pair) = scanned
            .pairs
            .iter()
            .copied()
            .find(|p| p.open == prev || p.close == prev)
        {
            return Some(pair);
        }
    }

    None
}

/// Computes viewport colorized bracket spans and the matching bracket pair at `caret_pos`
/// in a single bounded O(viewport) pass so `ViewportFrame` needs zero follow-up bracket IPCs.
pub fn compute_viewport_brackets_and_match(
    doc: &Document,
    first_line: usize,
    visible_rows: usize,
    caret_pos: EditorPosition,
) -> (Vec<BracketColorSpan>, Option<MatchingBracketPair>) {
    if visible_rows == 0 || doc.line_count() == 0 {
        return (Vec::new(), None);
    }
    let total_lines = doc.line_count();
    let start_line_1 = first_line.clamp(1, total_lines);
    let end_line_1 = start_line_1.saturating_add(visible_rows);

    let (scan_start_idx, scan_end_idx) = if total_lines <= MAX_FULL_SCAN_LINES {
        (0, total_lines)
    } else {
        // Strictly bound the viewport scan to `[start_line_1 - CONTEXT .. end_line_1 + CONTEXT]`
        // so scrolling far away from the caret NEVER scans the gap between viewport and caret.
        let s = start_line_1
            .saturating_sub(1)
            .saturating_sub(LARGE_FILE_CONTEXT_LINES);
        let e = end_line_1
            .saturating_sub(1)
            .saturating_add(LARGE_FILE_CONTEXT_LINES)
            .min(total_lines);
        (s, e)
    };

    let scanned = scan_brackets(doc, scan_start_idx, scan_end_idx);
    let viewport_spans = scanned
        .spans
        .into_iter()
        .filter(|span| span.line_number >= start_line_1 && span.line_number < end_line_1)
        .collect();

    let caret_in_viewport =
        caret_pos.line >= start_line_1 && caret_pos.line < end_line_1.max(start_line_1 + 1);
    let matching = if caret_in_viewport || total_lines <= MAX_FULL_SCAN_LINES {
        scanned
            .pairs
            .iter()
            .copied()
            .find(|p| p.open == caret_pos || p.close == caret_pos)
            .or_else(|| {
                if caret_pos.column > 1 {
                    let prev = EditorPosition::new(caret_pos.line, caret_pos.column - 1);
                    scanned
                        .pairs
                        .iter()
                        .copied()
                        .find(|p| p.open == prev || p.close == prev)
                } else {
                    None
                }
            })
    } else {
        None
    };

    (viewport_spans, matching)
}

fn scan_brackets(doc: &Document, start_idx: usize, end_idx: usize) -> BracketScanResult {
    let lang = doc.path().map(LanguageId::from_path);
    let allow_hash_comment = matches!(
        lang,
        Some(
            LanguageId::Python
                | LanguageId::Yaml
                | LanguageId::Toml
                | LanguageId::Dockerfile
                | LanguageId::Http
        )
    );
    let is_python = lang == Some(LanguageId::Python);
    let allow_sql_dash_comment = lang == Some(LanguageId::Sql);

    let mut spans = Vec::new();
    let mut pairs = Vec::new();
    let mut stack: Vec<OpenEntry> = Vec::new();
    let mut mode = ScanMode::Normal;
    // Tracks brace depths inside `${ ... }` template interpolations so matching `}` resumes TemplateString.
    let mut template_expr_brace_depths: Vec<usize> = Vec::new();

    let mut chars: Vec<char> = Vec::with_capacity(256);
    for line_idx in start_idx..end_idx {
        if doc.line_len_chars(line_idx) > MAX_BRACKET_LINE_CHARS {
            continue;
        }
        let line_number = line_idx + 1;
        let line = doc.line_text(line_idx);
        if mode == ScanMode::Normal
            && !line.bytes().any(|b| {
                matches!(
                    b,
                    b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'"' | b'\'' | b'`' | b'/' | b'<'
                )
            })
        {
            continue;
        }
        chars.clear();
        chars.extend(line.chars());
        let len = chars.len();
        let mut i = 0;

        while i < len {
            match mode {
                ScanMode::BlockComment => {
                    if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                        mode = ScanMode::Normal;
                        i += 2;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                ScanMode::HtmlComment => {
                    if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>'
                    {
                        mode = ScanMode::Normal;
                        i += 3;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                ScanMode::TemplateString => {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '`' {
                        mode = ScanMode::Normal;
                        i += 1;
                        continue;
                    }
                    if chars[i] == '$' && i + 1 < len && chars[i + 1] == '{' {
                        template_expr_brace_depths.push(0);
                        mode = ScanMode::Normal;
                        // Record `{` as a real bracket at `i + 1`.
                        push_open_bracket(&mut spans, &mut stack, line_number, i + 1, '{');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                ScanMode::PythonTripleDouble => {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"'
                    {
                        mode = ScanMode::Normal;
                        i += 3;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                ScanMode::PythonTripleSingle => {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len
                        && chars[i] == '\''
                        && chars[i + 1] == '\''
                        && chars[i + 2] == '\''
                    {
                        mode = ScanMode::Normal;
                        i += 3;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                ScanMode::Normal => {}
            }

            let ch = chars[i];

            // Line comments
            if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
                break;
            }
            if allow_sql_dash_comment && ch == '-' && i + 1 < len && chars[i + 1] == '-' {
                break;
            }
            if allow_hash_comment && ch == '#' {
                break;
            }

            // Block comments
            if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
                mode = ScanMode::BlockComment;
                i += 2;
                continue;
            }
            if ch == '<'
                && i + 3 < len
                && chars[i + 1] == '!'
                && chars[i + 2] == '-'
                && chars[i + 3] == '-'
            {
                mode = ScanMode::HtmlComment;
                i += 4;
                continue;
            }

            // Template string literal
            if ch == '`' {
                mode = ScanMode::TemplateString;
                i += 1;
                continue;
            }

            // Python triple-quoted string literals (`"""` / `'''`)
            if is_python
                && i + 2 < len
                && ((ch == '"' && chars[i + 1] == '"' && chars[i + 2] == '"')
                    || (ch == '\'' && chars[i + 1] == '\'' && chars[i + 2] == '\''))
            {
                mode = if ch == '"' {
                    ScanMode::PythonTripleDouble
                } else {
                    ScanMode::PythonTripleSingle
                };
                i += 3;
                continue;
            }

            // Double-quoted string literal
            if ch == '"' {
                i += 1;
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            // Single-quoted string or char literal (skipping Rust lifetimes like `'a`)
            if ch == '\'' {
                if let Some(end_char_lit) = consume_char_literal(&chars, i) {
                    i = end_char_lit;
                    continue;
                }
                if is_rust_lifetime_at(&chars, i, lang) {
                    i += 1;
                    continue;
                }
                i += 1;
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '\'' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            // Opening brackets
            if matches!(ch, '(' | '[' | '{') {
                if ch == '{'
                    && let Some(depth_ref) = template_expr_brace_depths.last_mut()
                {
                    *depth_ref += 1;
                }
                push_open_bracket(&mut spans, &mut stack, line_number, i, ch);
                i += 1;
                continue;
            }

            // Closing brackets
            if let Some(expected_open) = matching_open_bracket(ch) {
                let close_pos = EditorPosition::new(line_number, i + 1);
                if let Some(match_idx) = stack.iter().rposition(|e| e.open_ch == expected_open) {
                    // Mark any inner unclosed openers above `match_idx` as unmatched.
                    for orphan in stack.drain((match_idx + 1)..) {
                        if let Some(span) = spans.get_mut(orphan.span_idx) {
                            span.unmatched = true;
                        }
                    }
                    if let Some(open_entry) = stack.pop() {
                        spans.push(BracketColorSpan {
                            line_number,
                            col: i,
                            ch,
                            depth: open_entry.depth,
                            unmatched: false,
                        });
                        pairs.push(MatchingBracketPair {
                            open: open_entry.pos,
                            close: close_pos,
                        });
                    }
                } else {
                    spans.push(BracketColorSpan {
                        line_number,
                        col: i,
                        ch,
                        depth: 0,
                        unmatched: true,
                    });
                }

                if ch == '}'
                    && let Some(depth_ref) = template_expr_brace_depths.last_mut()
                {
                    if *depth_ref == 0 {
                        template_expr_brace_depths.pop();
                        mode = ScanMode::TemplateString;
                    } else {
                        *depth_ref -= 1;
                    }
                }
                i += 1;
                continue;
            }

            i += 1;
        }
    }

    // Any remaining unclosed openers on the stack are unmatched.
    for orphan in stack {
        if let Some(span) = spans.get_mut(orphan.span_idx) {
            span.unmatched = true;
        }
    }

    BracketScanResult { spans, pairs }
}

fn push_open_bracket(
    spans: &mut Vec<BracketColorSpan>,
    stack: &mut Vec<OpenEntry>,
    line_number: usize,
    col: usize,
    ch: char,
) {
    let depth = (stack.len() % 6) as u8;
    let span_idx = spans.len();
    spans.push(BracketColorSpan {
        line_number,
        col,
        ch,
        depth,
        unmatched: false,
    });
    stack.push(OpenEntry {
        span_idx,
        open_ch: ch,
        pos: EditorPosition::new(line_number, col + 1),
        depth,
    });
}

fn matching_open_bracket(close: char) -> Option<char> {
    match close {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}

fn consume_char_literal(chars: &[char], start: usize) -> Option<usize> {
    let len = chars.len();
    if start + 2 < len
        && chars[start + 1] != '\\'
        && chars[start + 1] != '\''
        && chars[start + 2] == '\''
    {
        return Some(start + 3);
    }
    if start + 3 < len && chars[start + 1] == '\\' {
        if chars[start + 3] == '\'' {
            return Some(start + 4);
        }
        // Hex / Unicode escape char literals like `'\x7f'` or `'\u{0301}'`
        let limit = (start + 14).min(len);
        for (j, &c) in chars.iter().enumerate().take(limit).skip(start + 4) {
            if c == '\'' {
                return Some(j + 1);
            }
        }
    }
    None
}

fn is_rust_lifetime_at(chars: &[char], idx: usize, lang: Option<LanguageId>) -> bool {
    if lang == Some(LanguageId::Rust) {
        return true;
    }
    if lang.is_some() {
        return false;
    }
    let len = chars.len();
    if idx + 1 >= len || !(chars[idx + 1].is_ascii_alphabetic() || chars[idx + 1] == '_') {
        return false;
    }

    let mut scan = idx;
    while scan > 0 && chars[scan - 1].is_whitespace() {
        scan -= 1;
    }
    if let Some(prev_non_ws) = scan.checked_sub(1).and_then(|k| chars.get(k).copied()) {
        if matches!(prev_non_ws, '&' | '<') {
            return true;
        }
        if matches!(prev_non_ws, ',' | ':' | '+') {
            let mut end_ident = idx + 1;
            while end_ident < len
                && (chars[end_ident].is_ascii_alphanumeric() || chars[end_ident] == '_')
            {
                end_ident += 1;
            }
            if end_ident < len && matches!(chars[end_ident], '>' | ',' | ':' | '+' | ')' | ']') {
                return true;
            }
        }
    }

    let prefix: String = chars[..scan].iter().collect();
    let last_word = prefix
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default();
    matches!(last_word, "mut" | "where" | "for" | "break" | "continue")
}

/// HTML/XML/JSX linked tag rename: updates the closing tag matching the opening tag on 1-based
/// `open_tag_line` (and the opening tag itself if it still carries `old_name`).
///
/// Returns `Some(updated_text)` when a matching open/close tag pair was found and renamed.
pub fn compute_linked_tag_edit(
    text: &str,
    open_tag_line: usize,
    old_name: &str,
    new_name: &str,
) -> Option<String> {
    if open_tag_line == 0
        || old_name.is_empty()
        || new_name.is_empty()
        || old_name == new_name
        || !is_valid_tag_name(new_name)
    {
        return None;
    }

    let tokens = scan_markup_tag_tokens(text);
    // State A: opening tag still has `old_name`; State B: opening tag already edited to `new_name`.
    let (open_idx, open_already_renamed) = if let Some(idx) = tokens.iter().position(|t| {
        !t.is_closing && !t.is_self_closing && t.line == open_tag_line && t.name == old_name
    }) {
        (idx, false)
    } else {
        let idx = tokens.iter().position(|t| {
            !t.is_closing && !t.is_self_closing && t.line == open_tag_line && t.name == new_name
        })?;
        (idx, true)
    };

    let mut depth = 1_usize;
    let mut close_idx: Option<usize> = None;

    for (idx, tok) in tokens.iter().enumerate().skip(open_idx + 1) {
        if tok.is_self_closing {
            continue;
        }
        if tok.name != old_name {
            continue;
        }
        if tok.is_closing {
            depth -= 1;
            if depth == 0 {
                close_idx = Some(idx);
                break;
            }
        } else {
            depth += 1;
        }
    }

    let close_tok = tokens.get(close_idx?)?;
    let open_tok = &tokens[open_idx];

    let mut out = text.to_owned();
    // Apply edits back-to-front so earlier byte ranges stay valid.
    out.replace_range(close_tok.name_start..close_tok.name_end, new_name);
    if !open_already_renamed {
        out.replace_range(open_tok.name_start..open_tok.name_end, new_name);
    }

    Some(out)
}

#[derive(Debug, Clone)]
struct MarkupTagToken<'a> {
    name: &'a str,
    name_start: usize,
    name_end: usize,
    line: usize,
    is_closing: bool,
    is_self_closing: bool,
}

fn is_valid_tag_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$') && chars.all(is_tag_name_char)
}

fn is_tag_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.' | '$')
}

fn scan_markup_tag_tokens(text: &str) -> Vec<MarkupTagToken<'_>> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut i = 0_usize;
    let mut line = 1_usize;

    while i < len {
        if bytes[i] == b'\n' {
            line += 1;
            i += 1;
            continue;
        }

        // Skip HTML/XML comments `<!-- ... -->`
        if i + 3 < len && &bytes[i..i + 4] == b"<!--" {
            i += 4;
            while i < len {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if i + 2 < len && &bytes[i..i + 3] == b"-->" {
                    i += 3;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if bytes[i] == b'<' {
            let tag_line = line;
            let mut j = i + 1;
            if j >= len {
                break;
            }
            // Skip doctype, CDATA, and XML processing instructions.
            if bytes[j] == b'!' || bytes[j] == b'?' {
                i += 1;
                continue;
            }
            let is_closing = if bytes[j] == b'/' {
                j += 1;
                true
            } else {
                false
            };

            let name_start = j;
            if name_start >= len
                || !(bytes[name_start].is_ascii_alphabetic()
                    || bytes[name_start] == b'_'
                    || bytes[name_start] == b'$')
            {
                i += 1;
                continue;
            }
            while j < len && is_tag_name_char(bytes[j] as char) {
                j += 1;
            }
            let name_end = j;
            let name = &text[name_start..name_end];

            // Scan to closing `>` while respecting quoted attribute values and JSX `{...}` expressions.
            let mut quote: Option<u8> = None;
            let mut brace_depth = 0_usize;
            let mut last_non_ws = 0_u8;
            let mut found_gt = false;

            while j < len {
                let b = bytes[j];
                if b == b'\n' {
                    line += 1;
                }
                if let Some(q) = quote {
                    if b == b'\\' && j + 1 < len {
                        j += 2;
                        continue;
                    }
                    if b == q {
                        quote = None;
                    }
                    j += 1;
                    continue;
                }
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                    last_non_ws = b;
                    j += 1;
                    continue;
                }
                if b == b'{' {
                    brace_depth += 1;
                    last_non_ws = b;
                    j += 1;
                    continue;
                }
                if b == b'}' && brace_depth > 0 {
                    brace_depth -= 1;
                    last_non_ws = b;
                    j += 1;
                    continue;
                }
                if b == b'>' && brace_depth == 0 {
                    found_gt = true;
                    j += 1;
                    break;
                }
                if !b.is_ascii_whitespace() {
                    last_non_ws = b;
                }
                j += 1;
            }

            if found_gt {
                let is_self_closing = !is_closing && last_non_ws == b'/';
                tokens.push(MarkupTagToken {
                    name,
                    name_start,
                    name_end,
                    line: tag_line,
                    is_closing,
                    is_self_closing,
                });
                i = j;
                continue;
            }
        }

        i += 1;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_six_level_cycling_depths_and_skips_strings_and_comments() {
        let src = concat!(
            "const s = \"((([{\"; // (unclosed in comment\n",
            "/* [block comment { */ ((((((([x])))))))\n",
            "const t = `template (ignored) ${fn(1)}`;\n",
        );
        let doc = Document::from_text(src).with_path("demo.ts");
        let spans = compute_bracket_color_spans(&doc, 1, 10);

        // Line 1 has NO real brackets (all inside string/comment).
        assert!(spans.iter().all(|s| s.line_number != 1));

        // Line 2 has 8 nested opens: depths 0,1,2,3,4,5,0,1 then matching closes 1,0,5,4,3,2,1,0.
        let line2: Vec<&BracketColorSpan> = spans.iter().filter(|s| s.line_number == 2).collect();
        assert_eq!(line2.len(), 16);
        let open_depths: Vec<u8> = line2[..8].iter().map(|s| s.depth).collect();
        assert_eq!(open_depths, vec![0, 1, 2, 3, 4, 5, 0, 1]);
        let close_depths: Vec<u8> = line2[8..].iter().map(|s| s.depth).collect();
        assert_eq!(close_depths, vec![1, 0, 5, 4, 3, 2, 1, 0]);
        assert!(line2.iter().all(|s| !s.unmatched));

        // Line 3 ignores `(ignored)` inside template string, but matches `${`...`}` and `fn(1)`.
        let line3: Vec<&BracketColorSpan> = spans.iter().filter(|s| s.line_number == 3).collect();
        assert_eq!(line3.len(), 4);
        assert_eq!(line3[0].ch, '{');
        assert_eq!(line3[1].ch, '(');
        assert_eq!(line3[2].ch, ')');
        assert_eq!(line3[3].ch, '}');
    }

    #[test]
    fn flags_unmatched_open_close_and_mismatched_brackets() {
        let doc = Document::from_text("([ ) ]\n(");
        let spans = compute_bracket_color_spans(&doc, 1, 5);
        // `(` matched with `)`, `[` orphaned unmatched, `]` stray unmatched, line 2 `(` unclosed.
        assert_eq!(spans.len(), 5);
        assert!(!spans[0].unmatched); // (
        assert!(spans[1].unmatched); // [
        assert!(!spans[2].unmatched); // )
        assert!(spans[3].unmatched); // ]
        assert!(spans[4].unmatched); // (
    }

    #[test]
    fn handles_rust_lifetimes_and_finds_matching_brackets() {
        let doc = Document::from_text("fn greet<'a>(name: &'a str) {\n    let c = '(';\n}");
        let pair = find_matching_bracket(&doc, EditorPosition::new(1, 13))
            .expect("should match '(' at col 13");
        assert_eq!(pair.open, EditorPosition::new(1, 13));
        assert_eq!(pair.close, EditorPosition::new(1, 27));

        // Cursor immediately after `}` at line 3 col 2 finds opening `{` on line 1 col 29.
        let brace_pair = find_matching_bracket(&doc, EditorPosition::new(3, 2))
            .expect("should match preceding '}'");
        assert_eq!(brace_pair.open, EditorPosition::new(1, 29));
        assert_eq!(brace_pair.close, EditorPosition::new(3, 1));
    }

    #[test]
    fn linked_tag_edit_handles_nested_html_jsx_and_post_edit_state() {
        let html = "<div class=\"outer\">\n  <div class=\"inner\">\n    <img src=\"x\" />\n  </div>\n</div>";
        let renamed =
            compute_linked_tag_edit(html, 1, "div", "section").expect("should rename outer div");
        assert_eq!(
            renamed,
            "<section class=\"outer\">\n  <div class=\"inner\">\n    <img src=\"x\" />\n  </div>\n</section>"
        );

        // State B: opening tag already renamed to `<Panel` while closing tag still `</Card>`
        let jsx = "<Panel title=\"Hi\">\n  <Card />\n  <span>ok</span>\n</Card>";
        let synced =
            compute_linked_tag_edit(jsx, 1, "Card", "Panel").expect("should sync closing tag");
        assert_eq!(
            synced,
            "<Panel title=\"Hi\">\n  <Card />\n  <span>ok</span>\n</Panel>"
        );

        // Self-closing tag has no closing partner
        assert!(compute_linked_tag_edit("<Card />", 1, "Card", "Panel").is_none());

        // Quoted `>` and JSX arrow functions inside attributes do not confuse tag scanning
        let jsx_attr = "<Box title=\"a > b\" onClick={() => count > 1}>\n  text\n</Box>";
        let renamed_attr =
            compute_linked_tag_edit(jsx_attr, 1, "Box", "Container").expect("should rename Box");
        assert_eq!(
            renamed_attr,
            "<Container title=\"a > b\" onClick={() => count > 1}>\n  text\n</Container>"
        );
    }

    #[test]
    fn viewport_filtered_bracket_spans_preserve_outer_nesting_depth() {
        let doc = Document::from_text("fn f() {\n  if (true) {\n    let v = [1, 2];\n  }\n}");
        let spans = compute_bracket_color_spans(&doc, 3, 2);
        // Only lines 3 and 4 should be returned; `[` and `]` on line 3 are at depth 2.
        assert!(
            spans
                .iter()
                .all(|s| s.line_number == 3 || s.line_number == 4)
        );
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].ch, '[');
        assert_eq!(spans[0].depth, 2);
        assert_eq!(spans[1].ch, ']');
        assert_eq!(spans[1].depth, 2);
        assert_eq!(spans[2].ch, '}');
        assert_eq!(spans[2].depth, 1);
    }
}
