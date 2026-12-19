//! Persistent metadata store & operations for VCS hosting accounts (`vcs-accounts.json`).
//!
//! SECURITY INVARIANT: `vcs-accounts.json` stores ONLY non-secret metadata (`VcsAccount`).
//! Personal Access Tokens live exclusively in [`SecretStore`] (`dev.devcommander.vcs-tokens`),
//! and CLI accounts store no token at all.

use std::path::Path;

use dc_core::{
    DcError, DcErrorCode, DcResult, SecretStore, atomic_write_json, read_json_optional,
    validate_secret_value,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::cli_discovery::{CliRunner, discover_cli_accounts_with, fetch_cli_token_with};
use super::git_auth::CloneHttpCredentials;
use super::http_client::{HostingApi, HostingUser};
use super::models::{
    HostingFailureKind, NormalizedServerUrl, RemoteRepositoryPage, VcsAccount, VcsAccountState,
    VcsAuthSource, VcsHostingProvider, normalize_server_url,
};

/// Metadata file in the app configuration directory (never synced, never holds tokens).
pub const VCS_ACCOUNTS_FILE_NAME: &str = "vcs-accounts.json";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AccountsFile {
    accounts: Vec<VcsAccount>,
}

/// Deterministic, deduplicating identifier for `(provider, host, username)`.
pub fn account_id_for(provider: VcsHostingProvider, host: &str, username: &str) -> String {
    format!(
        "{}:{}:{}",
        provider.slug(),
        host.trim().to_ascii_lowercase(),
        username.trim().to_ascii_lowercase()
    )
}

/// Deterministic safe keyring account key (`vcs-<24 hex chars>`) derived from `account_id`.
pub fn keyring_key_for_account(account_id: &str) -> String {
    let digest = Sha256::digest(account_id.as_bytes());
    let hex = dc_core::encode_hex_lower(&digest);
    format!("vcs-{}", &hex[..24])
}

/// Loads all connected hosting accounts from `<config_dir>/vcs-accounts.json`.
pub fn list_accounts(config_dir: &Path) -> DcResult<Vec<VcsAccount>> {
    let path = config_dir.join(VCS_ACCOUNTS_FILE_NAME);
    Ok(read_json_optional::<AccountsFile>(&path)?
        .map(|doc| doc.accounts)
        .unwrap_or_default())
}

/// Atomically persists hosting account metadata (zero tokens) to `<config_dir>/vcs-accounts.json`.
pub fn save_accounts(config_dir: &Path, accounts: &[VcsAccount]) -> DcResult<()> {
    let path = config_dir.join(VCS_ACCOUNTS_FILE_NAME);
    atomic_write_json(
        &path,
        &AccountsFile {
            accounts: accounts.to_vec(),
        },
    )
}

/// Persists a verified Personal Access Token into `secrets` and atomically upserts its metadata.
/// Synchronous blocking I/O (OS keyring + disk); call inside `spawn_blocking` from async commands.
pub fn persist_verified_token_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    provider: VcsHostingProvider,
    normalized: NormalizedServerUrl,
    user: HostingUser,
    clean_token: &str,
) -> DcResult<VcsAccount> {
    let id = account_id_for(provider, &normalized.host, &user.username);
    let key = keyring_key_for_account(&id);
    secrets.set_secret(&key, clean_token)?;

    let account = VcsAccount {
        id,
        provider,
        host: normalized.host,
        api_base_url: normalized.api_base_url,
        username: user.username,
        display_name: user.display_name,
        auth_source: VcsAuthSource::Token,
        state: VcsAccountState::Ok,
    };

    upsert_account_metadata(config_dir, account.clone())?;
    Ok(account)
}

/// Validates a Personal Access Token against the provider API, deduplicates by
/// `(provider, host, username)`, stores the token exclusively in `secrets`, and persists metadata.
pub async fn add_token_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    api: &dyn HostingApi,
    provider: VcsHostingProvider,
    server_url: Option<&str>,
    token: &str,
) -> DcResult<VcsAccount> {
    let clean_token = validate_secret_value(token).map_err(|_| {
        HostingFailureKind::Unauthorized.to_error("Enter a valid personal access token", None)
    })?;
    let normalized = normalize_server_url(provider, server_url)?;
    let user = api
        .fetch_current_user(provider, &normalized.api_base_url, &clean_token)
        .await?;
    persist_verified_token_account(
        config_dir,
        secrets,
        provider,
        normalized,
        user,
        &clean_token,
    )
}

/// Discovers a CLI account and fetches its live token via `gh`/`glab`.
/// Synchronous subprocess I/O; call inside `spawn_blocking` from async commands.
pub fn resolve_discovered_cli_account_and_token(
    cli: &dyn CliRunner,
    provider: VcsHostingProvider,
    host: &str,
    username: &str,
) -> DcResult<(VcsAccount, String)> {
    let target_id = account_id_for(provider, host, username);
    let discovered = discover_cli_accounts_with(cli);
    let account = discovered
        .into_iter()
        .find(|a| a.id == target_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "The selected CLI account is no longer available",
            )
        })?;

    let token = fetch_cli_token_with(&account, cli)?.ok_or_else(|| {
        HostingFailureKind::Unauthorized.to_error(
            "CLI did not return an authentication token for this account",
            None,
        )
    })?;
    Ok((account, token))
}

/// Persists metadata for a verified CLI account (stores zero secrets in keyring).
/// Synchronous disk I/O; call inside `spawn_blocking` from async commands.
pub fn persist_verified_cli_account(
    config_dir: &Path,
    mut account: VcsAccount,
    user: HostingUser,
) -> DcResult<VcsAccount> {
    account.username = user.username;
    account.display_name = user.display_name;
    account.id = account_id_for(account.provider, &account.host, &account.username);
    account.auth_source = VcsAuthSource::Cli;
    account.state = VcsAccountState::Ok;

    upsert_account_metadata(config_dir, account.clone())?;
    Ok(account)
}

/// Connects a CLI-discovered account (`gh` / `glab`), validates its live CLI token without
/// persisting any secret to the keyring, and stores metadata in `vcs-accounts.json`.
pub async fn add_cli_account(
    config_dir: &Path,
    api: &dyn HostingApi,
    cli: &dyn CliRunner,
    provider: VcsHostingProvider,
    host: &str,
    username: &str,
) -> DcResult<VcsAccount> {
    let (account, token) = resolve_discovered_cli_account_and_token(cli, provider, host, username)?;
    let user = api
        .fetch_current_user(account.provider, &account.api_base_url, &token)
        .await?;
    persist_verified_cli_account(config_dir, account, user)
}

/// Removes an account from metadata and deletes any associated keyring secret.
pub fn remove_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    account_id: &str,
) -> DcResult<()> {
    let mut accounts = list_accounts(config_dir)?;
    let removed = accounts
        .iter()
        .position(|a| a.id == account_id)
        .map(|idx| accounts.remove(idx));

    // Always attempt to remove the keyring entry for this id (even if metadata was already gone)
    // so no orphaned secret remains.
    if removed
        .as_ref()
        .is_none_or(|a| a.auth_source == VcsAuthSource::Token)
    {
        let key = keyring_key_for_account(account_id);
        let _ = secrets.delete_secret(&key)?;
    }

    if removed.is_some() {
        save_accounts(config_dir, &accounts)?;
    }
    Ok(())
}

/// Loads `account_id` and resolves its credential; if no credential is available, persists
/// `CliUnavailable` or `TokenInvalid` and returns `(updated_account, None)`.
/// Synchronous blocking I/O (disk + OS keyring / CLI); call inside `spawn_blocking`.
pub fn prepare_account_token_or_mark_missing(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    cli: &dyn CliRunner,
    account_id: &str,
) -> DcResult<(VcsAccount, Option<String>)> {
    let mut accounts = list_accounts(config_dir)?;
    let idx = accounts
        .iter()
        .position(|a| a.id == account_id)
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "Hosting account not found"))?;
    let mut account = accounts[idx].clone();

    let token_opt = resolve_account_token(&account, secrets, cli)?;
    if token_opt.is_none() {
        account.state = match account.auth_source {
            VcsAuthSource::Cli => VcsAccountState::CliUnavailable,
            VcsAuthSource::Token => VcsAccountState::TokenInvalid,
        };
        accounts[idx] = account.clone();
        save_accounts(config_dir, &accounts)?;
    }
    Ok((account, token_opt))
}

/// Applies the result of `HostingApi::fetch_current_user` to persisted metadata and returns
/// the updated [`VcsAccount`]. Synchronous disk I/O; call inside `spawn_blocking`.
pub fn apply_revalidation_outcome(
    config_dir: &Path,
    account_id: &str,
    outcome: DcResult<HostingUser>,
) -> DcResult<VcsAccount> {
    let mut accounts = list_accounts(config_dir)?;
    let idx = accounts
        .iter()
        .position(|a| a.id == account_id)
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "Hosting account not found"))?;
    let mut account = accounts[idx].clone();
    match outcome {
        Ok(user) => {
            account.username = user.username;
            account.display_name = user.display_name;
            account.state = VcsAccountState::Ok;
        }
        Err(err) => {
            account.state = account_state_from_error(&err);
        }
    }
    accounts[idx] = account.clone();
    save_accounts(config_dir, &accounts)?;
    Ok(account)
}

/// Re-checks a connected account's token and connectivity, updating its persisted [`VcsAccountState`].
pub async fn revalidate_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    api: &dyn HostingApi,
    cli: &dyn CliRunner,
    account_id: &str,
) -> DcResult<VcsAccount> {
    let (account, token_opt) =
        prepare_account_token_or_mark_missing(config_dir, secrets, cli, account_id)?;
    let Some(token) = token_opt else {
        return Ok(account);
    };
    let outcome = api
        .fetch_current_user(account.provider, &account.api_base_url, &token)
        .await;
    apply_revalidation_outcome(config_dir, account_id, outcome)
}

/// Loads `account_id` and resolves its credential for an API request; if missing, updates
/// persisted state to `CliUnavailable` / `TokenInvalid` and returns `Unauthorized`.
/// Synchronous blocking I/O (disk + OS keyring / CLI); call inside `spawn_blocking`.
pub fn resolve_account_and_token_for_api(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    cli: &dyn CliRunner,
    account_id: &str,
) -> DcResult<(VcsAccount, String)> {
    let (account, token_opt) =
        prepare_account_token_or_mark_missing(config_dir, secrets, cli, account_id)?;
    let token = token_opt.ok_or_else(|| {
        HostingFailureKind::Unauthorized.to_error(
            "No valid token is available for this account. Please log in again.",
            None,
        )
    })?;
    Ok((account, token))
}

/// Persists an updated [`VcsAccountState`] for `account_id` when present.
/// Synchronous disk I/O; call inside `spawn_blocking`.
pub fn record_account_state(
    config_dir: &Path,
    account_id: &str,
    new_state: VcsAccountState,
) -> DcResult<()> {
    update_account_state(config_dir, account_id, new_state)
}

/// Lists one page of repositories for `account_id`, updating persisted account state on auth/network errors.
pub async fn list_repositories_for_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    api: &dyn HostingApi,
    cli: &dyn CliRunner,
    account_id: &str,
    query: Option<&str>,
    cursor: Option<&str>,
) -> DcResult<RemoteRepositoryPage> {
    let (account, token) = resolve_account_and_token_for_api(config_dir, secrets, cli, account_id)?;

    match api.list_repositories(&account, &token, query, cursor).await {
        Ok(page) => {
            if account.state != VcsAccountState::Ok {
                let _ = update_account_state(config_dir, account_id, VcsAccountState::Ok);
            }
            Ok(page)
        }
        Err(err) => {
            let new_state = account_state_from_error(&err);
            if new_state != account.state {
                let _ = update_account_state(config_dir, account_id, new_state);
            }
            Err(err)
        }
    }
}

/// Resolves process-local HTTP Git credentials for an authenticated clone.
pub fn resolve_clone_credentials_for_account(
    config_dir: &Path,
    secrets: &dyn SecretStore,
    cli: &dyn CliRunner,
    account_id: &str,
) -> DcResult<CloneHttpCredentials> {
    let accounts = list_accounts(config_dir)?;
    let account = accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "Hosting account not found"))?;
    let token = resolve_account_token(&account, secrets, cli)?.ok_or_else(|| {
        HostingFailureKind::Unauthorized
            .to_error("No valid token is available for this hosting account", None)
    })?;
    let scheme = if account.api_base_url.starts_with("http://") {
        "http"
    } else {
        "https"
    };
    let git_username = match account.provider {
        VcsHostingProvider::GitLab => "oauth2".to_string(),
        VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
            if account.username.trim().is_empty() {
                "x-access-token".to_string()
            } else {
                account.username.clone()
            }
        }
    };
    Ok(CloneHttpCredentials {
        scheme: scheme.to_string(),
        host: account.host.to_ascii_lowercase(),
        username: git_username,
        token,
    })
}

fn resolve_account_token(
    account: &VcsAccount,
    secrets: &dyn SecretStore,
    cli: &dyn CliRunner,
) -> DcResult<Option<String>> {
    match account.auth_source {
        VcsAuthSource::Token => {
            let key = keyring_key_for_account(&account.id);
            secrets.get_secret(&key)
        }
        VcsAuthSource::Cli => fetch_cli_token_with(account, cli),
    }
}

fn upsert_account_metadata(config_dir: &Path, account: VcsAccount) -> DcResult<()> {
    let mut accounts = list_accounts(config_dir)?;
    if let Some(existing) = accounts.iter_mut().find(|a| a.id == account.id) {
        *existing = account;
    } else {
        accounts.push(account);
    }
    save_accounts(config_dir, &accounts)
}

fn update_account_state(
    config_dir: &Path,
    account_id: &str,
    new_state: VcsAccountState,
) -> DcResult<()> {
    let mut accounts = list_accounts(config_dir)?;
    if let Some(existing) = accounts.iter_mut().find(|a| a.id == account_id) {
        existing.state = new_state;
        save_accounts(config_dir, &accounts)?;
    }
    Ok(())
}

/// Maps a hosting API error to a persisted [`VcsAccountState`] (never silently `Ok`).
pub fn account_state_from_error(err: &DcError) -> VcsAccountState {
    match err.message_key.as_deref() {
        Some(
            "errors.hosting.unauthorized"
            | "errors.hosting.insufficientScope"
            | "errors.hosting.ssoRequired",
        ) => VcsAccountState::TokenInvalid,
        Some(
            "errors.hosting.network"
            | "errors.hosting.rateLimited"
            | "errors.hosting.notFound"
            | "errors.hosting.invalidServerUrl"
            | "errors.hosting.other",
        ) => VcsAccountState::Unreachable,
        _ => match err.code {
            DcErrorCode::PermissionDenied => VcsAccountState::TokenInvalid,
            _ => VcsAccountState::Unreachable,
        },
    }
}
