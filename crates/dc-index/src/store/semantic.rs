use super::WorkspaceIndexStore;
use super::schema::{map_sqlite_err, query_count, row_to_code_chunk};
use super::search::tokenize_fts_terms;
use crate::chunks::CodeChunkRecord;
use crate::embeddings::{
    EmbeddingConfig, EmbeddingProviderKind, MAX_EXACT_VECTOR_SCAN_CHUNKS, SemanticIndexMode,
    SemanticIndexStatus, decode_vector_f32, embed_texts, encode_vector_f32,
};
use crate::hybrid::score_cosine_f64;
use crate::parallel::current_unix_secs;
use crate::parser::normalize_rel_path;
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{OptionalExtension, params};
use std::path::Path;

impl WorkspaceIndexStore {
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
                 JOIN code_chunks c ON c.rowid = fts.rowid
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
            "Embeddings disabled - using FTS5 + symbol + import-graph retrieval.".to_string()
        } else if let Err(err) = config.validate() {
            err.message
        } else if total_chunks == 0 {
            "No code chunks indexed yet - run Rebuild Index.".to_string()
        } else if embedded_chunks == 0 {
            format!(
                "No vector embeddings stored yet for '{}' ({}) - using FTS5 + import-graph until embedded.",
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
