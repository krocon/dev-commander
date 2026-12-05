use dc_index::{
    DeadCodeIssueKind, WorkspaceIndexStore, detect_dead_code, extract_symbols,
    start_background_indexer,
};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;

#[test]
fn camel_case_symbol_search_finds_workspace_file_store_via_wfs() {
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(
        ws.path().join("src/store.ts"),
        r#"
export class WorkspaceFileStore {
  async loadEntry(
    path: string,
    options: { readonly encoding: string },
  ): Promise<string> {
    const template = `class FakeInsideTemplate {}`;
    return `${path}:${options.encoding}:${template}`;
  }
}
export const { alphaHelper, betaHelper } = { alphaHelper: 1, betaHelper: 2 };
"#,
    )
    .expect("write store.ts");

    let mut store = WorkspaceIndexStore::open_in_memory().expect("open store");
    store.index_workspace(ws.path(), None).expect("index");

    // 1. CamelCase initials `"WFS"` MUST match `WorkspaceFileStore`!
    let hits = store.search_symbols("WFS", 10).expect("search WFS");
    assert!(
        hits.iter().any(|h| h.name == "WorkspaceFileStore"),
        "expected WorkspaceFileStore for 'WFS', got: {hits:?}"
    );
    assert_eq!(hits[0].name, "WorkspaceFileStore");

    // 2. Tree-sitter AST ignores fake class inside template literal and extracts destructured exports + multiline methods!
    let syms = extract_symbols(
        "src/store.ts",
        "typescript",
        &fs::read_to_string(ws.path().join("src/store.ts")).expect("read"),
    );
    assert!(syms.iter().any(|s| s.name == "WorkspaceFileStore"));
    assert!(
        syms.iter()
            .any(|s| s.name == "loadEntry" && s.container.as_deref() == Some("WorkspaceFileStore"))
    );
    assert!(syms.iter().any(|s| s.name == "alphaHelper" && s.exported));
    assert!(!syms.iter().any(|s| s.name == "FakeInsideTemplate"));
}

#[test]
fn dead_code_ignores_comments_and_strings_and_resolves_tsconfig_aliases() {
    let tsconfig = r#"{
      "compilerOptions": {
        "baseUrl": ".",
        "paths": { "@shared/*": ["src/shared/*"] }
      }
    }"#;
    let shared = "export function usedViaAlias(): number { return 42; }\nexport function trulyDeadExport(): number { return 0; }\n";
    let main_ts = r#"
import { usedViaAlias } from '@shared/util';
// Mention trulyDeadExport in a comment and "trulyDeadExport" in a string:
const note = "trulyDeadExport";
console.log(usedViaAlias(), note);
"#;

    let files = vec![
        ("tsconfig.json".to_string(), tsconfig.to_string()),
        ("src/shared/util.ts".to_string(), shared.to_string()),
        ("src/main.ts".to_string(), main_ts.to_string()),
    ];

    let issues = detect_dead_code(&files, None);
    // `trulyDeadExport` MUST still be flagged unused despite appearing in comment + string!
    assert!(
        issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnusedExport
                && i.symbol.as_deref() == Some("trulyDeadExport")
        }),
        "trulyDeadExport must be reported unused: {issues:?}"
    );
    // `src/shared/util.ts` MUST NOT be flagged as an orphan file because `@shared/util` resolved!
    assert!(
        !issues
            .iter()
            .any(|i| i.kind == DeadCodeIssueKind::OrphanFile && i.rel_path == "src/shared/util.ts"),
        "tsconfig alias target should not be orphan: {issues:?}"
    );
}

#[tokio::test]
async fn background_indexer_streams_and_incrementally_reindexes_watched_changes() {
    let ws = TempDir::new().expect("ws");
    let cache = TempDir::new().expect("cache");
    let db_path = cache.path().join("idx.sqlite3");

    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::create_dir_all(ws.path().join("node_modules/fake")).expect("mkdir nm");
    fs::write(ws.path().join("src/a.rs"), "pub struct AlphaEngine;\n").expect("write a.rs");
    fs::write(
        ws.path().join("node_modules/fake/index.js"),
        "export class IgnoredDep {}\n",
    )
    .expect("write nm");

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_cb = Arc::clone(&events);
    let handle = start_background_indexer(
        ws.path().to_path_buf(),
        db_path.clone(),
        true,
        Arc::new(move |ev| {
            if let Ok(mut guard) = events_cb.lock() {
                guard.push(ev);
            }
        }),
    )
    .expect("start background indexer");

    // Wait until watcher is actively subscribed.
    for _ in 0..40 {
        let ready = events
            .lock()
            .expect("lock")
            .iter()
            .any(|e| e.phase == "watching");
        if ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Mutate a source file AND an ignored node_modules file.
    fs::write(
        ws.path().join("src/a.rs"),
        "pub struct AlphaEngine;\npub struct BetaLiveSymbol;\n",
    )
    .expect("update a.rs");
    fs::write(
        ws.path().join("node_modules/fake/index.js"),
        "export class StillIgnored {}\n",
    )
    .expect("update nm");

    // Wait for incremental re-index.
    for _ in 0..40 {
        let inc = events
            .lock()
            .expect("lock")
            .iter()
            .any(|e| e.phase == "incremental");
        if inc {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    handle.cancel();
    let _ = handle.join().await.expect("join background indexer");

    let store = WorkspaceIndexStore::open(&db_path).expect("reopen store");
    let beta = store.search_symbols("BLS", 10).expect("search BLS");
    assert!(
        beta.iter().any(|h| h.name == "BetaLiveSymbol"),
        "live watcher should have incrementally indexed BetaLiveSymbol: {beta:?}"
    );
    let ignored = store
        .search_symbols("StillIgnored", 10)
        .expect("search ignored");
    assert!(ignored.is_empty());
}
