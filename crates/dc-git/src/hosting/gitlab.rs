//! GitLab REST API v4 request builders, response parsers (incl. nested groups), and error classifier.
//!
//! Verified against GitLab REST API v4 docs (2026-12-19):
//! - `GET /api/v4/user`
//! - `GET /api/v4/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=50&page=<n>[&search=<q>]`
//! - Auth: `Authorization: Bearer <token>` (supported for both `glpat-` PATs and OAuth tokens).
//! - Pagination via `x-next-page` header (fallback `Link: <...>; rel="next"`).

use std::collections::BTreeMap;

use dc_core::{DcError, DcResult};
use serde::Deserialize;
use url::Url;

use super::github::{parse_link_next_page, parse_rate_limit_reset};
use super::http_client::HostingUser;
use super::models::{
    HostingFailureKind, MAX_API_DESCRIPTION_LEN, MAX_API_FULL_NAME_LEN, MAX_API_SHORT_TEXT_LEN,
    RemoteRepositoryPage, RemoteRepositorySummary, VcsAccount, sanitize_api_https_clone_url,
    sanitize_api_ssh_clone_url, truncate_clean,
};

pub const GITLAB_PAGE_SIZE: u32 = 50;

#[derive(Debug, Deserialize)]
struct GitlabUserResponse {
    username: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitlabNamespaceResponse {
    #[serde(default)]
    full_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitlabProjectResponse {
    id: u64,
    name: String,
    #[serde(default)]
    path: Option<String>,
    path_with_namespace: String,
    #[serde(default)]
    namespace: Option<GitlabNamespaceResponse>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    http_url_to_repo: Option<String>,
    #[serde(default)]
    ssh_url_to_repo: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    forked_from_project: Option<serde_json::Value>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    last_activity_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitlabErrorBody {
    #[serde(default)]
    message: Option<serde_json::Value>,
    #[serde(default)]
    error_description: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Builds the `GET /api/v4/user` URL from a normalized GitLab API base URL.
pub fn build_user_url(api_base_url: &str) -> String {
    format!("{}/user", api_base_url.trim_end_matches('/'))
}

/// Builds a single paginated `GET /api/v4/projects` URL with optional server-side `search`.
pub fn build_projects_url(
    api_base_url: &str,
    query: Option<&str>,
    cursor: Option<&str>,
) -> DcResult<String> {
    let page =
        match cursor.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => raw.parse::<u32>().ok().filter(|&n| n >= 1).ok_or_else(|| {
                HostingFailureKind::Other.to_error("Invalid pagination cursor", None)
            })?,
            None => 1,
        };
    let mut url = Url::parse(&format!("{}/projects", api_base_url.trim_end_matches('/')))
        .map_err(|err| HostingFailureKind::InvalidServerUrl.to_error(&err.to_string(), None))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("membership", "true")
            .append_pair("order_by", "last_activity_at")
            .append_pair("sort", "desc")
            .append_pair("per_page", &GITLAB_PAGE_SIZE.to_string())
            .append_pair("page", &page.to_string());
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            pairs.append_pair("search", &truncate_clean(q, 200));
        }
    }
    Ok(url.into())
}

/// Parses a `GET /api/v4/user` JSON payload.
pub fn parse_gitlab_user_json(body: &str) -> DcResult<HostingUser> {
    let parsed: GitlabUserResponse = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other.to_error(&format!("Invalid GitLab user JSON: {err}"), None)
    })?;
    let username = truncate_clean(&parsed.username, MAX_API_SHORT_TEXT_LEN);
    if username.is_empty() {
        return Err(
            HostingFailureKind::Other.to_error("GitLab user response missing username", None)
        );
    }
    let display_name = parsed
        .name
        .map(|n| truncate_clean(&n, MAX_API_SHORT_TEXT_LEN))
        .filter(|n| !n.is_empty());
    Ok(HostingUser {
        username,
        display_name,
    })
}

/// Parses a `GET /api/v4/projects` JSON array + headers into a bounded [`RemoteRepositoryPage`].
/// Preserves nested GitLab groups in `owner` (`namespace.full_path`) and `full_name` (`path_with_namespace`).
pub fn parse_gitlab_projects_page(
    account: &VcsAccount,
    body: &str,
    headers: &BTreeMap<String, String>,
) -> DcResult<RemoteRepositoryPage> {
    let raw_items: Vec<GitlabProjectResponse> = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other.to_error(&format!("Invalid GitLab projects JSON: {err}"), None)
    })?;

    let mut items = Vec::with_capacity(raw_items.len());
    for proj in raw_items {
        let clone_url_https =
            sanitize_api_https_clone_url(proj.http_url_to_repo.as_deref(), &account.host);
        let clone_url_ssh =
            sanitize_api_ssh_clone_url(proj.ssh_url_to_repo.as_deref(), &account.host);
        if clone_url_https.is_none() && clone_url_ssh.is_none() {
            continue;
        }
        let full_name = truncate_clean(&proj.path_with_namespace, MAX_API_FULL_NAME_LEN);
        let owner = proj
            .namespace
            .and_then(|ns| ns.full_path)
            .or_else(|| {
                full_name
                    .rsplit_once('/')
                    .map(|(group, _)| group.to_string())
            })
            .map(|s| truncate_clean(&s, MAX_API_SHORT_TEXT_LEN))
            .unwrap_or_default();
        let name = truncate_clean(
            proj.path.as_deref().unwrap_or(&proj.name),
            MAX_API_SHORT_TEXT_LEN,
        );
        let description = proj
            .description
            .map(|d| truncate_clean(&d, MAX_API_DESCRIPTION_LEN))
            .filter(|d| !d.is_empty());
        let default_branch = proj
            .default_branch
            .map(|b| truncate_clean(&b, MAX_API_SHORT_TEXT_LEN))
            .filter(|b| !b.is_empty());
        let updated_at = proj
            .last_activity_at
            .map(|t| truncate_clean(&t, 64))
            .filter(|t| !t.is_empty());
        let is_private = proj
            .visibility
            .as_deref()
            .is_some_and(|v| !v.eq_ignore_ascii_case("public"));

        items.push(RemoteRepositorySummary {
            id: proj.id.to_string(),
            account_id: account.id.clone(),
            owner,
            name,
            full_name,
            description,
            clone_url_https,
            clone_url_ssh,
            default_branch,
            is_private,
            is_fork: proj.forked_from_project.is_some(),
            is_archived: proj.archived,
            updated_at,
        });
    }

    let next_cursor = headers
        .get("x-next-page")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
        .or_else(|| {
            headers
                .get("link")
                .and_then(|value| parse_link_next_page(value))
        });
    let rate_limit_reset_at = parse_rate_limit_reset(headers, None);

    Ok(RemoteRepositoryPage {
        items,
        next_cursor,
        rate_limit_reset_at,
    })
}

fn format_gitlab_message_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_json::Value::Array(items) => {
            let parts: Vec<String> = items
                .iter()
                .filter_map(format_gitlab_message_value)
                .collect();
            (!parts.is_empty()).then(|| parts.join("; "))
        }
        serde_json::Value::Object(map) => {
            let parts: Vec<String> = map
                .iter()
                .filter_map(|(k, v)| {
                    format_gitlab_message_value(v).map(|msg| format!("{k}: {msg}"))
                })
                .collect();
            (!parts.is_empty()).then(|| parts.join("; "))
        }
        _ => None,
    }
}

/// Classifies a non-2xx GitLab REST API response into a typed [`DcError`].
pub fn classify_gitlab_error(
    status: u16,
    headers: &BTreeMap<String, String>,
    body: &str,
    now_epoch_secs: Option<u64>,
) -> DcError {
    let parsed = serde_json::from_str::<GitlabErrorBody>(body).ok();
    let api_msg = parsed
        .as_ref()
        .and_then(|e| {
            e.error_description
                .clone()
                .or_else(|| e.message.as_ref().and_then(format_gitlab_message_value))
                .or_else(|| e.error.clone())
        })
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("GitLab API returned HTTP {status}"));

    let reset_at = parse_rate_limit_reset(headers, now_epoch_secs);
    let kind = match status {
        401 => HostingFailureKind::Unauthorized,
        403 => HostingFailureKind::InsufficientScope,
        429 => HostingFailureKind::RateLimited,
        404 => HostingFailureKind::NotFound,
        400 | 409 | 422 => HostingFailureKind::ValidationFailed,
        _ => HostingFailureKind::Other,
    };

    kind.to_error(
        &api_msg,
        if kind == HostingFailureKind::RateLimited {
            reset_at
        } else {
            None
        },
    )
}
