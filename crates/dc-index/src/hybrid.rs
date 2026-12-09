//! Hybrid code retrieval combining FTS5 BM25, cosine vector similarity, and symbol/import-graph
//! proximity via weighted Reciprocal Rank Fusion (`crates/dc-index`).

use crate::chunks::CodeChunkRecord;
use crate::embeddings::{
    EmbeddingConfig, EmbeddingProviderKind, MAX_EXACT_VECTOR_SCAN_CHUNKS, SemanticIndexMode,
    cosine_similarity, embed_texts,
};
use crate::models::ImportEdgeRecord;
use crate::parser::normalize_rel_path;
use crate::store::WorkspaceIndexStore;
use dc_core::DcResult;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

const RRF_K: f64 = 60.0;
const WEIGHT_FTS: f64 = 0.45;
const WEIGHT_VECTOR: f64 = 0.40;
const WEIGHT_SYMBOL: f64 = 0.10;
const WEIGHT_GRAPH: f64 = 0.20;
const MAX_SNIPPET_CHARS: usize = 600;

/// Options controlling hybrid codebase retrieval (`codebase_search`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridSearchOptions {
    /// Maximum number of ranked chunk hits returned (clamped to `1..=50`).
    pub limit: usize,
    /// Optional workspace-relative paths (e.g. currently open/edited files) whose 1-hop import
    /// neighbors receive an import-graph proximity boost.
    pub context_files: Vec<String>,
    /// Optional path prefix filter (e.g. `"crates/dc-ai"`).
    pub path_prefix: Option<String>,
}

/// Single ranked chunk hit returned by [`hybrid_search`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HybridSearchHit {
    pub chunk_id: String,
    pub rel_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub symbol_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub symbol_kind: Option<String>,
    pub start_line: u32,
    pub end_line: u32,
    pub language: String,
    pub snippet: String,
    pub score: f64,
    pub fts_score: f64,
    /// `None` in `fts5Only` mode — never fabricated when embeddings are unavailable.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub vector_score: Option<f64>,
    pub graph_boost: f64,
    pub match_reasons: Vec<String>,
}

/// Structured result of `codebase_search` including honest retrieval mode and timing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HybridSearchResult {
    pub query: String,
    pub mode: SemanticIndexMode,
    pub model: String,
    pub hits: Vec<HybridSearchHit>,
    pub elapsed_ms: u64,
    pub total_chunks: u64,
    pub embedded_chunks: u64,
    pub ignored_filtered: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub notice: Option<String>,
}

/// Executes hybrid retrieval synchronously (using an optional pre-computed query embedding).
///
/// When `query_embedding` is `None` or no chunk embeddings exist for `model`, runs honestly in
/// [`SemanticIndexMode::Fts5Only`] (combining FTS5 BM25 + Tree-sitter symbols + import graph)
/// with `vector_score: None`.
pub fn hybrid_search_with_vector<F>(
    store: &WorkspaceIndexStore,
    query: &str,
    model: &str,
    query_embedding: Option<&[f32]>,
    options: &HybridSearchOptions,
    is_ignored: F,
) -> DcResult<HybridSearchResult>
where
    F: Fn(&str) -> bool,
{
    let started = Instant::now();
    let trimmed = query.trim();
    let limit = options.limit.clamp(1, 50);
    let prefix_norm = options
        .path_prefix
        .as_deref()
        .map(normalize_rel_path)
        .filter(|s| !s.is_empty());

    let (total_chunks, embedded_chunks, _) = store.chunk_embedding_counts(model)?;
    if trimmed.is_empty() || total_chunks == 0 {
        return Ok(HybridSearchResult {
            query: trimmed.to_string(),
            mode: if query_embedding.is_some() && embedded_chunks > 0 {
                SemanticIndexMode::Hybrid
            } else {
                SemanticIndexMode::Fts5Only
            },
            model: model.to_string(),
            hits: Vec::new(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            total_chunks,
            embedded_chunks,
            ignored_filtered: 0,
            notice: if total_chunks == 0 {
                Some("Workspace index has no code chunks yet. Run Index Rebuild.".to_string())
            } else {
                None
            },
        });
    }

    let mut ignored_filtered: u64 = 0;
    let candidate_cap = (limit * 8).clamp(40, 250);

    // 1. Lexical FTS5 chunk search
    let fts_hits = store.search_chunks_fts(trimmed, candidate_cap)?;
    let mut fts_ranks: HashMap<String, (usize, f64)> = HashMap::new();
    let mut chunk_cache: HashMap<String, CodeChunkRecord> = HashMap::new();
    let mut seed_files: HashSet<String> = HashSet::new();

    let mut rank_counter = 0usize;
    for (chunk, bm25_score) in fts_hits {
        if is_ignored(&chunk.rel_path) {
            ignored_filtered += 1;
            continue;
        }
        if let Some(ref pref) = prefix_norm
            && !chunk.rel_path.starts_with(pref.as_str())
        {
            continue;
        }
        rank_counter += 1;
        if rank_counter <= 5 {
            seed_files.insert(chunk.rel_path.clone());
        }
        fts_ranks.insert(chunk.chunk_id.clone(), (rank_counter, bm25_score));
        chunk_cache.insert(chunk.chunk_id.clone(), chunk);
    }

    // 2. Symbol index matches mapped to enclosing chunks
    let sym_hits = store.search_symbols(trimmed, 40)?;
    let mut symbol_chunk_ranks: HashMap<String, usize> = HashMap::new();
    let mut sym_rank = 0usize;
    for sym in sym_hits {
        if is_ignored(&sym.rel_path) {
            ignored_filtered += 1;
            continue;
        }
        if let Some(ref pref) = prefix_norm
            && !sym.rel_path.starts_with(pref.as_str())
        {
            continue;
        }
        seed_files.insert(sym.rel_path.clone());
        if let Ok(file_chunks) = store.list_chunks_for_file(&sym.rel_path) {
            for ch in file_chunks {
                if sym.line >= ch.start_line && sym.line <= ch.end_line {
                    sym_rank += 1;
                    symbol_chunk_ranks
                        .entry(ch.chunk_id.clone())
                        .or_insert(sym_rank);
                    chunk_cache.entry(ch.chunk_id.clone()).or_insert(ch);
                }
            }
        }
    }

    // 3. Vector cosine similarity (ONLY when real query embedding AND stored chunk vectors exist!)
    let mut vector_ranks: HashMap<String, (usize, f64)> = HashMap::new();
    let active_mode: SemanticIndexMode;
    let mut notice: Option<String> = None;

    if let Some(q_vec) = query_embedding
        && embedded_chunks > 0
    {
        active_mode = SemanticIndexMode::Hybrid;
        let use_prefilter = (embedded_chunks as usize) > MAX_EXACT_VECTOR_SCAN_CHUNKS;
        let scored_vectors: Vec<(String, f64)> = if use_prefilter && !chunk_cache.is_empty() {
            notice = Some(format!(
                "Chunk count ({embedded_chunks}) exceeds exact scan limit ({MAX_EXACT_VECTOR_SCAN_CHUNKS}); reranking top lexical/symbol candidates."
            ));
            let candidate_ids: Vec<String> = chunk_cache.keys().cloned().collect();
            let mut list = store.score_chunk_ids_by_vector(model, &candidate_ids, q_vec)?;
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list
        } else {
            let mut list = store.scan_all_chunk_vectors(model, q_vec, candidate_cap, |rel| {
                if is_ignored(rel) {
                    return false;
                }
                if let Some(ref pref) = prefix_norm {
                    return rel.starts_with(pref.as_str());
                }
                true
            })?;
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list
        };

        for (idx, (chunk_id, sim)) in scored_vectors.into_iter().take(candidate_cap).enumerate() {
            if sim <= 0.0 {
                continue;
            }
            if !chunk_cache.contains_key(&chunk_id)
                && let Ok(Some(ch)) = store.get_chunk_by_id(&chunk_id)
            {
                if is_ignored(&ch.rel_path) {
                    ignored_filtered += 1;
                    continue;
                }
                if idx < 5 {
                    seed_files.insert(ch.rel_path.clone());
                }
                chunk_cache.insert(chunk_id.clone(), ch);
            } else if idx < 5
                && let Some(ch) = chunk_cache.get(&chunk_id)
            {
                seed_files.insert(ch.rel_path.clone());
            }
            vector_ranks.insert(chunk_id, (idx + 1, sim));
        }
    } else {
        active_mode = SemanticIndexMode::Fts5Only;
        if embedded_chunks == 0 {
            notice = Some(
                "No vector embeddings indexed yet; using FTS5 + symbol + import-graph retrieval."
                    .to_string(),
            );
        }
    }

    // 4. Import-/Symbol-Graph proximity boost (dc-index imports table + context_files)
    let mut graph_seed_files = seed_files;
    for ctx_file in &options.context_files {
        let norm = normalize_rel_path(ctx_file);
        if !norm.is_empty() && !is_ignored(&norm) {
            graph_seed_files.insert(norm);
        }
    }
    let neighbor_files = compute_import_graph_neighbors(store, &graph_seed_files)?;
    // Ensure top import-graph neighbors connected to context/seed files are also eligible candidates
    // even when they only matched indirectly.
    for (neighbor_rel, _) in neighbor_files.iter().take(12) {
        if is_ignored(neighbor_rel) {
            continue;
        }
        if let Some(ref pref) = prefix_norm
            && !neighbor_rel.starts_with(pref.as_str())
        {
            continue;
        }
        if !chunk_cache.values().any(|c| c.rel_path == *neighbor_rel)
            && let Ok(neighbor_chunks) = store.list_chunks_for_file(neighbor_rel)
        {
            for ch in neighbor_chunks.into_iter().take(2) {
                chunk_cache.entry(ch.chunk_id.clone()).or_insert(ch);
            }
        }
    }

    // 5. Weighted Reciprocal Rank Fusion (RRF)
    let mut hits: Vec<HybridSearchHit> = Vec::with_capacity(chunk_cache.len());
    for (chunk_id, chunk) in chunk_cache {
        if is_ignored(&chunk.rel_path) {
            ignored_filtered += 1;
            continue;
        }
        let mut combined = 0.0f64;
        let mut reasons = Vec::new();

        let fts_score = if let Some(&(rank, raw)) = fts_ranks.get(&chunk_id) {
            combined += WEIGHT_FTS / (RRF_K + rank as f64);
            reasons.push(format!("FTS5 #{rank}"));
            raw
        } else {
            0.0
        };

        let vector_score = if active_mode == SemanticIndexMode::Hybrid {
            if let Some(&(rank, sim)) = vector_ranks.get(&chunk_id) {
                combined += WEIGHT_VECTOR / (RRF_K + rank as f64);
                // Mild direct cosine contribution so clear semantic winners break ties cleanly.
                combined += sim.max(0.0) * 0.012;
                reasons.push(format!("Vector cosine {:.2}", sim));
                Some((sim * 10_000.0).round() / 10_000.0)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(&rank) = symbol_chunk_ranks.get(&chunk_id) {
            combined += WEIGHT_SYMBOL / (RRF_K + rank as f64);
            reasons.push(format!("Symbol #{rank}"));
        }

        let graph_boost = if let Some(&edge_weight) = neighbor_files.get(&chunk.rel_path) {
            let boost = WEIGHT_GRAPH * edge_weight / (RRF_K + 10.0);
            combined += boost;
            reasons.push("Import graph neighbor".to_string());
            (boost * 10_000.0).round() / 10_000.0
        } else {
            0.0
        };

        if combined <= 0.0 {
            continue;
        }

        let snippet = truncate_snippet(&chunk.content);
        hits.push(HybridSearchHit {
            chunk_id,
            rel_path: chunk.rel_path,
            symbol_name: chunk.symbol_name,
            symbol_kind: chunk.symbol_kind,
            start_line: chunk.start_line,
            end_line: chunk.end_line,
            language: chunk.language,
            snippet,
            score: (combined * 100_000.0).round() / 100_000.0,
            fts_score: (fts_score * 10_000.0).round() / 10_000.0,
            vector_score,
            graph_boost,
            match_reasons: reasons,
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.rel_path.cmp(&b.rel_path))
            .then_with(|| a.start_line.cmp(&b.start_line))
    });
    hits.truncate(limit);

    Ok(HybridSearchResult {
        query: trimmed.to_string(),
        mode: active_mode,
        model: model.to_string(),
        hits,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        total_chunks,
        embedded_chunks,
        ignored_filtered,
        notice,
    })
}

/// Async entry point that embeds `query` via `embed_config` when enabled/available and then runs
/// [`hybrid_search_with_vector`]. Falls back honestly to FTS5 + symbol + import-graph mode if no
/// embedding model is configured or reachable.
pub async fn hybrid_search_async<F>(
    db_path: &Path,
    query: &str,
    embed_config: &EmbeddingConfig,
    api_key: Option<&str>,
    options: HybridSearchOptions,
    is_ignored: F,
) -> DcResult<HybridSearchResult>
where
    F: Fn(&str) -> bool + Send + 'static,
{
    let model = embed_config.model.clone();
    let mut fallback_notice: Option<String> = None;

    let query_vec: Option<Vec<f32>> = if embed_config.provider != EmbeddingProviderKind::Disabled {
        match embed_config.validate() {
            Ok(()) => {
                let inputs = vec![query.to_string()];
                match embed_texts(embed_config, &inputs, api_key).await {
                    Ok(mut vecs) if !vecs.is_empty() => Some(vecs.remove(0)),
                    Ok(_) => None,
                    Err(err) => {
                        fallback_notice = Some(format!(
                            "Embedding unavailable ({}); fell back to FTS5 + import-graph search.",
                            err.message
                        ));
                        None
                    }
                }
            }
            Err(err) => {
                fallback_notice = Some(err.message);
                None
            }
        }
    } else {
        fallback_notice =
            Some("Embeddings disabled; using FTS5 + symbol + import-graph search.".to_string());
        None
    };

    let db_owned = db_path.to_path_buf();
    let q_owned = query.to_string();
    let mut result = tokio::task::spawn_blocking(move || {
        let store = WorkspaceIndexStore::open(&db_owned)?;
        hybrid_search_with_vector(
            &store,
            &q_owned,
            &model,
            query_vec.as_deref(),
            &options,
            is_ignored,
        )
    })
    .await
    .map_err(|err| {
        dc_core::DcError::new(
            dc_core::DcErrorCode::Internal,
            format!("Hybrid search task failed: {err}"),
        )
    })??;

    if result.notice.is_none() && fallback_notice.is_some() {
        result.notice = fallback_notice;
    }
    Ok(result)
}

/// Computes 1-hop import graph neighbors (both incoming importers and outgoing imported files)
/// around `seed_files` using the indexed `imports` edges.
fn compute_import_graph_neighbors(
    store: &WorkspaceIndexStore,
    seed_files: &HashSet<String>,
) -> DcResult<HashMap<String, f64>> {
    if seed_files.is_empty() {
        return Ok(HashMap::new());
    }
    let edges = store.list_imports()?;
    if edges.is_empty() {
        return Ok(HashMap::new());
    }

    let indexed_files: HashSet<String> = store
        .list_files()?
        .into_iter()
        .map(|f| f.rel_path)
        .collect();

    let mut weights: HashMap<String, f64> = HashMap::new();
    for edge in &edges {
        let Some(target) =
            resolve_import_target(&edge.source_path, &edge.specifier, &indexed_files)
        else {
            continue;
        };
        if seed_files.contains(&edge.source_path) && target != edge.source_path {
            let entry = weights.entry(target.clone()).or_insert(0.0);
            *entry = (*entry + 1.0).min(3.0);
        }
        if seed_files.contains(&target) && edge.source_path != target {
            let entry = weights.entry(edge.source_path.clone()).or_insert(0.0);
            *entry = (*entry + 0.85).min(3.0);
        }
    }
    Ok(weights)
}

/// Resolves relative/module import specifiers (`./foo`, `../bar/baz`, `crate::auth::token`)
/// against known indexed workspace paths.
pub(crate) fn resolve_import_target(
    source_rel: &str,
    specifier: &str,
    indexed_files: &HashSet<String>,
) -> Option<String> {
    let spec = specifier.trim().trim_matches(['"', '\'']);
    if spec.is_empty() {
        return None;
    }
    let candidates: Vec<String> = if spec.starts_with('.') {
        let parent = Path::new(source_rel).parent().unwrap_or(Path::new(""));
        let joined = normalize_joined_rel(parent, spec);
        expand_extension_candidates(&joined)
    } else if spec.contains("::") {
        let trimmed = spec
            .trim_start_matches("crate::")
            .trim_start_matches("self::")
            .trim_start_matches("super::");
        let segs: Vec<&str> = trimmed.split("::").collect();
        let mut cands = Vec::new();
        if let Some(first) = segs.first() {
            let src_dir = Path::new(source_rel).parent().unwrap_or(Path::new(""));
            cands.push(normalize_joined_rel(src_dir, &format!("{first}.rs")));
            cands.push(normalize_joined_rel(src_dir, &format!("{first}/mod.rs")));
        }
        if segs.len() >= 2 {
            let prefix = segs[..segs.len() - 1].join("/");
            cands.push(format!("src/{prefix}.rs"));
            cands.push(format!("{prefix}.rs"));
        }
        cands
    } else {
        expand_extension_candidates(spec)
    };

    candidates
        .into_iter()
        .find(|cand| indexed_files.contains(cand.as_str()))
}

fn normalize_joined_rel(base: &Path, rel: &str) -> String {
    let mut parts: Vec<String> = base
        .to_string_lossy()
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(ToOwned::to_owned)
        .collect();
    for seg in rel.replace('\\', "/").split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts.join("/")
}

fn expand_extension_candidates(base: &str) -> Vec<String> {
    let mut out = vec![base.to_string()];
    for ext in [
        ".ts",
        ".tsx",
        ".js",
        ".jsx",
        ".rs",
        ".py",
        ".java",
        "/index.ts",
        "/index.js",
        "/mod.rs",
    ] {
        out.push(format!("{base}{ext}"));
    }
    out
}

fn truncate_snippet(content: &str) -> String {
    if content.chars().count() <= MAX_SNIPPET_CHARS {
        content.to_string()
    } else {
        let prefix: String = content.chars().take(MAX_SNIPPET_CHARS).collect();
        format!("{prefix}\n... [truncated]")
    }
}

/// Computes cosine similarity helper re-exported for store scans.
pub(crate) fn score_cosine_f64(a: &[f32], b: &[f32]) -> f64 {
    f64::from(cosine_similarity(a, b))
}

#[allow(dead_code)]
fn _assert_import_edge_used(_: &ImportEdgeRecord) {}
