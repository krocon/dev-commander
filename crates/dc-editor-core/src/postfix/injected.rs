use super::*;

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

pub(super) struct CursorTracker {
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

pub(super) fn consume_quoted_literal(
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

pub(super) fn try_consume_rust_raw_string(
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

pub(super) fn is_char_lit_start(chars: &[char], idx: usize) -> bool {
    let len = chars.len();
    (idx + 2 < len && chars[idx + 1] != '\\' && chars[idx + 2] == '\'')
        || (idx + 3 < len && chars[idx + 1] == '\\' && chars[idx + 3] == '\'')
}

pub(super) fn tagged_template_language(tag: &str) -> Option<LanguageId> {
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

pub(super) fn parse_language_comment_directive(comment: &str) -> Option<LanguageId> {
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
        "py" | "python" => Some(LanguageId::Python),
        "md" | "markdown" => Some(LanguageId::Markdown),
        "yaml" | "yml" => Some(LanguageId::Yaml),
        "toml" => Some(LanguageId::Toml),
        "http" | "rest" => Some(LanguageId::Http),
        "dockerfile" => Some(LanguageId::Dockerfile),
        _ => None,
    }
}
