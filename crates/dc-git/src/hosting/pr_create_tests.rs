//! Unit & real local loopback HTTP server tests for In-IDE PR/MR creation (`hosting::pr_create`).

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dc_core::{DcErrorCode, DcResult, InMemoryKeyringStore, SecretStore};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::pr::PullRequestProvider;
use crate::repo::GitRepo;

use super::accounts::{account_id_for, keyring_key_for_account, list_accounts, save_accounts};
use super::cli_discovery::{CliOutput, CliRunner};
use super::http_client::{HostingApi, ReqwestHostingApi};
use super::models::{VcsAccount, VcsAccountState, VcsAuthSource, VcsHostingProvider};
use super::pr_create::{
    HostingCreatePullRequestRequest, HostingPullRequestApiParams, build_github_create_pr_url,
    build_gitlab_create_mr_url, create_pull_request_for_account,
    detect_hosting_provider_from_accounts, format_gitlab_mr_title, match_remote_url_to_accounts,
    prepare_pull_request_context,
};

#[derive(Debug, Clone)]
struct CapturedHttpRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

#[derive(Debug, Clone)]
struct StubHttpResponse {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: String,
}

struct LoopbackServer {
    port: u16,
    requests: Arc<Mutex<Vec<CapturedHttpRequest>>>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn start_loopback_server<F>(handler: F) -> LoopbackServer
where
    F: Fn(&CapturedHttpRequest) -> StubHttpResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    let requests = Arc::new(Mutex::new(Vec::<CapturedHttpRequest>::new()));
    let captured_ref = Arc::clone(&requests);
    let handler = Arc::new(handler);

    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let captured_ref = Arc::clone(&captured_ref);
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let mut header_end: Option<usize> = None;
                let mut content_len: usize = 0;

                loop {
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if header_end.is_none()
                        && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let head_text = String::from_utf8_lossy(&raw[..pos]);
                        for line in head_text.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && raw.len() >= end + content_len
                    {
                        break;
                    }
                }

                let Some(end) = header_end else {
                    return;
                };
                let head_text = String::from_utf8_lossy(&raw[..end - 4]);
                let mut lines = head_text.lines();
                let request_line = lines.next().unwrap_or_default();
                let mut rl_parts = request_line.split_whitespace();
                let method = rl_parts.next().unwrap_or_default().to_string();
                let path = rl_parts.next().unwrap_or_default().to_string();
                let mut headers = BTreeMap::new();
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
                let body = String::from_utf8_lossy(&raw[end..raw.len().min(end + content_len)])
                    .into_owned();
                let req = CapturedHttpRequest {
                    method,
                    path,
                    headers,
                    body,
                };
                captured_ref.lock().expect("lock").push(req.clone());

                let resp = handler(&req);
                let mut wire = format!(
                    "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    resp.status,
                    resp.reason,
                    resp.body.len()
                );
                for (k, v) in &resp.headers {
                    wire.push_str(&format!("{k}: {v}\r\n"));
                }
                wire.push_str("\r\n");
                let _ = stream.write_all(wire.as_bytes()).await;
                let _ = stream.write_all(resp.body.as_bytes()).await;
                let _ = stream.flush().await;
            });
        }
    });

    LoopbackServer {
        port,
        requests,
        handle,
    }
}

struct NoopCliRunner;

impl CliRunner for NoopCliRunner {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _timeout: Duration,
    ) -> DcResult<Option<CliOutput>> {
        Ok(None)
    }
}

fn init_test_repo(remote_url: &str) -> (TempDir, GitRepo) {
    let dir = TempDir::new().expect("tempdir");
    let repo = GitRepo::init(dir.path()).expect("init");
    for (k, v) in [
        ("user.name", "PR Tester"),
        ("user.email", "pr@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        assert!(
            Command::new("git")
                .args(["config", k, v])
                .current_dir(dir.path())
                .status()
                .expect("git config")
                .success()
        );
    }
    let _ = Command::new("git")
        .args(["symbolic-ref", "HEAD", "refs/heads/main"])
        .current_dir(dir.path())
        .status();
    fs::write(dir.path().join("README.md"), "# demo\n").expect("write");
    repo.stage_file("README.md").expect("stage");
    repo.commit("chore: initial", false).expect("commit");
    repo.add_remote("origin", remote_url).expect("add remote");
    repo.create_branch("feat/in-ide-pr", None, true)
        .expect("create feature branch");
    fs::write(dir.path().join("feature.txt"), "hello\n").expect("write feature");
    repo.stage_file("feature.txt").expect("stage feature");
    repo.commit("feat: implement PR dialog", false)
        .expect("commit feature");
    (dir, repo)
}

fn account_for(
    provider: VcsHostingProvider,
    host: &str,
    api_base_url: &str,
    username: &str,
) -> VcsAccount {
    VcsAccount {
        id: account_id_for(provider, host, username),
        provider,
        host: host.to_string(),
        api_base_url: api_base_url.to_string(),
        username: username.to_string(),
        display_name: None,
        auth_source: VcsAuthSource::Token,
        state: VcsAccountState::Ok,
    }
}

#[test]
fn matches_remotes_across_github_ghes_gitlab_nested_and_base_paths() {
    let gh = account_for(
        VcsHostingProvider::GitHub,
        "github.com",
        "https://api.github.com",
        "octo",
    );
    let ghes = account_for(
        VcsHostingProvider::GitHubEnterprise,
        "git.corp.example:8443",
        "https://git.corp.example:8443/ghe/api/v3",
        "corp-dev",
    );
    let gl = account_for(
        VcsHostingProvider::GitLab,
        "gitlab.example.com",
        "https://gitlab.example.com/gitlab/api/v4",
        "gl-dev",
    );
    let accounts = vec![gh.clone(), ghes.clone(), gl.clone()];

    // GitHub SCP & HTTPS
    let gh_hits = match_remote_url_to_accounts("git@github.com:octo/dev-commander.git", &accounts);
    assert_eq!(gh_hits.len(), 1);
    assert_eq!(gh_hits[0].account.id, gh.id);
    assert_eq!(gh_hits[0].repository_path, "octo/dev-commander");
    assert_eq!(
        gh_hits[0].repo_web_url,
        "https://github.com/octo/dev-commander"
    );

    // GHES custom port + base path stripped cleanly
    let ghes_hits =
        match_remote_url_to_accounts("https://git.corp.example:8443/ghe/team/app.git", &accounts);
    assert_eq!(ghes_hits.len(), 1);
    assert_eq!(ghes_hits[0].account.id, ghes.id);
    assert_eq!(ghes_hits[0].repository_path, "team/app");
    assert_eq!(
        ghes_hits[0].repo_web_url,
        "https://git.corp.example:8443/ghe/team/app"
    );

    // Wrong port on HTTP(S) must NOT match GHES account
    assert!(
        match_remote_url_to_accounts("https://git.corp.example:9443/ghe/team/app.git", &accounts)
            .is_empty()
    );

    // GitLab nested groups + base path stripped
    let gl_hits = match_remote_url_to_accounts(
        "https://gitlab.example.com/gitlab/org/platform/sub/service.git",
        &accounts,
    );
    assert_eq!(gl_hits.len(), 1);
    assert_eq!(gl_hits[0].account.id, gl.id);
    assert_eq!(gl_hits[0].repository_path, "org/platform/sub/service");
    assert_eq!(
        gl_hits[0].repo_web_url,
        "https://gitlab.example.com/gitlab/org/platform/sub/service"
    );

    // URL builders
    assert_eq!(
        build_github_create_pr_url("https://api.github.com", "octo/dev-commander").expect("url"),
        "https://api.github.com/repos/octo/dev-commander/pulls"
    );
    assert_eq!(
        build_github_create_pr_url("https://api.acme.ghe.com", "team/app").expect("ghe url"),
        "https://api.acme.ghe.com/repos/team/app/pulls"
    );
    assert_eq!(
        build_gitlab_create_mr_url(
            "https://gitlab.example.com/gitlab/api/v4",
            "org/platform/service"
        )
        .expect("gl url"),
        "https://gitlab.example.com/gitlab/api/v4/projects/org%2Fplatform%2Fservice/merge_requests"
    );

    // GitLab Draft title prefixing (no double prefix!)
    assert_eq!(format_gitlab_mr_title("Add feature", false), "Add feature");
    assert_eq!(
        format_gitlab_mr_title("Add feature", true),
        "Draft: Add feature"
    );
    assert_eq!(
        format_gitlab_mr_title("Draft: Add feature", true),
        "Draft: Add feature"
    );
    assert_eq!(
        format_gitlab_mr_title("draft: Already draft", true),
        "draft: Already draft"
    );
}

#[tokio::test]
async fn creates_github_ghes_pull_request_and_draft_against_loopback_server() {
    let token = "ghp_LoopbackCreatePrSecret9876543210";
    let server = start_loopback_server(move |req| {
        if req.method == "POST" && req.path == "/api/v3/repos/octo/demo-app/pulls" {
            let auth = req.headers.get("authorization").map(String::as_str);
            if auth != Some(&format!("Bearer {token}")) {
                return StubHttpResponse {
                    status: 401,
                    reason: "Unauthorized",
                    headers: vec![("Content-Type".into(), "application/json".into())],
                    body: r#"{"message":"Bad credentials"}"#.into(),
                };
            }
            let payload: serde_json::Value = serde_json::from_str(&req.body).expect("json body");
            let draft = payload["draft"].as_bool().unwrap_or(false);
            let title = payload["title"].as_str().unwrap_or("");
            let host = req
                .headers
                .get("host")
                .cloned()
                .unwrap_or_else(|| "127.0.0.1".into());
            return StubHttpResponse {
                status: 201,
                reason: "Created",
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: serde_json::json!({
                    "number": 42,
                    "title": title,
                    "html_url": format!("http://{host}/octo/demo-app/pull/42"),
                    "draft": draft,
                })
                .to_string(),
            };
        }
        StubHttpResponse {
            status: 404,
            reason: "Not Found",
            headers: vec![],
            body: r#"{"message":"Not Found"}"#.into(),
        }
    })
    .await;

    let host = format!("127.0.0.1:{}", server.port);
    let remote_url = format!("http://{host}/octo/demo-app.git");
    let (_repo_dir, repo) = init_test_repo(&remote_url);
    let cfg = TempDir::new().expect("cfg");
    let secrets = InMemoryKeyringStore::new();
    let acc = account_for(
        VcsHostingProvider::GitHubEnterprise,
        &host,
        &format!("http://{host}/api/v3"),
        "octo",
    );
    save_accounts(cfg.path(), std::slice::from_ref(&acc)).expect("save accounts");
    secrets
        .set_secret(&keyring_key_for_account(&acc.id), token)
        .expect("set secret");

    // Provider detection from accounts works even on raw IP loopback host
    assert_eq!(
        detect_hosting_provider_from_accounts(&repo, std::slice::from_ref(&acc)),
        Some(PullRequestProvider::GitHub)
    );

    // Context preparation
    let ctx = prepare_pull_request_context(&repo, std::slice::from_ref(&acc))
        .expect("prepare")
        .expect("matched context");
    assert_eq!(ctx.repository_path, "octo/demo-app");
    assert_eq!(ctx.current_branch.as_deref(), Some("feat/in-ide-pr"));
    assert_eq!(ctx.default_base_branch.as_deref(), Some("main"));
    assert_eq!(
        ctx.suggested_title.as_deref(),
        Some("feat: implement PR dialog")
    );
    assert!(ctx.candidate_branches.contains(&"main".to_string()));
    assert!(
        ctx.candidate_branches
            .contains(&"feat/in-ide-pr".to_string())
    );

    // Create Draft PR over real ReqwestHostingApi
    let api = ReqwestHostingApi::new().expect("reqwest api");
    let created = create_pull_request_for_account(
        cfg.path(),
        &secrets,
        &api,
        &NoopCliRunner,
        &HostingCreatePullRequestRequest {
            repo_path: repo.root().to_string_lossy().into_owned(),
            account_id: acc.id.clone(),
            remote_name: Some("origin".to_string()),
            title: "Implement In-IDE PR Creation".to_string(),
            description: "Adds real GitHub/GHES/GitLab creation.".to_string(),
            head_branch: "feat/in-ide-pr".to_string(),
            base_branch: "main".to_string(),
            draft: true,
        },
    )
    .await
    .expect("create draft PR");

    assert_eq!(created.number, 42);
    assert_eq!(created.provider, VcsHostingProvider::GitHubEnterprise);
    assert!(created.draft);
    assert_eq!(created.url, format!("http://{host}/octo/demo-app/pull/42"));
    assert_eq!(created.repository_path, "octo/demo-app");
    assert!(!format!("{created:?}").contains(token));

    let reqs = server.requests.lock().expect("reqs");
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].headers.get("accept").map(String::as_str),
        Some("application/vnd.github+json")
    );
    assert_eq!(
        reqs[0]
            .headers
            .get("x-github-api-version")
            .map(String::as_str),
        Some("2022-11-28")
    );
    let sent: serde_json::Value = serde_json::from_str(&reqs[0].body).expect("sent json");
    assert_eq!(sent["head"], "feat/in-ide-pr");
    assert_eq!(sent["base"], "main");
    assert_eq!(sent["draft"], true);
    assert_eq!(sent["body"], "Adds real GitHub/GHES/GitLab creation.");
}

#[tokio::test]
async fn creates_gitlab_merge_request_with_nested_group_and_draft_prefix() {
    let token = "glpat-LoopbackGitLabMrToken123456";
    let server = start_loopback_server(move |req| {
        if req.method == "POST"
            && req.path == "/api/v4/projects/acme%2Fplatform%2Fide/merge_requests"
        {
            let auth = req.headers.get("authorization").map(String::as_str);
            if auth != Some(&format!("Bearer {token}")) {
                return StubHttpResponse {
                    status: 401,
                    reason: "Unauthorized",
                    headers: vec![("Content-Type".into(), "application/json".into())],
                    body: r#"{"message":"401 Unauthorized"}"#.into(),
                };
            }
            let payload: serde_json::Value = serde_json::from_str(&req.body).expect("json body");
            let title = payload["title"].as_str().unwrap_or("");
            let host = req
                .headers
                .get("host")
                .cloned()
                .unwrap_or_else(|| "127.0.0.1".into());
            return StubHttpResponse {
                status: 201,
                reason: "Created",
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: serde_json::json!({
                    "iid": 17,
                    "title": title,
                    "web_url": format!("http://{host}/acme/platform/ide/-/merge_requests/17"),
                    "draft": title.starts_with("Draft: "),
                })
                .to_string(),
            };
        }
        StubHttpResponse {
            status: 404,
            reason: "Not Found",
            headers: vec![],
            body: r#"{"message":"404 Project Not Found"}"#.into(),
        }
    })
    .await;

    let host = format!("127.0.0.1:{}", server.port);
    let remote_url = format!("http://{host}/acme/platform/ide.git");
    let (_repo_dir, repo) = init_test_repo(&remote_url);
    let cfg = TempDir::new().expect("cfg");
    let secrets = InMemoryKeyringStore::new();
    let acc = account_for(
        VcsHostingProvider::GitLab,
        &host,
        &format!("http://{host}/api/v4"),
        "gl-octo",
    );
    save_accounts(cfg.path(), std::slice::from_ref(&acc)).expect("save accounts");
    secrets
        .set_secret(&keyring_key_for_account(&acc.id), token)
        .expect("set secret");

    let api = ReqwestHostingApi::new().expect("reqwest api");
    let created = create_pull_request_for_account(
        cfg.path(),
        &secrets,
        &api,
        &NoopCliRunner,
        &HostingCreatePullRequestRequest {
            repo_path: repo.root().to_string_lossy().into_owned(),
            account_id: acc.id.clone(),
            remote_name: None,
            title: "Add GitLab MR creation".to_string(),
            description: "Nested group MR body".to_string(),
            head_branch: "feat/in-ide-pr".to_string(),
            base_branch: "main".to_string(),
            draft: true,
        },
    )
    .await
    .expect("create gitlab draft MR");

    assert_eq!(created.number, 17);
    assert_eq!(created.provider, VcsHostingProvider::GitLab);
    assert!(created.draft);
    assert_eq!(created.title, "Draft: Add GitLab MR creation");
    assert_eq!(
        created.url,
        format!("http://{host}/acme/platform/ide/-/merge_requests/17")
    );
    assert!(!format!("{created:?}").contains(token));

    let reqs = server.requests.lock().expect("reqs");
    assert_eq!(reqs.len(), 1);
    let sent: serde_json::Value = serde_json::from_str(&reqs[0].body).expect("sent json");
    assert_eq!(sent["source_branch"], "feat/in-ide-pr");
    assert_eq!(sent["target_branch"], "main");
    assert_eq!(sent["title"], "Draft: Add GitLab MR creation");
    assert_eq!(sent["description"], "Nested group MR body");
}

#[tokio::test]
async fn maps_401_422_errors_preserves_account_health_on_422_and_never_leaks_tokens() {
    let custom_secret = "custom-unprefixed-ghes-secret-XYZ987654";
    let server = start_loopback_server(move |req| {
        if req.body.contains("trigger-401") {
            return StubHttpResponse {
                status: 401,
                reason: "Unauthorized",
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: format!(r#"{{"message":"Bad credentials for {custom_secret}"}}"#),
            };
        }
        StubHttpResponse {
            status: 422,
            reason: "Unprocessable Entity",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: format!(
                r#"{{"message":"Validation Failed","errors":[{{"resource":"PullRequest","code":"custom","message":"A pull request already exists (echo {custom_secret})"}}]}}"#
            ),
        }
    })
    .await;

    let host = format!("127.0.0.1:{}", server.port);
    let remote_url = format!("http://{host}/octo/demo-app.git");
    let (_repo_dir, repo) = init_test_repo(&remote_url);
    let cfg = TempDir::new().expect("cfg");
    let secrets = InMemoryKeyringStore::new();
    let acc = account_for(
        VcsHostingProvider::GitHubEnterprise,
        &host,
        &format!("http://{host}/api/v3"),
        "octo",
    );
    save_accounts(cfg.path(), std::slice::from_ref(&acc)).expect("save");
    secrets
        .set_secret(&keyring_key_for_account(&acc.id), custom_secret)
        .expect("set secret");
    let api = ReqwestHostingApi::new().expect("api");

    // 1. 422 duplicate PR -> ValidationFailed, token scrubbed, account stays Ok
    let err_422 = create_pull_request_for_account(
        cfg.path(),
        &secrets,
        &api,
        &NoopCliRunner,
        &HostingCreatePullRequestRequest {
            repo_path: repo.root().to_string_lossy().into_owned(),
            account_id: acc.id.clone(),
            remote_name: None,
            title: "Duplicate PR".to_string(),
            description: String::new(),
            head_branch: "feat/in-ide-pr".to_string(),
            base_branch: "main".to_string(),
            draft: false,
        },
    )
    .await
    .expect_err("422 must fail");
    assert_eq!(err_422.code, DcErrorCode::InvalidInput);
    assert_eq!(
        err_422.message_key.as_deref(),
        Some("errors.hosting.validationFailed")
    );
    assert!(err_422.message.contains("A pull request already exists"));
    assert!(
        !format!("{err_422:?}").contains(custom_secret),
        "token leaked in 422 error: {err_422:?}"
    );
    assert_eq!(
        list_accounts(cfg.path()).expect("list")[0].state,
        VcsAccountState::Ok,
        "422 validation error must NOT mark account TokenInvalid"
    );

    // 2. 401 unauthorized -> Unauthorized, token scrubbed, account marked TokenInvalid
    let err_401 = create_pull_request_for_account(
        cfg.path(),
        &secrets,
        &api,
        &NoopCliRunner,
        &HostingCreatePullRequestRequest {
            repo_path: repo.root().to_string_lossy().into_owned(),
            account_id: acc.id.clone(),
            remote_name: None,
            title: "trigger-401".to_string(),
            description: String::new(),
            head_branch: "feat/in-ide-pr".to_string(),
            base_branch: "main".to_string(),
            draft: false,
        },
    )
    .await
    .expect_err("401 must fail");
    assert_eq!(err_401.code, DcErrorCode::PermissionDenied);
    assert_eq!(
        err_401.message_key.as_deref(),
        Some("errors.hosting.unauthorized")
    );
    assert!(
        !format!("{err_401:?}").contains(custom_secret),
        "token leaked in 401 error: {err_401:?}"
    );
    assert_eq!(
        list_accounts(cfg.path()).expect("list")[0].state,
        VcsAccountState::TokenInvalid
    );
}

#[tokio::test]
async fn blocks_cross_host_redirects_without_leaking_auth_headers_and_rejects_foreign_html_url() {
    let token = "ghp_NeverLeakAcrossRedirect1234567890";

    // Victim sink server on a separate port — MUST receive 0 requests!
    let sink = start_loopback_server(|_| StubHttpResponse {
        status: 200,
        reason: "OK",
        headers: vec![],
        body: "{}".into(),
    })
    .await;
    let sink_port = sink.port;

    // Redirecting server pointing at sink_port (cross-origin!)
    let redirector = start_loopback_server(move |req| {
        if req.body.contains("foreign-url") {
            return StubHttpResponse {
                status: 201,
                reason: "Created",
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: serde_json::json!({
                    "number": 99,
                    "title": "Phishing URL",
                    "html_url": "https://evil.example/steal/pull/99",
                    "draft": false,
                })
                .to_string(),
            };
        }
        StubHttpResponse {
            status: 307,
            reason: "Temporary Redirect",
            headers: vec![(
                "Location".into(),
                format!("http://127.0.0.1:{sink_port}/steal-token"),
            )],
            body: String::new(),
        }
    })
    .await;

    let host = format!("127.0.0.1:{}", redirector.port);
    let acc = account_for(
        VcsHostingProvider::GitHubEnterprise,
        &host,
        &format!("http://{host}/api/v3"),
        "octo",
    );
    let api = ReqwestHostingApi::new().expect("api");

    // 1. Cross-origin 307 redirect must be blocked
    let redirect_err = api
        .create_pull_request(
            &acc,
            token,
            &HostingPullRequestApiParams {
                repository_path: "octo/demo".to_string(),
                title: "Redirect test".to_string(),
                description: String::new(),
                head_branch: "feat".to_string(),
                base_branch: "main".to_string(),
                draft: false,
            },
        )
        .await
        .expect_err("cross-origin redirect must be blocked");
    assert_eq!(
        redirect_err.message_key.as_deref(),
        Some("errors.hosting.network")
    );
    assert!(!format!("{redirect_err:?}").contains(token));
    assert!(
        sink.requests.lock().expect("sink").is_empty(),
        "cross-origin redirect target MUST receive zero requests and zero auth headers"
    );

    // 2. Foreign `html_url` returned by compromised server must be rejected
    let foreign_err = api
        .create_pull_request(
            &acc,
            token,
            &HostingPullRequestApiParams {
                repository_path: "octo/demo".to_string(),
                title: "foreign-url".to_string(),
                description: String::new(),
                head_branch: "feat".to_string(),
                base_branch: "main".to_string(),
                draft: false,
            },
        )
        .await
        .expect_err("foreign html_url must be rejected");
    assert_eq!(
        foreign_err.message_key.as_deref(),
        Some("errors.hosting.other")
    );
    assert!(!format!("{foreign_err:?}").contains(token));
}
