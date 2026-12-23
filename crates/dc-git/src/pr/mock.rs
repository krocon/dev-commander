//! Deterministic mock pull-request fixtures for unit tests only.

use super::models::{
    CiCheckStatus, PullRequestComment, PullRequestDetail, PullRequestProvider, PullRequestState,
    PullRequestSummary,
};

/// Deterministic mock pull-request summaries for unit tests only.
pub fn mock_pull_requests() -> Vec<PullRequestSummary> {
    mock_pull_request_details()
        .into_iter()
        .map(|detail| detail.summary)
        .collect()
}

/// Deterministic mock pull-request details for unit tests only.
pub fn mock_pull_request_details() -> Vec<PullRequestDetail> {
    vec![
        PullRequestDetail {
            summary: PullRequestSummary {
                number: 128,
                title: "feat(git): interactive rebase dialog and hunk staging".to_string(),
                author: "krocon".to_string(),
                source_branch: "feat/advanced-git".to_string(),
                target_branch: "main".to_string(),
                state: PullRequestState::Open,
                ci_status: CiCheckStatus::Passed,
                review_decision: "APPROVED".to_string(),
                comment_count: 2,
                url: "https://github.com/krocon/dev-commander/pull/128".to_string(),
                updated_at: "2026-12-04T21:15:00Z".to_string(),
                provider: PullRequestProvider::Mock,
            },
            body: "Adds hunk/line staging, changelists & shelf, interactive rebase with automatic recovery refs, and the integrated PR review panel.".to_string(),
            changed_files: vec![
                "crates/dc-git/src/advanced.rs".to_string(),
                "crates/dc-git/src/pr.rs".to_string(),
                "packages/git-browser/src/lib/git-browser.component.ts".to_string(),
            ],
            comments: vec![
                PullRequestComment {
                    id: "pr-128-c1".to_string(),
                    author: "reviewer-alice".to_string(),
                    body: "Great call creating `refs/dev-commander/rebase-backup/*` before running rebase.".to_string(),
                    created_at: "2026-12-04T20:40:00Z".to_string(),
                    file_path: Some("crates/dc-git/src/advanced.rs".to_string()),
                    line: Some(392),
                    resolved: true,
                },
                PullRequestComment {
                    id: "pr-128-c2".to_string(),
                    author: "reviewer-bob".to_string(),
                    body: "Verified selective unshelve preserves untouched files cleanly.".to_string(),
                    created_at: "2026-12-04T21:10:00Z".to_string(),
                    file_path: Some("crates/dc-git/src/advanced.rs".to_string()),
                    line: Some(315),
                    resolved: false,
                },
            ],
        },
        PullRequestDetail {
            summary: PullRequestSummary {
                number: 129,
                title: "feat(editor): .editorconfig inheritance and safe file move".to_string(),
                author: "marckronberg".to_string(),
                source_branch: "feat/refactoring-suite".to_string(),
                target_branch: "main".to_string(),
                state: PullRequestState::Draft,
                ci_status: CiCheckStatus::Pending,
                review_decision: "REVIEW_REQUIRED".to_string(),
                comment_count: 1,
                url: "https://github.com/krocon/dev-commander/pull/129".to_string(),
                updated_at: "2026-12-04T21:45:00Z".to_string(),
                provider: PullRequestProvider::Mock,
            },
            body: "Implements `.editorconfig` resolution up to `root = true` and atomic Safe Move with Local History backups.".to_string(),
            changed_files: vec![
                "crates/dc-core/src/editorconfig.rs".to_string(),
                "crates/dc-core/src/refactor.rs".to_string(),
            ],
            comments: vec![PullRequestComment {
                id: "pr-129-c1".to_string(),
                author: "reviewer-alice".to_string(),
                body: "Please verify nested `{ts,js}` glob matching against Windows paths too.".to_string(),
                created_at: "2026-12-04T21:42:00Z".to_string(),
                file_path: Some("crates/dc-core/src/editorconfig.rs".to_string()),
                line: Some(95),
                resolved: false,
            }],
        },
    ]
}
