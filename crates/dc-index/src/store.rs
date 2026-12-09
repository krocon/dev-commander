use crate::chunks::{CodeChunkRecord, extract_code_chunks};
use crate::embeddings::{
    EmbeddingConfig, EmbeddingProviderKind, MAX_EXACT_VECTOR_SCAN_CHUNKS, SemanticIndexMode,
    SemanticIndexStatus, decode_vector_f32, embed_texts, encode_vector_f32,
};
use crate::hybrid::score_cosine_f64;
use crate::models::{
    CssVariableRecord, FullTextQueryHit, ImportEdgeRecord, IndexProgressEvent, IndexStats,
    IndexedFileRecord, IndexedSymbol, SymbolQueryHit,
};
use crate::parser::{
    DEFAULT_MAX_INDEX_FILE_BYTES, count_lines, detect_language, extract_css_variables,
    extract_imports, extract_symbols, is_binary_bytes, normalize_rel_path, sha256_hex,
    walk_workspace_paths,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_WORKER_THREADS: usize = 8;
const STREAM_COMMIT_BATCH_SIZE: usize = 100;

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

#[derive(Debug, Clone)]
struct ExistingFileMeta {
    mtime_secs: i64,
    mtime_nanos: i64,
    size_bytes: u64,
    content_hash: String,
}

#[derive(Debug)]
struct ParsedFileData {
    rel_path: String,
    language: String,
    size_bytes: u64,
    mtime_secs: i64,
    mtime_nanos: i64,
    content_hash: String,
    line_count: u32,
    content: String,
    symbols: Vec<IndexedSymbol>,
    imports: Vec<ImportEdgeRecord>,
    css_vars: Vec<CssVariableRecord>,
    chunks: Vec<CodeChunkRecord>,
    is_update: bool,
}

enum WorkerItemOutcome {
    Unchanged,
    SkippedBinaryOrLarge(String),
    Indexed(Box<ParsedFileData>),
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

    /// Streaming, cooperatively cancellable workspace indexer committing in bounded batches
    /// of 100 files per SQLite transaction.
    pub fn index_workspace_cancellable(
        &mut self,
        workspace_root: &Path,
        cancel: Option<&AtomicBool>,
        progress: Option<&dyn Fn(IndexProgressEvent)>,
    ) -> DcResult<IndexStats> {
        let started = Instant::now();
        emit_progress(progress, "scanning", 0, 0, None, started);

        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                "Workspace indexing cancelled",
            ));
        }

        let discovered = walk_workspace_paths(workspace_root)?;
        let total_files = u64::try_from(discovered.len()).unwrap_or(u64::MAX);
        let existing = load_existing_file_meta(&self.conn)?;

        let mut discovered_set = HashSet::with_capacity(discovered.len());
        for (rel, _) in &discovered {
            discovered_set.insert(rel.as_str());
        }

        let removed_missing: Vec<String> = existing
            .keys()
            .filter(|rel| !discovered_set.contains(rel.as_str()))
            .cloned()
            .collect();

        let now_secs = current_unix_secs();
        let mut next_seq = self.access_seq;
        let mut indexed_count: u64 = 0;
        let mut skipped_files: u64 = 0;
        let mut removed_count: u64 = u64::try_from(removed_missing.len()).unwrap_or(u64::MAX);
        let mut processed_files: u64 = 0;
        let max_file_bytes = self.max_file_bytes;

        if !removed_missing.is_empty() {
            let tx = self
                .conn
                .transaction()
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            for rel in &removed_missing {
                delete_file_rows(&tx, rel)?;
            }
            tx.commit()
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        }

        // Stream parse + SQLite commit in bounded 100-file batches so peak RAM stays flat!
        for batch in discovered.chunks(STREAM_COMMIT_BATCH_SIZE) {
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                self.access_seq = next_seq;
                return Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "Workspace indexing cancelled",
                ));
            }

            let worker_count = self.worker_threads.min(batch.len().max(1));
            let chunk_len = batch.len().div_ceil(worker_count);

            let batch_outcomes: Vec<Vec<WorkerItemOutcome>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(worker_count);
                for slice in batch.chunks(chunk_len) {
                    let existing_ref = &existing;
                    handles.push(scope.spawn(move || {
                        let mut local = Vec::with_capacity(slice.len());
                        for (rel, abs) in slice {
                            local.push(process_file_for_index(
                                rel,
                                abs,
                                existing_ref.get(rel.as_str()),
                                max_file_bytes,
                            ));
                        }
                        local
                    }));
                }

                let mut collected = Vec::with_capacity(handles.len());
                for handle in handles {
                    if let Ok(items) = handle.join() {
                        collected.push(items);
                    }
                }
                collected
            });

            let mut batch_parsed: Vec<ParsedFileData> = Vec::with_capacity(batch.len());
            let mut batch_removed: Vec<String> = Vec::new();

            for group in batch_outcomes {
                for outcome in group {
                    processed_files += 1;
                    match outcome {
                        WorkerItemOutcome::Unchanged => {
                            skipped_files += 1;
                        }
                        WorkerItemOutcome::SkippedBinaryOrLarge(rel) => {
                            skipped_files += 1;
                            if existing.contains_key(&rel) {
                                batch_removed.push(rel);
                                removed_count += 1;
                            }
                        }
                        WorkerItemOutcome::Indexed(data) => {
                            batch_parsed.push(*data);
                        }
                    }
                }
            }

            if !batch_parsed.is_empty() || !batch_removed.is_empty() {
                let tx = self
                    .conn
                    .transaction()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                for rel in &batch_removed {
                    delete_file_rows(&tx, rel)?;
                }
                for parsed in &batch_parsed {
                    next_seq += 1;
                    indexed_count += 1;
                    upsert_parsed_file(&tx, parsed, now_secs, next_seq)?;
                }
                tx.commit()
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            }
            // `batch_parsed` drops immediately at end of loop iteration, keeping RAM bounded.

            let last_file = batch.last().map(|(rel, _)| rel.clone());
            emit_progress(
                progress,
                "indexing",
                processed_files,
                total_files,
                last_file,
                started,
            );
        }

        self.access_seq = next_seq;

        let mut stats = self.collect_stats_counts()?;
        stats.indexed_files = indexed_count;
        stats.skipped_files = skipped_files;
        stats.removed_files = removed_count;
        stats.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        emit_progress(
            progress,
            "complete",
            total_files,
            total_files,
            None,
            started,
        );
        Ok(stats)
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
        let symbols = extract_symbols(&norm_rel, &language, &content);
        let imports = extract_imports(&norm_rel, &language, &content);
        let css_vars = extract_css_variables(&norm_rel, &language, &content);
        let chunks = extract_code_chunks(&norm_rel, &language, &content);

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
        upsert_parsed_file(&tx, &parsed, now_secs, next_seq)?;
        tx.commit()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok(true)
    }

    /// Searches indexed file paths using case-insensitive substring and subsequence scoring.
    pub fn search_files(&self, query: &str, limit: usize) -> DcResult<Vec<IndexedFileRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                     FROM files
                     ORDER BY rel_path ASC
                     LIMIT ?1",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let rows = stmt
                .query_map(
                    params![i64::try_from(limit).unwrap_or(i64::MAX)],
                    row_to_file_record,
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
            }
            return Ok(out);
        }

        let like_pattern = format!("%{}%", escape_like(&q));
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                 FROM files
                 WHERE lower(rel_path) LIKE ?1 ESCAPE '\\'
                 ORDER BY rel_path ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(params![&like_pattern], row_to_file_record)
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut scored: Vec<(f64, IndexedFileRecord)> = Vec::new();
        for row in rows {
            let rec = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let score = score_path_match(&rec.rel_path, &q);
            scored.push((score, rec));
        }

        // Fall back to subsequence fuzzy matching when direct substring returned nothing.
        if scored.is_empty() {
            let mut all_stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                     FROM files",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let all_rows = all_stmt
                .query_map([], row_to_file_record)
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            for row in all_rows {
                let rec = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                if let Some(score) = subsequence_score(&rec.rel_path.to_ascii_lowercase(), &q) {
                    scored.push((score, rec));
                }
            }
        }

        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.rel_path.len().cmp(&b.1.rel_path.len()))
                .then_with(|| a.1.rel_path.cmp(&b.1.rel_path))
        });
        scored.truncate(limit);
        Ok(scored.into_iter().map(|(_, rec)| rec).collect())
    }

    /// Searches indexed AST/source symbols by name with exact/prefix/camelCase ranking.
    pub fn search_symbols(&self, query: &str, limit: usize) -> DcResult<Vec<SymbolQueryHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let q = query.trim();
        if q.is_empty() {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, name, kind, container, signature, line, column, exported
                     FROM symbols
                     ORDER BY exported DESC, name ASC, rel_path ASC
                     LIMIT ?1",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let rows = stmt
                .query_map(params![i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
                    Ok(SymbolQueryHit {
                        rel_path: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        container: row.get(3)?,
                        signature: row.get(4)?,
                        line: row.get(5)?,
                        column: row.get(6)?,
                        exported: row.get::<_, i64>(7)? != 0,
                        score: 1.0,
                    })
                })
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
            }
            return Ok(out);
        }

        let q_lower = q.to_ascii_lowercase();
        // Subsequence LIKE pattern (`%w%f%s%`) allows CamelCase initials (`"WFS"` -> `WorkspaceFileStore`),
        // prefix, and substring matches to pass SQL pre-filtering before exact scoring!
        let like_pattern = build_subsequence_like_pattern(&q_lower);
        let candidate_limit = i64::try_from(limit.saturating_mul(50).max(1000)).unwrap_or(5000);

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, name, kind, container, signature, line, column, exported
                 FROM symbols
                 WHERE lower(name) LIKE ?1 ESCAPE '\\'
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(params![&like_pattern, candidate_limit], |row| {
                let rel_path: String = row.get(0)?;
                let name: String = row.get(1)?;
                let kind: String = row.get(2)?;
                let container: Option<String> = row.get(3)?;
                let signature: String = row.get(4)?;
                let line: u32 = row.get(5)?;
                let column: u32 = row.get(6)?;
                let exported: bool = row.get::<_, i64>(7)? != 0;
                Ok(SymbolQueryHit {
                    rel_path,
                    name,
                    kind,
                    container,
                    signature,
                    line,
                    column,
                    exported,
                    score: 0.0,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut hits = Vec::new();
        for row in rows {
            let mut hit = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let score = score_symbol_match(&hit.name, q, &q_lower, hit.exported);
            if score > 0.0 {
                hit.score = score;
                hits.push(hit);
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.rel_path.cmp(&b.rel_path))
                .then_with(|| a.line.cmp(&b.line))
        });
        hits.truncate(limit);
        Ok(hits)
    }

    /// Executes a ranked full-text search using SQLite FTS5 (`files_fts`).
    pub fn search_fulltext(&self, query: &str, limit: usize) -> DcResult<Vec<FullTextQueryHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let terms = tokenize_fts_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let fts_expr = terms
            .iter()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT fts.rel_path, f.language, fts.content, bm25(files_fts) AS rank
                 FROM files_fts fts
                 JOIN files f ON f.rel_path = fts.rel_path
                 WHERE files_fts MATCH ?1
                 ORDER BY rank ASC, fts.rel_path ASC
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(
                params![&fts_expr, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| {
                    let rel_path: String = row.get(0)?;
                    let language: String = row.get(1)?;
                    let content: String = row.get(2)?;
                    let rank: f64 = row.get(3)?;
                    Ok((rel_path, language, content, rank))
                },
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let lower_terms: Vec<String> = terms.iter().map(|t| t.to_ascii_lowercase()).collect();
        let mut hits = Vec::new();
        for row in rows {
            let (rel_path, language, content, rank) =
                row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let (line, snippet) = find_first_matching_line(&content, &lower_terms);
            let score = (-rank).max(0.0) + 1.0;
            hits.push(FullTextQueryHit {
                rel_path,
                language,
                line,
                snippet,
                score,
            });
        }
        Ok(hits)
    }

    /// Lists all indexed import/export/module edges ordered deterministically.
    pub fn list_imports(&self) -> DcResult<Vec<ImportEdgeRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT source_path, specifier, kind, line, imported_names_json
                 FROM imports
                 ORDER BY source_path ASC, line ASC, specifier ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map([], |row| {
                let source_path: String = row.get(0)?;
                let specifier: String = row.get(1)?;
                let kind: String = row.get(2)?;
                let line: u32 = row.get(3)?;
                let names_json: String = row.get(4)?;
                let imported_names: Vec<String> =
                    serde_json::from_str(&names_json).unwrap_or_default();
                Ok(ImportEdgeRecord {
                    source_path,
                    specifier,
                    kind,
                    line,
                    imported_names,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all indexed file records ordered by `rel_path`.
    pub fn list_files(&self) -> DcResult<Vec<IndexedFileRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                 FROM files
                 ORDER BY rel_path ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map([], row_to_file_record)
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all symbols extracted for a specific normalized relative path.
    pub fn list_symbols_for_file(&self, rel_path: &str) -> DcResult<Vec<IndexedSymbol>> {
        let norm = normalize_rel_path(rel_path);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, name, kind, container, signature, line, column, exported
                 FROM symbols
                 WHERE rel_path = ?1
                 ORDER BY line ASC, column ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![&norm], |row| {
                Ok(IndexedSymbol {
                    rel_path: row.get(0)?,
                    name: row.get(1)?,
                    kind: row.get(2)?,
                    container: row.get(3)?,
                    signature: row.get(4)?,
                    line: row.get(5)?,
                    column: row.get(6)?,
                    exported: row.get::<_, i64>(7)? != 0,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Finds all definitions of a CSS custom property (accepts `--name` or `name`).
    pub fn find_css_variable(&self, name: &str) -> DcResult<Vec<CssVariableRecord>> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let normalized = if trimmed.starts_with("--") {
            trimmed.to_string()
        } else {
            format!("--{trimmed}")
        };
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT name, value, rel_path, line, selector
                 FROM css_vars
                 WHERE name = ?1
                 ORDER BY rel_path ASC, line ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![&normalized], |row| {
                Ok(CssVariableRecord {
                    name: row.get(0)?,
                    value: row.get(1)?,
                    rel_path: row.get(2)?,
                    line: row.get(3)?,
                    selector: row.get(4)?,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all indexed CSS custom property definitions across the workspace.
    pub fn list_css_variables(&self) -> DcResult<Vec<CssVariableRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT name, value, rel_path, line, selector
                 FROM css_vars
                 ORDER BY name ASC, rel_path ASC, line ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CssVariableRecord {
                    name: row.get(0)?,
                    value: row.get(1)?,
                    rel_path: row.get(2)?,
                    line: row.get(3)?,
                    selector: row.get(4)?,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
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
             DELETE FROM chunks_fts;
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
        let db_size_bytes = self
            .db_path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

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

    /// Lists all extracted semantic code chunks for `rel_path` ordered by line number.
    pub fn list_chunks_for_file(&self, rel_path: &str) -> DcResult<Vec<CodeChunkRecord>> {
        let norm = normalize_rel_path(rel_path);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT chunk_id, rel_path, symbol_name, symbol_kind, start_line, end_line, language, content, content_hash
                 FROM code_chunks
                 WHERE rel_path = ?1
                 ORDER BY start_line ASC, chunk_id ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![&norm], row_to_code_chunk)
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Retrieves a single code chunk by `chunk_id`.
    pub fn get_chunk_by_id(&self, chunk_id: &str) -> DcResult<Option<CodeChunkRecord>> {
        self.conn
            .query_row(
                "SELECT chunk_id, rel_path, symbol_name, symbol_kind, start_line, end_line, language, content, content_hash
                 FROM code_chunks
                 WHERE chunk_id = ?1",
                params![chunk_id],
                row_to_code_chunk,
            )
            .optional()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))
    }

    /// Executes chunk-level FTS5 BM25 search over `chunks_fts`.
    pub fn search_chunks_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> DcResult<Vec<(CodeChunkRecord, f64)>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let terms = tokenize_fts_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let fts_expr = terms
            .iter()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" OR ");

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT c.chunk_id, c.rel_path, c.symbol_name, c.symbol_kind, c.start_line, c.end_line,
                        c.language, c.content, c.content_hash, bm25(chunks_fts) AS rank
                 FROM chunks_fts fts
                 JOIN code_chunks c ON c.chunk_id = fts.chunk_id
                 WHERE chunks_fts MATCH ?1
                 ORDER BY rank ASC, c.rel_path ASC, c.start_line ASC
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(
                params![&fts_expr, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| {
                    let chunk = row_to_code_chunk(row)?;
                    let rank: f64 = row.get(9)?;
                    Ok((chunk, (-rank).max(0.0) + 1.0))
                },
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Returns distinct `(content_hash, embed_input)` pairs that do not yet have a stored
    /// embedding for `model` (content-hash deduplication).
    pub fn list_unembedded_chunks(
        &self,
        model: &str,
        limit: usize,
    ) -> DcResult<Vec<(String, String)>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT c.content_hash, c.rel_path, c.symbol_name, c.language, c.content
                 FROM code_chunks c
                 LEFT JOIN chunk_embeddings e
                   ON e.content_hash = c.content_hash AND e.model = ?1
                 WHERE e.content_hash IS NULL
                 GROUP BY c.content_hash
                 ORDER BY c.rel_path ASC, c.start_line ASC
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(
                params![model, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| {
                    let hash: String = row.get(0)?;
                    let rel_path: String = row.get(1)?;
                    let sym: Option<String> = row.get(2)?;
                    let lang: String = row.get(3)?;
                    let content: String = row.get(4)?;
                    let input = match sym {
                        Some(s) if !s.is_empty() => {
                            format!("file: {rel_path}\nlanguage: {lang}\nsymbol: {s}\n\n{content}")
                        }
                        _ => format!("file: {rel_path}\nlanguage: {lang}\n\n{content}"),
                    };
                    Ok((hash, input))
                },
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Persists a batch of `(content_hash, vector)` embeddings for `model` atomically.
    pub fn store_chunk_embeddings(
        &mut self,
        model: &str,
        entries: &[(String, Vec<f32>)],
    ) -> DcResult<usize> {
        if entries.is_empty() {
            return Ok(0);
        }
        let now_secs = current_unix_secs();
        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO chunk_embeddings (content_hash, model, dimensions, vector, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(content_hash, model) DO UPDATE SET
                         dimensions = excluded.dimensions,
                         vector = excluded.vector,
                         updated_at = excluded.updated_at",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            for (hash, vec) in entries {
                if vec.is_empty() {
                    continue;
                }
                let blob = encode_vector_f32(vec);
                let dims = i64::try_from(vec.len()).unwrap_or(0);
                stmt.execute(params![hash, model, dims, blob, now_secs])
                    .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            }
        }
        tx.commit()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok(entries.len())
    }

    /// Returns `(total_chunks, embedded_chunks_for_model, dimensions)`.
    pub fn chunk_embedding_counts(&self, model: &str) -> DcResult<(u64, u64, u32)> {
        let total_chunks = query_count(&self.conn, "SELECT COUNT(*) FROM code_chunks")?;
        let embedded_i64: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*)
                 FROM code_chunks c
                 JOIN chunk_embeddings e
                   ON e.content_hash = c.content_hash AND e.model = ?1",
                params![model],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let dims_opt: Option<i64> = self
            .conn
            .query_row(
                "SELECT dimensions FROM chunk_embeddings WHERE model = ?1 LIMIT 1",
                params![model],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        Ok((
            total_chunks,
            u64::try_from(embedded_i64.max(0)).unwrap_or(0),
            u32::try_from(dims_opt.unwrap_or(0).max(0)).unwrap_or(0),
        ))
    }

    /// Computes honest [`SemanticIndexStatus`] reflecting real SQLite chunk/vector counts.
    pub fn semantic_status(
        &self,
        config: &EmbeddingConfig,
        last_error: Option<&str>,
    ) -> DcResult<SemanticIndexStatus> {
        let (total_chunks, embedded_chunks, vector_dimensions) =
            self.chunk_embedding_counts(&config.model)?;
        let pending_chunks = total_chunks.saturating_sub(embedded_chunks);
        let config_valid =
            config.provider != EmbeddingProviderKind::Disabled && config.validate().is_ok();
        let mode = if config_valid && embedded_chunks > 0 {
            SemanticIndexMode::Hybrid
        } else {
            SemanticIndexMode::Fts5Only
        };
        let reason = if let Some(err) = last_error.filter(|s| !s.trim().is_empty()) {
            err.to_string()
        } else if config.provider == EmbeddingProviderKind::Disabled {
            "Embeddings disabled — using FTS5 + symbol + import-graph retrieval.".to_string()
        } else if let Err(err) = config.validate() {
            err.message
        } else if total_chunks == 0 {
            "No code chunks indexed yet — run Rebuild Index.".to_string()
        } else if embedded_chunks == 0 {
            format!(
                "No vector embeddings stored yet for '{}' ({}) — using FTS5 + import-graph until embedded.",
                config.model,
                config.provider.label()
            )
        } else if pending_chunks > 0 {
            format!(
                "Hybrid active ({embedded_chunks}/{total_chunks} chunks embedded with '{}').",
                config.model
            )
        } else {
            format!(
                "Hybrid active (FTS5 + {} vectors + import graph, model '{}').",
                embedded_chunks, config.model
            )
        };

        Ok(SemanticIndexStatus {
            mode,
            provider: config.provider,
            model: config.model.clone(),
            cloud_consent: config.cloud_embeddings_consent,
            total_chunks,
            embedded_chunks,
            pending_chunks,
            vector_dimensions,
            exact_scan_limit: u64::try_from(MAX_EXACT_VECTOR_SCAN_CHUNKS).unwrap_or(50_000),
            reason,
        })
    }

    /// Scans all embedded chunks for `model` matching `path_filter`, returning top-`limit` `(chunk_id, cosine)` pairs.
    pub fn scan_all_chunk_vectors<F>(
        &self,
        model: &str,
        query_vec: &[f32],
        limit: usize,
        path_filter: F,
    ) -> DcResult<Vec<(String, f64)>>
    where
        F: Fn(&str) -> bool,
    {
        if limit == 0 || query_vec.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT c.chunk_id, c.rel_path, e.vector
                 FROM code_chunks c
                 JOIN chunk_embeddings e
                   ON e.content_hash = c.content_hash AND e.model = ?1",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![model], |row| {
                let chunk_id: String = row.get(0)?;
                let rel_path: String = row.get(1)?;
                let blob: Vec<u8> = row.get(2)?;
                Ok((chunk_id, rel_path, blob))
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut scored = Vec::new();
        for row in rows {
            let (chunk_id, rel_path, blob) =
                row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            if !path_filter(&rel_path) {
                continue;
            }
            if let Some(vec) = decode_vector_f32(&blob) {
                let sim = score_cosine_f64(query_vec, &vec);
                if sim > 0.0 {
                    scored.push((chunk_id, sim));
                }
            }
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(limit);
        Ok(scored)
    }

    /// Scores a pre-filtered set of `chunk_ids` by cosine similarity against `query_vec`
    /// (used when total chunk count exceeds [`MAX_EXACT_VECTOR_SCAN_CHUNKS`]).
    pub fn score_chunk_ids_by_vector(
        &self,
        model: &str,
        chunk_ids: &[String],
        query_vec: &[f32],
    ) -> DcResult<Vec<(String, f64)>> {
        if chunk_ids.is_empty() || query_vec.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT e.vector
                 FROM code_chunks c
                 JOIN chunk_embeddings e
                   ON e.content_hash = c.content_hash AND e.model = ?1
                 WHERE c.chunk_id = ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut scored = Vec::with_capacity(chunk_ids.len());
        for cid in chunk_ids {
            let blob_opt: Option<Vec<u8>> = stmt
                .query_row(params![model, cid], |row| row.get(0))
                .optional()
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            if let Some(blob) = blob_opt
                && let Some(vec) = decode_vector_f32(&blob)
            {
                let sim = score_cosine_f64(query_vec, &vec);
                if sim > 0.0 {
                    scored.push((cid.clone(), sim));
                }
            }
        }
        Ok(scored)
    }
}

/// Embeds all unembedded distinct chunk content hashes in `db_path` in batches, skipping
/// unchanged chunks whose `content_hash` already exists for `config.model`.
///
/// Returns `(embedded_new_hashes, total_requests_sent)`.
pub async fn embed_pending_chunks_async(
    db_path: &Path,
    config: &EmbeddingConfig,
    api_key: Option<&str>,
    max_chunks: Option<usize>,
) -> DcResult<(usize, usize)> {
    if config.provider == EmbeddingProviderKind::Disabled {
        return Ok((0, 0));
    }
    config.validate()?;

    let batch_size = config.batch_size.clamp(1, 128);
    let model = config.model.clone();
    let db_owned = db_path.to_path_buf();
    let fetch_limit = max_chunks.unwrap_or(5_000);

    let pending: Vec<(String, String)> = tokio::task::spawn_blocking(move || {
        let store = WorkspaceIndexStore::open(&db_owned)?;
        store.list_unembedded_chunks(&model, fetch_limit)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Embed scan failed: {err}")))??;

    if pending.is_empty() {
        return Ok((0, 0));
    }

    let mut embedded_total = 0usize;
    let mut batches_sent = 0usize;
    for chunk_batch in pending.chunks(batch_size) {
        let texts: Vec<String> = chunk_batch.iter().map(|(_, t)| t.clone()).collect();
        let vectors = embed_texts(config, &texts, api_key).await?;
        batches_sent += 1;

        let pairs: Vec<(String, Vec<f32>)> = chunk_batch
            .iter()
            .zip(vectors)
            .map(|((hash, _), vec)| (hash.clone(), vec))
            .collect();
        let count = pairs.len();
        let db_write = db_path.to_path_buf();
        let model_write = config.model.clone();
        tokio::task::spawn_blocking(move || {
            let mut store = WorkspaceIndexStore::open(&db_write)?;
            store.store_chunk_embeddings(&model_write, &pairs)
        })
        .await
        .map_err(|err| {
            DcError::new(DcErrorCode::Internal, format!("Embed write failed: {err}"))
        })??;
        embedded_total += count;
    }

    Ok((embedded_total, batches_sent))
}

fn configure_and_init_schema(conn: &Connection, db_path: Option<&Path>) -> DcResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -32000;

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
             tokenize='unicode61 tokenchars ''_-'''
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
             tokenize='unicode61 tokenchars ''_-'''
         );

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
    Ok(())
}

fn load_max_access_seq(conn: &Connection) -> DcResult<i64> {
    let val: Option<i64> = conn
        .query_row("SELECT MAX(access_seq) FROM files", [], |row| row.get(0))
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(val.unwrap_or(0))
}

fn load_existing_file_meta(conn: &Connection) -> DcResult<HashMap<String, ExistingFileMeta>> {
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

fn process_file_for_index(
    rel: &str,
    abs: &Path,
    existing: Option<&ExistingFileMeta>,
    max_file_bytes: u64,
) -> WorkerItemOutcome {
    let Ok(meta) = std::fs::metadata(abs) else {
        return WorkerItemOutcome::SkippedBinaryOrLarge(rel.to_string());
    };
    let size_bytes = meta.len();
    if size_bytes > max_file_bytes {
        return WorkerItemOutcome::SkippedBinaryOrLarge(rel.to_string());
    }
    let (mtime_secs, mtime_nanos) = extract_mtime(&meta);

    if let Some(prev) = existing
        && prev.size_bytes == size_bytes
        && prev.mtime_secs == mtime_secs
        && prev.mtime_nanos == mtime_nanos
        && mtime_nanos != 0
    {
        return WorkerItemOutcome::Unchanged;
    }

    let Ok(bytes) = std::fs::read(abs) else {
        return WorkerItemOutcome::SkippedBinaryOrLarge(rel.to_string());
    };
    if is_binary_bytes(&bytes) {
        return WorkerItemOutcome::SkippedBinaryOrLarge(rel.to_string());
    }
    let content_hash = sha256_hex(&bytes);
    if let Some(prev) = existing
        && prev.content_hash == content_hash
    {
        return WorkerItemOutcome::Unchanged;
    }

    let Ok(content) = String::from_utf8(bytes) else {
        return WorkerItemOutcome::SkippedBinaryOrLarge(rel.to_string());
    };
    let language = detect_language(rel).to_string();
    let line_count = count_lines(&content);
    let symbols = extract_symbols(rel, &language, &content);
    let imports = extract_imports(rel, &language, &content);
    let css_vars = extract_css_variables(rel, &language, &content);
    let chunks = extract_code_chunks(rel, &language, &content);

    WorkerItemOutcome::Indexed(Box::new(ParsedFileData {
        rel_path: rel.to_string(),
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
        is_update: existing.is_some(),
    }))
}

fn delete_file_rows(tx: &Transaction<'_>, rel_path: &str) -> DcResult<()> {
    tx.prepare_cached("DELETE FROM files_fts WHERE rel_path = ?1")
        .map_err(|err| map_sqlite_err(err, None))?
        .execute(params![rel_path])
        .map_err(|err| map_sqlite_err(err, None))?;
    tx.prepare_cached(
        "DELETE FROM chunks_fts WHERE chunk_id IN (SELECT chunk_id FROM code_chunks WHERE rel_path = ?1)",
    )
    .map_err(|err| map_sqlite_err(err, None))?
    .execute(params![rel_path])
    .map_err(|err| map_sqlite_err(err, None))?;
    tx.prepare_cached("DELETE FROM code_chunks WHERE rel_path = ?1")
        .map_err(|err| map_sqlite_err(err, None))?
        .execute(params![rel_path])
        .map_err(|err| map_sqlite_err(err, None))?;
    tx.prepare_cached("DELETE FROM files WHERE rel_path = ?1")
        .map_err(|err| map_sqlite_err(err, None))?
        .execute(params![rel_path])
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(())
}

fn upsert_parsed_file(
    tx: &Transaction<'_>,
    parsed: &ParsedFileData,
    now_secs: i64,
    access_seq: i64,
) -> DcResult<()> {
    if parsed.is_update {
        tx.prepare_cached("DELETE FROM symbols WHERE rel_path = ?1")
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![&parsed.rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
        tx.prepare_cached("DELETE FROM imports WHERE source_path = ?1")
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![&parsed.rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
        tx.prepare_cached("DELETE FROM css_vars WHERE rel_path = ?1")
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![&parsed.rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
        tx.prepare_cached("DELETE FROM files_fts WHERE rel_path = ?1")
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![&parsed.rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
        tx.prepare_cached(
            "DELETE FROM chunks_fts WHERE chunk_id IN (SELECT chunk_id FROM code_chunks WHERE rel_path = ?1)",
        )
        .map_err(|err| map_sqlite_err(err, None))?
        .execute(params![&parsed.rel_path])
        .map_err(|err| map_sqlite_err(err, None))?;
        tx.prepare_cached("DELETE FROM code_chunks WHERE rel_path = ?1")
            .map_err(|err| map_sqlite_err(err, None))?
            .execute(params![&parsed.rel_path])
            .map_err(|err| map_sqlite_err(err, None))?;
    }

    tx.prepare_cached(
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
    .map_err(|err| map_sqlite_err(err, None))?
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
    .map_err(|err| map_sqlite_err(err, None))?;

    tx.prepare_cached("INSERT INTO files_fts (rel_path, content) VALUES (?1, ?2)")
        .map_err(|err| map_sqlite_err(err, None))?
        .execute(params![&parsed.rel_path, &parsed.content])
        .map_err(|err| map_sqlite_err(err, None))?;

    if !parsed.symbols.is_empty() {
        let mut sym_stmt = tx
            .prepare_cached(
                "INSERT INTO symbols (rel_path, name, kind, container, signature, line, column, exported)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .map_err(|err| map_sqlite_err(err, None))?;
        for sym in &parsed.symbols {
            sym_stmt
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
                .map_err(|err| map_sqlite_err(err, None))?;
        }
    }

    if !parsed.imports.is_empty() {
        let mut imp_stmt = tx
            .prepare_cached(
                "INSERT INTO imports (source_path, specifier, kind, line, imported_names_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(|err| map_sqlite_err(err, None))?;
        for imp in &parsed.imports {
            let names_json =
                serde_json::to_string(&imp.imported_names).unwrap_or_else(|_| "[]".to_string());
            imp_stmt
                .execute(params![
                    &imp.source_path,
                    &imp.specifier,
                    &imp.kind,
                    imp.line,
                    &names_json,
                ])
                .map_err(|err| map_sqlite_err(err, None))?;
        }
    }

    if !parsed.css_vars.is_empty() {
        let mut css_stmt = tx
            .prepare_cached(
                "INSERT INTO css_vars (name, value, rel_path, line, selector)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(|err| map_sqlite_err(err, None))?;
        for var in &parsed.css_vars {
            css_stmt
                .execute(params![
                    &var.name,
                    &var.value,
                    &var.rel_path,
                    var.line,
                    &var.selector,
                ])
                .map_err(|err| map_sqlite_err(err, None))?;
        }
    }

    if !parsed.chunks.is_empty() {
        let mut chunk_stmt = tx
            .prepare_cached(
                "INSERT INTO code_chunks (
                     chunk_id, rel_path, symbol_name, symbol_kind, start_line, end_line,
                     language, content, content_hash, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )
            .map_err(|err| map_sqlite_err(err, None))?;
        let mut chunk_fts_stmt = tx
            .prepare_cached(
                "INSERT INTO chunks_fts (chunk_id, rel_path, symbol_name, content)
                 VALUES (?1, ?2, ?3, ?4)",
            )
            .map_err(|err| map_sqlite_err(err, None))?;
        for ch in &parsed.chunks {
            chunk_stmt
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
                .map_err(|err| map_sqlite_err(err, None))?;
            chunk_fts_stmt
                .execute(params![
                    &ch.chunk_id,
                    &ch.rel_path,
                    ch.symbol_name.as_deref().unwrap_or(""),
                    &ch.content,
                ])
                .map_err(|err| map_sqlite_err(err, None))?;
        }
    }

    Ok(())
}

fn row_to_code_chunk(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeChunkRecord> {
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

fn row_to_file_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<IndexedFileRecord> {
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

fn query_count(conn: &Connection, sql: &str) -> DcResult<u64> {
    let val: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .map_err(|err| map_sqlite_err(err, None))?;
    Ok(u64::try_from(val.max(0)).unwrap_or(0))
}

fn emit_progress(
    progress: Option<&dyn Fn(IndexProgressEvent)>,
    phase: &str,
    processed_files: u64,
    total_files: u64,
    current_file: Option<String>,
    started: Instant,
) {
    if let Some(cb) = progress {
        cb(IndexProgressEvent {
            phase: phase.to_string(),
            processed_files,
            total_files,
            current_file,
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
    }
}

fn default_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, MAX_WORKER_THREADS))
        .unwrap_or(4)
}

fn extract_mtime(meta: &std::fs::Metadata) -> (i64, i64) {
    match meta.modified().and_then(|t| {
        t.duration_since(UNIX_EPOCH)
            .map_err(|e| std::io::Error::other(e.to_string()))
    }) {
        Ok(dur) => (
            i64::try_from(dur.as_secs()).unwrap_or(0),
            i64::from(dur.subsec_nanos()),
        ),
        Err(_) => (0, 0),
    }
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

fn map_sqlite_err(err: rusqlite::Error, path: Option<&Path>) -> DcError {
    match path {
        Some(p) => DcError::with_path(DcErrorCode::IoError, format!("SQLite error: {err}"), p),
        None => DcError::new(DcErrorCode::Internal, format!("SQLite error: {err}")),
    }
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn score_path_match(rel_path: &str, query_lower: &str) -> f64 {
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if file_name == query_lower {
        return 100.0;
    }
    if file_name.starts_with(query_lower) {
        return 85.0;
    }
    if file_name.contains(query_lower) {
        return 70.0;
    }
    if lower.starts_with(query_lower) {
        return 60.0;
    }
    50.0
}

fn subsequence_score(haystack: &str, needle: &str) -> Option<f64> {
    let mut needle_chars = needle.chars();
    let mut target = needle_chars.next()?;
    let mut matched = 0usize;
    let mut first_idx: Option<usize> = None;
    for (idx, ch) in haystack.chars().enumerate() {
        if ch == target {
            if first_idx.is_none() {
                first_idx = Some(idx);
            }
            matched += 1;
            match needle_chars.next() {
                Some(next) => target = next,
                None => {
                    let span = idx.saturating_sub(first_idx.unwrap_or(0)) + 1;
                    let compactness = matched as f64 / span.max(1) as f64;
                    return Some(20.0 + compactness * 20.0);
                }
            }
        }
    }
    None
}

fn build_subsequence_like_pattern(query_lower: &str) -> String {
    let mut pattern = String::with_capacity(query_lower.len() * 2 + 2);
    pattern.push('%');
    for ch in query_lower.chars().take(12) {
        match ch {
            '%' | '_' | '\\' => {
                pattern.push('\\');
                pattern.push(ch);
            }
            other => pattern.push(other),
        }
        pattern.push('%');
    }
    pattern
}

fn extract_camel_and_snake_initials(name: &str) -> String {
    let mut initials = String::new();
    let mut prev_sep = true;
    for ch in name.chars() {
        if ch == '_' || ch == '-' || ch == '$' {
            prev_sep = true;
            continue;
        }
        if prev_sep || ch.is_ascii_uppercase() {
            initials.push(ch.to_ascii_lowercase());
        }
        prev_sep = false;
    }
    initials
}

fn is_ordered_subsequence(haystack: &str, needle: &str) -> bool {
    let mut needle_chars = needle.chars();
    let Some(mut cur) = needle_chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == cur {
            if let Some(next) = needle_chars.next() {
                cur = next;
            } else {
                return true;
            }
        }
    }
    false
}

fn score_symbol_match(name: &str, query_raw: &str, query_lower: &str, exported: bool) -> f64 {
    let name_lower = name.to_ascii_lowercase();
    let initials = extract_camel_and_snake_initials(name);
    let base = if name == query_raw {
        100.0
    } else if name_lower == query_lower {
        95.0
    } else if name.starts_with(query_raw) {
        85.0
    } else if name_lower.starts_with(query_lower) {
        80.0
    } else if !initials.is_empty() && initials == query_lower {
        78.0
    } else if !initials.is_empty() && initials.starts_with(query_lower) {
        72.0
    } else if name_lower.contains(query_lower) {
        60.0
    } else if is_ordered_subsequence(&initials, query_lower) {
        50.0
    } else if is_ordered_subsequence(&name_lower, query_lower) {
        30.0
    } else {
        return 0.0;
    };
    let export_boost = if exported { 5.0 } else { 0.0 };
    let brevity = 1.0 / (name.len().max(1) as f64);
    base + export_boost + brevity
}

fn tokenize_fts_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            current.push(ch);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

fn find_first_matching_line(content: &str, lower_terms: &[String]) -> (u32, String) {
    for (idx, line) in content.lines().enumerate() {
        let lower_line = line.to_ascii_lowercase();
        if lower_terms.iter().any(|t| lower_line.contains(t.as_str())) {
            let trimmed = line.trim();
            let snippet = if trimmed.chars().count() <= 200 {
                trimmed.to_string()
            } else {
                let mut s: String = trimmed.chars().take(197).collect();
                s.push_str("...");
                s
            };
            return (u32::try_from(idx + 1).unwrap_or(u32::MAX), snippet);
        }
    }
    let fallback = content.lines().next().unwrap_or("").trim().to_string();
    (1, fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use tempfile::TempDir;

    fn create_sample_workspace() -> (TempDir, TempDir, PathBuf) {
        let ws = TempDir::new().expect("create workspace tempdir");
        let cache = TempDir::new().expect("create cache tempdir");

        std::fs::create_dir_all(ws.path().join("src/styles")).expect("mkdir styles");
        std::fs::create_dir_all(ws.path().join("ignored_dir")).expect("mkdir ignored");

        std::fs::write(ws.path().join(".gitignore"), "ignored_dir/\n*.log\n")
            .expect("write .gitignore");
        std::fs::write(
            ws.path().join("ignored_dir/secret.ts"),
            "export const secret = 1;\n",
        )
        .expect("write ignored file");
        std::fs::write(ws.path().join("debug.log"), "noise log\n").expect("write log");
        std::fs::write(ws.path().join("src/binary.bin"), [0u8, 159, 146, 150, 0, 1])
            .expect("write binary");

        std::fs::write(
            ws.path().join("src/service.ts"),
            r#"import { formatPrice } from './utils';
export class CheckoutService {
    calculateTotal(amount: number): string {
        return formatPrice(amount);
    }
}
export function createCheckoutService(): CheckoutService {
    return new CheckoutService();
}
"#,
        )
        .expect("write service.ts");

        std::fs::write(
            ws.path().join("src/utils.ts"),
            r#"export function formatPrice(cents: number): string {
    return `$${(cents / 100).toFixed(2)}`;
}
"#,
        )
        .expect("write utils.ts");

        std::fs::write(
            ws.path().join("src/engine.rs"),
            r#"use crate::models::Item;
pub struct SuperEngine;
impl SuperEngine {
    pub fn evaluate_frame<'a>(&self, input: &'a str) -> usize {
        input.len()
    }
}
"#,
        )
        .expect("write engine.rs");

        std::fs::write(
            ws.path().join("src/styles/theme.css"),
            r#":root {
    --dc-accent: #3b82f6;
    --dc-surface: #1e1e2e;
}
[data-theme="light"] {
    --dc-accent: #2563eb;
}
"#,
        )
        .expect("write theme.css");

        let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
        (ws, cache, db_path)
    }

    #[test]
    fn indexes_workspace_with_wal_gitignore_binary_skip_and_progress() {
        let (ws, _cache, db_path) = create_sample_workspace();
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");

        // Verify WAL mode enabled on disk database.
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .expect("query journal_mode");
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert!(!db_path.starts_with(ws.path()));

        let phases = RefCell::new(Vec::<String>::new());
        let cb = |ev: IndexProgressEvent| {
            phases.borrow_mut().push(ev.phase);
        };
        let stats = store
            .index_workspace(ws.path(), Some(&cb))
            .expect("index workspace");

        // 4 text source files (service.ts, utils.ts, engine.rs, theme.css); ignored + binary skipped.
        assert_eq!(stats.indexed_files, 4);
        assert!(stats.total_symbols >= 5);
        assert!(stats.total_imports >= 2);
        assert_eq!(stats.total_css_variables, 3);
        assert!(stats.db_size_bytes > 0);

        let seen_phases = phases.borrow();
        assert_eq!(seen_phases.first().map(String::as_str), Some("scanning"));
        assert_eq!(seen_phases.last().map(String::as_str), Some("complete"));

        // Ensure ignored and binary files are absent.
        let files = store.list_files().expect("list files");
        assert!(!files.iter().any(|f| f.rel_path.contains("ignored_dir")));
        assert!(!files.iter().any(|f| f.rel_path.ends_with(".log")));
        assert!(!files.iter().any(|f| f.rel_path.ends_with(".bin")));
        assert!(files.iter().all(|f| f.content_hash.len() == 64));
    }

    #[test]
    fn supports_file_symbol_fts_import_and_css_var_queries() {
        let (ws, _cache, db_path) = create_sample_workspace();
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
        store.index_workspace(ws.path(), None).expect("index");

        let file_hits = store.search_files("service", 10).expect("search files");
        assert_eq!(file_hits.len(), 1);
        assert_eq!(file_hits[0].rel_path, "src/service.ts");

        let sym_hits = store
            .search_symbols("CheckoutService", 10)
            .expect("search symbols");
        assert!(!sym_hits.is_empty());
        assert_eq!(sym_hits[0].name, "CheckoutService");
        assert_eq!(sym_hits[0].kind, "class");

        let rs_hits = store
            .search_symbols("evaluate_frame", 10)
            .expect("search rust method");
        assert_eq!(rs_hits.len(), 1);
        assert_eq!(rs_hits[0].container.as_deref(), Some("SuperEngine"));

        let fts_hits = store
            .search_fulltext("formatPrice", 10)
            .expect("search fts");
        assert_eq!(fts_hits.len(), 2);

        // Special FTS5 punctuation must never error.
        let safe_hits = store
            .search_fulltext("--dc-accent: (foo) \"bar\" OR NOT*", 10)
            .expect("fts query with punctuation");
        assert!(safe_hits.len() <= 10);

        let imports = store.list_imports().expect("list imports");
        assert!(imports.iter().any(|i| i.specifier == "./utils"));
        assert!(imports.iter().any(|i| i.specifier == "crate::models::Item"));

        let accent = store
            .find_css_variable("--dc-accent")
            .expect("find css var");
        assert_eq!(accent.len(), 2);
        assert_eq!(accent[0].selector.as_deref(), Some(":root"));
        assert_eq!(
            store
                .find_css_variable("dc-accent")
                .expect("no prefix")
                .len(),
            2
        );

        let all_css = store.list_css_variables().expect("list css vars");
        assert_eq!(all_css.len(), 3);
    }

    #[test]
    fn incremental_reindex_handles_noop_edit_and_delete() {
        let (ws, _cache, db_path) = create_sample_workspace();
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
        store.index_workspace(ws.path(), None).expect("index");

        // Unchanged file returns false.
        let unchanged = store
            .reindex_file(ws.path(), "src/utils.ts")
            .expect("reindex unchanged");
        assert!(!unchanged);

        // Edit file -> updates symbols and FTS.
        std::fs::write(
            ws.path().join("src/utils.ts"),
            "export function formatCurrencyEuro(v: number): string { return `${v} EUR`; }\n",
        )
        .expect("modify utils.ts");
        let changed = store
            .reindex_file(ws.path(), "src/utils.ts")
            .expect("reindex modified");
        assert!(changed);
        assert!(
            store
                .search_symbols("formatCurrencyEuro", 5)
                .expect("new symbol")
                .len()
                == 1
        );
        assert!(
            store
                .search_symbols("formatPrice", 5)
                .expect("old symbol removed")
                .is_empty()
        );

        // Delete file -> cleaned up cleanly.
        std::fs::remove_file(ws.path().join("src/utils.ts")).expect("delete utils.ts");
        let deleted = store
            .reindex_file(ws.path(), "src/utils.ts")
            .expect("reindex deleted");
        assert!(deleted);
        assert!(
            store
                .search_fulltext("formatCurrencyEuro", 5)
                .expect("fts cleaned")
                .is_empty()
        );
        // Re-running on already deleted file returns false.
        assert!(
            !store
                .reindex_file(ws.path(), "src/utils.ts")
                .expect("already deleted")
        );
    }

    #[test]
    fn enforces_lru_budget_and_invalidates_caches() {
        let (ws, _cache, db_path) = create_sample_workspace();
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
        store.index_workspace(ws.path(), None).expect("index");
        assert_eq!(store.list_files().expect("files").len(), 4);

        // Touch two files so they become the most recently accessed.
        assert!(store.touch_file("src/service.ts").expect("touch service"));
        assert!(store.touch_file("src/engine.rs").expect("touch engine"));

        let evicted = store.enforce_lru_budget(2).expect("enforce lru");
        assert_eq!(evicted, 2);

        let remaining: Vec<String> = store
            .list_files()
            .expect("remaining")
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        assert_eq!(remaining, vec!["src/engine.rs", "src/service.ts"]);
        assert!(store.list_css_variables().expect("css evicted").is_empty());

        store.invalidate_caches().expect("invalidate");
        let after = store.stats().expect("stats");
        assert_eq!(after.indexed_files, 0);
        assert_eq!(after.total_symbols, 0);
        assert_eq!(after.total_imports, 0);
        assert_eq!(after.total_css_variables, 0);
    }

    #[test]
    fn serializes_dtos_in_camel_case() {
        let stats = IndexStats {
            indexed_files: 10,
            skipped_files: 2,
            removed_files: 1,
            total_symbols: 40,
            total_imports: 12,
            total_css_variables: 5,
            elapsed_ms: 88,
            db_size_bytes: 16384,
        };
        let json = serde_json::to_string(&stats).expect("serialize IndexStats");
        assert!(json.contains("\"indexedFiles\":10"));
        assert!(json.contains("\"totalCssVariables\":5"));
        assert!(json.contains("\"dbSizeBytes\":16384"));
    }

    #[test]
    fn persists_across_reopen_skips_unchanged_and_rejects_missing_root() {
        let (ws, _cache, db_path) = create_sample_workspace();
        {
            let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
            let first = store.index_workspace(ws.path(), None).expect("first index");
            assert_eq!(first.indexed_files, 4);
            // 1 binary file (`src/binary.bin`) skipped.
            assert_eq!(first.skipped_files, 1);
        }

        // Reopen existing WAL database and verify persistence + fast skip on unchanged files.
        let mut reopened = WorkspaceIndexStore::open(&db_path).expect("reopen store");
        assert_eq!(reopened.list_files().expect("persisted files").len(), 4);
        let second = reopened
            .index_workspace(ws.path(), None)
            .expect("second index");
        assert_eq!(second.indexed_files, 0);
        // 4 unchanged text files + 1 binary file = 5 skipped.
        assert_eq!(second.skipped_files, 5);

        let missing = ws.path().join("does-not-exist-dir");
        let err = reopened
            .index_workspace(&missing, None)
            .expect_err("missing workspace must error");
        assert_eq!(err.code, DcErrorCode::NotFound);

        let traversal_err = reopened
            .reindex_file(ws.path(), "../../etc/passwd")
            .expect_err("reindex_file must reject traversal");
        assert_eq!(traversal_err.code, DcErrorCode::PermissionDenied);
    }
}
