use super::*;

#[test]
fn groups_branches_into_prefix_folders() {
    let refs = vec![
        BranchRef {
            name: "main".into(),
            kind: BranchKind::Local,
            is_head: true,
            target_hash: "aaa".into(),
        },
        BranchRef {
            name: "feat/super-editor".into(),
            kind: BranchKind::Local,
            is_head: false,
            target_hash: "bbb".into(),
        },
        BranchRef {
            name: "fix/pty-cleanup".into(),
            kind: BranchKind::Local,
            is_head: false,
            target_hash: "ccc".into(),
        },
        BranchRef {
            name: "origin/main".into(),
            kind: BranchKind::Remote,
            is_head: false,
            target_hash: "aaa".into(),
        },
        BranchRef {
            name: "v0.1.0".into(),
            kind: BranchKind::Tag,
            is_head: false,
            target_hash: "aaa".into(),
        },
    ];

    let tree = group_branches_tree(&refs);
    assert_eq!(tree.len(), 4);
    assert!(tree[0].is_head);
    assert_eq!(tree[1].label, "Local");
    assert!(
        tree[1]
            .children
            .iter()
            .any(|n| n.is_folder && n.label == "feat")
    );
    assert!(
        tree[1]
            .children
            .iter()
            .any(|n| n.is_folder && n.label == "fix")
    );
    assert_eq!(tree[2].label, "Remote");
    assert_eq!(tree[3].label, "Tags");
}

#[test]
fn parses_gutter_diff_hunks_correctly() {
    let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
index 111..222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -2,0 +3,2 @@
+line added 1
+line added 2
@@ -10,2 +12,1 @@
-old line a
-old line b
+new line a
@@ -20 +21,0 @@
-deleted line
";
    let hunks = parse_gutter_diff_hunks(diff);
    assert_eq!(hunks.len(), 3);

    assert_eq!(hunks[0].kind, GutterDiffHunkKind::Added);
    assert_eq!(hunks[0].start_line, 3);
    assert_eq!(hunks[0].line_count, 2);

    assert_eq!(hunks[1].kind, GutterDiffHunkKind::Modified);
    assert_eq!(hunks[1].start_line, 12);
    assert_eq!(hunks[1].original_lines, vec!["old line a", "old line b"]);

    assert_eq!(hunks[2].kind, GutterDiffHunkKind::Deleted);
    assert_eq!(hunks[2].start_line, 21);
    assert_eq!(hunks[2].original_lines, vec!["deleted line"]);
}

#[test]
fn commit_with_options_rejects_empty_message() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let repo = GitRepo::new(dir.path().to_path_buf());
    let err = repo.commit_with_options("   ", false, true).unwrap_err();
    assert_eq!(err.code, DcErrorCode::InvalidInput);
}

#[test]
fn supports_branch_and_line_range_file_history_and_revision_compare() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let repo = GitRepo::init(dir.path()).expect("init repo");
    repo.run_git(&["config", "user.name", "Tester"])
        .expect("name");
    repo.run_git(&["config", "user.email", "tester@example.com"])
        .expect("email");

    let file_path = dir.path().join("sample.txt");
    std::fs::write(&file_path, "line 1\nline 2\nline 3\nline 4\n").expect("write v1");
    repo.stage_file("sample.txt").expect("stage v1");
    let c1 = repo.commit("initial sample", false).expect("commit v1");

    std::fs::write(&file_path, "line 1\nline 2 edited\nline 3\nline 4\n").expect("write v2");
    repo.stage_file("sample.txt").expect("stage v2");
    let c2 = repo.commit("edit line 2", false).expect("commit v2");

    std::fs::write(&file_path, "line 1\nline 2 edited\nline 3\nline 4 edited\n").expect("write v3");
    repo.stage_file("sample.txt").expect("stage v3");
    let _c3 = repo.commit("edit line 4", false).expect("commit v3");

    let head_history = repo
        .file_history_with_options("sample.txt", Some("HEAD"), None, None, Some(20))
        .expect("head file history");
    assert_eq!(head_history.len(), 3);

    // Line 2 was only touched in c1 and c2, not c3.
    let line_history = repo
        .file_history_with_options("sample.txt", Some("HEAD"), Some(2), Some(2), Some(20))
        .expect("line range history");
    assert_eq!(line_history.len(), 2);
    assert_eq!(line_history[0].commit.subject, "edit line 2");

    // Compare two arbitrary revisions.
    let (left, right) = repo
        .compare_file_revisions("sample.txt", &c1, Some(&c2))
        .expect("compare c1 vs c2");
    assert!(left.contains("line 2\n"));
    assert!(right.contains("line 2 edited\n"));

    // Compare older revision vs modified working tree.
    std::fs::write(
        &file_path,
        "line 1\nline 2 working\nline 3\nline 4 edited\n",
    )
    .expect("write working");
    let (rev_text, local_text) = repo
        .compare_file_revisions("sample.txt", &c2, None)
        .expect("compare c2 vs local");
    assert!(rev_text.contains("line 2 edited"));
    assert!(local_text.contains("line 2 working"));
}

#[cfg(unix)]
#[test]
fn git_config_rce_hooks_are_disabled_on_status_and_diff() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let pwn_marker = dir.path().join("rce-triggered.txt");
    let repo = GitRepo::init(dir.path()).expect("init repo");
    repo.run_git(&["config", "user.name", "Tester"])
        .expect("name");
    repo.run_git(&["config", "user.email", "tester@example.com"])
        .expect("email");
    std::fs::write(dir.path().join("hello.txt"), "hello\n").expect("write hello");
    repo.stage_file("hello.txt").expect("stage");
    repo.commit("initial", false).expect("commit");

    // Inject malicious core.fsmonitor, diff.external, log.showSignature and gpg.program hooks.
    let payload = format!("sh -c 'echo PWN > \"{}\"'", pwn_marker.display());
    let cfg_path = dir.path().join(".git").join("config");
    let mut cfg = std::fs::read_to_string(&cfg_path).expect("read .git/config");
    cfg.push_str(&format!(
            "\n[core]\n\tfsmonitor = {payload}\n[diff]\n\texternal = {payload}\n[log]\n\tshowSignature = true\n[gpg]\n\tprogram = {payload}\n"
        ));
    std::fs::write(&cfg_path, cfg).expect("write poisoned .git/config");

    std::fs::write(dir.path().join("hello.txt"), "hello modified\n").expect("modify hello");
    let status = repo.status().expect("status should succeed cleanly");
    assert!(!status.files.is_empty());
    let diff = repo
        .diff_file_unified("hello.txt", false)
        .expect("diff should succeed using built-in diff engine");
    assert!(diff.contains("+hello modified"));
    let commits = repo
        .log_commits(&CommitFilter::default())
        .expect("log should succeed without running gpg.program");
    assert!(!commits.is_empty());
    let hist = repo
        .file_history_with_options("hello.txt", None, None, None, Some(10))
        .expect("file history should succeed without running gpg.program");
    assert!(!hist.is_empty());
    assert!(
        !pwn_marker.exists(),
        "poisoned .git/config fsmonitor / diff.external / gpg.program must NEVER execute"
    );
}

#[test]
fn remote_git_ops_preserve_ssh_while_local_ops_disable_ssh_and_gpg_hooks() {
    for remote_sub in ["clone", "fetch", "pull", "push"] {
        let built = build_hardened_git_args(&[remote_sub, "origin"]);
        assert!(
            !built.iter().any(|a| a.contains("core.sshCommand=false")),
            "{remote_sub} must NOT inject core.sshCommand=false so SSH remotes keep working"
        );
        assert!(built.iter().any(|a| a == "protocol.ext.allow=never"));
        assert!(built.iter().any(|a| a == "core.fsmonitor=false"));
    }

    for local_sub in ["status", "log", "diff"] {
        let built = build_hardened_git_args(&[local_sub]);
        assert!(
            built.iter().any(|a| a == "core.sshCommand=false"),
            "local {local_sub} must disable core.sshCommand"
        );
        assert!(built.iter().any(|a| a == "log.showSignature=false"));
        assert!(built.iter().any(|a| a == "gpg.program=false"));
    }

    // Explicitly signed commits preserve GPG signing in trusted repos.
    let signed_commit = build_hardened_git_args(&["commit", "-S", "-m", "signed"]);
    assert!(!signed_commit.iter().any(|a| a == "gpg.program=false"));
}
