use super::WorkspaceIndexStore;
use crate::models::{IndexProgressEvent, IndexStats};
use dc_core::DcErrorCode;
use std::cell::RefCell;
use std::path::PathBuf;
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
