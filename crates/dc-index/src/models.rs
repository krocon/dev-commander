use serde::{Deserialize, Serialize};

/// Indexed metadata for a single workspace file stored in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedFileRecord {
    pub rel_path: String,
    pub language: String,
    pub size_bytes: u64,
    pub mtime_secs: i64,
    pub content_hash: String,
    pub line_count: u32,
    pub last_indexed_at: i64,
}

/// Extracted top-level or container-scoped symbol stored in the workspace index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedSymbol {
    pub rel_path: String,
    pub name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    pub signature: String,
    pub line: u32,
    pub column: u32,
    pub exported: bool,
}

/// Directed import, re-export, or module-reference edge extracted from a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportEdgeRecord {
    pub source_path: String,
    pub specifier: String,
    pub kind: String,
    pub line: u32,
    pub imported_names: Vec<String>,
}

/// CSS custom property (`--var-name`) declaration indexed for token lookup and hover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CssVariableRecord {
    pub name: String,
    pub value: String,
    pub rel_path: String,
    pub line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
}

/// Streaming progress update emitted during workspace indexing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IndexProgressEvent {
    pub phase: String,
    pub processed_files: u64,
    pub total_files: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub current_file: Option<String>,
    pub elapsed_ms: u64,
}

/// Aggregate counters returned after indexing or querying store statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IndexStats {
    pub indexed_files: u64,
    pub skipped_files: u64,
    pub removed_files: u64,
    pub total_symbols: u64,
    pub total_imports: u64,
    pub total_css_variables: u64,
    pub elapsed_ms: u64,
    pub db_size_bytes: u64,
}

/// Ranked symbol search result returned by `WorkspaceIndexStore::search_symbols`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SymbolQueryHit {
    pub rel_path: String,
    pub name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub container: Option<String>,
    pub signature: String,
    pub line: u32,
    pub column: u32,
    pub exported: bool,
    pub score: f64,
}

/// Ranked full-text search result returned by `WorkspaceIndexStore::search_fulltext`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FullTextQueryHit {
    pub rel_path: String,
    pub language: String,
    pub line: u32,
    pub snippet: String,
    pub score: f64,
}

/// Complexity and size measurements for a single function or method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FunctionComplexityMetric {
    pub name: String,
    pub kind: String,
    pub start_line: u32,
    pub end_line: u32,
    pub line_count: u32,
    pub param_count: u32,
    pub max_nesting: u32,
    pub cyclomatic_complexity: u32,
    pub cognitive_complexity: u32,
}

/// File-level code metrics and maintainability summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FileMetricsSummary {
    pub rel_path: String,
    pub language: String,
    pub total_lines: u32,
    pub sloc: u32,
    pub comment_lines: u32,
    pub blank_lines: u32,
    pub class_count: u32,
    pub function_count: u32,
    pub avg_cyclomatic: f64,
    pub max_cyclomatic: u32,
    pub avg_cognitive: f64,
    pub max_cognitive: u32,
    pub maintainability_index: f64,
    pub functions: Vec<FunctionComplexityMetric>,
}

/// Single occurrence of a duplicated code region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CodeCloneInstance {
    pub rel_path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub snippet: String,
}

/// Group of Type-1 (exact) or Type-2 (parameterized) code clones across files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CodeCloneGroup {
    pub id: String,
    pub clone_type: String,
    pub token_count: usize,
    pub line_count: u32,
    pub similarity: f64,
    pub instances: Vec<CodeCloneInstance>,
}

/// Classification of static dead-code and unused-asset findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DeadCodeIssueKind {
    UnreachableCode,
    UnusedExport,
    OrphanFile,
    UnusedDependency,
}

/// Static dead-code, unused export, orphan file, or unused dependency finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DeadCodeIssue {
    pub kind: DeadCodeIssueKind,
    pub rel_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub symbol: Option<String>,
    pub line: u32,
    pub message: String,
    pub confidence: f64,
}
