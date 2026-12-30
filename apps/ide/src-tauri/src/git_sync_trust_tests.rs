//! Restricted Mode and real-repository tests for the Prompt 033 Git IPC commands
//! (`git_push_preview`, `git_repo_context_summary`, `git_build_remote_web_url`,
//! `git_stash_show_patch`, `git_stash_push` with `keepIndex`).

use crate::commands::{BackendState, git_stash_push};
use crate::git_sync_commands::{
    git_abort_operation, git_build_remote_web_url, git_push_preview, git_repo_context_summary,
    git_reset_to_upstream, git_stash_show_patch,
};
use crate::trust::TestTrustDirGuard;
use dc_core::{DcErrorCode, trust_folder};
use dc_git::{GitOperationKind, PullRequestProvider};
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Same reasoning as in `git_revision_trust_tests.rs`: a fresh local backend keeps a remote
/// session registered by another test from routing these calls.
fn local_backend() -> BackendState {
    BackendState::default()
}

/// Repository with one commit, a bare `origin` (pushed, upstream set) and a GitHub remote URL.
fn init_repo(root: &Path) -> std::path::PathBuf {
    let work = root.join("work");
    let bare = root.join("origin.git");
    std::fs::create_dir_all(&work).expect("mkdir work");
    std::fs::create_dir_all(&bare).expect("mkdir bare");
    run_git(&bare, &["init", "-q", "--bare"]);
    run_git(&work, &["init", "-q", "-b", "main"]);
    run_git(&work, &["config", "user.email", "ipc-test@example.com"]);
    run_git(&work, &["config", "user.name", "IPC Test"]);
    run_git(&work, &["config", "commit.gpgsign", "false"]);
    run_git(&work, &["config", "core.autocrlf", "false"]);
    std::fs::write(work.join("a.txt"), "one\ntwo\n").expect("write");
    run_git(&work, &["add", "-A"]);
    run_git(&work, &["commit", "-q", "-m", "initial"]);
    run_git(
        &work,
        &["remote", "add", "origin", bare.to_str().expect("utf8")],
    );
    run_git(&work, &["push", "-q", "-u", "origin", "main"]);
    run_git(
        &work,
        &["remote", "add", "github", "git@github.com:octo/hello.git"],
    );
    work
}

#[tokio::test]
async fn sync_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let _backend = local_backend();
    let tmp = TempDir::new().expect("ws");
    let work = init_repo(tmp.path());
    let ws = work.to_string_lossy().into_owned();

    let preview = git_push_preview(ws.clone(), None, None, None)
        .await
        .expect_err("git_push_preview must fail in Restricted Mode");
    assert_eq!(preview.code, DcErrorCode::PermissionDenied);
    let summary = git_repo_context_summary(ws.clone())
        .await
        .expect_err("git_repo_context_summary must fail in Restricted Mode");
    assert_eq!(summary.code, DcErrorCode::PermissionDenied);
    let link = git_build_remote_web_url(ws.clone(), None, true, None, None, None)
        .await
        .expect_err("git_build_remote_web_url must fail in Restricted Mode");
    assert_eq!(link.code, DcErrorCode::PermissionDenied);
    let patch = git_stash_show_patch(ws.clone(), 0)
        .await
        .expect_err("git_stash_show_patch must fail in Restricted Mode");
    assert_eq!(patch.code, DcErrorCode::PermissionDenied);
    let abort = git_abort_operation(ws.clone())
        .await
        .expect_err("git_abort_operation must fail in Restricted Mode");
    assert_eq!(abort.code, DcErrorCode::PermissionDenied);
    let head = run_git(&work, &["rev-parse", "HEAD"]);
    let reset = git_reset_to_upstream(ws.clone(), head)
        .await
        .expect_err("git_reset_to_upstream must fail in Restricted Mode");
    assert_eq!(reset.code, DcErrorCode::PermissionDenied);
    let stash = git_stash_push(ws, None, None, Some(true))
        .await
        .expect_err("git_stash_push must fail in Restricted Mode");
    assert_eq!(stash.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn sync_commands_answer_for_a_trusted_repository() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let _backend = local_backend();
    let tmp = TempDir::new().expect("ws");
    let work = init_repo(tmp.path());
    trust_folder(trust_dir.path(), &work).expect("trust workspace");
    let ws = work.to_string_lossy().into_owned();

    std::fs::write(work.join("b.txt"), "b\n").expect("write");
    run_git(&work, &["add", "-A"]);
    run_git(&work, &["commit", "-q", "-m", "feat: outgoing"]);
    let preview = git_push_preview(ws.clone(), None, None, None)
        .await
        .expect("preview");
    assert_eq!(preview.remote.as_deref(), Some("origin"));
    assert!(preview.has_upstream);
    assert_eq!(preview.commits.len(), 1);
    assert_eq!(preview.commits[0].subject, "feat: outgoing");

    // Staged change survives `--keep-index`, the unstaged one goes to the stash.
    std::fs::write(work.join("a.txt"), "one\ntwo\nstaged\n").expect("write");
    run_git(&work, &["add", "a.txt"]);
    std::fs::write(work.join("b.txt"), "b\nunstaged\n").expect("write");
    git_stash_push(ws.clone(), Some("wip".into()), None, Some(true))
        .await
        .expect("stash with keepIndex");
    assert_eq!(
        run_git(&work, &["diff", "--cached", "--name-only"]),
        "a.txt"
    );
    let patch = git_stash_show_patch(ws.clone(), 0).await.expect("patch");
    assert!(patch.contains("+unstaged"), "{patch}");

    let summary = git_repo_context_summary(ws.clone()).await.expect("summary");
    assert!(summary.is_git_repo);
    assert_eq!(summary.stash_count, 1);
    assert_eq!(summary.remote_count, 2);
    // The upstream remote (`origin`) is a local path; the provider comes from `github`.
    assert_eq!(summary.hosting_provider, Some(PullRequestProvider::GitHub));
    assert!(summary.has_local_changes);

    let link = git_build_remote_web_url(
        ws.clone(),
        Some("a.txt".into()),
        false,
        Some(1),
        Some(2),
        Some(true),
    )
    .await
    .expect("link from the GitHub remote");
    assert_eq!(link.provider, PullRequestProvider::GitHub);
    assert_eq!(link.remote, "github");
    let head = run_git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(
        link.url,
        format!("https://github.com/octo/hello/blob/{head}/a.txt#L1-L2")
    );

    // A merge stopped without conflict entries is reported and aborted through IPC.
    run_git(&work, &["checkout", "-q", "-b", "side"]);
    std::fs::write(work.join("side.txt"), "side\n").expect("write");
    run_git(&work, &["add", "-A"]);
    run_git(&work, &["commit", "-q", "-m", "side"]);
    run_git(&work, &["checkout", "-q", "main"]);
    run_git(&work, &["merge", "--no-ff", "--no-commit", "side"]);
    let summary = git_repo_context_summary(ws.clone()).await.expect("summary");
    assert_eq!(summary.operation_in_progress, Some(GitOperationKind::Merge));
    let aborted = git_abort_operation(ws.clone()).await.expect("abort");
    assert_eq!(aborted, Some(GitOperationKind::Merge));
    let summary = git_repo_context_summary(ws.clone()).await.expect("summary");
    assert_eq!(summary.operation_in_progress, None);

    // Reset to the remote branch: the outgoing commit leaves the branch, the open changes are
    // in the stash (on top of the entry from above).
    let head = run_git(&work, &["rev-parse", "HEAD"]);
    std::fs::write(work.join("untracked.txt"), "keep me\n").expect("write");
    let reset = git_reset_to_upstream(ws.clone(), head.clone())
        .await
        .expect("reset to upstream");
    assert_eq!(reset.upstream, "origin/main");
    assert_eq!(reset.previous_head, head);
    assert!(reset.stashed);
    assert_eq!(
        run_git(&work, &["rev-parse", "HEAD"]),
        run_git(&work, &["rev-parse", "origin/main"])
    );
    let summary = git_repo_context_summary(ws).await.expect("summary");
    assert_eq!(summary.stash_count, 2);
    assert!(!summary.has_local_changes);
}
