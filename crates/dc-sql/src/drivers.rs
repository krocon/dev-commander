use crate::engine::{
    DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, SqliteEngine, check_connection_security_warnings,
    elapsed_millis, encode_hex_blob,
};
use crate::models::{
    ColumnSchema, ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExplainPlanResult,
    IndexSchema, QueryResult, SqlCellValue, SqlDialect, SqlQueryOptions, SqlSslMode, TableSchema,
};
use crate::sql_tools::{split_sql_statements_for_dialect, wrap_query_with_pagination};
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::InterruptHandle;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow, MySqlSslMode};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgRow, PgSslMode};
use sqlx::{
    Column, Connection as SqlxConnection, Executor, Row, TypeInfo, ValueRef as SqlxValueRef,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const DEFAULT_CONNECT_TIMEOUT_MS: u64 = 10_000;

/// Thread-safe cooperative cancellation handle for active SQL queries across SQLite, PostgreSQL, and MySQL.
#[derive(Clone, Default)]
pub struct SqlCancelHandle {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
    sqlite_interrupt: Arc<Mutex<Option<InterruptHandle>>>,
}

impl SqlCancelHandle {
    /// Creates a new uncancelled handle.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a SQLite `InterruptHandle` so `cancel()` immediately aborts blocking SQLite calls.
    pub fn attach_sqlite_interrupt(&self, handle: InterruptHandle) {
        if let Ok(mut guard) = self.sqlite_interrupt.lock() {
            *guard = Some(handle);
        }
        if self.is_cancelled() {
            self.trigger_sqlite_interrupt();
        }
    }

    /// Signals cancellation immediately (interrupts active SQLite statement and wakes async waiters).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.trigger_sqlite_interrupt();
        self.notify.notify_waiters();
    }

    /// Returns `true` once cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Resolves when `cancel()` is invoked.
    pub async fn wait_cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }

    fn trigger_sqlite_interrupt(&self) {
        if let Ok(guard) = self.sqlite_interrupt.lock()
            && let Some(handle) = guard.as_ref()
        {
            handle.interrupt();
        }
    }
}

/// Resolves a connection password indirectly from `credential_key` via environment variables
/// without ever storing plaintext passwords in `connections.json`.
#[must_use]
pub fn resolve_connection_secret(config: &ConnectionConfig) -> Option<String> {
    let key = config.credential_key.as_deref()?.trim();
    if key.is_empty() {
        return None;
    }
    if let Some(env_name) = key.strip_prefix("env:").map(str::trim) {
        if !env_name.is_empty() {
            return std::env::var(env_name).ok();
        }
        return None;
    }
    if let Ok(direct) = std::env::var(key) {
        return Some(direct);
    }
    let normalized = format!(
        "DC_SQL_SECRET_{}",
        key.to_ascii_uppercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    );
    std::env::var(normalized).ok()
}

/// Builds `sqlx::postgres::PgConnectOptions` from a `ConnectionConfig` (including TLS/SSL mode and secret lookup).
pub fn build_pg_connect_options(config: &ConnectionConfig) -> DcResult<PgConnectOptions> {
    let host = config.path_or_host.trim();
    if host.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "PostgreSQL host cannot be empty",
        ));
    }
    let mut opts = if host.starts_with("postgres://") || host.starts_with("postgresql://") {
        host.parse::<PgConnectOptions>().map_err(map_sqlx_err)?
    } else {
        let mut base = PgConnectOptions::new()
            .host(host)
            .port(config.port.unwrap_or(5432));
        if let Some(db) = config.database.as_deref().filter(|s| !s.trim().is_empty()) {
            base = base.database(db.trim());
        }
        if let Some(user) = config.username.as_deref().filter(|s| !s.trim().is_empty()) {
            base = base.username(user.trim());
        }
        base
    };

    if let Some(secret) = resolve_connection_secret(config) {
        opts = opts.password(&secret);
    }

    let ssl_mode = match config.ssl_mode {
        SqlSslMode::Disable => PgSslMode::Disable,
        SqlSslMode::Prefer => PgSslMode::Prefer,
        SqlSslMode::Require => PgSslMode::Require,
        SqlSslMode::VerifyCa => PgSslMode::VerifyCa,
        SqlSslMode::VerifyFull => PgSslMode::VerifyFull,
    };
    opts = opts.ssl_mode(ssl_mode).application_name("dev-commander");
    Ok(opts)
}

/// Builds `sqlx::mysql::MySqlConnectOptions` from a `ConnectionConfig` (including TLS/SSL mode and secret lookup).
pub fn build_mysql_connect_options(config: &ConnectionConfig) -> DcResult<MySqlConnectOptions> {
    let host = config.path_or_host.trim();
    if host.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MySQL host cannot be empty",
        ));
    }
    let mut opts = if host.starts_with("mysql://") {
        host.parse::<MySqlConnectOptions>().map_err(map_sqlx_err)?
    } else {
        let mut base = MySqlConnectOptions::new()
            .host(host)
            .port(config.port.unwrap_or(3306));
        if let Some(db) = config.database.as_deref().filter(|s| !s.trim().is_empty()) {
            base = base.database(db.trim());
        }
        if let Some(user) = config.username.as_deref().filter(|s| !s.trim().is_empty()) {
            base = base.username(user.trim());
        }
        base
    };

    if let Some(secret) = resolve_connection_secret(config) {
        opts = opts.password(&secret);
    }

    let ssl_mode = match config.ssl_mode {
        SqlSslMode::Disable => MySqlSslMode::Disabled,
        SqlSslMode::Prefer => MySqlSslMode::Preferred,
        SqlSslMode::Require => MySqlSslMode::Required,
        SqlSslMode::VerifyCa => MySqlSslMode::VerifyCa,
        SqlSslMode::VerifyFull => MySqlSslMode::VerifyIdentity,
    };
    opts = opts.ssl_mode(ssl_mode);
    Ok(opts)
}

/// Tests a SQL connection live against SQLite, PostgreSQL, or MySQL, returning server version, latency, and security warnings.
pub async fn test_sql_connection(config: &ConnectionConfig) -> DcResult<ConnectionTestResult> {
    let warnings = check_connection_security_warnings(config);
    let started = Instant::now();
    let timeout = Duration::from_millis(
        config
            .query_timeout_ms
            .unwrap_or(DEFAULT_CONNECT_TIMEOUT_MS)
            .clamp(500, 60_000),
    );

    match config.dialect {
        SqlDialect::Sqlite => {
            let cfg = config.clone();
            let mut res = tokio::task::spawn_blocking(move || {
                let engine = SqliteEngine::open_config(&cfg)?;
                engine.test_connection()
            })
            .await
            .map_err(join_err)??;
            res.warnings = warnings;
            Ok(res)
        }
        SqlDialect::Postgres => {
            let opts = build_pg_connect_options(config)?;
            let mut conn =
                match tokio::time::timeout(timeout, PgConnection::connect_with(&opts)).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(err)) => {
                        return Ok(ConnectionTestResult {
                            ok: false,
                            dialect: SqlDialect::Postgres,
                            server_version: None,
                            elapsed_ms: elapsed_millis(&started),
                            message: format!("PostgreSQL connection failed: {err}"),
                            warnings,
                        });
                    }
                    Err(_) => {
                        return Ok(ConnectionTestResult {
                            ok: false,
                            dialect: SqlDialect::Postgres,
                            server_version: None,
                            elapsed_ms: elapsed_millis(&started),
                            message: format!(
                                "PostgreSQL connection timed out after {} ms",
                                timeout.as_millis()
                            ),
                            warnings,
                        });
                    }
                };
            let version: String = sqlx::query_scalar("SELECT version()")
                .fetch_one(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            let _ = conn.close().await;
            Ok(ConnectionTestResult {
                ok: true,
                dialect: SqlDialect::Postgres,
                server_version: Some(version.clone()),
                elapsed_ms: elapsed_millis(&started),
                message: format!("Connected to PostgreSQL ({version})"),
                warnings,
            })
        }
        SqlDialect::Mysql => {
            let opts = build_mysql_connect_options(config)?;
            let mut conn =
                match tokio::time::timeout(timeout, MySqlConnection::connect_with(&opts)).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(err)) => {
                        return Ok(ConnectionTestResult {
                            ok: false,
                            dialect: SqlDialect::Mysql,
                            server_version: None,
                            elapsed_ms: elapsed_millis(&started),
                            message: format!("MySQL connection failed: {err}"),
                            warnings,
                        });
                    }
                    Err(_) => {
                        return Ok(ConnectionTestResult {
                            ok: false,
                            dialect: SqlDialect::Mysql,
                            server_version: None,
                            elapsed_ms: elapsed_millis(&started),
                            message: format!(
                                "MySQL connection timed out after {} ms",
                                timeout.as_millis()
                            ),
                            warnings,
                        });
                    }
                };
            let version: String = sqlx::query_scalar("SELECT VERSION()")
                .fetch_one(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            let _ = conn.close().await;
            Ok(ConnectionTestResult {
                ok: true,
                dialect: SqlDialect::Mysql,
                server_version: Some(version.clone()),
                elapsed_ms: elapsed_millis(&started),
                message: format!("Connected to MySQL {version}"),
                warnings,
            })
        }
    }
}

/// Introspects tables, views, columns, primary/foreign keys, and indexes across SQLite, PostgreSQL, or MySQL.
pub async fn introspect_sql_schema(config: &ConnectionConfig) -> DcResult<DatabaseSchema> {
    let timeout = Duration::from_millis(
        config
            .query_timeout_ms
            .unwrap_or(DEFAULT_CONNECT_TIMEOUT_MS)
            .clamp(500, 60_000),
    );
    match config.dialect {
        SqlDialect::Sqlite => {
            let cfg = config.clone();
            tokio::task::spawn_blocking(move || {
                let engine = SqliteEngine::open_config(&cfg)?;
                engine.introspect_schema(&cfg.id)
            })
            .await
            .map_err(join_err)?
        }
        SqlDialect::Postgres => {
            let opts = build_pg_connect_options(config)?;
            let mut conn = tokio::time::timeout(timeout, PgConnection::connect_with(&opts))
                .await
                .map_err(|_| timeout_err("PostgreSQL schema introspection connect"))?
                .map_err(map_sqlx_err)?;
            let schema = introspect_postgres(&mut conn, &config.id).await;
            let _ = conn.close().await;
            schema
        }
        SqlDialect::Mysql => {
            let opts = build_mysql_connect_options(config)?;
            let mut conn = tokio::time::timeout(timeout, MySqlConnection::connect_with(&opts))
                .await
                .map_err(|_| timeout_err("MySQL schema introspection connect"))?
                .map_err(map_sqlx_err)?;
            let schema = introspect_mysql(&mut conn, &config.id).await;
            let _ = conn.close().await;
            schema
        }
    }
}

/// Executes one or more SQL statements against SQLite, PostgreSQL, or MySQL with cancellation,
/// configurable timeout, read-only safety, and server-side `LIMIT`/`OFFSET` pagination.
pub async fn execute_sql_query(
    config: &ConnectionConfig,
    sql: &str,
    options: &SqlQueryOptions,
    cancel: SqlCancelHandle,
) -> DcResult<QueryResult> {
    if cancel.is_cancelled() {
        return Err(DcError::new(
            DcErrorCode::Cancelled,
            "SQL query was cancelled before execution",
        ));
    }

    let timeout_ms = options.timeout_ms.or(config.query_timeout_ms);
    let read_only = options.read_only || config.read_only;
    let effective_opts = SqlQueryOptions {
        limit: options.limit,
        offset: options.offset,
        timeout_ms,
        read_only,
    };

    // Optional timeout watchdog that triggers cooperative cancellation (including SQLite InterruptHandle).
    let watchdog = timeout_ms.map(|ms| {
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms.max(10))).await;
            cancel_clone.cancel();
        })
    });

    let outcome = match config.dialect {
        SqlDialect::Sqlite => {
            let mut cfg = config.clone();
            cfg.read_only = read_only;
            let sql_owned = sql.to_owned();
            let opts_owned = effective_opts.clone();
            let cancel_for_blocking = cancel.clone();
            tokio::task::spawn_blocking(move || {
                let engine = SqliteEngine::open_config(&cfg)?;
                cancel_for_blocking.attach_sqlite_interrupt(engine.interrupt_handle());
                if cancel_for_blocking.is_cancelled() {
                    return Err(DcError::new(DcErrorCode::Cancelled, "SQL query cancelled"));
                }
                engine.execute_query_with_options(&sql_owned, &opts_owned)
            })
            .await
            .map_err(join_err)?
        }
        SqlDialect::Postgres => {
            let fut = execute_postgres_query(config, sql, &effective_opts);
            tokio::select! {
                res = fut => res,
                () = cancel.wait_cancelled() => Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "PostgreSQL query cancelled or timed out",
                )),
            }
        }
        SqlDialect::Mysql => {
            let fut = execute_mysql_query(config, sql, &effective_opts);
            tokio::select! {
                res = fut => res,
                () = cancel.wait_cancelled() => Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "MySQL query cancelled or timed out",
                )),
            }
        }
    };

    if let Some(handle) = watchdog {
        handle.abort();
    }

    outcome
}

/// Runs dialect-appropriate `EXPLAIN` / `EXPLAIN QUERY PLAN` against SQLite, PostgreSQL, or MySQL.
pub async fn explain_sql_query(
    config: &ConnectionConfig,
    sql: &str,
    cancel: SqlCancelHandle,
) -> DcResult<ExplainPlanResult> {
    let statements = split_sql_statements_for_dialect(sql, config.dialect);
    let first = statements
        .first()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "SQL query cannot be empty"))?;

    let explain_sql = match config.dialect {
        SqlDialect::Sqlite => format!("EXPLAIN QUERY PLAN {}", first.sql),
        SqlDialect::Postgres => format!("EXPLAIN (ANALYZE FALSE, FORMAT TEXT) {}", first.sql),
        SqlDialect::Mysql => format!("EXPLAIN {}", first.sql),
    };

    let opts = SqlQueryOptions {
        limit: Some(MAX_QUERY_LIMIT),
        offset: Some(0),
        timeout_ms: config.query_timeout_ms,
        read_only: true,
    };
    let raw = execute_sql_query(config, &explain_sql, &opts, cancel).await?;
    let plan_lines = raw
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(SqlCellValue::to_display_string)
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect();
    Ok(ExplainPlanResult {
        dialect: config.dialect,
        plan_lines,
        elapsed_ms: raw.elapsed_ms,
        raw_result: raw,
    })
}

async fn execute_postgres_query(
    config: &ConnectionConfig,
    sql: &str,
    options: &SqlQueryOptions,
) -> DcResult<QueryResult> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query cannot be empty",
        ));
    }

    let started = Instant::now();
    let opts = build_pg_connect_options(config)?;
    let mut conn = PgConnection::connect_with(&opts)
        .await
        .map_err(map_sqlx_err)?;

    if let Some(ms) = options.timeout_ms {
        let timeout_sql = sqlx::AssertSqlSafe(format!(
            "SET statement_timeout = {}",
            ms.clamp(100, 600_000)
        ));
        let _ = conn.execute(timeout_sql).await;
    }
    if options.read_only {
        conn.execute("SET default_transaction_read_only = on")
            .await
            .map_err(map_sqlx_err)?;
    }

    let statements = split_sql_statements_for_dialect(trimmed, SqlDialect::Postgres);
    if statements.is_empty() {
        let _ = conn.close().await;
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query contains no executable statements",
        ));
    }

    let max_rows = options
        .limit
        .unwrap_or(DEFAULT_QUERY_LIMIT)
        .clamp(1, MAX_QUERY_LIMIT);
    let skip = options.offset.unwrap_or(0);

    let mut total_affected = 0u64;
    let mut last_result: Option<QueryResult> = None;
    let stmt_count = statements.len();

    for (idx, span) in statements.iter().enumerate() {
        let is_last = idx + 1 == stmt_count;
        let raw_stmt = span.sql.trim();
        if raw_stmt.is_empty() {
            continue;
        }
        let wrapped = if is_last {
            wrap_query_with_pagination(raw_stmt, SqlDialect::Postgres, max_rows, skip)
        } else {
            None
        };
        let used_server_pagination = wrapped.is_some();
        let effective_sql = wrapped.unwrap_or_else(|| raw_stmt.to_owned());

        if is_row_returning_statement(&effective_sql) {
            let rows = sqlx::query(sqlx::AssertSqlSafe(effective_sql))
                .fetch_all(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            let columns: Vec<String> = rows
                .first()
                .map(|r| r.columns().iter().map(|c| c.name().to_owned()).collect())
                .unwrap_or_default();
            let mut collected = Vec::new();
            let mut truncated = false;
            for (row_idx, row) in rows.iter().enumerate() {
                if !used_server_pagination && row_idx < skip {
                    continue;
                }
                if collected.len() >= max_rows {
                    truncated = true;
                    break;
                }
                collected.push(decode_pg_row(row));
            }
            let total_rows_returned = collected.len();
            last_result = Some(QueryResult {
                columns,
                rows: collected,
                total_rows_returned,
                truncated,
                elapsed_ms: elapsed_millis(&started),
                affected_rows: total_affected,
            });
        } else {
            let done = sqlx::query(sqlx::AssertSqlSafe(effective_sql))
                .execute(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            total_affected = total_affected.saturating_add(done.rows_affected());
            last_result = Some(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                total_rows_returned: 0,
                truncated: false,
                elapsed_ms: elapsed_millis(&started),
                affected_rows: total_affected,
            });
        }
    }

    let _ = conn.close().await;
    last_result.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query produced no executable statements",
        )
    })
}

async fn execute_mysql_query(
    config: &ConnectionConfig,
    sql: &str,
    options: &SqlQueryOptions,
) -> DcResult<QueryResult> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query cannot be empty",
        ));
    }

    let started = Instant::now();
    let opts = build_mysql_connect_options(config)?;
    let mut conn = MySqlConnection::connect_with(&opts)
        .await
        .map_err(map_sqlx_err)?;

    if let Some(ms) = options.timeout_ms {
        let timeout_sql = sqlx::AssertSqlSafe(format!(
            "SET SESSION max_execution_time = {}",
            ms.clamp(100, 600_000)
        ));
        let _ = conn.execute(timeout_sql).await;
    }
    if options.read_only {
        conn.execute("SET SESSION TRANSACTION READ ONLY")
            .await
            .map_err(map_sqlx_err)?;
    }

    let statements = split_sql_statements_for_dialect(trimmed, SqlDialect::Mysql);
    if statements.is_empty() {
        let _ = conn.close().await;
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query contains no executable statements",
        ));
    }

    let max_rows = options
        .limit
        .unwrap_or(DEFAULT_QUERY_LIMIT)
        .clamp(1, MAX_QUERY_LIMIT);
    let skip = options.offset.unwrap_or(0);

    let mut total_affected = 0u64;
    let mut last_result: Option<QueryResult> = None;
    let stmt_count = statements.len();

    for (idx, span) in statements.iter().enumerate() {
        let is_last = idx + 1 == stmt_count;
        let raw_stmt = span.sql.trim();
        if raw_stmt.is_empty() {
            continue;
        }
        let wrapped = if is_last {
            wrap_query_with_pagination(raw_stmt, SqlDialect::Mysql, max_rows, skip)
        } else {
            None
        };
        let used_server_pagination = wrapped.is_some();
        let effective_sql = wrapped.unwrap_or_else(|| raw_stmt.to_owned());

        if is_row_returning_statement(&effective_sql) {
            let rows = sqlx::query(sqlx::AssertSqlSafe(effective_sql))
                .fetch_all(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            let columns: Vec<String> = rows
                .first()
                .map(|r| r.columns().iter().map(|c| c.name().to_owned()).collect())
                .unwrap_or_default();
            let mut collected = Vec::new();
            let mut truncated = false;
            for (row_idx, row) in rows.iter().enumerate() {
                if !used_server_pagination && row_idx < skip {
                    continue;
                }
                if collected.len() >= max_rows {
                    truncated = true;
                    break;
                }
                collected.push(decode_mysql_row(row));
            }
            let total_rows_returned = collected.len();
            last_result = Some(QueryResult {
                columns,
                rows: collected,
                total_rows_returned,
                truncated,
                elapsed_ms: elapsed_millis(&started),
                affected_rows: total_affected,
            });
        } else {
            let done = sqlx::query(sqlx::AssertSqlSafe(effective_sql))
                .execute(&mut conn)
                .await
                .map_err(map_sqlx_err)?;
            total_affected = total_affected.saturating_add(done.rows_affected());
            last_result = Some(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                total_rows_returned: 0,
                truncated: false,
                elapsed_ms: elapsed_millis(&started),
                affected_rows: total_affected,
            });
        }
    }

    let _ = conn.close().await;
    last_result.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "SQL query produced no executable statements",
        )
    })
}

async fn introspect_postgres(
    conn: &mut PgConnection,
    connection_id: &str,
) -> DcResult<DatabaseSchema> {
    let table_rows = sqlx::query(
        "SELECT table_name, table_type \
         FROM information_schema.tables \
         WHERE table_schema = current_schema() \
           AND table_type IN ('BASE TABLE', 'VIEW') \
         ORDER BY CASE table_type WHEN 'BASE TABLE' THEN 0 ELSE 1 END, table_name ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let pk_rows = sqlx::query(
        "SELECT tc.table_name, kcu.column_name, tc.constraint_type \
         FROM information_schema.table_constraints tc \
         JOIN information_schema.key_column_usage kcu \
           ON tc.constraint_name = kcu.constraint_name \
          AND tc.table_schema = kcu.table_schema \
         WHERE tc.table_schema = current_schema() \
           AND tc.constraint_type IN ('PRIMARY KEY', 'FOREIGN KEY')",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut pk_set: HashSet<(String, String)> = HashSet::new();
    let mut fk_set: HashSet<(String, String)> = HashSet::new();
    for row in pk_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let col: String = row.try_get(1).unwrap_or_default();
        let kind: String = row.try_get(2).unwrap_or_default();
        if kind == "PRIMARY KEY" {
            pk_set.insert((tbl, col));
        } else if kind == "FOREIGN KEY" {
            fk_set.insert((tbl, col));
        }
    }

    let col_rows = sqlx::query(
        "SELECT table_name, column_name, data_type, is_nullable, column_default \
         FROM information_schema.columns \
         WHERE table_schema = current_schema() \
         ORDER BY table_name ASC, ordinal_position ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut cols_by_table: HashMap<String, Vec<ColumnSchema>> = HashMap::new();
    for row in col_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let col: String = row.try_get(1).unwrap_or_default();
        let data_type: String = row.try_get(2).unwrap_or_else(|_| "text".to_owned());
        let is_nullable: String = row.try_get(3).unwrap_or_else(|_| "YES".to_owned());
        let default_value: Option<String> = row.try_get(4).ok().flatten();
        let is_pk = pk_set.contains(&(tbl.clone(), col.clone()));
        let is_fk = fk_set.contains(&(tbl.clone(), col.clone()));
        cols_by_table.entry(tbl).or_default().push(ColumnSchema {
            name: col,
            data_type,
            nullable: is_nullable.eq_ignore_ascii_case("YES"),
            is_primary_key: is_pk,
            is_foreign_key: is_fk,
            default_value,
        });
    }

    let idx_rows = sqlx::query(
        "SELECT tablename, indexname, indexdef \
         FROM pg_indexes \
         WHERE schemaname = current_schema() \
         ORDER BY tablename ASC, indexname ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();

    let mut idx_by_table: HashMap<String, Vec<IndexSchema>> = HashMap::new();
    for row in idx_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let idx_name: String = row.try_get(1).unwrap_or_default();
        let def: String = row.try_get(2).unwrap_or_default();
        let unique = def.to_ascii_uppercase().contains("UNIQUE INDEX");
        let cols = extract_pg_index_columns(&def);
        idx_by_table.entry(tbl).or_default().push(IndexSchema {
            name: idx_name,
            unique,
            columns: cols,
        });
    }

    let mut tables = Vec::with_capacity(table_rows.len());
    for row in table_rows {
        let name: String = row.try_get(0).unwrap_or_default();
        let raw_type: String = row.try_get(1).unwrap_or_default();
        let kind = if raw_type.eq_ignore_ascii_case("VIEW") {
            "view".to_owned()
        } else {
            "table".to_owned()
        };
        let columns = cols_by_table.remove(&name).unwrap_or_default();
        let indexes = idx_by_table.remove(&name).unwrap_or_default();
        tables.push(TableSchema {
            name,
            kind,
            columns,
            indexes,
        });
    }

    Ok(DatabaseSchema {
        connection_id: connection_id.to_owned(),
        tables,
    })
}

async fn introspect_mysql(
    conn: &mut MySqlConnection,
    connection_id: &str,
) -> DcResult<DatabaseSchema> {
    let table_rows = sqlx::query(
        "SELECT TABLE_NAME, TABLE_TYPE \
         FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = DATABASE() \
           AND TABLE_TYPE IN ('BASE TABLE', 'VIEW') \
         ORDER BY CASE TABLE_TYPE WHEN 'BASE TABLE' THEN 0 ELSE 1 END, TABLE_NAME ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let fk_rows = sqlx::query(
        "SELECT TABLE_NAME, COLUMN_NAME \
         FROM information_schema.KEY_COLUMN_USAGE \
         WHERE TABLE_SCHEMA = DATABASE() \
           AND REFERENCED_TABLE_NAME IS NOT NULL",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();

    let mut fk_set: HashSet<(String, String)> = HashSet::new();
    for row in fk_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let col: String = row.try_get(1).unwrap_or_default();
        fk_set.insert((tbl, col));
    }

    let col_rows = sqlx::query(
        "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_KEY, COLUMN_DEFAULT \
         FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA = DATABASE() \
         ORDER BY TABLE_NAME ASC, ORDINAL_POSITION ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut cols_by_table: HashMap<String, Vec<ColumnSchema>> = HashMap::new();
    for row in col_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let col: String = row.try_get(1).unwrap_or_default();
        let data_type: String = row.try_get(2).unwrap_or_else(|_| "varchar".to_owned());
        let is_nullable: String = row.try_get(3).unwrap_or_else(|_| "YES".to_owned());
        let col_key: String = row.try_get(4).unwrap_or_default();
        let default_value: Option<String> = row.try_get(5).ok().flatten();
        let is_fk = fk_set.contains(&(tbl.clone(), col.clone()));
        cols_by_table.entry(tbl).or_default().push(ColumnSchema {
            name: col,
            data_type,
            nullable: is_nullable.eq_ignore_ascii_case("YES"),
            is_primary_key: col_key.eq_ignore_ascii_case("PRI"),
            is_foreign_key: is_fk,
            default_value,
        });
    }

    let idx_rows = sqlx::query(
        "SELECT TABLE_NAME, INDEX_NAME, NON_UNIQUE, COLUMN_NAME \
         FROM information_schema.STATISTICS \
         WHERE TABLE_SCHEMA = DATABASE() \
         ORDER BY TABLE_NAME ASC, INDEX_NAME ASC, SEQ_IN_INDEX ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();

    let mut idx_map: BTreeMap<(String, String), (bool, Vec<String>)> = BTreeMap::new();
    for row in idx_rows {
        let tbl: String = row.try_get(0).unwrap_or_default();
        let idx_name: String = row.try_get(1).unwrap_or_default();
        let non_unique: i64 = row.try_get(2).unwrap_or(1);
        let col_name: String = row.try_get(3).unwrap_or_default();
        let entry = idx_map
            .entry((tbl, idx_name))
            .or_insert_with(|| (non_unique == 0, Vec::new()));
        if !col_name.is_empty() {
            entry.1.push(col_name);
        }
    }

    let mut idx_by_table: HashMap<String, Vec<IndexSchema>> = HashMap::new();
    for ((tbl, idx_name), (unique, columns)) in idx_map {
        idx_by_table.entry(tbl).or_default().push(IndexSchema {
            name: idx_name,
            unique,
            columns,
        });
    }

    let mut tables = Vec::with_capacity(table_rows.len());
    for row in table_rows {
        let name: String = row.try_get(0).unwrap_or_default();
        let raw_type: String = row.try_get(1).unwrap_or_default();
        let kind = if raw_type.eq_ignore_ascii_case("VIEW") {
            "view".to_owned()
        } else {
            "table".to_owned()
        };
        let columns = cols_by_table.remove(&name).unwrap_or_default();
        let indexes = idx_by_table.remove(&name).unwrap_or_default();
        tables.push(TableSchema {
            name,
            kind,
            columns,
            indexes,
        });
    }

    Ok(DatabaseSchema {
        connection_id: connection_id.to_owned(),
        tables,
    })
}

fn decode_pg_row(row: &PgRow) -> Vec<SqlCellValue> {
    let count = row.columns().len();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let Ok(raw) = row.try_get_raw(idx) else {
            out.push(SqlCellValue::Null);
            continue;
        };
        if raw.is_null() {
            out.push(SqlCellValue::Null);
            continue;
        }
        let type_name = row.column(idx).type_info().name();
        let cell = match type_name {
            "BOOL" => row
                .try_get::<bool, _>(idx)
                .map(|b| SqlCellValue::Text(if b { "true" } else { "false" }.to_owned()))
                .unwrap_or(SqlCellValue::Null),
            "INT2" => row
                .try_get::<i16, _>(idx)
                .map(|v| SqlCellValue::Integer(i64::from(v)))
                .unwrap_or(SqlCellValue::Null),
            "INT4" => row
                .try_get::<i32, _>(idx)
                .map(|v| SqlCellValue::Integer(i64::from(v)))
                .unwrap_or(SqlCellValue::Null),
            "INT8" => row
                .try_get::<i64, _>(idx)
                .map(SqlCellValue::Integer)
                .unwrap_or(SqlCellValue::Null),
            "FLOAT4" => row
                .try_get::<f32, _>(idx)
                .map(|v| SqlCellValue::Float(f64::from(v)))
                .unwrap_or(SqlCellValue::Null),
            "FLOAT8" => row
                .try_get::<f64, _>(idx)
                .map(SqlCellValue::Float)
                .unwrap_or(SqlCellValue::Null),
            "BYTEA" => row
                .try_get::<Vec<u8>, _>(idx)
                .map(|b| SqlCellValue::Blob(encode_hex_blob(&b)))
                .unwrap_or(SqlCellValue::Null),
            "JSON" | "JSONB" => row
                .try_get::<serde_json::Value, _>(idx)
                .map(|v| SqlCellValue::Text(v.to_string()))
                .unwrap_or(SqlCellValue::Null),
            _ => row
                .try_get::<String, _>(idx)
                .map(SqlCellValue::Text)
                .or_else(|_| {
                    row.try_get::<Vec<u8>, _>(idx)
                        .map(|b| SqlCellValue::Text(String::from_utf8_lossy(&b).into_owned()))
                })
                .unwrap_or_else(|_| SqlCellValue::Text(format!("<{type_name}>"))),
        };
        out.push(cell);
    }
    out
}

fn decode_mysql_row(row: &MySqlRow) -> Vec<SqlCellValue> {
    let count = row.columns().len();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let Ok(raw) = row.try_get_raw(idx) else {
            out.push(SqlCellValue::Null);
            continue;
        };
        if raw.is_null() {
            out.push(SqlCellValue::Null);
            continue;
        }
        let type_name = row.column(idx).type_info().name();
        let cell = match type_name {
            "BOOLEAN" | "TINYINT(1)" => row
                .try_get::<bool, _>(idx)
                .map(|b| SqlCellValue::Text(if b { "true" } else { "false" }.to_owned()))
                .or_else(|_| row.try_get::<i64, _>(idx).map(SqlCellValue::Integer))
                .unwrap_or(SqlCellValue::Null),
            "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => row
                .try_get::<i64, _>(idx)
                .map(SqlCellValue::Integer)
                .or_else(|_| {
                    row.try_get::<u64, _>(idx)
                        .map(|u| SqlCellValue::Text(u.to_string()))
                })
                .unwrap_or(SqlCellValue::Null),
            "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
            | "BIGINT UNSIGNED" => row
                .try_get::<u64, _>(idx)
                .map(|u| {
                    i64::try_from(u)
                        .map(SqlCellValue::Integer)
                        .unwrap_or_else(|_| SqlCellValue::Text(u.to_string()))
                })
                .unwrap_or(SqlCellValue::Null),
            "FLOAT" => row
                .try_get::<f32, _>(idx)
                .map(|v| SqlCellValue::Float(f64::from(v)))
                .unwrap_or(SqlCellValue::Null),
            "DOUBLE" => row
                .try_get::<f64, _>(idx)
                .map(SqlCellValue::Float)
                .unwrap_or(SqlCellValue::Null),
            "BINARY" | "VARBINARY" | "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" => row
                .try_get::<Vec<u8>, _>(idx)
                .map(|b| SqlCellValue::Blob(encode_hex_blob(&b)))
                .unwrap_or(SqlCellValue::Null),
            "JSON" => row
                .try_get::<serde_json::Value, _>(idx)
                .map(|v| SqlCellValue::Text(v.to_string()))
                .unwrap_or(SqlCellValue::Null),
            _ => row
                .try_get::<String, _>(idx)
                .map(SqlCellValue::Text)
                .or_else(|_| {
                    row.try_get::<Vec<u8>, _>(idx)
                        .map(|b| SqlCellValue::Text(String::from_utf8_lossy(&b).into_owned()))
                })
                .unwrap_or_else(|_| SqlCellValue::Text(format!("<{type_name}>"))),
        };
        out.push(cell);
    }
    out
}

fn is_row_returning_statement(sql: &str) -> bool {
    let trimmed = sql.trim_start();
    let first_word: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic() || *c == '_')
        .collect();
    let upper = first_word.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "SELECT" | "WITH" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "VALUES" | "TABLE"
    ) {
        return true;
    }
    trimmed.to_ascii_uppercase().contains(" RETURNING ")
}

fn extract_pg_index_columns(index_def: &str) -> Vec<String> {
    let Some(open) = index_def.find('(') else {
        return Vec::new();
    };
    let Some(close) = index_def.rfind(')') else {
        return Vec::new();
    };
    if close <= open {
        return Vec::new();
    }
    index_def[open + 1..close]
        .split(',')
        .map(|part| part.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("SQL task join error: {err}"))
}

fn timeout_err(context: &str) -> DcError {
    DcError::new(DcErrorCode::Cancelled, format!("{context} timed out"))
}

fn map_sqlx_err(err: sqlx::Error) -> DcError {
    let code = match &err {
        sqlx::Error::Configuration(_) => DcErrorCode::InvalidInput,
        sqlx::Error::Database(_) => DcErrorCode::InvalidInput,
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) => DcErrorCode::IoError,
        sqlx::Error::PoolTimedOut => DcErrorCode::Cancelled,
        _ => DcErrorCode::Internal,
    };
    DcError::new(code, err.to_string())
}
