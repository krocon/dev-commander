//! Thin async Tauri IPC commands for VCS Hosting Accounts & Repository Browser (Prompt 035)
//! in the standalone Git-Browser app.

use std::sync::Arc;

use dc_core::{DcError, DcResult, SecretStore};
use dc_git::{
    HostingApi, HostingFailureKind, RemoteRepositoryPage, ReqwestHostingApi, SystemCliRunner,
    VcsAccount, VcsAccountState, VcsHostingProvider,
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VcsAccount> {
    require_welcome_or_trusted_local_workspace(&state)?;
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
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<RemoteRepositoryPage> {
    require_welcome_or_trusted_local_workspace(&state)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestTrustDirGuard;
    use dc_core::DcErrorCode;
    use dc_git::CloneOptions;
    use tauri::Manager;
    use tauri::ipc::Channel;
    use tempfile::TempDir;

    #[tokio::test]
    async fn standalone_hosting_commands_enforce_welcome_trusted_and_restricted_rules() {
        let cfg = TempDir::new().expect("cfg");
        let _guard = TestTrustDirGuard::new(cfg.path());
        let untrusted = TempDir::new().expect("untrusted");

        let app = tauri::test::mock_app();
        app.manage(StandaloneBridgeState::default());
        let state = app.state::<StandaloneBridgeState>();

        // 1. Welcome (no open repo) -> allowed
        let accounts = git_hosting_list_accounts(state.clone())
            .await
            .expect("welcome allowed");
        assert!(accounts.is_empty());

        // 2. Switching active workspace to an untrusted folder via IPC command blocks all hosting commands
        crate::common::set_active_workspace_root(
            Some(untrusted.path().to_string_lossy().into_owned()),
            state.clone(),
        )
        .await
        .expect("set untrusted root");

        assert_eq!(
            git_hosting_list_accounts(state.clone())
                .await
                .expect_err("list denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_discover_cli_accounts(state.clone())
                .await
                .expect_err("discover denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_add_token_account(
                VcsHostingProvider::GitHub,
                None,
                "ghp_blocked1234567890".to_string(),
                state.clone(),
            )
            .await
            .expect_err("add token denied")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_add_cli_account(
                VcsHostingProvider::GitHub,
                "github.com".to_string(),
                "octo".to_string(),
                state.clone(),
            )
            .await
            .expect_err("add cli denied")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_remove_account("github:github.com:u".to_string(), state.clone())
                .await
                .expect_err("remove denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_revalidate_account("github:github.com:u".to_string(), state.clone())
                .await
                .expect_err("revalidate denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_list_repositories(
                "github:github.com:u".to_string(),
                None,
                None,
                state.clone(),
            )
            .await
            .expect_err("list repos denied")
            .code,
            DcErrorCode::PermissionDenied
        );

        let clone_base = TempDir::new().expect("clone_base");
        dc_core::authorize_clone_parent(cfg.path(), clone_base.path()).expect("authorize parent");
        let clone_err = crate::git_clone::git_clone_start(
            CloneOptions {
                url: "https://github.com/octo/private.git".to_string(),
                destination: clone_base
                    .path()
                    .join("private")
                    .to_string_lossy()
                    .into_owned(),
                depth: None,
                account_id: Some("github:github.com:octo".to_string()),
            },
            "standalone-restricted-clone".to_string(),
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("authenticated clone in untrusted standalone workspace denied");
        assert_eq!(clone_err.code, DcErrorCode::PermissionDenied);

        // 3. Clearing active workspace root returns to Welcome mode -> allowed
        crate::common::set_active_workspace_root(None, state.clone())
            .await
            .expect("clear root");
        assert!(
            git_hosting_list_accounts(state.clone())
                .await
                .expect("welcome after clear")
                .is_empty()
        );

        // 4. Switching to remote:// root -> denied
        crate::common::set_active_workspace_root(
            Some("remote://devbox/srv/repo".to_string()),
            state.clone(),
        )
        .await
        .expect("set remote root");
        assert_eq!(
            git_hosting_list_accounts(state.clone())
                .await
                .expect_err("remote denied")
                .code,
            DcErrorCode::PermissionDenied
        );

        // 5. Trusting local folder and switching back -> allowed
        dc_core::trust_folder(cfg.path(), untrusted.path()).expect("trust");
        crate::common::set_active_workspace_root(
            Some(untrusted.path().to_string_lossy().into_owned()),
            state.clone(),
        )
        .await
        .expect("set trusted root");
        let trusted = git_hosting_list_accounts(state)
            .await
            .expect("trusted allowed");
        assert!(trusted.is_empty());
    }
}
