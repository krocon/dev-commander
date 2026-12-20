//! Persistent SQLite + FTS5 + semantic vector background workspace indexer,
//! hybrid retrieval, complexity/metrics, clone & dead-code engine.

pub mod analysis;
pub mod background;
pub(crate) mod batch_writer;
pub mod chunks;
pub mod embeddings;
pub mod hybrid;
pub mod models;
pub(crate) mod parallel;
pub mod parser;
pub mod store;
pub mod ts_symbols;

pub use analysis::{
    analyze_file_metrics, analyze_workspace_metrics, detect_code_clones, detect_dead_code,
};
pub use background::{
    BackgroundIndexerHandle, start_background_indexer, start_background_indexer_with_embeddings,
};
pub use chunks::{CodeChunkRecord, extract_code_chunks};
pub use embeddings::{
    DEFAULT_GEMINI_EMBED_ENDPOINT, DEFAULT_OLLAMA_EMBED_MODEL, DEFAULT_OLLAMA_ENDPOINT,
    DEFAULT_OPENAI_EMBED_ENDPOINT, EMBEDDING_CONFIG_FILE_NAME, EmbeddingConfig,
    EmbeddingProviderKind, MAX_EXACT_VECTOR_SCAN_CHUNKS, SemanticIndexMode, SemanticIndexStatus,
    cosine_similarity, decode_vector_f32, embed_texts, encode_vector_f32, load_embedding_config,
    save_embedding_config,
};
pub use hybrid::{
    HybridSearchHit, HybridSearchOptions, HybridSearchResult, hybrid_search_async,
    hybrid_search_with_vector,
};
pub use models::{
    CodeCloneGroup, CodeCloneInstance, CssVariableRecord, DeadCodeIssue, DeadCodeIssueKind,
    FileMetricsSummary, FullTextQueryHit, FunctionComplexityMetric, ImportEdgeRecord,
    IndexProgressEvent, IndexStats, IndexedFileRecord, IndexedSymbol, SymbolQueryHit,
};
pub use parser::{
    DEFAULT_MAX_INDEX_FILE_BYTES, collect_workspace_text_files, count_lines, detect_language,
    extract_css_variables, extract_imports, extract_symbols, is_binary_bytes, normalize_rel_path,
    sha256_hex, to_rel_path, walk_workspace_paths,
};
pub use store::{WorkspaceIndexStore, embed_pending_chunks_async};
pub use ts_symbols::extract_symbols_treesitter;
