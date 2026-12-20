use super::*;

pub(super) fn is_ts_js_block_header(trimmed: &str) -> bool {
    if trimmed.ends_with('}') {
        return false;
    }
    let stripped = strip_ts_modifiers(trimmed);
    starts_with_keyword(stripped, "if")
        || starts_with_keyword(stripped, "else if")
        || stripped == "else"
        || starts_with_keyword(stripped, "for")
        || starts_with_keyword(stripped, "while")
        || starts_with_keyword(stripped, "switch")
        || stripped == "try"
        || starts_with_keyword(stripped, "catch")
        || stripped == "finally"
        || starts_with_keyword(stripped, "function")
        || starts_with_keyword(stripped, "class")
        || starts_with_keyword(stripped, "interface")
        || starts_with_keyword(stripped, "enum")
        || starts_with_keyword(stripped, "namespace")
}

pub(super) fn needs_empty_parens_for_ts_header(trimmed: &str, closing_suffix: &str) -> bool {
    let stripped = strip_ts_modifiers(trimmed);
    starts_with_keyword(stripped, "function")
        && !stripped.contains('(')
        && !closing_suffix.contains(')')
}

pub(super) fn strip_ts_modifiers(mut s: &str) -> &str {
    loop {
        let next = s
            .strip_prefix("export ")
            .or_else(|| s.strip_prefix("default "))
            .or_else(|| s.strip_prefix("async "))
            .or_else(|| s.strip_prefix("abstract "))
            .or_else(|| s.strip_prefix("declare "))
            .or_else(|| s.strip_prefix("public "))
            .or_else(|| s.strip_prefix("private "))
            .or_else(|| s.strip_prefix("protected "));
        if let Some(rest) = next {
            s = rest.trim_start();
        } else {
            return s;
        }
    }
}

pub(super) fn is_rust_block_header(trimmed: &str) -> bool {
    if trimmed.ends_with('}') {
        return false;
    }
    // `let x = match y` opens a block, whereas plain `let x = foo()` does not
    if let Some(eq_idx) = trimmed.find('=')
        && trimmed.starts_with("let ")
    {
        let rhs = trimmed[eq_idx + 1..].trim_start();
        return starts_with_keyword(rhs, "match") || starts_with_keyword(rhs, "if");
    }
    let stripped = strip_rust_modifiers(trimmed);
    starts_with_keyword(stripped, "fn")
        || starts_with_keyword(stripped, "if")
        || starts_with_keyword(stripped, "else if")
        || stripped == "else"
        || starts_with_keyword(stripped, "while")
        || starts_with_keyword(stripped, "for")
        || starts_with_keyword(stripped, "match")
        || stripped == "loop"
        || starts_with_keyword(stripped, "struct")
        || starts_with_keyword(stripped, "enum")
        || starts_with_keyword(stripped, "trait")
        || starts_with_keyword(stripped, "impl")
        || starts_with_keyword(stripped, "mod")
}

pub(super) fn needs_empty_parens_for_rust_fn(trimmed: &str, closing_suffix: &str) -> bool {
    let stripped = strip_rust_modifiers(trimmed);
    starts_with_keyword(stripped, "fn") && !stripped.contains('(') && !closing_suffix.contains(')')
}

pub(super) fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        let next = if let Some(rest) = s.strip_prefix("pub(") {
            rest.find(')').map(|idx| &rest[idx + 1..])
        } else {
            s.strip_prefix("pub ")
                .or_else(|| s.strip_prefix("async "))
                .or_else(|| s.strip_prefix("unsafe "))
                .or_else(|| s.strip_prefix("const "))
                .or_else(|| s.strip_prefix("extern "))
        };
        if let Some(rest) = next {
            s = rest.trim_start();
        } else {
            return s;
        }
    }
}

pub(super) fn starts_with_keyword(text: &str, kw: &str) -> bool {
    let Some(rest) = text.strip_prefix(kw) else {
        return false;
    };
    rest.is_empty()
        || rest.starts_with(' ')
        || rest.starts_with('(')
        || rest.starts_with('<')
        || rest.starts_with('{')
}

pub(super) struct LineDelimiterBalance {
    pub(super) unclosed_quote: Option<char>,
    pub(super) unclosed_stack: Vec<char>,
}

pub(super) fn scan_line_delimiters(line: &str, language: LanguageId) -> LineDelimiterBalance {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut stack: Vec<char> = Vec::new();
    let chars: Vec<char> = line.chars().collect();

    for (idx, &ch) in chars.iter().enumerate() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '`' => in_quote = Some(ch),
            '\'' => {
                // In Rust, skip lifetimes like `'a` or `'static` (not string quotes)
                let is_rust_lifetime = language == LanguageId::Rust
                    && chars
                        .get(idx + 1)
                        .is_some_and(|next| next.is_alphabetic() || *next == '_')
                    && chars.get(idx + 2) != Some(&'\'');
                if !is_rust_lifetime {
                    in_quote = Some('\'');
                }
            }
            '(' | '[' => stack.push(ch),
            ')' if stack.last() == Some(&'(') => {
                stack.pop();
            }
            ']' if stack.last() == Some(&'[') => {
                stack.pop();
            }
            _ => {}
        }
    }

    LineDelimiterBalance {
        unclosed_quote: in_quote,
        unclosed_stack: stack,
    }
}

pub(super) fn strip_trailing_line_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q as u8 {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(b, b'"' | b'\'' | b'`') {
            in_quote = Some(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
        i += 1;
    }
    line
}

pub(super) fn count_unmatched_open_braces(text: &str) -> isize {
    let mut balance = 0_isize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '{' => balance += 1,
            '}' => balance -= 1,
            _ => {}
        }
    }
    balance
}

pub(super) fn leading_whitespace(line: &str) -> String {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}
