//! WebStorm-style Postfix Completion templates (JS/TS and Rust) and
//! Language Injection detection (Angular `@Component`, tagged templates, and `/* language=... */`).

use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};

/// Expansion result returned by `expand_postfix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostfixExpansion {
    /// 0-based Unicode scalar column on the current line where replacement begins.
    pub replace_start_col: usize,
    /// Replacement code replacing `line_prefix[replace_start_col..]`.
    pub replacement: String,
    /// Character offset inside `replacement` where the caret should be placed.
    pub caret_offset: usize,
    /// Human-readable description shown in completion popups.
    pub description: String,
}

/// Detected embedded/injected language range inside a host source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectedLanguageSpan {
    pub language: LanguageId,
    /// 1-based inclusive start line of the injected content.
    pub start_line: usize,
    /// 1-based inclusive end line of the injected content.
    pub end_line: usize,
    /// 0-based Unicode scalar start column on `start_line` (after opening delimiter).
    pub start_col: usize,
    /// 0-based exclusive Unicode scalar end column on `end_line` (before closing delimiter).
    pub end_col: usize,
}

/// Expands a postfix completion trigger at the end of `line_prefix` for `lang`.
///
/// Supported triggers:
/// - JS/TS: `.log`, `.if`, `.else`, `.not`, `.for`, `.fori`, `.await`, `.return`,
///   `.const`, `.let`, `.try`, `.typeof`, `.par`.
/// - Rust: `.dbg`, `.println`, `.if`, `.let`, `.letm`, `.match`, `.some`, `.ok`,
///   `.err`, `.ref`, `.box`, `.await`.
pub fn expand_postfix(line_prefix: &str, lang: LanguageId) -> Option<PostfixExpansion> {
    let dot_byte = line_prefix.rfind('.')?;
    let trigger = &line_prefix[dot_byte + 1..];
    if trigger.is_empty() || !trigger.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let before_dot = &line_prefix[..dot_byte];
    let (replace_start_col, expr) = extract_postfix_expr(before_dot)?;
    if expr.is_empty() {
        return None;
    }

    let indent: String = line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();

    let (replacement, caret_offset, description) = match lang {
        LanguageId::JavaScript | LanguageId::TypeScript => {
            expand_js_ts_postfix(expr, trigger, &indent)?
        }
        LanguageId::Rust => expand_rust_postfix(expr, trigger, &indent)?,
        _ => return None,
    };

    Some(PostfixExpansion {
        replace_start_col,
        replacement,
        caret_offset,
        description: description.to_owned(),
    })
}

fn expand_js_ts_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, usize, &'static str)> {
    match trigger {
        "log" => {
            let out = format!("console.log({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Wrap expression in console.log(...)"))
        }
        "if" => {
            let prefix = format!("if ({expr}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Wrap expression in if (...) block"))
        }
        "else" => {
            let negated = negate_expr(expr);
            let prefix = format!("if ({negated}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Wrap negated expression in if (!...) block"))
        }
        "not" => {
            let out = negate_expr(expr);
            let caret = out.chars().count();
            Some((out, caret, "Negate boolean expression"))
        }
        "for" => {
            let prefix = format!("for (const item of {expr}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Iterate over expression with for..of"))
        }
        "fori" => {
            let prefix = format!("for (let i = 0; i < {expr}.length; i++) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Iterate with indexed for loop"))
        }
        "await" => {
            let out = format!("await {expr}");
            let caret = out.chars().count();
            Some((out, caret, "Await promise expression"))
        }
        "return" => {
            let out = format!("return {expr};");
            let caret = out.chars().count();
            Some((out, caret, "Return expression from function"))
        }
        "const" => {
            let out = format!("const name = {expr};");
            Some((out, 6, "Introduce const variable"))
        }
        "let" => {
            let out = format!("let name = {expr};");
            Some((out, 4, "Introduce let variable"))
        }
        "try" => {
            let prefix = format!("try {{\n{indent}  {expr}\n{indent}}} catch (err) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Wrap expression in try / catch"))
        }
        "typeof" => {
            let out = format!("typeof {expr}");
            let caret = out.chars().count();
            Some((out, caret, "Apply typeof operator"))
        }
        "par" => {
            let out = format!("({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Parenthesize expression"))
        }
        _ => None,
    }
}

fn expand_rust_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, usize, &'static str)> {
    match trigger {
        "dbg" => {
            let out = format!("dbg!({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Wrap expression in dbg!(...)"))
        }
        "println" => {
            let out = format!("println!(\"{{:?}}\", {expr});");
            let caret = out.chars().count();
            Some((out, caret, "Print expression with println!"))
        }
        "if" => {
            let prefix = format!("if {expr} {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            Some((out, caret, "Wrap expression in if block"))
        }
        "let" => {
            let out = format!("let name = {expr};");
            Some((out, 4, "Bind expression to immutable variable"))
        }
        "letm" => {
            let out = format!("let mut name = {expr};");
            Some((out, 8, "Bind expression to mutable variable"))
        }
        "match" => {
            let prefix = format!("match {expr} {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}_ => todo!(),\n{indent}}}");
            Some((out, caret, "Match on expression"))
        }
        "some" => {
            let out = format!("Some({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Wrap expression in Some(...)"))
        }
        "ok" => {
            let out = format!("Ok({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Wrap expression in Ok(...)"))
        }
        "err" => {
            let out = format!("Err({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Wrap expression in Err(...)"))
        }
        "ref" => {
            let out = format!("&{expr}");
            let caret = out.chars().count();
            Some((out, caret, "Borrow expression with &"))
        }
        "box" => {
            let out = format!("Box::new({expr})");
            let caret = out.chars().count();
            Some((out, caret, "Allocate expression in Box::new(...)"))
        }
        "await" => {
            let out = format!("{expr}.await");
            let caret = out.chars().count();
            Some((out, caret, "Await future expression"))
        }
        _ => None,
    }
}

fn negate_expr(expr: &str) -> String {
    if let Some(stripped) = expr.strip_prefix('!') {
        stripped.to_owned()
    } else {
        format!("!{expr}")
    }
}

fn extract_postfix_expr(before_dot: &str) -> Option<(usize, &str)> {
    let indexed: Vec<(usize, char)> = before_dot.char_indices().collect();
    if indexed.is_empty() {
        return None;
    }

    let mut i = indexed.len();
    let mut paren = 0_usize;
    let mut bracket = 0_usize;
    let mut brace = 0_usize;
    let mut in_quote: Option<char> = None;

    while i > 0 {
        let (_, ch) = indexed[i - 1];

        if let Some(q) = in_quote {
            if ch == q && !is_escaped_in_indexed(&indexed, i - 1) {
                in_quote = None;
            }
            i -= 1;
            continue;
        }

        if paren > 0 || bracket > 0 || brace > 0 {
            match ch {
                '"' | '\'' | '`' => in_quote = Some(ch),
                ')' => paren += 1,
                ']' => bracket += 1,
                '}' => brace += 1,
                '(' => paren = paren.saturating_sub(1),
                '[' => bracket = bracket.saturating_sub(1),
                '{' => brace = brace.saturating_sub(1),
                _ => {}
            }
            i -= 1;
            continue;
        }

        match ch {
            ')' => {
                paren += 1;
                i -= 1;
            }
            ']' => {
                bracket += 1;
                i -= 1;
            }
            '}' => {
                brace += 1;
                i -= 1;
            }
            '"' | '\'' | '`' => {
                in_quote = Some(ch);
                i -= 1;
            }
            c if c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?') => {
                i -= 1;
            }
            ':' => {
                // Allow Rust path separator `::`
                if i >= 2 && indexed[i - 2].1 == ':' {
                    i -= 2;
                } else {
                    break;
                }
            }
            '!' | '&' | '*' => {
                // Allow unary prefix only when not part of a binary operator (`&&`, `!=`, `a * b`).
                let prev = if i >= 2 { Some(indexed[i - 2].1) } else { None };
                let is_unary_boundary = prev.is_none_or(|p| {
                    p.is_whitespace()
                        || matches!(p, '(' | '[' | '{' | ',' | ';' | '=' | '!' | '&' | '*')
                });
                let is_doubled = prev == Some(ch) && ch == '&';
                if is_unary_boundary && !is_doubled {
                    i -= 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    if paren != 0 || bracket != 0 || brace != 0 || in_quote.is_some() || i >= indexed.len() {
        return None;
    }

    let start_byte = indexed[i].0;
    let expr = &before_dot[start_byte..];
    if expr.is_empty() {
        return None;
    }
    Some((i, expr))
}

fn is_escaped_in_indexed(indexed: &[(usize, char)], pos: usize) -> bool {
    let mut backslashes = 0_usize;
    let mut k = pos;
    while k > 0 && indexed[k - 1].1 == '\\' {
        backslashes += 1;
        k -= 1;
    }
    backslashes % 2 == 1
}

/// Detects injected language spans in `text` for `host_lang`:
/// - Angular `@Component({ template: \`...\`, styles: \`...\` / [\`...\`] })`
/// - Tagged template literals: `` sql`...` ``, `` html`...` ``, `` css`...` ``, etc.
/// - Explicit comment directives: `/* language=SQL */` and `// language=SQL`.
pub fn detect_injected_languages(text: &str, host_lang: LanguageId) -> Vec<InjectedLanguageSpan> {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut pos = CursorTracker::new();

    let is_js_ts = matches!(host_lang, LanguageId::JavaScript | LanguageId::TypeScript);
    let is_rust = host_lang == LanguageId::Rust;

    let mut pending_comment_lang: Option<LanguageId> = None;
    let mut brace_depth = 0_usize;

    // Angular `@Component({ ... })` tracking
    let mut awaiting_component_open_brace = false;
    let mut component_obj_depth: Option<usize> = None;
    let mut component_prop_lang: Option<LanguageId> = None;
    let mut component_styles_array_depth: Option<usize> = None;
    let mut bracket_depth = 0_usize;

    while pos.idx < len {
        let ch = chars[pos.idx];

        // 1. Line comment `// ...`
        if ch == '/' && pos.idx + 1 < len && chars[pos.idx + 1] == '/' {
            let comment_start = pos.idx + 2;
            pos.advance(&chars, 2);
            while pos.idx < len && chars[pos.idx] != '\n' {
                pos.advance(&chars, 1);
            }
            let comment_text: String = chars[comment_start..pos.idx].iter().collect();
            if let Some(lang) = parse_language_comment_directive(&comment_text) {
                pending_comment_lang = Some(lang);
            }
            continue;
        }

        // 2. Block comment `/* ... */`
        if ch == '/' && pos.idx + 1 < len && chars[pos.idx + 1] == '*' {
            let comment_start = pos.idx + 2;
            pos.advance(&chars, 2);
            while pos.idx < len {
                if pos.idx + 1 < len && chars[pos.idx] == '*' && chars[pos.idx + 1] == '/' {
                    let comment_text: String = chars[comment_start..pos.idx].iter().collect();
                    if let Some(lang) = parse_language_comment_directive(&comment_text) {
                        pending_comment_lang = Some(lang);
                    }
                    pos.advance(&chars, 2);
                    break;
                }
                pos.advance(&chars, 1);
            }
            continue;
        }

        // 3. Angular `@Component` decorator
        if is_js_ts && ch == '@' {
            pos.advance(&chars, 1);
            let ident_start = pos.idx;
            while pos.idx < len && (chars[pos.idx].is_ascii_alphanumeric() || chars[pos.idx] == '_')
            {
                pos.advance(&chars, 1);
            }
            let name: String = chars[ident_start..pos.idx].iter().collect();
            if name == "Component" {
                awaiting_component_open_brace = true;
            }
            continue;
        }

        // 4. Rust raw string literals (`r"..."`, `r#"..."#`) when comment directive is pending
        if is_rust
            && ch == 'r'
            && let Some(raw_lang) = pending_comment_lang
            && let Some(span) = try_consume_rust_raw_string(&chars, &mut pos, raw_lang)
        {
            spans.push(span);
            pending_comment_lang = None;
            continue;
        }

        // 5. Identifiers: check tagged templates (`sql\`...\``) & Angular `template:` / `styles:`
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let ident_start = pos.idx;
            while pos.idx < len
                && (chars[pos.idx].is_ascii_alphanumeric()
                    || chars[pos.idx] == '_'
                    || chars[pos.idx] == '$')
            {
                pos.advance(&chars, 1);
            }
            let ident: String = chars[ident_start..pos.idx].iter().collect();

            // Tagged template literal: `sql\`...\``, `html\`...\``, `css\`...\``
            if is_js_ts
                && pos.idx < len
                && chars[pos.idx] == '`'
                && let Some(tag_lang) = tagged_template_language(&ident)
            {
                let span = consume_quoted_literal(&chars, &mut pos, '`', tag_lang);
                spans.push(span);
                pending_comment_lang = None;
                continue;
            }

            // Inside Angular `@Component({ ... })` top-level object properties
            if is_js_ts
                && component_obj_depth == Some(brace_depth)
                && component_styles_array_depth.is_none()
            {
                let mut look = pos.idx;
                while look < len && chars[look].is_whitespace() {
                    look += 1;
                }
                if look < len && chars[look] == ':' {
                    if ident == "template" {
                        component_prop_lang = Some(LanguageId::Html);
                    } else if ident == "styles" {
                        component_prop_lang = Some(LanguageId::Css);
                    }
                }
            }
            continue;
        }

        // 6. Quoted string / template literals
        if ch == '`'
            || ch == '"'
            || (ch == '\'' && (!is_rust || is_char_lit_start(&chars, pos.idx)))
        {
            let active_lang = pending_comment_lang.take().or_else(|| {
                if component_styles_array_depth.is_some() {
                    Some(LanguageId::Css)
                } else {
                    component_prop_lang.take()
                }
            });
            let span = consume_quoted_literal(
                &chars,
                &mut pos,
                ch,
                active_lang.unwrap_or(LanguageId::PlainText),
            );
            if active_lang.is_some() {
                spans.push(span);
            }
            continue;
        }

        // 7. Structural delimiters
        match ch {
            '{' => {
                brace_depth += 1;
                if awaiting_component_open_brace {
                    component_obj_depth = Some(brace_depth);
                    awaiting_component_open_brace = false;
                }
                pending_comment_lang = None;
            }
            '}' => {
                if component_obj_depth == Some(brace_depth) {
                    component_obj_depth = None;
                    component_prop_lang = None;
                    component_styles_array_depth = None;
                }
                brace_depth = brace_depth.saturating_sub(1);
                pending_comment_lang = None;
            }
            '[' => {
                bracket_depth += 1;
                if component_prop_lang == Some(LanguageId::Css) {
                    component_styles_array_depth = Some(bracket_depth);
                    component_prop_lang = None;
                }
            }
            ']' => {
                if component_styles_array_depth == Some(bracket_depth) {
                    component_styles_array_depth = None;
                }
                bracket_depth = bracket_depth.saturating_sub(1);
            }
            ',' => {
                if component_styles_array_depth.is_none() {
                    component_prop_lang = None;
                }
            }
            ';' => {
                pending_comment_lang = None;
                awaiting_component_open_brace = false;
                component_prop_lang = None;
            }
            _ => {}
        }

        pos.advance(&chars, 1);
    }

    spans.sort_by_key(|s| (s.start_line, s.start_col, s.end_line, s.end_col));
    spans
}

struct CursorTracker {
    idx: usize,
    line: usize,
    col: usize,
}

impl CursorTracker {
    fn new() -> Self {
        Self {
            idx: 0,
            line: 1,
            col: 0,
        }
    }

    fn advance(&mut self, chars: &[char], count: usize) {
        let target = (self.idx + count).min(chars.len());
        while self.idx < target {
            if chars[self.idx] == '\n' {
                self.line += 1;
                self.col = 0;
            } else {
                self.col += 1;
            }
            self.idx += 1;
        }
    }
}

fn consume_quoted_literal(
    chars: &[char],
    pos: &mut CursorTracker,
    quote: char,
    language: LanguageId,
) -> InjectedLanguageSpan {
    let len = chars.len();
    pos.advance(chars, 1); // skip opening quote
    let start_line = pos.line;
    let start_col = pos.col;

    let mut end_line = pos.line;
    let mut end_col = pos.col;

    while pos.idx < len {
        let ch = chars[pos.idx];
        if ch == '\\' && pos.idx + 1 < len {
            pos.advance(chars, 2);
            end_line = pos.line;
            end_col = pos.col;
            continue;
        }
        if ch == quote {
            end_line = pos.line;
            end_col = pos.col;
            pos.advance(chars, 1);
            break;
        }
        if ch == '\n' && quote != '`' {
            end_line = pos.line;
            end_col = pos.col;
            break;
        }
        pos.advance(chars, 1);
        end_line = pos.line;
        end_col = pos.col;
    }

    InjectedLanguageSpan {
        language,
        start_line,
        end_line,
        start_col,
        end_col,
    }
}

fn try_consume_rust_raw_string(
    chars: &[char],
    pos: &mut CursorTracker,
    language: LanguageId,
) -> Option<InjectedLanguageSpan> {
    let len = chars.len();
    let mut look = pos.idx + 1;
    let mut hashes = 0_usize;
    while look < len && chars[look] == '#' {
        hashes += 1;
        look += 1;
    }
    if look >= len || chars[look] != '"' {
        return None;
    }

    pos.advance(chars, (look - pos.idx) + 1); // advance past `r#*"`
    let start_line = pos.line;
    let start_col = pos.col;
    let mut end_line = start_line;
    let mut end_col = start_col;

    while pos.idx < len {
        if chars[pos.idx] == '"' && pos.idx + hashes < len {
            let mut matched = true;
            for offset in 1..=hashes {
                if chars[pos.idx + offset] != '#' {
                    matched = false;
                    break;
                }
            }
            if matched {
                end_line = pos.line;
                end_col = pos.col;
                pos.advance(chars, 1 + hashes);
                break;
            }
        }
        pos.advance(chars, 1);
        end_line = pos.line;
        end_col = pos.col;
    }

    Some(InjectedLanguageSpan {
        language,
        start_line,
        end_line,
        start_col,
        end_col,
    })
}

fn is_char_lit_start(chars: &[char], idx: usize) -> bool {
    let len = chars.len();
    (idx + 2 < len && chars[idx + 1] != '\\' && chars[idx + 2] == '\'')
        || (idx + 3 < len && chars[idx + 1] == '\\' && chars[idx + 3] == '\'')
}

fn tagged_template_language(tag: &str) -> Option<LanguageId> {
    match tag.to_ascii_lowercase().as_str() {
        "sql" => Some(LanguageId::Sql),
        "html" => Some(LanguageId::Html),
        "css" => Some(LanguageId::Css),
        "xml" | "svg" => Some(LanguageId::Xml),
        "json" => Some(LanguageId::Json),
        "md" | "markdown" => Some(LanguageId::Markdown),
        "http" => Some(LanguageId::Http),
        _ => None,
    }
}

fn parse_language_comment_directive(comment: &str) -> Option<LanguageId> {
    let lower = comment.to_ascii_lowercase();
    let idx = lower.find("language=")?;
    let after = &lower[idx + "language=".len()..];
    let name: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    match name.as_str() {
        "sql" => Some(LanguageId::Sql),
        "html" | "htm" => Some(LanguageId::Html),
        "css" | "scss" | "less" => Some(LanguageId::Css),
        "json" | "jsonc" => Some(LanguageId::Json),
        "xml" | "svg" => Some(LanguageId::Xml),
        "js" | "javascript" => Some(LanguageId::JavaScript),
        "ts" | "typescript" => Some(LanguageId::TypeScript),
        "rs" | "rust" => Some(LanguageId::Rust),
        "md" | "markdown" => Some(LanguageId::Markdown),
        "yaml" | "yml" => Some(LanguageId::Yaml),
        "toml" => Some(LanguageId::Toml),
        "http" | "rest" => Some(LanguageId::Http),
        "dockerfile" => Some(LanguageId::Dockerfile),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_all_js_ts_postfix_templates() {
        let cases = [
            ("  user.name.log", 2, "console.log(user.name)"),
            ("  isReady.if", 2, "if (isReady) {\n    \n  }"),
            ("  isReady.else", 2, "if (!isReady) {\n    \n  }"),
            ("  flag.not", 2, "!flag"),
            ("  !flag.not", 2, "flag"),
            ("  items.for", 2, "for (const item of items) {\n    \n  }"),
            (
                "  items.fori",
                2,
                "for (let i = 0; i < items.length; i++) {\n    \n  }",
            ),
            ("  const r = fetch(url).await", 12, "await fetch(url)"),
            ("  total.return", 2, "return total;"),
            ("  compute(1, 2).const", 2, "const name = compute(1, 2);"),
            ("  items[0].let", 2, "let name = items[0];"),
            (
                "  risky().try",
                2,
                "try {\n    risky()\n  } catch (err) {\n    \n  }",
            ),
            ("  value.typeof", 2, "typeof value"),
            ("  a.par", 2, "(a)"),
        ];

        for (prefix, expected_col, expected_rep) in cases {
            let exp = expand_postfix(prefix, LanguageId::TypeScript)
                .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
            assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
            assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
            assert!(exp.caret_offset <= exp.replacement.chars().count());
            assert!(!exp.description.is_empty());
        }
    }

    #[test]
    fn expands_all_rust_postfix_templates() {
        let cases = [
            ("    value.dbg", 4, "dbg!(value)"),
            ("    value.println", 4, "println!(\"{:?}\", value);"),
            ("    ready.if", 4, "if ready {\n        \n    }"),
            (
                "    std::env::var(\"A\").let",
                4,
                "let name = std::env::var(\"A\");",
            ),
            ("    vec.letm", 4, "let mut name = vec;"),
            (
                "    res.match",
                4,
                "match res {\n        _ => todo!(),\n    }",
            ),
            ("    val.some", 4, "Some(val)"),
            ("    val.ok", 4, "Ok(val)"),
            ("    err.err", 4, "Err(err)"),
            ("    item.ref", 4, "&item"),
            ("    node.box", 4, "Box::new(node)"),
            ("    fut.await", 4, "fut.await"),
        ];

        for (prefix, expected_col, expected_rep) in cases {
            let exp = expand_postfix(prefix, LanguageId::Rust)
                .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
            assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
            assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
            assert!(exp.caret_offset <= exp.replacement.chars().count());
        }

        // Unknown triggers or unsupported languages return None
        assert!(expand_postfix("foo.unknown", LanguageId::Rust).is_none());
        assert!(expand_postfix("foo.log", LanguageId::PlainText).is_none());
    }

    #[test]
    fn detects_angular_component_tagged_templates_and_comment_language_injections() {
        let ts_src = r#"@Component({
  selector: 'app-demo',
  template: `
    <div class="card">Hello</div>
  `,
  styles: `
    .card { color: #2563eb; }
  `,
})
export class DemoComponent {
  q = sql`SELECT * FROM users WHERE id = 1`;
  view = html`<section>ok</section>`;
  style = css`.pill { padding: 4px; }`;
  raw = /* language=SQL */ "DELETE FROM sessions";
}"#;

        let spans = detect_injected_languages(ts_src, LanguageId::TypeScript);
        assert_eq!(spans.len(), 6);

        // Angular template (Html)
        assert_eq!(spans[0].language, LanguageId::Html);
        assert_eq!(spans[0].start_line, 3);
        assert_eq!(spans[0].end_line, 5);

        // Angular styles (Css)
        assert_eq!(spans[1].language, LanguageId::Css);
        assert_eq!(spans[1].start_line, 6);
        assert_eq!(spans[1].end_line, 8);

        // Tagged templates: sql, html, css
        assert_eq!(spans[2].language, LanguageId::Sql);
        assert_eq!(spans[2].start_line, 11);
        assert_eq!(spans[3].language, LanguageId::Html);
        assert_eq!(spans[3].start_line, 12);
        assert_eq!(spans[4].language, LanguageId::Css);
        assert_eq!(spans[4].start_line, 13);

        // Explicit `/* language=SQL */` comment injection
        assert_eq!(spans[5].language, LanguageId::Sql);
        assert_eq!(spans[5].start_line, 14);
        assert_eq!(spans[5].end_line, 14);
    }

    #[test]
    fn detects_angular_styles_array_and_rust_raw_string_injection() {
        let angular_arr =
            "@Component({\n  styles: [`.a { color: red; }`, `.b { color: blue; }`],\n})";
        let arr_spans = detect_injected_languages(angular_arr, LanguageId::TypeScript);
        assert_eq!(arr_spans.len(), 2);
        assert!(arr_spans.iter().all(|s| s.language == LanguageId::Css));

        let rust_src = "/* language=SQL */\nconst QUERY: &str = r#\"SELECT id FROM items\"#;";
        let rust_spans = detect_injected_languages(rust_src, LanguageId::Rust);
        assert_eq!(rust_spans.len(), 1);
        assert_eq!(rust_spans[0].language, LanguageId::Sql);
        assert_eq!(rust_spans[0].start_line, 2);
    }
}
