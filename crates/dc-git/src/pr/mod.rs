//! Pull Request / Merge Request integration (`crates/dc-git`): queries GitHub (`gh`) or
//! GitLab (`glab`) CLIs when available, degrades gracefully offline, and provides deterministic
//! mock fixtures for tests and browser-only previews.

mod cli;
#[cfg(test)]
mod mock;
mod models;
mod parsers;
#[cfg(test)]
mod tests;

pub use cli::{
    approve_pull_request, checkout_pull_request, comment_pull_request, create_pull_request,
    detect_pr_provider, get_pull_request_detail, get_pull_request_diff, list_pull_requests,
    merge_pull_request,
};
#[cfg(test)]
pub use mock::{mock_pull_request_details, mock_pull_requests};
pub use models::{
    CiCheckStatus, CreatePullRequestRequest, CreatePullRequestResult, PullRequestComment,
    PullRequestDetail, PullRequestProvider, PullRequestState, PullRequestSummary,
};
pub use parsers::{
    parse_gh_pr_detail_json, parse_gh_pr_list_json, parse_glab_mr_detail_json,
    parse_glab_mr_list_json,
};
