//! JSON payload parsers for `gh` (GitHub CLI) and `glab` (GitLab CLI) responses.

use dc_core::{DcError, DcErrorCode, DcResult};

use super::models::{
    CiCheckStatus, PullRequestComment, PullRequestDetail, PullRequestProvider, PullRequestState,
    PullRequestSummary,
};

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
