//! Git-Browser & VCS Hosting part of the IPC contract export (`export_ipc_types`).

use super::TypeCollector;

pub(super) fn register_types(c: &mut TypeCollector) {
    c.register::<dc_git::GitStatusSummary>();
    c.register::<dc_git::RollbackResult>();
    c.register::<dc_git::FileAtRevisionResult>();
    c.register::<dc_git::ChangedFileEntry>();
    c.register::<dc_git::PushPreview>();
    c.register::<dc_git::UpstreamResetResult>();
    c.register::<dc_git::GitRepoContextSummary>();
    c.register::<dc_git::RemoteWebLink>();
    c.register::<dc_git::CloneOptions>();
    c.register::<dc_git::CloneProgressEvent>();
    c.register::<dc_git::CloneTargetValidation>();
    c.register::<dc_git::CloneFailureKind>();
    c.register::<dc_git::VcsHostingProvider>();
    c.register::<dc_git::VcsAuthSource>();
    c.register::<dc_git::VcsAccountState>();
    c.register::<dc_git::VcsAccount>();
    c.register::<dc_git::RemoteRepositorySummary>();
    c.register::<dc_git::RemoteRepositoryPage>();
    c.register::<dc_git::HostingFailureKind>();
    c.register::<dc_git::HostingPullRequestContext>();
    c.register::<dc_git::HostingCreatePullRequestRequest>();
    c.register::<dc_git::HostingCreatedPullRequest>();
    c.register::<dc_git::GitOperationKind>();
    c.register::<dc_git::CommitGraphRow>();
    c.register::<dc_git::BranchRef>();
    c.register::<dc_git::WorktreeInfo>();
    c.register::<dc_git::CreateGistRequest>();
    c.register::<dc_git::CreateGistResult>();
    c.register::<dc_git::PullRequestProvider>();
    c.register::<dc_git::CreatePullRequestRequest>();
    c.register::<dc_git::CreatePullRequestResult>();
}

pub(super) fn hosting_fixtures() -> Result<serde_json::Value, String> {
    let account = dc_git::VcsAccount {
        id: "github:github.com:octocat".to_string(),
        provider: dc_git::VcsHostingProvider::GitHub,
        host: "github.com".to_string(),
        api_base_url: "https://api.github.com".to_string(),
        username: "octocat".to_string(),
        display_name: Some("The Octocat".to_string()),
        auth_source: dc_git::VcsAuthSource::Token,
        state: dc_git::VcsAccountState::Ok,
    };
    let page = dc_git::RemoteRepositoryPage {
        items: vec![dc_git::RemoteRepositorySummary {
            id: "1001".to_string(),
            account_id: account.id.clone(),
            full_name: "octocat/dev-commander".to_string(),
            name: "dev-commander".to_string(),
            owner: "octocat".to_string(),
            description: Some("Cross-platform IDE".to_string()),
            clone_url_https: Some("https://github.com/octocat/dev-commander.git".to_string()),
            clone_url_ssh: Some("git@github.com:octocat/dev-commander.git".to_string()),
            default_branch: Some("main".to_string()),
            is_private: true,
            is_fork: false,
            is_archived: false,
            updated_at: Some("2026-12-19T12:00:00Z".to_string()),
        }],
        next_cursor: Some("2".to_string()),
        rate_limit_reset_at: None,
    };
    let pr_context = dc_git::HostingPullRequestContext {
        remote_name: "origin".to_string(),
        provider: dc_git::VcsHostingProvider::GitHub,
        host: "github.com".to_string(),
        repository_path: "octocat/dev-commander".to_string(),
        repo_web_url: "https://github.com/octocat/dev-commander".to_string(),
        accounts: vec![account.clone()],
        current_branch: Some("feat/in-ide-pr".to_string()),
        upstream_branch: Some("feat/in-ide-pr".to_string()),
        default_base_branch: Some("main".to_string()),
        candidate_branches: vec!["feat/in-ide-pr".to_string(), "main".to_string()],
        suggested_title: Some("feat: add in-IDE PR creation".to_string()),
    };
    let created_pr = dc_git::HostingCreatedPullRequest {
        provider: dc_git::VcsHostingProvider::GitHub,
        number: 42,
        title: "feat: add in-IDE PR creation".to_string(),
        url: "https://github.com/octocat/dev-commander/pull/42".to_string(),
        head_branch: "feat/in-ide-pr".to_string(),
        base_branch: "main".to_string(),
        draft: false,
        repository_path: "octocat/dev-commander".to_string(),
    };
    serde_json::to_value(serde_json::json!({
        "account": account,
        "repoPage": page,
        "prContext": pr_context,
        "createdPr": created_pr,
    }))
    .map_err(|err| format!("failed to serialize git hosting fixtures: {err}"))
}
