//! Token-aware Structural Search & Replace (SSR) with `$VAR$` placeholders.
//!
//! Matches structural code patterns while normalizing whitespace, enforcing balanced delimiters
//! for placeholders, and skipping comments and unrelated string literals.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A single structural search hit with captured placeholder bindings and replacement preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SsrMatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub file_path: Option<String>,
    /// 1-based start line number.
    pub line: usize,
    /// 0-based Unicode scalar start column on `line`.
    pub start_col: usize,
    /// 0-based exclusive Unicode scalar end column on the match's end line.
    pub end_col: usize,
    pub matched_text: String,
    pub replacement_preview: String,
    pub captures: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeTokenKind {
    Ident,
    Number,
    String,
    Punct,
}

#[derive(Debug, Clone)]
struct CodeToken<'a> {
    kind: CodeTokenKind,
    text: &'a str,
    start_byte: usize,
    end_byte: usize,
    line: usize,
    start_col: usize,
    end_col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PatternToken {
    Literal(String),
    Placeholder(String),
}

struct InternalMatch {
    start_byte: usize,
    end_byte: usize,
    ssr_match: SsrMatch,
}

/// Searches `text` for structural occurrences of `pattern` (supporting `$VAR$` placeholders).
///
/// Comments (`//`, `/* ... */`, `<!-- ... -->`) are excluded from the token stream, and string
/// literals are tokenized atomically so patterns never false-match code inside unrelated strings.
pub fn structural_search(text: &str, pattern: &str, replacement: Option<&str>) -> Vec<SsrMatch> {
    find_internal_matches(text, pattern, replacement)
        .into_iter()
        .map(|m| m.ssr_match)
        .collect()
}

/// Replaces every non-overlapping structural match of `pattern` in `text` with `replacement`.
///
/// Returns `(updated_text, replacement_count)`.
pub fn structural_replace(text: &str, pattern: &str, replacement: &str) -> (String, usize) {
    let matches = find_internal_matches(text, pattern, Some(replacement));
    if matches.is_empty() {
        return (text.to_owned(), 0);
    }

    let count = matches.len();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0_usize;

    for m in matches {
        if m.start_byte >= cursor && m.end_byte <= text.len() {
            out.push_str(&text[cursor..m.start_byte]);
            out.push_str(&m.ssr_match.replacement_preview);
            cursor = m.end_byte;
        }
    }
    if cursor <= text.len() {
        out.push_str(&text[cursor..]);
    }
    (out, count)
}

fn find_internal_matches(
    text: &str,
    pattern: &str,
    replacement: Option<&str>,
) -> Vec<InternalMatch> {
    let pat_tokens = tokenize_pattern(pattern);
    if pat_tokens.is_empty() {
        return Vec::new();
    }
    let code_tokens = tokenize_code(text);
    if code_tokens.is_empty() {
        return Vec::new();
    }

    let mut results = Vec::new();
    let mut c_idx = 0_usize;

    while c_idx < code_tokens.len() {
        let mut captures = BTreeMap::new();
        if let Some(end_idx) = match_from(text, &code_tokens, c_idx, &pat_tokens, 0, &mut captures)
            && end_idx > c_idx
        {
            let first = &code_tokens[c_idx];
            let last = &code_tokens[end_idx - 1];
            let matched_text = text[first.start_byte..last.end_byte].to_owned();
            let replacement_preview = match replacement {
                Some(tpl) => apply_replacement_template(tpl, &captures),
                None => matched_text.clone(),
            };
            results.push(InternalMatch {
                start_byte: first.start_byte,
                end_byte: last.end_byte,
                ssr_match: SsrMatch {
                    file_path: None,
                    line: first.line,
                    start_col: first.start_col,
                    end_col: last.end_col,
                    matched_text,
                    replacement_preview,
                    captures,
                },
            });
            c_idx = end_idx;
            continue;
        }
        c_idx += 1;
    }

    results
}

fn match_from(
    source: &str,
    code: &[CodeToken<'_>],
    c_idx: usize,
    pat: &[PatternToken],
    p_idx: usize,
    captures: &mut BTreeMap<String, String>,
) -> Option<usize> {
    if p_idx == pat.len() {
        return Some(c_idx);
    }
    if c_idx >= code.len() {
        return None;
    }

    match &pat[p_idx] {
        PatternToken::Literal(expected) => {
            if code[c_idx].text == expected.as_str() {
                match_from(source, code, c_idx + 1, pat, p_idx + 1, captures)
            } else {
                None
            }
        }
        PatternToken::Placeholder(var_name) => {
            let candidates = candidate_placeholder_ends(code, c_idx, pat, p_idx);
            let existing_binding = captures.get(var_name).cloned();

            for cand_end in candidates {
                if cand_end <= c_idx || cand_end > code.len() {
                    continue;
                }
                let start_byte = code[c_idx].start_byte;
                let end_byte = code[cand_end - 1].end_byte;
                let captured = &source[start_byte..end_byte];

                if let Some(ref prev) = existing_binding {
                    if prev != captured {
                        continue;
                    }
                    if let Some(final_end) =
                        match_from(source, code, cand_end, pat, p_idx + 1, captures)
                    {
                        return Some(final_end);
                    }
                } else {
                    captures.insert(var_name.clone(), captured.to_owned());
                    if let Some(final_end) =
                        match_from(source, code, cand_end, pat, p_idx + 1, captures)
                    {
                        return Some(final_end);
                    }
                    captures.remove(var_name);
                }
            }
            None
        }
    }
}

fn candidate_placeholder_ends(
    code: &[CodeToken<'_>],
    c_idx: usize,
    pat: &[PatternToken],
    p_idx: usize,
) -> Vec<usize> {
    let is_leading = p_idx == 0;
    let next_pat = pat.get(p_idx + 1);

    // Trailing placeholder at the end of the pattern: capture one balanced expression unit.
    if next_pat.is_none() {
        return trailing_expr_candidates(code, c_idx);
    }

    if is_leading && !can_start_leading_expr(&code[c_idx]) {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    let mut paren = 0_usize;
    let mut bracket = 0_usize;
    let mut brace = 0_usize;
    let mut k = c_idx;

    while k < code.len() {
        let tok = &code[k];
        let at_top = paren == 0 && bracket == 0 && brace == 0;

        if at_top && k > c_idx && token_matches_pat(tok, next_pat) {
            candidates.push(k);
        }

        if at_top {
            if is_closing_delim(tok.text) {
                break;
            }
            if is_leading && k > c_idx && is_leading_expr_stopper(tok.text) {
                break;
            }
        }

        match tok.text {
            "(" => paren += 1,
            "[" => bracket += 1,
            "{" => brace += 1,
            ")" => {
                if paren == 0 {
                    break;
                }
                paren -= 1;
            }
            "]" => {
                if bracket == 0 {
                    break;
                }
                bracket -= 1;
            }
            "}" => {
                if brace == 0 {
                    break;
                }
                brace -= 1;
            }
            _ => {}
        }

        k += 1;
    }

    candidates
}

fn trailing_expr_candidates(code: &[CodeToken<'_>], c_idx: usize) -> Vec<usize> {
    if c_idx >= code.len() || !can_start_leading_expr(&code[c_idx]) {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    let mut k = c_idx;

    // Consume primary atom or balanced group `(...)`, `[...]`, `{...}`
    if matches!(code[k].text, "(" | "[" | "{") {
        let Some(after_group) = consume_balanced_group(code, k) else {
            return Vec::new();
        };
        k = after_group;
    } else {
        k += 1;
    }
    candidates.push(k);

    // Optionally extend with chained `.member`, `::path`, `(...)`, `[...]`
    while k < code.len() {
        match code[k].text {
            "." | "::" | "?." => {
                if k + 1 < code.len() && code[k + 1].kind == CodeTokenKind::Ident {
                    k += 2;
                    candidates.push(k);
                } else {
                    break;
                }
            }
            "(" | "[" => {
                if let Some(after_group) = consume_balanced_group(code, k) {
                    k = after_group;
                    candidates.push(k);
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    // Prefer longer chained expression first for trailing captures, while still allowing shorter backtrack.
    candidates.reverse();
    candidates
}

fn consume_balanced_group(code: &[CodeToken<'_>], start: usize) -> Option<usize> {
    let (open, close) = match code.get(start)?.text {
        "(" => ("(", ")"),
        "[" => ("[", "]"),
        "{" => ("{", "}"),
        _ => return None,
    };
    let mut depth = 0_usize;
    for (idx, tok) in code.iter().enumerate().skip(start) {
        if tok.text == open {
            depth += 1;
        } else if tok.text == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(idx + 1);
            }
        }
    }
    None
}

fn token_matches_pat(tok: &CodeToken<'_>, next_pat: Option<&PatternToken>) -> bool {
    match next_pat {
        Some(PatternToken::Literal(lit)) => tok.text == lit.as_str(),
        Some(PatternToken::Placeholder(_)) => true,
        None => true,
    }
}

fn is_closing_delim(text: &str) -> bool {
    matches!(text, ")" | "]" | "}")
}

fn can_start_leading_expr(tok: &CodeToken<'_>) -> bool {
    match tok.kind {
        CodeTokenKind::Number | CodeTokenKind::String => true,
        CodeTokenKind::Ident => !matches!(
            tok.text,
            "const"
                | "let"
                | "var"
                | "return"
                | "if"
                | "else"
                | "for"
                | "while"
                | "loop"
                | "match"
                | "fn"
                | "pub"
                | "struct"
                | "enum"
                | "trait"
                | "impl"
                | "class"
                | "interface"
                | "function"
                | "import"
                | "export"
                | "use"
                | "type"
        ),
        CodeTokenKind::Punct => matches!(tok.text, "(" | "[" | "!" | "&" | "*"),
    }
}

fn is_leading_expr_stopper(text: &str) -> bool {
    matches!(
        text,
        ";" | "," | "{" | "}" | "=" | "=>" | "&&" | "||" | "+=" | "-=" | "*=" | "/="
    )
}

fn apply_replacement_template(template: &str, captures: &BTreeMap<String, String>) -> String {
    let bytes = template.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(template.len());
    let mut i = 0_usize;

    while i < len {
        if bytes[i] == b'$' {
            let name_start = i + 1;
            if name_start < len
                && (bytes[name_start].is_ascii_alphabetic() || bytes[name_start] == b'_')
            {
                let mut j = name_start;
                while j < len && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j < len && bytes[j] == b'$' {
                    let var_name = &template[name_start..j];
                    if let Some(val) = captures.get(var_name) {
                        out.push_str(val);
                    } else {
                        out.push_str(&template[i..=j]);
                    }
                    i = j + 1;
                    continue;
                }
            }
        }
        if let Some(ch) = template[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

fn tokenize_pattern(pattern: &str) -> Vec<PatternToken> {
    let code_tokens = tokenize_code(pattern);
    code_tokens
        .into_iter()
        .map(|tok| {
            if tok.kind == CodeTokenKind::Ident
                && let Some(var) = extract_placeholder_name(tok.text)
            {
                return PatternToken::Placeholder(var.to_owned());
            }
            PatternToken::Literal(tok.text.to_owned())
        })
        .collect()
}

fn extract_placeholder_name(ident: &str) -> Option<&str> {
    let inner = ident.strip_prefix('$')?.strip_suffix('$')?;
    if inner.is_empty() {
        return None;
    }
    let mut chars = inner.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(inner)
    } else {
        None
    }
}

fn tokenize_code(text: &str) -> Vec<CodeToken<'_>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0_usize;
    let mut line = 1_usize;
    let mut col = 0_usize;

    let advance_one = |i: &mut usize, line: &mut usize, col: &mut usize| {
        if *i < len {
            if chars[*i].1 == '\n' {
                *line += 1;
                *col = 0;
            } else {
                *col += 1;
            }
            *i += 1;
        }
    };

    while i < len {
        let (start_byte, ch) = chars[i];

        if ch.is_whitespace() {
            advance_one(&mut i, &mut line, &mut col);
            continue;
        }

        // Skip `//` line comment
        if ch == '/' && i + 1 < len && chars[i + 1].1 == '/' {
            while i < len && chars[i].1 != '\n' {
                advance_one(&mut i, &mut line, &mut col);
            }
            continue;
        }

        // Skip `/* ... */` block comment
        if ch == '/' && i + 1 < len && chars[i + 1].1 == '*' {
            advance_one(&mut i, &mut line, &mut col);
            advance_one(&mut i, &mut line, &mut col);
            while i < len {
                if i + 1 < len && chars[i].1 == '*' && chars[i + 1].1 == '/' {
                    advance_one(&mut i, &mut line, &mut col);
                    advance_one(&mut i, &mut line, &mut col);
                    break;
                }
                advance_one(&mut i, &mut line, &mut col);
            }
            continue;
        }

        // Skip `<!-- ... -->` HTML/XML comment
        if ch == '<'
            && i + 3 < len
            && chars[i + 1].1 == '!'
            && chars[i + 2].1 == '-'
            && chars[i + 3].1 == '-'
        {
            for _ in 0..4 {
                advance_one(&mut i, &mut line, &mut col);
            }
            while i < len {
                if i + 2 < len
                    && chars[i].1 == '-'
                    && chars[i + 1].1 == '-'
                    && chars[i + 2].1 == '>'
                {
                    for _ in 0..3 {
                        advance_one(&mut i, &mut line, &mut col);
                    }
                    break;
                }
                advance_one(&mut i, &mut line, &mut col);
            }
            continue;
        }

        // String / template literals (atomic single token so patterns never match inside)
        if ch == '"' || ch == '`' || (ch == '\'' && !looks_like_rust_lifetime(&chars, i)) {
            let quote = ch;
            let tok_line = line;
            let start_col = col;
            advance_one(&mut i, &mut line, &mut col);
            while i < len {
                if chars[i].1 == '\\' && i + 1 < len {
                    advance_one(&mut i, &mut line, &mut col);
                    advance_one(&mut i, &mut line, &mut col);
                    continue;
                }
                if chars[i].1 == quote {
                    advance_one(&mut i, &mut line, &mut col);
                    break;
                }
                if chars[i].1 == '\n' && quote != '`' {
                    break;
                }
                advance_one(&mut i, &mut line, &mut col);
            }
            let end_byte = if i < len { chars[i].0 } else { text.len() };
            tokens.push(CodeToken {
                kind: CodeTokenKind::String,
                text: &text[start_byte..end_byte],
                start_byte,
                end_byte,
                line: tok_line,
                start_col,
                end_col: col,
            });
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let tok_line = line;
            let start_col = col;
            advance_one(&mut i, &mut line, &mut col);
            while i < len {
                let c = chars[i].1;
                if c.is_ascii_alphanumeric()
                    || c == '_'
                    || (c == '.' && i + 1 < len && chars[i + 1].1.is_ascii_digit())
                {
                    advance_one(&mut i, &mut line, &mut col);
                } else {
                    break;
                }
            }
            let end_byte = if i < len { chars[i].0 } else { text.len() };
            tokens.push(CodeToken {
                kind: CodeTokenKind::Number,
                text: &text[start_byte..end_byte],
                start_byte,
                end_byte,
                line: tok_line,
                start_col,
                end_col: col,
            });
            continue;
        }

        // Identifiers (including `$VAR$` placeholders)
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let tok_line = line;
            let start_col = col;
            advance_one(&mut i, &mut line, &mut col);
            while i < len
                && (chars[i].1.is_alphanumeric() || chars[i].1 == '_' || chars[i].1 == '$')
            {
                advance_one(&mut i, &mut line, &mut col);
            }
            let end_byte = if i < len { chars[i].0 } else { text.len() };
            tokens.push(CodeToken {
                kind: CodeTokenKind::Ident,
                text: &text[start_byte..end_byte],
                start_byte,
                end_byte,
                line: tok_line,
                start_col,
                end_col: col,
            });
            continue;
        }

        // Multi-character operators
        let tok_line = line;
        let start_col = col;
        let multi_len = match_multi_char_op(&chars, i);
        for _ in 0..multi_len {
            advance_one(&mut i, &mut line, &mut col);
        }
        let end_byte = if i < len { chars[i].0 } else { text.len() };
        tokens.push(CodeToken {
            kind: CodeTokenKind::Punct,
            text: &text[start_byte..end_byte],
            start_byte,
            end_byte,
            line: tok_line,
            start_col,
            end_col: col,
        });
    }

    tokens
}

fn match_multi_char_op(chars: &[(usize, char)], idx: usize) -> usize {
    let len = chars.len();
    if idx + 2 < len {
        let triple = (chars[idx].1, chars[idx + 1].1, chars[idx + 2].1);
        if matches!(triple, ('=', '=', '=') | ('!', '=', '=') | ('.', '.', '=')) {
            return 3;
        }
    }
    if idx + 1 < len {
        let pair = (chars[idx].1, chars[idx + 1].1);
        if matches!(
            pair,
            ('=', '>')
                | ('=', '=')
                | ('!', '=')
                | ('<', '=')
                | ('>', '=')
                | ('&', '&')
                | ('|', '|')
                | (':', ':')
                | ('-', '>')
                | ('?', '.')
                | ('?', '?')
                | ('+', '=')
                | ('-', '=')
                | ('*', '=')
                | ('/', '=')
                | ('.', '.')
        ) {
            return 2;
        }
    }
    1
}

fn looks_like_rust_lifetime(chars: &[(usize, char)], idx: usize) -> bool {
    let len = chars.len();
    // Char literals like `'a'` or `'\n'` are NOT lifetimes.
    if idx + 2 < len && chars[idx + 1].1 != '\\' && chars[idx + 2].1 == '\'' {
        return false;
    }
    if idx + 3 < len && chars[idx + 1].1 == '\\' && chars[idx + 3].1 == '\'' {
        return false;
    }
    if idx + 1 >= len || !(chars[idx + 1].1.is_ascii_alphabetic() || chars[idx + 1].1 == '_') {
        return false;
    }
    let mut scan = idx;
    while scan > 0 && chars[scan - 1].1.is_whitespace() {
        scan -= 1;
    }
    scan.checked_sub(1)
        .and_then(|k| chars.get(k))
        .is_some_and(|&(_, prev)| matches!(prev, '&' | '<'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_and_replaces_console_log_skipping_comments_and_strings() {
        let src = concat!(
            "// console.log(\"in line comment\")\n",
            "/* console.log(inBlockComment) */\n",
            "const msg = \"console.log(inString)\";\n",
            "console.log(user.name);\n",
            "console.log( \"count\", compute(a, b) );\n",
        );

        let hits = structural_search(src, "console.log($ARG$)", Some("logger.debug($ARG$)"));
        assert_eq!(hits.len(), 2);

        assert_eq!(hits[0].line, 4);
        assert_eq!(hits[0].start_col, 0);
        assert_eq!(hits[0].matched_text, "console.log(user.name)");
        assert_eq!(
            hits[0].captures.get("ARG").map(String::as_str),
            Some("user.name")
        );
        assert_eq!(hits[0].replacement_preview, "logger.debug(user.name)");

        assert_eq!(hits[1].line, 5);
        assert_eq!(
            hits[1].captures.get("ARG").map(String::as_str),
            Some("\"count\", compute(a, b)")
        );
        assert_eq!(
            hits[1].replacement_preview,
            "logger.debug(\"count\", compute(a, b))"
        );

        let (replaced, count) =
            structural_replace(src, "console.log($ARG$)", "logger.debug($ARG$)");
        assert_eq!(count, 2);
        assert!(replaced.contains("// console.log(\"in line comment\")"));
        assert!(replaced.contains("const msg = \"console.log(inString)\";"));
        assert!(replaced.contains("logger.debug(user.name);"));
        assert!(replaced.contains("logger.debug(\"count\", compute(a, b));"));
    }

    #[test]
    fn matches_multi_placeholder_foreach_and_rust_unwrap_patterns() {
        let ts = "items.forEach((item) => { total += item.price; log(item); });";
        let (replaced_ts, count_ts) = structural_replace(
            ts,
            "$OBJ$.forEach(($ITEM$) => { $BODY$ })",
            "for (const $ITEM$ of $OBJ$) { $BODY$ }",
        );
        assert_eq!(count_ts, 1);
        assert_eq!(
            replaced_ts,
            "for (const item of items) { total += item.price; log(item); };"
        );

        let rs = concat!(
            "// val.unwrap()\n",
            "let note = \"other.unwrap()\";\n",
            "let x = map.get(\"k\").unwrap();\n",
        );
        let (replaced_rs, count_rs) =
            structural_replace(rs, "$EXPR$.unwrap()", "$EXPR$.expect(\"missing key\")");
        assert_eq!(count_rs, 1);
        assert!(replaced_rs.contains("// val.unwrap()"));
        assert!(replaced_rs.contains("\"other.unwrap()\""));
        assert!(replaced_rs.contains("let x = map.get(\"k\").expect(\"missing key\");"));
    }

    #[test]
    fn enforces_consistent_bindings_for_repeated_placeholders() {
        let src = "if (foo === foo && alpha === beta && bar === bar) {}";
        let hits = structural_search(src, "$X$ === $X$", Some("true"));
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].captures.get("X").map(String::as_str), Some("foo"));
        assert_eq!(hits[1].captures.get("X").map(String::as_str), Some("bar"));

        let (replaced, count) = structural_replace(src, "$X$ === $X$", "true");
        assert_eq!(count, 2);
        assert_eq!(replaced, "if (true && alpha === beta && true) {}");
    }

    #[test]
    fn handles_multiline_matches_and_empty_patterns_cleanly() {
        let src = "console.log(\n  user.profile,\n  42\n);";
        let hits = structural_search(src, "console.log($ARGS$)", Some("trace($ARGS$)"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);
        assert_eq!(hits[0].replacement_preview, "trace(user.profile,\n  42)");

        assert!(structural_search(src, "", None).is_empty());
        assert_eq!(structural_replace(src, "   ", "x"), (src.to_owned(), 0));
    }
}
