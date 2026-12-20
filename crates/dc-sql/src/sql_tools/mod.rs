mod completion;
mod export;
mod formatter;
mod splitter;

pub use completion::complete_sql;
pub use export::{
    build_inline_update_preview, export_query_result, export_query_result_for_dialect,
    format_cell_literal_for_dialect, quote_identifier_for_dialect, wrap_query_with_pagination,
};
pub use formatter::format_sql;
pub use splitter::{split_sql_statements, split_sql_statements_for_dialect};

pub(super) const SQL_KEYWORDS: &[&str] = &[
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

pub(super) const SQL_FUNCTIONS: &[(&str, &str)] = &[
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
