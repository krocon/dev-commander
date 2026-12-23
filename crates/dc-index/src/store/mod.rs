mod schema;
mod search;
mod semantic;

#[cfg(test)]
mod tests;

pub use semantic::embed_pending_chunks_async;

use crate::batch_writer::{delete_file_rows, sqlite_disk_bytes, upsert_parsed_file_single};
use crate::models::{IndexProgressEvent, IndexStats};
use crate::parallel::{
    ParsedFileData, WorkerParser, current_unix_secs, extract_mtime, run_parallel_workspace_index,
};
use crate::parser::{
    DEFAULT_MAX_INDEX_FILE_BYTES, count_lines, detect_language, is_binary_bytes,
    normalize_rel_path, sha256_hex,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, OptionalExtension, params};
use schema::{configure_and_init_schema, load_max_access_seq, map_sqlite_err, query_count};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MAX_WORKER_THREADS: usize = 8;

/// Persistent SQLite + FTS5 workspace index store.
///
/// The SQLite database is stored at the caller-supplied cache path (outside the user's Git repo)
/// with WAL journaling enabled for fast concurrent reads and atomic transactional writes.
pub struct WorkspaceIndexStore {
    conn: Connection,
    db_path: Option<PathBuf>,
    worker_threads: usize,
    max_file_bytes: u64,
    access_seq: i64,
}

impl WorkspaceIndexStore {
    /// Opens (or creates) a persistent SQLite workspace index at `db_path`.
    pub fn open(db_path: &Path) -> DcResult<Self> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }
        let conn = Connection::open(db_path).map_err(|err| map_sqlite_err(err, Some(db_path)))?;
        configure_and_init_schema(&conn, Some(db_path))?;
        let access_seq = load_max_access_seq(&conn)?;
        Ok(Self {
            conn,
            db_path: Some(db_path.to_path_buf()),
            worker_threads: default_worker_threads(),
            max_file_bytes: DEFAULT_MAX_INDEX_FILE_BYTES,
            access_seq,
        })
    }

    /// Opens an ephemeral in-memory SQLite index store (useful for transient queries and tests).
    pub fn open_in_memory() -> DcResult<Self> {
        let conn = Connection::open_in_memory().map_err(|err| map_sqlite_err(err, None))?;
        configure_and_init_schema(&conn, None)?;
        Ok(Self {
            conn,
            db_path: None,
            worker_threads: default_worker_threads(),
            max_file_bytes: DEFAULT_MAX_INDEX_FILE_BYTES,
            access_seq: 0,
        })
    }

    /// Computes a deterministic cache database path for `workspace_root` inside `cache_dir`.
    pub fn default_cache_db_path(cache_dir: &Path, workspace_root: &Path) -> PathBuf {
        let canonical = workspace_root.to_string_lossy().replace('\\', "/");
        let hash = sha256_hex(canonical.as_bytes());
        let short = &hash[..16];
        cache_dir
            .join("indexes")
            .join(format!("ws-{short}.sqlite3"))
    }

    /// Returns the filesystem path of the SQLite database, or `None` for in-memory stores.
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Configures the bounded background worker thread count (clamped to `1..=8`).
    pub fn set_worker_threads(&mut self, threads: usize) {
        self.worker_threads = threads.clamp(1, MAX_WORKER_THREADS);
    }

    /// Configures the maximum individual file size (in bytes) eligible for indexing.
    pub fn set_max_file_bytes(&mut self, max_bytes: u64) {
        self.max_file_bytes = max_bytes.max(1024);
    }

    /// Indexes or incrementally refreshes an entire workspace directory using bounded
    /// streaming SQLite batch commits (100 files per transaction) so large monorepos never
    /// accumulate all file contents in RAM.
    pub fn index_workspace(
        &mut self,
        workspace_root: &Path,
        progress: Option<&dyn Fn(IndexProgressEvent)>,
    ) -> DcResult<IndexStats> {
        self.index_workspace_cancellable(workspace_root, None, progress)
    }

    /// Streaming, cooperatively cancellable workspace indexer using persistent parallel workers
    /// and pipelined deterministic SQLite batch transactions.
    pub fn index_workspace_cancellable(
        &mut self,
        workspace_root: &Path,
        cancel: Option<&AtomicBool>,
        progress: Option<&dyn Fn(IndexProgressEvent)>,
    ) -> DcResult<IndexStats> {
        run_parallel_workspace_index(
            &mut self.conn,
            self.db_path.as_deref(),
            self.worker_threads,
            self.max_file_bytes,
            &mut self.access_seq,
            workspace_root,
            cancel,
            progress,
        )
    }

    /// Incrementally re-indexes a single workspace file or cleans it up if deleted.
    ///
    /// Returns `Ok(true)` when the index state changed (inserted, updated, or removed)
    /// and `Ok(false)` when the file hash was unchanged or was already absent.
    pub fn reindex_file(&mut self, workspace_root: &Path, rel_path: &str) -> DcResult<bool> {
        let norm_rel = normalize_rel_path(rel_path);
        if norm_rel.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Relative path cannot be empty",
            ));
        }

        let abs_path =
            dc_core::resolve_confined_relative_path(workspace_root, Path::new(&norm_rel))?;
        let existing_hash: Option<String> = self
            .conn
            .query_row(
                "SELECT content_hash FROM files WHERE rel_path = ?1",
                params![&norm_rel],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        if !abs_path.exists() || !abs_path.is_file() {
            if existing_hash.is_none() {
                return Ok(false);
            }
            let tx = self
                .conn
                .transaction()
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            delete_file_rows(&tx, &norm_rel)?;
            tx.commit()
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            return Ok(true);
        }

        let meta = std::fs::metadata(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
        let size_bytes = meta.len();
        let (mtime_secs, mtime_nanos) = extract_mtime(&meta);

        if size_bytes > self.max_file_bytes {
            if existing_hash.is_some() {
                let tx = self
                    .conn
                    .transaction()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                delete_file_rows(&tx, &norm_rel)?;
                tx.commit()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                return Ok(true);
            }
            return Ok(false);
        }

        let bytes = std::fs::read(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
        if is_binary_bytes(&bytes) {
            if existing_hash.is_some() {
                let tx = self
                    .conn
                    .transaction()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                delete_file_rows(&tx, &norm_rel)?;
                tx.commit()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                return Ok(true);
            }
            return Ok(false);
        }

        let content_hash = sha256_hex(&bytes);
        let now_secs = current_unix_secs();

        if existing_hash.as_deref() == Some(content_hash.as_str()) {
            self.access_seq += 1;
            self.conn
                .execute(
                    "UPDATE files SET mtime_secs = ?1, mtime_nanos = ?2, access_seq = ?3 WHERE rel_path = ?4",
                    params![mtime_secs, mtime_nanos, self.access_seq, &norm_rel],
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            return Ok(false);
        }

        let content = String::from_utf8(bytes).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("File is not valid UTF-8: {err}"),
                &abs_path,
            )
        })?;
        let language = detect_language(&norm_rel).to_string();
        let line_count = count_lines(&content);
        let mut parser = WorkerParser::new();
        let (symbols, imports, css_vars, chunks) =
            parser.extract_all(&norm_rel, &language, &content);

        let parsed = ParsedFileData {
            rel_path: norm_rel,
            language,
            size_bytes,
            mtime_secs,
            mtime_nanos,
            content_hash,
            line_count,
            content,
            symbols,
            imports,
            css_vars,
            chunks,
            is_update: existing_hash.is_some(),
        };

        self.access_seq += 1;
        let next_seq = self.access_seq;
        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        upsert_parsed_file_single(&tx, &parsed, now_secs, next_seq, self.db_path.as_deref())?;
        tx.commit()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok(true)
    }

    /// Clears all indexed files, symbols, imports, CSS variables, and FTS5 entries cleanly.
    pub fn invalidate_caches(&mut self) -> DcResult<()> {
        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        tx.execute_batch(
            "DELETE FROM symbols;
             DELETE FROM imports;
             DELETE FROM css_vars;
             DELETE FROM files_fts;
             DELETE FROM code_chunks;
             DELETE FROM chunk_embeddings;
             DELETE FROM files;",
        )
        .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        tx.commit()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        self.access_seq = 0;
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    /// Marks `rel_path` as recently accessed for LRU cache retention.
    pub fn touch_file(&mut self, rel_path: &str) -> DcResult<bool> {
        let norm = normalize_rel_path(rel_path);
        self.access_seq += 1;
        let updated = self
            .conn
            .execute(
                "UPDATE files SET access_seq = ?1 WHERE rel_path = ?2",
                params![self.access_seq, &norm],
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok(updated > 0)
    }

    /// Evicts the least-recently-accessed indexed file entries until at most `max_entries` remain.
    ///
    /// Returns the number of evicted file records.
    pub fn enforce_lru_budget(&mut self, max_entries: usize) -> DcResult<usize> {
        let total_i64: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM files", [], |row| row.get(0))
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let total = usize::try_from(total_i64.max(0)).unwrap_or(0);
        if total <= max_entries {
            return Ok(0);
        }
        let to_evict = total - max_entries;

        let victims: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path FROM files
                     ORDER BY access_seq ASC, last_indexed_at ASC, rel_path ASC
                     LIMIT ?1",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let rows = stmt
                .query_map(
                    params![i64::try_from(to_evict).unwrap_or(i64::MAX)],
                    |row| row.get(0),
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let mut list = Vec::with_capacity(to_evict);
            for row in rows {
                list.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
            }
            list
        };

        let evicted = victims.len();
        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        for rel in &victims {
            delete_file_rows(&tx, rel)?;
        }
        tx.commit()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok(evicted)
    }

    /// Returns current aggregate table counts and database file size.
    pub fn stats(&self) -> DcResult<IndexStats> {
        self.collect_stats_counts()
    }

    fn collect_stats_counts(&self) -> DcResult<IndexStats> {
        let indexed_files = query_count(&self.conn, "SELECT COUNT(*) FROM files")?;
        let total_symbols = query_count(&self.conn, "SELECT COUNT(*) FROM symbols")?;
        let total_imports = query_count(&self.conn, "SELECT COUNT(*) FROM imports")?;
        let total_css_variables = query_count(&self.conn, "SELECT COUNT(*) FROM css_vars")?;
        let db_size_bytes = sqlite_disk_bytes(self.db_path.as_deref());

        Ok(IndexStats {
            indexed_files,
            skipped_files: 0,
            removed_files: 0,
            total_symbols,
            total_imports,
            total_css_variables,
            elapsed_ms: 0,
            db_size_bytes,
        })
    }
}

fn default_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, MAX_WORKER_THREADS))
        .unwrap_or(4)
}
