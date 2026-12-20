//! Persistent-worker parallel parser and pipelined deterministic SQLite bulk writer (`crates/dc-index`).
//!
//! Eliminates per-batch thread respawning, reuses a single `tree_sitter::Parser` per worker thread
//! (parsing each file ONCE for both symbols and semantic chunks), preserves canonical `rel_path`
//! insertion order via a bounded reorder buffer, and streams SQLite writes into `BEGIN IMMEDIATE`
//! transactions concurrently with background parsing.

use crate::batch_writer::{
    PreparedBatchWriters, collect_index_stats, delete_file_rows, drop_secondary_indexes_for_bulk,
    load_existing_file_meta, map_sqlite_err, recreate_secondary_indexes,
};
use crate::chunks::{CodeChunkRecord, extract_code_chunks_with_tree};
use crate::models::{
    CssVariableRecord, ImportEdgeRecord, IndexProgressEvent, IndexStats, IndexedSymbol,
};
use crate::parser::{
    count_lines, detect_language, extract_css_variables, extract_imports, extract_symbols,
    is_binary_bytes, sha256_hex, walk_workspace_paths,
};
use crate::ts_symbols::extract_symbols_from_native_tree;
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tree_sitter::{Language, Parser, Tree};

const FRESH_BULK_THRESHOLD: usize = 128;
const FRESH_TX_COMMIT_BATCH: usize = 2_048;
const INCREMENTAL_TX_COMMIT_BATCH: usize = 256;
const MAX_IN_FLIGHT_FILES: usize = 128;
const PROGRESS_EMIT_INTERVAL: u64 = 100;

#[derive(Debug, Clone)]
pub(crate) struct ExistingFileMeta {
    pub(crate) mtime_secs: i64,
    pub(crate) mtime_nanos: i64,
    pub(crate) size_bytes: u64,
    pub(crate) content_hash: String,
}

#[derive(Debug)]
pub(crate) struct ParsedFileData {
    pub(crate) rel_path: String,
    pub(crate) language: String,
    pub(crate) size_bytes: u64,
    pub(crate) mtime_secs: i64,
    pub(crate) mtime_nanos: i64,
    pub(crate) content_hash: String,
    pub(crate) line_count: u32,
    pub(crate) content: String,
    pub(crate) symbols: Vec<IndexedSymbol>,
    pub(crate) imports: Vec<ImportEdgeRecord>,
    pub(crate) css_vars: Vec<CssVariableRecord>,
    pub(crate) chunks: Vec<CodeChunkRecord>,
    pub(crate) is_update: bool,
}

enum WorkerItemOutcome {
    Unchanged,
    SkippedBinaryOrLarge(String),
    Indexed(Box<ParsedFileData>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeGrammar {
    TypeScript,
    Tsx,
    JavaScript,
    Rust,
    Python,
    Java,
    Sql,
    Css,
}

impl NativeGrammar {
    fn for_file(rel_path: &str, language: &str) -> Option<Self> {
        match language {
            "typescript" => Some(if rel_path.ends_with(".tsx") {
                Self::Tsx
            } else {
                Self::TypeScript
            }),
            "javascript" => Some(Self::JavaScript),
            "rust" => Some(Self::Rust),
            "python" => Some(Self::Python),
            "java" => Some(Self::Java),
            "sql" => Some(Self::Sql),
            "css" | "scss" => Some(Self::Css),
            _ => None,
        }
    }

    fn language(self) -> Language {
        match self {
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
        }
    }
}

/// Reusable per-worker native Tree-sitter parser avoiding per-file `Parser::new()` allocations
/// and double parsing between symbol extraction and semantic chunk extraction.
pub(crate) struct WorkerParser {
    parser: Parser,
    active_grammar: Option<NativeGrammar>,
}

impl WorkerParser {
    pub(crate) fn new() -> Self {
        Self {
            parser: Parser::new(),
            active_grammar: None,
        }
    }

    fn parse_native(&mut self, rel_path: &str, language: &str, text: &str) -> Option<Tree> {
        let grammar = NativeGrammar::for_file(rel_path, language)?;
        if self.active_grammar != Some(grammar) {
            let lang = grammar.language();
            if self.parser.set_language(&lang).is_err() {
                self.active_grammar = None;
                return None;
            }
            self.active_grammar = Some(grammar);
        }
        self.parser.parse(text, None)
    }

    /// Parses UTF-8 source text once and extracts symbols, imports, CSS vars, and chunks.
    pub(crate) fn extract_all(
        &mut self,
        rel_path: &str,
        language: &str,
        content: &str,
    ) -> (
        Vec<IndexedSymbol>,
        Vec<ImportEdgeRecord>,
        Vec<CssVariableRecord>,
        Vec<CodeChunkRecord>,
    ) {
        let (symbols, chunks) = if NativeGrammar::for_file(rel_path, language).is_some() {
            let tree = self.parse_native(rel_path, language, content);
            let syms = match tree
                .as_ref()
                .and_then(|t| extract_symbols_from_native_tree(rel_path, language, content, t))
            {
                Some(found) if !found.is_empty() => found,
                _ => extract_symbols(rel_path, language, content),
            };
            let chunks = extract_code_chunks_with_tree(rel_path, language, content, tree.as_ref());
            (syms, chunks)
        } else {
            let syms = extract_symbols(rel_path, language, content);
            let chunks = extract_code_chunks_with_tree(rel_path, language, content, None);
            (syms, chunks)
        };
        let imports = extract_imports(rel_path, language, content);
        let css_vars = extract_css_variables(rel_path, language, content);
        (symbols, imports, css_vars, chunks)
    }
}

fn process_file_with_parser(
    rel: &str,
    abs: &Path,
    existing: Option<&ExistingFileMeta>,
    max_file_bytes: u64,
    parser: &mut WorkerParser,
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
    let (symbols, imports, css_vars, chunks) = parser.extract_all(rel, &language, &content);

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

struct PipelineCounters {
    next_seq: i64,
    indexed_count: u64,
    skipped_files: u64,
    removed_count: u64,
    processed_files: u64,
    last_emitted_processed: u64,
}

enum PendingMutation {
    Delete(String),
    Upsert(Box<ParsedFileData>),
}

/// Runs the persistent-worker parallel parse + pipelined deterministic SQLite writer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_parallel_workspace_index(
    conn: &mut Connection,
    db_path: Option<&Path>,
    worker_threads: usize,
    max_file_bytes: u64,
    access_seq: &mut i64,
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
    let existing = load_existing_file_meta(conn)?;

    let discovered_set: HashSet<&str> = discovered.iter().map(|(rel, _)| rel.as_str()).collect();
    let mut removed_missing: Vec<String> = existing
        .keys()
        .filter(|rel| !discovered_set.contains(rel.as_str()))
        .cloned()
        .collect();
    removed_missing.sort();

    let now_secs = current_unix_secs();
    let mut counters = PipelineCounters {
        next_seq: *access_seq,
        indexed_count: 0,
        skipped_files: 0,
        removed_count: u64::try_from(removed_missing.len()).unwrap_or(u64::MAX),
        processed_files: 0,
        last_emitted_processed: 0,
    };

    if !removed_missing.is_empty() {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| map_sqlite_err(err, db_path))?;
        for rel in &removed_missing {
            delete_file_rows(&tx, rel)?;
        }
        tx.commit().map_err(|err| map_sqlite_err(err, db_path))?;
    }

    let use_bulk_mode = discovered.len() >= FRESH_BULK_THRESHOLD;
    let is_fresh_bulk = use_bulk_mode && existing.is_empty();
    let tx_batch_size = if is_fresh_bulk {
        FRESH_TX_COMMIT_BATCH
    } else {
        INCREMENTAL_TX_COMMIT_BATCH
    };

    if use_bulk_mode {
        let _ = conn.execute_batch("PRAGMA wal_autocheckpoint = 0;");
    }
    if is_fresh_bulk {
        let _ = conn.execute_batch("PRAGMA foreign_keys = OFF;");
        drop_secondary_indexes_for_bulk(conn, db_path)?;
    }

    let pipeline_result = if discovered.is_empty() {
        Ok(())
    } else {
        run_scoped_pipeline(
            conn,
            db_path,
            &discovered,
            &existing,
            worker_threads,
            max_file_bytes,
            now_secs,
            tx_batch_size,
            total_files,
            started,
            cancel,
            progress,
            &mut counters,
        )
    };

    // Always restore secondary indexes, foreign_keys, and WAL autocheckpoint on EVERY exit path.
    let mut restore_err: Option<DcError> = None;
    if is_fresh_bulk {
        if let Err(err) = recreate_secondary_indexes(conn, db_path) {
            restore_err = Some(err);
        }
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    }
    if use_bulk_mode {
        let _ = conn.execute_batch("PRAGMA wal_autocheckpoint = 1000;");
    }

    *access_seq = counters.next_seq;
    pipeline_result?;
    if let Some(err) = restore_err {
        return Err(err);
    }

    let stats = collect_index_stats(
        conn,
        db_path,
        counters.indexed_count,
        counters.skipped_files,
        counters.removed_count,
        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    )?;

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

#[allow(clippy::too_many_arguments)]
fn run_scoped_pipeline(
    conn: &mut Connection,
    db_path: Option<&Path>,
    discovered: &[(String, PathBuf)],
    existing: &HashMap<String, ExistingFileMeta>,
    worker_threads: usize,
    max_file_bytes: u64,
    now_secs: i64,
    tx_batch_size: usize,
    total_files: u64,
    started: Instant,
    cancel: Option<&AtomicBool>,
    progress: Option<&dyn Fn(IndexProgressEvent)>,
    counters: &mut PipelineCounters,
) -> DcResult<()> {
    let total_len = discovered.len();
    let worker_count = worker_threads.min(total_len).max(1);
    let next_idx = AtomicUsize::new(0);
    let next_committed = AtomicUsize::new(0);
    let abort = AtomicBool::new(false);
    let (tx_chan, rx_chan) = mpsc::sync_channel::<(usize, WorkerItemOutcome)>(MAX_IN_FLIGHT_FILES);

    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let sender = tx_chan.clone();
            let next_idx_ref = &next_idx;
            let next_committed_ref = &next_committed;
            let abort_ref = &abort;
            handles.push(scope.spawn(move || {
                let mut parser = WorkerParser::new();
                loop {
                    if abort_ref.load(Ordering::Relaxed)
                        || cancel.is_some_and(|c| c.load(Ordering::Relaxed))
                    {
                        break;
                    }
                    let peek = next_idx_ref.load(Ordering::Relaxed);
                    if peek >= total_len {
                        break;
                    }
                    let committed = next_committed_ref.load(Ordering::Acquire);
                    if peek >= committed + MAX_IN_FLIGHT_FILES {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    let idx = next_idx_ref.fetch_add(1, Ordering::Relaxed);
                    if idx >= total_len {
                        break;
                    }
                    let (rel, abs) = &discovered[idx];
                    let outcome = process_file_with_parser(
                        rel,
                        abs,
                        existing.get(rel.as_str()),
                        max_file_bytes,
                        &mut parser,
                    );
                    if sender.send((idx, outcome)).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(tx_chan);

        let writer_res = consume_ordered_outcomes(
            conn,
            db_path,
            discovered,
            existing,
            &rx_chan,
            &next_committed,
            &abort,
            now_secs,
            tx_batch_size,
            total_files,
            started,
            cancel,
            progress,
            counters,
        );

        abort.store(true, Ordering::Release);
        drop(rx_chan);
        for handle in handles {
            let _ = handle.join();
        }
        writer_res
    })
}

fn classify_ordered_item(
    item: WorkerItemOutcome,
    current_rel: &str,
    existing: &HashMap<String, ExistingFileMeta>,
    total_files: u64,
    started: Instant,
    progress: Option<&dyn Fn(IndexProgressEvent)>,
    counters: &mut PipelineCounters,
) -> Option<PendingMutation> {
    counters.processed_files += 1;
    let mutation = match item {
        WorkerItemOutcome::Unchanged => {
            counters.skipped_files += 1;
            None
        }
        WorkerItemOutcome::SkippedBinaryOrLarge(rel) => {
            counters.skipped_files += 1;
            if existing.contains_key(&rel) {
                counters.removed_count += 1;
                Some(PendingMutation::Delete(rel))
            } else {
                None
            }
        }
        WorkerItemOutcome::Indexed(parsed) => Some(PendingMutation::Upsert(parsed)),
    };

    if counters.processed_files - counters.last_emitted_processed >= PROGRESS_EMIT_INTERVAL {
        counters.last_emitted_processed = counters.processed_files;
        emit_progress(
            progress,
            "indexing",
            counters.processed_files,
            total_files,
            Some(current_rel.to_owned()),
            started,
        );
    }
    mutation
}

fn apply_mutation(
    writers: &mut PreparedBatchWriters<'_>,
    tx: &Transaction<'_>,
    mutation: PendingMutation,
    now_secs: i64,
    db_path: Option<&Path>,
    counters: &mut PipelineCounters,
) -> DcResult<()> {
    match mutation {
        PendingMutation::Delete(rel) => delete_file_rows(tx, &rel),
        PendingMutation::Upsert(parsed) => {
            counters.next_seq += 1;
            counters.indexed_count += 1;
            writers.upsert(tx, &parsed, now_secs, counters.next_seq, db_path)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn consume_ordered_outcomes(
    conn: &mut Connection,
    db_path: Option<&Path>,
    discovered: &[(String, PathBuf)],
    existing: &HashMap<String, ExistingFileMeta>,
    rx: &mpsc::Receiver<(usize, WorkerItemOutcome)>,
    next_committed: &AtomicUsize,
    abort: &AtomicBool,
    now_secs: i64,
    tx_batch_size: usize,
    total_files: u64,
    started: Instant,
    cancel: Option<&AtomicBool>,
    progress: Option<&dyn Fn(IndexProgressEvent)>,
    counters: &mut PipelineCounters,
) -> DcResult<()> {
    let mut pending: BTreeMap<usize, WorkerItemOutcome> = BTreeMap::new();
    let mut next_expected: usize = 0;
    let mut channel_closed = false;

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            abort.store(true, Ordering::Release);
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                "Workspace indexing cancelled",
            ));
        }

        let mut first_mutation: Option<PendingMutation> = None;
        while first_mutation.is_none() {
            if let Some(item) = pending.remove(&next_expected) {
                let rel = &discovered[next_expected].0;
                next_expected += 1;
                next_committed.store(next_expected, Ordering::Release);
                first_mutation = classify_ordered_item(
                    item,
                    rel,
                    existing,
                    total_files,
                    started,
                    progress,
                    counters,
                );
                continue;
            }
            if channel_closed {
                break;
            }
            match rx.recv() {
                Ok((idx, outcome)) => {
                    pending.insert(idx, outcome);
                }
                Err(_) => channel_closed = true,
            }
        }

        let Some(first) = first_mutation else {
            break;
        };

        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| map_sqlite_err(err, db_path))?;
        {
            let mut writers = PreparedBatchWriters::new(&tx, db_path)?;
            apply_mutation(&mut writers, &tx, first, now_secs, db_path, counters)?;
            let mut written_in_tx: usize = 1;

            while written_in_tx < tx_batch_size {
                if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                    abort.store(true, Ordering::Release);
                    return Err(DcError::new(
                        DcErrorCode::Cancelled,
                        "Workspace indexing cancelled",
                    ));
                }

                while written_in_tx < tx_batch_size
                    && let Some(item) = pending.remove(&next_expected)
                {
                    let rel = &discovered[next_expected].0;
                    next_expected += 1;
                    next_committed.store(next_expected, Ordering::Release);
                    if let Some(mutation) = classify_ordered_item(
                        item,
                        rel,
                        existing,
                        total_files,
                        started,
                        progress,
                        counters,
                    ) {
                        apply_mutation(&mut writers, &tx, mutation, now_secs, db_path, counters)?;
                        written_in_tx += 1;
                    }
                }

                if written_in_tx >= tx_batch_size || channel_closed {
                    break;
                }
                match rx.recv() {
                    Ok((idx, outcome)) => {
                        pending.insert(idx, outcome);
                    }
                    Err(_) => channel_closed = true,
                }
            }
        }
        tx.commit().map_err(|err| map_sqlite_err(err, db_path))?;
    }

    if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
        return Err(DcError::new(
            DcErrorCode::Cancelled,
            "Workspace indexing cancelled",
        ));
    }

    if counters.processed_files > counters.last_emitted_processed {
        let last_file = discovered.last().map(|(rel, _)| rel.clone());
        emit_progress(
            progress,
            "indexing",
            counters.processed_files,
            total_files,
            last_file,
            started,
        );
    }

    Ok(())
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

pub(crate) fn extract_mtime(meta: &std::fs::Metadata) -> (i64, i64) {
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

pub(crate) fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunks::extract_code_chunks;
    use crate::store::WorkspaceIndexStore;
    use tempfile::TempDir;

    #[test]
    fn worker_parser_single_parse_matches_standalone_extractors() {
        let samples = [
            (
                "src/app.ts",
                "typescript",
                "import { helper } from './helper';\nexport class AppService {\n  run(x: number): number { return helper(x); }\n}\n",
            ),
            (
                "src/lib.rs",
                "rust",
                "use std::path::Path;\npub struct IndexEngine;\nimpl IndexEngine {\n    pub fn build(&self, p: &Path) -> usize { p.as_os_str().len() }\n}\n",
            ),
            (
                "src/billing.py",
                "python",
                "from dataclasses import dataclass\nclass Invoice:\n    def total(self, a: int) -> int:\n        return a * 2\n",
            ),
            (
                "src/theme.css",
                "css",
                ":root { --dc-bg: #111; --dc-fg: #eee; }\n",
            ),
            (
                "Cargo.toml",
                "toml",
                "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
            ),
        ];

        let mut parser = WorkerParser::new();
        for (rel, lang, content) in samples {
            let (syms, imps, css, chunks) = parser.extract_all(rel, lang, content);
            assert_eq!(
                syms,
                extract_symbols(rel, lang, content),
                "symbols mismatch for {rel}"
            );
            assert_eq!(
                imps,
                extract_imports(rel, lang, content),
                "imports mismatch for {rel}"
            );
            assert_eq!(
                css,
                extract_css_variables(rel, lang, content),
                "css vars mismatch for {rel}"
            );
            assert_eq!(
                chunks,
                extract_code_chunks(rel, lang, content),
                "chunks mismatch for {rel}"
            );
        }
    }

    #[test]
    fn parallel_indexing_is_100_percent_deterministic_across_worker_counts() {
        let ws = TempDir::new().expect("ws tempdir");
        for i in 0..160usize {
            let dir = ws.path().join(format!("pkg/mod_{:02}", i % 8));
            std::fs::create_dir_all(&dir).expect("mkdir");
            if i % 2 == 0 {
                std::fs::write(
                    dir.join(format!("file_{i:03}.ts")),
                    format!(
                        "import {{ x }} from './dep_{i}';\nexport class Service{i:03} {{\n  compute(v: number): number {{ return v + {i}; }}\n}}\n"
                    ),
                )
                .expect("write ts");
            } else {
                std::fs::write(
                    dir.join(format!("file_{i:03}.rs")),
                    format!(
                        "pub struct Engine{i:03};\nimpl Engine{i:03} {{\n    pub fn run(&self) -> usize {{ {i} }}\n}}\n"
                    ),
                )
                .expect("write rs");
            }
        }

        let cache1 = TempDir::new().expect("cache1");
        let cache8 = TempDir::new().expect("cache8");
        let db1 = cache1.path().join("single.sqlite3");
        let db8 = cache8.path().join("parallel.sqlite3");

        let mut store1 = WorkspaceIndexStore::open(&db1).expect("open store1");
        store1.set_worker_threads(1);
        let stats1 = store1.index_workspace(ws.path(), None).expect("index 1t");

        let mut store8 = WorkspaceIndexStore::open(&db8).expect("open store8");
        store8.set_worker_threads(8);
        let stats8 = store8.index_workspace(ws.path(), None).expect("index 8t");

        assert_eq!(stats1.indexed_files, 160);
        assert_eq!(stats1.indexed_files, stats8.indexed_files);
        assert_eq!(stats1.total_symbols, stats8.total_symbols);
        assert_eq!(stats1.total_imports, stats8.total_imports);
        assert!(stats8.db_size_bytes > 0);

        let files1: Vec<String> = store1
            .list_files()
            .expect("files1")
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        let files8: Vec<String> = store8
            .list_files()
            .expect("files8")
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        assert_eq!(files1, files8);

        let syms1 = store1.search_symbols("", 500).expect("syms1");
        let syms8 = store8.search_symbols("", 500).expect("syms8");
        assert_eq!(syms1, syms8);

        let imps1 = store1.list_imports().expect("imps1");
        let imps8 = store8.list_imports().expect("imps8");
        assert_eq!(imps1, imps8);
    }

    #[test]
    fn cooperative_cancellation_aborts_cleanly_and_restores_indexes() {
        let ws = TempDir::new().expect("ws tempdir");
        for i in 0..150usize {
            std::fs::write(
                ws.path().join(format!("mod_{i:03}.ts")),
                format!("export function fn_{i:03}(a: number): number {{ return a + {i}; }}\n"),
            )
            .expect("write ts");
        }
        let cache = TempDir::new().expect("cache");
        let db = cache.path().join("cancel.sqlite3");
        let mut store = WorkspaceIndexStore::open(&db).expect("open store");

        let cancel = AtomicBool::new(true);
        let err = store
            .index_workspace_cancellable(ws.path(), Some(&cancel), None)
            .expect_err("pre-cancelled indexing must return Cancelled");
        assert_eq!(err.code, DcErrorCode::Cancelled);

        // Subsequent uncancelled index succeeds cleanly with all indexes intact.
        let stats = store
            .index_workspace(ws.path(), None)
            .expect("index after cancel");
        assert_eq!(stats.indexed_files, 150);
        assert_eq!(store.search_symbols("fn_042", 5).expect("query").len(), 1);
    }
}
