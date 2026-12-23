use tempfile::TempDir;

use super::*;
use crate::GitRepo;

#[test]
fn parses_github_and_gitlab_json_payloads_accurately() {
    let gh_json = r#"[
      {
        "number": 42,
        "title": "feat: add tree-sitter folding",
        "author": { "login": "krocon" },
        "headRefName": "feat/folding",
        "baseRefName": "main",
        "state": "OPEN",
        "isDraft": false,
        "reviewDecision": "APPROVED",
        "comments": [{ "id": "c1" }, { "id": "c2" }],
        "statusCheckRollup": [{ "status": "COMPLETED", "conclusion": "SUCCESS" }],
        "url": "https://github.com/krocon/dev-commander/pull/42",
        "updatedAt": "2026-12-04T19:00:00Z"
      }
    ]"#;
    let gh_prs = parse_gh_pr_list_json(gh_json).expect("parse gh json");
    assert_eq!(gh_prs.len(), 1);
    assert_eq!(gh_prs[0].number, 42);
    assert_eq!(gh_prs[0].author, "krocon");
    assert_eq!(gh_prs[0].ci_status, CiCheckStatus::Passed);
    assert_eq!(gh_prs[0].comment_count, 2);
    assert_eq!(gh_prs[0].provider, PullRequestProvider::GitHub);

    let glab_json = r#"[
      {
        "iid": 7,
        "title": "fix: windows pty resize",
        "author": { "username": "alice" },
        "source_branch": "fix/pty",
        "target_branch": "main",
        "state": "opened",
        "draft": true,
        "merge_status": "can_be_merged",
        "user_notes_count": 3,
        "head_pipeline": { "status": "failed" },
        "web_url": "https://gitlab.example.com/group/repo/-/merge_requests/7",
        "updated_at": "2026-12-04T20:00:00Z"
      }
    ]"#;
    let glab_mrs = parse_glab_mr_list_json(glab_json).expect("parse glab json");
    assert_eq!(glab_mrs.len(), 1);
    assert_eq!(glab_mrs[0].number, 7);
    assert_eq!(glab_mrs[0].state, PullRequestState::Draft);
    assert_eq!(glab_mrs[0].ci_status, CiCheckStatus::Failed);
    assert_eq!(glab_mrs[0].provider, PullRequestProvider::GitLab);
}

#[test]
fn degrades_gracefully_for_offline_local_repo_and_provides_deterministic_mocks() {
    let dir = TempDir::new().expect("temp repo dir");
    let _repo = GitRepo::init(dir.path()).expect("git init");

    let prs = list_pull_requests(dir.path()).expect("graceful empty list");
    assert!(prs.is_empty());

    let mocks = mock_pull_requests();
    assert_eq!(mocks.len(), 2);
    assert_eq!(mocks[0].number, 128);
    assert_eq!(mocks[0].provider, PullRequestProvider::Mock);

    let details = mock_pull_request_details();
    assert_eq!(details.len(), 2);
    assert!(!details[0].comments.is_empty());
    assert!(!details[0].changed_files.is_empty());
}
