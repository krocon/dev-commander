//! Pull Request / Merge Request integration (`crates/dc-git`): queries GitHub (`gh`) or
//! GitLab (`glab`) CLIs when available, degrades gracefully offline, and provides deterministic
//! mock fixtures for tests and browser-only previews.

use std::path::Path;
use std::process::Command;

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

use crate::models::PrMergeStrategy;

/// Hosting provider detected for a repository's pull/merge requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum PullRequestProvider {
    GitHub,
    GitLab,
    #[cfg(test)]
    Mock,
}

/// Request payload for creating a pull/merge request via `gh` or `glab`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CreatePullRequestRequest {
    pub title: String,
    pub body: String,
    pub head_branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default = "default_push_branch")]
    pub push_branch: bool,
}

fn default_push_branch() -> bool {
    true
}

/// Outcome of creating a pull/merge request via `gh pr create` or `glab mr create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CreatePullRequestResult {
    pub provider: PullRequestProvider,
    pub url: String,
    pub head_branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_branch: Option<String>,
    pub output: String,
}

/// Lifecycle state of a pull/merge request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullRequestState {
    Open,
    Merged,
    Closed,
    Draft,
}

/// Aggregated CI check status for a pull/merge request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CiCheckStatus {
    Passed,
    Failed,
    Pending,
    Unknown,
}

/// Compact pull/merge request row suitable for `GuiExpert Table` listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestSummary {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub source_branch: String,
    pub target_branch: String,
    pub state: PullRequestState,
    pub ci_status: CiCheckStatus,
    pub review_decision: String,
    pub comment_count: usize,
    pub url: String,
    pub updated_at: String,
    pub provider: PullRequestProvider,
}

/// Inline or general review comment on a pull/merge request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestComment {
    pub id: String,
    pub author: String,
    pub body: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default)]
    pub resolved: bool,
}

/// Full pull/merge request detail including description, changed files, and inline comments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestDetail {
    pub summary: PullRequestSummary,
    pub body: String,
    pub changed_files: Vec<String>,
    pub comments: Vec<PullRequestComment>,
}

/// Detects whether `repo`'s configured Git remotes point to GitHub or GitLab.
pub fn detect_pr_provider(repo: &Path) -> Option<PullRequestProvider> {
    let mut cmd = Command::new("git");
    crate::repo::apply_hardened_git_args(&mut cmd, &["remote", "-v"]);
    let output = cmd
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    if text.contains("github.com") {
        Some(PullRequestProvider::GitHub)
    } else if text.contains("gitlab") {
        Some(PullRequestProvider::GitLab)
    } else {
        None
    }
}

/// Lists open pull/merge requests for `repo` via `gh` (GitHub) or `glab` (GitLab).
///
/// Degrades gracefully to an empty list when no remote is configured, the CLI tool is not
/// installed, the user is not authenticated, or the host is offline.
pub fn list_pull_requests(repo: &Path) -> DcResult<Vec<PullRequestSummary>> {
    validate_repo_dir(repo)?;

    let provider = detect_pr_provider(repo);
    match provider {
        Some(PullRequestProvider::GitHub) => try_list_github_prs(repo),
        Some(PullRequestProvider::GitLab) => try_list_gitlab_mrs(repo),
        #[cfg(test)]
        Some(PullRequestProvider::Mock) => Ok(mock_pull_requests()),
        None => {
            // No matching remote URL; gracefully return empty rather than failing offline repos.
            Ok(Vec::new())
        }
    }
}

/// Fetches detailed metadata, changed files, and comments for PR/MR `number` when CLI is online.
pub fn get_pull_request_detail(repo: &Path, number: u64) -> DcResult<Option<PullRequestDetail>> {
    validate_repo_dir(repo)?;

    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => {
            let num_str = number.to_string();
            let output = match Command::new("gh")
                .args([
                    "pr",
                    "view",
                    &num_str,
                    "--json",
                    "number,title,body,author,headRefName,baseRefName,state,isDraft,reviewDecision,comments,files,statusCheckRollup,url,updatedAt",
                ])
                .current_dir(repo)
                .env("LC_ALL", "C")
                .env("GIT_TERMINAL_PROMPT", "0")
                .output()
            {
                Ok(out) if out.status.success() => out,
                _ => return Ok(None),
            };
            let raw = String::from_utf8_lossy(&output.stdout);
            let detail = parse_gh_pr_detail_json(&raw)?;
            Ok(Some(detail))
        }
        Some(PullRequestProvider::GitLab) => {
            let num_str = number.to_string();
            let output = match Command::new("glab")
                .args(["mr", "view", &num_str, "--comments", "--output", "json"])
                .current_dir(repo)
                .env("LC_ALL", "C")
                .env("GIT_TERMINAL_PROMPT", "0")
                .output()
            {
                Ok(out) if out.status.success() => out,
                _ => return Ok(None),
            };
            let raw = String::from_utf8_lossy(&output.stdout);
            let detail = parse_glab_mr_detail_json(&raw)?;
            Ok(Some(detail))
        }
        #[cfg(test)]
        Some(PullRequestProvider::Mock) => Ok(mock_pull_request_details()
            .into_iter()
            .find(|d| d.summary.number == number)),
        None => Ok(None),
    }
}

/// Parses JSON produced by `gh pr list --json ...`.
pub fn parse_gh_pr_list_json(raw: &str) -> DcResult<Vec<PullRequestSummary>> {
    let items: Vec<serde_json::Value> = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse gh pr list JSON: {err}"),
        )
    })?;

    Ok(items.iter().filter_map(parse_gh_summary_value).collect())
}

/// Parses JSON produced by `gh pr view <n> --json ...`.
pub fn parse_gh_pr_detail_json(raw: &str) -> DcResult<PullRequestDetail> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse gh pr view JSON: {err}"),
        )
    })?;

    let summary = parse_gh_summary_value(&value).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "GitHub PR detail payload is missing required summary fields",
        )
    })?;

    let body = value
        .get("body")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();

    let changed_files = value
        .get("files")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|f| f.get("path").and_then(serde_json::Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let comments = value
        .get("comments")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(idx, c)| PullRequestComment {
                    id: c
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("comment-{idx}")),
                    author: c
                        .get("author")
                        .and_then(|a| a.get("login"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("unknown")
                        .to_string(),
                    body: c
                        .get("body")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    created_at: c
                        .get("createdAt")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file_path: c
                        .get("path")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string),
                    line: c
                        .get("line")
                        .and_then(serde_json::Value::as_u64)
                        .map(|n| n as usize),
                    resolved: c
                        .get("isResolved")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(PullRequestDetail {
        summary,
        body,
        changed_files,
        comments,
    })
}

/// Parses JSON produced by `glab mr view <n> --output json`.
pub fn parse_glab_mr_detail_json(raw: &str) -> DcResult<PullRequestDetail> {
    let item: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse glab mr view JSON: {err}"),
        )
    })?;
    let summary = parse_glab_summary_value(&item).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "GitLab MR detail payload is missing required iid/title fields",
        )
    })?;

    let body = item
        .get("description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();

    let changed_files = item
        .get("changes")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    c.get("new_path")
                        .or_else(|| c.get("old_path"))
                        .and_then(serde_json::Value::as_str)
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let comments = item
        .get("Notes")
        .or_else(|| item.get("notes"))
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter(|(_, n)| {
                    !n.get("system")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false)
                })
                .map(|(idx, n)| PullRequestComment {
                    id: n
                        .get("id")
                        .and_then(serde_json::Value::as_u64)
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| format!("glab-note-{idx}")),
                    author: n
                        .get("author")
                        .and_then(|a| a.get("username"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("unknown")
                        .to_string(),
                    body: n
                        .get("body")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    created_at: n
                        .get("created_at")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file_path: n
                        .get("position")
                        .and_then(|p| p.get("new_path"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string),
                    line: n
                        .get("position")
                        .and_then(|p| p.get("new_line"))
                        .and_then(serde_json::Value::as_u64)
                        .map(|l| l as usize),
                    resolved: n
                        .get("resolved")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(PullRequestDetail {
        summary,
        body,
        changed_files,
        comments,
    })
}

/// Fetches unified diff for PR/MR `number` via `gh pr diff` or `glab mr diff`.
pub fn get_pull_request_diff(repo: &Path, number: u64) -> DcResult<String> {
    validate_repo_dir(repo)?;
    let num_str = number.to_string();
    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => run_pr_cli(repo, "gh", &["pr", "diff", &num_str]),
        Some(PullRequestProvider::GitLab) => run_pr_cli(repo, "glab", &["mr", "diff", &num_str]),
        _ => Err(DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR diff",
            repo,
        )),
    }
}

/// Checks out PR/MR `number` locally via `gh pr checkout` or `glab mr checkout`.
pub fn checkout_pull_request(repo: &Path, number: u64) -> DcResult<String> {
    validate_repo_dir(repo)?;
    let num_str = number.to_string();
    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => run_pr_cli(repo, "gh", &["pr", "checkout", &num_str]),
        Some(PullRequestProvider::GitLab) => {
            run_pr_cli(repo, "glab", &["mr", "checkout", &num_str])
        }
        _ => Err(DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR checkout",
            repo,
        )),
    }
}

/// Posts a review comment on PR/MR `number` via `gh pr comment` or `glab mr note`.
pub fn comment_pull_request(repo: &Path, number: u64, body: &str) -> DcResult<String> {
    validate_repo_dir(repo)?;
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Pull request comment body must not be empty",
        ));
    }
    let num_str = number.to_string();
    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => {
            run_pr_cli(repo, "gh", &["pr", "comment", &num_str, "--body", trimmed])
        }
        Some(PullRequestProvider::GitLab) => run_pr_cli(
            repo,
            "glab",
            &["mr", "note", &num_str, "--message", trimmed],
        ),
        _ => Err(DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR comments",
            repo,
        )),
    }
}

/// Approves PR/MR `number` via `gh pr review --approve` or `glab mr approve`.
pub fn approve_pull_request(repo: &Path, number: u64, body: Option<&str>) -> DcResult<String> {
    validate_repo_dir(repo)?;
    let num_str = number.to_string();
    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => {
            let mut args = vec!["pr", "review", &num_str, "--approve"];
            if let Some(msg) = body.map(str::trim).filter(|s| !s.is_empty()) {
                args.push("--body");
                args.push(msg);
            }
            run_pr_cli(repo, "gh", &args)
        }
        Some(PullRequestProvider::GitLab) => run_pr_cli(repo, "glab", &["mr", "approve", &num_str]),
        _ => Err(DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR approval",
            repo,
        )),
    }
}

/// Merges PR/MR `number` via `gh pr merge` or `glab mr merge`.
pub fn merge_pull_request(repo: &Path, number: u64, strategy: PrMergeStrategy) -> DcResult<String> {
    validate_repo_dir(repo)?;
    let num_str = number.to_string();
    match detect_pr_provider(repo) {
        Some(PullRequestProvider::GitHub) => {
            let flag = match strategy {
                PrMergeStrategy::Merge => "--merge",
                PrMergeStrategy::Squash => "--squash",
                PrMergeStrategy::Rebase => "--rebase",
            };
            run_pr_cli(repo, "gh", &["pr", "merge", &num_str, flag])
        }
        Some(PullRequestProvider::GitLab) => {
            let mut args = vec!["mr", "merge", &num_str, "--yes"];
            match strategy {
                PrMergeStrategy::Squash => args.push("--squash"),
                PrMergeStrategy::Rebase => args.push("--rebase"),
                PrMergeStrategy::Merge => {}
            }
            run_pr_cli(repo, "glab", &args)
        }
        _ => Err(DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR merge",
            repo,
        )),
    }
}

/// Creates a new pull/merge request via `gh pr create` or `glab mr create`.
pub fn create_pull_request(
    repo: &Path,
    request: &CreatePullRequestRequest,
) -> DcResult<CreatePullRequestResult> {
    validate_repo_dir(repo)?;
    let title = request.title.trim();
    if title.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Pull request title must not be empty",
        ));
    }
    let head = request.head_branch.trim();
    if head.is_empty() || head.starts_with('-') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Pull request head branch must be a valid branch name",
        ));
    }
    let base = request
        .base_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(b) = base
        && b.starts_with('-')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Pull request base branch must not start with '-'",
        ));
    }

    let provider = detect_pr_provider(repo).ok_or_else(|| {
        DcError::with_path(
            DcErrorCode::NotFound,
            "No GitHub or GitLab remote configured for PR creation",
            repo,
        )
    })?;

    if request.push_branch {
        let git_repo = crate::repo::GitRepo::new(repo);
        git_repo.push(Some("origin"), Some(head), true, false)?;
    }

    let output = match provider {
        PullRequestProvider::GitHub => {
            let mut args = vec![
                "pr",
                "create",
                "--head",
                head,
                "--title",
                title,
                "--body",
                request.body.as_str(),
            ];
            if let Some(b) = base {
                args.push("--base");
                args.push(b);
            }
            if request.draft {
                args.push("--draft");
            }
            run_pr_cli(repo, "gh", &args)?
        }
        PullRequestProvider::GitLab => {
            let mut args = vec![
                "mr",
                "create",
                "--source-branch",
                head,
                "--title",
                title,
                "--description",
                request.body.as_str(),
                "--yes",
            ];
            if let Some(b) = base {
                args.push("--target-branch");
                args.push(b);
            }
            if request.draft {
                args.push("--draft");
            }
            run_pr_cli(repo, "glab", &args)?
        }
        #[cfg(test)]
        PullRequestProvider::Mock => "https://github.com/krocon/dev-commander/pull/999".to_string(),
    };

    let url = output
        .split_whitespace()
        .find(|token| token.starts_with("https://") || token.starts_with("http://"))
        .unwrap_or(output.trim())
        .to_string();

    Ok(CreatePullRequestResult {
        provider,
        url,
        head_branch: head.to_string(),
        base_branch: base.map(ToOwned::to_owned),
        output,
    })
}

fn run_pr_cli(repo: &Path, program: &str, args: &[&str]) -> DcResult<String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DcError::with_path(
                    DcErrorCode::NotFound,
                    format!(
                        "`{program}` CLI not found in PATH. Install `{program}` and authenticate."
                    ),
                    repo,
                )
            } else {
                DcError::from_io(err, repo)
            }
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(if stdout.is_empty() { stderr } else { stdout })
    } else {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        Err(DcError::with_path(DcErrorCode::Internal, msg, repo))
    }
}

/// Parses JSON produced by `glab mr list --output json`.
pub fn parse_glab_mr_list_json(raw: &str) -> DcResult<Vec<PullRequestSummary>> {
    let items: Vec<serde_json::Value> = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse glab mr list JSON: {err}"),
        )
    })?;

    Ok(items.iter().filter_map(parse_glab_summary_value).collect())
}

fn parse_glab_summary_value(item: &serde_json::Value) -> Option<PullRequestSummary> {
    let number = item.get("iid").and_then(serde_json::Value::as_u64)?;
    let is_draft = item
        .get("draft")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let state_raw = item
        .get("state")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("opened");
    let state = if is_draft {
        PullRequestState::Draft
    } else {
        match state_raw.to_ascii_lowercase().as_str() {
            "merged" => PullRequestState::Merged,
            "closed" => PullRequestState::Closed,
            _ => PullRequestState::Open,
        }
    };

    let ci_status = match item
        .get("head_pipeline")
        .and_then(|p| p.get("status"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "success" => CiCheckStatus::Passed,
        "failed" | "canceled" => CiCheckStatus::Failed,
        "running" | "pending" | "created" => CiCheckStatus::Pending,
        _ => CiCheckStatus::Unknown,
    };

    Some(PullRequestSummary {
        number,
        title: item
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        author: item
            .get("author")
            .and_then(|a| a.get("username"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        source_branch: item
            .get("source_branch")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        target_branch: item
            .get("target_branch")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("main")
            .to_string(),
        state,
        ci_status,
        review_decision: item
            .get("merge_status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("REVIEW_REQUIRED")
            .to_string(),
        comment_count: item
            .get("user_notes_count")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
        url: item
            .get("web_url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        updated_at: item
            .get("updated_at")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        provider: PullRequestProvider::GitLab,
    })
}

/// Deterministic mock pull-request summaries for unit tests only.
#[cfg(test)]
pub fn mock_pull_requests() -> Vec<PullRequestSummary> {
    mock_pull_request_details()
        .into_iter()
        .map(|detail| detail.summary)
        .collect()
}

/// Deterministic mock pull-request details for unit tests only.
#[cfg(test)]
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

fn try_list_github_prs(repo: &Path) -> DcResult<Vec<PullRequestSummary>> {
    let output = match Command::new("gh")
        .args([
            "pr",
            "list",
            "--json",
            "number,title,author,headRefName,baseRefName,state,isDraft,reviewDecision,comments,statusCheckRollup,url,updatedAt",
            "--limit",
            "50",
        ])
        .current_dir(repo)
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return Ok(Vec::new()),
    };

    let raw = String::from_utf8_lossy(&output.stdout);
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    parse_gh_pr_list_json(&raw)
}

fn try_list_gitlab_mrs(repo: &Path) -> DcResult<Vec<PullRequestSummary>> {
    let output = match Command::new("glab")
        .args(["mr", "list", "--output", "json"])
        .current_dir(repo)
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return Ok(Vec::new()),
    };

    let raw = String::from_utf8_lossy(&output.stdout);
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    parse_glab_mr_list_json(&raw)
}

fn parse_gh_summary_value(item: &serde_json::Value) -> Option<PullRequestSummary> {
    let number = item.get("number")?.as_u64()?;
    let is_draft = item
        .get("isDraft")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let state_str = item
        .get("state")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("OPEN");
    let state = if is_draft {
        PullRequestState::Draft
    } else {
        match state_str.to_ascii_uppercase().as_str() {
            "MERGED" => PullRequestState::Merged,
            "CLOSED" => PullRequestState::Closed,
            _ => PullRequestState::Open,
        }
    };

    let ci_status = summarize_gh_checks(item.get("statusCheckRollup"));
    let comment_count = item
        .get("comments")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);

    Some(PullRequestSummary {
        number,
        title: item
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        author: item
            .get("author")
            .and_then(|a| a.get("login"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        source_branch: item
            .get("headRefName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        target_branch: item
            .get("baseRefName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("main")
            .to_string(),
        state,
        ci_status,
        review_decision: item
            .get("reviewDecision")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("REVIEW_REQUIRED")
            .to_string(),
        comment_count,
        url: item
            .get("url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        updated_at: item
            .get("updatedAt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        provider: PullRequestProvider::GitHub,
    })
}

fn summarize_gh_checks(rollup: Option<&serde_json::Value>) -> CiCheckStatus {
    let Some(checks) = rollup.and_then(serde_json::Value::as_array) else {
        return CiCheckStatus::Unknown;
    };
    if checks.is_empty() {
        return CiCheckStatus::Unknown;
    }

    let mut has_pending = false;
    for check in checks {
        let conclusion = check
            .get("conclusion")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_ascii_uppercase();
        let status = check
            .get("status")
            .and_then(serde_json::Value::as_str)
            .or_else(|| check.get("state").and_then(serde_json::Value::as_str))
            .unwrap_or_default()
            .to_ascii_uppercase();

        if matches!(
            conclusion.as_str(),
            "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "ERROR"
        ) || matches!(status.as_str(), "FAILURE" | "ERROR")
        {
            return CiCheckStatus::Failed;
        }
        if matches!(status.as_str(), "IN_PROGRESS" | "QUEUED" | "PENDING") || conclusion.is_empty()
        {
            has_pending = true;
        }
    }

    if has_pending {
        CiCheckStatus::Pending
    } else {
        CiCheckStatus::Passed
    }
}

fn validate_repo_dir(repo: &Path) -> DcResult<()> {
    if !repo.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Git repository path does not exist",
            repo,
        ));
    }
    if !repo.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Git repository path is not a directory",
            repo,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GitRepo;
    use tempfile::TempDir;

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
}
