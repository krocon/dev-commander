use super::{is_row_returning_statement, map_sqlx_err, resolve_connection_secret};
use crate::engine::{DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, elapsed_millis, encode_hex_blob};
use crate::models::{
    ColumnSchema, ConnectionConfig, DatabaseSchema, IndexSchema, QueryResult, SqlCellValue,
    SqlDialect, SqlQueryOptions, SqlSslMode, TableSchema,
};
use crate::sql_tools::{split_sql_statements_for_dialect, wrap_query_with_pagination};
use dc_core::{DcError, DcErrorCode, DcResult};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow, MySqlSslMode};
use sqlx::{
    Column, Connection as SqlxConnection, Executor, Row, TypeInfo, ValueRef as SqlxValueRef,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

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

pub(super) async fn execute_mysql_query(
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

pub(super) async fn introspect_mysql(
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
