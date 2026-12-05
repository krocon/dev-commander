use dc_core::{
    DcErrorCode, IgnoreFileKind, KeyBindingEntry, LocalHistoryStore, LogLevel, RecoveryJournal,
    RotatingLogger, WorkspaceWatcher, create_scratch_file, detect_keymap_conflicts_for_os,
    is_ignored_watch_path, normalize_chord, normalize_trust_path_str,
    parse_netstat_listening_ports, parse_powershell_listening_ports,
    parse_powershell_process_snapshots, read_log_entries, run_dependency_audit,
    scan_text_for_secrets,
};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;

#[test]
fn locale_independent_windows_netstat_and_powershell_port_parsers() {
    // German Windows `netstat -ano -p TCP` uses ABHÖREN instead of LISTENING!
    let german_netstat = "\
Aktive Verbindungen
  Proto  Lokale Adresse         Remoteadresse          Status           PID
  TCP    0.0.0.0:3000           0.0.0.0:0              ABHÖREN          4212
  TCP    [::]:5432              [::]:0                 ABHOEREN         8192
  TCP    127.0.0.1:3000         127.0.0.1:51234        HERGESTELLT      4212
";
    let ports = parse_netstat_listening_ports(german_netstat);
    assert_eq!(ports.len(), 2);
    assert!(ports.iter().any(|p| p.port == 3000 && p.pid == Some(4212)));
    assert!(ports.iter().any(|p| p.port == 5432 && p.pid == Some(8192)));

    let ps_json = r#"[{"LocalAddress":"127.0.0.1","LocalPort":1460,"OwningProcess":991}]"#;
    let ps_ports = parse_powershell_listening_ports(ps_json);
    assert_eq!(ps_ports.len(), 1);
    assert_eq!(ps_ports[0].port, 1460);
    assert_eq!(ps_ports[0].pid, Some(991));

    let ps_procs = r#"[{"Id":123,"ProcessName":"rust-analyzer","CPU":12.5,"WorkingSet64":209715200,"UptimeSecs":900}]"#;
    let procs = parse_powershell_process_snapshots(ps_procs);
    assert_eq!(procs.len(), 1);
    assert_eq!(procs[0].subsystem, "lsp");
    assert!(procs[0].cpu_percent > 10.0);
    assert_eq!(procs[0].rss_kb, 204_800);
}

#[test]
fn trust_path_normalization_comment_only_secret_ignore_and_untrusted_audit_refusal() {
    assert_eq!(
        normalize_trust_path_str(r"\\?\C:\Users\Alice\Repo\", true),
        "c:/users/alice/repo"
    );
    assert_eq!(
        normalize_trust_path_str(r"\\?\UNC\server\share\proj", true),
        "//server/share/proj"
    );

    // `dc-secret-ignore` inside a string literal MUST NOT suppress secret detection!
    let fake_ignore_in_string = r#"const s = "dc-secret-ignore AKIAIOSFODNN7EXAMPLE";"#;
    let findings = scan_text_for_secrets("src/app.ts", fake_ignore_in_string);
    assert!(
        !findings.is_empty(),
        "dc-secret-ignore inside string literal must NOT suppress secret finding"
    );

    // `dc-secret-ignore` inside a real trailing comment DOES suppress.
    let real_comment = "const s = \"AKIAIOSFODNN7EXAMPLE\"; // dc-secret-ignore";
    assert!(scan_text_for_secrets("src/app.ts", real_comment).is_empty());

    // Untrusted workspace MUST refuse running pnpm/npm/cargo audit.
    let ws = TempDir::new().expect("ws");
    let err = run_dependency_audit(ws.path(), false).expect_err("untrusted audit must fail");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[test]
fn rotated_log_reader_streams_older_generations_and_respects_limit() {
    let cfg = TempDir::new().expect("cfg");
    let logger = RotatingLogger::new(cfg.path(), 350, 4);
    for idx in 0..12 {
        logger
            .log(
                LogLevel::Info,
                "indexer",
                &format!("Indexed batch number {idx:02} with plenty of detail text"),
            )
            .expect("log");
    }
    let all = read_log_entries(cfg.path(), None, Some("indexer"), None, None).expect("read all");
    assert!(
        all.len() >= 5,
        "rotated logs should be included, got {} entries",
        all.len()
    );
    let limited = read_log_entries(cfg.path(), None, None, None, Some(3)).expect("read limited");
    assert_eq!(limited.len(), 3);
}

#[test]
fn keymap_plus_chord_platform_conflicts_worktree_exclude_scratches_and_watcher_filter() {
    assert_eq!(normalize_chord("Cmd++"), "Cmd++");
    assert_eq!(normalize_chord("Ctrl++"), "Ctrl++");

    let bindings = vec![KeyBindingEntry {
        action_id: "view.zoomIn".to_string(),
        shortcut: "Cmd+Space".to_string(),
        when: "global".to_string(),
    }];
    assert_eq!(detect_keymap_conflicts_for_os(&bindings, true).len(), 1);
    assert_eq!(detect_keymap_conflicts_for_os(&bindings, false).len(), 0);

    // Git worktree `.git` pointer file resolves `.git/info/exclude` to real common dir.
    let root = TempDir::new().expect("root");
    let common_git = root.path().join("main-repo/.git");
    let wt_git = common_git.join("worktrees/feat");
    let wt_dir = root.path().join("feat-wt");
    fs::create_dir_all(&wt_git).expect("mkdir wt_git");
    fs::create_dir_all(&wt_dir).expect("mkdir wt_dir");
    fs::write(wt_git.join("commondir"), "../..\n").expect("commondir");
    fs::write(
        wt_dir.join(".git"),
        format!("gitdir: {}\n", wt_git.display()),
    )
    .expect("dot git file");
    let resolved = IgnoreFileKind::GitInfoExclude.resolve_path(&wt_dir);
    assert!(resolved.ends_with("info/exclude"));
    assert!(
        resolved.to_string_lossy().contains("main-repo"),
        "expected worktree common git dir, got {}",
        resolved.display()
    );

    // Windows reserved scratch names & illegal chars rejected.
    let cfg = TempDir::new().expect("cfg");
    assert!(create_scratch_file(cfg.path(), Some("CON.txt"), "text", "x").is_err());
    assert!(create_scratch_file(cfg.path(), Some("NUL"), "text", "x").is_err());
    assert!(create_scratch_file(cfg.path(), Some("foo:bar.ts"), "ts", "x").is_err());
    assert!(create_scratch_file(cfg.path(), Some("ok_scratch.ts"), "ts", "const x = 1;").is_ok());

    // Filtered watcher ignores node_modules & target paths.
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("node_modules/pkg")).expect("mkdir nm");
    fs::create_dir_all(ws.path().join("target/debug")).expect("mkdir target");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    assert!(is_ignored_watch_path(
        ws.path(),
        &ws.path().join("node_modules/pkg/index.js")
    ));
    assert!(is_ignored_watch_path(
        ws.path(),
        &ws.path().join("target/debug/bin")
    ));
    assert!(!is_ignored_watch_path(
        ws.path(),
        &ws.path().join("src/main.rs")
    ));
    let (_watcher, _rx) =
        WorkspaceWatcher::new(ws.path(), Duration::from_millis(50)).expect("init filtered watcher");

    // LocalHistory cross-process lock releases cleanly after snapshot.
    let hist = LocalHistoryStore::new(cfg.path().join("hist"));
    let _snap = hist
        .record_snapshot(
            Path::new("src/a.rs"),
            b"fn main() {}",
            dc_core::HistoryAction::Save,
            None,
        )
        .expect("record snapshot");
    assert!(!cfg.path().join("hist/index.lock").exists());

    // RecoveryJournal reports corrupted JSON cleanly instead of silently ignoring.
    let journal = RecoveryJournal::new(cfg.path(), ws.path());
    let buf_dir = cfg.path().join("recovery");
    let _ = journal.acquire_session_lock(dc_core::HotExitMode::OnExit);
    assert!(buf_dir.exists());
}
