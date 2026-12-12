use super::*;

#[test]
fn groups_branches_into_prefix_folders() {
    let refs = vec![
        BranchRef {
            name: "main".into(),
            full_ref: "refs/heads/main".into(),
            kind: BranchKind::Local,
            is_head: true,
            target_hash: "aaa".into(),
        },
        BranchRef {
            name: "feat/super-editor".into(),
            full_ref: "refs/heads/feat/super-editor".into(),
            kind: BranchKind::Local,
            is_head: false,
            target_hash: "bbb".into(),
        },
        BranchRef {
            name: "fix/pty-cleanup".into(),
            full_ref: "refs/heads/fix/pty-cleanup".into(),
            kind: BranchKind::Local,
            is_head: false,
            target_hash: "ccc".into(),
        },
        BranchRef {
            name: "origin/main".into(),
            full_ref: "refs/remotes/origin/main".into(),
            kind: BranchKind::Remote,
            is_head: false,
            target_hash: "aaa".into(),
        },
        BranchRef {
            name: "v0.1.0".into(),
            full_ref: "refs/tags/v0.1.0".into(),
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

// ---------------------------------------------------------------------------
// Prompt 031: multi-path staging, safe rollback and directory history
// ---------------------------------------------------------------------------

fn init_repo_with_commit() -> (tempfile::TempDir, GitRepo) {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let repo = GitRepo::init(dir.path()).expect("init repo");
    repo.run_git(&["config", "user.name", "Tester"])
        .expect("name");
    repo.run_git(&["config", "user.email", "tester@example.com"])
        .expect("email");
    repo.run_git(&["config", "commit.gpgsign", "false"])
        .expect("gpgsign");
    // Git for Windows defaults to `core.autocrlf=true`, which rewrites LF to CRLF on checkout.
    repo.run_git(&["config", "core.autocrlf", "false"])
        .expect("autocrlf");
    write_file(dir.path(), "README.md", "hello\n");
    repo.stage_file("README.md").expect("stage readme");
    repo.commit("initial", false).expect("commit readme");
    (dir, repo)
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let target = root.join(rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).expect("mkdir");
    }
    std::fs::write(target, content).expect("write");
}

fn paths(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn status_of(repo: &GitRepo, path: &str) -> Option<WorkingTreeFile> {
    repo.status()
        .expect("status")
        .files
        .into_iter()
        .find(|f| f.path == path)
}

#[test]
fn stage_paths_stages_single_file_directory_and_repo_root() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "a.txt", "a\n");
    write_file(dir.path(), "site/index.html", "<html></html>\n");
    write_file(dir.path(), "site/css/app.css", "body {}\n");
    write_file(dir.path(), "other/x.txt", "x\n");

    assert_eq!(repo.stage_paths(&paths(&["a.txt"])).expect("stage file"), 1);
    assert!(status_of(&repo, "a.txt").expect("a.txt").staged);

    assert_eq!(repo.stage_paths(&paths(&["site/"])).expect("stage dir"), 2);
    assert!(status_of(&repo, "site/index.html").expect("index").staged);
    assert!(status_of(&repo, "site/css/app.css").expect("css").staged);
    assert_eq!(
        status_of(&repo, "other/x.txt").expect("other").status,
        FileStatusKind::Untracked
    );

    assert_eq!(repo.stage_paths(&paths(&["."])).expect("stage root"), 1);
    let status = repo.status().expect("status");
    assert_eq!(status.files.len(), 4);
    assert!(status.files.iter().all(|f| f.staged && !f.unstaged));
}

#[test]
fn unstage_paths_handles_head_and_unborn_head() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "site/index.html", "<html></html>\n");
    write_file(dir.path(), "site/app.js", "void 0;\n");
    repo.stage_paths(&paths(&["site"])).expect("stage dir");
    repo.unstage_paths(&paths(&["site"])).expect("unstage dir");
    for file in ["site/index.html", "site/app.js"] {
        let entry = status_of(&repo, file).expect("still reported");
        assert_eq!(entry.status, FileStatusKind::Untracked);
        assert!(!entry.staged);
    }

    let unborn_dir = tempfile::TempDir::new().expect("tempdir");
    let unborn = GitRepo::init(unborn_dir.path()).expect("init unborn");
    write_file(unborn_dir.path(), "site/index.html", "<html></html>\n");
    write_file(unborn_dir.path(), "site/app.js", "void 0;\n");
    unborn.stage_paths(&paths(&["site"])).expect("stage unborn");
    assert!(status_of(&unborn, "site/app.js").expect("staged").staged);
    unborn
        .unstage_paths(&paths(&["site"]))
        .expect("unstage unborn");
    for file in ["site/index.html", "site/app.js"] {
        assert_eq!(
            status_of(&unborn, file).expect("still reported").status,
            FileStatusKind::Untracked
        );
        assert!(unborn_dir.path().join(file).exists());
    }
}

#[test]
fn path_ops_reject_traversal_and_absolute_paths() {
    let (_dir, repo) = init_repo_with_commit();
    let cases: [&[&str]; 6] = [
        &["../outside"],
        &["site/../../outside"],
        &["/etc/passwd"],
        &[":/"],
        &["ok.txt", "   "],
        &[],
    ];
    for case in cases {
        let err = repo
            .stage_paths(&paths(case))
            .expect_err("stage must reject unsafe pathspec");
        assert_eq!(err.code, DcErrorCode::InvalidPath, "stage {case:?}");
        let err = repo
            .unstage_paths(&paths(case))
            .expect_err("unstage must reject unsafe pathspec");
        assert_eq!(err.code, DcErrorCode::InvalidPath, "unstage {case:?}");
    }
    let err = repo
        .stage_paths(&paths(&["C:\\Windows\\system.ini"]))
        .expect_err("drive prefix rejected");
    assert_eq!(err.code, DcErrorCode::InvalidPath);
}

#[test]
fn rollback_paths_restores_modified_tracked_file() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "README.md", "dirty\n");

    let result = repo
        .rollback_paths(&paths(&["README.md"]), false)
        .expect("rollback tracked");

    assert_eq!(result.reverted_files, paths(&["README.md"]));
    assert!(result.unstaged_files.is_empty());
    assert!(result.deleted_untracked.is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("README.md")).expect("read"),
        "hello\n"
    );
    assert!(repo.status().expect("status").files.is_empty());
}

#[test]
fn rollback_paths_unstages_newly_added_file_without_head_entry() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "new.txt", "new\n");
    repo.stage_file("new.txt").expect("stage new");
    // A further unstaged edit on top of the staged content must not block the rollback.
    write_file(dir.path(), "new.txt", "new and edited\n");

    let kept = repo
        .rollback_paths(&paths(&["new.txt"]), false)
        .expect("rollback added file");
    assert_eq!(kept.unstaged_files, paths(&["new.txt"]));
    assert!(kept.reverted_files.is_empty());
    assert!(kept.deleted_untracked.is_empty());
    assert!(dir.path().join("new.txt").exists());
    assert_eq!(
        status_of(&repo, "new.txt").expect("reported").status,
        FileStatusKind::Untracked
    );

    repo.stage_file("new.txt").expect("stage again");
    let removed = repo
        .rollback_paths(&paths(&["new.txt"]), true)
        .expect("rollback added file with delete");
    assert_eq!(removed.unstaged_files, paths(&["new.txt"]));
    assert_eq!(removed.deleted_untracked, paths(&["new.txt"]));
    assert!(!dir.path().join("new.txt").exists());
    assert!(repo.status().expect("status").files.is_empty());
}

#[test]
fn rollback_paths_mixed_directory_keeps_untracked_unless_opted_in() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "site/index.html", "<html>v1</html>\n");
    repo.stage_paths(&paths(&["site"])).expect("stage site");
    repo.commit("add site", false).expect("commit site");

    write_file(dir.path(), "site/index.html", "<html>dirty</html>\n");
    write_file(dir.path(), "site/notes.txt", "keep me\n");
    write_file(dir.path(), "site/tmp/x.log", "log\n");
    write_file(dir.path(), "site2/other.txt", "not in scope\n");

    let safe = repo
        .rollback_paths(&paths(&["site"]), false)
        .expect("rollback without deleting untracked");
    assert_eq!(safe.reverted_files, paths(&["site/index.html"]));
    assert!(safe.deleted_untracked.is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("site/index.html")).expect("read"),
        "<html>v1</html>\n"
    );
    assert!(dir.path().join("site/notes.txt").exists());
    assert!(dir.path().join("site/tmp/x.log").exists());

    let mut deleting = repo
        .rollback_paths(&paths(&["site"]), true)
        .expect("rollback deleting untracked");
    deleting.deleted_untracked.sort();
    assert_eq!(
        deleting.deleted_untracked,
        paths(&["site/notes.txt", "site/tmp/x.log"])
    );
    assert!(!dir.path().join("site/notes.txt").exists());
    assert!(
        !dir.path().join("site/tmp").exists(),
        "empty untracked folder is cleaned up"
    );
    assert!(dir.path().join("site/index.html").exists());
    assert!(
        dir.path().join("site2/other.txt").exists(),
        "sibling with the same name prefix is out of scope"
    );
}

#[test]
fn rollback_paths_rejects_path_traversal() {
    let parent = tempfile::TempDir::new().expect("tempdir");
    let repo_dir = parent.path().join("repo");
    let repo = GitRepo::init(&repo_dir).expect("init repo");
    let outside = parent.path().join("outside.txt");
    std::fs::write(&outside, "precious\n").expect("write outside");

    for case in ["../outside.txt", "sub/../../outside.txt"] {
        let err = repo
            .rollback_paths(&paths(&[case]), true)
            .expect_err("traversal must be rejected");
        assert_eq!(err.code, DcErrorCode::InvalidPath, "{case}");
    }
    let absolute = outside.to_string_lossy().into_owned();
    let err = repo
        .rollback_paths(&[absolute], true)
        .expect_err("absolute path must be rejected");
    assert_eq!(err.code, DcErrorCode::InvalidPath);
    assert_eq!(
        std::fs::read_to_string(&outside).expect("outside intact"),
        "precious\n"
    );
}

#[test]
fn rollback_paths_restores_staged_rename() {
    let (dir, repo) = init_repo_with_commit();
    repo.run_git(&["mv", "README.md", "DOCS.md"]).expect("mv");

    let result = repo
        .rollback_paths(&paths(&["DOCS.md"]), false)
        .expect("rollback rename");

    assert_eq!(result.reverted_files, paths(&["README.md"]));
    assert_eq!(result.unstaged_files, paths(&["DOCS.md"]));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("README.md")).expect("restored"),
        "hello\n"
    );
    assert!(status_of(&repo, "README.md").is_none());
    assert_eq!(
        status_of(&repo, "DOCS.md").expect("target stays").status,
        FileStatusKind::Untracked
    );
}

#[cfg(unix)]
#[test]
fn rollback_paths_removes_untracked_symlink_without_touching_target() {
    let parent = tempfile::TempDir::new().expect("tempdir");
    let repo_dir = parent.path().join("repo");
    let repo = GitRepo::init(&repo_dir).expect("init repo");
    let outside = parent.path().join("outside.txt");
    std::fs::write(&outside, "precious\n").expect("write outside");
    std::os::unix::fs::symlink(&outside, repo_dir.join("link.txt")).expect("symlink");

    let result = repo
        .rollback_paths(&paths(&["link.txt"]), true)
        .expect("rollback symlink");

    assert_eq!(result.deleted_untracked, paths(&["link.txt"]));
    assert!(std::fs::symlink_metadata(repo_dir.join("link.txt")).is_err());
    assert_eq!(
        std::fs::read_to_string(&outside).expect("target intact"),
        "precious\n"
    );
}

#[test]
fn rollback_paths_works_for_repo_root_and_unborn_head() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let repo = GitRepo::init(dir.path()).expect("init unborn");
    write_file(dir.path(), "staged.txt", "s\n");
    write_file(dir.path(), "loose.txt", "l\n");
    repo.stage_file("staged.txt").expect("stage");

    let result = repo
        .rollback_paths(&paths(&["."]), false)
        .expect("rollback root on unborn HEAD");

    assert_eq!(result.unstaged_files, paths(&["staged.txt"]));
    assert!(result.reverted_files.is_empty());
    assert!(dir.path().join("staged.txt").exists());
    assert!(dir.path().join("loose.txt").exists());
}

#[test]
fn rollback_file_keeps_legacy_behaviour() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "README.md", "dirty\n");
    repo.rollback_file("README.md").expect("rollback tracked");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("README.md")).expect("read"),
        "hello\n"
    );

    write_file(dir.path(), "temp.txt", "tmp\n");
    repo.rollback_file("temp.txt").expect("rollback untracked");
    assert!(!dir.path().join("temp.txt").exists());

    write_file(dir.path(), "added.txt", "added\n");
    repo.stage_file("added.txt").expect("stage added");
    repo.rollback_file("added.txt")
        .expect("rollback of a newly staged file no longer fails");
    assert!(dir.path().join("added.txt").exists());
    assert_eq!(
        status_of(&repo, "added.txt").expect("reported").status,
        FileStatusKind::Untracked
    );

    write_file(dir.path(), "fresh/a.txt", "a\n");
    write_file(dir.path(), "fresh/deep/b.txt", "b\n");
    repo.rollback_file("fresh").expect("rollback untracked dir");
    assert!(!dir.path().join("fresh").exists());
}

#[test]
fn file_history_for_directory_returns_commits() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "site/index.html", "<html>v1</html>\n");
    repo.stage_paths(&paths(&["site"])).expect("stage site");
    repo.commit("add site", false).expect("commit site");

    let site_history = repo
        .file_history("site", Some(20))
        .expect("directory history must not fail");
    assert_eq!(site_history.len(), 1);
    assert_eq!(site_history[0].commit.subject, "add site");

    let slash_history = repo
        .file_history("site/", Some(20))
        .expect("directory history with trailing slash");
    assert_eq!(slash_history.len(), 1);

    let root_history = repo
        .file_history(".", Some(20))
        .expect("repository root history");
    assert_eq!(root_history.len(), 2);

    // A file renamed into the folder must not narrow the folder history to that one file
    // (that is what `git log --follow -- <dir>` does).
    write_file(
        dir.path(),
        "lib/moved.txt",
        "moved content that is long enough to be detected\n",
    );
    repo.stage_paths(&paths(&["lib"])).expect("stage lib");
    repo.commit("add lib file", false).expect("commit lib");
    repo.run_git(&["mv", "lib/moved.txt", "site/moved.txt"])
        .expect("mv into site");
    repo.commit("move file into site", false)
        .expect("commit move");
    let subjects: Vec<String> = repo
        .file_history("site", Some(20))
        .expect("directory history after rename")
        .into_iter()
        .map(|row| row.commit.subject)
        .collect();
    assert_eq!(subjects, vec!["move file into site", "add site"]);

    // Single files keep following renames.
    repo.run_git(&["mv", "README.md", "DOCS.md"]).expect("mv");
    repo.commit("rename readme", false).expect("commit rename");
    let file_history = repo
        .file_history("DOCS.md", Some(20))
        .expect("file history");
    assert_eq!(file_history.len(), 2);
}

#[test]
fn follow_is_only_requested_for_single_files() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "site/index.html", "<html>v1</html>\n");

    assert!(repo.path_supports_follow("README.md"));
    assert!(
        repo.path_supports_follow("deleted-long-ago.txt"),
        "a file that no longer exists on disk is still a single-file history"
    );
    assert!(!repo.path_supports_follow("site"));
    assert!(!repo.path_supports_follow("site/"));
    assert!(!repo.path_supports_follow("."));
    assert!(!repo.path_supports_follow("./"));
}

// --- Final review fixes (Prompt 031) ---------------------------------------------------------

#[test]
fn path_ops_reject_pathspec_magic_behind_a_dot_slash_prefix() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "new1.txt", "1\n");
    write_file(dir.path(), "new2.txt", "2\n");
    for case in [
        "./:!new1.txt",
        "./:/",
        ":(glob)**",
        "./:(exclude)new1.txt",
        "./C:/x",
    ] {
        for result in [
            repo.stage_paths(&paths(&[case])).map(|_| ()),
            repo.unstage_paths(&paths(&[case])),
            repo.rollback_paths(&paths(&[case]), true).map(|_| ()),
        ] {
            let err = result.expect_err("pathspec magic must be rejected");
            assert_eq!(err.code, DcErrorCode::InvalidPath, "{case}");
        }
    }
    let status = repo.status().expect("status");
    assert!(status.files.iter().all(|f| !f.staged), "nothing was staged");
    assert!(dir.path().join("new1.txt").exists() && dir.path().join("new2.txt").exists());
}

#[test]
fn path_ops_treat_glob_characters_in_file_names_literally() {
    let (dir, repo) = init_repo_with_commit();
    for name in ["pages/[id].tsx", "pages/i.tsx", "pages/d.tsx"] {
        write_file(dir.path(), name, "v1\n");
    }
    repo.stage_paths(&paths(&["pages"])).expect("stage pages");
    repo.commit("add pages", false).expect("commit pages");
    for name in ["pages/[id].tsx", "pages/i.tsx", "pages/d.tsx"] {
        write_file(dir.path(), name, "dirty\n");
    }

    assert_eq!(
        repo.stage_paths(&paths(&["pages/[id].tsx"]))
            .expect("stage bracket file"),
        1
    );
    let staged: Vec<String> = repo
        .status()
        .expect("status")
        .files
        .into_iter()
        .filter(|f| f.staged)
        .map(|f| f.path)
        .collect();
    assert_eq!(staged, paths(&["pages/[id].tsx"]));
    repo.unstage_paths(&paths(&["pages/[id].tsx"]))
        .expect("unstage bracket file");

    let result = repo
        .rollback_paths(&paths(&["pages/[id].tsx"]), false)
        .expect("rollback literal name");
    assert_eq!(result.reverted_files, paths(&["pages/[id].tsx"]));
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).expect("read");
    assert_eq!(read("pages/[id].tsx"), "v1\n");
    assert_eq!(
        read("pages/i.tsx"),
        "dirty\n",
        "a file that only matches as a glob stays"
    );
    assert_eq!(
        read("pages/d.tsx"),
        "dirty\n",
        "a file that only matches as a glob stays"
    );
}

#[test]
fn path_ops_refuse_a_root_below_the_repository_toplevel() {
    let (dir, _top) = init_repo_with_commit();
    write_file(dir.path(), "notes.txt", "untracked at top level\n");
    write_file(dir.path(), "sub/notes.txt", "tracked in sub\n");
    let top = GitRepo::new(dir.path().to_path_buf());
    top.stage_paths(&paths(&["sub"])).expect("stage sub");
    top.commit("add sub", false).expect("commit sub");
    write_file(dir.path(), "sub/notes.txt", "edited in sub\n");

    let sub = GitRepo::new(dir.path().join("sub"));
    for result in [
        sub.rollback_paths(&paths(&["."]), true).map(|_| ()),
        sub.stage_paths(&paths(&["."])).map(|_| ()),
        sub.unstage_paths(&paths(&["."])),
    ] {
        let err = result.expect_err("a root below the repository top level is refused");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(err.message.contains("repository root"), "{}", err.message);
    }
    assert!(dir.path().join("notes.txt").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("sub/notes.txt")).expect("read"),
        "edited in sub\n"
    );
}

#[test]
fn rollback_paths_refuses_when_a_directory_replaced_a_tracked_file() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "a", "tracked file\n");
    write_file(dir.path(), "other.txt", "v1\n");
    repo.stage_paths(&paths(&["."])).expect("stage");
    repo.commit("add a", false).expect("commit");
    std::fs::remove_file(dir.path().join("a")).expect("remove a");
    write_file(dir.path(), "a/u.txt", "precious untracked\n");
    write_file(dir.path(), "other.txt", "dirty\n");

    for spec in ["a", "."] {
        let err = repo
            .rollback_paths(&paths(&[spec]), false)
            .expect_err("restoring `a` would replace the directory and its untracked file");
        assert_eq!(err.code, DcErrorCode::InvalidInput, "{spec}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a/u.txt")).expect("untracked survives"),
        "precious untracked\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("other.txt")).expect("read"),
        "dirty\n",
        "nothing is rolled back when the request is refused"
    );
}

// ---------------------------------------------------------------------------
// Prompt 032: file content at a revision and path diff against a revision
// ---------------------------------------------------------------------------

fn head_hash(repo: &GitRepo) -> String {
    repo.run_git(&["rev-parse", "HEAD"])
        .expect("rev-parse HEAD")
        .trim()
        .to_string()
}

fn commit_all(repo: &GitRepo, message: &str) -> String {
    repo.run_git(&["add", "-A"]).expect("add all");
    repo.commit(message, false).expect("commit");
    head_hash(repo)
}

/// `main` (tagged `v1.0`) and a `feature` branch that changed `site/` and `src/`. Ends on `main`.
fn init_repo_with_feature_branch() -> (tempfile::TempDir, GitRepo) {
    let (dir, repo) = init_repo_with_commit();
    repo.run_git(&["branch", "-M", "main"]).expect("rename");
    write_file(dir.path(), "site/index.html", "<h1>main</h1>\n");
    write_file(dir.path(), "site/css/app.css", "body {}\n");
    write_file(dir.path(), "src/lib.rs", "fn main() {}\n");
    commit_all(&repo, "add site and src");
    repo.run_git(&["tag", "v1.0"]).expect("tag");

    repo.run_git(&["checkout", "-q", "-b", "feature"])
        .expect("feature");
    write_file(
        dir.path(),
        "site/index.html",
        "<h1>feature</h1>\n<p>new</p>\n",
    );
    write_file(dir.path(), "site/feature.txt", "only on feature\n");
    write_file(dir.path(), "src/lib.rs", "fn main() { feature(); }\n");
    commit_all(&repo, "feature work");
    repo.run_git(&["checkout", "-q", "main"]).expect("main");
    (dir, repo)
}

fn entry_of<'a>(entries: &'a [ChangedFileEntry], path: &str) -> Option<&'a ChangedFileEntry> {
    entries.iter().find(|entry| entry.path == path)
}

fn changed_paths(entries: &[ChangedFileEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.path.as_str()).collect()
}

#[test]
fn read_file_at_revision_returns_text_at_head_and_at_an_older_commit() {
    let (dir, repo) = init_repo_with_commit();
    let first = head_hash(&repo);
    write_file(dir.path(), "README.md", "hello\nsecond line\n");
    let second = commit_all(&repo, "second");
    // Uncommitted changes of the working copy must neither leak into the result nor be touched.
    write_file(dir.path(), "README.md", "dirty working copy\n");

    let head = repo
        .read_file_at_revision("HEAD", "README.md")
        .expect("read at HEAD");
    assert_eq!(head.content, "hello\nsecond line\n");
    assert_eq!(head.path, "README.md");
    assert_eq!(head.revision, "HEAD");
    assert!(!head.is_binary);
    assert_eq!(head.byte_len, "hello\nsecond line\n".len());
    let short = repo
        .run_git(&["rev-parse", "--short", "HEAD"])
        .expect("short");
    assert_eq!(head.resolved_short_hash, short.trim());
    assert!(second.starts_with(&head.resolved_short_hash));

    let old = repo
        .read_file_at_revision(&first, "README.md")
        .expect("read at first commit");
    assert_eq!(old.content, "hello\n");
    assert_eq!(old.revision, first);
    assert!(first.starts_with(&old.resolved_short_hash));
    assert_ne!(old.resolved_short_hash, head.resolved_short_hash);

    assert_eq!(
        std::fs::read_to_string(dir.path().join("README.md")).expect("working copy"),
        "dirty working copy\n"
    );
}

#[test]
fn read_file_at_revision_reports_binary_files_without_content() {
    let (dir, repo) = init_repo_with_commit();
    std::fs::write(
        dir.path().join("logo.bin"),
        [0x89, b'P', b'N', b'G', 0x00, 0x01, 0x02, 0x00],
    )
    .expect("write binary");
    commit_all(&repo, "add binary");

    let result = repo
        .read_file_at_revision("HEAD", "logo.bin")
        .expect("read binary");
    assert!(result.is_binary);
    assert_eq!(result.content, "");
    assert_eq!(result.byte_len, 8);
}

#[test]
fn read_file_at_revision_reports_missing_files_and_unknown_revisions_as_not_found() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "docs/guide.md", "guide\n");
    commit_all(&repo, "docs");

    let missing = repo
        .read_file_at_revision("HEAD", "does/not/exist.txt")
        .unwrap_err();
    assert_eq!(missing.code, DcErrorCode::NotFound);

    // Added after the first commit, so it does not exist one commit earlier.
    let before = repo
        .read_file_at_revision("HEAD~1", "docs/guide.md")
        .unwrap_err();
    assert_eq!(before.code, DcErrorCode::NotFound);

    let unknown = repo
        .read_file_at_revision("no-such-branch", "README.md")
        .unwrap_err();
    assert_eq!(unknown.code, DcErrorCode::NotFound);
}

#[test]
fn read_file_at_revision_rejects_unsafe_arguments_and_directories() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "docs/guide.md", "guide\n");
    commit_all(&repo, "docs");

    let option = repo
        .read_file_at_revision("--output=/tmp/pwned", "README.md")
        .unwrap_err();
    assert_eq!(option.code, DcErrorCode::InvalidInput);

    for path in ["../outside.txt", "/etc/passwd", "", "."] {
        let err = repo.read_file_at_revision("HEAD", path).unwrap_err();
        assert_eq!(err.code, DcErrorCode::InvalidPath, "path {path:?}");
    }

    let folder = repo.read_file_at_revision("HEAD", "docs").unwrap_err();
    assert_eq!(folder.code, DcErrorCode::InvalidPath);
}

#[test]
fn read_file_at_revision_resolves_annotated_tags_to_their_commit() {
    let (_dir, repo) = init_repo_with_commit();
    repo.run_git(&["tag", "-a", "v9", "-m", "annotated"])
        .expect("annotated tag");
    let commit_short = repo
        .run_git(&["rev-parse", "--short", "HEAD"])
        .expect("short");

    let result = repo
        .read_file_at_revision("v9", "README.md")
        .expect("read at tag");
    assert_eq!(result.resolved_short_hash, commit_short.trim());
    assert_eq!(result.content, "hello\n");
}

#[test]
fn read_file_at_revision_resolves_paths_relative_to_a_root_below_the_toplevel() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "notes.txt", "top level\n");
    write_file(dir.path(), "pkg/notes.txt", "inside pkg\n");
    commit_all(&repo, "two files with the same name");

    let nested = GitRepo::new(dir.path().join("pkg"));
    let result = nested
        .read_file_at_revision("HEAD", "notes.txt")
        .expect("read below toplevel");
    assert_eq!(result.content, "inside pkg\n");
}

#[test]
fn read_file_at_revision_refuses_blobs_above_the_text_limit() {
    let (dir, repo) = init_repo_with_commit();
    std::fs::write(
        dir.path().join("huge.txt"),
        vec![b'a'; MAX_REVISION_TEXT_BYTES + 1],
    )
    .expect("write huge");
    commit_all(&repo, "huge file");

    let err = repo.read_file_at_revision("HEAD", "huge.txt").unwrap_err();
    assert_eq!(err.code, DcErrorCode::InvalidInput);
    assert!(err.message.contains("16 MB"), "{}", err.message);
}

#[test]
fn diff_path_against_rev_lists_changes_below_a_folder_against_a_branch() {
    let (dir, repo) = init_repo_with_feature_branch();
    // A local change outside the folder must not show up in the folder diff.
    write_file(dir.path(), "README.md", "changed on main\n");

    let entries = repo
        .diff_path_against_rev("feature", Some("site"), false)
        .expect("diff site against feature");
    assert_eq!(
        changed_paths(&entries),
        vec!["site/feature.txt", "site/index.html"]
    );
    // Seen from the working tree: the file only exists on `feature`.
    let feature_only = entry_of(&entries, "site/feature.txt").expect("feature.txt");
    assert_eq!(feature_only.status, FileStatusKind::Deleted);
    assert_eq!(
        (feature_only.additions, feature_only.deletions),
        (0, 1),
        "one line removed"
    );
    let index = entry_of(&entries, "site/index.html").expect("index.html");
    assert_eq!(index.status, FileStatusKind::Modified);
    assert_eq!((index.additions, index.deletions), (1, 2));

    // The trailing slash of a folder and the whole repository address the expected scopes.
    let with_slash = repo
        .diff_path_against_rev("feature", Some("site/"), false)
        .expect("trailing slash");
    assert_eq!(with_slash, entries);
    for whole in [None, Some("."), Some("")] {
        let all = repo
            .diff_path_against_rev("feature", whole, false)
            .expect("whole repository");
        assert_eq!(
            changed_paths(&all),
            vec![
                "README.md",
                "site/feature.txt",
                "site/index.html",
                "src/lib.rs"
            ],
            "scope {whole:?}"
        );
    }
}

#[test]
fn diff_path_against_rev_compares_the_working_tree_against_a_tag() {
    let (dir, repo) = init_repo_with_feature_branch();
    assert!(
        repo.diff_path_against_rev("v1.0", Some("site"), true)
            .expect("clean")
            .is_empty()
    );

    write_file(dir.path(), "site/css/app.css", "body { margin: 0; }\n");
    write_file(dir.path(), "src/lib.rs", "fn main() { local(); }\n");
    let entries = repo
        .diff_path_against_rev("v1.0", Some("site"), false)
        .expect("diff against tag");
    assert_eq!(changed_paths(&entries), vec!["site/css/app.css"]);
    assert_eq!(entries[0].status, FileStatusKind::Modified);
}

#[test]
fn diff_path_against_rev_adds_untracked_files_only_on_request() {
    let (dir, repo) = init_repo_with_feature_branch();
    write_file(dir.path(), "site/notes.txt", "untracked\n");
    write_file(dir.path(), "other/outside.txt", "untracked outside\n");
    write_file(dir.path(), ".gitignore", "site/ignored.log\n");
    write_file(dir.path(), "site/ignored.log", "ignored\n");

    let without = repo
        .diff_path_against_rev("v1.0", Some("site"), false)
        .expect("without untracked");
    assert!(without.is_empty(), "{without:?}");

    let with = repo
        .diff_path_against_rev("v1.0", Some("site"), true)
        .expect("with untracked");
    assert_eq!(changed_paths(&with), vec!["site/notes.txt"]);
    assert_eq!(with[0].status, FileStatusKind::Untracked);
    assert_eq!(with[0].old_path, None);
}

#[test]
fn diff_path_against_rev_resolves_untracked_files_that_exist_in_the_revision() {
    let (dir, repo) = init_repo_with_feature_branch();

    // Same content as on `feature`: no difference at all.
    write_file(dir.path(), "site/feature.txt", "only on feature\n");
    let same = repo
        .diff_path_against_rev("feature", Some("site/feature.txt"), true)
        .expect("identical untracked copy");
    assert!(same.is_empty(), "{same:?}");

    // Different content: one entry, reported as a modification instead of deleted + untracked.
    write_file(dir.path(), "site/feature.txt", "local draft\n");
    let differs = repo
        .diff_path_against_rev("feature", Some("site/feature.txt"), true)
        .expect("different untracked copy");
    assert_eq!(changed_paths(&differs), vec!["site/feature.txt"]);
    assert_eq!(differs[0].status, FileStatusKind::Modified);

    // Without untracked files the tracked view stays: the file is missing from the index.
    let tracked_only = repo
        .diff_path_against_rev("feature", Some("site/feature.txt"), false)
        .expect("tracked only");
    assert_eq!(tracked_only[0].status, FileStatusKind::Deleted);
}

#[test]
fn diff_path_against_rev_reports_renames_with_their_old_path() {
    let (_dir, repo) = init_repo_with_feature_branch();
    repo.run_git(&["mv", "site/css/app.css", "site/css/main.css"])
        .expect("git mv");

    let entries = repo
        .diff_path_against_rev("v1.0", Some("site"), true)
        .expect("diff with rename");
    assert_eq!(changed_paths(&entries), vec!["site/css/main.css"]);
    assert_eq!(entries[0].status, FileStatusKind::Renamed);
    assert_eq!(entries[0].old_path.as_deref(), Some("site/css/app.css"));
}

#[test]
fn diff_path_against_rev_rejects_options_unknown_revisions_and_traversal() {
    let (_dir, repo) = init_repo_with_feature_branch();

    for rev in ["--option", "--output=/tmp/pwned", "-p", "", "a b"] {
        let err = repo
            .diff_path_against_rev(rev, Some("site"), true)
            .unwrap_err();
        assert_eq!(err.code, DcErrorCode::InvalidInput, "rev {rev:?}");
    }

    let unknown = repo
        .diff_path_against_rev("no-such-branch", Some("site"), true)
        .unwrap_err();
    assert_eq!(unknown.code, DcErrorCode::NotFound);

    for path in ["../outside", "/etc", ":!site"] {
        let err = repo
            .diff_path_against_rev("feature", Some(path), true)
            .unwrap_err();
        assert_eq!(err.code, DcErrorCode::InvalidPath, "path {path:?}");
    }
}

#[test]
fn diff_path_against_rev_treats_glob_characters_in_paths_literally() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "pages/[id].tsx", "v1\n");
    write_file(dir.path(), "pages/i.tsx", "v1\n");
    commit_all(&repo, "pages");
    write_file(dir.path(), "pages/[id].tsx", "v2\n");
    write_file(dir.path(), "pages/i.tsx", "v2\n");

    let entries = repo
        .diff_path_against_rev("HEAD", Some("pages/[id].tsx"), true)
        .expect("literal path");
    assert_eq!(changed_paths(&entries), vec!["pages/[id].tsx"]);
}

#[test]
fn diff_path_against_rev_reports_paths_relative_to_a_root_below_the_toplevel() {
    let (dir, repo) = init_repo_with_feature_branch();
    write_file(dir.path(), "site/notes.txt", "untracked\n");
    drop(repo);

    let nested = GitRepo::new(dir.path().join("site"));
    let entries = nested
        .diff_path_against_rev("feature", None, true)
        .expect("diff below toplevel");
    assert_eq!(
        changed_paths(&entries),
        vec!["feature.txt", "index.html", "notes.txt"]
    );
    // The reported paths can be read back through the same handle.
    let index = nested
        .read_file_at_revision("feature", "index.html")
        .expect("read below toplevel");
    assert_eq!(index.content, "<h1>feature</h1>\n<p>new</p>\n");
}

// --- Prompt 032, review round 1: both sides of "compare with revision / branch" ---------------

#[test]
fn compare_revision_with_local_resolves_both_sides_below_a_project_subfolder() {
    let (dir, repo) = init_repo_with_commit();
    repo.run_git(&["branch", "-M", "main"]).expect("rename");
    // The same file name at the top level and inside the project folder `src/`.
    write_file(dir.path(), "math.ts", "top level v1\n");
    write_file(dir.path(), "src/math.ts", "src v1\n");
    let first = commit_all(&repo, "two files named math.ts");
    repo.run_git(&["checkout", "-q", "-b", "feature"])
        .expect("feature");
    write_file(dir.path(), "math.ts", "top level on feature\n");
    write_file(dir.path(), "src/math.ts", "src on feature\n");
    commit_all(&repo, "feature work");
    repo.run_git(&["checkout", "-q", "main"]).expect("main");
    write_file(dir.path(), "src/math.ts", "src local edit\n");

    // The IDE opened `<repo>/src` as the project: paths are relative to that folder.
    let project = GitRepo::new(dir.path().join("src"));
    let (left, right) = project
        .compare_revision_with_local("math.ts", "feature")
        .expect("compare with branch");
    assert_eq!(left, "src on feature\n");
    assert_eq!(right, "src local edit\n");

    let (left, right) = project
        .compare_revision_with_local("math.ts", &first)
        .expect("compare with first commit");
    assert_eq!(left, "src v1\n");
    assert_eq!(right, "src local edit\n");

    // Opened at the top level the same call addresses the top-level file.
    let (left, right) = repo
        .compare_revision_with_local("math.ts", "feature")
        .expect("top level compare");
    assert_eq!(left, "top level on feature\n");
    assert_eq!(right, "top level v1\n");
}

#[test]
fn compare_revision_with_local_keeps_missing_sides_empty_but_reports_real_errors() {
    let (dir, repo) = init_repo_with_feature_branch();

    // The file does not exist in the ref: empty left side, no error.
    write_file(dir.path(), "site/local-only.txt", "only local\n");
    let (left, right) = repo
        .compare_revision_with_local("site/local-only.txt", "feature")
        .expect("file missing in ref");
    assert_eq!((left.as_str(), right.as_str()), ("", "only local\n"));

    // The file exists in the ref but not locally: empty right side.
    let (left, right) = repo
        .compare_revision_with_local("site/feature.txt", "feature")
        .expect("file missing locally");
    assert_eq!((left.as_str(), right.as_str()), ("only on feature\n", ""));

    // A revision that does not exist is an error, not an empty left side.
    let unknown = repo
        .compare_revision_with_local("site/index.html", "no-such-branch")
        .unwrap_err();
    assert_eq!(unknown.code, DcErrorCode::NotFound);
    let option = repo
        .compare_revision_with_local("site/index.html", "--output=/tmp/pwned")
        .unwrap_err();
    assert_eq!(option.code, DcErrorCode::InvalidInput);
    for path in ["../outside.txt", "/etc/passwd", "."] {
        let err = repo
            .compare_revision_with_local(path, "feature")
            .unwrap_err();
        assert_eq!(err.code, DcErrorCode::InvalidPath, "path {path:?}");
    }
    let folder = repo
        .compare_revision_with_local("site", "feature")
        .unwrap_err();
    assert_eq!(folder.code, DcErrorCode::InvalidPath);
}

#[test]
fn compare_revision_with_local_refuses_binary_and_oversized_sides() {
    let (dir, repo) = init_repo_with_commit();
    std::fs::write(dir.path().join("logo.bin"), [0x89, b'P', 0x00, 0x01]).expect("binary");
    write_file(dir.path(), "notes.txt", "text in HEAD\n");
    write_file(dir.path(), "big.txt", "small in HEAD\n");
    commit_all(&repo, "binary and text");

    // Binary in the revision.
    let stored = repo
        .compare_revision_with_local("logo.bin", "HEAD")
        .unwrap_err();
    assert_eq!(stored.code, DcErrorCode::InvalidInput);
    assert!(stored.message.contains("binary"), "{}", stored.message);

    // Text in the revision, binary in the working tree.
    std::fs::write(dir.path().join("notes.txt"), [b'a', 0x00, b'b']).expect("local binary");
    let local = repo
        .compare_revision_with_local("notes.txt", "HEAD")
        .unwrap_err();
    assert_eq!(local.code, DcErrorCode::InvalidInput);
    assert!(local.message.contains("binary"), "{}", local.message);

    // A working-tree file above the limit is refused before it is read into a string.
    std::fs::write(
        dir.path().join("big.txt"),
        vec![b'a'; MAX_REVISION_TEXT_BYTES + 1],
    )
    .expect("big local file");
    let big = repo
        .compare_revision_with_local("big.txt", "HEAD")
        .unwrap_err();
    assert_eq!(big.code, DcErrorCode::InvalidInput);
    assert!(big.message.contains("16 MB"), "{}", big.message);
}

// --- Prompt 032, review round 2: full ref names from the backend -------------------------------

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A clone with `origin/HEAD`, a remote branch `origin/feature`, and a local branch and a tag
/// that are both named `feature` but point at different commits.
fn clone_with_ambiguous_refs() -> (tempfile::TempDir, tempfile::TempDir, GitRepo) {
    let (origin_dir, origin) = init_repo_with_commit();
    origin.run_git(&["branch", "-M", "main"]).expect("rename");
    write_file(origin_dir.path(), "notes.txt", "main\n");
    commit_all(&origin, "notes on main");
    origin
        .run_git(&["checkout", "-q", "-b", "feature"])
        .expect("feature");
    write_file(origin_dir.path(), "notes.txt", "remote feature branch\n");
    commit_all(&origin, "remote feature work");
    origin.run_git(&["checkout", "-q", "main"]).expect("main");

    let clone_dir = tempfile::TempDir::new().expect("clone dir");
    // Pin `core.autocrlf` for the checkout itself: Git for Windows defaults to `true`, and a
    // clone checked out with CRLF that is switched to `false` afterwards reports every file as
    // modified (as `git status` would), which is not what this test is about.
    git_in(
        clone_dir.path(),
        &[
            "clone",
            "-q",
            "-c",
            "core.autocrlf=false",
            &origin_dir.path().to_string_lossy(),
            "work",
        ],
    );
    let work = clone_dir.path().join("work");
    let repo = GitRepo::new(&work);
    for (key, value) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        repo.run_git(&["config", key, value]).expect("config");
    }
    // Tag `feature` on the main commit, then a local branch `feature` with its own commit.
    repo.run_git(&["tag", "feature"]).expect("tag feature");
    repo.run_git(&["checkout", "-q", "-b", "feature"])
        .expect("local feature");
    write_file(&work, "notes.txt", "local feature branch\n");
    commit_all(&repo, "local feature work");
    repo.run_git(&["checkout", "-q", "main"]).expect("main");
    (origin_dir, clone_dir, repo)
}

#[test]
fn list_branches_and_tags_reports_full_refs_and_skips_remote_head_aliases() {
    let (_origin_dir, _clone_dir, repo) = clone_with_ambiguous_refs();
    // The clone really has the symbolic alias the list must leave out.
    let symbolic = repo
        .run_git(&["symbolic-ref", "refs/remotes/origin/HEAD"])
        .expect("origin/HEAD exists in a clone");
    assert_eq!(symbolic.trim(), "refs/remotes/origin/main");

    let refs = repo.list_branches_and_tags().expect("list refs");
    let full: Vec<(&str, BranchKind)> =
        refs.iter().map(|r| (r.full_ref.as_str(), r.kind)).collect();
    assert_eq!(
        full,
        vec![
            ("refs/heads/feature", BranchKind::Local),
            ("refs/heads/main", BranchKind::Local),
            ("refs/remotes/origin/feature", BranchKind::Remote),
            ("refs/remotes/origin/main", BranchKind::Remote),
            ("refs/tags/feature", BranchKind::Tag),
        ]
    );
    assert!(
        refs.iter()
            .all(|r| r.name != "origin" && !r.full_ref.ends_with("/HEAD")),
        "{refs:?}"
    );
    assert!(
        refs.iter()
            .any(|r| r.full_ref == "refs/heads/main" && r.is_head)
    );

    // Git abbreviates the two ambiguous refs differently; prefixing the short name again would
    // name refs that do not exist (`refs/heads/heads/feature`).
    let branch = refs
        .iter()
        .find(|r| r.full_ref == "refs/heads/feature")
        .expect("branch");
    let tag = refs
        .iter()
        .find(|r| r.full_ref == "refs/tags/feature")
        .expect("tag");
    assert_eq!(branch.name, "heads/feature");
    assert_eq!(tag.name, "tags/feature");
}

#[test]
fn every_listed_ref_can_be_compared_and_diffed_through_its_full_name() {
    let (_origin_dir, _clone_dir, repo) = clone_with_ambiguous_refs();
    let refs = repo.list_branches_and_tags().expect("list refs");
    let expected = [
        ("refs/heads/feature", "local feature branch\n"),
        ("refs/heads/main", "main\n"),
        ("refs/remotes/origin/feature", "remote feature branch\n"),
        ("refs/remotes/origin/main", "main\n"),
        ("refs/tags/feature", "main\n"),
    ];
    assert_eq!(refs.len(), expected.len());
    for (full_ref, content) in expected {
        let listed = refs
            .iter()
            .find(|r| r.full_ref == full_ref)
            .unwrap_or_else(|| panic!("{full_ref} not listed"));
        let (left, right) = repo
            .compare_revision_with_local("notes.txt", &listed.full_ref)
            .unwrap_or_else(|e| panic!("compare with {full_ref}: {e:?}"));
        assert_eq!(left, content, "{full_ref}");
        assert_eq!(right, "main\n", "{full_ref}");
        let stored = repo
            .read_file_at_revision(&listed.full_ref, "notes.txt")
            .unwrap_or_else(|e| panic!("read at {full_ref}: {e:?}"));
        assert_eq!(stored.content, content, "{full_ref}");
        let changed = repo
            .diff_path_against_rev(&listed.full_ref, None, true)
            .unwrap_or_else(|e| panic!("diff against {full_ref}: {e:?}"));
        let differs = content != "main\n";
        assert_eq!(
            changed_paths(&changed),
            if differs {
                vec!["notes.txt"]
            } else {
                Vec::new()
            },
            "{full_ref}"
        );
    }
}

/// A working copy checked out with `core.autocrlf=true` (the Git for Windows default) has CRLF
/// files whose stored blobs use LF. Git itself reports them as unchanged; the revision views must
/// agree and not list every file as modified.
#[test]
fn revision_views_follow_git_line_ending_normalization_with_autocrlf() {
    let (dir, repo) = init_repo_with_commit();
    write_file(dir.path(), "src/eol.ts", "first\nsecond\n");
    commit_all(&repo, "lf file");
    repo.run_git(&["config", "core.autocrlf", "true"])
        .expect("autocrlf");
    std::fs::remove_file(dir.path().join("src/eol.ts")).expect("remove");
    repo.run_git(&["checkout", "--", "src/eol.ts"])
        .expect("checkout with autocrlf");
    let local = std::fs::read(dir.path().join("src/eol.ts")).expect("read");
    assert_eq!(local, b"first\r\nsecond\r\n", "checkout wrote CRLF");
    assert_eq!(
        repo.run_git(&["status", "--porcelain"])
            .expect("status")
            .trim(),
        ""
    );

    let changed = repo
        .diff_path_against_rev("HEAD", None, true)
        .expect("diff against HEAD");
    assert!(changed.is_empty(), "{changed:?}");
    let in_src = repo
        .diff_path_against_rev("HEAD", Some("src"), true)
        .expect("diff src against HEAD");
    assert!(in_src.is_empty(), "{in_src:?}");

    // Both sides keep their bytes; the line diff (`str::lines`) treats CRLF and LF alike.
    let (left, right) = repo
        .compare_revision_with_local("src/eol.ts", "HEAD")
        .expect("compare");
    assert_eq!(left, "first\nsecond\n");
    assert_eq!(right, "first\r\nsecond\r\n");
    assert_eq!(
        left.lines().collect::<Vec<_>>(),
        right.lines().collect::<Vec<_>>()
    );
}

#[test]
fn revision_views_handle_spaces_and_non_ascii_characters_in_paths_and_branch_names() {
    let (dir, repo) = init_repo_with_commit();
    repo.run_git(&["branch", "-M", "main"]).expect("rename");
    write_file(dir.path(), "docs/über uns.md", "main\n");
    commit_all(&repo, "docs");
    repo.run_git(&["checkout", "-q", "-b", "feat/größe-#1"])
        .expect("branch");
    write_file(dir.path(), "docs/über uns.md", "on the branch\n");
    commit_all(&repo, "branch work");
    repo.run_git(&["checkout", "-q", "main"]).expect("main");
    write_file(dir.path(), "docs/neu & roh.txt", "untracked\n");

    let listed = repo
        .list_branches_and_tags()
        .expect("list refs")
        .into_iter()
        .find(|r| r.full_ref == "refs/heads/feat/größe-#1")
        .expect("branch with non-ASCII name is listed");
    let stored = repo
        .read_file_at_revision(&listed.full_ref, "docs/über uns.md")
        .expect("read");
    assert_eq!(stored.content, "on the branch\n");
    assert_eq!(stored.path, "docs/über uns.md");
    let (left, right) = repo
        .compare_revision_with_local("docs/über uns.md", &listed.full_ref)
        .expect("compare");
    assert_eq!(
        (left.as_str(), right.as_str()),
        ("on the branch\n", "main\n")
    );
    let changed = repo
        .diff_path_against_rev(&listed.full_ref, Some("docs"), true)
        .expect("diff");
    assert_eq!(
        changed_paths(&changed),
        vec!["docs/neu & roh.txt", "docs/über uns.md"]
    );
}

#[test]
fn branch_ref_without_full_ref_from_an_older_server_still_deserializes() {
    let legacy = r#"{"name":"main","kind":"local","isHead":true,"targetHash":"abc"}"#;
    let parsed: BranchRef = serde_json::from_str(legacy).expect("legacy payload");
    assert_eq!(parsed.name, "main");
    assert_eq!(parsed.full_ref, "");
    let current = serde_json::to_value(BranchRef {
        name: "main".into(),
        full_ref: "refs/heads/main".into(),
        kind: BranchKind::Local,
        is_head: true,
        target_hash: "abc".into(),
    })
    .expect("serialize");
    assert_eq!(current["fullRef"], "refs/heads/main");
}
