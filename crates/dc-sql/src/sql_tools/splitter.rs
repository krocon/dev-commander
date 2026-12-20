use crate::models::{SqlDialect, SqlStatementSpan};

#[derive(Debug, Clone)]
pub(super) struct StatementWithOffsets {
    pub(super) span: SqlStatementSpan,
    pub(super) start_byte: usize,
    pub(super) end_byte: usize,
}

/// Splits a SQL script into individual statements with exact 1-based `start_line` and `end_line`.
///
/// Respects single-quoted strings (`'...'` with `''` and backslash `\'` escapes),
/// double-quoted identifiers (`"..."`), backtick identifiers (`` `...` ``),
/// SQLite `[bracket]` identifiers, PostgreSQL dollar-quoted strings (`$$...$$` / `$tag$...$tag$`),
/// line comments (`-- ...` and MySQL `# ...`), nested block comments (`/* ... */`),
/// and `BEGIN ... END` compound trigger/routine blocks (tracking `CASE ... END` separately).
#[must_use]
pub fn split_sql_statements(text: &str) -> Vec<SqlStatementSpan> {
    split_sql_statements_for_dialect(text, SqlDialect::Postgres)
}

/// Splits a SQL script into individual statements with dialect-specific lexing rules.
#[must_use]
pub fn split_sql_statements_for_dialect(text: &str, dialect: SqlDialect) -> Vec<SqlStatementSpan> {
    split_sql_statements_with_offsets(text, dialect)
        .into_iter()
        .map(|item| item.span)
        .collect()
}

pub(super) fn parse_dollar_tag(bytes: &[u8], start: usize) -> Option<usize> {
    if start >= bytes.len() || bytes[start] != b'$' {
        return None;
    }
    let mut j = start + 1;
    if j < bytes.len() && bytes[j] == b'$' {
        return Some(j + 1);
    }
    if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
        j += 1;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'$' {
            return Some(j + 1);
        }
    }
    None
}

fn peek_next_word_upper(bytes: &[u8], mut pos: usize) -> Option<String> {
    let len = bytes.len();
    loop {
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos + 1 < len && bytes[pos] == b'-' && bytes[pos + 1] == b'-' {
            pos += 2;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if pos < len && bytes[pos] == b'#' {
            pos += 1;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if pos + 1 < len && bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
            pos += 2;
            let mut depth = 1usize;
            while pos + 1 < len && depth > 0 {
                if bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes[pos + 1] == b'/' {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            continue;
        }
        break;
    }

    if pos >= len || !(bytes[pos].is_ascii_alphabetic() || bytes[pos] == b'_') {
        return None;
    }
    let start = pos;
    while pos < len && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
        pos += 1;
    }
    std::str::from_utf8(&bytes[start..pos])
        .ok()
        .map(str::to_ascii_uppercase)
}

fn peek_next_non_ws_byte(bytes: &[u8], mut pos: usize) -> Option<u8> {
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    bytes.get(pos).copied()
}

fn is_transaction_begin(bytes: &[u8], after_begin: usize, in_routine_header: bool) -> bool {
    if in_routine_header {
        return false;
    }
    if matches!(peek_next_non_ws_byte(bytes, after_begin), None | Some(b';')) {
        return true;
    }
    if let Some(next_word) = peek_next_word_upper(bytes, after_begin) {
        return matches!(
            next_word.as_str(),
            "TRANSACTION"
                | "WORK"
                | "DEFERRED"
                | "IMMEDIATE"
                | "EXCLUSIVE"
                | "ISOLATION"
                | "READ"
                | "NOT"
        );
    }
    false
}

pub(super) fn split_sql_statements_with_offsets(
    text: &str,
    dialect: SqlDialect,
) -> Vec<StatementWithOffsets> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut spans = Vec::new();

    let mut pos = 0usize;
    let mut line = 1usize;

    let mut stmt_start: Option<usize> = None;
    let mut stmt_start_line = 1usize;
    let mut stmt_last_end = 0usize;
    let mut stmt_last_line = 1usize;
    let mut begin_depth = 0usize;
    let mut case_depth = 0usize;
    let mut in_routine_header = false;
    let mut prev_word_was_create_or_replace = false;
    let mut prev_word_was_end = false;

    let allow_backslash_escapes = matches!(dialect, SqlDialect::Mysql | SqlDialect::Postgres);

    while pos < len {
        let ch = bytes[pos];

        if ch.is_ascii_whitespace() {
            if ch == b'\n' {
                line += 1;
            }
            pos += 1;
            continue;
        }

        // Line comment: `-- ...`
        if ch == b'-' && pos + 1 < len && bytes[pos + 1] == b'-' {
            pos += 2;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }

        // MySQL `# ...` line comment
        if ch == b'#' {
            pos += 1;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }

        // Block comment: `/* ... */` (supports PostgreSQL nested block comments)
        if ch == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
            pos += 2;
            let mut depth = 1usize;
            while pos < len && depth > 0 {
                if bytes[pos] == b'\n' {
                    line += 1;
                }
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
            continue;
        }

        // Statement terminator `;` at top level (outside compound `BEGIN ... END` blocks).
        if ch == b';' && begin_depth == 0 {
            if let Some(start) = stmt_start.take() {
                let raw = text[start..stmt_last_end].trim();
                if !raw.is_empty() {
                    spans.push(StatementWithOffsets {
                        span: SqlStatementSpan {
                            index: spans.len(),
                            sql: raw.to_owned(),
                            start_line: stmt_start_line,
                            end_line: stmt_last_line,
                        },
                        start_byte: start,
                        end_byte: pos,
                    });
                }
            }
            case_depth = 0;
            in_routine_header = false;
            prev_word_was_create_or_replace = false;
            prev_word_was_end = false;
            pos += 1;
            continue;
        }

        if stmt_start.is_none() {
            stmt_start = Some(pos);
            stmt_start_line = line;
        }

        // PostgreSQL dollar-quoted string: `$$...$$` or `$tag$...$tag$`
        if ch == b'$'
            && let Some(tag_end) = parse_dollar_tag(bytes, pos)
        {
            let tag = &bytes[pos..tag_end];
            pos = tag_end;
            while pos < len {
                if bytes[pos] == b'\n' {
                    line += 1;
                }
                if bytes[pos] == b'$'
                    && pos + tag.len() <= len
                    && &bytes[pos..pos + tag.len()] == tag
                {
                    pos += tag.len();
                    break;
                }
                pos += 1;
            }
            stmt_last_end = pos;
            stmt_last_line = line;
            prev_word_was_end = false;
            continue;
        }

        // Quoted string or identifier: `'...'`, `"..."`, `` `...` ``
        if ch == b'\'' || ch == b'"' || ch == b'`' {
            let quote = ch;
            pos += 1;
            while pos < len {
                if bytes[pos] == b'\n' {
                    line += 1;
                }
                if quote == b'\'' && allow_backslash_escapes && bytes[pos] == b'\\' && pos + 1 < len
                {
                    if bytes[pos + 1] == b'\n' {
                        line += 1;
                    }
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
            stmt_last_end = pos;
            stmt_last_line = line;
            prev_word_was_end = false;
            continue;
        }

        // SQLite / T-SQL `[bracket]` identifier
        if ch == b'[' {
            pos += 1;
            while pos < len {
                if bytes[pos] == b'\n' {
                    line += 1;
                }
                if bytes[pos] == b']' {
                    pos += 1;
                    break;
                }
                pos += 1;
            }
            stmt_last_end = pos;
            stmt_last_line = line;
            prev_word_was_end = false;
            continue;
        }

        // SQL keyword/word tracking for `BEGIN ... END` triggers/routines and `CASE ... END`.
        if ch.is_ascii_alphabetic() || ch == b'_' {
            let word_start = pos;
            pos += 1;
            while pos < len && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                pos += 1;
            }
            let word = &text[word_start..pos];
            if word.eq_ignore_ascii_case("CREATE")
                || word.eq_ignore_ascii_case("TEMP")
                || word.eq_ignore_ascii_case("TEMPORARY")
                || word.eq_ignore_ascii_case("OR")
                || word.eq_ignore_ascii_case("REPLACE")
            {
                prev_word_was_create_or_replace = true;
                prev_word_was_end = false;
            } else if prev_word_was_create_or_replace
                && (word.eq_ignore_ascii_case("TRIGGER")
                    || word.eq_ignore_ascii_case("PROCEDURE")
                    || word.eq_ignore_ascii_case("FUNCTION")
                    || word.eq_ignore_ascii_case("EVENT"))
            {
                in_routine_header = true;
                prev_word_was_create_or_replace = false;
                prev_word_was_end = false;
            } else if word.eq_ignore_ascii_case("BEGIN") {
                if !is_transaction_begin(bytes, pos, in_routine_header) {
                    begin_depth += 1;
                }
                prev_word_was_create_or_replace = false;
                prev_word_was_end = false;
            } else if word.eq_ignore_ascii_case("CASE") {
                if !prev_word_was_end {
                    case_depth += 1;
                }
                prev_word_was_create_or_replace = false;
                prev_word_was_end = false;
            } else if word.eq_ignore_ascii_case("END") {
                // `END IF` / `END LOOP` / `END WHILE` / `END REPEAT` inside routines do not close `BEGIN`.
                let next_w = peek_next_word_upper(bytes, pos);
                let is_control_end =
                    matches!(next_w.as_deref(), Some("IF" | "LOOP" | "WHILE" | "REPEAT"));
                if !is_control_end {
                    if case_depth > 0 {
                        case_depth -= 1;
                    } else {
                        begin_depth = begin_depth.saturating_sub(1);
                    }
                }
                prev_word_was_create_or_replace = false;
                prev_word_was_end = true;
            } else {
                prev_word_was_create_or_replace = false;
                prev_word_was_end = false;
            }
            stmt_last_end = pos;
            stmt_last_line = line;
            continue;
        }

        let step = text[pos..].chars().next().map_or(1, char::len_utf8);
        pos += step;
        stmt_last_end = pos;
        stmt_last_line = line;
        prev_word_was_end = false;
    }

    if let Some(start) = stmt_start {
        let raw = text[start..stmt_last_end].trim();
        if !raw.is_empty() {
            spans.push(StatementWithOffsets {
                span: SqlStatementSpan {
                    index: spans.len(),
                    sql: raw.to_owned(),
                    start_line: stmt_start_line,
                    end_line: stmt_last_line,
                },
                start_byte: start,
                end_byte: stmt_last_end,
            });
        }
    }

    spans
}
