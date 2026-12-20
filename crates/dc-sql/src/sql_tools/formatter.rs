use super::SQL_KEYWORDS;
use super::splitter::parse_dollar_tag;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SqlTokenKind {
    Word,
    Quoted,
    Comment,
    Symbol,
}

#[derive(Debug, Clone)]
pub(super) struct SqlToken {
    pub(super) kind: SqlTokenKind,
    pub(super) text: String,
}

/// Formats SQL by uppercasing recognized keywords and breaking major clauses onto readable lines.
#[must_use]
pub fn format_sql(sql: &str) -> String {
    let tokens = tokenize_sql(sql);
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(sql.len() + 32);
    let mut paren_depth: usize = 0;
    let mut in_condition_clause = false;
    let mut prev_kind: Option<SqlTokenKind> = None;
    let mut prev_text = String::new();

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        match tok.kind {
            SqlTokenKind::Comment => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(tok.text.trim_end());
                out.push('\n');
                prev_kind = Some(SqlTokenKind::Comment);
                prev_text.clear();
                i += 1;
                continue;
            }
            SqlTokenKind::Symbol if tok.text == ";" => {
                trim_trailing_spaces(&mut out);
                out.push(';');
                if i + 1 < tokens.len() {
                    out.push_str("\n\n");
                }
                paren_depth = 0;
                in_condition_clause = false;
                prev_kind = Some(SqlTokenKind::Symbol);
                prev_text = ";".to_owned();
                i += 1;
                continue;
            }
            SqlTokenKind::Symbol if tok.text == "(" => {
                if needs_space_before_open_paren(prev_kind.as_ref(), &prev_text) {
                    out.push(' ');
                }
                out.push('(');
                paren_depth += 1;
                prev_kind = Some(SqlTokenKind::Symbol);
                prev_text = "(".to_owned();
                i += 1;
                continue;
            }
            SqlTokenKind::Symbol if tok.text == ")" => {
                trim_trailing_spaces(&mut out);
                out.push(')');
                paren_depth = paren_depth.saturating_sub(1);
                prev_kind = Some(SqlTokenKind::Symbol);
                prev_text = ")".to_owned();
                i += 1;
                continue;
            }
            SqlTokenKind::Symbol if tok.text == "," => {
                trim_trailing_spaces(&mut out);
                out.push(',');
                out.push(' ');
                prev_kind = Some(SqlTokenKind::Symbol);
                prev_text = ",".to_owned();
                i += 1;
                continue;
            }
            SqlTokenKind::Symbol if tok.text == "." => {
                trim_trailing_spaces(&mut out);
                out.push('.');
                prev_kind = Some(SqlTokenKind::Symbol);
                prev_text = ".".to_owned();
                i += 1;
                continue;
            }
            _ => {}
        }

        // Check multi-word top-level clause starters at paren_depth == 0.
        if paren_depth == 0 && tok.kind == SqlTokenKind::Word {
            let upper = tok.text.to_ascii_uppercase();
            if let Some((clause_text, consumed, starts_condition)) =
                match_top_level_clause(&tokens, i, &upper)
            {
                if !out.is_empty() && !out.ends_with('\n') {
                    trim_trailing_spaces(&mut out);
                    out.push('\n');
                }
                out.push_str(clause_text);
                in_condition_clause = starts_condition;
                prev_kind = Some(SqlTokenKind::Word);
                prev_text = clause_text.to_owned();
                i += consumed;
                continue;
            }

            if in_condition_clause && (upper == "AND" || upper == "OR") {
                trim_trailing_spaces(&mut out);
                out.push_str("\n  ");
                out.push_str(&upper);
                prev_kind = Some(SqlTokenKind::Word);
                prev_text = upper;
                i += 1;
                continue;
            }
        }

        let formatted = if tok.kind == SqlTokenKind::Word && is_sql_keyword(&tok.text) {
            tok.text.to_ascii_uppercase()
        } else {
            tok.text.clone()
        };

        if needs_space_between(&out, prev_kind.as_ref(), &prev_text, &tok.kind, &formatted) {
            out.push(' ');
        }
        out.push_str(&formatted);
        prev_kind = Some(tok.kind.clone());
        prev_text = formatted;
        i += 1;
    }

    out.trim().to_owned()
}

pub(super) fn tokenize_sql(sql: &str) -> Vec<SqlToken> {
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut pos = 0usize;

    while pos < len {
        let ch = bytes[pos];
        if ch.is_ascii_whitespace() {
            pos += 1;
            continue;
        }

        // Line comment `-- ...`
        if ch == b'-' && pos + 1 < len && bytes[pos + 1] == b'-' {
            let start = pos;
            pos += 2;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Comment,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // MySQL `# ...` line comment
        if ch == b'#' {
            let start = pos;
            pos += 1;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Comment,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // Block comment `/* ... */` (supports nested comments)
        if ch == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
            let start = pos;
            pos += 2;
            let mut depth = 1usize;
            while pos < len && depth > 0 {
                if pos + 1 < len && bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
                    depth += 1;
                    pos += 2;
                } else if pos + 1 < len && bytes[pos] == b'*' && bytes[pos + 1] == b'/' {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Comment,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // PostgreSQL dollar-quoted literal
        if ch == b'$'
            && let Some(tag_end) = parse_dollar_tag(bytes, pos)
        {
            let start = pos;
            let tag = &bytes[pos..tag_end];
            pos = tag_end;
            while pos < len {
                if bytes[pos] == b'$'
                    && pos + tag.len() <= len
                    && &bytes[pos..pos + tag.len()] == tag
                {
                    pos += tag.len();
                    break;
                }
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Quoted,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // Quoted strings / identifiers
        if ch == b'\'' || ch == b'"' || ch == b'`' {
            let start = pos;
            let quote = ch;
            pos += 1;
            while pos < len {
                if quote == b'\'' && bytes[pos] == b'\\' && pos + 1 < len {
                    pos += 2;
                    continue;
                }
                if bytes[pos] == quote {
                    if pos + 1 < len && bytes[pos + 1] == quote {
                        pos += 2;
                        continue;
                    }
                    pos += 1;
                    break;
                }
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Quoted,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // SQLite `[bracket]` quoted identifier
        if ch == b'[' {
            let start = pos;
            pos += 1;
            while pos < len {
                if bytes[pos] == b']' {
                    pos += 1;
                    break;
                }
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Quoted,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // Identifiers, keywords, numbers
        if ch.is_ascii_alphanumeric() || ch == b'_' {
            let start = pos;
            pos += 1;
            while pos < len && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                pos += 1;
            }
            tokens.push(SqlToken {
                kind: SqlTokenKind::Word,
                text: sql[start..pos].to_owned(),
            });
            continue;
        }

        // Multi-char operators: `<=`, `>=`, `<>`, `!=`, `||`
        if pos + 1 < len {
            let pair_bytes = &bytes[pos..pos + 2];
            if matches!(pair_bytes, b"<=" | b">=" | b"<>" | b"!=" | b"||") {
                tokens.push(SqlToken {
                    kind: SqlTokenKind::Symbol,
                    text: sql[pos..pos + 2].to_owned(),
                });
                pos += 2;
                continue;
            }
        }

        let step = sql[pos..].chars().next().map_or(1, char::len_utf8);
        tokens.push(SqlToken {
            kind: SqlTokenKind::Symbol,
            text: sql[pos..pos + step].to_owned(),
        });
        pos += step;
    }

    tokens
}

fn match_top_level_clause(
    tokens: &[SqlToken],
    idx: usize,
    upper: &str,
) -> Option<(&'static str, usize, bool)> {
    let next1 = tokens
        .get(idx + 1)
        .filter(|t| t.kind == SqlTokenKind::Word)
        .map(|t| t.text.to_ascii_uppercase());
    let next2 = tokens
        .get(idx + 2)
        .filter(|t| t.kind == SqlTokenKind::Word)
        .map(|t| t.text.to_ascii_uppercase());

    match (upper, next1.as_deref(), next2.as_deref()) {
        ("LEFT", Some("OUTER"), Some("JOIN")) => Some(("LEFT OUTER JOIN", 3, false)),
        ("RIGHT", Some("OUTER"), Some("JOIN")) => Some(("RIGHT OUTER JOIN", 3, false)),
        ("FULL", Some("OUTER"), Some("JOIN")) => Some(("FULL OUTER JOIN", 3, false)),
        ("INNER", Some("JOIN"), _) => Some(("INNER JOIN", 2, false)),
        ("LEFT", Some("JOIN"), _) => Some(("LEFT JOIN", 2, false)),
        ("RIGHT", Some("JOIN"), _) => Some(("RIGHT JOIN", 2, false)),
        ("FULL", Some("JOIN"), _) => Some(("FULL JOIN", 2, false)),
        ("CROSS", Some("JOIN"), _) => Some(("CROSS JOIN", 2, false)),
        ("GROUP", Some("BY"), _) => Some(("GROUP BY", 2, false)),
        ("ORDER", Some("BY"), _) => Some(("ORDER BY", 2, false)),
        ("UNION", Some("ALL"), _) => Some(("UNION ALL", 2, false)),
        ("FROM", _, _) => Some(("FROM", 1, false)),
        ("WHERE", _, _) => Some(("WHERE", 1, true)),
        ("HAVING", _, _) => Some(("HAVING", 1, true)),
        ("JOIN", _, _) => Some(("JOIN", 1, false)),
        ("LIMIT", _, _) => Some(("LIMIT", 1, false)),
        ("OFFSET", _, _) => Some(("OFFSET", 1, false)),
        ("SET", _, _) => Some(("SET", 1, false)),
        ("VALUES", _, _) => Some(("VALUES", 1, false)),
        ("UNION", _, _) => Some(("UNION", 1, false)),
        ("RETURNING", _, _) => Some(("RETURNING", 1, false)),
        _ => None,
    }
}

pub(super) fn is_sql_keyword(word: &str) -> bool {
    SQL_KEYWORDS.iter().any(|kw| kw.eq_ignore_ascii_case(word))
}

fn needs_space_before_open_paren(prev_kind: Option<&SqlTokenKind>, prev_text: &str) -> bool {
    match prev_kind {
        None | Some(SqlTokenKind::Comment) => false,
        Some(SqlTokenKind::Symbol) => !matches!(prev_text, "(" | "." | ","),
        Some(SqlTokenKind::Word) => is_sql_keyword(prev_text),
        Some(SqlTokenKind::Quoted) => true,
    }
}

fn needs_space_between(
    out: &str,
    prev_kind: Option<&SqlTokenKind>,
    prev_text: &str,
    curr_kind: &SqlTokenKind,
    curr_text: &str,
) -> bool {
    if out.is_empty() || out.ends_with('\n') || out.ends_with(' ') {
        return false;
    }
    if matches!(prev_kind, None | Some(SqlTokenKind::Comment)) {
        return false;
    }
    if matches!(prev_text, "(" | ".") {
        return false;
    }
    if *curr_kind == SqlTokenKind::Symbol && matches!(curr_text, "," | "." | ";" | ")") {
        return false;
    }
    true
}

fn trim_trailing_spaces(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
}
