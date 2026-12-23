use crate::chunks::CodeChunkRecord;
use crate::models::IndexedFileRecord;
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, OptionalExtension};
use std::path::Path;

pub(super) fn configure_and_init_schema(conn: &Connection, db_path: Option<&Path>) -> DcResult<()> {
    // Increase page_size for brand-new databases (no-op on already-initialized DBs).
    let _ = conn.execute_batch("PRAGMA page_size = 8192;");
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -131072;
         PRAGMA mmap_size = 268435456;

         CREATE TABLE IF NOT EXISTS files (
             rel_path TEXT PRIMARY KEY,
             language TEXT NOT NULL,
             size_bytes INTEGER NOT NULL,
             mtime_secs INTEGER NOT NULL,
             mtime_nanos INTEGER NOT NULL DEFAULT 0,
             content_hash TEXT NOT NULL,
             line_count INTEGER NOT NULL,
             last_indexed_at INTEGER NOT NULL,
             access_seq INTEGER NOT NULL DEFAULT 0
         );

         CREATE TABLE IF NOT EXISTS symbols (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             rel_path TEXT NOT NULL,
             name TEXT NOT NULL,
             kind TEXT NOT NULL,
             container TEXT,
             signature TEXT NOT NULL,
             line INTEGER NOT NULL,
             column INTEGER NOT NULL,
             exported INTEGER NOT NULL,
             FOREIGN KEY (rel_path) REFERENCES files(rel_path) ON DELETE CASCADE
         );

         CREATE TABLE IF NOT EXISTS imports (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             source_path TEXT NOT NULL,
             specifier TEXT NOT NULL,
             kind TEXT NOT NULL,
             line INTEGER NOT NULL,
             imported_names_json TEXT NOT NULL,
             FOREIGN KEY (source_path) REFERENCES files(rel_path) ON DELETE CASCADE
         );

         CREATE TABLE IF NOT EXISTS css_vars (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL,
             value TEXT NOT NULL,
             rel_path TEXT NOT NULL,
             line INTEGER NOT NULL,
             selector TEXT,
             FOREIGN KEY (rel_path) REFERENCES files(rel_path) ON DELETE CASCADE
         );

         CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
             rel_path UNINDEXED,
             content,
             tokenize='unicode61 tokenchars ''_-''',
             detail=none
         );

         CREATE TABLE IF NOT EXISTS code_chunks (
             chunk_id TEXT PRIMARY KEY,
             rel_path TEXT NOT NULL,
             symbol_name TEXT,
             symbol_kind TEXT,
             start_line INTEGER NOT NULL,
             end_line INTEGER NOT NULL,
             language TEXT NOT NULL,
             content TEXT NOT NULL,
             content_hash TEXT NOT NULL,
             updated_at INTEGER NOT NULL,
             FOREIGN KEY (rel_path) REFERENCES files(rel_path) ON DELETE CASCADE
         );

         CREATE TABLE IF NOT EXISTS chunk_embeddings (
             content_hash TEXT NOT NULL,
             model TEXT NOT NULL,
             dimensions INTEGER NOT NULL,
             vector BLOB NOT NULL,
             updated_at INTEGER NOT NULL,
             PRIMARY KEY (content_hash, model)
         );

         CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
             chunk_id UNINDEXED,
             rel_path,
             symbol_name,
             content,
             content='code_chunks',
             content_rowid='rowid',
             tokenize='unicode61 tokenchars ''_-''',
             detail=column
         );

         CREATE TRIGGER IF NOT EXISTS trg_code_chunks_ai AFTER INSERT ON code_chunks BEGIN
             INSERT INTO chunks_fts(rowid, chunk_id, rel_path, symbol_name, content)
             VALUES (new.rowid, new.chunk_id, new.rel_path, coalesce(new.symbol_name, ''), new.content);
         END;

         CREATE TRIGGER IF NOT EXISTS trg_code_chunks_ad AFTER DELETE ON code_chunks BEGIN
             INSERT INTO chunks_fts(chunks_fts, rowid, chunk_id, rel_path, symbol_name, content)
             VALUES ('delete', old.rowid, old.chunk_id, old.rel_path, coalesce(old.symbol_name, ''), old.content);
         END;

         CREATE INDEX IF NOT EXISTS idx_symbols_name ON symbols(name COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_symbols_path ON symbols(rel_path);
         CREATE INDEX IF NOT EXISTS idx_imports_source ON imports(source_path);
         CREATE INDEX IF NOT EXISTS idx_css_vars_name ON css_vars(name);
         CREATE INDEX IF NOT EXISTS idx_files_access_seq ON files(access_seq);
         CREATE INDEX IF NOT EXISTS idx_code_chunks_path ON code_chunks(rel_path);
         CREATE INDEX IF NOT EXISTS idx_code_chunks_hash ON code_chunks(content_hash);
         CREATE INDEX IF NOT EXISTS idx_chunk_embeddings_model ON chunk_embeddings(model);",
    )
    .map_err(|err| map_sqlite_err(err, db_path))?;
    migrate_legacy_chunks_fts_if_needed(conn, db_path)?;
    Ok(())
}

fn migrate_legacy_chunks_fts_if_needed(conn: &Connection, db_path: Option<&Path>) -> DcResult<()> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'chunks_fts'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| map_sqlite_err(err, db_path))?;
    if let Some(def) = sql
        && !def.contains("content='code_chunks'")
    {
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS trg_code_chunks_ai;
             DROP TRIGGER IF EXISTS trg_code_chunks_ad;
             DROP TABLE IF EXISTS chunks_fts;
             CREATE VIRTUAL TABLE chunks_fts USING fts5(
                 chunk_id UNINDEXED,
                 rel_path,
                 symbol_name,
                 content,
                 content='code_chunks',
                 content_rowid='rowid',
                 tokenize='unicode61 tokenchars ''_-''',
                 detail=column
             );
             INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild');
             CREATE TRIGGER trg_code_chunks_ai AFTER INSERT ON code_chunks BEGIN
                 INSERT INTO chunks_fts(rowid, chunk_id, rel_path, symbol_name, content)
                 VALUES (new.rowid, new.chunk_id, new.rel_path, coalesce(new.symbol_name, ''), new.content);
             END;
             CREATE TRIGGER trg_code_chunks_ad AFTER DELETE ON code_chunks BEGIN
                 INSERT INTO chunks_fts(chunks_fts, rowid, chunk_id, rel_path, symbol_name, content)
                 VALUES ('delete', old.rowid, old.chunk_id, old.rel_path, coalesce(old.symbol_name, ''), old.content);
             END;",
        )
        .map_err(|err| map_sqlite_err(err, db_path))?;
    }
    Ok(())
}

pub(super) fn load_max_access_seq(conn: &Connection) -> DcResult<i64> {
    let val: Option<i64> = conn
        .query_row("SELECT MAX(access_seq) FROM files", [], |row| row.get(0))
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(val.unwrap_or(0))
}

pub(super) fn row_to_code_chunk(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeChunkRecord> {
    Ok(CodeChunkRecord {
        chunk_id: row.get(0)?,
        rel_path: row.get(1)?,
        symbol_name: row.get(2)?,
        symbol_kind: row.get(3)?,
        start_line: row.get(4)?,
        end_line: row.get(5)?,
        language: row.get(6)?,
        content: row.get(7)?,
        content_hash: row.get(8)?,
    })
}

pub(super) fn row_to_file_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<IndexedFileRecord> {
    let size_i64: i64 = row.get(2)?;
    Ok(IndexedFileRecord {
        rel_path: row.get(0)?,
        language: row.get(1)?,
        size_bytes: u64::try_from(size_i64.max(0)).unwrap_or(0),
        mtime_secs: row.get(3)?,
        content_hash: row.get(4)?,
        line_count: row.get(5)?,
        last_indexed_at: row.get(6)?,
    })
}

pub(super) fn query_count(conn: &Connection, sql: &str) -> DcResult<u64> {
    let val: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(u64::try_from(val.max(0)).unwrap_or(0))
}

pub(super) fn map_sqlite_err(err: rusqlite::Error, path: Option<&Path>) -> DcError {
    match path {
        Some(p) => DcError::with_path(DcErrorCode::IoError, format!("SQLite error: {err}"), p),
        None => DcError::new(DcErrorCode::Internal, format!("SQLite error: {err}")),
    }
}
