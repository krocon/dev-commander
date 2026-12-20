//! Thin async Tauri IPC commands for VCS Hosting Accounts & Repository Browser (Prompt 035)
//! in the standalone Git-Browser app.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use dc_core::{DcError, DcErrorCode, DcResult, SecretStore};
use dc_git::{
    GitRepo, HostingApi, HostingCreatePullRequestRequest, HostingCreatedPullRequest,
    HostingFailureKind, HostingPullRequestApiParams, HostingPullRequestContext,
    RemoteRepositoryPage, ReqwestHostingApi, SystemCliRunner, VcsAccount, VcsAccountState,
    VcsHostingProvider,
};
use tauri::State;

use crate::{
    StandaloneBridgeState, join_err, require_trusted_workspace,
    require_welcome_or_trusted_local_workspace, trust_store_dir,
};

/// Strict trust guard for repository-scoped hosting actions in standalone Git-Browser:
/// blocks Restricted Mode, `remote://` roots/paths, and Welcome/empty repo paths.
pub(crate) fn require_trusted_local_workspace(
    explicit_root: Option<&str>,
    state: &StandaloneBridgeState,
) -> DcResult<PathBuf> {
    if let Some(active) = state.active_workspace_root() {
        if active.to_string_lossy().starts_with("remote://") {
            return Err(DcError::localized(
                DcErrorCode::PermissionDenied,
                "errors.restrictedMode",
                BTreeMap::new(),
                "Remote workspace cannot authorize local hosting repository actions.",
            ));
        }
        require_trusted_workspace(&active)?;
    }
    let Some(trimmed) = explicit_root.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.restrictedMode",
            BTreeMap::new(),
            "A trusted local repository path is required for this hosting action.",
        ));
    };
    if trimmed.starts_with("remote://") {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.restrictedMode",
            BTreeMap::new(),
            "Remote repository URIs are not supported for local hosting actions.",
        ));
    }
    let path = PathBuf::from(trimmed);
    require_trusted_workspace(&path)?;
    Ok(path)
}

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

/// Inspects a trusted local repository's remotes and branches to match connected hosting accounts
/// for In-IDE PR/MR creation.
#[tauri::command]
pub async fn git_hosting_prepare_pull_request(
    repo_path: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Option<HostingPullRequestContext>> {
    let root = require_trusted_local_workspace(Some(&repo_path), &state)?;
    let config_dir = trust_store_dir();
    tokio::task::spawn_blocking(move || {
        let accounts = dc_git::list_accounts(&config_dir)?;
        if accounts.is_empty() {
            return Ok(None);
        }
        let repo = GitRepo::new(root);
        dc_git::prepare_pull_request_context(&repo, &accounts)
    })
    .await
    .map_err(join_err)?
}

/// Creates a Pull Request (GitHub / GHES) or Merge Request (GitLab) over the matched account's API.
#[tauri::command]
pub async fn git_hosting_create_pull_request(
    request: HostingCreatePullRequestRequest,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<HostingCreatedPullRequest> {
    let root = require_trusted_local_workspace(Some(&request.repo_path), &state)?;
    dc_git::validate_pr_create_request(&request)?;

    let config_dir = trust_store_dir();
    let store = vcs_secret_store();
    let prep_dir = config_dir.clone();
    let account_id = request.account_id.clone();
    let requested_remote = request.remote_name.clone();
    let (account, token, repository_path, api) = tokio::task::spawn_blocking(move || {
        let (account, token) = dc_git::resolve_account_and_token_for_api(
            &prep_dir,
            store.as_ref(),
            &SystemCliRunner,
            &account_id,
        )?;
        let repo = GitRepo::new(root);
        let (_, repository_path) =
            dc_git::resolve_pr_target_for_account(&repo, &account, requested_remote.as_deref())?;
        let api = ReqwestHostingApi::new()?;
        Ok::<_, DcError>((account, token, repository_path, api))
    })
    .await
    .map_err(join_err)??;

    let params = HostingPullRequestApiParams {
        repository_path,
        title: request.title.trim().to_string(),
        description: request.description,
        head_branch: request.head_branch.trim().to_string(),
        base_branch: request.base_branch.trim().to_string(),
        draft: request.draft,
    };

    let result = api.create_pull_request(&account, &token, &params).await;
    match result {
        Ok(created) => {
            if account.state != VcsAccountState::Ok {
                let id = account.id.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    dc_git::record_account_state(&config_dir, &id, VcsAccountState::Ok)
                })
                .await;
            }
            Ok(created)
        }
        Err(err) => {
            if dc_git::should_update_account_state_on_pr_error(&err) {
                let new_state = dc_git::account_state_from_error(&err);
                if new_state != account.state {
                    let id = account.id.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        dc_git::record_account_state(&config_dir, &id, new_state)
                    })
                    .await;
                }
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
        let trusted = git_hosting_list_accounts(state.clone())
            .await
            .expect("trusted allowed");
        assert!(trusted.is_empty());

        // 6. PR/MR prepare & create enforce strict trusted local workspace (deny Welcome/empty,
        //    untrusted, and remote://; allow trusted local repo).
        let pr_req = |repo_path: String| HostingCreatePullRequestRequest {
            repo_path,
            account_id: "github:github.com:u".to_string(),
            remote_name: None,
            title: "Test PR".to_string(),
            description: String::new(),
            head_branch: "feat".to_string(),
            base_branch: "main".to_string(),
            draft: false,
        };
        assert_eq!(
            git_hosting_prepare_pull_request(String::new(), state.clone())
                .await
                .expect_err("empty repo denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_create_pull_request(pr_req(String::new()), state.clone())
                .await
                .expect_err("empty create denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_prepare_pull_request("remote://box/srv/repo".to_string(), state.clone())
                .await
                .expect_err("remote uri denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        let other_untrusted = TempDir::new().expect("other untrusted");
        let other_str = other_untrusted.path().to_string_lossy().into_owned();
        assert_eq!(
            git_hosting_prepare_pull_request(other_str.clone(), state.clone())
                .await
                .expect_err("untrusted explicit repo denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            git_hosting_create_pull_request(pr_req(other_str), state.clone())
                .await
                .expect_err("untrusted create denied")
                .code,
            DcErrorCode::PermissionDenied
        );
        let prepared = git_hosting_prepare_pull_request(
            untrusted.path().to_string_lossy().into_owned(),
            state,
        )
        .await
        .expect("trusted local repo allowed");
        assert!(prepared.is_none());
    }
}
