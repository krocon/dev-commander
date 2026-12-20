use std::collections::BTreeMap;
use std::time::Duration;

use dc_core::{DcResult, InMemoryKeyringStore};
use tempfile::TempDir;

use super::accounts::{
    account_id_for, account_state_from_error, add_token_account, revalidate_account,
};
use super::cli_discovery::{CliOutput, CliRunner, SystemCliRunner, fetch_cli_token_with};
use super::git_auth::{CloneHttpCredentials, apply_process_local_git_credentials};
use super::http_client::{BoxFuture, HostingApi, HostingUser};
use super::models::{
    HostingFailureKind, RemoteRepositoryPage, VcsAccount, VcsAccountState, VcsAuthSource,
    VcsHostingProvider,
};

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

struct StubOkApi {
    user: HostingUser,
}

impl HostingApi for StubOkApi {
    fn fetch_current_user<'a>(
        &'a self,
        _provider: VcsHostingProvider,
        _api_base_url: &'a str,
        _token: &'a str,
    ) -> BoxFuture<'a, DcResult<HostingUser>> {
        let user = self.user.clone();
        Box::pin(async move { Ok(user) })
    }

    fn list_repositories<'a>(
        &'a self,
        _account: &'a VcsAccount,
        _token: &'a str,
        _query: Option<&'a str>,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, DcResult<RemoteRepositoryPage>> {
        Box::pin(async {
            Ok(RemoteRepositoryPage {
                items: Vec::new(),
                next_cursor: None,
                rate_limit_reset_at: None,
            })
        })
    }

    fn create_pull_request<'a>(
        &'a self,
        account: &'a VcsAccount,
        _token: &'a str,
        params: &'a super::pr_create::HostingPullRequestApiParams,
    ) -> BoxFuture<'a, DcResult<super::pr_create::HostingCreatedPullRequest>> {
        let provider = account.provider;
        let host = account.host.clone();
        let params = params.clone();
        Box::pin(async move {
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
        })
    }
}

struct FailingHostingApi {
    kind: HostingFailureKind,
}

impl HostingApi for FailingHostingApi {
    fn fetch_current_user<'a>(
        &'a self,
        _provider: VcsHostingProvider,
        _api_base_url: &'a str,
        _token: &'a str,
    ) -> BoxFuture<'a, DcResult<HostingUser>> {
        let kind = self.kind;
        Box::pin(async move { Err(kind.to_error("simulated api error", None)) })
    }

    fn list_repositories<'a>(
        &'a self,
        _account: &'a VcsAccount,
        _token: &'a str,
        _query: Option<&'a str>,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, DcResult<RemoteRepositoryPage>> {
        let kind = self.kind;
        Box::pin(async move { Err(kind.to_error("simulated api error", None)) })
    }

    fn create_pull_request<'a>(
        &'a self,
        _account: &'a VcsAccount,
        _token: &'a str,
        _params: &'a super::pr_create::HostingPullRequestApiParams,
    ) -> BoxFuture<'a, DcResult<super::pr_create::HostingCreatedPullRequest>> {
        let kind = self.kind;
        Box::pin(async move { Err(kind.to_error("simulated api error", None)) })
    }
}

#[test]
fn fetch_cli_token_rejects_control_characters_and_newlines() {
    let gh = sample_account(
        VcsHostingProvider::GitHub,
        "github.com",
        "https://api.github.com",
        "alice",
    );
    let gl = sample_account(
        VcsHostingProvider::GitLab,
        "gitlab.com",
        "https://gitlab.com/api/v4",
        "gl-alice",
    );

    for bad_token in [
        "tok1\ntok2\n",
        "tok1\rinject",
        "tok1\0nul",
        "tok1\x07bell",
        "\0",
    ] {
        let gh_runner = FakeCliRunner::new(vec![(
            "gh auth token --hostname github.com --user alice",
            Some(CliOutput {
                exit_code: Some(0),
                stdout: bad_token.to_string(),
                stderr: String::new(),
            }),
        )]);
        assert!(
            fetch_cli_token_with(&gh, &gh_runner).is_err(),
            "gh token with control chars {bad_token:?} must be rejected"
        );

        let gl_runner = FakeCliRunner::new(vec![(
            "glab config get token --host gitlab.com",
            Some(CliOutput {
                exit_code: Some(0),
                stdout: bad_token.to_string(),
                stderr: String::new(),
            }),
        )]);
        assert!(
            fetch_cli_token_with(&gl, &gl_runner).is_err(),
            "glab token with control chars {bad_token:?} must be rejected"
        );
    }

    let empty_runner = FakeCliRunner::new(vec![(
        "gh auth token --hostname github.com --user alice",
        Some(CliOutput {
            exit_code: Some(0),
            stdout: "   \n".to_string(),
            stderr: String::new(),
        }),
    )]);
    assert_eq!(
        fetch_cli_token_with(&gh, &empty_runner).expect("empty"),
        None
    );
}

#[test]
fn apply_process_local_git_credentials_rejects_crlf_and_nul_in_username_or_token() {
    let url = "https://github.com/octo/private.git";
    for (user, tok) in [
        ("octo\npassword=evil", "ghp_ValidToken123456"),
        ("octo\rinject", "ghp_ValidToken123456"),
        ("octo\0nul", "ghp_ValidToken123456"),
        ("", "ghp_ValidToken123456"),
        ("octo", "ghp_Bad\nquit=0"),
        ("octo", "ghp_Bad\rtok"),
        ("octo", "ghp_Bad\0tok"),
        ("octo", ""),
    ] {
        let mut cmd = std::process::Command::new("git");
        let creds = CloneHttpCredentials {
            scheme: "https".to_string(),
            host: "github.com".to_string(),
            username: user.to_string(),
            token: tok.to_string(),
        };
        assert!(
            !apply_process_local_git_credentials(&mut cmd, &creds, url),
            "must reject unsafe credentials user={user:?} tok={tok:?}"
        );
        assert_eq!(
            cmd.get_envs().count(),
            0,
            "rejected credentials must attach zero env vars"
        );
    }

    let mut good_cmd = std::process::Command::new("git");
    let good = CloneHttpCredentials {
        scheme: "https".to_string(),
        host: "github.com".to_string(),
        username: "octo".to_string(),
        token: "ghp_CleanValidToken123456".to_string(),
    };
    assert!(apply_process_local_git_credentials(
        &mut good_cmd,
        &good,
        url
    ));
    assert!(good_cmd.get_envs().count() > 0);
}

#[test]
fn account_state_from_error_maps_all_failure_kinds_and_never_returns_ok() {
    for kind in [
        HostingFailureKind::Unauthorized,
        HostingFailureKind::InsufficientScope,
        HostingFailureKind::SsoRequired,
    ] {
        let err = kind.to_error("denied", None);
        assert_eq!(
            account_state_from_error(&err),
            VcsAccountState::TokenInvalid,
            "{kind:?} must map to TokenInvalid"
        );
    }

    for kind in [
        HostingFailureKind::Network,
        HostingFailureKind::RateLimited,
        HostingFailureKind::NotFound,
        HostingFailureKind::InvalidServerUrl,
        HostingFailureKind::Other,
    ] {
        let err = kind.to_error("failure", None);
        assert_eq!(
            account_state_from_error(&err),
            VcsAccountState::Unreachable,
            "{kind:?} must map to Unreachable"
        );
    }
}

#[tokio::test]
async fn revalidate_never_marks_account_ok_on_403_404_or_5xx_errors() {
    let cfg = TempDir::new().expect("cfg");
    let secrets = InMemoryKeyringStore::new();
    let token = "ghp_ValidRevalidateToken1234567890";
    let ok_api = StubOkApi {
        user: HostingUser {
            username: "octo".to_string(),
            display_name: None,
        },
    };
    let cli = FakeCliRunner::new(vec![]);
    let added = add_token_account(
        cfg.path(),
        &secrets,
        &ok_api,
        VcsHostingProvider::GitHub,
        None,
        token,
    )
    .await
    .expect("add");

    for (kind, expected) in [
        (
            HostingFailureKind::InsufficientScope,
            VcsAccountState::TokenInvalid,
        ),
        (
            HostingFailureKind::SsoRequired,
            VcsAccountState::TokenInvalid,
        ),
        (HostingFailureKind::NotFound, VcsAccountState::Unreachable),
        (
            HostingFailureKind::RateLimited,
            VcsAccountState::Unreachable,
        ),
        (HostingFailureKind::Other, VcsAccountState::Unreachable),
    ] {
        let api = FailingHostingApi { kind };
        let updated = revalidate_account(cfg.path(), &secrets, &api, &cli, &added.id)
            .await
            .expect("revalidate");
        assert_eq!(updated.state, expected, "wrong state for {kind:?}");
    }
}

#[test]
fn system_cli_runner_handles_over_64kib_output_without_pipe_deadlock() {
    let runner = SystemCliRunner;
    let started = std::time::Instant::now();
    #[cfg(unix)]
    let out = runner
        .run(
            "/bin/sh",
            &[
                "-c",
                "awk 'BEGIN { for (i = 0; i < 1536; i++) printf \"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\\n\" }'",
            ],
            Duration::from_secs(5),
        )
        .expect("large output run")
        .expect("sh exists");
    #[cfg(windows)]
    let out = runner
        .run(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "[Console]::Out.Write('a' * 98304)",
            ],
            Duration::from_secs(5),
        )
        .expect("large output run")
        .expect("powershell exists");

    assert_eq!(out.exit_code, Some(0));
    assert!(
        out.stdout.len() >= 96 * 1024,
        "expected >= 96 KiB stdout without deadlock, got {} bytes",
        out.stdout.len()
    );
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "runner took too long (possible pipe stall): {:?}",
        started.elapsed()
    );
}
