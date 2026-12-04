//! Git-Browser engine (`crates/dc-git`): Tauri-free cross-platform Git CLI operations and
//! deterministic $O(N)$ Metro branch-graph layout.

pub mod advanced;
pub mod gist;
pub mod graph;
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
pub use gist::{
    CreateGistRequest, CreateGistResult, GistCommandSpec, GistProvider, GistVisibility,
    build_gist_cli_command, create_gist_mock, validate_gist_request,
};
pub use graph::{GRAPH_COLOR_PALETTE_SIZE, assign_commit_lanes, build_commit_graph_rows};
pub use models::{
    BlameLine, BranchKind, BranchRef, BranchTreeNode, ChangedFileEntry, CommitDetail, CommitEntry,
    CommitFilter, CommitGraphRow, FileStatusKind, GitStatusSummary, GraphEdge, GutterDiffHunk,
    GutterDiffHunkKind, MergeBranchResult, RemoteInfo, StashEntry, WorkingTreeFile, WorktreeInfo,
};
pub use pr::{
    CiCheckStatus, PullRequestComment, PullRequestDetail, PullRequestProvider, PullRequestState,
    PullRequestSummary, detect_pr_provider, get_pull_request_detail, list_pull_requests,
    mock_pull_request_details, mock_pull_requests, parse_gh_pr_detail_json, parse_gh_pr_list_json,
    parse_glab_mr_list_json,
};
pub use repo::{GitRepo, group_branches_tree};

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
}
