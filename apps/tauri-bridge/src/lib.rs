//! Shared Tauri 2 bridge for Dev Commander standalone desktop apps
//! (Super-Editor, File-Compare, Git-Browser, Shell Console).

pub mod common;
#[cfg(feature = "diff")]
pub mod diff;
#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "editor")]
pub mod editor_compare;
#[cfg(feature = "editor")]
pub mod editor_structure;
#[cfg(feature = "editor")]
pub mod editor_text_context;
#[cfg(feature = "git")]
pub mod git;
/// Clone Repository: clone engine commands with clone destination grants (Prompt 034).
#[cfg(feature = "git")]
pub mod git_clone;
/// VCS Hosting Accounts & Repository Browser commands (Prompt 035).
#[cfg(feature = "git")]
pub mod git_hosting;
/// Multi-path Git staging and rollback commands.
#[cfg(feature = "git")]
pub mod git_paths;
/// Read-only Git commands for other revisions (file content, path diff).
#[cfg(feature = "git")]
pub mod git_revisions;
/// Push preview, stash options and preview, repository facts and hosting web links.
#[cfg(feature = "git")]
pub mod git_sync;
#[cfg(feature = "shell")]
pub mod shell;

use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Runtime, Wry};

#[cfg(feature = "editor")]
use std::collections::HashMap;
#[cfg(any(feature = "editor", feature = "shell"))]
use std::sync::Arc;
#[cfg(feature = "editor")]
use std::sync::Mutex;
#[cfg(feature = "editor")]
use std::sync::atomic::AtomicU64;

/// Shared runtime state managed by every standalone Dev Commander Tauri desktop app.
pub struct StandaloneBridgeState {
    pub has_unsaved_changes: AtomicBool,
    pub allow_close: AtomicBool,
    pub active_workspace_root: std::sync::RwLock<Option<PathBuf>>,
    #[cfg(feature = "editor")]
    pub editors: Arc<dc_editor_core::EditorSessionStore>,
    #[cfg(feature = "editor")]
    pub derived_hub: Arc<editor::EditorDerivedHub>,
    #[cfg(feature = "editor")]
    pub editor_order: Arc<Mutex<Vec<String>>>,
    #[cfg(feature = "editor")]
    pub editor_titles: Arc<Mutex<HashMap<String, String>>>,
    #[cfg(feature = "editor")]
    next_editor_id: AtomicU64,
    #[cfg(feature = "shell")]
    pub pty: Arc<dc_shell::PtyManager>,
}

impl Default for StandaloneBridgeState {
    fn default() -> Self {
        Self {
            has_unsaved_changes: AtomicBool::new(false),
            allow_close: AtomicBool::new(false),
            active_workspace_root: std::sync::RwLock::new(None),
            #[cfg(feature = "editor")]
            editors: Arc::new(dc_editor_core::EditorSessionStore::new()),
            #[cfg(feature = "editor")]
            derived_hub: Arc::new(editor::EditorDerivedHub::default()),
            #[cfg(feature = "editor")]
            editor_order: Arc::new(Mutex::new(Vec::new())),
            #[cfg(feature = "editor")]
            editor_titles: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(feature = "editor")]
            next_editor_id: AtomicU64::new(1),
            #[cfg(feature = "shell")]
            pty: Arc::new(dc_shell::PtyManager::new()),
        }
    }
}

impl StandaloneBridgeState {
    #[cfg(feature = "editor")]
    pub fn next_buffer_id(&self) -> String {
        let id = self.next_editor_id.fetch_add(1, Ordering::Relaxed);
        format!("buf-{id}")
    }

    pub fn active_workspace_root(&self) -> Option<PathBuf> {
        self.active_workspace_root
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set_active_workspace_root(&self, root: Option<PathBuf>) {
        let mut slot = self
            .active_workspace_root
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = root.filter(|p| !p.as_os_str().is_empty());
    }

    pub fn has_any_unsaved_changes(&self) -> bool {
        #[cfg(feature = "editor")]
        {
            self.has_unsaved_changes.load(Ordering::SeqCst) || self.editors.has_any_dirty()
        }
        #[cfg(not(feature = "editor"))]
        {
            self.has_unsaved_changes.load(Ordering::SeqCst)
        }
    }
}

pub(crate) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

/// Returns the authoritative OS application configuration directory determined strictly in Rust
/// (never supplied by WebView IPC arguments). Under `#[cfg(test)]`, honors [`TestTrustDirGuard`].
pub fn app_config_dir() -> PathBuf {
    trust_store_dir()
}

#[cfg(test)]
static TEST_TRUST_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
static TEST_TRUST_DIR_OVERRIDE: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

#[cfg(test)]
pub(crate) struct TestTrustDirGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<PathBuf>,
}

#[cfg(test)]
impl TestTrustDirGuard {
    pub(crate) fn new(dir: &Path) -> Self {
        let lock = TEST_TRUST_DIR_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = slot.replace(dir.to_path_buf());
        drop(slot);
        Self { _lock: lock, prev }
    }
}

#[cfg(test)]
impl Drop for TestTrustDirGuard {
    fn drop(&mut self) {
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = self.prev.take();
    }
}

/// Returns the authoritative trust store directory determined strictly in Rust.
pub fn trust_store_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_TRUST_DIR_OVERRIDE
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return dir;
        }
    }
    dc_core::app_trust_config_dir()
}

/// Central Workspace Trust guard for all dangerous standalone bridge commands.
pub fn require_trusted_workspace(target: &Path) -> DcResult<()> {
    let dir = trust_store_dir();
    dc_core::require_trusted_workspace_in(&dir, target)
}

/// Read-only Workspace Trust check for discovery commands that degrade gracefully in Restricted Mode.
pub fn is_workspace_trusted(target: &Path) -> bool {
    require_trusted_workspace(target).is_ok()
}

/// Trust guard for dangerous standalone commands that require an active trusted local workspace
/// (fail-closed when no workspace is active, when active is `remote://`, or when untrusted).
pub fn require_trusted_workspace_or_active(state: &StandaloneBridgeState) -> DcResult<()> {
    match state.active_workspace_root() {
        Some(active) => {
            if active.to_string_lossy().starts_with("remote://") {
                return Err(DcError::localized(
                    DcErrorCode::PermissionDenied,
                    "errors.restrictedMode",
                    std::collections::BTreeMap::new(),
                    "Remote workspace cannot authorize local action.",
                ));
            }
            require_trusted_workspace(&active)
        }
        None => require_trusted_workspace(Path::new("")),
    }
}

/// Trust guard for Welcome-screen / global hosting account commands in standalone apps:
/// allows when no workspace is open; when a workspace is open, strictly enforces Workspace Trust
/// and blocks `remote://` roots.
pub fn require_welcome_or_trusted_local_workspace(state: &StandaloneBridgeState) -> DcResult<()> {
    if let Some(active) = state.active_workspace_root() {
        if active.to_string_lossy().starts_with("remote://") {
            return Err(DcError::localized(
                DcErrorCode::PermissionDenied,
                "errors.restrictedMode",
                std::collections::BTreeMap::new(),
                "Trusted remote workspace cannot authorize local hosting account access.",
            ));
        }
        require_trusted_workspace(&active)?;
    }
    Ok(())
}

/// Builds a native cross-platform File/Edit/View/Window menu bar for standalone apps.
pub fn build_standalone_menu(app: &AppHandle<Wry>, app_name: &str) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;

    #[cfg(target_os = "macos")]
    {
        let app_sub = Submenu::with_items(
            app,
            app_name,
            true,
            &[
                &PredefinedMenuItem::about(app, None, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::services(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, None)?,
                &PredefinedMenuItem::hide_others(app, None)?,
                &PredefinedMenuItem::show_all(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::quit(app, None)?,
            ],
        )?;
        menu.append(&app_sub)?;
    }

    #[cfg(not(target_os = "macos"))]
    let _ = app_name;

    let open_item = MenuItem::with_id(app, "file.open", "Open...", true, Some("CmdOrCtrl+O"))?;
    let save_item = MenuItem::with_id(app, "file.save", "Save", true, Some("CmdOrCtrl+S"))?;
    let save_as_item = MenuItem::with_id(
        app,
        "file.saveAs",
        "Save As...",
        true,
        Some("CmdOrCtrl+Shift+S"),
    )?;
    let file_sub = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &open_item,
            &save_item,
            &save_as_item,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    menu.append(&file_sub)?;

    let edit_sub = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    menu.append(&edit_sub)?;

    let compact_item = MenuItem::with_id(
        app,
        "view.toggleCompact",
        "Toggle Compact Mode",
        true,
        None::<&str>,
    )?;
    let view_sub = Submenu::with_items(app, "View", true, &[&compact_item])?;
    menu.append(&view_sub)?;

    let window_sub = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;
    menu.append(&window_sub)?;

    Ok(menu)
}

/// Emits a native menu action ID to the active frontend window (`dc://menu-action`).
pub fn emit_menu_action<R: Runtime>(app: &AppHandle<R>, action_id: &str) {
    let _ = app.emit("dc://menu-action", action_id.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn standalone_require_trusted_workspace_blocks_untrusted_and_allows_trusted() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let ws = TempDir::new().expect("ws tempdir");
        let _guard = TestTrustDirGuard::new(cfg.path());

        let denied = require_trusted_workspace(ws.path()).expect_err("untrusted must fail");
        assert_eq!(denied.code, DcErrorCode::PermissionDenied);
        assert!(!is_workspace_trusted(ws.path()));

        dc_core::trust_folder(cfg.path(), ws.path()).expect("trust folder");
        require_trusted_workspace(ws.path()).expect("trusted workspace passes");
        assert!(is_workspace_trusted(ws.path()));
    }

    #[cfg(feature = "shell")]
    #[tokio::test]
    async fn standalone_shell_spawn_returns_permission_denied_in_restricted_mode() {
        use tauri::Manager;

        let cfg = TempDir::new().expect("cfg tempdir");
        let ws = TempDir::new().expect("ws tempdir");
        let _guard = TestTrustDirGuard::new(cfg.path());

        let app = tauri::test::mock_app();
        app.manage(StandaloneBridgeState::default());
        let state = app.state::<StandaloneBridgeState>();

        let req = dc_shell::SpawnShellRequest {
            profile_id: None,
            command: Some("/bin/sh".to_string()),
            args: vec!["-c".to_string(), "echo hi".to_string()],
            cwd: Some(ws.path().to_string_lossy().into_owned()),
            cols: 80,
            rows: 24,
            env: std::collections::BTreeMap::new(),
            env_remove: None,
        };
        let err =
            crate::shell::shell_spawn_session(req, tauri::ipc::Channel::new(|_| Ok(())), state)
                .await
                .expect_err(
                    "untrusted standalone shell_spawn_session must return PermissionDenied",
                );
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    #[cfg(feature = "diff")]
    #[tokio::test]
    async fn standalone_diff_save_and_sync_return_permission_denied_in_restricted_mode() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let ws = TempDir::new().expect("ws tempdir");
        let _guard = TestTrustDirGuard::new(cfg.path());

        let target = ws.path().join("out.txt");
        let err = crate::diff::diff_save_text_file(
            target.to_string_lossy().into_owned(),
            "blocked".to_string(),
        )
        .await
        .expect_err("untrusted diff_save_text_file must fail");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        assert!(!target.exists());

        let sync_err = crate::diff::diff_sync_entry(
            ws.path().to_string_lossy().into_owned(),
            ws.path().to_string_lossy().into_owned(),
            "a.txt".to_string(),
            true,
        )
        .await
        .expect_err("untrusted diff_sync_entry must fail");
        assert_eq!(sync_err.code, DcErrorCode::PermissionDenied);
    }

    #[cfg(feature = "git")]
    #[tokio::test]
    async fn standalone_git_mutating_commands_return_permission_denied_in_restricted_mode() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let ws = TempDir::new().expect("ws tempdir");
        let _guard = TestTrustDirGuard::new(cfg.path());
        let root = ws.path().to_string_lossy().into_owned();

        let push_err = crate::git::git_push(root.clone(), None, None, None, None)
            .await
            .expect_err("untrusted git_push must fail");
        assert_eq!(push_err.code, DcErrorCode::PermissionDenied);

        let fetch_err = crate::git::git_fetch(root.clone(), None, None)
            .await
            .expect_err("untrusted git_fetch must fail");
        assert_eq!(fetch_err.code, DcErrorCode::PermissionDenied);

        let commit_err = crate::git::git_commit(root, "msg".to_string(), None, None)
            .await
            .expect_err("untrusted git_commit must fail");
        assert_eq!(commit_err.code, DcErrorCode::PermissionDenied);
    }
}
