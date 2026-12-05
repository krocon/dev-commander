use crate::models::{
    ColumnSchema, DatabaseSchema, ExportFormat, InlineUpdatePreview, QueryResult, SqlCellValue,
    SqlCompletionItem, SqlCompletionKind, SqlDialect, SqlStatementSpan, TableSchema,
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

const SQL_KEYWORDS: &[&str] = &[
    "SELECT",
    "DISTINCT",
    "FROM",
    "WHERE",
    "AND",
    "OR",
    "NOT",
    "IN",
    "IS",
    "NULL",
    "AS",
    "ON",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "OUTER",
    "CROSS",
    "GROUP",
    "BY",
    "HAVING",
    "ORDER",
    "ASC",
    "DESC",
    "LIMIT",
    "OFFSET",
    "INSERT",
    "INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE",
    "CREATE",
    "ALTER",
    "DROP",
    "TABLE",
    "VIEW",
    "INDEX",
    "TRIGGER",
    "IF",
    "EXISTS",
    "PRIMARY",
    "KEY",
    "FOREIGN",
    "REFERENCES",
    "UNIQUE",
    "DEFAULT",
    "CHECK",
    "AUTOINCREMENT",
    "CONSTRAINT",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "LIKE",
    "ILIKE",
    "BETWEEN",
    "UNION",
    "ALL",
    "WITH",
    "RECURSIVE",
    "RETURNING",
    "EXPLAIN",
    "PRAGMA",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "TRANSACTION",
    "CAST",
    "TRUE",
    "FALSE",
];

const SQL_FUNCTIONS: &[(&str, &str)] = &[
    ("COUNT", "COUNT(expr) -> INTEGER"),
    ("SUM", "SUM(expr) -> NUMERIC"),
    ("AVG", "AVG(expr) -> REAL"),
    ("MIN", "MIN(expr) -> ANY"),
    ("MAX", "MAX(expr) -> ANY"),
    ("COALESCE", "COALESCE(a, b, ...) -> ANY"),
    ("IFNULL", "IFNULL(a, b) -> ANY"),
    ("LOWER", "LOWER(text) -> TEXT"),
    ("UPPER", "UPPER(text) -> TEXT"),
    ("LENGTH", "LENGTH(text) -> INTEGER"),
    ("SUBSTR", "SUBSTR(text, start, len) -> TEXT"),
    ("TRIM", "TRIM(text) -> TEXT"),
    ("ROUND", "ROUND(num, digits) -> REAL"),
    ("DATETIME", "DATETIME(value) -> TEXT"),
    ("JSON_EXTRACT", "JSON_EXTRACT(json, path) -> ANY"),
];

#[derive(Debug, Clone)]
struct StatementWithOffsets {
    span: SqlStatementSpan,
    start_byte: usize,
    end_byte: usize,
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

fn parse_dollar_tag(bytes: &[u8], start: usize) -> Option<usize> {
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

fn split_sql_statements_with_offsets(text: &str, dialect: SqlDialect) -> Vec<StatementWithOffsets> {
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum SqlTokenKind {
    Word,
    Quoted,
    Comment,
    Symbol,
}

#[derive(Debug, Clone)]
struct SqlToken {
    kind: SqlTokenKind,
    text: String,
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

/// Provides schema-aware SQL completions (tables, views, columns, aliases, functions, keywords).
#[must_use]
pub fn complete_sql(
    schema: Option<&DatabaseSchema>,
    text: &str,
    cursor_offset: usize,
) -> Vec<SqlCompletionItem> {
    let safe_cursor = clamp_to_char_boundary(text, cursor_offset);
    let prefix_slice = &text[..safe_cursor];

    // Scope alias analysis to the active statement containing the cursor.
    let active_stmt = extract_active_statement(text, safe_cursor);
    let alias_map = extract_table_aliases(active_stmt, schema);

    // Extract current identifier / dotted qualifier immediately before cursor.
    let (qualifier, word_prefix) = extract_completion_target(prefix_slice);
    let prefix_lower = word_prefix.to_ascii_lowercase();

    let mut items = Vec::new();
    let mut seen: HashSet<(String, SqlCompletionKind)> = HashSet::new();

    // 1. Dot-qualified completion (`alias.col` or `table.col`).
    if let Some(qual) = qualifier {
        if let Some(db_schema) = schema {
            let qual_lower = qual.to_ascii_lowercase();
            let resolved_table_name = alias_map
                .get(&qual_lower)
                .map(String::as_str)
                .unwrap_or(qual);

            if let Some(table) = find_table_ci(db_schema, resolved_table_name) {
                for col in &table.columns {
                    if matches_prefix(&col.name, &prefix_lower) {
                        push_unique(
                            &mut items,
                            &mut seen,
                            SqlCompletionItem {
                                label: col.name.clone(),
                                kind: SqlCompletionKind::Column,
                                detail: Some(format_column_detail(&table.name, col)),
                                insert_text: None,
                            },
                        );
                    }
                }
            }
        }
        return items;
    }

    let prev_keyword = find_previous_keyword(prefix_slice, word_prefix.len());
    let in_table_context = matches!(
        prev_keyword.as_deref(),
        Some("FROM" | "JOIN" | "INTO" | "UPDATE" | "TABLE")
    );
    let in_column_context = matches!(
        prev_keyword.as_deref(),
        Some("SELECT" | "WHERE" | "ON" | "AND" | "OR" | "SET" | "BY" | "HAVING")
    );

    if in_table_context {
        if let Some(db_schema) = schema {
            push_schema_tables(db_schema, &prefix_lower, &mut items, &mut seen);
        }
        push_keywords(&prefix_lower, &mut items, &mut seen);
        return items;
    }

    if in_column_context {
        if let Some(db_schema) = schema {
            // Prioritize columns from tables referenced in this query.
            let referenced_tables: HashSet<String> = alias_map.values().cloned().collect();
            for table in &db_schema.tables {
                if referenced_tables.contains(&table.name.to_ascii_lowercase()) {
                    for col in &table.columns {
                        if matches_prefix(&col.name, &prefix_lower) {
                            push_unique(
                                &mut items,
                                &mut seen,
                                SqlCompletionItem {
                                    label: col.name.clone(),
                                    kind: SqlCompletionKind::Column,
                                    detail: Some(format_column_detail(&table.name, col)),
                                    insert_text: None,
                                },
                            );
                        }
                    }
                }
            }
            // Then include remaining columns across the schema.
            for table in &db_schema.tables {
                for col in &table.columns {
                    if matches_prefix(&col.name, &prefix_lower) {
                        push_unique(
                            &mut items,
                            &mut seen,
                            SqlCompletionItem {
                                label: col.name.clone(),
                                kind: SqlCompletionKind::Column,
                                detail: Some(format_column_detail(&table.name, col)),
                                insert_text: None,
                            },
                        );
                    }
                }
            }
            push_schema_tables(db_schema, &prefix_lower, &mut items, &mut seen);
        }
        push_functions(&prefix_lower, &mut items, &mut seen);
        push_keywords(&prefix_lower, &mut items, &mut seen);
        return items;
    }

    // General context: keywords, functions, then schema tables.
    push_keywords(&prefix_lower, &mut items, &mut seen);
    push_functions(&prefix_lower, &mut items, &mut seen);
    if let Some(db_schema) = schema {
        push_schema_tables(db_schema, &prefix_lower, &mut items, &mut seen);
    }
    items
}

/// Exports a `QueryResult` as CSV, JSON, Markdown table, or SQL `INSERT` statements (ANSI/SQLite).
#[must_use]
pub fn export_query_result(result: &QueryResult, table_name: &str, format: ExportFormat) -> String {
    export_query_result_for_dialect(result, table_name, format, SqlDialect::Sqlite)
}

/// Exports a `QueryResult` using dialect-appropriate quoting and binary literal syntax.
#[must_use]
pub fn export_query_result_for_dialect(
    result: &QueryResult,
    table_name: &str,
    format: ExportFormat,
    dialect: SqlDialect,
) -> String {
    match format {
        ExportFormat::Csv => export_csv(result),
        ExportFormat::Json => export_json(result),
        ExportFormat::Markdown => export_markdown(result),
        ExportFormat::SqlInsert => export_sql_insert_for_dialect(result, table_name, dialect),
    }
}

/// Quotes a SQL identifier according to the target dialect (backticks for MySQL, ANSI double quotes otherwise).
#[must_use]
pub fn quote_identifier_for_dialect(ident: &str, dialect: SqlDialect) -> String {
    match dialect {
        SqlDialect::Mysql => {
            let escaped = ident.replace('`', "``");
            format!("`{escaped}`")
        }
        SqlDialect::Sqlite | SqlDialect::Postgres => {
            let escaped = ident.replace('"', "\"\"");
            format!("\"{escaped}\"")
        }
    }
}

/// Formats a typed `SqlCellValue` as a SQL literal valid for `dialect`.
#[must_use]
pub fn format_cell_literal_for_dialect(cell: &SqlCellValue, dialect: SqlDialect) -> String {
    match cell {
        SqlCellValue::Null => "NULL".to_owned(),
        SqlCellValue::Integer(v) => v.to_string(),
        SqlCellValue::Float(v) => {
            if v.is_finite() {
                v.to_string()
            } else {
                "NULL".to_owned()
            }
        }
        SqlCellValue::Text(v) => {
            let escaped = match dialect {
                SqlDialect::Mysql => v.replace('\\', "\\\\").replace('\'', "''"),
                SqlDialect::Sqlite | SqlDialect::Postgres => v.replace('\'', "''"),
            };
            format!("'{escaped}'")
        }
        SqlCellValue::Blob(v) => {
            let hex = v
                .strip_prefix("0x")
                .or_else(|| v.strip_prefix("0X"))
                .unwrap_or(v);
            match dialect {
                SqlDialect::Mysql => format!("0x{hex}"),
                SqlDialect::Postgres => format!("decode('{hex}', 'hex')"),
                SqlDialect::Sqlite => format!("X'{hex}'"),
            }
        }
    }
}

/// Generates a preview of an inline cell `UPDATE` statement before execution, flagging missing primary keys.
#[must_use]
pub fn build_inline_update_preview(
    dialect: SqlDialect,
    table_name: &str,
    column_name: &str,
    new_value: &SqlCellValue,
    pk_filters: &[(String, SqlCellValue)],
) -> InlineUpdatePreview {
    let mut warnings = Vec::new();
    let quoted_table = quote_identifier_for_dialect(table_name.trim(), dialect);
    let quoted_col = quote_identifier_for_dialect(column_name.trim(), dialect);
    let value_lit = format_cell_literal_for_dialect(new_value, dialect);

    let where_clause = if pk_filters.is_empty() {
        warnings.push(
            "Table has no primary key filter — refusing unbounded UPDATE without explicit WHERE condition."
                .to_owned(),
        );
        "1 = 0 /* Add primary key condition before running */".to_owned()
    } else {
        pk_filters
            .iter()
            .map(|(col, val)| {
                let qcol = quote_identifier_for_dialect(col, dialect);
                if val.is_null() {
                    format!("{qcol} IS NULL")
                } else {
                    format!("{qcol} = {}", format_cell_literal_for_dialect(val, dialect))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    };

    InlineUpdatePreview {
        sql: format!("UPDATE {quoted_table} SET {quoted_col} = {value_lit} WHERE {where_clause};"),
        dialect,
        table_name: table_name.trim().to_owned(),
        column_name: column_name.trim().to_owned(),
        warnings,
    }
}

/// Wraps a `SELECT`/`WITH` query in a server-side pagination subquery `LIMIT (limit+1) OFFSET offset`
/// when the query does not already specify a top-level `LIMIT` or `FETCH` clause.
///
/// Returning `None` signals that the original SQL should be executed directly (e.g., DML/DDL,
/// `PRAGMA`, `EXPLAIN`, or a query that already defines its own `LIMIT`).
#[must_use]
pub fn wrap_query_with_pagination(
    sql: &str,
    _dialect: SqlDialect,
    limit: usize,
    offset: usize,
) -> Option<String> {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize_sql(trimmed);
    let first_word = tokens
        .iter()
        .find(|t| t.kind != SqlTokenKind::Comment)
        .filter(|t| t.kind == SqlTokenKind::Word)
        .map(|t| t.text.to_ascii_uppercase())?;

    if first_word != "SELECT" && first_word != "WITH" {
        return None;
    }

    // Do not wrap if there is already a top-level LIMIT / FETCH / INTO / FOR UPDATE clause.
    let mut depth = 0usize;
    for tok in &tokens {
        if tok.kind == SqlTokenKind::Symbol {
            if tok.text == "(" {
                depth += 1;
            } else if tok.text == ")" {
                depth = depth.saturating_sub(1);
            }
        } else if depth == 0 && tok.kind == SqlTokenKind::Word {
            let up = tok.text.to_ascii_uppercase();
            if matches!(up.as_str(), "LIMIT" | "FETCH" | "INTO") {
                return None;
            }
        }
    }

    let fetch_limit = limit.saturating_add(1);
    Some(format!(
        "SELECT * FROM ({trimmed}) AS __dc_page LIMIT {fetch_limit} OFFSET {offset}"
    ))
}

fn export_csv(result: &QueryResult) -> String {
    if result.columns.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, col) in result.columns.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&escape_csv_field(col));
    }
    out.push('\n');

    for row in &result.rows {
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let raw = match cell {
                SqlCellValue::Null => String::new(),
                other => other.to_display_string(),
            };
            out.push_str(&escape_csv_field(&raw));
        }
        out.push('\n');
    }
    out
}

fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_owned()
    }
}

fn export_json(result: &QueryResult) -> String {
    let mut objects = Vec::with_capacity(result.rows.len());
    for row in &result.rows {
        let mut map = serde_json::Map::with_capacity(result.columns.len());
        for (idx, col) in result.columns.iter().enumerate() {
            let val = match row.get(idx) {
                None | Some(SqlCellValue::Null) => serde_json::Value::Null,
                Some(SqlCellValue::Integer(v)) => serde_json::Value::from(*v),
                Some(SqlCellValue::Float(v)) => serde_json::Number::from_f64(*v)
                    .map_or(serde_json::Value::Null, serde_json::Value::Number),
                Some(SqlCellValue::Text(v) | SqlCellValue::Blob(v)) => {
                    serde_json::Value::String(v.clone())
                }
            };
            map.insert(col.clone(), val);
        }
        objects.push(serde_json::Value::Object(map));
    }
    serde_json::to_string_pretty(&objects).unwrap_or_else(|_| "[]".to_owned())
}

fn export_markdown(result: &QueryResult) -> String {
    if result.columns.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push('|');
    for col in &result.columns {
        let _ = write!(&mut out, " {} |", escape_markdown_cell(col));
    }
    out.push('\n');

    out.push('|');
    for _ in &result.columns {
        out.push_str(" --- |");
    }
    out.push('\n');

    for row in &result.rows {
        out.push('|');
        for idx in 0..result.columns.len() {
            let text = row
                .get(idx)
                .map_or_else(|| "NULL".to_owned(), SqlCellValue::to_display_string);
            let _ = write!(&mut out, " {} |", escape_markdown_cell(&text));
        }
        out.push('\n');
    }
    out
}

fn escape_markdown_cell(value: &str) -> String {
    value
        .replace('|', "\\|")
        .replace("\r\n", "<br>")
        .replace('\n', "<br>")
}

fn export_sql_insert_for_dialect(
    result: &QueryResult,
    table_name: &str,
    dialect: SqlDialect,
) -> String {
    if result.columns.is_empty() || result.rows.is_empty() {
        return String::new();
    }
    let safe_table = if table_name.trim().is_empty() {
        "query_result"
    } else {
        table_name.trim()
    };
    let quoted_table = quote_identifier_for_dialect(safe_table, dialect);
    let quoted_cols: Vec<String> = result
        .columns
        .iter()
        .map(|col| quote_identifier_for_dialect(col, dialect))
        .collect();
    let cols_clause = quoted_cols.join(", ");

    let mut out = String::new();
    for row in &result.rows {
        let values: Vec<String> = (0..result.columns.len())
            .map(|idx| match row.get(idx) {
                None => "NULL".to_owned(),
                Some(cell) => format_cell_literal_for_dialect(cell, dialect),
            })
            .collect();
        let _ = writeln!(
            &mut out,
            "INSERT INTO {quoted_table} ({cols_clause}) VALUES ({});",
            values.join(", ")
        );
    }
    out
}

fn tokenize_sql(sql: &str) -> Vec<SqlToken> {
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

fn is_sql_keyword(word: &str) -> bool {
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

fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut idx = offset.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn extract_active_statement(text: &str, cursor_offset: usize) -> &str {
    let clamped = clamp_to_char_boundary(text, cursor_offset);
    let spans = split_sql_statements_with_offsets(text, SqlDialect::Postgres);
    if spans.is_empty() {
        return text;
    }
    for item in &spans {
        if clamped >= item.start_byte && clamped <= item.end_byte {
            return &text[item.start_byte..item.end_byte];
        }
    }
    // Cursor sits on whitespace between statements: choose the statement immediately preceding it
    // if cursor is right after it, otherwise the next statement.
    let mut best = &spans[0];
    for item in &spans {
        if item.start_byte <= clamped {
            best = item;
        }
    }
    &text[best.start_byte..best.end_byte]
}

fn extract_table_aliases(
    statement: &str,
    schema: Option<&DatabaseSchema>,
) -> HashMap<String, String> {
    let tokens = tokenize_sql(statement);
    let mut aliases = HashMap::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let is_from_or_join = tokens[i].kind == SqlTokenKind::Word
            && (tokens[i].text.eq_ignore_ascii_case("FROM")
                || tokens[i].text.eq_ignore_ascii_case("JOIN"));
        if !is_from_or_join {
            i += 1;
            continue;
        }
        let Some(table_tok) = tokens.get(i + 1) else {
            break;
        };
        if !matches!(table_tok.kind, SqlTokenKind::Word | SqlTokenKind::Quoted) {
            i += 1;
            continue;
        }
        let raw_table = strip_quotes(&table_tok.text);
        let canonical_table = schema
            .and_then(|s| find_table_ci(s, raw_table))
            .map_or_else(
                || raw_table.to_ascii_lowercase(),
                |t| t.name.to_ascii_lowercase(),
            );

        aliases.insert(canonical_table.clone(), canonical_table.clone());

        let mut alias_idx = i + 2;
        if let Some(maybe_as) = tokens.get(alias_idx)
            && maybe_as.kind == SqlTokenKind::Word
            && maybe_as.text.eq_ignore_ascii_case("AS")
        {
            alias_idx += 1;
        }
        if let Some(alias_tok) = tokens.get(alias_idx)
            && matches!(alias_tok.kind, SqlTokenKind::Word | SqlTokenKind::Quoted)
            && !is_sql_keyword(&alias_tok.text)
        {
            let alias_name = strip_quotes(&alias_tok.text).to_ascii_lowercase();
            aliases.insert(alias_name, canonical_table);
            i = alias_idx + 1;
            continue;
        }
        i += 2;
    }

    aliases
}

fn extract_completion_target(prefix: &str) -> (Option<&str>, &str) {
    let bytes = prefix.as_bytes();
    let mut word_start = bytes.len();
    while word_start > 0
        && (bytes[word_start - 1].is_ascii_alphanumeric() || bytes[word_start - 1] == b'_')
    {
        word_start -= 1;
    }
    let word = &prefix[word_start..];

    if word_start > 0 && bytes[word_start - 1] == b'.' {
        let dot_pos = word_start - 1;
        let mut qual_start = dot_pos;
        while qual_start > 0
            && (bytes[qual_start - 1].is_ascii_alphanumeric() || bytes[qual_start - 1] == b'_')
        {
            qual_start -= 1;
        }
        if qual_start < dot_pos {
            return (Some(&prefix[qual_start..dot_pos]), word);
        }
    }

    (None, word)
}

fn find_previous_keyword(prefix: &str, current_word_len: usize) -> Option<String> {
    let before_word = &prefix[..prefix.len().saturating_sub(current_word_len)];
    let tokens = tokenize_sql(before_word);
    for tok in tokens.iter().rev() {
        if tok.kind == SqlTokenKind::Word && is_sql_keyword(&tok.text) {
            return Some(tok.text.to_ascii_uppercase());
        }
        if tok.kind == SqlTokenKind::Symbol && tok.text == ";" {
            return None;
        }
    }
    None
}

fn find_table_ci<'a>(schema: &'a DatabaseSchema, name: &str) -> Option<&'a TableSchema> {
    schema
        .tables
        .iter()
        .find(|table| table.name.eq_ignore_ascii_case(name))
}

fn strip_quotes(text: &str) -> &str {
    text.trim_matches(|ch| ch == '"' || ch == '`' || ch == '\'')
}

fn matches_prefix(candidate: &str, prefix_lower: &str) -> bool {
    prefix_lower.is_empty() || candidate.to_ascii_lowercase().starts_with(prefix_lower)
}

fn format_column_detail(table_name: &str, col: &ColumnSchema) -> String {
    let mut tags = Vec::new();
    if col.is_primary_key {
        tags.push("PK");
    }
    if col.is_foreign_key {
        tags.push("FK");
    }
    if !col.nullable {
        tags.push("NOT NULL");
    }
    if tags.is_empty() {
        format!("{table_name}.{} ({})", col.name, col.data_type)
    } else {
        format!(
            "{table_name}.{} ({}, {})",
            col.name,
            col.data_type,
            tags.join(" ")
        )
    }
}

fn push_unique(
    items: &mut Vec<SqlCompletionItem>,
    seen: &mut HashSet<(String, SqlCompletionKind)>,
    item: SqlCompletionItem,
) {
    let key = (item.label.to_ascii_lowercase(), item.kind);
    if seen.insert(key) {
        items.push(item);
    }
}

fn push_schema_tables(
    schema: &DatabaseSchema,
    prefix_lower: &str,
    items: &mut Vec<SqlCompletionItem>,
    seen: &mut HashSet<(String, SqlCompletionKind)>,
) {
    for table in &schema.tables {
        if matches_prefix(&table.name, prefix_lower) {
            let kind = if table.kind.eq_ignore_ascii_case("view") {
                SqlCompletionKind::View
            } else {
                SqlCompletionKind::Table
            };
            push_unique(
                items,
                seen,
                SqlCompletionItem {
                    label: table.name.clone(),
                    kind,
                    detail: Some(format!("{} ({} cols)", table.kind, table.columns.len())),
                    insert_text: None,
                },
            );
        }
    }
}

fn push_functions(
    prefix_lower: &str,
    items: &mut Vec<SqlCompletionItem>,
    seen: &mut HashSet<(String, SqlCompletionKind)>,
) {
    for &(name, sig) in SQL_FUNCTIONS {
        if matches_prefix(name, prefix_lower) {
            push_unique(
                items,
                seen,
                SqlCompletionItem {
                    label: name.to_owned(),
                    kind: SqlCompletionKind::Function,
                    detail: Some(sig.to_owned()),
                    insert_text: Some(format!("{name}()")),
                },
            );
        }
    }
}

fn push_keywords(
    prefix_lower: &str,
    items: &mut Vec<SqlCompletionItem>,
    seen: &mut HashSet<(String, SqlCompletionKind)>,
) {
    for &kw in SQL_KEYWORDS {
        if matches_prefix(kw, prefix_lower) {
            push_unique(
                items,
                seen,
                SqlCompletionItem {
                    label: kw.to_owned(),
                    kind: SqlCompletionKind::Keyword,
                    detail: Some("SQL keyword".to_owned()),
                    insert_text: None,
                },
            );
        }
    }
}

#[cfg(test)]
mod p0_panic_regression_tests {
    use super::*;

    #[test]
    fn tokenize_and_format_sql_handles_multibyte_utf8_without_panicking() {
        let formatted = format_sql("SELECT \u{20AC}, 'caf\u{00E9}' FROM prices WHERE price >= 10");
        assert!(formatted.contains('\u{20AC}'));
        assert!(formatted.contains(">="));
    }
}
