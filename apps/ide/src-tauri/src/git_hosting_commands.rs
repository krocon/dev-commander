//! Thin async Tauri IPC commands for VCS Hosting Accounts & Repository Browser (Prompt 035).
//!
//! All provider API logic, CLI discovery, and account persistence live in `crates/dc-git/src/hosting`.
//! Trust model: every hosting/credential command enforces
//! `require_welcome_or_trusted_local_workspace` (allowed on the Welcome Screen with no open project
//! and in Trusted Local Workspaces; strictly denied in Restricted Mode and Remote Workspaces).

use std::sync::Arc;

use dc_core::{DcError, DcErrorCode, DcResult, SecretStore};
use dc_git::{
    HostingApi, HostingFailureKind, RemoteRepositoryPage, ReqwestHostingApi, SystemCliRunner,
    VcsAccount, VcsAccountState, VcsHostingProvider,
};
use tauri::State;

use crate::commands::BackendState;
use crate::sync_onboarding_commands::require_welcome_or_trusted_local_workspace;
use crate::trust::trust_store_dir;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

#[cfg(test)]
static TEST_VCS_SECRET_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
static TEST_VCS_SECRET_STORE_OVERRIDE: std::sync::RwLock<Option<Arc<dyn SecretStore>>> =
    std::sync::RwLock::new(None);

/// Scoped RAII guard for unit tests to isolate VCS token storage in memory without ever touching
/// the real OS keyring.
#[cfg(test)]
pub(crate) struct TestVcsSecretStoreGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<Arc<dyn SecretStore>>,
}

#[cfg(test)]
impl TestVcsSecretStoreGuard {
    pub(crate) fn new(store: Arc<dyn SecretStore>) -> Self {
        let lock = TEST_VCS_SECRET_STORE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut slot = TEST_VCS_SECRET_STORE_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = slot.replace(store);
        drop(slot);
        Self { _lock: lock, prev }
    }
}

#[cfg(test)]
impl Drop for TestVcsSecretStoreGuard {
    fn drop(&mut self) {
        let mut slot = TEST_VCS_SECRET_STORE_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = self.prev.take();
    }
}

/// Resolves the VCS secret store for the current build mode:
/// - In unit tests (`#[cfg(test)]`), always uses an isolated in-memory store (never the OS keyring).
/// - In debug `desktop-e2e` runs with both `DC_DESKTOP_E2E_CONFIG_DIR` and
///   `DC_DESKTOP_E2E_SECRET_STORE_FILE` set, uses [`dc_core::FileTestSecretStore`].
/// - Otherwise uses the real OS keyring (`dev.devcommander.vcs-tokens`).
pub(crate) fn vcs_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(test)]
    {
        if let Some(store) = TEST_VCS_SECRET_STORE_OVERRIDE
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return store;
        }
        Arc::new(dc_core::InMemoryKeyringStore::new())
    }
    #[cfg(all(not(test), debug_assertions, feature = "desktop-e2e"))]
    {
        if let Some(path) = crate::e2e_harness::vcs_secret_store_override() {
            return Arc::new(dc_core::FileTestSecretStore::new(path));
        }
    }
    #[cfg(not(test))]
    {
        Arc::new(dc_git::vcs_os_keyring_store())
    }
}

/// Lists all saved hosting accounts (metadata only; tokens are never returned).
#[tauri::command]
pub async fn git_hosting_list_accounts(
    state: State<'_, BackendState>,
) -> DcResult<Vec<VcsAccount>> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let config_dir = trust_store_dir();
    tokio::task::spawn_blocking(move || dc_git::list_accounts(&config_dir))
        .await
        .map_err(join_err)?
}

/// Discovers authenticated local `gh` and `glab` CLI accounts without modifying saved accounts.
#[tauri::command]
pub async fn git_hosting_discover_cli_accounts(
    state: State<'_, BackendState>,
) -> DcResult<Vec<VcsAccount>> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    tokio::task::spawn_blocking(dc_git::discover_cli_accounts)
        .await
        .map_err(join_err)
}

/// Validates a Personal Access Token against the hosting API, stores it in the OS keyring,
/// and persists non-secret account metadata.
#[tauri::command]
pub async fn git_hosting_add_token_account(
    provider: VcsHostingProvider,
    server_url: Option<String>,
    token: String,
    state: State<'_, BackendState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let clean_token = dc_core::validate_secret_value(&token).map_err(|_| {
        HostingFailureKind::Unauthorized.to_error("Enter a valid personal access token", None)
    })?;
    let normalized = dc_git::normalize_server_url(provider, server_url.as_deref())?;
    let api = tokio::task::spawn_blocking(ReqwestHostingApi::new)
        .await
        .map_err(join_err)??;
    let user = api
        .fetch_current_user(provider, &normalized.api_base_url, &clean_token)
        .await?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    tokio::task::spawn_blocking(move || {
        dc_git::persist_verified_token_account(
            &config_dir,
            store.as_ref(),
            provider,
            normalized,
            user,
            &clean_token,
        )
    })
    .await
    .map_err(join_err)?
}

/// Adopts a discovered `gh` or `glab` CLI account into the saved accounts list.
#[tauri::command]
pub async fn git_hosting_add_cli_account(
    provider: VcsHostingProvider,
    host: String,
    username: String,
    state: State<'_, BackendState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let (account, token, api) = tokio::task::spawn_blocking(move || {
        let (account, token) = dc_git::resolve_discovered_cli_account_and_token(
            &SystemCliRunner,
            provider,
            &host,
            &username,
        )?;
        let api = ReqwestHostingApi::new()?;
        Ok::<_, DcError>((account, token, api))
    })
    .await
    .map_err(join_err)??;
    let user = api
        .fetch_current_user(account.provider, &account.api_base_url, &token)
        .await?;
    let config_dir = trust_store_dir();
    tokio::task::spawn_blocking(move || {
        dc_git::persist_verified_cli_account(&config_dir, account, user)
    })
    .await
    .map_err(join_err)?
}

/// Removes a saved hosting account and deletes any associated keyring secret.
#[tauri::command]
pub async fn git_hosting_remove_account(
    account_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    tokio::task::spawn_blocking(move || {
        dc_git::remove_account(&config_dir, store.as_ref(), &account_id)
    })
    .await
    .map_err(join_err)?
}

/// Re-verifies a saved hosting account's credentials and updates its health state.
#[tauri::command]
pub async fn git_hosting_revalidate_account(
    account_id: String,
    state: State<'_, BackendState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let prep_dir = config_dir.clone();
    let prep_id = account_id.clone();
    let (account, token_opt, api) = tokio::task::spawn_blocking(move || {
        let (account, token_opt) = dc_git::prepare_account_token_or_mark_missing(
            &prep_dir,
            store.as_ref(),
            &SystemCliRunner,
            &prep_id,
        )?;
        let api = if token_opt.is_some() {
            Some(ReqwestHostingApi::new()?)
        } else {
            None
        };
        Ok::<_, DcError>((account, token_opt, api))
    })
    .await
    .map_err(join_err)??;
    let (Some(token), Some(api)) = (token_opt, api) else {
        return Ok(account);
    };
    let outcome = api
        .fetch_current_user(account.provider, &account.api_base_url, &token)
        .await;
    tokio::task::spawn_blocking(move || {
        dc_git::apply_revalidation_outcome(&config_dir, &account_id, outcome)
    })
    .await
    .map_err(join_err)?
}

/// Lists one page of repositories visible to the given hosting account.
#[tauri::command]
pub async fn git_hosting_list_repositories(
    account_id: String,
    query: Option<String>,
    cursor: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<RemoteRepositoryPage> {
    require_welcome_or_trusted_local_workspace(None, &state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let prep_dir = config_dir.clone();
    let prep_id = account_id.clone();
    let (account, token, api) = tokio::task::spawn_blocking(move || {
        let (account, token) = dc_git::resolve_account_and_token_for_api(
            &prep_dir,
            store.as_ref(),
            &SystemCliRunner,
            &prep_id,
        )?;
        let api = ReqwestHostingApi::new()?;
        Ok::<_, DcError>((account, token, api))
    })
    .await
    .map_err(join_err)??;
    let result = api
        .list_repositories(&account, &token, query.as_deref(), cursor.as_deref())
        .await;
    match result {
        Ok(page) => {
            if account.state != VcsAccountState::Ok {
                let _ = tokio::task::spawn_blocking(move || {
                    dc_git::record_account_state(&config_dir, &account_id, VcsAccountState::Ok)
                })
                .await;
            }
            Ok(page)
        }
        Err(err) => {
            let new_state = dc_git::account_state_from_error(&err);
            if new_state != account.state {
                let _ = tokio::task::spawn_blocking(move || {
                    dc_git::record_account_state(&config_dir, &account_id, new_state)
                })
                .await;
            }
            Err(err)
        }
    }
}
