use super::formatter::{SqlTokenKind, is_sql_keyword, tokenize_sql};
use super::splitter::split_sql_statements_with_offsets;
use super::{SQL_FUNCTIONS, SQL_KEYWORDS};
use crate::models::{
    ColumnSchema, DatabaseSchema, SqlCompletionItem, SqlCompletionKind, SqlDialect, TableSchema,
};
use std::collections::{HashMap, HashSet};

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
