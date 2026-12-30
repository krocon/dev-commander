//! Git-Browser engine (`crates/dc-git`): Tauri-free cross-platform Git CLI operations and
//! deterministic $O(N)$ Metro branch-graph layout.

pub mod advanced;
pub mod clone;
mod clone_cleanup;
pub mod clone_run;
#[cfg(test)]
mod clone_run_tests;
pub mod clone_target;
#[cfg(test)]
mod clone_tests;
pub mod gist;
pub mod graph;
pub mod hosting;
pub mod hosting_links;
pub mod models;
pub mod pr;
pub mod repo;

pub use advanced::{
    CHANGELISTS_FILE_NAME, Changelist, ChangelistState, HunkPatchRequest, InteractiveRebaseResult,
    RebasePlanItem, RebaseTodoAction, ShelvedPatch, abort_rebase, assign_files_to_changelist,
    build_hunk_patch, continue_rebase, create_changelist, delete_changelist,
    execute_interactive_rebase, format_rebase_todo, load_changelist_state,
    parse_unified_diff_hunks, read_shelved_patch, revert_hunk_patch, save_changelist_state,
    shelve_changes, stage_hunk_patch, suggest_conventional_scopes, unshelve_patch,
    unstage_hunk_patch, validate_rebase_plan,
};
pub use clone::{
    CloneDestinationProblem, CloneDestinationState, CloneFailureKind, CloneOptions,
    CloneProgressEvent, CloneProgressPhase, CloneTargetValidation, CloneUrlInfo, CloneUrlWarning,
    DEFAULT_CLONE_DIRECTORY_NAME, MAX_CLONE_DEPTH, ResolvedCloneTarget, authorize_clone_target,
    classify_clone_failure, clone_grant_warning, configured_clone_directory,
    default_clone_directory, derive_repo_directory_name, directory_name_problem, expand_home,
    inspect_clone_destination, parse_clone_progress_line, redact_clone_line,
    resolve_clone_destination, resolve_clone_parent_for_grant, same_folder, user_home_dir,
    validate_clone_depth, validate_clone_target, validate_clone_url,
};
pub use clone_run::{
    CLONE_URL_HISTORY_FILE_NAME, CloneRegistration, CloneRegistry, MAX_CLONE_URL_HISTORY,
    build_clone_command, clear_clone_url_history, load_clone_url_history, record_clone_url,
    resolve_clone_target_or_error,
};
pub use gist::{
    CreateGistRequest, CreateGistResult, GistCommandSpec, GistProvider, GistVisibility,
    build_gist_cli_command, execute_create_gist, validate_gist_request,
};
pub use graph::{GRAPH_COLOR_PALETTE_SIZE, assign_commit_lanes, build_commit_graph_rows};
pub use hosting::{
    CliRunner, CloneHttpCredentials, HostingApi, HostingCreatePullRequestRequest,
    HostingCreatedPullRequest, HostingFailureKind, HostingPullRequestApiParams,
    HostingPullRequestContext, HostingUser, MatchedRemoteAccount, NormalizedServerUrl,
    RemoteRepositoryPage, RemoteRepositorySummary, ReqwestHostingApi, SystemCliRunner,
    VCS_ACCOUNTS_FILE_NAME, VCS_KEYRING_CONFIG, VCS_KEYRING_SERVICE_NAME, VcsAccount,
    VcsAccountState, VcsAuthSource, VcsHostingProvider, account_id_for, account_state_from_error,
    account_web_base_url, add_cli_account, add_token_account, apply_process_local_git_credentials,
    apply_revalidation_outcome, build_git_credential_env, build_github_create_pr_payload,
    build_github_create_pr_url, build_gitlab_create_mr_payload, build_gitlab_create_mr_url,
    clone_url_origin, create_pull_request_for_account, credentials_match_url,
    detect_hosting_provider_from_accounts, discover_cli_accounts, discover_cli_accounts_with,
    fetch_cli_token, fetch_cli_token_with, format_gitlab_mr_title, is_strict_loopback_host,
    keyring_key_for_account, list_accounts, list_repositories_for_account,
    match_remote_url_to_accounts, normalize_server_url, parse_github_create_pr_response,
    parse_gitlab_create_mr_response, persist_verified_cli_account, persist_verified_token_account,
    prepare_account_token_or_mark_missing, prepare_pull_request_context, record_account_state,
    remove_account, resolve_account_and_token_for_api, resolve_clone_credentials_for_account,
    resolve_discovered_cli_account_and_token, resolve_pr_target_for_account, revalidate_account,
    save_accounts, should_update_account_state_on_pr_error, token_creation_url_for_account,
    validate_pr_create_request, vcs_os_keyring_store,
};
pub use models::{
    BlameLine, BranchKind, BranchRef, BranchTreeNode, ChangedFileEntry, CommitDetail, CommitEntry,
    CommitFilter, CommitGraphRow, FileAtRevisionResult, FileStatusKind, GitOperationKind,
    GitRepoContextSummary, GitStatusSummary, GraphEdge, GutterDiffHunk, GutterDiffHunkKind,
    MergeBranchResult, PrMergeStrategy, PushPreview, RemoteInfo, RemoteWebLink, ResetMode,
    RollbackResult, StashEntry, UpstreamResetResult, WorkingTreeFile, WorktreeInfo,
};
pub use pr::{
    CiCheckStatus, CreatePullRequestRequest, CreatePullRequestResult, PullRequestComment,
    PullRequestDetail, PullRequestProvider, PullRequestState, PullRequestSummary,
    approve_pull_request, checkout_pull_request, comment_pull_request, create_pull_request,
    detect_pr_provider, get_pull_request_detail, get_pull_request_diff, list_pull_requests,
    merge_pull_request, parse_gh_pr_detail_json, parse_gh_pr_list_json, parse_glab_mr_detail_json,
    parse_glab_mr_list_json,
};
pub use repo::{
    GitRepo, MAX_REVISION_TEXT_BYTES, MAX_STASH_PATCH_BYTES, SAFE_GIT_LOCAL_ARGS,
    SAFE_GIT_REMOTE_ARGS, apply_hardened_git_args, build_hardened_git_args, group_branches_tree,
};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;
    use std::time::Instant;

    use tempfile::TempDir;

    use super::*;

    fn init_configured_repo() -> (TempDir, GitRepo) {
        let dir = TempDir::new().expect("create tempdir");
        let repo = GitRepo::init(dir.path()).expect("git init");
        configure_test_repo(dir.path());
        (dir, repo)
    }

    fn configure_test_repo(path: &std::path::Path) {
        for (key, val) in [
            ("user.name", "Dev Commander Test"),
            ("user.email", "test@dev-commander.local"),
            ("commit.gpgsign", "false"),
            ("init.defaultBranch", "main"),
            // Git for Windows defaults to `core.autocrlf=true`, which rewrites LF to CRLF on checkout.
            ("core.autocrlf", "false"),
        ] {
            let status = Command::new("git")
                .args(["config", key, val])
                .current_dir(path)
                .status()
                .expect("run git config");
            assert!(status.success(), "git config {key} failed");
        }
        // Ensure initial branch is consistently named `main` regardless of host git defaults.
        let _ = Command::new("git")
            .args(["symbolic-ref", "HEAD", "refs/heads/main"])
            .current_dir(path)
            .status();
    }

    #[test]
    fn assigns_lanes_for_merge_and_branch_commits() {
        let mut commits = vec![
            CommitEntry {
                hash: "c3".into(),
                short_hash: "c3".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Merge feat".into(),
                parents: vec!["c2".into(), "f1".into()],
                refs: vec!["main".into()],
                lane: 0,
            },
            CommitEntry {
                hash: "f1".into(),
                short_hash: "f1".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Feature work".into(),
                parents: vec!["c1".into()],
                refs: vec!["feat/ui".into()],
                lane: 0,
            },
            CommitEntry {
                hash: "c2".into(),
                short_hash: "c2".into(),
                author: "Marc".into(),
                timestamp: "2026-12-04".into(),
                subject: "Main work".into(),
                parents: vec!["c1".into()],
                refs: vec![],
                lane: 0,
            },
        ];

        assign_commit_lanes(&mut commits);
        assert_eq!(commits[0].lane, 0);
        assert_eq!(commits[1].lane, 1);
        assert_eq!(commits[2].lane, 0);
    }

    #[test]
    fn init_stage_unstage_commit_branch_merge_and_conflict_detection() {
        let (dir, repo) = init_configured_repo();

        // Empty repo log should succeed with zero rows.
        let empty_log = repo
            .log_commits(&CommitFilter::default())
            .expect("empty log");
        assert!(empty_log.is_empty());

        let file_path = dir.path().join("app.txt");
        fs::write(&file_path, "line 1\nline 2\nline 3\n").expect("write initial file");

        let st = repo.status().expect("status untracked");
        assert_eq!(st.files.len(), 1);
        assert_eq!(st.files[0].status, FileStatusKind::Untracked);

        repo.stage_file("app.txt").expect("stage");
        let st_staged = repo.status().expect("status staged");
        assert!(st_staged.files[0].staged);

        repo.unstage_file("app.txt")
            .expect("unstage on unborn HEAD");
        let st_unstaged = repo.status().expect("status unstaged");
        assert_eq!(st_unstaged.files[0].status, FileStatusKind::Untracked);

        repo.stage_file("app.txt").expect("re-stage");
        let root_hash = repo.commit("feat: initial commit", false).expect("commit");
        assert_eq!(root_hash.len(), 40);

        // Create clean feature branch, commit, and merge back into main.
        repo.create_branch("feat/helper", None, true)
            .expect("create feat/helper");
        fs::write(dir.path().join("helper.txt"), "helper v1\n").expect("write helper");
        repo.stage_file("helper.txt").expect("stage helper");
        repo.commit("feat: add helper", false)
            .expect("commit helper");

        repo.checkout_branch("main").expect("checkout main");
        let clean_merge = repo.merge_branch("feat/helper").expect("merge feat/helper");
        assert!(clean_merge.merged);
        assert!(!clean_merge.has_conflicts);

        // Verify branch listing and grouped tree.
        let refs = repo.list_branches_and_tags().expect("list refs");
        assert!(refs.iter().any(|r| r.name == "main" && r.is_head));
        assert!(refs.iter().any(|r| r.name == "feat/helper"));
        let tree = group_branches_tree(&refs);
        let local = tree
            .iter()
            .find(|n| n.label == "Local")
            .expect("Local node");
        assert!(
            local
                .children
                .iter()
                .any(|n| n.is_folder && n.label == "feat")
        );

        // Delete merged branch.
        repo.delete_branch("feat/helper", false)
            .expect("delete merged branch");

        // Create conflicting branches to verify conflict detection.
        repo.create_branch("fix/conflict-a", None, true)
            .expect("create fix/conflict-a");
        fs::write(&file_path, "line 1\nfrom branch A\nline 3\n").expect("write branch A");
        repo.stage_file("app.txt").expect("stage A");
        repo.commit("fix: branch A change", false)
            .expect("commit A");

        repo.checkout_branch("main").expect("checkout main");
        fs::write(&file_path, "line 1\nfrom main\nline 3\n").expect("write main");
        repo.stage_file("app.txt").expect("stage main");
        repo.commit("fix: main change", false).expect("commit main");

        let conflict_merge = repo
            .merge_branch("fix/conflict-a")
            .expect("merge returns conflict result");
        assert!(!conflict_merge.merged);
        assert!(conflict_merge.has_conflicts);
        assert!(
            conflict_merge
                .conflicting_files
                .contains(&"app.txt".to_string())
        );

        let conflict_status = repo.status().expect("conflict status");
        assert!(conflict_status.has_conflicts);
        assert!(
            conflict_status
                .files
                .iter()
                .any(|f| f.path == "app.txt" && f.status == FileStatusKind::Conflicted)
        );
    }

    #[test]
    fn worktrees_stash_blame_history_gutter_diff_patch_and_remotes() {
        let (dir, repo) = init_configured_repo();
        let wt_parent = TempDir::new().expect("create worktree tempdir");
        let wt_path = wt_parent.path().join("wt-feature");

        let src_path = dir.path().join("main.rs");
        fs::write(&src_path, "fn main() {\n    println!(\"v1\");\n}\n").expect("write v1");
        repo.stage_file("main.rs").expect("stage v1");
        let c1 = repo.commit("feat: init main.rs", false).expect("commit v1");

        fs::write(
            &src_path,
            "fn main() {\n    println!(\"v2\");\n    println!(\"extra\");\n}\n",
        )
        .expect("write v2");
        repo.stage_file("main.rs").expect("stage v2");
        let c2 = repo
            .commit("fix: update main.rs", false)
            .expect("commit v2");

        // Commit detail & patch.
        let detail = repo.commit_detail(&c2).expect("commit detail");
        assert_eq!(detail.commit.hash, c2);
        assert_eq!(detail.changed_files.len(), 1);
        assert_eq!(detail.changed_files[0].path, "main.rs");
        assert!(detail.changed_files[0].additions >= 1);

        let patch = repo.create_patch(Some(&c2)).expect("create patch");
        assert!(patch.contains("Subject: [PATCH] fix: update main.rs"));

        // Log filter (regex & case).
        let filtered = repo
            .log_commits(&CommitFilter {
                text: Some("update.*main".into()),
                regex: true,
                case_sensitive: false,
                ..CommitFilter::default()
            })
            .expect("filtered log");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].commit.hash, c2);

        // File history.
        let history = repo
            .file_history("main.rs", Some(10))
            .expect("file history");
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].commit.hash, c1);

        // Blame.
        let blame = repo.blame_file("main.rs", None).expect("blame");
        assert_eq!(blame.len(), 4);
        assert_eq!(blame[0].line_number, 1);
        assert_eq!(blame[0].author, "Dev Commander Test");
        assert_eq!(blame[1].commit_hash, c2);

        // Gutter diff hunks against HEAD.
        fs::write(
            &src_path,
            "fn main() {\n    println!(\"v3-dirty\");\n    println!(\"extra\");\n    println!(\"added\");\n}\n",
        )
        .expect("modify working tree");
        let hunks = repo
            .gutter_diff_hunks("main.rs")
            .expect("gutter diff hunks");
        assert!(!hunks.is_empty());
        assert!(
            hunks
                .iter()
                .any(|h| h.kind == GutterDiffHunkKind::Modified && h.start_line == 2)
        );
        assert!(
            hunks
                .iter()
                .any(|h| h.kind == GutterDiffHunkKind::Added && h.start_line == 4)
        );

        // Stash push, list, pop.
        repo.stash_push(Some("wip gutter test"), false)
            .expect("stash push");
        let stashes = repo.stash_list().expect("stash list");
        assert_eq!(stashes.len(), 1);
        assert!(stashes[0].message.contains("wip gutter test"));
        assert!(repo.status().expect("clean after stash").files.is_empty());

        repo.stash_pop(0).expect("stash pop");
        assert!(repo.stash_list().expect("empty stash").is_empty());
        assert!(!repo.status().expect("dirty after pop").files.is_empty());

        // Clean working tree before worktree checks.
        repo.stage_file("main.rs").expect("stage v3");
        repo.commit("chore: save v3", false).expect("commit v3");

        // Worktrees: add, list, remove.
        let added_wt = repo
            .add_worktree(&wt_path, "feat/wt-test", true)
            .expect("add worktree");
        assert_eq!(added_wt.branch.as_deref(), Some("feat/wt-test"));

        let worktrees = repo.list_worktrees().expect("list worktrees");
        assert_eq!(worktrees.len(), 2);
        assert!(worktrees[0].is_main);
        assert!(!worktrees[1].is_main);

        repo.remove_worktree(&wt_path, false)
            .expect("remove worktree");
        let worktrees_after = repo.list_worktrees().expect("list worktrees after remove");
        assert_eq!(worktrees_after.len(), 1);

        // Remotes.
        let status = Command::new("git")
            .args(["remote", "add", "origin", "https://example.com/repo.git"])
            .current_dir(dir.path())
            .status()
            .expect("add remote");
        assert!(status.success());
        let remotes = repo.list_remotes().expect("list remotes");
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].fetch_url, "https://example.com/repo.git");
    }

    #[test]
    fn graph_layout_handles_50000_commits_under_300ms() {
        const TOTAL: usize = 50_000;
        let mut commits = Vec::with_capacity(TOTAL);

        for i in 0..TOTAL {
            let hash = format!("c{i:06}");
            let mut parents = Vec::new();
            if i + 1 < TOTAL {
                parents.push(format!("c{:06}", i + 1));
            }
            // Inject periodic merges every 250 commits to exercise multi-lane edges.
            if i % 250 == 0 && i + 5 < TOTAL {
                parents.push(format!("c{:06}", i + 5));
            }
            commits.push(CommitEntry {
                short_hash: hash.clone(),
                hash,
                author: "Bench".into(),
                timestamp: "2026-12-04T00:00:00Z".into(),
                subject: "Synthetic commit".into(),
                parents,
                refs: Vec::new(),
                lane: 0,
            });
        }

        let start = Instant::now();
        let rows = build_commit_graph_rows(&mut commits);
        let elapsed = start.elapsed();

        assert_eq!(rows.len(), TOTAL);
        assert!(
            elapsed.as_millis() < 300,
            "50,000-commit graph layout took {}ms (limit: 300ms)",
            elapsed.as_millis()
        );
    }

    #[test]
    fn daily_git_workflows_push_pull_fetch_clone_reset_rebase_cherry_pick_revert_tags_rollback_and_worktree_edit_rebase()
     {
        // Create a local bare remote repository for real push/fetch/pull/clone verification.
        let bare_dir = TempDir::new().expect("bare remote dir");
        let bare_init = Command::new("git")
            .args(["init", "--bare", "--initial-branch=main"])
            .current_dir(bare_dir.path())
            .status()
            .expect("git init --bare");
        assert!(bare_init.success());

        let (dir, repo) = init_configured_repo();
        let remote_url = bare_dir.path().to_string_lossy().into_owned();
        repo.add_remote("origin", &remote_url).expect("add origin");
        assert_eq!(repo.list_remotes().expect("remotes").len(), 1);

        fs::write(dir.path().join("README.md"), "hello v1\n").expect("write readme");
        repo.stage_file("README.md").expect("stage");
        let c1 = repo.commit("feat: init readme", false).expect("c1");

        // Push with --set-upstream
        repo.push(Some("origin"), Some("main"), true, false)
            .expect("push to bare remote");

        // Clone from bare remote with progress callback
        let clone_parent = TempDir::new().expect("clone parent");
        let clone_dest = clone_parent.path().join("cloned-repo");
        let mut progress_lines = Vec::new();
        let options = CloneOptions {
            url: remote_url.clone(),
            destination: clone_dest.to_string_lossy().into_owned(),
            depth: None,
            account_id: None,
        };
        let never = std::sync::atomic::AtomicBool::new(false);
        let cloned = GitRepo::clone_with_options(&options, &never, |event| {
            progress_lines.push(event.message);
        })
        .expect("clone bare remote");
        configure_test_repo(cloned.root());
        // The clone is checked out before `configure_test_repo` runs, so the host's
        // `core.autocrlf` (true on Windows) may have produced CRLF here.
        assert_eq!(
            fs::read_to_string(cloned.root().join("README.md"))
                .expect("read cloned")
                .replace("\r\n", "\n"),
            "hello v1\n"
        );

        // Make a second commit in clone and push, then fetch & pull in primary repo
        fs::write(cloned.root().join("README.md"), "hello v1\nfrom clone\n").expect("write v2");
        cloned.stage_file("README.md").expect("stage v2");
        let c2 = cloned.commit("feat: clone update", false).expect("c2");
        cloned
            .push(Some("origin"), Some("main"), false, false)
            .expect("push clone");

        repo.fetch(Some("origin"), true).expect("fetch origin");
        repo.pull(Some("origin"), Some("main"), true)
            .expect("pull --rebase");
        assert_eq!(
            fs::read_to_string(dir.path().join("README.md")).expect("read pulled"),
            "hello v1\nfrom clone\n"
        );

        // Tags, Branch rename, Cherry-pick, Revert, Reset
        repo.create_tag("v1.0.0", Some(&c1), Some("Initial release"))
            .expect("create tag");
        let refs = repo.list_branches_and_tags().expect("list tags");
        assert!(
            refs.iter()
                .any(|r| r.name == "v1.0.0" && r.kind == BranchKind::Tag)
        );
        repo.delete_tag("v1.0.0").expect("delete tag");

        repo.create_branch("feat/old-name", None, true)
            .expect("create branch");
        repo.rename_branch("feat/old-name", "feat/new-name")
            .expect("rename branch");
        fs::write(dir.path().join("pick.txt"), "picked\n").expect("write pick");
        repo.stage_file("pick.txt").expect("stage pick");
        let pick_hash = repo
            .commit("feat: add pick.txt", false)
            .expect("pick commit");

        repo.checkout_branch("main").expect("checkout main");
        let cp = repo.cherry_pick(&pick_hash).expect("cherry pick");
        assert!(cp.merged && !cp.has_conflicts);
        assert!(dir.path().join("pick.txt").exists());

        let rev = repo.revert_commit("HEAD").expect("revert HEAD");
        assert!(rev.merged && !rev.has_conflicts);
        assert!(!dir.path().join("pick.txt").exists());

        // Reset back to c2
        repo.reset(&c2, ResetMode::Hard).expect("reset hard to c2");
        assert_eq!(
            repo.status().expect("status").head_hash.as_deref(),
            Some(c2.as_str())
        );

        // Rollback tracked + untracked files, stash apply/drop, unified diff, apply_patch
        fs::write(dir.path().join("README.md"), "dirty edit\n").expect("dirty");
        assert!(
            repo.diff_file_unified("README.md", false)
                .expect("diff unified")
                .contains("+dirty edit")
        );
        repo.stash_push(Some("test stash"), false)
            .expect("stash push");
        repo.stash_apply(0).expect("stash apply");
        repo.stash_drop(0).expect("stash drop");
        repo.rollback_file("README.md").expect("rollback tracked");
        assert_eq!(
            fs::read_to_string(dir.path().join("README.md")).expect("restored"),
            "hello v1\nfrom clone\n"
        );
        fs::write(dir.path().join("temp_untracked.txt"), "tmp").expect("untracked");
        repo.rollback_file("temp_untracked.txt")
            .expect("rollback untracked");
        assert!(!dir.path().join("temp_untracked.txt").exists());

        // Windows backslash path normalization in file_content_at_revision
        fs::create_dir_all(dir.path().join("sub")).expect("mkdir sub");
        fs::write(dir.path().join("sub/file.txt"), "nested\n").expect("write nested");
        repo.stage_file("sub/file.txt").expect("stage nested");
        repo.commit("feat: nested", false).expect("commit nested");
        assert_eq!(
            repo.file_content_at_revision("HEAD", r"sub\file.txt")
                .expect("rev backslash path"),
            "nested\n"
        );

        // Interactive rebase in a linked worktree with Edit pause (must NOT misclassify as conflict!)
        let wt_parent = TempDir::new().expect("wt dir");
        let wt_path = wt_parent.path().join("wt-rebase");
        repo.add_worktree(&wt_path, "feat/wt-rebase", true)
            .expect("add wt");
        let wt_repo = GitRepo::new(&wt_path);
        fs::write(wt_path.join("a.txt"), "a\n").expect("a");
        wt_repo.stage_file("a.txt").expect("stage a");
        let wa = wt_repo.commit("feat: commit a", false).expect("wa");
        fs::write(wt_path.join("b.txt"), "b\n").expect("b");
        wt_repo.stage_file("b.txt").expect("stage b");
        let wb = wt_repo.commit("feat: commit b", false).expect("wb");

        let edit_plan = vec![
            RebasePlanItem {
                hash: wa.clone(),
                action: RebaseTodoAction::Edit,
                subject: "feat: commit a".into(),
                new_message: None,
            },
            RebasePlanItem {
                hash: wb.clone(),
                action: RebaseTodoAction::Reword,
                subject: "feat: commit b".into(),
                new_message: Some("feat: reworded b".into()),
            },
        ];
        let rebase_res = execute_interactive_rebase(&wt_path, &format!("{wa}~1"), &edit_plan)
            .expect("execute edit rebase in worktree");
        assert!(!rebase_res.completed);
        assert!(
            !rebase_res.has_conflicts,
            "Edit pause must not be classified as conflict"
        );
        assert!(
            rebase_res.paused_for_edit,
            "Worktree edit pause must be detected"
        );
        continue_rebase(&wt_path).expect("continue edit rebase");
        let wt_log = wt_repo
            .log_commits(&CommitFilter {
                branch: Some("HEAD".into()),
                limit: Some(2),
                ..CommitFilter::default()
            })
            .expect("wt log");
        assert_eq!(wt_log[0].commit.subject, "feat: reworded b");

        // Mixed Reword(None) + Reword(Some("...")) must NOT shift the message onto the first commit!
        let mixed_plan = vec![
            RebasePlanItem {
                hash: wt_log[1].commit.hash.clone(),
                action: RebaseTodoAction::Reword,
                subject: wt_log[1].commit.subject.clone(),
                new_message: None,
            },
            RebasePlanItem {
                hash: wt_log[0].commit.hash.clone(),
                action: RebaseTodoAction::Reword,
                subject: wt_log[0].commit.subject.clone(),
                new_message: Some("feat: second reword aligned".into()),
            },
        ];
        let mixed_res = execute_interactive_rebase(
            &wt_path,
            &format!("{}~1", wt_log[1].commit.hash),
            &mixed_plan,
        )
        .expect("mixed reword rebase");
        assert!(mixed_res.completed);
        let wt_log_after = wt_repo
            .log_commits(&CommitFilter {
                branch: Some("HEAD".into()),
                limit: Some(2),
                ..CommitFilter::default()
            })
            .expect("wt log after mixed");
        assert_eq!(wt_log_after[1].commit.subject, "feat: commit a");
        assert_eq!(
            wt_log_after[0].commit.subject,
            "feat: second reword aligned"
        );

        // Quoted diff paths & paths containing `" b/"`
        assert_eq!(
            advanced::extract_diff_git_path(r#""a/dir \"b\"/file.ts" "b/dir \"b\"/file.ts""#),
            Some(r#"dir "b"/file.ts"#.to_string())
        );
        assert_eq!(
            advanced::extract_diff_git_path("a/foo b/bar.txt b/foo b/bar.txt"),
            Some("foo b/bar.txt".to_string())
        );

        // GitLab MR detail parser
        let glab_detail = parse_glab_mr_detail_json(
            r#"{
                "iid": 77,
                "title": "feat: gitlab mr",
                "description": "Adds GitLab MR support",
                "state": "opened",
                "draft": false,
                "source_branch": "feat/gl",
                "target_branch": "main",
                "author": { "username": "alice" },
                "web_url": "https://gitlab.com/org/repo/-/merge_requests/77",
                "updated_at": "2026-12-05T12:00:00Z",
                "changes": [{ "new_path": "crates/dc-git/src/pr.rs" }],
                "notes": [{ "id": 9, "body": "LGTM", "author": { "username": "bob" }, "created_at": "2026-12-05T12:01:00Z", "system": false }]
            }"#,
        )
        .expect("parse glab detail");
        assert_eq!(glab_detail.summary.number, 77);
        assert_eq!(glab_detail.changed_files, vec!["crates/dc-git/src/pr.rs"]);
        assert_eq!(glab_detail.comments.len(), 1);
        assert_eq!(glab_detail.comments[0].body, "LGTM");

        // Remove remote
        repo.remove_remote("origin").expect("remove origin");
        assert!(repo.list_remotes().expect("empty remotes").is_empty());
    }

    #[test]
    fn status_reports_nested_untracked_files_and_modified_files_individually() {
        let (dir, repo) = init_configured_repo();
        fs::create_dir_all(dir.path().join("data")).expect("mkdir data");
        fs::write(dir.path().join("data/garten.json"), "{\"v\":1}\n").expect("write garten");
        repo.stage_file("data/garten.json").expect("stage garten");
        repo.commit("init", false).expect("commit");

        // Modify tracked file and create an untracked file inside a new nested directory.
        fs::write(dir.path().join("data/garten.json"), "{\"v\":2}\n").expect("modify garten");
        fs::create_dir_all(dir.path().join("new-dir/sub")).expect("mkdir new-dir");
        fs::write(dir.path().join("new-dir/sub/draft.json"), "{}\n").expect("write draft");

        let st = repo.status().expect("status");
        assert!(
            st.files
                .iter()
                .any(|f| f.path == "data/garten.json" && f.status == FileStatusKind::Modified),
            "expected modified data/garten.json in {:?}",
            st.files
        );
        assert!(
            st.files.iter().any(|f| {
                f.path == "new-dir/sub/draft.json" && f.status == FileStatusKind::Untracked
            }),
            "expected individual nested untracked file in {:?}",
            st.files
        );
    }
}
