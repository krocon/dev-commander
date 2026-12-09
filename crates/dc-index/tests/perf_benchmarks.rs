use dc_index::{HybridSearchOptions, WorkspaceIndexStore, hybrid_search_with_vector};
use std::time::Instant;
use tempfile::TempDir;

#[test]
#[ignore = "Release performance benchmark (Prompt 045): run with cargo test --release -- --ignored --nocapture"]
fn measure_index_10k_files() {
    let ws = TempDir::new().expect("create workspace tempdir");
    let cache = TempDir::new().expect("create cache tempdir");

    // Generate 10,000 realistic synthetic source files across 100 directories.
    for dir_idx in 0..100usize {
        let sub = ws.path().join(format!("packages/mod-{dir_idx:03}/src"));
        std::fs::create_dir_all(&sub).expect("create module dir");
        for file_idx in 0..100usize {
            let global_id = dir_idx * 100 + file_idx;
            let file_path = sub.join(format!("unit_{global_id:05}.ts"));
            let prev = global_id.saturating_sub(1);
            let content = format!(
                "import {{ computeUnit{prev:05} }} from './unit_{prev:05}';\n\
                 export class Service{global_id:05} {{\n\
                     execute(value: number): number {{\n\
                         return value > 0 ? computeUnit{prev:05}(value) + {file_idx} : 0;\n\
                     }}\n\
                 }}\n\
                 export function computeUnit{global_id:05}(x: number): number {{\n\
                     return x * 2 + {dir_idx};\n\
                 }}\n"
            );
            std::fs::write(file_path, content).expect("write synthetic ts file");
        }
    }

    let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
    let mut store = WorkspaceIndexStore::open(&db_path).expect("open sqlite store");

    let t_cold = Instant::now();
    let stats = store
        .index_workspace(ws.path(), None)
        .expect("cold index 10k files");
    let cold_ms = t_cold.elapsed().as_millis();
    assert_eq!(stats.indexed_files, 10_000);

    // Measure incremental single-file reindex.
    let target_rel = "packages/mod-050/src/unit_05050.ts";
    std::fs::write(
        ws.path().join(target_rel),
        "export function uniqueNeedleMarker9999(v: number): number { return v + 42; }\n",
    )
    .expect("edit single file");

    let t_reindex = Instant::now();
    let updated = store
        .reindex_file(ws.path(), target_rel)
        .expect("incremental reindex");
    let reindex_ms = t_reindex.elapsed().as_millis();
    assert!(updated);

    // Measure symbol query.
    let t_sym = Instant::now();
    let sym_hits = store
        .search_symbols("uniqueNeedleMarker9999", 20)
        .expect("symbol query");
    let sym_ms = t_sym.elapsed().as_millis();
    assert_eq!(sym_hits.len(), 1);

    // Measure FTS5 full-text query.
    let t_fts = Instant::now();
    let fts_hits = store
        .search_fulltext("uniqueNeedleMarker9999", 20)
        .expect("fts query");
    let fts_ms = t_fts.elapsed().as_millis();
    assert_eq!(fts_hits.len(), 1);

    // Measure Hybrid FTS5 + symbol + import-graph query on 10,000-file chunk corpus.
    let t_hybrid_fts = Instant::now();
    let hybrid_fts = hybrid_search_with_vector(
        &store,
        "uniqueNeedleMarker9999",
        "bench-model",
        None,
        &HybridSearchOptions {
            limit: 10,
            context_files: vec!["packages/mod-050/src/unit_05051.ts".to_string()],
            path_prefix: None,
        },
        |_| false,
    )
    .expect("hybrid fts+graph query");
    let hybrid_fts_ms = t_hybrid_fts.elapsed().as_millis();
    assert!(!hybrid_fts.hits.is_empty());
    assert_eq!(hybrid_fts.hits[0].rel_path, target_rel);

    let (total_chunks, _, _) = store
        .chunk_embedding_counts("bench-model")
        .expect("chunk counts");

    println!(
        "[bench] dc-index cold_10k_files={cold_ms}ms reindex_1_file={reindex_ms}ms symbol_query={sym_ms}ms fts_query={fts_ms}ms hybrid_fts_graph_query={hybrid_fts_ms}ms chunks={total_chunks} symbols={} imports={} db_bytes={}",
        stats.total_symbols, stats.total_imports, stats.db_size_bytes
    );

    assert!(
        cold_ms < 10_000,
        "Cold 10k-file indexing (with Tree-sitter chunks) exceeded 10000ms budget: {cold_ms}ms"
    );
    assert!(
        reindex_ms < 50,
        "Incremental single-file reindex exceeded 50ms budget: {reindex_ms}ms"
    );
    assert!(sym_ms < 20, "Symbol query exceeded 20ms budget: {sym_ms}ms");
    assert!(fts_ms < 20, "FTS5 query exceeded 20ms budget: {fts_ms}ms");
}
