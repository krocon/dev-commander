//! SQL & Database Studio engine (`crates/dc-sql`).
//!
//! Tauri-free Rust database engine providing native SQLite execution, schema introspection,
//! zero-secret connection metadata persistence, SQL statement splitting/formatting/completion,
//! and multi-format query result export (CSV, JSON, Markdown, SQL `INSERT`).

pub mod drivers;
pub mod engine;
pub mod models;
pub mod sql_tools;

pub use drivers::{
    SqlCancelHandle, build_mysql_connect_options, build_pg_connect_options, execute_sql_query,
    explain_sql_query, introspect_sql_schema, resolve_connection_secret, test_sql_connection,
};
pub use engine::{
    CONNECTIONS_FILE_NAME, DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, SqliteEngine,
    check_connection_security_warnings, connections_file_path, load_connections, remove_connection,
    save_connections, upsert_connection,
};
pub use models::{
    ColumnSchema, ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExplainPlanResult,
    ExportFormat, IndexSchema, InlineUpdatePreview, QueryResult, SqlCellValue, SqlCompletionItem,
    SqlCompletionKind, SqlDialect, SqlQueryOptions, SqlSslMode, SqlStatementSpan, TableSchema,
};
pub use sql_tools::{
    build_inline_update_preview, complete_sql, export_query_result,
    export_query_result_for_dialect, format_cell_literal_for_dialect, format_sql,
    quote_identifier_for_dialect, split_sql_statements, split_sql_statements_for_dialect,
    wrap_query_with_pagination,
};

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
            ssl_mode: SqlSslMode::Prefer,
            read_only: false,
            query_timeout_ms: None,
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
            path_or_host: "127.0.0.1".to_owned(),
            port: Some(1),
            database: Some("analytics".to_owned()),
            username: Some("dev".to_owned()),
            credential_key: Some("keychain:dc-pg-1".to_owned()),
            ssl_mode: SqlSslMode::Disable,
            read_only: false,
            query_timeout_ms: Some(1_000),
        };
        let pg_test = SqliteEngine::test_config(&pg_cfg).expect("test pg config");
        assert!(!pg_test.ok);
        assert_eq!(pg_test.dialect, SqlDialect::Postgres);
        assert!(
            !pg_test.message.contains("remote driver runtime not active"),
            "must use live postgres driver instead of offline stub: {}",
            pg_test.message
        );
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
            ssl_mode: SqlSslMode::Prefer,
            read_only: false,
            query_timeout_ms: None,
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
            ssl_mode: SqlSslMode::Require,
            read_only: true,
            query_timeout_ms: Some(15_000),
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

    #[test]
    fn splits_dialect_constructs_dollar_quotes_mysql_comments_brackets_and_triggers() {
        // 1. PostgreSQL dollar quotes with semicolons inside
        let pg_script = "CREATE FUNCTION greet() RETURNS text AS $body$\nBEGIN\n  RETURN 'hi; there';\nEND;\n$body$ LANGUAGE plpgsql;\nSELECT greet();";
        let pg_spans = split_sql_statements_for_dialect(pg_script, SqlDialect::Postgres);
        assert_eq!(pg_spans.len(), 2);
        assert!(pg_spans[0].sql.contains("$body$"));
        assert_eq!(pg_spans[1].sql, "SELECT greet()");

        // 2. MySQL `#` comments and `\'` escapes
        let mysql_script = "# comment with ; semicolon\nSELECT 'it\\'s; fine' AS msg;\nSELECT 2;";
        let mysql_spans = split_sql_statements_for_dialect(mysql_script, SqlDialect::Mysql);
        assert_eq!(mysql_spans.len(), 2);
        assert_eq!(mysql_spans[0].sql, "SELECT 'it\\'s; fine' AS msg");
        assert_eq!(mysql_spans[1].sql, "SELECT 2");

        // 3. SQLite `[bracket]` identifier containing `;` and `BEGIN ... END` trigger with `CASE ... END`
        let sqlite_script = "\
CREATE TRIGGER audit_proj AFTER INSERT ON [proj;table]
BEGIN
  INSERT INTO logs(msg) VALUES (CASE WHEN NEW.id > 0 THEN 'ok;1' ELSE 'no' END);
  UPDATE counters SET n = n + 1;
END;
SELECT * FROM [proj;table];";
        let sqlite_spans = split_sql_statements_for_dialect(sqlite_script, SqlDialect::Sqlite);
        assert_eq!(sqlite_spans.len(), 2);
        assert!(sqlite_spans[0].sql.starts_with("CREATE TRIGGER audit_proj"));
        assert!(sqlite_spans[0].sql.ends_with("END"));
        assert_eq!(sqlite_spans[1].sql, "SELECT * FROM [proj;table]");

        // 4. Standalone `BEGIN TRANSACTION;` must NOT merge into following statements.
        let tx_script = "BEGIN TRANSACTION; INSERT INTO t VALUES (1); COMMIT;";
        let tx_spans = split_sql_statements_for_dialect(tx_script, SqlDialect::Sqlite);
        assert_eq!(tx_spans.len(), 3);
    }

    #[test]
    fn complete_sql_active_statement_ignores_semicolons_inside_strings_and_comments() {
        let engine = SqliteEngine::open_in_memory().expect("open in-memory");
        seed_sample_db(&engine);
        let schema = engine.introspect_schema("mem-1").expect("schema");

        let sql = "SELECT 'semi;colon', p.la FROM projects p WHERE p.name = 'a;b'";
        let cursor = "SELECT 'semi;colon', p.la".len();
        let items = complete_sql(Some(&schema), sql, cursor);
        assert!(
            items.iter().any(|it| it.label == "language"),
            "alias completion must resolve `projects p` even when string literal contains `;`"
        );
    }

    #[test]
    fn exports_sql_insert_with_dialect_specific_quoting_and_blob_syntax() {
        let result = QueryResult {
            columns: vec!["id".to_owned(), "raw_hash".to_owned()],
            rows: vec![vec![
                SqlCellValue::Integer(7),
                SqlCellValue::Blob("0xdeadbeef".to_owned()),
            ]],
            total_rows_returned: 1,
            truncated: false,
            elapsed_ms: 1,
            affected_rows: 0,
        };

        let mysql = export_query_result_for_dialect(
            &result,
            "projects",
            ExportFormat::SqlInsert,
            SqlDialect::Mysql,
        );
        assert!(
            mysql.contains("INSERT INTO `projects` (`id`, `raw_hash`) VALUES (7, 0xdeadbeef);")
        );

        let pg = export_query_result_for_dialect(
            &result,
            "projects",
            ExportFormat::SqlInsert,
            SqlDialect::Postgres,
        );
        assert!(pg.contains(
            "INSERT INTO \"projects\" (\"id\", \"raw_hash\") VALUES (7, decode('deadbeef', 'hex'));"
        ));

        let preview = build_inline_update_preview(
            SqlDialect::Mysql,
            "projects",
            "name",
            &SqlCellValue::Text("new-name".to_owned()),
            &[("id".to_owned(), SqlCellValue::Integer(7))],
        );
        assert_eq!(
            preview.sql,
            "UPDATE `projects` SET `name` = 'new-name' WHERE `id` = 7;"
        );
        assert!(preview.warnings.is_empty());

        let unsafe_preview = build_inline_update_preview(
            SqlDialect::Postgres,
            "projects",
            "name",
            &SqlCellValue::Text("x".to_owned()),
            &[],
        );
        assert!(!unsafe_preview.warnings.is_empty());
        assert!(unsafe_preview.sql.contains("1 = 0"));
    }

    #[test]
    fn warns_about_plaintext_secrets_in_connection_config() {
        let bad_uri = ConnectionConfig {
            id: "c1".to_owned(),
            name: "Bad".to_owned(),
            dialect: SqlDialect::Postgres,
            path_or_host: "postgres://admin:supersecret@db.local:5432/app".to_owned(),
            port: None,
            database: None,
            username: None,
            credential_key: Some("pass:rawsecret".to_owned()),
            ssl_mode: SqlSslMode::Require,
            read_only: false,
            query_timeout_ms: None,
        };
        let warnings = check_connection_security_warnings(&bad_uri);
        assert!(warnings.len() >= 2);
    }

    #[tokio::test]
    async fn cancels_runaway_sqlite_recursive_cte_and_enforces_read_only_and_explain() {
        let dir = TempDir::new().expect("temp dir");
        let db_path = dir.path().join("wave4.sqlite");
        {
            let engine = SqliteEngine::open_file(&db_path).expect("create db");
            seed_sample_db(&engine);
        }

        // 1. Read-only mode blocks INSERT
        let ro_cfg = ConnectionConfig {
            id: "ro-1".to_owned(),
            name: "RO SQLite".to_owned(),
            dialect: SqlDialect::Sqlite,
            path_or_host: db_path.to_string_lossy().into_owned(),
            port: None,
            database: None,
            username: None,
            credential_key: None,
            ssl_mode: SqlSslMode::Disable,
            read_only: true,
            query_timeout_ms: None,
        };
        let write_err = execute_sql_query(
            &ro_cfg,
            "INSERT INTO projects (name, language) VALUES ('blocked', 'rust')",
            &SqlQueryOptions::default(),
            SqlCancelHandle::new(),
        )
        .await
        .expect_err("read-only must block writes");
        assert!(matches!(
            write_err.code,
            DcErrorCode::PermissionDenied | DcErrorCode::InvalidInput
        ));

        // 2. Multi-statement execution + server-side pagination
        let rw_cfg = ConnectionConfig {
            read_only: false,
            ..ro_cfg.clone()
        };
        let multi = execute_sql_query(
            &rw_cfg,
            "INSERT INTO projects (name, language) VALUES ('delta', 'go'); SELECT name FROM projects ORDER BY id ASC;",
            &SqlQueryOptions {
                limit: Some(2),
                offset: Some(2),
                timeout_ms: Some(5_000),
                read_only: false,
            },
            SqlCancelHandle::new(),
        )
        .await
        .expect("multi statement");
        assert_eq!(multi.affected_rows, 1);
        assert_eq!(multi.total_rows_returned, 2);
        assert_eq!(multi.rows[1][0], SqlCellValue::Text("delta".to_owned()));

        // 3. EXPLAIN QUERY PLAN
        let plan = explain_sql_query(
            &rw_cfg,
            "SELECT * FROM builds WHERE project_id = 1",
            SqlCancelHandle::new(),
        )
        .await
        .expect("explain query plan");
        assert_eq!(plan.dialect, SqlDialect::Sqlite);
        assert!(!plan.plan_lines.is_empty());

        // 4. Query cancellation via timeout interrupts runaway recursive CTE cleanly
        let cancel_err = execute_sql_query(
            &rw_cfg,
            "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM cnt) SELECT SUM(x) FROM cnt",
            &SqlQueryOptions {
                limit: Some(10),
                offset: Some(0),
                timeout_ms: Some(80),
                read_only: true,
            },
            SqlCancelHandle::new(),
        )
        .await
        .expect_err("runaway CTE must be interrupted");
        assert_eq!(cancel_err.code, DcErrorCode::Cancelled);
    }

    #[tokio::test]
    async fn live_postgres_and_mysql_drivers_attempt_real_network_connection_not_stub() {
        let pg_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind pg mock port");
        let pg_port = pg_listener.local_addr().expect("pg addr").port();
        let pg_task = tokio::spawn(async move {
            if let Ok((stream, _)) = pg_listener.accept().await {
                drop(stream);
            }
        });

        let pg_cfg = ConnectionConfig {
            id: "pg-live".to_owned(),
            name: "Local PG".to_owned(),
            dialect: SqlDialect::Postgres,
            path_or_host: "127.0.0.1".to_owned(),
            port: Some(pg_port),
            database: Some("postgres".to_owned()),
            username: Some("postgres".to_owned()),
            credential_key: None,
            ssl_mode: SqlSslMode::Disable,
            read_only: false,
            query_timeout_ms: Some(2_000),
        };
        let pg_res = test_sql_connection(&pg_cfg).await.expect("pg test result");
        assert!(!pg_res.ok);
        assert!(pg_res.message.contains("PostgreSQL connection failed"));
        let _ = pg_task.await;

        let mysql_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mysql mock port");
        let mysql_port = mysql_listener.local_addr().expect("mysql addr").port();
        let mysql_task = tokio::spawn(async move {
            if let Ok((stream, _)) = mysql_listener.accept().await {
                drop(stream);
            }
        });

        let mysql_cfg = ConnectionConfig {
            id: "mysql-live".to_owned(),
            name: "Local MySQL".to_owned(),
            dialect: SqlDialect::Mysql,
            path_or_host: "127.0.0.1".to_owned(),
            port: Some(mysql_port),
            database: Some("app".to_owned()),
            username: Some("root".to_owned()),
            credential_key: None,
            ssl_mode: SqlSslMode::Disable,
            read_only: false,
            query_timeout_ms: Some(2_000),
        };
        let mysql_res = test_sql_connection(&mysql_cfg)
            .await
            .expect("mysql test result");
        assert!(!mysql_res.ok);
        assert!(mysql_res.message.contains("MySQL connection failed"));
        let _ = mysql_task.await;
    }
}
