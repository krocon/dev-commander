use super::*;
use std::fs;
use std::sync::Mutex;
use std::time::Instant;
use tempfile::TempDir;

#[test]
fn respects_gitignore_and_skips_binary_files() {
    let dir = TempDir::new().expect("create temp workspace");
    fs::write(dir.path().join(".gitignore"), "ignored_dir/\n*.log\n").expect("write gitignore");
    fs::create_dir_all(dir.path().join("src")).expect("create src");
    fs::create_dir_all(dir.path().join("ignored_dir")).expect("create ignored dir");

    fs::write(
        dir.path().join("src/main.rs"),
        "fn needle_func() {\n    println!(\"needle_func\");\n}\n",
    )
    .expect("write main.rs");
    fs::write(
        dir.path().join("ignored_dir/secret.rs"),
        "fn needle_func() {}\n",
    )
    .expect("write ignored file");
    fs::write(dir.path().join("debug.log"), "needle_func in log\n").expect("write log");
    fs::write(
        dir.path().join("src/blob.bin"),
        b"needle_func\0\x01\x02binary",
    )
    .expect("write binary");

    let hits = Mutex::new(Vec::new());
    let opts = WorkspaceSearchOptions {
        query: "needle_func".to_string(),
        ..WorkspaceSearchOptions::default()
    };

    let stats = search_workspace(dir.path(), &opts, None, |hit| {
        hits.lock().expect("lock hits").push(hit);
    })
    .expect("search workspace");

    let collected = hits.into_inner().expect("extract hits");
    assert_eq!(stats.total_hits, 2);
    assert_eq!(stats.files_with_hits, 1);
    assert!(!stats.cancelled);
    assert!(collected.iter().all(|h| h.rel_path == "src/main.rs"));
    assert_eq!(collected[0].line_number, 1);
    assert_eq!(collected[0].column, 4);
    assert_eq!(collected[0].end_column, 15);
}

#[test]
fn filters_by_include_and_exclude_file_masks() {
    let dir = TempDir::new().expect("create temp workspace");
    fs::create_dir_all(dir.path().join("src")).expect("create src");

    fs::write(dir.path().join("src/app.ts"), "export const token = 1;\n").expect("write app");
    fs::write(
        dir.path().join("src/app.spec.ts"),
        "export const token = 2;\n",
    )
    .expect("write spec");
    fs::write(dir.path().join("src/readme.md"), "token in docs\n").expect("write md");

    let hits = Mutex::new(Vec::new());
    let opts = WorkspaceSearchOptions {
        query: "token".to_string(),
        file_masks: vec!["*.ts, !*.spec.ts".to_string()],
        ..WorkspaceSearchOptions::default()
    };

    search_workspace(dir.path(), &opts, None, |hit| {
        hits.lock().expect("lock hits").push(hit);
    })
    .expect("search with masks");

    let collected = hits.into_inner().expect("extract hits");
    assert_eq!(collected.len(), 1);
    assert_eq!(collected[0].rel_path, "src/app.ts");
}

#[test]
fn supports_regex_whole_word_and_case_sensitivity() {
    let dir = TempDir::new().expect("create temp workspace");
    fs::write(
        dir.path().join("sample.ts"),
        "const foo = 1;\nconst foobar = 2;\nconst FOO = 3;\nconst item_42 = 4;\n",
    )
    .expect("write sample");

    // Whole word + case-sensitive
    let whole_hits = Mutex::new(Vec::new());
    let whole_opts = WorkspaceSearchOptions {
        query: "foo".to_string(),
        case_sensitive: true,
        whole_word: true,
        ..WorkspaceSearchOptions::default()
    };
    search_workspace(dir.path(), &whole_opts, None, |hit| {
        whole_hits.lock().expect("lock").push(hit);
    })
    .expect("whole word search");
    let whole_list = whole_hits.into_inner().expect("extract");
    assert_eq!(whole_list.len(), 1);
    assert_eq!(whole_list[0].line_number, 1);

    // Regex match
    let regex_hits = Mutex::new(Vec::new());
    let regex_opts = WorkspaceSearchOptions {
        query: r"item_\d+".to_string(),
        regex: true,
        ..WorkspaceSearchOptions::default()
    };
    search_workspace(dir.path(), &regex_opts, None, |hit| {
        regex_hits.lock().expect("lock").push(hit);
    })
    .expect("regex search");
    let regex_list = regex_hits.into_inner().expect("extract");
    assert_eq!(regex_list.len(), 1);
    assert_eq!(regex_list[0].matched_text, "item_42");
}

#[test]
fn honors_cancellation_flag() {
    let dir = TempDir::new().expect("create temp workspace");
    for i in 0..40 {
        fs::write(
            dir.path().join(format!("file_{i:02}.ts")),
            "const cancelTarget = true;\nconst cancelTarget2 = true;\n",
        )
        .expect("write file");
    }

    let cancel = AtomicBool::new(false);
    let seen = AtomicUsize::new(0);
    let opts = WorkspaceSearchOptions {
        query: "cancelTarget".to_string(),
        ..WorkspaceSearchOptions::default()
    };

    let stats = search_workspace(dir.path(), &opts, Some(&cancel), |_hit| {
        if seen.fetch_add(1, Ordering::Relaxed) == 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .expect("cancellable search");

    assert!(stats.cancelled);
    assert!(stats.total_hits < 80);
}

#[test]
fn replace_in_files_writes_atomically_respects_selection_and_records_local_history() {
    let work_dir = TempDir::new().expect("work dir");
    let history_dir = TempDir::new().expect("history dir");
    let history = LocalHistoryStore::new(history_dir.path());

    let file_a = work_dir.path().join("a.ts");
    let file_b = work_dir.path().join("b.ts");
    fs::write(&file_a, "const oldName = 1;\nconsole.log(oldName);\n").expect("write a");
    fs::write(&file_b, "const oldName = 2;\n").expect("write b");

    let opts = WorkspaceSearchOptions {
        query: "oldName".to_string(),
        whole_word: true,
        case_sensitive: true,
        ..WorkspaceSearchOptions::default()
    };

    let preview =
        preview_replace_in_files(work_dir.path(), &opts, "newName", None).expect("preview");
    assert_eq!(preview.len(), 2);
    assert_eq!(preview[0].match_count, 2);

    let selected = vec!["a.ts".to_string()];
    let summary = replace_in_files(
        work_dir.path(),
        &opts,
        "newName",
        Some(&selected),
        Some(&history),
        None,
    )
    .expect("replace in files");

    assert_eq!(summary.files_modified, 1);
    assert_eq!(summary.total_replacements, 2);
    assert_eq!(summary.skipped_files, 1);
    assert_eq!(summary.history_snapshot_ids.len(), 1);
    assert!(!summary.cancelled);

    // Selected file is updated; unselected file stays untouched.
    assert_eq!(
        fs::read_to_string(&file_a).expect("read a"),
        "const newName = 1;\nconsole.log(newName);\n"
    );
    assert_eq!(
        fs::read_to_string(&file_b).expect("read b"),
        "const oldName = 2;\n"
    );

    // Verify Local History backup snapshot exists and restores original content.
    let snapshots = history.list_snapshots(&file_a).expect("list snapshots");
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].action, HistoryAction::BatchReplace);
    assert_eq!(snapshots[0].id, summary.history_snapshot_ids[0]);

    history
        .restore_snapshot(&snapshots[0].id, &file_a)
        .expect("restore snapshot");
    assert_eq!(
        fs::read_to_string(&file_a).expect("read restored a"),
        "const oldName = 1;\nconsole.log(oldName);\n"
    );
}

#[test]
fn list_workspace_files_ranks_fuzzy_matches() {
    let dir = TempDir::new().expect("temp dir");
    fs::create_dir_all(dir.path().join("src/search")).expect("mkdir");
    fs::create_dir_all(dir.path().join("docs")).expect("mkdir");
    fs::write(dir.path().join("src/search/find-in-files.component.ts"), "").expect("write");
    fs::write(dir.path().join("src/search/quick-nav.component.ts"), "").expect("write");
    fs::write(dir.path().join("docs/finder-notes.md"), "").expect("write");

    let found = list_workspace_files(dir.path(), "find-in-files", 10).expect("list files");
    assert!(!found.is_empty());
    assert_eq!(found[0].rel_path, "src/search/find-in-files.component.ts");
}

#[test]
fn searches_thousands_of_files_quickly_and_streams_first_hit() {
    let dir = TempDir::new().expect("temp dir");
    for bucket in 0..20 {
        let sub = dir.path().join(format!("pkg_{bucket:02}"));
        fs::create_dir_all(&sub).expect("create bucket");
        for idx in 0..100 {
            let content = if bucket == 10 && idx == 50 {
                "export const fastStreamMarker = 'found';\n"
            } else {
                "export const value = 12345;\n"
            };
            fs::write(sub.join(format!("mod_{idx:03}.ts")), content).expect("write file");
        }
    }

    let start = Instant::now();
    let hits = Mutex::new(Vec::new());
    let opts = WorkspaceSearchOptions {
        query: "fastStreamMarker".to_string(),
        file_masks: vec!["*.ts".to_string()],
        ..WorkspaceSearchOptions::default()
    };

    let stats = search_workspace(dir.path(), &opts, None, |hit| {
        hits.lock().expect("lock").push(hit);
    })
    .expect("fast workspace search");

    let elapsed = start.elapsed();
    assert_eq!(stats.total_hits, 1);
    assert_eq!(stats.files_searched, 2_000);
    assert!(
        elapsed.as_millis() < 2_000,
        "parallel search over 2,000 files took too long: {elapsed:?}"
    );
}

#[test]
fn blocks_path_traversal_in_search_and_replace_scopes() {
    let root = TempDir::new().expect("ws root");
    let outside = TempDir::new().expect("outside dir");
    let secret_file = outside.path().join("secret.txt");
    fs::write(&secret_file, "SECRET_TOKEN").expect("write secret");

    let opts_dir = WorkspaceSearchOptions {
        query: "SECRET_TOKEN".to_string(),
        scope: SearchScope::Directory(outside.path().to_string_lossy().into_owned()),
        ..WorkspaceSearchOptions::default()
    };
    assert!(search_workspace(root.path(), &opts_dir, None, |_| {}).is_err());

    let opts_open = WorkspaceSearchOptions {
        query: "SECRET_TOKEN".to_string(),
        scope: SearchScope::OpenFiles(vec![secret_file.to_string_lossy().into_owned()]),
        ..WorkspaceSearchOptions::default()
    };
    assert!(replace_in_files(root.path(), &opts_open, "REDACTED", None, None, None).is_err());
    assert_eq!(
        fs::read_to_string(&secret_file).expect("read secret"),
        "SECRET_TOKEN"
    );
}
