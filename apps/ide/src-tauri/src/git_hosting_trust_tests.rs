//! Direct `tauri::test::mock_app()` Workspace Trust & Isolation tests for all Prompt 035
//! `git_hosting_*` commands and authenticated `git_clone_start` (with `account_id`).
//!
//! Verifies:
//! - Welcome Screen (no open workspace): allowed
//! - Trusted Local Workspace: allowed
//! - Restricted Mode (untrusted local workspace): denied (`PermissionDenied`, `errors.restrictedMode`)
//! - Remote Workspace (`remote://` active root): denied (`PermissionDenied`, `errors.restrictedMode`)
//! - Never touches the user's real config directory or OS keyring (`TestTrustDirGuard` +
//!   `TestVcsSecretStoreGuard`).

use std::path::PathBuf;
use std::sync::Arc;

use dc_core::{DcErrorCode, InMemoryKeyringStore, trust_folder};
use dc_git::{CloneOptions, HostingCreatePullRequestRequest, VcsHostingProvider};
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

use crate::commands::BackendState;
use crate::git_clone_commands::git_clone_start;
use crate::git_hosting_commands::{
    TestVcsSecretStoreGuard, git_hosting_add_cli_account, git_hosting_add_token_account,
    git_hosting_create_pull_request, git_hosting_discover_cli_accounts, git_hosting_list_accounts,
    git_hosting_list_repositories, git_hosting_prepare_pull_request, git_hosting_remove_account,
    git_hosting_revalidate_account,
};
use crate::trust::TestTrustDirGuard;

fn sample_pr_request(repo_path: String) -> HostingCreatePullRequestRequest {
    HostingCreatePullRequestRequest {
        repo_path,
        account_id: "github:github.com:octo".to_string(),
        remote_name: None,
        title: "Add feature".to_string(),
        description: "Body".to_string(),
        head_branch: "feat/demo".to_string(),
        base_branch: "main".to_string(),
        draft: false,
    }
}

async fn assert_all_hosting_commands_denied(state: tauri::State<'_, BackendState>) {
    let err = git_hosting_list_accounts(state.clone())
        .await
        .expect_err("list_accounts denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));

    let err = git_hosting_discover_cli_accounts(state.clone())
        .await
        .expect_err("discover_cli_accounts denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = git_hosting_add_token_account(
        VcsHostingProvider::GitHub,
        None,
        "ghp_blocked1234567890".to_string(),
        state.clone(),
    )
    .await
    .expect_err("add_token_account denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = git_hosting_add_cli_account(
        VcsHostingProvider::GitHub,
        "github.com".to_string(),
        "octo".to_string(),
        state.clone(),
    )
    .await
    .expect_err("add_cli_account denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = git_hosting_remove_account("github:github.com:octo".to_string(), state.clone())
        .await
        .expect_err("remove_account denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = git_hosting_revalidate_account("github:github.com:octo".to_string(), state.clone())
        .await
        .expect_err("revalidate_account denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = git_hosting_list_repositories(
        "github:github.com:octo".to_string(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("list_repositories denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let active_str = state
        .active_workspace_root()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let err = git_hosting_prepare_pull_request(active_str.clone(), state.clone())
        .await
        .expect_err("prepare_pull_request denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));

    let err = git_hosting_create_pull_request(sample_pr_request(active_str), state)
        .await
        .expect_err("create_pull_request denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));
}

#[tokio::test]
async fn hosting_commands_and_authenticated_clone_are_denied_in_restricted_mode() {
    let cfg = TempDir::new().expect("cfg");
    let _trust_guard = TestTrustDirGuard::new(cfg.path());
    let _secret_guard = TestVcsSecretStoreGuard::new(Arc::new(InMemoryKeyringStore::new()));
    let untrusted_ws = TempDir::new().expect("untrusted_ws");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    assert_all_hosting_commands_denied(state.clone()).await;

    // Even when a clone parent folder is authorized, authenticated clone using a saved account
    // must be denied while in Restricted Mode.
    let clone_base = TempDir::new().expect("clone_base");
    dc_core::authorize_clone_parent(cfg.path(), clone_base.path()).expect("authorize parent");
    let err = git_clone_start(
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
        "restricted-auth-clone".to_string(),
        Channel::new(|_| Ok(())),
        state,
    )
    .await
    .expect_err("authenticated clone must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));
}

#[tokio::test]
async fn hosting_commands_are_denied_in_remote_workspace_and_allowed_on_welcome_and_trusted_local()
{
    let cfg = TempDir::new().expect("cfg");
    let _trust_guard = TestTrustDirGuard::new(cfg.path());
    let _secret_guard = TestVcsSecretStoreGuard::new(Arc::new(InMemoryKeyringStore::new()));

    // 1. Remote workspace (`remote://`) -> denied even if trusted in remote list.
    let remote_app = tauri::test::mock_app();
    let remote_backend = BackendState::default();
    remote_backend.set_active_workspace_root(Some(PathBuf::from("remote://devbox/srv/app")));
    remote_app.manage(remote_backend);
    assert_all_hosting_commands_denied(remote_app.state::<BackendState>()).await;

    // 2. Welcome Screen (no active workspace) -> account listing allowed, but PR/MR repo commands denied.
    let welcome_app = tauri::test::mock_app();
    welcome_app.manage(BackendState::default());
    let welcome_state = welcome_app.state::<BackendState>();
    let accounts = git_hosting_list_accounts(welcome_state.clone())
        .await
        .expect("welcome list_accounts allowed");
    assert!(accounts.is_empty());
    git_hosting_remove_account(
        "github:github.com:nonexistent".to_string(),
        welcome_state.clone(),
    )
    .await
    .expect("welcome remove_account allowed");
    let err = git_hosting_prepare_pull_request(String::new(), welcome_state.clone())
        .await
        .expect_err("welcome empty repo prepare_pull_request must be denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));
    let err = git_hosting_create_pull_request(sample_pr_request(String::new()), welcome_state)
        .await
        .expect_err("welcome empty repo create_pull_request must be denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));

    // 3. Trusted Local Workspace -> allowed (while remote:// or untrusted explicit repo_path stays denied).
    let trusted_ws = TempDir::new().expect("trusted_ws");
    trust_folder(cfg.path(), trusted_ws.path()).expect("trust ws");
    let trusted_str = trusted_ws.path().to_string_lossy().into_owned();
    let trusted_app = tauri::test::mock_app();
    let trusted_backend = BackendState::default();
    trusted_backend.set_active_workspace_root(Some(trusted_ws.path().to_path_buf()));
    trusted_app.manage(trusted_backend);
    let trusted_state = trusted_app.state::<BackendState>();
    let accounts = git_hosting_list_accounts(trusted_state.clone())
        .await
        .expect("trusted list_accounts allowed");
    assert!(accounts.is_empty());
    let prepared = git_hosting_prepare_pull_request(trusted_str.clone(), trusted_state.clone())
        .await
        .expect("trusted prepare_pull_request allowed");
    assert!(prepared.is_none());

    // Even inside a trusted workspace, passing a `remote://` repo_path or an untrusted path fails closed.
    let err = git_hosting_create_pull_request(
        sample_pr_request("remote://devbox/srv/app".to_string()),
        trusted_state.clone(),
    )
    .await
    .expect_err("remote repo_path denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let untrusted_other = TempDir::new().expect("untrusted_other");
    let err = git_hosting_create_pull_request(
        sample_pr_request(untrusted_other.path().to_string_lossy().into_owned()),
        trusted_state,
    )
    .await
    .expect_err("untrusted explicit repo_path denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
