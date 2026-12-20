use std::collections::BTreeMap;
use std::time::Duration;

use dc_core::{DcErrorCode, DcResult, InMemoryKeyringStore, SecretStore};
use tempfile::TempDir;

use super::accounts::{
    VCS_ACCOUNTS_FILE_NAME, account_id_for, add_cli_account, add_token_account,
    keyring_key_for_account, list_accounts, list_repositories_for_account, remove_account,
    revalidate_account,
};
use super::cli_discovery::{
    CliOutput, CliRunner, discover_cli_accounts_with, fetch_cli_token_with,
    parse_gh_auth_status_json, parse_gh_auth_status_text, parse_glab_auth_status_json,
    parse_glab_auth_status_text,
};
use super::git_auth::{
    CloneHttpCredentials, build_git_credential_env, clone_url_origin, credentials_match_url,
};
use super::github::{
    build_repos_url, classify_github_error, parse_github_repos_page, parse_github_user_json,
    parse_link_next_page,
};
use super::gitlab::{
    build_projects_url, classify_gitlab_error, parse_gitlab_projects_page, parse_gitlab_user_json,
};
use super::http_client::{BoxFuture, HostingApi, HostingUser};
use super::models::{
    HostingFailureKind, RemoteRepositoryPage, VcsAccount, VcsAccountState, VcsAuthSource,
    VcsHostingProvider, normalize_server_url, token_creation_url_for_account,
};

const GITHUB_USER_JSON: &str = include_str!("fixtures/github_user.json");
const GITHUB_REPOS_JSON: &str = include_str!("fixtures/github_repos_page1.json");
const GHES_REPOS_JSON: &str = include_str!("fixtures/ghes_repos.json");
const GITLAB_USER_JSON: &str = include_str!("fixtures/gitlab_user.json");
const GITLAB_PROJECTS_JSON: &str = include_str!("fixtures/gitlab_projects_nested.json");

fn sample_account(
    provider: VcsHostingProvider,
    host: &str,
    api_base: &str,
    user: &str,
) -> VcsAccount {
    VcsAccount {
        id: account_id_for(provider, host, user),
        provider,
        host: host.to_string(),
        api_base_url: api_base.to_string(),
        username: user.to_string(),
        display_name: None,
        auth_source: VcsAuthSource::Token,
        state: VcsAccountState::Ok,
    }
}

#[test]
fn parses_github_ghes_and_gitlab_fixtures_with_pagination_and_nested_groups() {
    // GitHub user + repos + Link header pagination + foreign-host filtering
    let gh_user = parse_github_user_json(GITHUB_USER_JSON).expect("gh user");
    assert_eq!(gh_user.username, "octo-dev");
    assert_eq!(gh_user.display_name.as_deref(), Some("Octo Developer"));

    let gh_account = sample_account(
        VcsHostingProvider::GitHub,
        "github.com",
        "https://api.github.com",
        "octo-dev",
    );
    let mut gh_headers = BTreeMap::new();
    gh_headers.insert(
        "link".to_string(),
        r#"<https://api.github.com/user/repos?per_page=50&page=2>; rel="next", <https://api.github.com/user/repos?per_page=50&page=5>; rel="last""#.to_string(),
    );
    gh_headers.insert("x-ratelimit-reset".to_string(), "1800000000".to_string());

    let page = parse_github_repos_page(&gh_account, GITHUB_REPOS_JSON, &gh_headers, None)
        .expect("gh page");
    assert_eq!(
        page.items.len(),
        2,
        "foreign-host / ext:: entry must be dropped"
    );
    assert_eq!(page.items[0].full_name, "acme-org/core-engine");
    assert!(page.items[0].is_private);
    assert!(!page.items[0].is_fork);
    assert_eq!(page.items[1].full_name, "octo-dev/legacy-fork");
    assert!(page.items[1].is_fork);
    assert!(page.items[1].is_archived);
    assert_eq!(page.next_cursor.as_deref(), Some("2"));
    assert_eq!(page.rate_limit_reset_at, Some(1_800_000_000));

    // Query filter on GitHub page
    let filtered =
        parse_github_repos_page(&gh_account, GITHUB_REPOS_JSON, &gh_headers, Some("core"))
            .expect("gh filtered");
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(filtered.items[0].name, "core-engine");

    // GHES repos
    let ghes_account = sample_account(
        VcsHostingProvider::GitHubEnterprise,
        "git.corp.example",
        "https://git.corp.example/api/v3",
        "corp-dev",
    );
    let ghes_page = parse_github_repos_page(&ghes_account, GHES_REPOS_JSON, &BTreeMap::new(), None)
        .expect("ghes page");
    assert_eq!(ghes_page.items.len(), 1);
    assert_eq!(
        ghes_page.items[0].clone_url_https.as_deref(),
        Some("https://git.corp.example/corp/payments-api.git")
    );
    assert_eq!(ghes_page.next_cursor, None);

    // GitLab user + nested groups + x-next-page
    let gl_user = parse_gitlab_user_json(GITLAB_USER_JSON).expect("gl user");
    assert_eq!(gl_user.username, "gl-alice");
    assert_eq!(gl_user.display_name.as_deref(), Some("Alice Example"));

    let gl_account = sample_account(
        VcsHostingProvider::GitLab,
        "gitlab.com",
        "https://gitlab.com/api/v4",
        "gl-alice",
    );
    let mut gl_headers = BTreeMap::new();
    gl_headers.insert("x-next-page".to_string(), "3".to_string());
    let gl_page = parse_gitlab_projects_page(&gl_account, GITLAB_PROJECTS_JSON, &gl_headers)
        .expect("gl page");
    assert_eq!(gl_page.items.len(), 2);
    assert_eq!(gl_page.items[0].owner, "acme/platform/finance");
    assert_eq!(gl_page.items[0].name, "billing-worker");
    assert_eq!(
        gl_page.items[0].full_name,
        "acme/platform/finance/billing-worker"
    );
    assert!(gl_page.items[0].is_private);
    assert!(!gl_page.items[0].is_fork);
    assert!(!gl_page.items[1].is_private);
    assert!(gl_page.items[1].is_fork);
    assert!(gl_page.items[1].is_archived);
    assert_eq!(gl_page.next_cursor.as_deref(), Some("3"));

    // URL builders
    assert!(
        build_repos_url("https://api.github.com", Some("2"))
            .expect("gh url")
            .contains("page=2")
    );
    let gl_url = build_projects_url("https://gitlab.com/api/v4", Some("billing"), Some("2"))
        .expect("gl url");
    assert!(gl_url.contains("membership=true"));
    assert!(gl_url.contains("order_by=last_activity_at"));
    assert!(gl_url.contains("search=billing"));
    assert!(gl_url.contains("page=2"));
    assert_eq!(
        parse_link_next_page(r#"<https://api.github.com/user/repos?page=4>; rel="next""#)
            .as_deref(),
        Some("4")
    );
}

#[test]
fn classifies_all_hosting_api_errors_including_sso_scope_and_rate_limit_reset() {
    let empty = BTreeMap::new();

    // 401 Unauthorized
    let e401 = classify_github_error(401, &empty, r#"{"message":"Bad credentials"}"#, None);
    assert_eq!(
        e401.message_key.as_deref(),
        Some("errors.hosting.unauthorized")
    );
    assert_eq!(e401.code, DcErrorCode::PermissionDenied);

    // 403 SAML SSO required
    let mut sso_headers = BTreeMap::new();
    sso_headers.insert(
        "x-github-sso".to_string(),
        "required; url=https://github.com/orgs/acme/sso".to_string(),
    );
    let e_sso = classify_github_error(
        403,
        &sso_headers,
        r#"{"message":"Resource protected by SAML"}"#,
        None,
    );
    assert_eq!(
        e_sso.message_key.as_deref(),
        Some("errors.hosting.ssoRequired")
    );

    // 403 Insufficient scope
    let e_scope = classify_github_error(
        403,
        &empty,
        r#"{"message":"Resource not accessible by PAT"}"#,
        None,
    );
    assert_eq!(
        e_scope.message_key.as_deref(),
        Some("errors.hosting.insufficientScope")
    );

    // 403 Rate limit with X-RateLimit-Reset
    let mut rl_headers = BTreeMap::new();
    rl_headers.insert("x-ratelimit-remaining".to_string(), "0".to_string());
    rl_headers.insert("x-ratelimit-reset".to_string(), "1800001234".to_string());
    let e_rl = classify_github_error(
        403,
        &rl_headers,
        r#"{"message":"API rate limit exceeded"}"#,
        None,
    );
    assert_eq!(
        e_rl.message_key.as_deref(),
        Some("errors.hosting.rateLimited")
    );
    assert_eq!(
        e_rl.params.get("resetAt").map(String::as_str),
        Some("1800001234")
    );

    // 404 NotFound
    let e404 = classify_github_error(404, &empty, r#"{"message":"Not Found"}"#, None);
    assert_eq!(e404.message_key.as_deref(), Some("errors.hosting.notFound"));
    assert_eq!(e404.code, DcErrorCode::NotFound);

    // GitLab 429 with Retry-After
    let mut gl_rl = BTreeMap::new();
    gl_rl.insert("retry-after".to_string(), "60".to_string());
    let gl_e429 = classify_gitlab_error(
        429,
        &gl_rl,
        r#"{"message":"Too many requests"}"#,
        Some(1000),
    );
    assert_eq!(
        gl_e429.message_key.as_deref(),
        Some("errors.hosting.rateLimited")
    );
    assert_eq!(
        gl_e429.params.get("resetAt").map(String::as_str),
        Some("1060")
    );

    // GitLab 401 & 403
    assert_eq!(
        classify_gitlab_error(401, &empty, r#"{"message":"401 Unauthorized"}"#, None)
            .message_key
            .as_deref(),
        Some("errors.hosting.unauthorized")
    );
    assert_eq!(
        classify_gitlab_error(403, &empty, r#"{"error":"insufficient_scope"}"#, None)
            .message_key
            .as_deref(),
        Some("errors.hosting.insufficientScope")
    );

    // Network failure
    let net_err = HostingFailureKind::Network.to_error("connect refused", None);
    assert_eq!(
        net_err.message_key.as_deref(),
        Some("errors.hosting.network")
    );
}

#[test]
fn validates_and_normalizes_server_urls_strictly() {
    // GitHub.com
    let gh = normalize_server_url(VcsHostingProvider::GitHub, None).expect("github");
    assert_eq!(gh.host, "github.com");
    assert_eq!(gh.api_base_url, "https://api.github.com");

    // GHE.com data residency tenant uses `api.<tenant>.ghe.com`
    let ghe_cloud = normalize_server_url(
        VcsHostingProvider::GitHubEnterprise,
        Some("https://acme.ghe.com"),
    )
    .expect("ghe.com");
    assert_eq!(ghe_cloud.host, "acme.ghe.com");
    assert_eq!(ghe_cloud.api_base_url, "https://api.acme.ghe.com");

    // Self-hosted GHES with optional base path and `:443` normalization
    let ghes = normalize_server_url(
        VcsHostingProvider::GitHubEnterprise,
        Some("https://Git.Corp.Example:443/ghe/"),
    )
    .expect("ghes");
    assert_eq!(ghes.host, "git.corp.example");
    assert_eq!(ghes.api_base_url, "https://git.corp.example/ghe/api/v3");

    // Loopback http:// allowed for local tests/instances
    let local_ghes = normalize_server_url(
        VcsHostingProvider::GitHubEnterprise,
        Some("http://127.0.0.1:45678"),
    )
    .expect("loopback http");
    assert_eq!(local_ghes.host, "127.0.0.1:45678");
    assert_eq!(local_ghes.api_base_url, "http://127.0.0.1:45678/api/v3");
    assert!(local_ghes.is_loopback);

    // GitLab default & scheme-less host
    let gl_default = normalize_server_url(VcsHostingProvider::GitLab, None).expect("gl default");
    assert_eq!(gl_default.host, "gitlab.com");
    assert_eq!(gl_default.api_base_url, "https://gitlab.com/api/v4");
    let gl_bare = normalize_server_url(VcsHostingProvider::GitLab, Some("gitlab.corp.example"))
        .expect("gl bare");
    assert_eq!(gl_bare.api_base_url, "https://gitlab.corp.example/api/v4");

    assert_eq!(
        token_creation_url_for_account(VcsHostingProvider::GitHub, None).as_deref(),
        Some("https://github.com/settings/tokens")
    );
    assert_eq!(
        token_creation_url_for_account(VcsHostingProvider::GitLab, Some("gitlab.com")).as_deref(),
        Some("https://gitlab.com/-/user_settings/personal_access_tokens")
    );

    // Rejected URLs: plain http for non-loopback (even LAN IPs!), userinfo, schemes, traversal, query
    for bad in [
        "",
        "http://git.corp.example",
        "http://192.168.1.5",
        "https://user:pass@git.corp.example",
        "https://token@git.corp.example",
        "ftp://git.corp.example",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "ext::sh -c id",
        "https://git.corp.example/foo/../bar",
        "https://git.corp.example/%2e%2e/admin",
        "https://git.corp.example?redirect=evil",
        "https://git.corp.example#frag",
        "https://-bad.example",
    ] {
        let err = normalize_server_url(VcsHostingProvider::GitHubEnterprise, Some(bad))
            .expect_err(&format!("expected rejection for {bad:?}"));
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.hosting.invalidServerUrl"),
            "wrong error key for {bad:?}"
        );
    }
}

struct FakeCliRunner {
    responses: BTreeMap<String, Option<CliOutput>>,
}

impl FakeCliRunner {
    fn new(entries: Vec<(&str, Option<CliOutput>)>) -> Self {
        Self {
            responses: entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        }
    }
}

impl CliRunner for FakeCliRunner {
    fn run(&self, program: &str, args: &[&str], _timeout: Duration) -> DcResult<Option<CliOutput>> {
        let key = format!("{program} {}", args.join(" "));
        Ok(self.responses.get(&key).cloned().flatten())
    }
}

#[test]
fn cli_discovery_parses_single_multi_enterprise_unauthenticated_and_missing_fixtures() {
    // 1. JSON multi-host + multi-account gh + JSON multi-host glab
    let gh_json = r#"{
      "hosts": {
        "github.com": [
          { "host": "github.com", "login": "alice", "active": true, "state": { "error": null } },
          { "host": "github.com", "login": "alice-work", "active": false, "state": "success" }
        ],
        "git.corp.example": [
          { "host": "git.corp.example", "login": "corp-alice", "active": true, "state": { "error": "expired" } }
        ]
      }
    }"#;
    let gh_accounts = parse_gh_auth_status_json(gh_json);
    assert_eq!(gh_accounts.len(), 3);
    assert_eq!(gh_accounts[0].provider, VcsHostingProvider::GitHub);
    assert_eq!(gh_accounts[0].username, "alice");
    assert_eq!(gh_accounts[0].state, VcsAccountState::Ok);
    assert_eq!(gh_accounts[1].username, "alice-work");
    assert_eq!(
        gh_accounts[2].provider,
        VcsHostingProvider::GitHubEnterprise
    );
    assert_eq!(gh_accounts[2].host, "git.corp.example");
    assert_eq!(gh_accounts[2].state, VcsAccountState::TokenInvalid);

    // 2. Plain-text fallback for older gh
    let gh_text = "\
github.com
  ✓ Logged in to github.com account octo (keyring)
  - Active account: true
  ✓ Logged in to github.com account second-user (keyring)

git.enterprise.local
  ✓ Logged in to git.enterprise.local account ent-dev (keyring)
";
    let parsed_gh_text = parse_gh_auth_status_text(gh_text);
    assert_eq!(parsed_gh_text.len(), 3);
    assert_eq!(
        parsed_gh_text[2].provider,
        VcsHostingProvider::GitHubEnterprise
    );
    assert_eq!(parsed_gh_text[2].host, "git.enterprise.local");

    // 3. GitLab JSON & text
    let glab_json = r#"[
      { "host": "gitlab.com", "username": "gl-one", "authenticated": true },
      { "host": "gitlab.corp.example", "username": "gl-corp", "authenticated": false }
    ]"#;
    let parsed_glab = parse_glab_auth_status_json(glab_json);
    assert_eq!(parsed_glab.len(), 2);
    assert_eq!(parsed_glab[0].state, VcsAccountState::Ok);
    assert_eq!(parsed_glab[1].state, VcsAccountState::TokenInvalid);

    let glab_text = "\
✓ Logged in to gitlab.com as gl-alice (/home/u/.config/glab-cli/config.yml)
✓ Logged in to gitlab.example.com as gl-bob (/home/u/.config/glab-cli/config.yml)
";
    let parsed_glab_text = parse_glab_auth_status_text(glab_text);
    assert_eq!(parsed_glab_text.len(), 2);
    assert_eq!(parsed_glab_text[0].username, "gl-alice");
    assert_eq!(parsed_glab_text[1].host, "gitlab.example.com");

    // 4. Unauthenticated / missing CLIs yield empty list without error
    let missing_runner = FakeCliRunner::new(vec![]);
    assert!(discover_cli_accounts_with(&missing_runner).is_empty());

    let unauth_runner = FakeCliRunner::new(vec![
        (
            "gh auth status --json hosts",
            Some(CliOutput {
                exit_code: Some(0),
                stdout: r#"{"hosts":{}}"#.to_string(),
                stderr: String::new(),
            }),
        ),
        (
            "gh auth status",
            Some(CliOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: "You are not logged into any GitHub hosts.".to_string(),
            }),
        ),
        (
            "glab auth status --all --output json",
            Some(CliOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: "No accounts configured".to_string(),
            }),
        ),
    ]);
    assert!(discover_cli_accounts_with(&unauth_runner).is_empty());

    // 5. On-demand token fetch via runner
    let token_runner = FakeCliRunner::new(vec![(
        "gh auth token --hostname github.com --user alice",
        Some(CliOutput {
            exit_code: Some(0),
            stdout: "gho_liveCliToken12345678901234567890\n".to_string(),
            stderr: String::new(),
        }),
    )]);
    let fetched = fetch_cli_token_with(&gh_accounts[0], &token_runner).expect("fetch");
    assert_eq!(
        fetched.as_deref(),
        Some("gho_liveCliToken12345678901234567890")
    );
}

struct FakeHostingApi {
    valid_token: String,
    user: HostingUser,
    repos: Vec<super::models::RemoteRepositorySummary>,
}

impl HostingApi for FakeHostingApi {
    fn fetch_current_user<'a>(
        &'a self,
        _provider: VcsHostingProvider,
        _api_base_url: &'a str,
        token: &'a str,
    ) -> BoxFuture<'a, DcResult<HostingUser>> {
        let ok = token == self.valid_token;
        let user = self.user.clone();
        Box::pin(async move {
            if ok {
                Ok(user)
            } else {
                Err(HostingFailureKind::Unauthorized.to_error("Bad credentials", None))
            }
        })
    }

    fn list_repositories<'a>(
        &'a self,
        _account: &'a VcsAccount,
        token: &'a str,
        _query: Option<&'a str>,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, DcResult<RemoteRepositoryPage>> {
        let ok = token == self.valid_token;
        let items = self.repos.clone();
        Box::pin(async move {
            if ok {
                Ok(RemoteRepositoryPage {
                    items,
                    next_cursor: None,
                    rate_limit_reset_at: None,
                })
            } else {
                Err(HostingFailureKind::Unauthorized.to_error("Bad credentials", None))
            }
        })
    }

    fn create_pull_request<'a>(
        &'a self,
        account: &'a VcsAccount,
        token: &'a str,
        params: &'a super::pr_create::HostingPullRequestApiParams,
    ) -> BoxFuture<'a, DcResult<super::pr_create::HostingCreatedPullRequest>> {
        let ok = token == self.valid_token;
        let provider = account.provider;
        let host = account.host.clone();
        let params = params.clone();
        Box::pin(async move {
            if ok {
                Ok(super::pr_create::HostingCreatedPullRequest {
                    provider,
                    number: 1,
                    title: params.title,
                    url: format!("https://{host}/{}/pull/1", params.repository_path),
                    head_branch: params.head_branch,
                    base_branch: params.base_branch,
                    draft: params.draft,
                    repository_path: params.repository_path,
                })
            } else {
                Err(HostingFailureKind::Unauthorized.to_error("Bad credentials", None))
            }
        })
    }
}

#[tokio::test]
async fn account_store_deduplicates_deletes_secret_and_never_writes_token_to_metadata() {
    let cfg = TempDir::new().expect("cfg");
    let secrets = InMemoryKeyringStore::new();
    let token = "ghp_SecretTokenNeverInMetadataFile99999";
    let api = FakeHostingApi {
        valid_token: token.to_string(),
        user: HostingUser {
            username: "octo".to_string(),
            display_name: Some("Octo".to_string()),
        },
        repos: Vec::new(),
    };
    let cli = FakeCliRunner::new(vec![]);

    // Invalid token rejected, nothing stored
    let err = add_token_account(
        cfg.path(),
        &secrets,
        &api,
        VcsHostingProvider::GitHub,
        None,
        "wrong-token",
    )
    .await
    .expect_err("wrong token must fail");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.hosting.unauthorized")
    );
    assert!(list_accounts(cfg.path()).expect("list").is_empty());

    // Valid token adds account
    let added = add_token_account(
        cfg.path(),
        &secrets,
        &api,
        VcsHostingProvider::GitHub,
        None,
        token,
    )
    .await
    .expect("add account");
    assert_eq!(added.username, "octo");
    assert_eq!(added.state, VcsAccountState::Ok);

    // Adding the same provider+host+username again deduplicates instead of creating a second row
    let _readded = add_token_account(
        cfg.path(),
        &secrets,
        &api,
        VcsHostingProvider::GitHub,
        None,
        token,
    )
    .await
    .expect("re-add");
    assert_eq!(list_accounts(cfg.path()).expect("list").len(), 1);

    // Metadata file on disk must NEVER contain the token
    let meta_raw =
        std::fs::read_to_string(cfg.path().join(VCS_ACCOUNTS_FILE_NAME)).expect("read meta");
    assert!(
        !meta_raw.contains(token),
        "metadata file leaked token: {meta_raw}"
    );
    let key = keyring_key_for_account(&added.id);
    assert_eq!(
        secrets.get_secret(&key).expect("secret").as_deref(),
        Some(token)
    );

    // Revalidate marks TokenInvalid if secret is revoked
    let revoked_api = FakeHostingApi {
        valid_token: "different-token".to_string(),
        user: api.user.clone(),
        repos: Vec::new(),
    };
    let revalidated = revalidate_account(cfg.path(), &secrets, &revoked_api, &cli, &added.id)
        .await
        .expect("revalidate");
    assert_eq!(revalidated.state, VcsAccountState::TokenInvalid);

    // Listing repos with invalid token updates state and returns Unauthorized
    let repo_err = list_repositories_for_account(
        cfg.path(),
        &secrets,
        &revoked_api,
        &cli,
        &added.id,
        None,
        None,
    )
    .await
    .expect_err("must fail");
    assert_eq!(
        repo_err.message_key.as_deref(),
        Some("errors.hosting.unauthorized")
    );

    // Remove deletes both metadata entry and keyring secret
    remove_account(cfg.path(), &secrets, &added.id).expect("remove");
    assert!(list_accounts(cfg.path()).expect("list").is_empty());
    assert_eq!(secrets.get_secret(&key).expect("secret gone"), None);

    // CLI account adoption stores NO secret in keyring
    let cli_with_gh = FakeCliRunner::new(vec![
        (
            "gh auth status --json hosts",
            Some(CliOutput {
                exit_code: Some(0),
                stdout: r#"{"hosts":{"github.com":[{"host":"github.com","login":"octo","active":true,"state":{"error":null}}]}}"#.to_string(),
                stderr: String::new(),
            }),
        ),
        (
            "gh auth token --hostname github.com --user octo",
            Some(CliOutput {
                exit_code: Some(0),
                stdout: format!("{token}\n"),
                stderr: String::new(),
            }),
        ),
    ]);
    let cli_acc = add_cli_account(
        cfg.path(),
        &api,
        &cli_with_gh,
        VcsHostingProvider::GitHub,
        "github.com",
        "octo",
    )
    .await
    .expect("add cli");
    assert_eq!(cli_acc.auth_source, VcsAuthSource::Cli);
    assert_eq!(
        secrets
            .get_secret(&keyring_key_for_account(&cli_acc.id))
            .expect("no secret"),
        None,
        "CLI account must NEVER store a token in the keyring"
    );
}

#[test]
fn git_auth_enforces_exact_host_and_scheme_and_keeps_token_out_of_config_values() {
    let creds = CloneHttpCredentials {
        scheme: "https".to_string(),
        host: "github.com".to_string(),
        username: "octo".to_string(),
        token: "ghp_SuperSecretTokenForGitAuthTest12345".to_string(),
    };

    assert!(credentials_match_url(
        &creds,
        "https://github.com/octo/repo.git"
    ));
    assert!(credentials_match_url(
        &creds,
        "https://GITHUB.COM:443/octo/repo.git"
    ));
    // Host mismatch, subdomain, plain http, SSH, embedded userinfo -> all rejected
    assert!(!credentials_match_url(
        &creds,
        "https://evil-github.com/octo/repo.git"
    ));
    assert!(!credentials_match_url(
        &creds,
        "https://api.github.com/octo/repo.git"
    ));
    assert!(!credentials_match_url(
        &creds,
        "http://github.com/octo/repo.git"
    ));
    assert!(!credentials_match_url(
        &creds,
        "git@github.com:octo/repo.git"
    ));
    assert!(!credentials_match_url(
        &creds,
        "https://other:pw@github.com/octo/repo.git"
    ));

    // Plain http non-loopback credentials are rejected even if scheme+host match
    let bad_http = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: "git.example.com".to_string(),
        username: "u".to_string(),
        token: "t".to_string(),
    };
    assert!(!credentials_match_url(
        &bad_http,
        "http://git.example.com/a/b.git"
    ));

    // Loopback http matches ONLY exact port
    let loopback = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: "127.0.0.1:41000".to_string(),
        username: "u".to_string(),
        token: "tok".to_string(),
    };
    assert!(credentials_match_url(
        &loopback,
        "http://127.0.0.1:41000/o/r.git"
    ));
    assert!(!credentials_match_url(
        &loopback,
        "http://127.0.0.1:41001/o/r.git"
    ));
    assert_eq!(
        clone_url_origin("https://github.com:443/a/b.git"),
        Some(("https".to_string(), "github.com".to_string()))
    );

    // GIT_CONFIG_VALUE_* never embeds the token; only DC_GIT_CRED_TOKEN carries it
    let env_pairs = build_git_credential_env(&creds, 1);
    assert!(env_pairs.contains(&("GIT_CONFIG_COUNT".to_string(), "3".to_string())));
    for (k, v) in &env_pairs {
        if k.starts_with("GIT_CONFIG_") {
            assert!(
                !v.contains(&creds.token),
                "GIT_CONFIG env {k} must never embed the token"
            );
        }
    }
}
