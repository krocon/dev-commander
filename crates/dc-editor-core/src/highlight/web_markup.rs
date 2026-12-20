use super::*;

pub(super) fn tokenize_markup(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::HtmlComment {
            let start = i;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if i + 3 < len
            && chars[i] == '<'
            && chars[i + 1] == '!'
            && chars[i + 2] == '-'
            && chars[i + 3] == '-'
        {
            let start = i;
            i += 4;
            state = LexState::HtmlComment;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if chars[i] == '<' {
            let open_start = i;
            i += 1;
            let is_decl = i < len && (chars[i] == '!' || chars[i] == '?');
            if i < len && (chars[i] == '/' || chars[i] == '!' || chars[i] == '?') {
                i += 1;
            }
            let tag_start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '-' | ':' | '_'))
            {
                i += 1;
            }
            let is_doctype = is_decl
                && chars[tag_start..i]
                    .iter()
                    .collect::<String>()
                    .eq_ignore_ascii_case("doctype");
            if i > tag_start {
                push_span(&mut spans, open_start, i, TokenKind::Keyword);
            } else {
                push_span(&mut spans, open_start, i, TokenKind::Operator);
                continue;
            }

            while i < len && chars[i] != '>' {
                if chars[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                if chars[i] == '"' || chars[i] == '\'' {
                    let quote = chars[i];
                    let s = i;
                    i += 1;
                    while i < len && chars[i] != quote {
                        i += 1;
                    }
                    if i < len {
                        i += 1;
                    }
                    push_span(&mut spans, s, i, TokenKind::String);
                    continue;
                }
                if (chars[i] == '/' || chars[i] == '?') && i + 1 < len && chars[i + 1] == '>' {
                    push_span(&mut spans, i, i + 2, TokenKind::Keyword);
                    i += 2;
                    break;
                }
                if chars[i] == '=' || chars[i] == '/' || chars[i] == '?' {
                    push_span(&mut spans, i, i + 1, TokenKind::Operator);
                    i += 1;
                    continue;
                }
                let attr_start = i;
                while i < len
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '=' | '>' | '/' | '?')
                {
                    i += 1;
                }
                push_span(
                    &mut spans,
                    attr_start,
                    i,
                    if is_doctype {
                        TokenKind::Keyword
                    } else {
                        TokenKind::Property
                    },
                );
            }
            if i < len && chars[i] == '>' {
                push_span(&mut spans, i, i + 1, TokenKind::Keyword);
                i += 1;
            }
            continue;
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn tokenize_css(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::BlockComment {
            let start = i;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        let ch = chars[i];
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            state = LexState::BlockComment;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        if ch == '@' {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '-') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Keyword);
            continue;
        }
        if ch == '#' {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == '_')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_digit() {
            let start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '%')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '-' || ch == '.' {
            let start = i;
            let is_class = ch == '.';
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == '_')
            {
                i += 1;
            }
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            let kind = if is_class {
                TokenKind::Type
            } else if look < len && chars[look] == ':' {
                TokenKind::Property
            } else if look < len && chars[look] == '(' {
                TokenKind::Function
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn tokenize_markdown(line: &str, state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let trimmed = line.trim_start();
    let len = line.chars().count();
    let mut spans = Vec::new();

    if trimmed.starts_with("```") {
        let next = if state == LexState::CodeFence {
            LexState::Normal
        } else {
            LexState::CodeFence
        };
        push_span(&mut spans, 0, len, TokenKind::Comment);
        return (spans, next);
    }

    if state == LexState::CodeFence {
        push_span(&mut spans, 0, len, TokenKind::String);
        return (spans, state);
    }

    if trimmed.starts_with('#') {
        push_span(&mut spans, 0, len, TokenKind::Keyword);
        return (spans, state);
    }
    if trimmed.starts_with('>') {
        push_span(&mut spans, 0, len, TokenKind::Comment);
        return (spans, state);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '`' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn tokenize_http(line: &str) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len && chars[i].is_whitespace() {
        i += 1;
    }
    if i >= len {
        return spans;
    }

    // Request separator `###` with optional title
    if i + 2 < len && chars[i] == '#' && chars[i + 1] == '#' && chars[i + 2] == '#' {
        let sep_start = i;
        while i < len && chars[i] == '#' {
            i += 1;
        }
        push_span(&mut spans, sep_start, i, TokenKind::Operator);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_span(&mut spans, i, len, TokenKind::Comment);
        }
        return spans;
    }

    // Line comments `# ...` or `// ...`
    if chars[i] == '#' || (chars[i] == '/' && i + 1 < len && chars[i + 1] == '/') {
        push_span(&mut spans, i, len, TokenKind::Comment);
        return spans;
    }

    // File variable declaration `@name = value`
    if chars[i] == '@' {
        let var_start = i;
        i += 1;
        while i < len && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '-' | '.')) {
            i += 1;
        }
        push_span(&mut spans, var_start, i, TokenKind::Property);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len && chars[i] == '=' {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
            i += 1;
        }
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_http_text_with_vars(&mut spans, &chars, i, len, TokenKind::String);
        }
        return spans;
    }

    // External body or response redirect (`< ./body.json`, `>> ./resp.json`, `<> ./file`)
    if (chars[i] == '<' && (i + 1 < len && (chars[i + 1].is_whitespace() || chars[i + 1] == '>')))
        || (chars[i] == '>' && i + 1 < len && chars[i + 1] == '>')
    {
        let op_start = i;
        while i < len && matches!(chars[i], '<' | '>' | '!') {
            i += 1;
        }
        push_span(&mut spans, op_start, i, TokenKind::Operator);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_http_text_with_vars(&mut spans, &chars, i, len, TokenKind::String);
        }
        return spans;
    }

    // Request line: `METHOD url [HTTP/1.1]`
    if chars[i].is_ascii_alphabetic() {
        let word_start = i;
        let mut word_end = i;
        while word_end < len && chars[word_end].is_ascii_alphabetic() {
            word_end += 1;
        }
        let word: String = chars[word_start..word_end].iter().collect();
        let is_method = matches!(
            word.as_str(),
            "GET"
                | "POST"
                | "PUT"
                | "PATCH"
                | "DELETE"
                | "HEAD"
                | "OPTIONS"
                | "TRACE"
                | "CONNECT"
                | "GRAPHQL"
        ) && (word_end == len || chars[word_end].is_whitespace());

        if is_method {
            push_span(&mut spans, word_start, word_end, TokenKind::Keyword);
            let mut pos = word_end;
            while pos < len && chars[pos].is_whitespace() {
                pos += 1;
            }
            if pos < len {
                let mut url_end = len;
                while url_end > pos && chars[url_end - 1].is_whitespace() {
                    url_end -= 1;
                }
                // Check for optional trailing `HTTP/1.1` / `HTTP/2` version token.
                let mut version_start: Option<usize> = None;
                let mut scan = url_end;
                while scan > pos && !chars[scan - 1].is_whitespace() {
                    scan -= 1;
                }
                if scan > pos {
                    let tail: String = chars[scan..url_end].iter().collect();
                    if tail.starts_with("HTTP/") && tail.len() > 5 {
                        version_start = Some(scan);
                        let mut trimmed_url_end = scan;
                        while trimmed_url_end > pos && chars[trimmed_url_end - 1].is_whitespace() {
                            trimmed_url_end -= 1;
                        }
                        url_end = trimmed_url_end;
                    }
                }

                if pos < url_end {
                    push_http_text_with_vars(&mut spans, &chars, pos, url_end, TokenKind::String);
                }
                if let Some(ver_start) = version_start {
                    let mut ver_end = len;
                    while ver_end > ver_start && chars[ver_end - 1].is_whitespace() {
                        ver_end -= 1;
                    }
                    push_span(&mut spans, ver_start, ver_start + 4, TokenKind::Keyword);
                    push_span(
                        &mut spans,
                        ver_start + 4,
                        ver_start + 5,
                        TokenKind::Operator,
                    );
                    push_span(&mut spans, ver_start + 5, ver_end, TokenKind::Number);
                }
            }
            return spans;
        }

        // HTTP Header line: `Header-Name: value`
        let mut hdr_end = word_start;
        while hdr_end < len
            && (chars[hdr_end].is_ascii_alphanumeric() || matches!(chars[hdr_end], '-' | '_'))
        {
            hdr_end += 1;
        }
        if hdr_end < len && chars[hdr_end] == ':' && hdr_end > word_start {
            push_span(&mut spans, word_start, hdr_end, TokenKind::Property);
            push_span(&mut spans, hdr_end, hdr_end + 1, TokenKind::Operator);
            let mut val_start = hdr_end + 1;
            while val_start < len && chars[val_start].is_whitespace() {
                val_start += 1;
            }
            if val_start < len {
                let mut val_end = len;
                while val_end > val_start && chars[val_end - 1].is_whitespace() {
                    val_end -= 1;
                }
                push_http_text_with_vars(&mut spans, &chars, val_start, val_end, TokenKind::String);
            }
            return spans;
        }
    }

    // Body lines (JSON, GraphQL, or raw text with `{{vars}}`)
    while i < len {
        let ch = chars[i];
        if ch == '{'
            && i + 1 < len
            && chars[i + 1] == '{'
            && let Some(close_end) = find_http_var_end(&chars, i, len)
        {
            push_span(&mut spans, i, close_end, TokenKind::Type);
            i = close_end;
            continue;
        }
        if ch == '"' {
            let start = i;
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
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            if look < len && chars[look] == ':' {
                push_span(&mut spans, start, i, TokenKind::Property);
            } else {
                push_http_text_with_vars(&mut spans, &chars, start, i, TokenKind::String);
            }
            continue;
        }
        if ch.is_ascii_digit() || (ch == '-' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | 'e' | 'E' | '+' | '-'))
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if matches!(
                word.as_str(),
                "true"
                    | "false"
                    | "null"
                    | "query"
                    | "mutation"
                    | "subscription"
                    | "fragment"
                    | "on"
            ) {
                push_span(&mut spans, start, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }

    spans
}

pub(super) fn find_http_var_end(chars: &[char], start: usize, limit: usize) -> Option<usize> {
    if start + 3 >= limit || chars[start] != '{' || chars[start + 1] != '{' {
        return None;
    }
    let mut j = start + 2;
    while j + 1 < limit {
        if chars[j] == '}' && chars[j + 1] == '}' {
            return Some(j + 2);
        }
        j += 1;
    }
    None
}

pub(super) fn push_http_text_with_vars(
    spans: &mut Vec<HighlightSpan>,
    chars: &[char],
    start: usize,
    end: usize,
    base_kind: TokenKind,
) {
    let mut seg_start = start;
    let mut i = start;
    while i < end {
        if chars[i] == '{'
            && i + 1 < end
            && chars[i + 1] == '{'
            && let Some(var_end) = find_http_var_end(chars, i, end)
        {
            if seg_start < i {
                push_span(spans, seg_start, i, base_kind);
            }
            push_span(spans, i, var_end, TokenKind::Type);
            i = var_end;
            seg_start = i;
            continue;
        }
        i += 1;
    }
    if seg_start < end {
        push_span(spans, seg_start, end, base_kind);
    }
}
