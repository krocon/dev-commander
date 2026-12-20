//! In-IDE Pull Request / Merge Request creation over GitHub, GitHub Enterprise & GitLab REST APIs.
//!
//! Security properties:
//! - Zero tokens in any IPC DTO (`HostingPullRequestContext`, `HostingCreatePullRequestRequest`,
//!   `HostingCreatedPullRequest`).
//! - Repository coordinates (`owner/repo` or GitLab nested `group/sub/project`) are derived strictly
//!   from the trusted local repository's configured Git remotes and matched against the selected
//!   `VcsAccount`'s normalized host.
//! - Returned `html_url` / `web_url` values are validated against the account's host and allowed
//!   scheme before being returned to the UI.

use std::collections::BTreeSet;
use std::path::Path;

use dc_core::{DcError, DcErrorCode, DcResult, SecretStore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

use crate::hosting_links::{encode_path_segment, parse_remote_url};
use crate::models::BranchKind;
use crate::pr::PullRequestProvider;
use crate::repo::GitRepo;

use super::accounts::{
    account_state_from_error, record_account_state, resolve_account_and_token_for_api,
};
use super::cli_discovery::CliRunner;
use super::http_client::HostingApi;
use super::models::{
    HostingFailureKind, MAX_API_FULL_NAME_LEN, MAX_API_SHORT_TEXT_LEN, VcsAccount, VcsAccountState,
    VcsHostingProvider, bare_hostname, format_normalized_host_port, sanitize_api_web_url,
    truncate_clean,
};

const MAX_PR_TITLE_LEN: usize = 500;
const MAX_PR_DESCRIPTION_LEN: usize = 65_536;
const MAX_BRANCH_NAME_LEN: usize = 256;

/// Resolved hosting context for creating a PR/MR from a local Git repository.
///
/// SECURITY: Contains only non-secret metadata; never holds tokens or credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HostingPullRequestContext {
    pub remote_name: String,
    pub provider: VcsHostingProvider,
    pub host: String,
    /// `owner/repo` on GitHub/GHES, or `group/[subgroup/]project` on GitLab.
    pub repository_path: String,
    /// Normalized browser URL of the repository (e.g. `https://github.com/owner/repo`).
    pub repo_web_url: String,
    /// Matched saved hosting accounts (sorted with healthy `Ok` accounts first).
    pub accounts: Vec<VcsAccount>,
    /// Currently checked-out local branch (`None` when detached or unborn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub current_branch: Option<String>,
    /// Upstream branch name on `remote_name`, if configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub upstream_branch: Option<String>,
    /// Best default base/target branch (remote `HEAD`, else `main`/`master`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub default_base_branch: Option<String>,
    /// Candidate branch names available for head/base selectors.
    pub candidate_branches: Vec<String>,
    /// Optional suggested PR/MR title derived from the latest commit subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub suggested_title: Option<String>,
}

/// Request payload sent across IPC to create a Pull Request / Merge Request via a connected account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HostingCreatePullRequestRequest {
    pub repo_path: String,
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub remote_name: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub head_branch: String,
    pub base_branch: String,
    #[serde(default)]
    pub draft: bool,
}

/// Outcome returned after successfully creating a Pull Request / Merge Request.
///
/// SECURITY: Contains zero secret/token fields; `url` is validated against the account's host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HostingCreatedPullRequest {
    pub provider: VcsHostingProvider,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head_branch: String,
    pub base_branch: String,
    pub draft: bool,
    pub repository_path: String,
}

/// Pure REST API request parameters passed to [`HostingApi::create_pull_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostingPullRequestApiParams {
    pub repository_path: String,
    pub title: String,
    pub description: String,
    pub head_branch: String,
    pub base_branch: String,
    pub draft: bool,
}

/// One `(account, repository_path, repo_web_url)` match for a Git remote URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedRemoteAccount {
    pub account: VcsAccount,
    pub repository_path: String,
    pub repo_web_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubCreatedPrResponse {
    number: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
}

#[derive(Debug, Deserialize)]
struct GitlabCreatedMrResponse {
    #[serde(default)]
    iid: Option<u64>,
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    draft: Option<bool>,
    #[serde(default)]
    work_in_progress: Option<bool>,
}

/// Extracts optional self-hosted server base path segments from an account's `api_base_url`
/// (e.g. `https://git.corp.example/gitlab/api/v4` -> `["gitlab"]`).
fn account_base_path_segments(account: &VcsAccount) -> Vec<String> {
    let Ok(parsed) = Url::parse(&account.api_base_url) else {
        return Vec::new();
    };
    let mut path = parsed.path().trim_end_matches('/');
    match account.provider {
        VcsHostingProvider::GitHub => return Vec::new(),
        VcsHostingProvider::GitHubEnterprise => {
            path = path.strip_suffix("/api/v3").unwrap_or(path);
        }
        VcsHostingProvider::GitLab => {
            path = path.strip_suffix("/api/v4").unwrap_or(path);
        }
    }
    path.trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Derives the normalized browser base URL (`scheme://host[:port][base_path]`) for an account.
pub fn account_web_base_url(account: &VcsAccount) -> String {
    if account.provider == VcsHostingProvider::GitHub {
        return "https://github.com".to_string();
    }
    let scheme = if account.api_base_url.starts_with("http://") {
        "http"
    } else {
        "https"
    };
    let base_segs = account_base_path_segments(account);
    if base_segs.is_empty() {
        format!("{scheme}://{}", account.host)
    } else {
        let encoded_base = base_segs
            .iter()
            .map(|s| encode_path_segment(s))
            .collect::<Vec<_>>()
            .join("/");
        format!("{scheme}://{}/{encoded_base}", account.host)
    }
}

/// Normalizes a remote URL's host+port for strict matching against `VcsAccount.host`.
/// Returns `(normalized_host, is_http_scheme)`.
fn normalized_remote_host(remote_url: &str, parsed_host: &str) -> (String, bool) {
    let trimmed = remote_url.trim();
    if let Ok(url) = Url::parse(trimmed) {
        let scheme = url.scheme().to_ascii_lowercase();
        if scheme == "http" || scheme == "https" {
            let host = format_normalized_host_port(&url)
                .unwrap_or_else(|| parsed_host.to_ascii_lowercase());
            return (host, true);
        }
    }
    (parsed_host.to_ascii_lowercase(), false)
}

/// Matches a Git remote URL against saved [`VcsAccount`]s by normalized host and provider path shape.
///
/// - For HTTP(S) remotes: requires exact normalized `host[:port]` match (default ports `:443`/`:80`
///   stripped), preventing port confusion on self-hosted or loopback servers.
/// - For SSH/SCP remotes: matches bare hostname (preferring accounts without an explicit HTTP port).
/// - GitHub / GitHub Enterprise require exactly 2 path segments (`owner/repo`) after any account
///   base path; GitLab requires at least 2 segments (supporting nested subgroups).
pub fn match_remote_url_to_accounts(
    remote_url: &str,
    accounts: &[VcsAccount],
) -> Vec<MatchedRemoteAccount> {
    let Ok(parsed) = parse_remote_url(remote_url) else {
        return Vec::new();
    };
    let (remote_host, is_http) = normalized_remote_host(remote_url, &parsed.host);
    let remote_bare = bare_hostname(&remote_host);

    let mut matches: Vec<(u8, MatchedRemoteAccount)> = Vec::new();
    for account in accounts {
        let acc_host = account.host.to_ascii_lowercase();
        let host_rank = if is_http {
            if remote_host == acc_host {
                Some(0)
            } else {
                None
            }
        } else if remote_host == acc_host {
            Some(0)
        } else if bare_hostname(&acc_host) == remote_bare {
            Some(1)
        } else {
            None
        };
        let Some(host_rank) = host_rank else {
            continue;
        };

        let base_segs = account_base_path_segments(account);
        let repo_segs: &[String] = if !base_segs.is_empty()
            && parsed.segments.len() > base_segs.len()
            && parsed
                .segments
                .iter()
                .zip(base_segs.iter())
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            &parsed.segments[base_segs.len()..]
        } else {
            &parsed.segments[..]
        };

        let valid_path = match account.provider {
            VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                repo_segs.len() == 2
            }
            VcsHostingProvider::GitLab => repo_segs.len() >= 2,
        };
        if !valid_path {
            continue;
        }

        let repository_path = repo_segs.join("/");
        let encoded_repo_path = repo_segs
            .iter()
            .map(|s| encode_path_segment(s))
            .collect::<Vec<_>>()
            .join("/");
        let repo_web_url = format!("{}/{encoded_repo_path}", account_web_base_url(account));
        let health_rank: u8 = if account.state == VcsAccountState::Ok {
            0
        } else {
            2
        };
        matches.push((
            host_rank + health_rank,
            MatchedRemoteAccount {
                account: account.clone(),
                repository_path,
                repo_web_url,
            },
        ));
    }

    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, m)| m).collect()
}

/// Detects a [`PullRequestProvider`] for `repo` by matching its configured remotes against saved
/// hosting accounts. Used as a fallback when a custom GHES or self-hosted GitLab hostname does not
/// contain `"github"` or `"gitlab"`.
pub fn detect_hosting_provider_from_accounts(
    repo: &GitRepo,
    accounts: &[VcsAccount],
) -> Option<PullRequestProvider> {
    if accounts.is_empty() {
        return None;
    }
    let ordered_remotes = repo.ordered_remotes_and_upstream().ok()?.remotes;
    for (_, url) in ordered_remotes {
        if let Some(first) = match_remote_url_to_accounts(&url, accounts)
            .into_iter()
            .next()
        {
            return Some(match first.account.provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    PullRequestProvider::GitHub
                }
                VcsHostingProvider::GitLab => PullRequestProvider::GitLab,
            });
        }
    }
    None
}

/// Inspects a local repository's remotes and branches to prepare an In-IDE PR/MR creation context.
/// Returns `Ok(None)` when no configured remote matches any saved hosting account.
pub fn prepare_pull_request_context(
    repo: &GitRepo,
    accounts: &[VcsAccount],
) -> DcResult<Option<HostingPullRequestContext>> {
    if accounts.is_empty() {
        return Ok(None);
    }
    let snapshot = repo.ordered_remotes_and_upstream()?;
    let current_branch = snapshot.current_branch;
    let upstream = snapshot.upstream;
    let ordered_remotes = snapshot.remotes;
    let matched = ordered_remotes.into_iter().find_map(|(remote_name, url)| {
        let hits = match_remote_url_to_accounts(&url, accounts);
        (!hits.is_empty()).then_some((remote_name, hits))
    });
    let Some((remote_name, hits)) = matched else {
        return Ok(None);
    };

    let primary = &hits[0];
    let provider = primary.account.provider;
    let host = primary.account.host.clone();
    let repository_path = primary.repository_path.clone();
    let repo_web_url = primary.repo_web_url.clone();
    let matched_accounts: Vec<VcsAccount> = hits
        .into_iter()
        .filter(|h| h.account.provider == provider && h.account.host == host)
        .map(|h| h.account)
        .collect();

    let upstream_branch = upstream
        .filter(|(rem, _)| *rem == remote_name)
        .map(|(_, br)| br);

    let refs = repo.list_branches_and_tags().unwrap_or_default();
    let remote_prefix = format!("refs/remotes/{remote_name}/");
    let mut candidate_set = BTreeSet::new();
    let mut remote_branches = BTreeSet::new();
    for r in &refs {
        match r.kind {
            BranchKind::Remote => {
                if let Some(name) = r.full_ref.strip_prefix(&remote_prefix)
                    && name != "HEAD"
                    && !name.is_empty()
                {
                    remote_branches.insert(name.to_string());
                    candidate_set.insert(name.to_string());
                }
            }
            BranchKind::Local => {
                if !r.name.is_empty() {
                    candidate_set.insert(r.name.clone());
                }
            }
            BranchKind::Tag => {}
        }
    }
    if let Some(ref cur) = current_branch {
        candidate_set.insert(cur.clone());
    }
    if let Some(ref up) = upstream_branch {
        candidate_set.insert(up.clone());
    }

    let remote_head = repo.remote_default_branch(&remote_name).ok().flatten();
    let default_base_branch = remote_head
        .or_else(|| {
            ["main", "master", "develop"]
                .iter()
                .find(|name| remote_branches.contains(**name) || candidate_set.contains(**name))
                .map(|s| (*s).to_string())
        })
        .or_else(|| {
            candidate_set
                .iter()
                .find(|name| Some(name.as_str()) != current_branch.as_deref())
                .cloned()
        })
        .or_else(|| candidate_set.iter().next().cloned());

    let suggested_title = if current_branch.as_deref() != default_base_branch.as_deref() {
        repo.head_commit_subject().ok().flatten()
    } else {
        None
    };

    Ok(Some(HostingPullRequestContext {
        remote_name,
        provider,
        host,
        repository_path,
        repo_web_url,
        accounts: matched_accounts,
        current_branch,
        upstream_branch,
        default_base_branch,
        candidate_branches: candidate_set.into_iter().collect(),
        suggested_title,
    }))
}

/// Validates PR/MR creation input fields before touching credentials or the network.
pub fn validate_pr_create_request(req: &HostingCreatePullRequestRequest) -> DcResult<()> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err(HostingFailureKind::ValidationFailed
            .to_error("Enter a title for the pull request", None));
    }
    if title.chars().count() > MAX_PR_TITLE_LEN || title.chars().any(char::is_control) {
        return Err(HostingFailureKind::ValidationFailed.to_error(
            "Title contains control characters or exceeds the maximum length",
            None,
        ));
    }
    if req.description.chars().count() > MAX_PR_DESCRIPTION_LEN {
        return Err(HostingFailureKind::ValidationFailed
            .to_error("Description exceeds the maximum allowed length", None));
    }
    let head = req.head_branch.trim();
    let base = req.base_branch.trim();
    for (label, value) in [("Head branch", head), ("Base branch", base)] {
        if value.is_empty()
            || value.len() > MAX_BRANCH_NAME_LEN
            || value.starts_with('-')
            || value.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(HostingFailureKind::ValidationFailed
                .to_error(&format!("{label} is empty or invalid"), None));
        }
    }
    if head == base {
        return Err(HostingFailureKind::ValidationFailed
            .to_error("Head branch and base branch must be different", None));
    }
    Ok(())
}

/// Resolves the target `repository_path` (`owner/repo` or GitLab nested project path) from `repo`'s
/// configured remotes, verifying that the remote strictly matches `account`.
pub fn resolve_pr_target_for_account(
    repo: &GitRepo,
    account: &VcsAccount,
    requested_remote: Option<&str>,
) -> DcResult<(String, String)> {
    let ordered_remotes = repo.ordered_remotes_and_upstream()?.remotes;
    let requested = requested_remote.map(str::trim).filter(|s| !s.is_empty());
    let single_slice = std::slice::from_ref(account);

    for (name, url) in ordered_remotes {
        if let Some(wanted) = requested
            && name != wanted
        {
            continue;
        }
        if let Some(hit) = match_remote_url_to_accounts(&url, single_slice)
            .into_iter()
            .next()
        {
            return Ok((name, hit.repository_path));
        }
    }

    Err(DcError::new(
        DcErrorCode::InvalidInput,
        format!(
            "No repository remote matches hosting account {} ({})",
            account.username, account.host
        ),
    ))
}

/// Builds `POST {api_base_url}/repos/{owner}/{repo}/pulls` for GitHub & GitHub Enterprise.
pub fn build_github_create_pr_url(api_base_url: &str, repository_path: &str) -> DcResult<String> {
    let mut parts = repository_path.split('/').filter(|s| !s.is_empty());
    let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(HostingFailureKind::ValidationFailed
            .to_error("GitHub repository path must have the form owner/repo", None));
    };
    Ok(format!(
        "{}/repos/{}/{}/pulls",
        api_base_url.trim_end_matches('/'),
        encode_path_segment(owner),
        encode_path_segment(repo),
    ))
}

/// Builds the JSON payload for GitHub / GitHub Enterprise `POST /repos/{owner}/{repo}/pulls`.
pub fn build_github_create_pr_payload(params: &HostingPullRequestApiParams) -> serde_json::Value {
    json!({
        "title": params.title.trim(),
        "body": params.description,
        "head": params.head_branch.trim(),
        "base": params.base_branch.trim(),
        "draft": params.draft,
    })
}

/// Parses and validates a GitHub / GitHub Enterprise `POST /pulls` JSON response.
pub fn parse_github_create_pr_response(
    account: &VcsAccount,
    body: &str,
    params: &HostingPullRequestApiParams,
) -> DcResult<HostingCreatedPullRequest> {
    let parsed: GithubCreatedPrResponse = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other
            .to_error(&format!("Invalid GitHub pull request JSON: {err}"), None)
    })?;
    let Some(url) = sanitize_api_web_url(parsed.html_url.as_deref(), &account.host) else {
        return Err(HostingFailureKind::Other.to_error(
            "GitHub response returned a missing or untrusted pull request URL",
            None,
        ));
    };
    let title = parsed
        .title
        .map(|t| truncate_clean(&t, MAX_PR_TITLE_LEN))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| truncate_clean(&params.title, MAX_PR_TITLE_LEN));
    Ok(HostingCreatedPullRequest {
        provider: account.provider,
        number: parsed.number,
        title,
        url,
        head_branch: truncate_clean(&params.head_branch, MAX_API_SHORT_TEXT_LEN),
        base_branch: truncate_clean(&params.base_branch, MAX_API_SHORT_TEXT_LEN),
        draft: parsed.draft,
        repository_path: truncate_clean(&params.repository_path, MAX_API_FULL_NAME_LEN),
    })
}

/// Builds `POST {api_base_url}/projects/{url_encoded_path}/merge_requests` for GitLab.
pub fn build_gitlab_create_mr_url(api_base_url: &str, repository_path: &str) -> DcResult<String> {
    let segs: Vec<&str> = repository_path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segs.len() < 2 {
        return Err(HostingFailureKind::ValidationFailed.to_error(
            "GitLab project path must include namespace and project name",
            None,
        ));
    }
    let normalized = segs.join("/");
    Ok(format!(
        "{}/projects/{}/merge_requests",
        api_base_url.trim_end_matches('/'),
        encode_path_segment(&normalized),
    ))
}

/// Formats a GitLab MR title, applying the `"Draft: "` prefix when `draft` is true and not already
/// prefixed.
pub fn format_gitlab_mr_title(raw_title: &str, draft: bool) -> String {
    let trimmed = raw_title.trim();
    if draft && !trimmed.to_ascii_lowercase().starts_with("draft:") {
        format!("Draft: {trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// Builds the JSON payload for GitLab `POST /projects/{id}/merge_requests`.
pub fn build_gitlab_create_mr_payload(params: &HostingPullRequestApiParams) -> serde_json::Value {
    json!({
        "source_branch": params.head_branch.trim(),
        "target_branch": params.base_branch.trim(),
        "title": format_gitlab_mr_title(&params.title, params.draft),
        "description": params.description,
    })
}

/// Parses and validates a GitLab `POST /merge_requests` JSON response.
pub fn parse_gitlab_create_mr_response(
    account: &VcsAccount,
    body: &str,
    params: &HostingPullRequestApiParams,
) -> DcResult<HostingCreatedPullRequest> {
    let parsed: GitlabCreatedMrResponse = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other
            .to_error(&format!("Invalid GitLab merge request JSON: {err}"), None)
    })?;
    let number = parsed.iid.or(parsed.id).ok_or_else(|| {
        HostingFailureKind::Other.to_error("GitLab response missing merge request number", None)
    })?;
    let Some(url) = sanitize_api_web_url(parsed.web_url.as_deref(), &account.host) else {
        return Err(HostingFailureKind::Other.to_error(
            "GitLab response returned a missing or untrusted merge request URL",
            None,
        ));
    };
    let fallback_title = format_gitlab_mr_title(&params.title, params.draft);
    let title = parsed
        .title
        .map(|t| truncate_clean(&t, MAX_PR_TITLE_LEN))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| truncate_clean(&fallback_title, MAX_PR_TITLE_LEN));
    let draft = parsed
        .draft
        .or(parsed.work_in_progress)
        .unwrap_or_else(|| params.draft || title.to_ascii_lowercase().starts_with("draft:"));
    Ok(HostingCreatedPullRequest {
        provider: account.provider,
        number,
        title,
        url,
        head_branch: truncate_clean(&params.head_branch, MAX_API_SHORT_TEXT_LEN),
        base_branch: truncate_clean(&params.base_branch, MAX_API_SHORT_TEXT_LEN),
        draft,
        repository_path: truncate_clean(&params.repository_path, MAX_API_FULL_NAME_LEN),
    })
}

/// Returns true only when a PR creation failure indicates broken account auth or server
/// connectivity (NOT PR validation failures like duplicate PR or unknown branch).
pub fn should_update_account_state_on_pr_error(err: &DcError) -> bool {
    matches!(
        err.message_key.as_deref(),
        Some(
            "errors.hosting.unauthorized"
                | "errors.hosting.insufficientScope"
                | "errors.hosting.ssoRequired"
                | "errors.hosting.network"
        )
    )
}

/// End-to-end helper to create a PR/MR using a saved hosting account and local repository.
pub async fn create_pull_request_for_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    api: &dyn HostingApi,
    cli: &dyn CliRunner,
    request: &HostingCreatePullRequestRequest,
) -> DcResult<HostingCreatedPullRequest> {
    validate_pr_create_request(request)?;
    let (account, token) =
        resolve_account_and_token_for_api(config_dir, secrets, cli, &request.account_id)?;
    let repo = GitRepo::new(&request.repo_path);
    let (_, repository_path) =
        resolve_pr_target_for_account(&repo, &account, request.remote_name.as_deref())?;

    let params = HostingPullRequestApiParams {
        repository_path,
        title: request.title.trim().to_string(),
        description: request.description.clone(),
        head_branch: request.head_branch.trim().to_string(),
        base_branch: request.base_branch.trim().to_string(),
        draft: request.draft,
    };

    match api.create_pull_request(&account, &token, &params).await {
        Ok(created) => {
            if account.state != VcsAccountState::Ok {
                let _ = record_account_state(config_dir, &account.id, VcsAccountState::Ok);
            }
            Ok(created)
        }
        Err(err) => {
            if should_update_account_state_on_pr_error(&err) {
                let new_state = account_state_from_error(&err);
                if new_state != account.state {
                    let _ = record_account_state(config_dir, &account.id, new_state);
                }
            }
            Err(err)
        }
    }
}
