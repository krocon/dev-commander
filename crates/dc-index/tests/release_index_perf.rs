use dc_index::WorkspaceIndexStore;
use std::path::PathBuf;
use std::time::Instant;
use tempfile::TempDir;

fn resolve_workspace_root() -> PathBuf {
    if let Ok(raw) = std::env::var("DC_BENCH_WORKSPACE_ROOT")
        && !raw.trim().is_empty()
    {
        return PathBuf::from(raw);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root two levels above dc-index")
        .to_path_buf()
}

#[test]
#[ignore = "Release workspace indexing benchmark (Folge-035): run with cargo test --release -p dc-index --test release_index_perf -- --ignored --nocapture"]
fn measure_repo_release_index_speed() {
    let repo_root = resolve_workspace_root();
    assert!(
        repo_root.is_dir(),
        "workspace root does not exist: {}",
        repo_root.display()
    );

    let cache = TempDir::new().expect("create cache tempdir");
    let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), &repo_root);
    let mut store = WorkspaceIndexStore::open(&db_path).expect("open sqlite store");

    let t_cold = Instant::now();
    let cold_stats = store
        .index_workspace(&repo_root, None)
        .expect("cold index workspace");
    let cold_ms = u64::try_from(t_cold.elapsed().as_millis()).unwrap_or(u64::MAX);

    let (total_chunks, _, _) = store
        .chunk_embedding_counts("bench-probe")
        .expect("chunk counts");

    // Incremental no-op pass verifies mtime/size skip fast path.
    let t_noop = Instant::now();
    let noop_stats = store
        .index_workspace(&repo_root, None)
        .expect("incremental noop index");
    let noop_ms = u64::try_from(t_noop.elapsed().as_millis()).unwrap_or(u64::MAX);
    assert_eq!(
        noop_stats.indexed_files, 0,
        "second unchanged pass should skip all files"
    );

    let t_sym_ts = Instant::now();
    let ts_sym_hits = store
        .search_symbols("SuperEditorComponent", 20)
        .expect("ts symbol query");
    let sym_ts_ms = u64::try_from(t_sym_ts.elapsed().as_millis()).unwrap_or(u64::MAX);
    assert!(
        !ts_sym_hits.is_empty(),
        "expected SuperEditorComponent symbol in indexed workspace"
    );

    let t_sym_rs = Instant::now();
    let rs_sym_hits = store
        .search_symbols("EditorSession", 20)
        .expect("rust symbol query");
    let sym_rs_ms = u64::try_from(t_sym_rs.elapsed().as_millis()).unwrap_or(u64::MAX);
    assert!(
        !rs_sym_hits.is_empty(),
        "expected EditorSession symbol in indexed workspace"
    );

    let t_fts = Instant::now();
    let fts_hits = store
        .search_fulltext("WorkspaceIndexStore", 50)
        .expect("fts query");
    let fts_ms = u64::try_from(t_fts.elapsed().as_millis()).unwrap_or(u64::MAX);
    assert!(
        !fts_hits.is_empty(),
        "expected WorkspaceIndexStore FTS hits in indexed workspace"
    );

    let metric = serde_json::json!({
        "workspaceRoot": repo_root.to_string_lossy(),
        "coldIndexMs": cold_ms,
        "storeElapsedMs": cold_stats.elapsed_ms,
        "incrementalNoopMs": noop_ms,
        "indexedFiles": cold_stats.indexed_files,
        "skippedFiles": cold_stats.skipped_files,
        "totalSymbols": cold_stats.total_symbols,
        "totalImports": cold_stats.total_imports,
        "totalCssVariables": cold_stats.total_css_variables,
        "totalChunks": total_chunks,
        "dbSizeBytes": cold_stats.db_size_bytes,
        "symbolQueryTsMs": sym_ts_ms,
        "symbolQueryTsHits": ts_sym_hits.len(),
        "symbolQueryRustMs": sym_rs_ms,
        "symbolQueryRustHits": rs_sym_hits.len(),
        "ftsQueryMs": fts_ms,
        "ftsQueryHits": fts_hits.len(),
    });
    println!("RELEASE_INDEX_PERF_METRIC {metric}");

    if let Ok(raw_budget) = std::env::var("DC_RELEASE_INDEX_BUDGET_MS") {
        let budget_ms: u64 = raw_budget
            .parse()
            .expect("DC_RELEASE_INDEX_BUDGET_MS must be an unsigned integer");
        assert!(
            cold_ms <= budget_ms,
            "Release cold index exceeded {budget_ms}ms budget: {cold_ms}ms ({} files, {} symbols)",
            cold_stats.indexed_files,
            cold_stats.total_symbols
        );
    } else if !cfg!(debug_assertions) {
        assert!(
            cold_ms < 2_000,
            "Release cold index exceeded 2000ms target: {cold_ms}ms ({} files, {} symbols)",
            cold_stats.indexed_files,
            cold_stats.total_symbols
        );
    }
}
