//! Thin async Tauri IPC commands for `Clone Repository` (Prompt 034). The logic lives in
//! `dc_git::clone*` and `dc_core::clone_authorization`; this layer adds the Rust-owned config
//! directory, the session grants, the registry of running clones and the native dialogs.
//!
//! Trust model: `git_clone_start` only clones into a folder whose parent is released for cloning
//! (trusted local workspace, session grant from `git_clone_pick_directory`, or persisted grant
//! confirmed natively in `git_clone_authorize_parent`), enforced by
//! [`require_authorized_clone_destination`] and checked by `pnpm ipc:check`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use dc_core::{CloneSessionGrants, DcError, DcErrorCode, DcResult, canonical_display_path};
use dc_git::{
    CloneOptions, CloneProgressEvent, CloneRegistry, CloneTargetValidation, GitRepo,
    ResolvedCloneTarget,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::commands::BackendState;
use crate::trust::trust_store_dir;

/// Clones running in this app.
pub(crate) static CLONE_REGISTRY: CloneRegistry = CloneRegistry::new();
/// Folders picked through `git_clone_pick_directory` in this app session.
pub(crate) static CLONE_SESSION_GRANTS: CloneSessionGrants = CloneSessionGrants::new();

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

/// Clone guard: the canonical parent of `destination` must be released for cloning.
pub(crate) fn require_authorized_clone_destination(
    destination: &str,
) -> DcResult<ResolvedCloneTarget> {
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
    state: State<'_, BackendState>,
) -> DcResult<String> {
    let uses_account = options
        .account_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|id| !id.is_empty());
    if uses_account {
        crate::sync_onboarding_commands::require_welcome_or_trusted_local_workspace(None, &state)?;
    }
    let store = crate::git_hosting_commands::vcs_secret_store();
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
        // Clone exactly into the canonical folder that was authorized.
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

/// Configured clone folder, else the parent of the active local project, else
/// `<home>/DevCommanderProjects`.
#[tauri::command]
pub async fn git_clone_default_directory(state: State<'_, BackendState>) -> DcResult<String> {
    let active = state.active_workspace_root();
    tokio::task::spawn_blocking(move || {
        dc_git::default_clone_directory(
            &trust_store_dir(),
            active.as_deref(),
            dc_git::user_home_dir().as_deref(),
        )
        .map(|p| p.to_string_lossy().into_owned())
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No home directory is known"))
    })
    .await
    .map_err(join_err)?
}

async fn pick_folder_natively(app: &AppHandle, default_path: Option<String>) -> Option<PathBuf> {
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    if let Some(answer) = crate::e2e_harness::clone_pick_directory_answer() {
        let _ = (app, default_path);
        return Some(PathBuf::from(answer));
    }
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
    if let Some(main_window) = app.get_webview_window("main") {
        builder = builder.set_parent(&main_window);
    }
    builder.pick_folder(move |picked| {
        let _ = tx.send(picked.and_then(|p| p.into_path().ok()));
    });
    rx.await.ok().flatten()
}

/// Native folder dialog for the clone base folder; the picked folder is released for cloning
/// for this session. The general `pick_folder_dialog` never releases anything.
#[tauri::command]
pub async fn git_clone_pick_directory(
    app: AppHandle,
    default_path: Option<String>,
) -> DcResult<Option<String>> {
    let Some(picked) = pick_folder_natively(&app, default_path).await else {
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
pub(crate) async fn confirm_clone_parent_natively(app: &AppHandle, folder: &Path) -> DcResult<()> {
    let cancelled = || {
        DcError::with_path(
            DcErrorCode::Cancelled,
            "Cloning into this folder was not allowed.",
            folder,
        )
    };
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    if let Some(accept) = crate::e2e_harness::clone_authorize_answer() {
        let _ = app;
        return if accept { Ok(()) } else { Err(cancelled()) };
    }
    let warning = dc_git::clone_grant_warning(folder, dc_git::user_home_dir().as_deref());
    let body = format!(
        "Allow Dev Commander to clone repositories into this folder?\n\n{}\n\n\
         Clones are only written into new or empty subfolders. A cloned project is not trusted \
         automatically: opening it asks whether you trust its authors.",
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
        .title("Allow Cloning Into This Folder - Dev Commander")
        .kind(if warning.is_some() {
            MessageDialogKind::Warning
        } else {
            MessageDialogKind::Info
        })
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Allow Cloning Here".to_string(),
            "Cancel".to_string(),
        ));
    if let Some(main_window) = app.get_webview_window("main") {
        builder = builder.parent(&main_window);
    }
    builder.show(move |confirmed| {
        let _ = tx.send(confirmed);
    });
    if rx.await.unwrap_or(false) {
        Ok(())
    } else {
        Err(cancelled())
    }
}

/// Asks natively whether `parent` may receive clones and persists the grant; `false` when the
/// user declined.
#[tauri::command]
pub async fn git_clone_authorize_parent(app: AppHandle, parent: String) -> DcResult<bool> {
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

/// Persisted clone folders (Security Center).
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

/// The main window was closed while other windows (detached editors) keep the app alive: the
/// clones started from it must not keep running unseen. Returns how many were cancelled.
pub(crate) fn on_window_destroyed(label: &str) -> usize {
    cancel_clones_for_destroyed_window(&CLONE_REGISTRY, label)
}

pub(crate) fn cancel_clones_for_destroyed_window(registry: &CloneRegistry, label: &str) -> usize {
    if label == crate::webview_windows::MAIN_WINDOW_LABEL {
        registry.cancel_all()
    } else {
        0
    }
}

/// App exit: stops every running clone and waits for its cleanup.
pub(crate) fn cancel_all_clones_on_exit() {
    CLONE_REGISTRY.cancel_all_and_wait(Duration::from_secs(5));
}
