//! Thin async Tauri IPC commands for VCS Hosting Accounts & Repository Browser (Prompt 035)
//! in the standalone Git-Browser app.

use std::sync::Arc;

use dc_core::{DcResult, SecretStore};
use dc_git::{
    RemoteRepositoryPage, ReqwestHostingApi, SystemCliRunner, VcsAccount, VcsHostingProvider,
};
use tauri::State;

use crate::{
    StandaloneBridgeState, join_err, require_welcome_or_trusted_local_workspace, trust_store_dir,
};

pub(crate) fn vcs_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(test)]
    {
        Arc::new(dc_core::InMemoryKeyringStore::new())
    }
    #[cfg(not(test))]
    {
        Arc::new(dc_git::vcs_os_keyring_store())
    }
}

/// Lists all saved hosting accounts (metadata only; tokens are never returned).
#[tauri::command]
pub async fn git_hosting_list_accounts(
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<VcsAccount>> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let config_dir = trust_store_dir();
    tokio::task::spawn_blocking(move || dc_git::list_accounts(&config_dir))
        .await
        .map_err(join_err)?
}

/// Discovers authenticated local `gh` and `glab` CLI accounts without modifying saved accounts.
#[tauri::command]
pub async fn git_hosting_discover_cli_accounts(
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<VcsAccount>> {
    require_welcome_or_trusted_local_workspace(&state)?;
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let api = ReqwestHostingApi::new()?;
    dc_git::add_token_account(
        &config_dir,
        store.as_ref(),
        &api,
        provider,
        server_url.as_deref(),
        &token,
    )
    .await
}

/// Adopts a discovered `gh` or `glab` CLI account into the saved accounts list.
#[tauri::command]
pub async fn git_hosting_add_cli_account(
    provider: VcsHostingProvider,
    host: String,
    username: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let config_dir = trust_store_dir();
    let api = ReqwestHostingApi::new()?;
    dc_git::add_cli_account(
        &config_dir,
        &api,
        &SystemCliRunner,
        provider,
        &host,
        &username,
    )
    .await
}

/// Removes a saved hosting account and deletes any associated keyring secret.
#[tauri::command]
pub async fn git_hosting_remove_account(
    account_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    require_welcome_or_trusted_local_workspace(&state)?;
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let api = ReqwestHostingApi::new()?;
    dc_git::revalidate_account(
        &config_dir,
        store.as_ref(),
        &api,
        &SystemCliRunner,
        &account_id,
    )
    .await
}

/// Lists one page of repositories visible to the given hosting account.
#[tauri::command]
pub async fn git_hosting_list_repositories(
    account_id: String,
    query: Option<String>,
    cursor: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<RemoteRepositoryPage> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let api = ReqwestHostingApi::new()?;
    dc_git::list_repositories_for_account(
        &config_dir,
        store.as_ref(),
        &api,
        &SystemCliRunner,
        &account_id,
        query.as_deref(),
        cursor.as_deref(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestTrustDirGuard;
    use dc_core::DcErrorCode;
    use tauri::Manager;
    use tempfile::TempDir;

    #[tokio::test]
    async fn standalone_hosting_commands_enforce_welcome_trusted_and_restricted_rules() {
        let cfg = TempDir::new().expect("cfg");
        let _guard = TestTrustDirGuard::new(cfg.path());
        let untrusted = TempDir::new().expect("untrusted");

        // Welcome (no open repo) -> allowed
        let welcome_app = tauri::test::mock_app();
        welcome_app.manage(StandaloneBridgeState::default());
        let accounts = git_hosting_list_accounts(welcome_app.state::<StandaloneBridgeState>())
            .await
            .expect("welcome allowed");
        assert!(accounts.is_empty());

        // Restricted (untrusted active repo) -> denied
        let restricted_app = tauri::test::mock_app();
        let restricted_state = StandaloneBridgeState::default();
        restricted_state.set_active_workspace_root(Some(untrusted.path().to_path_buf()));
        restricted_app.manage(restricted_state);
        let state = restricted_app.state::<StandaloneBridgeState>();
        let err = git_hosting_list_accounts(state.clone())
            .await
            .expect_err("restricted denied");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        let err = git_hosting_remove_account("github:github.com:u".to_string(), state)
            .await
            .expect_err("restricted remove denied");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Trusted active repo -> allowed
        dc_core::trust_folder(cfg.path(), untrusted.path()).expect("trust");
        let trusted = git_hosting_list_accounts(restricted_app.state::<StandaloneBridgeState>())
            .await
            .expect("trusted allowed");
        assert!(trusted.is_empty());
    }
}
