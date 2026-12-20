use super::*;

pub(super) fn tokenize_python(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if matches!(
            state,
            LexState::PythonTripleDouble | LexState::PythonTripleSingle
        ) {
            let quote = if state == LexState::PythonTripleDouble {
                '"'
            } else {
                '\''
            };
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len
                    && chars[i] == quote
                    && chars[i + 1] == quote
                    && chars[i + 2] == quote
                {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // Line comment `#`
        if ch == '#' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }

        // Decorator `@name` / `@pkg.decorator`
        if ch == '@' {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Keyword);
            continue;
        }

        // Prefixed or plain strings (including triple-quoted `"""` / `'''`, f-strings, r-strings)
        let prefix_len = is_python_string_prefix(&chars, i).unwrap_or(0);
        if prefix_len > 0 || ch == '"' || ch == '\'' {
            let start = i;
            let is_raw = chars[start..start + prefix_len]
                .iter()
                .any(|c| *c == 'r' || *c == 'R');
            i += prefix_len;
            let quote = chars[i];
            let is_triple = i + 2 < len && chars[i + 1] == quote && chars[i + 2] == quote;
            if is_triple {
                i += 3;
                state = if quote == '"' {
                    LexState::PythonTripleDouble
                } else {
                    LexState::PythonTripleSingle
                };
                while i < len {
                    if !is_raw && chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len
                        && chars[i] == quote
                        && chars[i + 1] == quote
                        && chars[i + 2] == quote
                    {
                        i += 3;
                        state = LexState::Normal;
                        break;
                    }
                    i += 1;
                }
                push_span(&mut spans, start, i, TokenKind::String);
                continue;
            }
            i += 1;
            while i < len {
                if !is_raw && chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }

        // Identifiers / keywords / types / functions / properties
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            i += 1;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < len && chars[look] == '(';

            let kind = if is_python_keyword(&word) {
                TokenKind::Keyword
            } else if is_python_builtin_type(&word)
                || word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                TokenKind::Type
            } else if followed_by_paren {
                TokenKind::Function
            } else if prev_is_dot {
                TokenKind::Property
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }

        // Operators
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | ':'
        ) {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn tokenize_sql(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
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
        if ch == '-' && i + 1 < len && chars[i + 1] == '-' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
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
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == quote {
                    i += 1;
                    if i < len && chars[i] == quote {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if is_ident_start(ch) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(chars[i]) {
                i += 1;
            }
            let upper: String = chars[start..i]
                .iter()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            let kind = match upper.as_str() {
                "SELECT" | "FROM" | "WHERE" | "JOIN" | "LEFT" | "RIGHT" | "INNER" | "OUTER"
                | "ON" | "GROUP" | "BY" | "ORDER" | "HAVING" | "LIMIT" | "OFFSET" | "INSERT"
                | "INTO" | "VALUES" | "UPDATE" | "SET" | "DELETE" | "CREATE" | "ALTER" | "DROP"
                | "TABLE" | "VIEW" | "INDEX" | "AS" | "AND" | "OR" | "NOT" | "NULL" | "IS"
                | "IN" | "EXISTS" | "CASE" | "WHEN" | "THEN" | "ELSE" | "END" | "DISTINCT"
                | "UNION" | "ALL" | "PRIMARY" | "KEY" | "FOREIGN" | "REFERENCES" | "BEGIN"
                | "COMMIT" | "ROLLBACK" | "WITH" => TokenKind::Keyword,
                "INT" | "INTEGER" | "BIGINT" | "SMALLINT" | "VARCHAR" | "TEXT" | "CHAR"
                | "BOOLEAN" | "BOOL" | "DATE" | "TIMESTAMP" | "NUMERIC" | "DECIMAL" | "FLOAT"
                | "DOUBLE" | "UUID" | "JSON" | "JSONB" => TokenKind::Type,
                "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" | "COALESCE" | "NOW" | "LOWER"
                | "UPPER" | "CONCAT" => TokenKind::Function,
                _ => TokenKind::Plain,
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        if matches!(ch, '=' | '<' | '>' | '!' | '+' | '-' | '*' | '/') {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn tokenize_json(line: &str) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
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
            let kind = if look < len && chars[look] == ':' {
                TokenKind::Property
            } else {
                TokenKind::String
            };
            push_span(&mut spans, start, i, kind);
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
            while i < len && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if matches!(word.as_str(), "true" | "false" | "null") {
                push_span(&mut spans, start, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }
    spans
}
