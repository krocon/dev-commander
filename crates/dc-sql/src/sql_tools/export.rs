use super::formatter::{SqlTokenKind, tokenize_sql};
use crate::models::{ExportFormat, InlineUpdatePreview, QueryResult, SqlCellValue, SqlDialect};
use std::fmt::Write as _;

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
