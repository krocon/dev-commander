//! GitHub & GitHub Enterprise REST API request builders, response parsers, and error classifier.
//!
//! Verified against GitHub REST API docs (2026-12-19):
//! - `GET /user`
//! - `GET /user/repos?affiliation=owner,collaborator,organization_member&sort=updated&direction=desc&per_page=50&page=<n>`
//! - Headers: `Accept: application/vnd.github+json`, `Authorization: Bearer <token>`,
//!   `X-GitHub-Api-Version: 2022-11-28` (supported across GitHub.com, `*.ghe.com`, and GHES).
//! - Pagination via `Link: <...>; rel="next"` header.
//! - SSO detection via `X-GitHub-SSO` header on 403; rate-limit via `X-RateLimit-Remaining` /
//!   `X-RateLimit-Reset` / `Retry-After`.

use std::collections::BTreeMap;

use dc_core::{DcError, DcResult};
use serde::Deserialize;
use url::Url;

use super::http_client::HostingUser;
use super::models::{
    HostingFailureKind, MAX_API_DESCRIPTION_LEN, MAX_API_FULL_NAME_LEN, MAX_API_SHORT_TEXT_LEN,
    RemoteRepositoryPage, RemoteRepositorySummary, VcsAccount, sanitize_api_https_clone_url,
    sanitize_api_ssh_clone_url, truncate_clean,
};

pub const GITHUB_API_VERSION: &str = "2022-11-28";
pub const GITHUB_PAGE_SIZE: u32 = 50;

#[derive(Debug, Deserialize)]
struct GithubUserResponse {
    login: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubOwnerResponse {
    login: String,
}

#[derive(Debug, Deserialize)]
struct GithubRepoResponse {
    id: u64,
    name: String,
    full_name: String,
    owner: GithubOwnerResponse,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    clone_url: Option<String>,
    #[serde(default)]
    ssh_url: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    fork: bool,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    pushed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubErrorDetail {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    field: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubErrorBody {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    errors: Vec<GithubErrorDetail>,
}

/// Builds the `GET /user` endpoint URL for a normalized GitHub/GHES API base URL.
pub fn build_user_url(api_base_url: &str) -> String {
    format!("{}/user", api_base_url.trim_end_matches('/'))
}

/// Builds a single paginated `GET /user/repos` request URL.
pub fn build_repos_url(api_base_url: &str, cursor: Option<&str>) -> DcResult<String> {
    let page = parse_page_cursor(cursor)?;
    let mut url = Url::parse(&format!(
        "{}/user/repos",
        api_base_url.trim_end_matches('/')
    ))
    .map_err(|err| HostingFailureKind::InvalidServerUrl.to_error(&err.to_string(), None))?;
    url.query_pairs_mut()
        .append_pair("affiliation", "owner,collaborator,organization_member")
        .append_pair("sort", "updated")
        .append_pair("direction", "desc")
        .append_pair("per_page", &GITHUB_PAGE_SIZE.to_string())
        .append_pair("page", &page.to_string());
    Ok(url.into())
}

fn parse_page_cursor(cursor: Option<&str>) -> DcResult<u32> {
    let Some(raw) = cursor.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(1);
    };
    raw.parse::<u32>()
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| HostingFailureKind::Other.to_error("Invalid pagination cursor", None))
}

/// Parses a `GET /user` JSON payload from GitHub or GHES.
pub fn parse_github_user_json(body: &str) -> DcResult<HostingUser> {
    let parsed: GithubUserResponse = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other.to_error(&format!("Invalid GitHub user JSON: {err}"), None)
    })?;
    let username = truncate_clean(&parsed.login, MAX_API_SHORT_TEXT_LEN);
    if username.is_empty() {
        return Err(HostingFailureKind::Other.to_error("GitHub user response missing login", None));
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

/// Extracts the `page` number from an RFC 5988 `Link` header entry with `rel="next"`.
pub fn parse_link_next_page(link_header: &str) -> Option<String> {
    for part in link_header.split(',') {
        let mut segments = part.split(';');
        let raw_url = segments.next()?.trim();
        let is_next = segments.any(|param| {
            let p = param.trim().to_ascii_lowercase();
            p == "rel=\"next\"" || p == "rel=next"
        });
        if !is_next {
            continue;
        }
        let inner = raw_url.strip_prefix('<')?.strip_suffix('>')?;
        let parsed = Url::parse(inner).ok()?;
        for (k, v) in parsed.query_pairs() {
            if k == "page" && v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty() {
                return Some(v.into_owned());
            }
        }
    }
    None
}

/// Parses a `GET /user/repos` JSON array + response headers into a bounded [`RemoteRepositoryPage`].
pub fn parse_github_repos_page(
    account: &VcsAccount,
    body: &str,
    headers: &BTreeMap<String, String>,
    query: Option<&str>,
) -> DcResult<RemoteRepositoryPage> {
    let raw_items: Vec<GithubRepoResponse> = serde_json::from_str(body).map_err(|err| {
        HostingFailureKind::Other
            .to_error(&format!("Invalid GitHub repositories JSON: {err}"), None)
    })?;

    let needle = query
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| q.to_ascii_lowercase());

    let mut items = Vec::with_capacity(raw_items.len());
    for repo in raw_items {
        let clone_url_https =
            sanitize_api_https_clone_url(repo.clone_url.as_deref(), &account.host);
        let clone_url_ssh = sanitize_api_ssh_clone_url(repo.ssh_url.as_deref(), &account.host);
        // Drop untrusted entries whose clone URLs were both rejected (e.g. foreign host or ext::).
        if clone_url_https.is_none() && clone_url_ssh.is_none() {
            continue;
        }
        let owner = truncate_clean(&repo.owner.login, MAX_API_SHORT_TEXT_LEN);
        let name = truncate_clean(&repo.name, MAX_API_SHORT_TEXT_LEN);
        let full_name = truncate_clean(&repo.full_name, MAX_API_FULL_NAME_LEN);
        let description = repo
            .description
            .map(|d| truncate_clean(&d, MAX_API_DESCRIPTION_LEN))
            .filter(|d| !d.is_empty());
        let default_branch = repo
            .default_branch
            .map(|b| truncate_clean(&b, MAX_API_SHORT_TEXT_LEN))
            .filter(|b| !b.is_empty());
        let updated_at = repo
            .pushed_at
            .or(repo.updated_at)
            .map(|t| truncate_clean(&t, 64))
            .filter(|t| !t.is_empty());

        if let Some(ref q) = needle {
            let matches_name = full_name.to_ascii_lowercase().contains(q)
                || name.to_ascii_lowercase().contains(q)
                || owner.to_ascii_lowercase().contains(q);
            let matches_desc = description
                .as_deref()
                .is_some_and(|d| d.to_ascii_lowercase().contains(q));
            if !matches_name && !matches_desc {
                continue;
            }
        }

        items.push(RemoteRepositorySummary {
            id: repo.id.to_string(),
            account_id: account.id.clone(),
            owner,
            name,
            full_name,
            description,
            clone_url_https,
            clone_url_ssh,
            default_branch,
            is_private: repo.private,
            is_fork: repo.fork,
            is_archived: repo.archived,
            updated_at,
        });
    }

    let next_cursor = headers
        .get("link")
        .and_then(|value| parse_link_next_page(value));
    let rate_limit_reset_at = parse_rate_limit_reset(headers, None);

    Ok(RemoteRepositoryPage {
        items,
        next_cursor,
        rate_limit_reset_at,
    })
}

/// Classifies a non-2xx GitHub/GHES REST API response into a typed [`DcError`].
pub fn classify_github_error(
    status: u16,
    headers: &BTreeMap<String, String>,
    body: &str,
    now_epoch_secs: Option<u64>,
) -> DcError {
    let parsed_err = serde_json::from_str::<GithubErrorBody>(body).ok();
    let api_msg = parsed_err
        .map(|err_body| {
            let mut parts: Vec<String> = Vec::new();
            if let Some(m) = err_body.message.filter(|m| !m.trim().is_empty()) {
                parts.push(m.trim().to_string());
            }
            for item in err_body.errors {
                if let Some(m) = item.message.filter(|m| !m.trim().is_empty()) {
                    parts.push(m.trim().to_string());
                } else if let (Some(field), Some(code)) = (
                    item.field.filter(|s| !s.trim().is_empty()),
                    item.code.filter(|s| !s.trim().is_empty()),
                ) {
                    parts.push(format!("{field}: {code}"));
                }
            }
            parts.join(": ")
        })
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("GitHub API returned HTTP {status}"));
    let lower_msg = api_msg.to_ascii_lowercase();
    let reset_at = parse_rate_limit_reset(headers, now_epoch_secs);

    let kind = match status {
        401 => HostingFailureKind::Unauthorized,
        429 => HostingFailureKind::RateLimited,
        403 => {
            if headers.contains_key("x-github-sso") || lower_msg.contains("saml") {
                HostingFailureKind::SsoRequired
            } else if headers
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v.trim() == "0")
                || headers.contains_key("retry-after")
                || lower_msg.contains("rate limit")
            {
                HostingFailureKind::RateLimited
            } else {
                HostingFailureKind::InsufficientScope
            }
        }
        404 => HostingFailureKind::NotFound,
        422 => HostingFailureKind::ValidationFailed,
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

pub(crate) fn parse_rate_limit_reset(
    headers: &BTreeMap<String, String>,
    now_epoch_secs: Option<u64>,
) -> Option<u64> {
    if let Some(reset) = headers
        .get("x-ratelimit-reset")
        .or_else(|| headers.get("ratelimit-reset"))
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Some(reset);
    }
    if let Some(retry_after) = headers
        .get("retry-after")
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        let now = now_epoch_secs.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        });
        return Some(now.saturating_add(retry_after));
    }
    None
}
