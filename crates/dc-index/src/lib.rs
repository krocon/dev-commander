//! Persistent SQLite + FTS5 background workspace indexer, complexity/metrics, clone & dead-code engine.

pub mod analysis;
pub mod background;
pub mod models;
pub mod parser;
pub mod store;
pub mod ts_symbols;

pub use analysis::{
    analyze_file_metrics, analyze_workspace_metrics, detect_code_clones, detect_dead_code,
};
pub use background::{BackgroundIndexerHandle, start_background_indexer};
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
pub use store::WorkspaceIndexStore;
pub use ts_symbols::extract_symbols_treesitter;
