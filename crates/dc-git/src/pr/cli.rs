//! Provider detection and `gh`/`glab` CLI execution for Pull Request / Merge Request operations.

use std::path::Path;
use std::process::Command;

use dc_core::{DcError, DcErrorCode, DcResult};

use crate::models::PrMergeStrategy;

#[cfg(test)]
use super::mock::{mock_pull_request_details, mock_pull_requests};
use super::models::{
    CreatePullRequestRequest, CreatePullRequestResult, PullRequestDetail, PullRequestProvider,
    PullRequestSummary,
};
use super::parsers::{
    parse_gh_pr_detail_json, parse_gh_pr_list_json, parse_glab_mr_detail_json,
    parse_glab_mr_list_json,
};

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
