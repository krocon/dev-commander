//! Thin async Tauri IPC commands for `Clone Repository` in the standalone Git-Browser
//! (Prompt 034). Same contract and trust model as `apps/ide/src-tauri/src/git_clone_commands.rs`;
//! the logic lives in `dc_git::clone*` and `dc_core::clone_authorization`. Without an IDE
//! workspace the default folder is the configured one or `<home>/DevCommanderProjects`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use dc_core::{CloneSessionGrants, DcError, DcErrorCode, DcResult, canonical_display_path};
use dc_git::{
    CloneOptions, CloneProgressEvent, CloneRegistry, CloneTargetValidation, GitRepo,
    ResolvedCloneTarget,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::{StandaloneBridgeState, require_welcome_or_trusted_local_workspace, trust_store_dir};

/// Clones running in this app.
pub static CLONE_REGISTRY: CloneRegistry = CloneRegistry::new();
/// Folders picked through `git_clone_pick_directory` in this app session.
pub static CLONE_SESSION_GRANTS: CloneSessionGrants = CloneSessionGrants::new();

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

/// Clone guard: the canonical parent of `destination` must be released for cloning.
pub fn require_authorized_clone_destination(destination: &str) -> DcResult<ResolvedCloneTarget> {
    let config_dir = trust_store_dir();
    let session = CLONE_SESSION_GRANTS.snapshot();
    dc_git::authorize_clone_target(destination, dc_git::user_home_dir().as_deref(), |parent| {
        dc_core::is_clone_parent_authorized(&config_dir, &session, parent)
    })
}

/// Clones a repository and returns the canonical path of the new repository.
#[tauri::command]
pub async fn git_clone_start(
    options: CloneOptions,
    clone_id: String,
    on_progress: Channel<CloneProgressEvent>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<String> {
    let uses_account = options
        .account_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|id| !id.is_empty());
    if uses_account {
        require_welcome_or_trusted_local_workspace(&state)?;
    }
    let store = crate::git_hosting::vcs_secret_store();
    tokio::task::spawn_blocking(move || {
        let target = require_authorized_clone_destination(&options.destination)?;
        let auth = if let Some(account_id) = options
            .account_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(dc_git::resolve_clone_credentials_for_account(
                &trust_store_dir(),
                store.as_ref(),
                &dc_git::SystemCliRunner,
                account_id,
            )?)
        } else {
            None
        };
        let registration = CLONE_REGISTRY.register(&clone_id)?;
        let options = CloneOptions {
            destination: target.destination.to_string_lossy().into_owned(),
            ..options
        };
        let repo = GitRepo::clone_with_auth_options(
            &options,
            auth.as_ref(),
            registration.flag(),
            |event| {
                let _ = on_progress.send(event);
            },
        )?;
        if let Ok(info) = dc_git::validate_clone_url(&options.url) {
            let _ = dc_git::record_clone_url(&trust_store_dir(), &info.display_url);
        }
        Ok(repo.root().to_string_lossy().into_owned())
    })
    .await
    .map_err(join_err)?
}

/// Requests cancellation of a running clone; `false` for an unknown id.
#[tauri::command]
pub async fn git_clone_cancel(clone_id: String) -> DcResult<bool> {
    Ok(CLONE_REGISTRY.cancel(&clone_id))
}

/// Live validation of URL and target (`destination` typed, or `base_directory` + derived name).
#[tauri::command]
pub async fn git_clone_validate_target(
    url: String,
    destination: Option<String>,
    base_directory: Option<String>,
) -> DcResult<CloneTargetValidation> {
    tokio::task::spawn_blocking(move || {
        let config_dir = trust_store_dir();
        let session = CLONE_SESSION_GRANTS.snapshot();
        Ok(dc_git::validate_clone_target(
            &url,
            destination.as_deref(),
            base_directory.as_deref(),
            dc_git::user_home_dir().as_deref(),
            |parent| dc_core::is_clone_parent_authorized(&config_dir, &session, parent),
        ))
    })
    .await
    .map_err(join_err)?
}

/// Configured clone folder, else `<home>/DevCommanderProjects`.
#[tauri::command]
pub async fn git_clone_default_directory() -> DcResult<String> {
    tokio::task::spawn_blocking(|| {
        dc_git::default_clone_directory(
            &trust_store_dir(),
            None,
            dc_git::user_home_dir().as_deref(),
        )
        .map(|p| p.to_string_lossy().into_owned())
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No home directory is known"))
    })
    .await
    .map_err(join_err)?
}

/// Native folder dialog for the clone base folder; the picked folder is released for cloning
/// for this session.
#[tauri::command]
pub async fn git_clone_pick_directory<R: Runtime>(
    app: AppHandle<R>,
    default_path: Option<String>,
) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file().set_title("Clone Into");
    if let Some(dir) = default_path
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .and_then(|d| dc_git::expand_home(&d, dc_git::user_home_dir().as_deref()))
        .filter(|d| d.is_dir())
    {
        builder = builder.set_directory(dir);
    }
    builder.pick_folder(move |picked| {
        let _ = tx.send(picked.and_then(|p| p.into_path().ok()));
    });
    let Some(picked): Option<PathBuf> = rx.await.ok().flatten() else {
        return Ok(None);
    };
    // Same rules as a persisted release: never a filesystem root (`grant` refuses it), and the
    // home folder, a folder above it or a hidden folder only after the native warning.
    if dc_core::is_too_broad_for_clone_grant(&picked) {
        CLONE_SESSION_GRANTS.grant(&picked)?;
    }
    if dc_git::clone_grant_warning(&picked, dc_git::user_home_dir().as_deref()).is_some() {
        match confirm_clone_parent_natively(&app, &picked).await {
            Ok(()) => {}
            Err(err) if err.code == DcErrorCode::Cancelled => return Ok(None),
            Err(err) => return Err(err),
        }
    }
    CLONE_SESSION_GRANTS.grant(&picked)?;
    Ok(Some(picked.to_string_lossy().into_owned()))
}

/// Native confirmation outside the WebView before a folder is released for cloning.
pub async fn confirm_clone_parent_natively<R: Runtime>(
    app: &AppHandle<R>,
    folder: &Path,
) -> DcResult<()> {
    let warning = dc_git::clone_grant_warning(folder, dc_git::user_home_dir().as_deref());
    let body = format!(
        "Allow the Git-Browser to clone repositories into this folder?\n\n{}\n\n\
         Clones are only written into new or empty subfolders.",
        canonical_display_path(folder)
    );
    let message = match warning {
        Some(warning) => format!("{warning}\n\n{body}"),
        None => body,
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app
        .dialog()
        .message(message)
        .title("Allow Cloning Into This Folder - Git-Browser")
        .kind(if warning.is_some() {
            MessageDialogKind::Warning
        } else {
            MessageDialogKind::Info
        })
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Allow Cloning Here".to_string(),
            "Cancel".to_string(),
        ));
    if let Some(window) = app.webview_windows().values().next() {
        builder = builder.parent(window);
    }
    builder.show(move |confirmed| {
        let _ = tx.send(confirmed);
    });
    if rx.await.unwrap_or(false) {
        Ok(())
    } else {
        Err(DcError::with_path(
            DcErrorCode::Cancelled,
            "Cloning into this folder was not allowed.",
            folder,
        ))
    }
}

/// Asks natively whether `parent` may receive clones and persists the grant; `false` when the
/// user declined.
#[tauri::command]
pub async fn git_clone_authorize_parent<R: Runtime>(
    app: AppHandle<R>,
    parent: String,
) -> DcResult<bool> {
    let folder =
        dc_git::resolve_clone_parent_for_grant(&parent, dc_git::user_home_dir().as_deref())?;
    match confirm_clone_parent_natively(&app, &folder).await {
        Ok(()) => {}
        Err(err) if err.code == DcErrorCode::Cancelled => return Ok(false),
        Err(err) => return Err(err),
    }
    tokio::task::spawn_blocking(move || {
        dc_core::authorize_clone_parent(&trust_store_dir(), &folder).map(|_| true)
    })
    .await
    .map_err(join_err)?
}

/// Persisted clone folders.
#[tauri::command]
pub async fn git_clone_list_parents() -> DcResult<Vec<String>> {
    tokio::task::spawn_blocking(|| dc_core::list_clone_parents(&trust_store_dir()))
        .await
        .map_err(join_err)?
}

/// Revokes a persisted clone folder.
#[tauri::command]
pub async fn git_clone_revoke_parent(parent: String) -> DcResult<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        dc_core::revoke_clone_parent(&trust_store_dir(), Path::new(&parent))
    })
    .await
    .map_err(join_err)?
}

/// Repository URL history (newest first, without credentials).
#[tauri::command]
pub async fn git_clone_url_history() -> DcResult<Vec<String>> {
    tokio::task::spawn_blocking(|| dc_git::load_clone_url_history(&trust_store_dir()))
        .await
        .map_err(join_err)?
}

/// Empties the repository URL history.
#[tauri::command]
pub async fn git_clone_clear_url_history() -> DcResult<()> {
    tokio::task::spawn_blocking(|| dc_git::clear_clone_url_history(&trust_store_dir()))
        .await
        .map_err(join_err)?
}

/// App exit: stops every running clone and waits for its cleanup.
pub fn cancel_all_clones_on_exit() {
    CLONE_REGISTRY.cancel_all_and_wait(Duration::from_secs(5));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestTrustDirGuard;
    use tempfile::TempDir;

    #[tokio::test]
    async fn clone_start_requires_a_released_parent_and_cancel_of_unknown_id_is_false() {
        let cfg = TempDir::new().expect("cfg");
        let _guard = TestTrustDirGuard::new(cfg.path());
        let base = TempDir::new().expect("base");
        let dest = base.path().join("repo");
        let app = tauri::test::mock_app();
        app.manage(StandaloneBridgeState::default());
        let err = git_clone_start(
            CloneOptions {
                url: "/does/not/matter.git".to_string(),
                destination: dest.to_string_lossy().into_owned(),
                depth: None,
                account_id: None,
            },
            "bridge-1".to_string(),
            Channel::new(|_| Ok(())),
            app.state::<StandaloneBridgeState>(),
        )
        .await
        .expect_err("not released");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.clone.destinationNotAuthorized")
        );
        assert!(!dest.exists());
        assert!(require_authorized_clone_destination(&dest.to_string_lossy()).is_err());

        dc_core::authorize_clone_parent(cfg.path(), base.path()).expect("grant");
        assert!(require_authorized_clone_destination(&dest.to_string_lossy()).is_ok());
        assert!(
            !git_clone_cancel("unknown".to_string())
                .await
                .expect("cancel")
        );
        assert!(CLONE_REGISTRY.is_empty());
    }
}
