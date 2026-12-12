//! Restricted Mode and real-repository tests for the Prompt 032 Git IPC commands
//! (`git_read_file_at_revision`, `git_diff_path_against_rev`).

use crate::commands::{BackendState, git_file_diff_pair};
use crate::git_commands::{git_diff_path_against_rev, git_read_file_at_revision};
use crate::trust::TestTrustDirGuard;
use dc_core::{DcErrorCode, trust_folder};
use dc_git::FileStatusKind;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn run_git(dir: &Path, args: &[&str]) {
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
}

/// Tests that simulate a remote session leave their connection registered as the process-wide
/// active one, and both commands route to the remote server while it is active. A fresh local
/// backend state makes these tests independent of the order the test binary runs them in. The
/// tests that switch to a remote session hold the same trust-directory lock, so the local state
/// stays active for as long as the caller keeps its `TestTrustDirGuard`.
fn local_backend() -> BackendState {
    BackendState::default()
}

fn init_repo(dir: &Path) {
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.email", "ipc-test@example.com"]);
    run_git(dir, &["config", "user.name", "IPC Test"]);
    run_git(dir, &["config", "commit.gpgsign", "false"]);
    run_git(dir, &["config", "core.autocrlf", "false"]);
    std::fs::create_dir_all(dir.join("site")).expect("mkdir site");
    std::fs::write(dir.join("site/index.html"), "<h1>v1</h1>\n").expect("write index");
    run_git(dir, &["add", "-A"]);
    run_git(dir, &["commit", "-m", "initial"]);
}

#[tokio::test]
async fn revision_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let _backend = local_backend();
    let untrusted_ws = TempDir::new().expect("untrusted_ws");
    init_repo(untrusted_ws.path());
    let ws = untrusted_ws.path().to_string_lossy().into_owned();

    let read_err = git_read_file_at_revision(
        ws.clone(),
        "HEAD".to_string(),
        "site/index.html".to_string(),
    )
    .await
    .expect_err("git_read_file_at_revision must fail in Restricted Mode");
    assert_eq!(read_err.code, DcErrorCode::PermissionDenied);

    let diff_err = git_diff_path_against_rev(ws, "HEAD".to_string(), None, Some(true))
        .await
        .expect_err("git_diff_path_against_rev must fail in Restricted Mode");
    assert_eq!(diff_err.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn revision_commands_read_a_trusted_repository() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let _backend = local_backend();
    let ws_dir = TempDir::new().expect("ws");
    init_repo(ws_dir.path());
    trust_folder(trust_dir.path(), ws_dir.path()).expect("trust workspace");
    let ws = ws_dir.path().to_string_lossy().into_owned();

    std::fs::write(ws_dir.path().join("site/index.html"), "<h1>local</h1>\n").expect("edit");
    std::fs::write(ws_dir.path().join("site/new.txt"), "new\n").expect("untracked");

    let head = git_read_file_at_revision(
        ws.clone(),
        "HEAD".to_string(),
        "site/index.html".to_string(),
    )
    .await
    .expect("read HEAD revision");
    assert_eq!(head.content, "<h1>v1</h1>\n");
    assert!(!head.is_binary);
    assert!(!head.resolved_short_hash.is_empty());

    // `includeUntracked` is optional on the wire and defaults to false.
    let tracked = git_diff_path_against_rev(
        ws.clone(),
        "HEAD".to_string(),
        Some("site".to_string()),
        None,
    )
    .await
    .expect("diff without untracked");
    assert_eq!(tracked.len(), 1);
    assert_eq!(tracked[0].path, "site/index.html");
    assert_eq!(tracked[0].status, FileStatusKind::Modified);

    let all = git_diff_path_against_rev(ws, "HEAD".to_string(), None, Some(true))
        .await
        .expect("diff with untracked");
    let paths: Vec<&str> = all.iter().map(|entry| entry.path.as_str()).collect();
    assert_eq!(paths, vec!["site/index.html", "site/new.txt"]);
    assert_eq!(all[1].status, FileStatusKind::Untracked);
}

/// Review round 1 (W1): the project is a folder below the repository top level and a file of the
/// same name exists at the top level. The comparison must show the project's file on the left.
#[tokio::test]
async fn compare_with_local_reads_the_revision_relative_to_a_project_below_the_toplevel() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let _backend = local_backend();
    let repo_dir = TempDir::new().expect("repo");
    init_repo(repo_dir.path());
    std::fs::write(repo_dir.path().join("index.html"), "<h1>top level</h1>\n").expect("top");
    run_git(repo_dir.path(), &["add", "-A"]);
    run_git(
        repo_dir.path(),
        &["commit", "-m", "top level file of the same name"],
    );
    let project = repo_dir.path().join("site");
    trust_folder(trust_dir.path(), &project).expect("trust project folder");
    std::fs::write(project.join("index.html"), "<h1>local</h1>\n").expect("edit");
    let project_str = project.to_string_lossy().into_owned();

    let pair = git_file_diff_pair(
        project_str.clone(),
        "index.html".to_string(),
        Some("HEAD".to_string()),
        None,
        Some(true),
    )
    .await
    .expect("compare with local");
    assert_eq!(pair.left_content, "<h1>v1</h1>\n");
    assert_eq!(pair.right_content, "<h1>local</h1>\n");

    // An unknown revision is reported, not shown as an empty left side.
    let unknown = git_file_diff_pair(
        project_str,
        "index.html".to_string(),
        Some("no-such-branch".to_string()),
        None,
        Some(true),
    )
    .await
    .expect_err("unknown revision must fail");
    assert_eq!(unknown.code, DcErrorCode::NotFound);
}
