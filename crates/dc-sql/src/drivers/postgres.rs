use super::{is_row_returning_statement, map_sqlx_err, resolve_connection_secret};
use crate::engine::{DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, elapsed_millis, encode_hex_blob};
use crate::models::{
    ColumnSchema, ConnectionConfig, DatabaseSchema, IndexSchema, QueryResult, SqlCellValue,
    SqlDialect, SqlQueryOptions, SqlSslMode, TableSchema,
};
use crate::sql_tools::{split_sql_statements_for_dialect, wrap_query_with_pagination};
use dc_core::{DcError, DcErrorCode, DcResult};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgRow, PgSslMode};
use sqlx::{
    Column, Connection as SqlxConnection, Executor, Row, TypeInfo, ValueRef as SqlxValueRef,
};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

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

pub(super) async fn execute_postgres_query(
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

pub(super) async fn introspect_postgres(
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
