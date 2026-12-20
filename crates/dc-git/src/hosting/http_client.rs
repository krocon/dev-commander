//! Async `HostingApi` trait and hardened `reqwest` HTTP client for GitHub / GHES / GitLab.
//!
//! Security properties:
//! - Explicit connect (10 s) and total request (20 s) timeouts.
//! - Bounded streaming response body read (max 4 MiB).
//! - Custom redirect policy blocking cross-origin redirects (host, port, or scheme change) so
//!   `Authorization` headers are NEVER forwarded to foreign hosts or downgraded to plain HTTP.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use dc_core::{DcError, DcResult};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;

use super::github::{
    GITHUB_API_VERSION, build_repos_url, build_user_url as build_github_user_url,
    classify_github_error, parse_github_repos_page, parse_github_user_json,
};
use super::gitlab::{
    build_projects_url, build_user_url as build_gitlab_user_url, classify_gitlab_error,
    parse_gitlab_projects_page, parse_gitlab_user_json,
};
use super::models::{HostingFailureKind, RemoteRepositoryPage, VcsAccount, VcsHostingProvider};
use super::pr_create::{
    HostingCreatedPullRequest, HostingPullRequestApiParams, build_github_create_pr_payload,
    build_github_create_pr_url, build_gitlab_create_mr_payload, build_gitlab_create_mr_url,
    parse_github_create_pr_response, parse_gitlab_create_mr_response,
};

/// Maximum response payload read from any hosting REST API endpoint (4 MiB).
pub const MAX_HOSTING_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Boxed `Send` future alias so [`HostingApi`] stays object-safe without extra proc-macro crates.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Authenticated user identity returned by `GET /user` or `GET /api/v4/user`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostingUser {
    pub username: String,
    pub display_name: Option<String>,
}

/// Abstract hosting REST client trait so unit tests run deterministically without network access.
pub trait HostingApi: Send + Sync {
    fn fetch_current_user<'a>(
        &'a self,
        provider: VcsHostingProvider,
        api_base_url: &'a str,
        token: &'a str,
    ) -> BoxFuture<'a, DcResult<HostingUser>>;

    fn list_repositories<'a>(
        &'a self,
        account: &'a VcsAccount,
        token: &'a str,
        query: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, DcResult<RemoteRepositoryPage>>;

    fn create_pull_request<'a>(
        &'a self,
        account: &'a VcsAccount,
        token: &'a str,
        params: &'a HostingPullRequestApiParams,
    ) -> BoxFuture<'a, DcResult<HostingCreatedPullRequest>>;
}

/// Production HTTP client backed by `reqwest` (`rustls-tls`) with strict redirect & size bounds.
#[derive(Debug, Clone)]
pub struct ReqwestHostingApi {
    client: reqwest::Client,
}

impl ReqwestHostingApi {
    pub fn new() -> DcResult<Self> {
        let redirect_policy = Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 {
                return attempt.error("too many redirects");
            }
            let Some(initial) = attempt.previous().first() else {
                return attempt.stop();
            };
            let next = attempt.url();
            let same_scheme = next.scheme().eq_ignore_ascii_case(initial.scheme());
            let same_host = match (next.host_str(), initial.host_str()) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            let same_port = next.port_or_known_default() == initial.port_or_known_default();
            if same_scheme && same_host && same_port {
                attempt.follow()
            } else {
                attempt.error("cross-origin redirect blocked to protect Authorization header")
            }
        });

        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent("DevCommander")
            .redirect(redirect_policy)
            .build()
            .map_err(|err| {
                HostingFailureKind::Network
                    .to_error(&format!("HTTP client init failed: {err}"), None)
            })?;

        Ok(Self { client })
    }

    async fn get_json(
        &self,
        provider: VcsHostingProvider,
        url: &str,
        token: &str,
    ) -> DcResult<(u16, BTreeMap<String, String>, String)> {
        let headers = build_request_headers(provider, token)?;
        let mut resp = self
            .client
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|err| scrub_literal_token(map_reqwest_error(err), token))?;

        let status = resp.status().as_u16();
        let mut response_headers = BTreeMap::new();
        for (name, val) in resp.headers() {
            if let Ok(text) = val.to_str() {
                response_headers.insert(name.as_str().to_ascii_lowercase(), text.to_string());
            }
        }

        let body = read_bounded_body(&mut resp, token).await?;
        Ok((status, response_headers, body))
    }

    async fn post_json(
        &self,
        provider: VcsHostingProvider,
        url: &str,
        token: &str,
        payload: &serde_json::Value,
    ) -> DcResult<(u16, BTreeMap<String, String>, String)> {
        let mut headers = build_request_headers(provider, token)?;
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let mut resp = self
            .client
            .post(url)
            .headers(headers)
            .json(payload)
            .send()
            .await
            .map_err(|err| scrub_literal_token(map_reqwest_error(err), token))?;

        let status = resp.status().as_u16();
        let mut response_headers = BTreeMap::new();
        for (name, val) in resp.headers() {
            if let Ok(text) = val.to_str() {
                response_headers.insert(name.as_str().to_ascii_lowercase(), text.to_string());
            }
        }

        let body = read_bounded_body(&mut resp, token).await?;
        Ok((status, response_headers, body))
    }
}

async fn read_bounded_body(resp: &mut reqwest::Response, token: &str) -> DcResult<String> {
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|err| scrub_literal_token(map_reqwest_error(err), token))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_HOSTING_RESPONSE_BYTES {
            return Err(HostingFailureKind::Other
                .to_error("Hosting API response exceeded the 4 MiB safety limit", None));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Ensures an exact token string (even without a known prefix) never leaks into error text/params.
fn scrub_literal_token(mut err: DcError, token: &str) -> DcError {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return err;
    }
    if err.message.contains(trimmed) {
        err.message = err.message.replace(trimmed, "[REDACTED]");
    }
    for val in err.params.values_mut() {
        if val.contains(trimmed) {
            *val = val.replace(trimmed, "[REDACTED]");
        }
    }
    err
}

fn build_request_headers(provider: VcsHostingProvider, token: &str) -> DcResult<HeaderMap> {
    let mut headers = HeaderMap::new();
    let auth_val = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
        HostingFailureKind::Unauthorized
            .to_error("Token contains invalid HTTP header characters", None)
    })?;
    headers.insert(AUTHORIZATION, auth_val);

    match provider {
        VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
            headers.insert(
                ACCEPT,
                HeaderValue::from_static("application/vnd.github+json"),
            );
            headers.insert(
                HeaderName::from_static("x-github-api-version"),
                HeaderValue::from_static(GITHUB_API_VERSION),
            );
        }
        VcsHostingProvider::GitLab => {
            headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        }
    }

    Ok(headers)
}

fn map_reqwest_error(err: reqwest::Error) -> DcError {
    let msg = if err.is_timeout() {
        "Request to hosting server timed out".to_string()
    } else if err.is_connect() {
        "Could not connect to hosting server".to_string()
    } else if err.is_redirect() {
        "Redirect to a different host or scheme was blocked".to_string()
    } else {
        format!("Hosting API network error: {err}")
    };
    HostingFailureKind::Network.to_error(&msg, None)
}

impl HostingApi for ReqwestHostingApi {
    fn fetch_current_user<'a>(
        &'a self,
        provider: VcsHostingProvider,
        api_base_url: &'a str,
        token: &'a str,
    ) -> BoxFuture<'a, DcResult<HostingUser>> {
        Box::pin(async move {
            let url = match provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    build_github_user_url(api_base_url)
                }
                VcsHostingProvider::GitLab => build_gitlab_user_url(api_base_url),
            };
            let (status, headers, body) = self.get_json(provider, &url, token).await?;
            if !(200..300).contains(&status) {
                let err = match provider {
                    VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                        classify_github_error(status, &headers, &body, None)
                    }
                    VcsHostingProvider::GitLab => {
                        classify_gitlab_error(status, &headers, &body, None)
                    }
                };
                return Err(scrub_literal_token(err, token));
            }
            let parsed = match provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    parse_github_user_json(&body)
                }
                VcsHostingProvider::GitLab => parse_gitlab_user_json(&body),
            };
            parsed.map_err(|err| scrub_literal_token(err, token))
        })
    }

    fn list_repositories<'a>(
        &'a self,
        account: &'a VcsAccount,
        token: &'a str,
        query: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, DcResult<RemoteRepositoryPage>> {
        Box::pin(async move {
            let url = match account.provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    build_repos_url(&account.api_base_url, cursor)?
                }
                VcsHostingProvider::GitLab => {
                    build_projects_url(&account.api_base_url, query, cursor)?
                }
            };
            let (status, headers, body) = self.get_json(account.provider, &url, token).await?;
            if !(200..300).contains(&status) {
                let err = match account.provider {
                    VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                        classify_github_error(status, &headers, &body, None)
                    }
                    VcsHostingProvider::GitLab => {
                        classify_gitlab_error(status, &headers, &body, None)
                    }
                };
                return Err(scrub_literal_token(err, token));
            }
            let parsed = match account.provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    parse_github_repos_page(account, &body, &headers, query)
                }
                VcsHostingProvider::GitLab => parse_gitlab_projects_page(account, &body, &headers),
            };
            parsed.map_err(|err| scrub_literal_token(err, token))
        })
    }

    fn create_pull_request<'a>(
        &'a self,
        account: &'a VcsAccount,
        token: &'a str,
        params: &'a HostingPullRequestApiParams,
    ) -> BoxFuture<'a, DcResult<HostingCreatedPullRequest>> {
        Box::pin(async move {
            let (url, payload) = match account.provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => (
                    build_github_create_pr_url(&account.api_base_url, &params.repository_path)?,
                    build_github_create_pr_payload(params),
                ),
                VcsHostingProvider::GitLab => (
                    build_gitlab_create_mr_url(&account.api_base_url, &params.repository_path)?,
                    build_gitlab_create_mr_payload(params),
                ),
            };
            let (status, headers, body) = self
                .post_json(account.provider, &url, token, &payload)
                .await?;
            if !(200..300).contains(&status) {
                let err = match account.provider {
                    VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                        classify_github_error(status, &headers, &body, None)
                    }
                    VcsHostingProvider::GitLab => {
                        classify_gitlab_error(status, &headers, &body, None)
                    }
                };
                return Err(scrub_literal_token(err, token));
            }
            let parsed = match account.provider {
                VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
                    parse_github_create_pr_response(account, &body, params)
                }
                VcsHostingProvider::GitLab => {
                    parse_gitlab_create_mr_response(account, &body, params)
                }
            };
            parsed.map_err(|err| scrub_literal_token(err, token))
        })
    }
}
