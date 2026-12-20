//! VCS Hosting Accounts, Repository Browser & Authenticated HTTPS Clone (`crates/dc-git`, Prompt 035).
//!
//! - Account metadata is persisted atomically in `<app_config_dir>/vcs-accounts.json` with ZERO
//!   tokens or secrets.
//! - Personal Access Tokens live exclusively in [`dc_core::SecretStore`] under the dedicated
//!   `dev.devcommander.vcs-tokens` keyring namespace.
//! - CLI-discovered accounts (`gh`, `glab`) store no secrets at all; tokens are fetched on-demand
//!   via the CLI and discarded immediately after use.
//! - Authenticated HTTPS clones pass credentials strictly process-locally via `GIT_CONFIG_COUNT`
//!   and a host-scoped credential helper (`credential.<origin>.helper`) — never in URL, `argv`,
//!   `.git/config`, logs, progress events, or error messages.

pub mod accounts;
pub mod cli_discovery;
pub mod git_auth;
pub mod github;
pub mod gitlab;
pub mod http_client;
pub mod models;
pub mod pr_create;

#[cfg(test)]
mod hardening_tests;
#[cfg(test)]
mod pr_create_tests;
#[cfg(test)]
mod tests;

use dc_core::{OsKeyringConfig, ServiceKeyringStore};

/// Dedicated OS keyring service namespace for VCS hosting Personal Access Tokens.
pub const VCS_KEYRING_SERVICE_NAME: &str = "dev.devcommander.vcs-tokens";

/// OS keyring configuration for VCS hosting tokens (reuses `dc_core::ServiceKeyringStore`).
pub const VCS_KEYRING_CONFIG: OsKeyringConfig = OsKeyringConfig {
    service_name: VCS_KEYRING_SERVICE_NAME,
    label_prefix: "Dev Commander VCS Token",
    windows_subdir: Some("vcs-tokens"),
};

/// Creates the production OS keyring store for VCS hosting tokens.
pub fn vcs_os_keyring_store() -> ServiceKeyringStore {
    ServiceKeyringStore::new(VCS_KEYRING_CONFIG)
}

pub use accounts::{
    VCS_ACCOUNTS_FILE_NAME, account_id_for, account_state_from_error, add_cli_account,
    add_token_account, apply_revalidation_outcome, keyring_key_for_account, list_accounts,
    list_repositories_for_account, persist_verified_cli_account, persist_verified_token_account,
    prepare_account_token_or_mark_missing, record_account_state, remove_account,
    resolve_account_and_token_for_api, resolve_clone_credentials_for_account,
    resolve_discovered_cli_account_and_token, revalidate_account, save_accounts,
};
pub use cli_discovery::{
    CliRunner, SystemCliRunner, discover_cli_accounts, discover_cli_accounts_with, fetch_cli_token,
    fetch_cli_token_with, parse_gh_auth_status_json, parse_gh_auth_status_text,
    parse_glab_auth_status_json, parse_glab_auth_status_text,
};
pub use git_auth::{
    CloneHttpCredentials, apply_process_local_git_credentials, build_git_credential_env,
    clone_url_origin, credentials_match_url,
};
pub use http_client::{BoxFuture, HostingApi, HostingUser, ReqwestHostingApi};
pub use models::{
    HostingFailureKind, NormalizedServerUrl, RemoteRepositoryPage, RemoteRepositorySummary,
    VcsAccount, VcsAccountState, VcsAuthSource, VcsHostingProvider, is_strict_loopback_host,
    normalize_server_url, token_creation_url_for_account,
};
pub use pr_create::{
    HostingCreatePullRequestRequest, HostingCreatedPullRequest, HostingPullRequestApiParams,
    HostingPullRequestContext, MatchedRemoteAccount, account_web_base_url,
    build_github_create_pr_payload, build_github_create_pr_url, build_gitlab_create_mr_payload,
    build_gitlab_create_mr_url, create_pull_request_for_account,
    detect_hosting_provider_from_accounts, format_gitlab_mr_title, match_remote_url_to_accounts,
    parse_github_create_pr_response, parse_gitlab_create_mr_response, prepare_pull_request_context,
    resolve_pr_target_for_account, should_update_account_state_on_pr_error,
    validate_pr_create_request,
};
