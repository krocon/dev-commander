//! Integration tests for Prompt 015: Parallel Agents in Git Worktrees, Multi-Session
//! Persistence, Restart Recovery, Unmerged-Commit Deletion Guard, Stash-Copy Protection,
//! Confined Ignored-File Copy, Sandboxed Setup/Gates, Review Diff, and Merge/Rebase/Cherry-Pick.

use dc_ai::{
    AgentApprovalPolicy, AgentBudgetConfig, AgentMode, AgentSessionGlobalSettings,
    AgentSessionKind, AgentTranscriptEntry, AgentTranscriptKind, ManagedAgentSession,
    ManagedSessionStatus, MultiSessionStore, PatchReviewStatus, SessionGateConfig, SessionGateKind,
    SessionGateStatus, SessionGateSuiteResult, SessionIntegrationStrategy, SessionIsolationMode,
    WorktreeBasePolicy, apply_session_review_decision, compute_session_review_diff,
    detect_sandbox_status, integrate_session_branch, prepare_session_worktree,
    remove_session_worktree, resolve_worktree_path, run_sandboxed_gate, run_worktree_setup_command,
};
use dc_core::DcErrorCode;
use dc_git::GitRepo;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use tempfile::TempDir;

fn init_test_repo() -> (TempDir, GitRepo) {
    let dir = TempDir::new().expect("tempdir");
    let repo = GitRepo::init(dir.path()).expect("git init");
    for (k, v) in [
        ("user.name", "Test User"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        let st = Command::new("git")
            .args(["config", k, v])
            .current_dir(dir.path())
            .status()
            .expect("git config");
        assert!(st.success(), "git config {k} failed");
    }
    let _ = Command::new("git")
        .args(["symbolic-ref", "HEAD", "refs/heads/main"])
        .current_dir(dir.path())
        .status();

    fs::write(dir.path().join(".gitignore"), ".env\n.env.local\n").expect("write gitignore");
    fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
    fs::write(
        dir.path().join("src/math.ts"),
        "export function add(a: number, b: number): number {\n  return a + b;\n}\n\nexport function sub(a: number, b: number): number {\n  return a - b;\n}\n",
    )
    .expect("write math.ts");
    repo.stage_all_and_commit("chore: initial commit")
        .expect("initial commit");
    (dir, repo)
}

fn make_managed_session(
    id: &str,
    ws: &Path,
    effective: &Path,
    status: ManagedSessionStatus,
) -> ManagedAgentSession {
    ManagedAgentSession {
        id: id.to_string(),
        workspace_root: ws.to_string_lossy().into_owned(),
        effective_root: effective.to_string_lossy().into_owned(),
        title: format!("Task {id}"),
        agent_kind: AgentSessionKind::BuiltIn,
        agent_id: "builtin".to_string(),
        agent_label: "Built-in".to_string(),
        provider_id: None,
        model: None,
        acp_session_id: None,
        isolation: SessionIsolationMode::Worktree,
        worktree_base_policy: WorktreeBasePolicy::CleanHead,
        worktree_path: Some(effective.to_string_lossy().into_owned()),
        branch_name: Some(format!("agent/{id}")),
        base_commit: None,
        base_branch: Some("main".to_string()),
        status,
        status_detail: None,
        mode: AgentMode::Execute,
        approval_policy: AgentApprovalPolicy::Ask,
        created_at_ms: 1_000,
        updated_at_ms: 2_000,
        started_at_ms: Some(1_000),
        finished_at_ms: None,
        duration_ms: 1_000,
        used_tokens: 1_500,
        used_cost_usd: 0.05,
        cost_known: true,
        budget_config: AgentBudgetConfig::default(),
        changed_files_count: 1,
        additions: 3,
        deletions: 0,
        gates: SessionGateSuiteResult::default(),
        gate_config: SessionGateConfig::default(),
        comparison_group_id: None,
        entry_source: Some("sessionsCenter".to_string()),
        initial_prompt: "Implement feature".to_string(),
        transcript: vec![AgentTranscriptEntry {
            id: "tr-1".to_string(),
            kind: AgentTranscriptKind::User,
            timestamp_ms: 1_000,
            text: "Implement feature".to_string(),
            tool_name: None,
            call_id: None,
            status: None,
            checkpoint_id: None,
            arguments_preview: None,
            output_preview: None,
        }],
        change_set: None,
        setup_output: None,
        copied_ignored_files: Vec::new(),
        archived: false,
        integrated_at_ms: None,
        integration_strategy: None,
        pull_request_url: None,
        pending_approval: None,
        accepted_review_files: Vec::new(),
        accepted_review_hunks: Vec::new(),
    }
}

#[test]
fn worktree_creation_outside_repo_and_clean_cleanup() {
    let (repo_dir, repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    // Reject custom base dir inside workspace root.
    let nested = repo_dir.path().join("nested-wt");
    let err = resolve_worktree_path(
        cfg_dir.path(),
        Some(&nested.to_string_lossy()),
        repo_dir.path(),
        "sess-nested",
    )
    .expect_err("nested worktree base dir must be rejected");
    assert_eq!(err.code, DcErrorCode::InvalidPath);

    let outcome = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-clean-1",
        "Fix Auth Flow",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("prepare worktree");

    assert!(outcome.branch_name.starts_with("agent/fix-auth-flow-"));
    let wt_path = Path::new(&outcome.worktree_path);
    assert!(wt_path.is_dir());
    assert!(!wt_path.starts_with(repo_dir.path()));

    let listed = repo.list_worktrees().expect("list worktrees");
    assert!(listed.len() >= 2);

    let report = remove_session_worktree(
        repo_dir.path(),
        wt_path,
        Some(&outcome.branch_name),
        outcome.base_branch.as_deref(),
        true,
        false,
    )
    .expect("clean removal should succeed without force");
    assert!(report.removed);
    assert!(report.branch_deleted);
    assert_eq!(report.unmerged_commits, 0);
    assert!(!wt_path.exists());
}

#[test]
fn uncommitted_user_changes_never_lost_in_clean_head_and_stash_copy_modes() {
    let (repo_dir, repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    // Create uncommitted tracked modification + untracked file in user's workspace.
    let math_path = repo_dir.path().join("src/math.ts");
    let user_dirty_math =
        "export function add(a: number, b: number): number {\n  return a + b + 999;\n}\n";
    fs::write(&math_path, user_dirty_math).expect("modify math.ts");
    let untracked_path = repo_dir.path().join("src/user_wip.ts");
    let user_wip_content = "export const USER_WIP = true;\n";
    fs::write(&untracked_path, user_wip_content).expect("write untracked");

    // 1. CleanHead: worktree starts from clean HEAD; user's working tree stays 100% untouched.
    let clean_wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-cleanhead",
        "Clean Head Task",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("prepare clean head worktree");
    assert!(!clean_wt.stash_copied);
    let wt_clean_math = fs::read_to_string(Path::new(&clean_wt.worktree_path).join("src/math.ts"))
        .expect("read wt math");
    assert!(
        !wt_clean_math.contains("999"),
        "CleanHead must not copy uncommitted user edits"
    );
    assert!(
        !Path::new(&clean_wt.worktree_path)
            .join("src/user_wip.ts")
            .exists(),
        "CleanHead must not copy untracked user files"
    );
    assert_eq!(
        fs::read_to_string(&math_path).expect("user math intact"),
        user_dirty_math
    );
    assert_eq!(
        fs::read_to_string(&untracked_path).expect("user wip intact"),
        user_wip_content
    );
    assert!(
        repo.stash_list().expect("stash list").is_empty(),
        "Stash stack must stay clean"
    );

    // 2. StashCopy: worktree gets a copy of uncommitted tracked + untracked edits,
    //    while user's working tree and stash list stay 100% untouched!
    let stash_wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-stashcopy",
        "Stash Copy Task",
        WorktreeBasePolicy::StashCopy,
        &[],
    )
    .expect("prepare stash copy worktree");
    assert!(stash_wt.stash_copied);
    let wt_stash_math = fs::read_to_string(Path::new(&stash_wt.worktree_path).join("src/math.ts"))
        .expect("read stash wt math");
    assert_eq!(wt_stash_math, user_dirty_math);
    assert_eq!(
        fs::read_to_string(Path::new(&stash_wt.worktree_path).join("src/user_wip.ts"))
            .expect("read stash wt untracked"),
        user_wip_content
    );
    // User workspace is STILL untouched byte-for-byte!
    assert_eq!(
        fs::read_to_string(&math_path).expect("user math still intact"),
        user_dirty_math
    );
    assert_eq!(
        fs::read_to_string(&untracked_path).expect("user wip still intact"),
        user_wip_content
    );
    assert!(
        repo.stash_list()
            .expect("stash list still empty")
            .is_empty(),
        "git stash create must not pollute user's stash list"
    );
}

#[test]
fn two_parallel_sessions_edit_same_file_without_collision_and_support_hunk_reject() {
    let (repo_dir, _repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    let wt_a = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-par-a",
        "Multiply Helper",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("wt a");
    let wt_b = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-par-b",
        "Divide Helper",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("wt b");

    let path_a = Path::new(&wt_a.worktree_path).join("src/math.ts");
    let path_b = Path::new(&wt_b.worktree_path).join("src/math.ts");
    let base_text = fs::read_to_string(&path_a).expect("read base math");

    // Edit the exact same file in parallel threads inside separate worktrees.
    let h1 = std::thread::spawn(move || {
        let updated = format!(
            "{base_text}\nexport function mul(a: number, b: number): number {{\n  return a * b;\n}}\n"
        );
        fs::write(&path_a, updated).expect("write a");
    });
    let base_text_b = fs::read_to_string(&path_b).expect("read base math b");
    let h2 = std::thread::spawn(move || {
        let updated = format!(
            "// Header comment from session B\n{base_text_b}\nexport function div(a: number, b: number): number {{\n  return a / b;\n}}\n"
        );
        fs::write(&path_b, updated).expect("write b");
    });
    h1.join().expect("thread a");
    h2.join().expect("thread b");

    // Both review diffs are completely isolated and main workspace is untouched.
    let diff_a = compute_session_review_diff(
        "sess-par-a",
        Path::new(&wt_a.worktree_path),
        Some(&wt_a.base_commit),
        Some(&wt_a.branch_name),
        None,
    )
    .expect("diff a");
    let diff_b = compute_session_review_diff(
        "sess-par-b",
        Path::new(&wt_b.worktree_path),
        Some(&wt_b.base_commit),
        Some(&wt_b.branch_name),
        None,
    )
    .expect("diff b");

    assert_eq!(diff_a.files.len(), 1);
    assert!(diff_a.files[0].proposed_content.contains("function mul"));
    assert!(!diff_a.files[0].proposed_content.contains("function div"));

    assert_eq!(diff_b.files.len(), 1);
    assert!(diff_b.files[0].proposed_content.contains("function div"));
    assert!(!diff_b.files[0].proposed_content.contains("function mul"));
    assert_eq!(diff_b.files[0].hunks.len(), 2);

    // Reject only the first hunk of session B (header comment) while keeping `function div`.
    let first_hunk_id = diff_b.files[0].hunks[0].id.clone();
    apply_session_review_decision(
        Path::new(&wt_b.worktree_path),
        Some(&wt_b.base_commit),
        "src/math.ts",
        Some(&first_hunk_id),
        PatchReviewStatus::Rejected,
        None,
    )
    .expect("reject hunk 0");

    let after_reject =
        fs::read_to_string(Path::new(&wt_b.worktree_path).join("src/math.ts")).expect("read b");
    assert!(!after_reject.contains("Header comment from session B"));
    assert!(after_reject.contains("function div"));

    // Main repo still clean!
    let main_math = fs::read_to_string(repo_dir.path().join("src/math.ts")).expect("main math");
    assert!(!main_math.contains("function mul"));
    assert!(!main_math.contains("function div"));
}

#[test]
fn restart_recovery_marks_running_and_awaiting_approval_as_interrupted_preserving_transcript() {
    let (repo_dir, _repo) = init_test_repo();
    let store_dir = TempDir::new().expect("store dir");
    let store = MultiSessionStore::new(store_dir.path());

    let running = make_managed_session(
        "sess-rec-1",
        repo_dir.path(),
        repo_dir.path(),
        ManagedSessionStatus::Running,
    );
    let awaiting = make_managed_session(
        "sess-rec-2",
        repo_dir.path(),
        repo_dir.path(),
        ManagedSessionStatus::AwaitingApproval,
    );
    let completed = make_managed_session(
        "sess-rec-3",
        repo_dir.path(),
        repo_dir.path(),
        ManagedSessionStatus::Completed,
    );

    store.save_session(&running).expect("save running");
    store.save_session(&awaiting).expect("save awaiting");
    store.save_session(&completed).expect("save completed");

    // Simulate IDE restart: brand-new store instance with empty active runtime set.
    let restarted_store = MultiSessionStore::new(store_dir.path());
    let empty_active = HashSet::new();
    let summaries = restarted_store
        .list_sessions(repo_dir.path(), false, &empty_active)
        .expect("list after restart");

    let s1 = summaries.iter().find(|s| s.id == "sess-rec-1").expect("s1");
    let s2 = summaries.iter().find(|s| s.id == "sess-rec-2").expect("s2");
    let s3 = summaries.iter().find(|s| s.id == "sess-rec-3").expect("s3");

    assert_eq!(s1.status, ManagedSessionStatus::Interrupted);
    assert_eq!(s2.status, ManagedSessionStatus::Interrupted);
    assert_eq!(s3.status, ManagedSessionStatus::Completed);

    let full1 = restarted_store
        .load_session(repo_dir.path(), "sess-rec-1")
        .expect("load full s1");
    assert_eq!(full1.status, ManagedSessionStatus::Interrupted);
    assert_eq!(full1.transcript.len(), 1);
    assert_eq!(full1.transcript[0].text, "Implement feature");
}

#[test]
fn unmerged_commit_deletion_guard_rejects_without_force_and_deletes_with_force() {
    let (repo_dir, _repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    let wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-guard-1",
        "Guard Test",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("prepare wt");
    let wt_path = Path::new(&wt.worktree_path);
    let wt_repo = GitRepo::new(wt_path);

    // Make 2 unmerged commits on the worktree branch.
    fs::write(wt_path.join("src/one.ts"), "export const ONE = 1;\n").expect("write one");
    wt_repo
        .stage_all_and_commit("feat: add one")
        .expect("commit 1");
    fs::write(wt_path.join("src/two.ts"), "export const TWO = 2;\n").expect("write two");
    wt_repo
        .stage_all_and_commit("feat: add two")
        .expect("commit 2");

    // force = false MUST fail and report the exact commit count (2).
    let blocked = remove_session_worktree(
        repo_dir.path(),
        wt_path,
        Some(&wt.branch_name),
        wt.base_branch.as_deref(),
        true,
        false,
    )
    .expect_err("must block deletion when unmerged commits exist");
    assert_eq!(blocked.code, DcErrorCode::PermissionDenied);
    assert!(
        blocked.message.contains("2 unmerged commit"),
        "unexpected error: {}",
        blocked.message
    );
    assert!(wt_path.is_dir(), "worktree must still exist after refusal");

    // force = true deletes worktree AND branch cleanly.
    let report = remove_session_worktree(
        repo_dir.path(),
        wt_path,
        Some(&wt.branch_name),
        wt.base_branch.as_deref(),
        true,
        true,
    )
    .expect("force delete must succeed");
    assert!(report.removed);
    assert!(report.branch_deleted);
    assert_eq!(report.unmerged_commits, 2);
    assert!(!wt_path.exists());
}

#[test]
fn copy_ignored_files_is_confined_and_rejects_traversal_and_symlink_escapes() {
    let (repo_dir, _repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");
    let outside_dir = TempDir::new().expect("outside dir");
    let secret_outside = outside_dir.path().join("outside-secret.txt");
    fs::write(&secret_outside, "SUPER_SECRET").expect("write outside secret");

    // Legitimate ignored file inside workspace.
    fs::write(
        repo_dir.path().join(".env"),
        "API_URL=http://localhost:3000\n",
    )
    .expect("write .env");

    let wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-copy-ok",
        "Copy Env",
        WorktreeBasePolicy::CleanHead,
        &[".env".to_string(), ".env.missing".to_string()],
    )
    .expect("copy valid ignored file");
    assert_eq!(wt.copied_ignored_files, vec![".env".to_string()]);
    assert_eq!(
        fs::read_to_string(Path::new(&wt.worktree_path).join(".env")).expect("read copied .env"),
        "API_URL=http://localhost:3000\n"
    );

    // Path traversal entry MUST be rejected.
    let err = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-copy-trav",
        "Copy Traversal",
        WorktreeBasePolicy::CleanHead,
        &["../escape.env".to_string()],
    )
    .expect_err("traversal entry must fail");
    assert_eq!(err.code, DcErrorCode::InvalidPath);

    // Symlink pointing outside workspace MUST be rejected by resolve_confined_path.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret_outside, repo_dir.path().join(".env.escape"))
            .expect("create escaping symlink");
        let err = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-copy-symlink",
            "Copy Symlink",
            WorktreeBasePolicy::CleanHead,
            &[".env.escape".to_string()],
        )
        .expect_err("escaping symlink copy must fail");
        assert!(
            matches!(
                err.code,
                DcErrorCode::PermissionDenied | DcErrorCode::InvalidPath
            ),
            "unexpected error code: {:?}",
            err.code
        );
    }
}

#[tokio::test]
async fn sandboxed_setup_command_and_gates_work_inside_worktree() {
    let (repo_dir, _repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    let wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-setup-1",
        "Setup Command",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("prepare wt");
    let wt_path = Path::new(&wt.worktree_path);

    let sandbox = detect_sandbox_status();
    if sandbox.available {
        let setup_cmd = if cfg!(windows) {
            "echo SETUP_DONE > .setup-marker && type .setup-marker"
        } else {
            "echo SETUP_DONE > .setup-marker && cat .setup-marker"
        };
        let out = run_worktree_setup_command(wt_path, setup_cmd, Duration::from_secs(15))
            .await
            .expect("sandboxed setup command should succeed");
        assert!(out.contains("SETUP_DONE"));
        assert!(wt_path.join(".setup-marker").is_file());

        let gate_ok = run_sandboxed_gate(
            SessionGateKind::Lint,
            wt_path,
            "echo LINT_OK",
            Duration::from_secs(15),
        )
        .await;
        assert_eq!(gate_ok.status, SessionGateStatus::Passed);

        let gate_fail = run_sandboxed_gate(
            SessionGateKind::Build,
            wt_path,
            "echo BUILD_FAIL && exit 1",
            Duration::from_secs(15),
        )
        .await;
        assert_eq!(gate_fail.status, SessionGateStatus::Failed);
    } else {
        // Honest fail-closed when OS sandbox is unavailable.
        let err = run_worktree_setup_command(wt_path, "echo NO_SANDBOX", Duration::from_secs(5))
            .await
            .expect_err("must fail closed without OS sandbox");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}

#[test]
fn merge_rebase_cherry_pick_and_conflict_detection_work_end_to_end() {
    // 1. Clean Merge
    {
        let (repo_dir, _repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-merge-1",
            "Merge Task",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);
        fs::write(wt_path.join("src/merged.ts"), "export const MERGED = 42;\n").expect("write");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::Merge,
            Some("feat: merge agent session"),
        )
        .expect("merge");
        assert!(res.integrated);
        assert!(!res.has_conflicts);
        assert!(repo_dir.path().join("src/merged.ts").is_file());
    }

    // 2. Clean Cherry-Pick
    {
        let (repo_dir, _repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-cp-1",
            "Cherry Pick Task",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);
        fs::write(wt_path.join("src/picked.ts"), "export const PICKED = 7;\n").expect("write");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::CherryPick,
            None,
        )
        .expect("cherry-pick");
        assert!(res.integrated);
        assert!(!res.has_conflicts);
        assert!(repo_dir.path().join("src/picked.ts").is_file());
    }

    // 3. Clean Rebase
    {
        let (repo_dir, _repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-rb-1",
            "Rebase Task",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);
        fs::write(
            wt_path.join("src/rebased.ts"),
            "export const REBASED = 9;\n",
        )
        .expect("write");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::Rebase,
            None,
        )
        .expect("rebase");
        assert!(res.integrated);
        assert!(!res.has_conflicts);
        assert!(repo_dir.path().join("src/rebased.ts").is_file());
    }

    // 4. Genuine Merge Conflict detection for 3-way Merge Editor handoff
    {
        let (repo_dir, repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-conflict-1",
            "Conflict Task",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);

        // Divergent edits to line 2 of `src/math.ts` on main and on agent branch.
        fs::write(
            repo_dir.path().join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b + 100;\n}\n",
        )
        .expect("write main");
        repo.stage_all_and_commit("main edit").expect("commit main");

        fs::write(
            wt_path.join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b + 200;\n}\n",
        )
        .expect("write wt");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::Merge,
            None,
        )
        .expect("conflict result");
        assert!(!res.integrated);
        assert!(res.has_conflicts);
        assert!(res.conflicting_files.iter().any(|f| f == "src/math.ts"));
    }
}

#[test]
fn concurrency_and_global_budget_limits_are_enforced_in_rust() {
    let (repo_dir, _repo) = init_test_repo();
    let store_dir = TempDir::new().expect("store dir");
    let store = MultiSessionStore::new(store_dir.path());

    let settings = AgentSessionGlobalSettings {
        max_concurrent_sessions: 2,
        global_budget_usd: Some(0.10),
        global_budget_tokens: Some(5_000),
        ..AgentSessionGlobalSettings::default()
    };
    store.save_settings(&settings).expect("save settings");

    // Concurrency cap: 2 active + 1 requested > max 2 -> rejected!
    let mut active = HashSet::new();
    active.insert("s1".to_string());
    active.insert("s2".to_string());
    let err = store
        .check_start_limits(repo_dir.path(), &active, 1)
        .expect_err("must reject when concurrency cap is reached");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(err.message.contains("Concurrent session limit"));

    // Cost budget cap: 0 active, but persisted sessions already spent $0.12 >= $0.10 -> rejected!
    let mut spent = make_managed_session(
        "sess-spent",
        repo_dir.path(),
        repo_dir.path(),
        ManagedSessionStatus::Completed,
    );
    spent.used_cost_usd = 0.12;
    spent.used_tokens = 2_000;
    store.save_session(&spent).expect("save spent");

    let empty = HashSet::new();
    let err = store
        .check_start_limits(repo_dir.path(), &empty, 1)
        .expect_err("must reject when global USD budget is exceeded");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(err.message.contains("Global session cost budget"));

    // Token budget cap: raise USD cap, keep token cap at 5000, set used_tokens = 6000 -> rejected!
    let mut settings2 = settings.clone();
    settings2.global_budget_usd = Some(10.0);
    store.save_settings(&settings2).expect("save settings2");
    spent.used_tokens = 6_000;
    store.save_session(&spent).expect("save spent tokens");

    let err = store
        .check_start_limits(repo_dir.path(), &empty, 1)
        .expect_err("must reject when global token budget is exceeded");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(err.message.contains("Global session token budget"));
}

#[test]
fn rebase_integration_preserves_divergent_main_sha_and_handles_conflicts_without_detaching_main() {
    // 1. Clean divergent rebase: main gets a new commit while agent works in worktree.
    {
        let (repo_dir, repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-rb-div",
            "Rebase Divergent",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);

        // Divergent commit on main (different file so rebase applies cleanly).
        fs::write(
            repo_dir.path().join("src/main_only.ts"),
            "export const MAIN = 1;\n",
        )
        .expect("write main_only");
        repo.stage_all_and_commit("feat: main divergent commit")
            .expect("commit main divergent");
        let main_divergent_sha = repo.head_commit().expect("main divergent sha");

        // Agent edit in isolated worktree.
        fs::write(
            wt_path.join("src/agent_only.ts"),
            "export const AGENT = 2;\n",
        )
        .expect("write agent_only");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::Rebase,
            Some("feat: agent rebased commit"),
        )
        .expect("rebase integrate");
        assert!(res.integrated, "output: {}", res.output);
        assert!(!res.has_conflicts);
        assert!(repo_dir.path().join("src/main_only.ts").is_file());
        assert!(repo_dir.path().join("src/agent_only.ts").is_file());

        // Main branch must NOT be detached and MUST contain the exact unchanged `main_divergent_sha`
        // as parent of the new HEAD (main's history was NEVER rewritten).
        assert_eq!(
            repo.current_branch().expect("current branch").as_deref(),
            Some("main")
        );
        let new_head = repo.head_commit().expect("new head");
        assert_ne!(new_head, main_divergent_sha);
        let parent_out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD^"])
            .current_dir(repo_dir.path())
            .output()
            .expect("rev-parse HEAD^");
        let parent_sha = String::from_utf8_lossy(&parent_out.stdout)
            .trim()
            .to_string();
        assert_eq!(
            parent_sha, main_divergent_sha,
            "Rebase MUST preserve main's existing commit SHA and replay agent commits on top"
        );
    }

    // 2. Rebase conflict: main and agent edit the same line -> conflicts reported in worktree,
    //    main stays cleanly on `main` at its original SHA (never detached or conflicted).
    {
        let (repo_dir, repo) = init_test_repo();
        let cfg_dir = TempDir::new().expect("cfg dir");
        let wt = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-rb-conf",
            "Rebase Conflict",
            WorktreeBasePolicy::CleanHead,
            &[],
        )
        .expect("wt");
        let wt_path = Path::new(&wt.worktree_path);

        fs::write(
            repo_dir.path().join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b + 500;\n}\n",
        )
        .expect("write main conflict");
        repo.stage_all_and_commit("main conflict edit")
            .expect("commit main conflict");
        let main_sha_before = repo.head_commit().expect("main sha before");

        fs::write(
            wt_path.join("src/math.ts"),
            "export function add(a: number, b: number): number {\n  return a + b + 999;\n}\n",
        )
        .expect("write wt conflict");

        let res = integrate_session_branch(
            repo_dir.path(),
            wt_path,
            &wt.branch_name,
            &wt.base_commit,
            SessionIntegrationStrategy::Rebase,
            None,
        )
        .expect("rebase conflict result");
        assert!(!res.integrated);
        assert!(res.has_conflicts);
        assert!(res.conflicting_files.iter().any(|f| f == "src/math.ts"));
        assert_eq!(
            res.conflict_root.as_deref(),
            Some(wt.worktree_path.as_str()),
            "conflict_root must point to the worktree where rebase paused"
        );
        // Main repo MUST remain untouched on `main` with identical SHA and clean status.
        assert_eq!(
            repo.current_branch().expect("main branch").as_deref(),
            Some("main")
        );
        assert_eq!(repo.head_commit().expect("main sha after"), main_sha_before);
        assert!(repo.status().expect("main status").files.is_empty());
    }
}

#[test]
fn worktree_deletion_fails_closed_when_git_inspection_fails() {
    let (repo_dir, _repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");
    let wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-fail-closed",
        "Fail Closed",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("wt");
    let wt_path = Path::new(&wt.worktree_path);

    // Passing a bogus/deleted branch ref causes `count_unmerged_commits` to fail.
    // With `force: false`, deletion MUST fail closed and keep the worktree intact.
    let err = remove_session_worktree(
        repo_dir.path(),
        wt_path,
        Some("agent/non-existent-branch-ref"),
        Some("main"),
        true,
        false,
    )
    .expect_err("force=false must fail closed when git inspection errors");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(err.message.contains("fail-closed"));
    assert!(wt_path.is_dir(), "worktree must remain intact");

    // With `force: true`, cleanup is allowed.
    let report = remove_session_worktree(
        repo_dir.path(),
        wt_path,
        Some("agent/non-existent-branch-ref"),
        Some("main"),
        true,
        true,
    )
    .expect("force=true cleans up");
    assert!(report.removed);
}

#[test]
fn review_accept_markers_binary_reject_and_symlink_hygiene() {
    let (repo_dir, repo) = init_test_repo();
    let cfg_dir = TempDir::new().expect("cfg dir");

    // Commit a binary file containing invalid UTF-8 bytes.
    let bin_bytes: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0xFF, 0xFE, 0x00,
    ];
    fs::write(repo_dir.path().join("logo.bin"), &bin_bytes).expect("write bin");
    repo.stage_all_and_commit("chore: add binary fixture")
        .expect("commit bin");

    let wt = prepare_session_worktree(
        cfg_dir.path(),
        None,
        repo_dir.path(),
        "sess-hygiene",
        "Hygiene",
        WorktreeBasePolicy::CleanHead,
        &[],
    )
    .expect("wt");
    let wt_path = Path::new(&wt.worktree_path);

    // Modify binary file and text file in worktree.
    fs::write(wt_path.join("logo.bin"), b"corrupted").expect("overwrite bin");
    fs::write(
        wt_path.join("src/math.ts"),
        "export function add(a: number, b: number): number {\n  return a + b + 1;\n}\n",
    )
    .expect("edit math.ts");

    // Reject whole binary file -> raw bytes must be restored byte-for-byte.
    apply_session_review_decision(
        wt_path,
        Some(&wt.base_commit),
        "logo.bin",
        None,
        PatchReviewStatus::Rejected,
        None,
    )
    .expect("reject binary file");
    assert_eq!(
        fs::read(wt_path.join("logo.bin")).expect("read restored bin"),
        bin_bytes,
        "whole-file reject must restore raw binary bytes losslessly"
    );

    // Accepted markers propagate onto SessionReviewDiff with hunk progress counts.
    let mut diff = compute_session_review_diff(
        "sess-hygiene",
        wt_path,
        Some(&wt.base_commit),
        Some(&wt.branch_name),
        None,
    )
    .expect("review diff");
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.accepted_hunk_count, 0);
    assert!(diff.total_hunk_count >= 1);
    let first_hunk = format!("{}::{}", diff.files[0].file_path, diff.files[0].hunks[0].id);
    dc_ai::apply_accepted_markers_to_review_diff(&mut diff, &[], &[first_hunk]);
    assert_eq!(diff.accepted_hunk_count, 1);
    assert_eq!(diff.files[0].hunks[0].status, PatchReviewStatus::Accepted);
    assert_eq!(diff.files[0].status, PatchReviewStatus::Accepted);

    // Symlink cycle inside a copied ignored directory must NOT infinite-loop,
    // and a custom base dir symlink pointing to `/` must be rejected.
    #[cfg(unix)]
    {
        let ignored_dir = repo_dir.path().join(".local-cache");
        fs::create_dir_all(&ignored_dir).expect("mkdir .local-cache");
        fs::write(ignored_dir.join("ok.txt"), "safe").expect("write ok.txt");
        std::os::unix::fs::symlink(&ignored_dir, ignored_dir.join("loop"))
            .expect("create symlink loop");
        let wt2 = prepare_session_worktree(
            cfg_dir.path(),
            None,
            repo_dir.path(),
            "sess-loop",
            "Loop Safe",
            WorktreeBasePolicy::CleanHead,
            &[".local-cache".to_string()],
        )
        .expect("symlink loop must not hang or crash");
        assert!(
            Path::new(&wt2.worktree_path)
                .join(".local-cache/ok.txt")
                .is_file()
        );

        let root_link = cfg_dir.path().join("link-to-root");
        std::os::unix::fs::symlink(Path::new("/"), &root_link).expect("symlink to /");
        let err = resolve_worktree_path(
            cfg_dir.path(),
            Some(root_link.to_string_lossy().as_ref()),
            repo_dir.path(),
            "sess-root-link",
        )
        .expect_err("symlink resolving to filesystem root must be rejected");
        assert_eq!(err.code, DcErrorCode::InvalidPath);
    }
}

#[test]
fn concurrent_save_and_list_never_clobbers_completed_session_into_interrupted() {
    let (repo_dir, _repo) = init_test_repo();
    let store_dir = TempDir::new().expect("store dir");
    let store = MultiSessionStore::new(store_dir.path());

    let ids = ["sess-conc-1", "sess-conc-2", "sess-conc-3", "sess-conc-4"];
    for id in ids {
        let running = make_managed_session(
            id,
            repo_dir.path(),
            repo_dir.path(),
            ManagedSessionStatus::Running,
        );
        store.save_session(&running).expect("seed running");
    }

    let ws_root = repo_dir.path().to_path_buf();
    let dir_path = store_dir.path().to_path_buf();
    std::thread::scope(|scope| {
        for id in ids {
            let ws = ws_root.clone();
            let dir = dir_path.clone();
            scope.spawn(move || {
                let s = MultiSessionStore::new(&dir);
                for _ in 0..10 {
                    let completed =
                        make_managed_session(id, &ws, &ws, ManagedSessionStatus::Completed);
                    s.save_session(&completed).expect("save completed");
                }
            });
        }
    });

    let empty_active = HashSet::new();
    let summaries = store
        .list_sessions(repo_dir.path(), false, &empty_active)
        .expect("list after concurrent completions");
    assert_eq!(summaries.len(), ids.len());
    for id in ids {
        let item = summaries.iter().find(|s| s.id == id).expect("summary");
        assert_eq!(
            item.status,
            ManagedSessionStatus::Completed,
            "session {id} must remain Completed and never be clobbered to Interrupted"
        );
    }
}
