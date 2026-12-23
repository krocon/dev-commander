//! Data models for GitHub Pull Requests and GitLab Merge Requests.

use serde::{Deserialize, Serialize};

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
