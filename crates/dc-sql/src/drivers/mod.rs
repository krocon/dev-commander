mod mysql;
mod postgres;

pub use mysql::build_mysql_connect_options;
pub use postgres::build_pg_connect_options;

use crate::engine::{
    MAX_QUERY_LIMIT, SqliteEngine, check_connection_security_warnings, elapsed_millis,
};
use crate::models::{
    ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExplainPlanResult, QueryResult,
    SqlCellValue, SqlDialect, SqlQueryOptions,
};
use crate::sql_tools::split_sql_statements_for_dialect;
use dc_core::{DcError, DcErrorCode, DcResult};
use mysql::{execute_mysql_query, introspect_mysql};
use postgres::{execute_postgres_query, introspect_postgres};
use rusqlite::InterruptHandle;
use sqlx::Connection as SqlxConnection;
use sqlx::mysql::MySqlConnection;
use sqlx::postgres::PgConnection;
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

pub(super) fn is_row_returning_statement(sql: &str) -> bool {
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

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("SQL task join error: {err}"))
}

fn timeout_err(context: &str) -> DcError {
    DcError::new(DcErrorCode::Cancelled, format!("{context} timed out"))
}

pub(super) fn map_sqlx_err(err: sqlx::Error) -> DcError {
    let code = match &err {
        sqlx::Error::Configuration(_) => DcErrorCode::InvalidInput,
        sqlx::Error::Database(_) => DcErrorCode::InvalidInput,
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) => DcErrorCode::IoError,
        sqlx::Error::PoolTimedOut => DcErrorCode::Cancelled,
        _ => DcErrorCode::Internal,
    };
    DcError::new(code, err.to_string())
}
