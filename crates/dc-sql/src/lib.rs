//! SQL & Database Studio engine (`crates/dc-sql`).
//!
//! Tauri-free Rust database engine providing native SQLite execution, schema introspection,
//! zero-secret connection metadata persistence, SQL statement splitting/formatting/completion,
//! and multi-format query result export (CSV, JSON, Markdown, SQL `INSERT`).

pub mod engine;
pub mod models;
pub mod sql_tools;

pub use engine::{
    CONNECTIONS_FILE_NAME, DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, SqliteEngine,
    connections_file_path, load_connections, remove_connection, save_connections,
    upsert_connection,
};
pub use models::{
    ColumnSchema, ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExportFormat,
    IndexSchema, QueryResult, SqlCellValue, SqlCompletionItem, SqlCompletionKind, SqlDialect,
    SqlStatementSpan, TableSchema,
};
pub use sql_tools::{complete_sql, export_query_result, format_sql, split_sql_statements};

#[cfg(test)]
mod tests {
    use super::*;
    use dc_core::DcErrorCode;
    use tempfile::TempDir;

    fn seed_sample_db(engine: &SqliteEngine) {
        engine
            .execute_batch(
                "CREATE TABLE projects (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    language TEXT NOT NULL DEFAULT 'rust',
                    score REAL,
                    raw_hash BLOB
                );
                CREATE TABLE builds (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL,
                    branch TEXT NOT NULL,
                    notes TEXT,
                    duration_ms INTEGER NOT NULL,
                    FOREIGN KEY (project_id) REFERENCES projects(id)
                );
                CREATE INDEX idx_builds_project_branch ON builds(project_id, branch);
                CREATE VIEW v_project_builds AS
                    SELECT p.name AS project_name, b.branch, b.duration_ms
                    FROM projects p
                    JOIN builds b ON b.project_id = p.id;
                INSERT INTO projects (name, language, score, raw_hash) VALUES
                    ('dev-commander', 'rust', 99.5, X'CAFEBABE'),
                    ('gui-table', 'typescript', 95.25, NULL),
                    ('sql-studio', 'sql', NULL, X'0102');
                INSERT INTO builds (project_id, branch, notes, duration_ms) VALUES
                    (1, 'main', 'All green', 1240),
                    (1, 'feat/sql', NULL, 980),
                    (2, 'main', 'Release, \"v22\"', 2100),
                    (3, 'dev', 'Line1\nLine2 | pipe', 640);",
            )
            .expect("seed sample db");
    }

    #[test]
    fn sqlite_in_memory_introspects_tables_views_pk_fk_and_indexes() {
        let engine = SqliteEngine::open_in_memory().expect("open in-memory");
        seed_sample_db(&engine);

        let test_res = engine.test_connection().expect("test connection");
        assert!(test_res.ok);
        assert_eq!(test_res.dialect, SqlDialect::Sqlite);
        assert!(test_res.server_version.is_some());

        let schema = engine
            .introspect_schema("mem-1")
            .expect("introspect schema");
        assert_eq!(schema.connection_id, "mem-1");

        let names: Vec<(&str, &str)> = schema
            .tables
            .iter()
            .map(|t| (t.name.as_str(), t.kind.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("builds", "table"),
                ("projects", "table"),
                ("v_project_builds", "view"),
            ]
        );

        let projects = schema
            .tables
            .iter()
            .find(|t| t.name == "projects")
            .expect("projects table");
        let id_col = projects
            .columns
            .iter()
            .find(|c| c.name == "id")
            .expect("id col");
        assert!(id_col.is_primary_key);
        assert!(!id_col.is_foreign_key);

        let lang_col = projects
            .columns
            .iter()
            .find(|c| c.name == "language")
            .expect("language col");
        assert!(!lang_col.nullable);
        assert_eq!(lang_col.default_value.as_deref(), Some("'rust'"));

        let builds = schema
            .tables
            .iter()
            .find(|t| t.name == "builds")
            .expect("builds table");
        let fk_col = builds
            .columns
            .iter()
            .find(|c| c.name == "project_id")
            .expect("project_id col");
        assert!(fk_col.is_foreign_key);
        assert!(!fk_col.is_primary_key);

        let idx = builds
            .indexes
            .iter()
            .find(|i| i.name == "idx_builds_project_branch")
            .expect("builds index");
        assert!(!idx.unique);
        assert_eq!(idx.columns, vec!["project_id", "branch"]);

        let view = schema
            .tables
            .iter()
            .find(|t| t.name == "v_project_builds")
            .expect("view");
        assert_eq!(view.kind, "view");
        assert_eq!(view.columns.len(), 3);
    }

    #[test]
    fn sqlite_file_backed_db_persists_queries_dml_and_pagination() {
        let dir = TempDir::new().expect("temp dir");
        let db_path = dir.path().join("workspace.sqlite");

        {
            let engine = SqliteEngine::open_file(&db_path).expect("open file db");
            seed_sample_db(&engine);

            let inserted = engine
                .execute_query(
                    "INSERT INTO projects (name, language, score) VALUES ('extra-app', 'go', 88.0)",
                    None,
                    None,
                )
                .expect("insert project");
            assert_eq!(inserted.affected_rows, 1);
            assert!(inserted.rows.is_empty());

            let updated = engine
                .execute_query(
                    "UPDATE projects SET score = 91.25 WHERE name = 'extra-app'",
                    None,
                    None,
                )
                .expect("update project");
            assert_eq!(updated.affected_rows, 1);
        }

        // Re-open file DB via ConnectionConfig to verify durability and pagination.
        let cfg = ConnectionConfig {
            id: "sqlite-file".to_owned(),
            name: "Workspace SQLite".to_owned(),
            dialect: SqlDialect::Sqlite,
            path_or_host: db_path.to_string_lossy().into_owned(),
            port: None,
            database: None,
            username: None,
            credential_key: None,
        };
        let reopened = SqliteEngine::open_config(&cfg).expect("reopen config");
        let page1 = reopened
            .execute_query(
                "SELECT id, name, score, raw_hash FROM projects ORDER BY id ASC",
                Some(2),
                Some(0),
            )
            .expect("query page 1");
        assert_eq!(page1.columns, vec!["id", "name", "score", "raw_hash"]);
        assert_eq!(page1.total_rows_returned, 2);
        assert!(page1.truncated);
        assert_eq!(
            page1.rows[0][1],
            SqlCellValue::Text("dev-commander".to_owned())
        );
        assert_eq!(page1.rows[0][2], SqlCellValue::Float(99.5));
        assert_eq!(
            page1.rows[0][3],
            SqlCellValue::Blob("0xcafebabe".to_owned())
        );
        assert_eq!(page1.rows[1][3], SqlCellValue::Null);

        let page2 = reopened
            .execute_query(
                "SELECT name, score FROM projects ORDER BY id ASC",
                Some(2),
                Some(2),
            )
            .expect("query page 2");
        assert_eq!(page2.total_rows_returned, 2);
        assert!(!page2.truncated);
        assert_eq!(page2.rows[1][0], SqlCellValue::Text("extra-app".to_owned()));
        assert_eq!(page2.rows[1][1], SqlCellValue::Float(91.25));
    }

    #[test]
    fn maps_sql_errors_cleanly_without_panics() {
        let engine = SqliteEngine::open_in_memory().expect("open in-memory");

        let empty_err = engine
            .execute_query("   ", None, None)
            .expect_err("empty sql");
        assert_eq!(empty_err.code, DcErrorCode::InvalidInput);

        let syntax_err = engine
            .execute_query("SELEC * FORM missing_table", None, None)
            .expect_err("syntax error");
        assert_eq!(syntax_err.code, DcErrorCode::InvalidInput);

        let pg_cfg = ConnectionConfig {
            id: "pg-1".to_owned(),
            name: "Analytics PG".to_owned(),
            dialect: SqlDialect::Postgres,
            path_or_host: "localhost".to_owned(),
            port: Some(5432),
            database: Some("analytics".to_owned()),
            username: Some("dev".to_owned()),
            credential_key: Some("keychain:dc-pg-1".to_owned()),
        };
        let pg_test = SqliteEngine::test_config(&pg_cfg).expect("test pg config");
        assert!(!pg_test.ok);
        assert_eq!(pg_test.dialect, SqlDialect::Postgres);
    }

    #[test]
    fn persists_connections_atomically_without_plaintext_secrets() {
        let dir = TempDir::new().expect("temp dir");
        let sqlite_conn = ConnectionConfig {
            id: "local-sqlite".to_owned(),
            name: "Local SQLite".to_owned(),
            dialect: SqlDialect::Sqlite,
            path_or_host: ":memory:".to_owned(),
            port: None,
            database: None,
            username: None,
            credential_key: None,
        };
        let pg_conn = ConnectionConfig {
            id: "prod-ro".to_owned(),
            name: "Read Replica".to_owned(),
            dialect: SqlDialect::Postgres,
            path_or_host: "db.internal".to_owned(),
            port: Some(5432),
            database: Some("metrics".to_owned()),
            username: Some("readonly".to_owned()),
            credential_key: Some("keychain:prod-ro".to_owned()),
        };

        let after_add = upsert_connection(dir.path(), sqlite_conn.clone()).expect("upsert 1");
        assert_eq!(after_add.len(), 1);

        let after_second = upsert_connection(dir.path(), pg_conn).expect("upsert 2");
        assert_eq!(after_second.len(), 2);

        let raw_json = std::fs::read_to_string(connections_file_path(dir.path()))
            .expect("read connections.json");
        assert!(raw_json.contains("\"credentialKey\": \"keychain:prod-ro\""));
        assert!(!raw_json.contains("password"));

        let loaded = load_connections(dir.path()).expect("load connections");
        assert_eq!(loaded.len(), 2);

        let after_remove = remove_connection(dir.path(), "prod-ro").expect("remove conn");
        assert_eq!(after_remove, vec![sqlite_conn]);
    }

    #[test]
    fn splits_sql_statements_with_exact_lines_quotes_and_comments() {
        let script = "\
-- Header comment
SELECT 'hello; world' AS greeting;

/* Multi-line
   block comment */
SELECT id, name
FROM projects
WHERE name != 'a;b';
-- Trailing comment only
";
        let spans = split_sql_statements(script);
        assert_eq!(spans.len(), 2);

        assert_eq!(spans[0].index, 0);
        assert_eq!(spans[0].start_line, 2);
        assert_eq!(spans[0].end_line, 2);
        assert_eq!(spans[0].sql, "SELECT 'hello; world' AS greeting");

        assert_eq!(spans[1].index, 1);
        assert_eq!(spans[1].start_line, 6);
        assert_eq!(spans[1].end_line, 8);
        assert_eq!(
            spans[1].sql,
            "SELECT id, name\nFROM projects\nWHERE name != 'a;b'"
        );
    }

    #[test]
    fn formats_sql_keywords_and_clauses_while_preserving_literals() {
        let input = "select p.id, p.name from projects p inner join builds b on b.project_id = p.id where p.language = 'rust from where' and b.duration_ms > 500 order by b.duration_ms desc limit 10;";
        let formatted = format_sql(input);

        assert!(formatted.starts_with(
            "SELECT p.id, p.name\nFROM projects p\nINNER JOIN builds b ON b.project_id = p.id"
        ));
        assert!(
            formatted.contains("\nWHERE p.language = 'rust from where'\n  AND b.duration_ms > 500")
        );
        assert!(formatted.contains("\nORDER BY b.duration_ms DESC\nLIMIT 10;"));
    }

    #[test]
    fn completes_sql_with_schema_aliases_and_utf8_safety() {
        let engine = SqliteEngine::open_in_memory().expect("open in-memory");
        seed_sample_db(&engine);
        let schema = engine
            .introspect_schema("mem-1")
            .expect("introspect schema");

        // 1. Table completion after FROM.
        let sql_from = "SELECT * FROM pr";
        let from_items = complete_sql(Some(&schema), sql_from, sql_from.len());
        assert!(
            from_items
                .iter()
                .any(|item| item.label == "projects" && item.kind == SqlCompletionKind::Table)
        );

        // 2. Alias dot-completion (`p.la` -> `language`).
        let sql_alias = "SELECT p.la FROM projects p JOIN builds b ON b.project_id = p.id";
        let cursor_alias = "SELECT p.la".len();
        let alias_items = complete_sql(Some(&schema), sql_alias, cursor_alias);
        assert_eq!(alias_items.len(), 1);
        assert_eq!(alias_items[0].label, "language");
        assert_eq!(alias_items[0].kind, SqlCompletionKind::Column);

        // 3. UTF-8 multi-byte safety (cursor mid-character should never panic).
        let utf8_sql = "SELECT 'ümlaut', * FROM ";
        let mid_char = "SELECT '".len() + 1;
        let _safe = complete_sql(Some(&schema), utf8_sql, mid_char);
    }

    #[test]
    fn exports_query_results_as_csv_json_markdown_and_sql_insert() {
        let engine = SqliteEngine::open_in_memory().expect("open in-memory");
        seed_sample_db(&engine);

        let result = engine
            .execute_query(
                "SELECT id, branch, notes, duration_ms FROM builds ORDER BY id ASC",
                None,
                None,
            )
            .expect("select builds");

        // CSV
        let csv = export_query_result(&result, "builds", ExportFormat::Csv);
        assert!(csv.starts_with("id,branch,notes,duration_ms\n"));
        assert!(csv.contains("1,main,All green,1240\n"));
        assert!(csv.contains("2,feat/sql,,980\n"));
        assert!(csv.contains("3,main,\"Release, \"\"v22\"\"\",2100\n"));

        // JSON
        let json_str = export_query_result(&result, "builds", ExportFormat::Json);
        let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid json");
        let arr = parsed.as_array().expect("json array");
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[1]["notes"], serde_json::Value::Null);
        assert_eq!(arr[0]["duration_ms"], serde_json::json!(1240));

        // Markdown
        let md = export_query_result(&result, "builds", ExportFormat::Markdown);
        assert!(md.contains("| id | branch | notes | duration_ms |\n"));
        assert!(md.contains("| --- | --- | --- | --- |\n"));
        assert!(md.contains("| 2 | feat/sql | NULL | 980 |\n"));
        assert!(md.contains("Line1<br>Line2 \\| pipe"));

        // SQL INSERT
        let sql_ins = export_query_result(&result, "builds", ExportFormat::SqlInsert);
        assert!(sql_ins.contains(
            "INSERT INTO \"builds\" (\"id\", \"branch\", \"notes\", \"duration_ms\") VALUES (2, 'feat/sql', NULL, 980);"
        ));

        // Single-quote escaping and blob literal in SQL INSERT
        let proj_res = engine
            .execute_query(
                "SELECT name, raw_hash FROM projects WHERE name = 'dev-commander'",
                None,
                None,
            )
            .expect("select project");
        let proj_ins = export_query_result(&proj_res, "projects", ExportFormat::SqlInsert);
        assert!(proj_ins.contains("VALUES ('dev-commander', X'cafebabe');"));
    }

    #[test]
    fn serializes_models_to_camel_case_json_for_ipc() {
        let cell_null = serde_json::to_value(SqlCellValue::Null).expect("serialize null");
        assert_eq!(cell_null, serde_json::json!({ "type": "null" }));

        let cell_int = serde_json::to_value(SqlCellValue::Integer(42)).expect("serialize int");
        assert_eq!(
            cell_int,
            serde_json::json!({ "type": "integer", "value": 42 })
        );

        let result = QueryResult {
            columns: vec!["id".to_owned(), "label".to_owned()],
            rows: vec![vec![SqlCellValue::Integer(1), SqlCellValue::Null]],
            total_rows_returned: 1,
            truncated: false,
            elapsed_ms: 3,
            affected_rows: 0,
        };
        let json = serde_json::to_string(&result).expect("serialize QueryResult");
        assert!(json.contains("\"totalRowsReturned\":1"));
        assert!(json.contains("\"elapsedMs\":3"));
        assert!(json.contains("\"affectedRows\":0"));
    }
}
