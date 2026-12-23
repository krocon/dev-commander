use std::fs;
use std::process::Command;

use dc_core::DcErrorCode;
use tempfile::TempDir;

use super::helpers::{run_git_capture, run_git_with_stdin};
use super::*;
use crate::GitRepo;

fn init_test_repo() -> (TempDir, GitRepo) {
    let dir = TempDir::new().expect("create repo tempdir");
    let repo = GitRepo::init(dir.path()).expect("git init");
    for (key, val) in [
        ("user.name", "Dev Commander Test"),
        ("user.email", "test@dev-commander.local"),
        ("commit.gpgsign", "false"),
        // Git for Windows defaults to `core.autocrlf=true`, which rewrites LF to CRLF on checkout.
        ("core.autocrlf", "false"),
    ] {
        let status = Command::new("git")
            .args(["config", key, val])
            .current_dir(dir.path())
            .status()
            .expect("git config");
        assert!(status.success());
    }
    let _ = Command::new("git")
        .args(["symbolic-ref", "HEAD", "refs/heads/main"])
        .current_dir(dir.path())
        .status();
    (dir, repo)
}

#[test]
fn stages_and_unstages_individual_hunks_and_selected_lines() {
    let (dir, repo) = init_test_repo();
    let file = dir.path().join("demo.txt");
    fs::write(&file, "line1\nline2\nline3\nline4\nline5\n").expect("write base");
    repo.stage_file("demo.txt").expect("stage base");
    repo.commit("chore: base file", false).expect("commit base");

    // Modify line2 and add line6.
    fs::write(&file, "line1\nline2-mod\nline3\nline4\nline5\nline6-new\n").expect("write modified");

    let diff_out = run_git_capture(dir.path(), &["diff", "-U1", "demo.txt"]).expect("git diff");
    let hunks = parse_unified_diff_hunks(&diff_out);
    assert_eq!(hunks.len(), 2, "expected 2 separate hunks");

    // Stage ONLY the first hunk (line2 modification).
    let first_patch = build_hunk_patch(&hunks[0]).expect("build first hunk patch");
    stage_hunk_patch(dir.path(), &first_patch).expect("stage first hunk");

    let staged_diff =
        run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("staged diff");
    assert!(staged_diff.contains("+line2-mod"));
    assert!(!staged_diff.contains("+line6-new"));

    // Unstage the first hunk cleanly.
    unstage_hunk_patch(dir.path(), &first_patch).expect("unstage first hunk");
    let staged_after =
        run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("staged after");
    assert!(staged_after.trim().is_empty());

    // Line-subset staging inside a multi-addition hunk.
    fs::write(&file, "line1\nextraA\nextraB\nline2\nline3\nline4\nline5\n")
        .expect("write multi-add");
    let add_diff = run_git_capture(dir.path(), &["diff", "-U1", "demo.txt"]).expect("add diff");
    let mut add_hunk = parse_unified_diff_hunks(&add_diff)
        .into_iter()
        .next()
        .expect("one hunk");
    let extra_a_idx = add_hunk
        .lines
        .iter()
        .position(|l| l == "+extraA")
        .expect("extraA index");
    add_hunk.selected_line_indices = Some(vec![extra_a_idx]);

    let partial_patch = build_hunk_patch(&add_hunk).expect("build partial line patch");
    stage_hunk_patch(dir.path(), &partial_patch).expect("stage single line");
    let partial_staged =
        run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("partial staged");
    assert!(partial_staged.contains("+extraA"));
    assert!(!partial_staged.contains("+extraB"));
}

#[test]
fn manages_changelists_and_shelve_selective_unshelve_lifecycle() {
    let (dir, repo) = init_test_repo();
    let storage = TempDir::new().expect("storage tempdir");

    fs::write(dir.path().join("a.rs"), "pub fn a() -> i32 { 1 }\n").expect("write a");
    fs::write(dir.path().join("b.rs"), "pub fn b() -> i32 { 1 }\n").expect("write b");
    repo.stage_file("a.rs").expect("stage a");
    repo.stage_file("b.rs").expect("stage b");
    repo.commit("feat: init a and b", false).expect("commit");

    // Changelist creation, assignment, persistence, and deletion.
    let mut state = load_changelist_state(storage.path()).expect("load default state");
    let debug_cl =
        create_changelist(&mut state, "Do Not Commit", "local logging").expect("create cl");
    assign_files_to_changelist(&mut state, &debug_cl.id, &["b.rs".to_string()])
        .expect("assign b.rs");
    save_changelist_state(storage.path(), &state).expect("save state");

    let reloaded = load_changelist_state(storage.path()).expect("reload state");
    assert_eq!(reloaded.changelists.len(), 2);
    assert_eq!(reloaded.changelists[1].files, vec!["b.rs"]);

    // Modify both files, shelve with revert, then selectively unshelve only `a.rs` keeping shelf.
    fs::write(dir.path().join("a.rs"), "pub fn a() -> i32 { 2 }\n").expect("mod a");
    fs::write(dir.path().join("b.rs"), "pub fn b() -> i32 { 2 }\n").expect("mod b");

    let shelved = shelve_changes(
        dir.path(),
        storage.path(),
        "WIP experiment",
        &["a.rs".to_string(), "b.rs".to_string()],
        true,
    )
    .expect("shelve changes");
    assert_eq!(shelved.files, vec!["a.rs", "b.rs"]);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.rs")).expect("read reverted a"),
        "pub fn a() -> i32 { 1 }\n"
    );

    let raw_patch = read_shelved_patch(storage.path(), &shelved.id).expect("read shelf");
    assert!(raw_patch.contains("a.rs"));
    assert!(raw_patch.contains("b.rs"));

    // Apply only `a.rs` while keeping patch on shelf.
    unshelve_patch(
        dir.path(),
        storage.path(),
        &shelved.id,
        Some(&["a.rs".to_string()]),
        true,
    )
    .expect("selective unshelve");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.rs")).expect("read unshelved a"),
        "pub fn a() -> i32 { 2 }\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("b.rs")).expect("read still reverted b"),
        "pub fn b() -> i32 { 1 }\n"
    );
    assert_eq!(
        load_changelist_state(storage.path())
            .expect("shelf still present")
            .shelf
            .len(),
        1
    );

    // Apply `b.rs` and drop from shelf.
    unshelve_patch(
        dir.path(),
        storage.path(),
        &shelved.id,
        Some(&["b.rs".to_string()]),
        false,
    )
    .expect("unshelve b and delete");
    assert_eq!(
        fs::read_to_string(dir.path().join("b.rs")).expect("read unshelved b"),
        "pub fn b() -> i32 { 2 }\n"
    );
    assert!(
        load_changelist_state(storage.path())
            .expect("shelf emptied")
            .shelf
            .is_empty()
    );
}

#[test]
fn validates_and_executes_interactive_rebase_with_recovery_ref() {
    let (dir, repo) = init_test_repo();

    fs::write(dir.path().join("f1.txt"), "base\n").expect("write f1");
    repo.stage_file("f1.txt").expect("stage f1");
    let base_hash = repo.commit("chore: base", false).expect("commit base");

    fs::write(dir.path().join("f2.txt"), "second\n").expect("write f2");
    repo.stage_file("f2.txt").expect("stage f2");
    let c1 = repo
        .commit("feat: first feature", false)
        .expect("commit c1");

    fs::write(dir.path().join("f3.txt"), "fixup\n").expect("write f3");
    repo.stage_file("f3.txt").expect("stage f3");
    let c2 = repo.commit("fix: typo fixup", false).expect("commit c2");

    fs::write(dir.path().join("f4.txt"), "dropme\n").expect("write f4");
    repo.stage_file("f4.txt").expect("stage f4");
    let c3 = repo.commit("chore: temp debug", false).expect("commit c3");

    // Invalid plan: first commit cannot be Fixup.
    let invalid = vec![RebasePlanItem {
        hash: c1.clone(),
        action: RebaseTodoAction::Fixup,
        subject: "invalid".to_string(),
        new_message: None,
    }];
    assert_eq!(
        validate_rebase_plan(&invalid)
            .expect_err("reject leading fixup")
            .code,
        DcErrorCode::InvalidInput
    );

    // Valid plan: reword c1, fixup c2 into c1, drop c3.
    let plan = vec![
        RebasePlanItem {
            hash: c1.clone(),
            action: RebaseTodoAction::Reword,
            subject: "feat: first feature".to_string(),
            new_message: Some("feat(core): polished feature".to_string()),
        },
        RebasePlanItem {
            hash: c2.clone(),
            action: RebaseTodoAction::Fixup,
            subject: "fix: typo fixup".to_string(),
            new_message: None,
        },
        RebasePlanItem {
            hash: c3.clone(),
            action: RebaseTodoAction::Drop,
            subject: "chore: temp debug".to_string(),
            new_message: None,
        },
    ];

    let todo = format_rebase_todo(&plan).expect("format todo");
    assert!(todo.contains(&format!("reword {c1}")));
    assert!(todo.contains(&format!("fixup {c2}")));
    assert!(todo.contains(&format!("drop {c3}")));

    let res = execute_interactive_rebase(dir.path(), &base_hash, &plan)
        .expect("execute interactive rebase");
    assert!(res.completed);
    assert!(!res.has_conflicts);
    assert_eq!(res.recovery_commit, c3);
    assert!(
        res.recovery_ref
            .starts_with("refs/dev-commander/rebase-backup/")
    );

    // Verify recovery ref actually points to the pre-rebase HEAD commit.
    let resolved_recovery = run_git_capture(dir.path(), &["rev-parse", &res.recovery_ref])
        .expect("resolve recovery ref");
    assert_eq!(resolved_recovery.trim(), c3);

    // Verify resulting commit history: base + 1 combined reworded commit, and f4.txt dropped!
    let subjects = run_git_capture(dir.path(), &["log", "--pretty=format:%s"]).expect("log");
    let lines: Vec<&str> = subjects.lines().collect();
    assert_eq!(lines, vec!["feat(core): polished feature", "chore: base"]);
    assert!(dir.path().join("f2.txt").exists());
    assert!(dir.path().join("f3.txt").exists());
    assert!(!dir.path().join("f4.txt").exists());
}

#[test]
fn suggests_conventional_scopes_ranked_by_frequency() {
    let paths = vec![
        "crates/dc-git/src/advanced.rs".to_string(),
        "crates/dc-git/src/pr.rs".to_string(),
        "packages/git-browser/src/lib/pr-panel.ts".to_string(),
        "docs/architecture.md".to_string(),
        ".github/workflows/ci.yml".to_string(),
    ];
    let scopes = suggest_conventional_scopes(&paths);
    assert_eq!(scopes[0], "dc-git");
    assert!(scopes.contains(&"git-browser".to_string()));
    assert!(scopes.contains(&"docs".to_string()));
    assert!(scopes.contains(&"ci".to_string()));
}

#[test]
fn run_git_with_stdin_handles_large_256kb_payload_without_pipe_deadlock() {
    let dir = TempDir::new().expect("temp repo");
    run_git_capture(dir.path(), &["init"]).expect("git init");
    // 300 KB payload > typical 64 KB OS pipe buffer; `git hash-object --stdin` reads all stdin
    // and outputs a hash to stdout.
    let large_payload = "line of content for pipe deadlock test\n".repeat(8_000);
    assert!(large_payload.len() > 256 * 1024);
    let hash = run_git_with_stdin(dir.path(), &["hash-object", "--stdin"], &large_payload)
        .expect("hash-object must not deadlock");
    assert_eq!(hash.trim().len(), 40);
}
