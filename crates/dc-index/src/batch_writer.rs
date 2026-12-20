//! Pre-prepared SQLite batch writers and bulk-index schema helpers (`crates/dc-index`).

use crate::models::IndexStats;
use crate::parallel::{ExistingFileMeta, ParsedFileData};
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, Statement, Transaction, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) struct PreparedBatchWriters<'tx> {
    files_upsert: Statement<'tx>,
    files_fts_insert: Statement<'tx>,
    sym_insert: Statement<'tx>,
    imp_insert: Statement<'tx>,
    css_insert: Statement<'tx>,
    chunk_insert: Statement<'tx>,
}

impl<'tx> PreparedBatchWriters<'tx> {
    pub(crate) fn new(tx: &'tx Transaction<'_>, db_path: Option<&Path>) -> DcResult<Self> {
        let map_err = |err| map_sqlite_err(err, db_path);
        Ok(Self {
            files_upsert: tx
                .prepare(
                    "INSERT INTO files (
                         rel_path, language, size_bytes, mtime_secs, mtime_nanos,
                         content_hash, line_count, last_indexed_at, access_seq
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(rel_path) DO UPDATE SET
                         language = excluded.language,
                         size_bytes = excluded.size_bytes,
                         mtime_secs = excluded.mtime_secs,
                         mtime_nanos = excluded.mtime_nanos,
                         content_hash = excluded.content_hash,
                         line_count = excluded.line_count,
                         last_indexed_at = excluded.last_indexed_at,
                         access_seq = excluded.access_seq",
                )
                .map_err(map_err)?,
            files_fts_insert: tx
                .prepare("INSERT INTO files_fts (rel_path, content) VALUES (?1, ?2)")
                .map_err(map_err)?,
            sym_insert: tx
                .prepare(
                    "INSERT INTO symbols (rel_path, name, kind, container, signature, line, column, exported)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(map_err)?,
            imp_insert: tx
                .prepare(
                    "INSERT INTO imports (source_path, specifier, kind, line, imported_names_json)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(map_err)?,
            css_insert: tx
                .prepare(
                    "INSERT INTO css_vars (name, value, rel_path, line, selector)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(map_err)?,
            chunk_insert: tx
                .prepare(
                    "INSERT INTO code_chunks (
                         chunk_id, rel_path, symbol_name, symbol_kind, start_line, end_line,
                         language, content, content_hash, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(map_err)?,
        })
    }

    pub(crate) fn upsert(
        &mut self,
        tx: &Transaction<'_>,
        parsed: &ParsedFileData,
        now_secs: i64,
        access_seq: i64,
        db_path: Option<&Path>,
    ) -> DcResult<()> {
        if parsed.is_update {
            delete_updated_child_rows(tx, &parsed.rel_path, db_path)?;
        }

        self.files_upsert
            .execute(params![
                &parsed.rel_path,
                &parsed.language,
                i64::try_from(parsed.size_bytes).unwrap_or(i64::MAX),
                parsed.mtime_secs,
                parsed.mtime_nanos,
                &parsed.content_hash,
                parsed.line_count,
                now_secs,
                access_seq,
            ])
            .map_err(|err| map_sqlite_err(err, db_path))?;

        self.files_fts_insert
            .execute(params![&parsed.rel_path, &parsed.content])
            .map_err(|err| map_sqlite_err(err, db_path))?;

        for sym in &parsed.symbols {
            self.sym_insert
                .execute(params![
                    &sym.rel_path,
                    &sym.name,
                    &sym.kind,
                    &sym.container,
                    &sym.signature,
                    sym.line,
                    sym.column,
                    i64::from(sym.exported),
                ])
                .map_err(|err| map_sqlite_err(err, db_path))?;
        }

        for imp in &parsed.imports {
            let names_json =
                serde_json::to_string(&imp.imported_names).unwrap_or_else(|_| "[]".to_string());
            self.imp_insert
                .execute(params![
                    &imp.source_path,
                    &imp.specifier,
                    &imp.kind,
                    imp.line,
                    &names_json,
                ])
                .map_err(|err| map_sqlite_err(err, db_path))?;
        }

        for var in &parsed.css_vars {
            self.css_insert
                .execute(params![
                    &var.name,
                    &var.value,
                    &var.rel_path,
                    var.line,
                    &var.selector,
                ])
                .map_err(|err| map_sqlite_err(err, db_path))?;
        }

        for ch in &parsed.chunks {
            self.chunk_insert
                .execute(params![
                    &ch.chunk_id,
                    &ch.rel_path,
                    &ch.symbol_name,
                    &ch.symbol_kind,
                    ch.start_line,
                    ch.end_line,
                    &ch.language,
                    &ch.content,
                    &ch.content_hash,
                    now_secs,
                ])
                .map_err(|err| map_sqlite_err(err, db_path))?;
        }

        Ok(())
    }
}

pub(crate) fn upsert_parsed_file_single(
    tx: &Transaction<'_>,
    parsed: &ParsedFileData,
    now_secs: i64,
    access_seq: i64,
    db_path: Option<&Path>,
) -> DcResult<()> {
    let mut writers = PreparedBatchWriters::new(tx, db_path)?;
    writers.upsert(tx, parsed, now_secs, access_seq, db_path)
}

pub(crate) fn delete_file_rows(tx: &Transaction<'_>, rel_path: &str) -> DcResult<()> {
    for sql in [
        "DELETE FROM files_fts WHERE rel_path = ?1",
        "DELETE FROM code_chunks WHERE rel_path = ?1",
        "DELETE FROM files WHERE rel_path = ?1",
    ] {
        tx.prepare_cached(sql)
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
    }
    Ok(())
}

fn delete_updated_child_rows(
    tx: &Transaction<'_>,
    rel_path: &str,
    db_path: Option<&Path>,
) -> DcResult<()> {
    let map_err = |err| map_sqlite_err(err, db_path);
    for sql in [
        "DELETE FROM symbols WHERE rel_path = ?1",
        "DELETE FROM imports WHERE source_path = ?1",
        "DELETE FROM css_vars WHERE rel_path = ?1",
        "DELETE FROM files_fts WHERE rel_path = ?1",
        "DELETE FROM code_chunks WHERE rel_path = ?1",
    ] {
        tx.prepare_cached(sql)
            .map_err(map_err)?
            .execute(params![rel_path])
            .map_err(map_err)?;
    }
    Ok(())
}

pub(crate) fn load_existing_file_meta(
    conn: &Connection,
) -> DcResult<HashMap<String, ExistingFileMeta>> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT rel_path, mtime_secs, mtime_nanos, size_bytes, content_hash FROM files",
        )
        .map_err(|err| map_sqlite_err(err, None))?;
    let rows = stmt
        .query_map([], |row| {
            let rel: String = row.get(0)?;
            let mtime_secs: i64 = row.get(1)?;
            let mtime_nanos: i64 = row.get(2)?;
            let size_bytes: i64 = row.get(3)?;
            let content_hash: String = row.get(4)?;
            Ok((
                rel,
                ExistingFileMeta {
                    mtime_secs,
                    mtime_nanos,
                    size_bytes: u64::try_from(size_bytes.max(0)).unwrap_or(0),
                    content_hash,
                },
            ))
        })
        .map_err(|err| map_sqlite_err(err, None))?;

    let mut map = HashMap::new();
    for row in rows {
        let (rel, meta) = row.map_err(|err| map_sqlite_err(err, None))?;
        map.insert(rel, meta);
    }
    Ok(map)
}

pub(crate) fn drop_secondary_indexes_for_bulk(
    conn: &Connection,
    db_path: Option<&Path>,
) -> DcResult<()> {
    conn.execute_batch(
        "DROP TRIGGER IF EXISTS trg_code_chunks_ai;
         DROP INDEX IF EXISTS idx_symbols_name;
         DROP INDEX IF EXISTS idx_symbols_path;
         DROP INDEX IF EXISTS idx_imports_source;
         DROP INDEX IF EXISTS idx_css_vars_name;
         DROP INDEX IF EXISTS idx_code_chunks_path;
         DROP INDEX IF EXISTS idx_code_chunks_hash;",
    )
    .map_err(|err| map_sqlite_err(err, db_path))
}

pub(crate) fn recreate_secondary_indexes(
    conn: &Connection,
    db_path: Option<&Path>,
) -> DcResult<()> {
    conn.execute_batch(
        "INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild');
         CREATE TRIGGER IF NOT EXISTS trg_code_chunks_ai AFTER INSERT ON code_chunks BEGIN
             INSERT INTO chunks_fts(rowid, chunk_id, rel_path, symbol_name, content)
             VALUES (new.rowid, new.chunk_id, new.rel_path, coalesce(new.symbol_name, ''), new.content);
         END;
         CREATE INDEX IF NOT EXISTS idx_symbols_name ON symbols(name COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_symbols_path ON symbols(rel_path);
         CREATE INDEX IF NOT EXISTS idx_imports_source ON imports(source_path);
         CREATE INDEX IF NOT EXISTS idx_css_vars_name ON css_vars(name);
         CREATE INDEX IF NOT EXISTS idx_code_chunks_path ON code_chunks(rel_path);
         CREATE INDEX IF NOT EXISTS idx_code_chunks_hash ON code_chunks(content_hash);",
    )
    .map_err(|err| map_sqlite_err(err, db_path))
}

pub(crate) fn sqlite_disk_bytes(db_path: Option<&Path>) -> u64 {
    let Some(path) = db_path else {
        return 0;
    };
    let main_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut wal_os = path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let wal_bytes = std::fs::metadata(PathBuf::from(wal_os))
        .map(|m| m.len())
        .unwrap_or(0);
    main_bytes.saturating_add(wal_bytes)
}

pub(crate) fn collect_index_stats(
    conn: &Connection,
    db_path: Option<&Path>,
    indexed_files: u64,
    skipped_files: u64,
    removed_files: u64,
    elapsed_ms: u64,
) -> DcResult<IndexStats> {
    let total_symbols = query_count(conn, "SELECT COUNT(*) FROM symbols")?;
    let total_imports = query_count(conn, "SELECT COUNT(*) FROM imports")?;
    let total_css_variables = query_count(conn, "SELECT COUNT(*) FROM css_vars")?;
    let db_size_bytes = sqlite_disk_bytes(db_path);
    Ok(IndexStats {
        indexed_files,
        skipped_files,
        removed_files,
        total_symbols,
        total_imports,
        total_css_variables,
        elapsed_ms,
        db_size_bytes,
    })
}

fn query_count(conn: &Connection, sql: &str) -> DcResult<u64> {
    let val: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(u64::try_from(val.max(0)).unwrap_or(0))
}

pub(crate) fn map_sqlite_err(err: rusqlite::Error, path: Option<&Path>) -> DcError {
    match path {
        Some(p) => DcError::with_path(DcErrorCode::IoError, format!("SQLite error: {err}"), p),
        None => DcError::new(DcErrorCode::Internal, format!("SQLite error: {err}")),
    }
}
