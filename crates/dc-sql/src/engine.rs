use crate::models::{
    ColumnSchema, ConnectionConfig, ConnectionTestResult, DatabaseSchema, IndexSchema, QueryResult,
    SqlCellValue, SqlDialect, TableSchema,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Error as SqliteError, ErrorCode as SqliteErrorCode};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Filename used to persist non-secret database connection definitions.
pub const CONNECTIONS_FILE_NAME: &str = "connections.json";

/// Default maximum number of rows returned per query page.
pub const DEFAULT_QUERY_LIMIT: usize = 500;

/// Hard upper bound for a single query page to protect IPC / UI memory.
pub const MAX_QUERY_LIMIT: usize = 10_000;

/// Native SQLite database engine backed by bundled `rusqlite`.
pub struct SqliteEngine {
    conn: Connection,
    target_label: String,
}

impl SqliteEngine {
    /// Opens an isolated in-memory SQLite database.
    pub fn open_in_memory() -> DcResult<Self> {
        let conn = Connection::open_in_memory().map_err(map_sqlite_err)?;
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        Ok(Self {
            conn,
            target_label: ":memory:".to_owned(),
        })
    }

    /// Opens (or creates) a file-backed SQLite database at `path`.
    pub fn open_file(path: impl AsRef<Path>) -> DcResult<Self> {
        let path_ref = path.as_ref();
        if path_ref.as_os_str().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "SQLite database file path cannot be empty",
            ));
        }
        let conn = Connection::open(path_ref)
            .map_err(|err| map_sqlite_err_with_path(err, Some(path_ref)))?;
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        Ok(Self {
            conn,
            target_label: path_ref.to_string_lossy().into_owned(),
        })
    }

    /// Opens a SQLite engine from a `ConnectionConfig`.
    pub fn open_config(config: &ConnectionConfig) -> DcResult<Self> {
        if config.dialect != SqlDialect::Sqlite {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "SqliteEngine cannot open {} connections directly",
                    config.dialect.display_name()
                ),
            ));
        }
        let target = config.path_or_host.trim();
        if target.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "SQLite connection path cannot be empty",
            ));
        }
        if target.eq_ignore_ascii_case(":memory:") {
            Self::open_in_memory()
        } else {
            Self::open_file(Path::new(target))
        }
    }

    /// Returns the display target (`:memory:` or file path) of this engine.
    #[must_use]
    pub fn target_label(&self) -> &str {
        &self.target_label
    }

    /// Tests the active SQLite connection by querying `sqlite_version()`.
    pub fn test_connection(&self) -> DcResult<ConnectionTestResult> {
        let started = Instant::now();
        let version: String = self
            .conn
            .query_row("SELECT sqlite_version()", [], |row| row.get(0))
            .map_err(map_sqlite_err)?;
        let elapsed_ms = elapsed_millis(&started);
        Ok(ConnectionTestResult {
            ok: true,
            dialect: SqlDialect::Sqlite,
            server_version: Some(version.clone()),
            elapsed_ms,
            message: format!("Connected to SQLite {version} ({})", self.target_label),
        })
    }

    /// Tests any `ConnectionConfig` without panicking.
    ///
    /// SQLite connections are opened and probed live. Network dialects (`Postgres`, `Mysql`)
    /// validate their configuration fields and report clear driver availability status.
    pub fn test_config(config: &ConnectionConfig) -> DcResult<ConnectionTestResult> {
        let started = Instant::now();
        match config.dialect {
            SqlDialect::Sqlite => {
                let engine = Self::open_config(config)?;
                engine.test_connection()
            }
            SqlDialect::Postgres | SqlDialect::Mysql => {
                let host = config.path_or_host.trim();
                if host.is_empty() {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("{} host cannot be empty", config.dialect.display_name()),
                    ));
                }
                let port = config
                    .port
                    .or_else(|| config.dialect.default_port())
                    .unwrap_or(0);
                let db_name = config.database.as_deref().unwrap_or("default");
                Ok(ConnectionTestResult {
                    ok: false,
                    dialect: config.dialect,
                    server_version: None,
                    elapsed_ms: elapsed_millis(&started),
                    message: format!(
                        "{} target {host}:{port}/{db_name} validated; remote driver runtime not active in offline core mode",
                        config.dialect.display_name()
                    ),
                })
            }
        }
    }

    /// Executes a raw multi-statement SQL script (useful for schema setup and migrations).
    pub fn execute_batch(&self, sql: &str) -> DcResult<()> {
        if sql.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "SQL batch cannot be empty",
            ));
        }
        self.conn.execute_batch(sql).map_err(map_sqlite_err)
    }

    /// Introspects tables, views, columns (type, nullable, PK, FK, default), and indexes.
    pub fn introspect_schema(&self, connection_id: impl Into<String>) -> DcResult<DatabaseSchema> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT name, type \
                 FROM sqlite_master \
                 WHERE type IN ('table', 'view') \
                   AND name NOT LIKE 'sqlite_%' \
                 ORDER BY CASE type WHEN 'table' THEN 0 ELSE 1 END, name ASC",
            )
            .map_err(map_sqlite_err)?;

        let object_rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(map_sqlite_err)?;

        let mut objects = Vec::new();
        for item in object_rows {
            objects.push(item.map_err(map_sqlite_err)?);
        }

        let mut tables = Vec::with_capacity(objects.len());
        for (name, kind) in objects {
            let foreign_key_cols = self.introspect_foreign_key_columns(&name)?;
            let columns = self.introspect_table_columns(&name, &foreign_key_cols)?;
            let indexes = if kind == "table" {
                self.introspect_table_indexes(&name)?
            } else {
                Vec::new()
            };

            tables.push(TableSchema {
                name,
                kind,
                columns,
                indexes,
            });
        }

        Ok(DatabaseSchema {
            connection_id: connection_id.into(),
            tables,
        })
    }

    /// Executes a single SQL statement with optional pagination (`limit`, `offset`) and timing.
    pub fn execute_query(
        &self,
        sql: &str,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> DcResult<QueryResult> {
        let trimmed = sql.trim();
        if trimmed.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "SQL query cannot be empty",
            ));
        }

        let started = Instant::now();
        let mut stmt = self.conn.prepare(trimmed).map_err(map_sqlite_err)?;
        let col_count = stmt.column_count();

        if col_count == 0 {
            let affected = stmt.execute([]).map_err(map_sqlite_err)?;
            return Ok(QueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                total_rows_returned: 0,
                truncated: false,
                elapsed_ms: elapsed_millis(&started),
                affected_rows: affected as u64,
            });
        }

        let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
        let max_rows = limit
            .unwrap_or(DEFAULT_QUERY_LIMIT)
            .clamp(1, MAX_QUERY_LIMIT);
        let skip = offset.unwrap_or(0);

        let mut rows_cursor = stmt.query([]).map_err(map_sqlite_err)?;
        let mut skipped = 0usize;
        let mut collected = Vec::new();
        let mut truncated = false;

        while let Some(row) = rows_cursor.next().map_err(map_sqlite_err)? {
            if skipped < skip {
                skipped += 1;
                continue;
            }
            if collected.len() >= max_rows {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(col_count);
            for col_idx in 0..col_count {
                let raw = row.get_ref(col_idx).map_err(map_sqlite_err)?;
                values.push(convert_value_ref(raw));
            }
            collected.push(values);
        }

        let total_rows_returned = collected.len();
        Ok(QueryResult {
            columns,
            rows: collected,
            total_rows_returned,
            truncated,
            elapsed_ms: elapsed_millis(&started),
            affected_rows: 0,
        })
    }

    fn introspect_foreign_key_columns(&self, table_name: &str) -> DcResult<HashSet<String>> {
        let pragma = format!(
            "PRAGMA foreign_key_list({})",
            quote_sqlite_ident(table_name)
        );
        let mut stmt = self.conn.prepare(&pragma).map_err(map_sqlite_err)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(3))
            .map_err(map_sqlite_err)?;

        let mut fk_columns = HashSet::new();
        for item in rows {
            fk_columns.insert(item.map_err(map_sqlite_err)?);
        }
        Ok(fk_columns)
    }

    fn introspect_table_columns(
        &self,
        table_name: &str,
        foreign_key_cols: &HashSet<String>,
    ) -> DcResult<Vec<ColumnSchema>> {
        let pragma = format!("PRAGMA table_info({})", quote_sqlite_ident(table_name));
        let mut stmt = self.conn.prepare(&pragma).map_err(map_sqlite_err)?;
        let rows = stmt
            .query_map([], |row| {
                let name: String = row.get(1)?;
                let data_type: String = row.get(2)?;
                let not_null: i64 = row.get(3)?;
                let default_value: Option<String> = row.get(4)?;
                let pk: i64 = row.get(5)?;
                Ok((name, data_type, not_null, default_value, pk))
            })
            .map_err(map_sqlite_err)?;

        let mut columns = Vec::new();
        for item in rows {
            let (name, data_type, not_null, default_value, pk) = item.map_err(map_sqlite_err)?;
            let is_foreign_key = foreign_key_cols.contains(&name);
            columns.push(ColumnSchema {
                name,
                data_type: if data_type.is_empty() {
                    "ANY".to_owned()
                } else {
                    data_type
                },
                nullable: not_null == 0,
                is_primary_key: pk > 0,
                is_foreign_key,
                default_value,
            });
        }
        Ok(columns)
    }

    fn introspect_table_indexes(&self, table_name: &str) -> DcResult<Vec<IndexSchema>> {
        let pragma = format!("PRAGMA index_list({})", quote_sqlite_ident(table_name));
        let mut stmt = self.conn.prepare(&pragma).map_err(map_sqlite_err)?;
        let rows = stmt
            .query_map([], |row| {
                let name: String = row.get(1)?;
                let unique: i64 = row.get(2)?;
                Ok((name, unique != 0))
            })
            .map_err(map_sqlite_err)?;

        let mut raw_indexes = Vec::new();
        for item in rows {
            raw_indexes.push(item.map_err(map_sqlite_err)?);
        }

        let mut indexes = Vec::with_capacity(raw_indexes.len());
        for (index_name, unique) in raw_indexes {
            let info_pragma = format!("PRAGMA index_info({})", quote_sqlite_ident(&index_name));
            let mut info_stmt = self.conn.prepare(&info_pragma).map_err(map_sqlite_err)?;
            let info_rows = info_stmt
                .query_map([], |row| row.get::<_, Option<String>>(2))
                .map_err(map_sqlite_err)?;

            let mut columns = Vec::new();
            for col in info_rows {
                if let Some(col_name) = col.map_err(map_sqlite_err)? {
                    columns.push(col_name);
                }
            }
            indexes.push(IndexSchema {
                name: index_name,
                unique,
                columns,
            });
        }

        Ok(indexes)
    }
}

/// Returns the path to `connections.json` inside `config_dir`.
#[must_use]
pub fn connections_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(CONNECTIONS_FILE_NAME)
}

/// Loads saved connection metadata (zero plaintext secrets) from `config_dir/connections.json`.
pub fn load_connections(config_dir: &Path) -> DcResult<Vec<ConnectionConfig>> {
    let path = connections_file_path(config_dir);
    Ok(read_json_optional(&path)?.unwrap_or_default())
}

/// Atomically persists connection metadata (without any plaintext secrets) to `connections.json`.
pub fn save_connections(config_dir: &Path, connections: &[ConnectionConfig]) -> DcResult<()> {
    for conn in connections {
        validate_connection_config(conn)?;
    }
    let path = connections_file_path(config_dir);
    atomic_write_json(&path, &connections)
}

/// Inserts or updates a connection configuration by `id` and persists atomically.
pub fn upsert_connection(
    config_dir: &Path,
    connection: ConnectionConfig,
) -> DcResult<Vec<ConnectionConfig>> {
    validate_connection_config(&connection)?;
    let mut list = load_connections(config_dir)?;
    if let Some(existing) = list.iter_mut().find(|item| item.id == connection.id) {
        *existing = connection;
    } else {
        list.push(connection);
    }
    save_connections(config_dir, &list)?;
    Ok(list)
}

/// Removes a connection configuration by `id` and persists atomically.
pub fn remove_connection(
    config_dir: &Path,
    connection_id: &str,
) -> DcResult<Vec<ConnectionConfig>> {
    let mut list = load_connections(config_dir)?;
    list.retain(|item| item.id != connection_id);
    save_connections(config_dir, &list)?;
    Ok(list)
}

fn validate_connection_config(config: &ConnectionConfig) -> DcResult<()> {
    if config.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Connection id cannot be empty",
        ));
    }
    if config.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Connection name cannot be empty",
        ));
    }
    if config.path_or_host.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Connection path or host cannot be empty",
        ));
    }
    Ok(())
}

fn quote_sqlite_ident(ident: &str) -> String {
    let escaped = ident.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

fn convert_value_ref(value: ValueRef<'_>) -> SqlCellValue {
    match value {
        ValueRef::Null => SqlCellValue::Null,
        ValueRef::Integer(v) => SqlCellValue::Integer(v),
        ValueRef::Real(v) => SqlCellValue::Float(v),
        ValueRef::Text(bytes) => SqlCellValue::Text(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => SqlCellValue::Blob(encode_hex_blob(bytes)),
    }
}

fn encode_hex_blob(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(2 + bytes.len() * 2);
    out.push_str("0x");
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn elapsed_millis(started: &Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn map_sqlite_err(err: SqliteError) -> DcError {
    map_sqlite_err_with_path(err, None)
}

fn map_sqlite_err_with_path(err: SqliteError, path: Option<&Path>) -> DcError {
    let code = match &err {
        SqliteError::SqliteFailure(ffi_err, _) => match ffi_err.code {
            SqliteErrorCode::CannotOpen => DcErrorCode::NotFound,
            SqliteErrorCode::ReadOnly | SqliteErrorCode::PermissionDenied => {
                DcErrorCode::PermissionDenied
            }
            SqliteErrorCode::ConstraintViolation | SqliteErrorCode::TypeMismatch => {
                DcErrorCode::InvalidInput
            }
            SqliteErrorCode::OperationInterrupted => DcErrorCode::Cancelled,
            SqliteErrorCode::DiskFull | SqliteErrorCode::SystemIoFailure => DcErrorCode::IoError,
            _ => DcErrorCode::InvalidInput,
        },
        SqliteError::SqlInputError { .. }
        | SqliteError::InvalidQuery
        | SqliteError::InvalidParameterName(_)
        | SqliteError::InvalidParameterCount(_, _) => DcErrorCode::InvalidInput,
        SqliteError::InvalidPath(_) => DcErrorCode::InvalidPath,
        _ => DcErrorCode::Internal,
    };

    let message = err.to_string();
    match path {
        Some(p) => DcError::with_path(code, message, p),
        None => DcError::new(code, message),
    }
}
