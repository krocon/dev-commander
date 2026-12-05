//! Shared Tauri 2 bridge for Dev Commander standalone desktop apps
//! (Super-Editor, File-Compare, Git-Browser, Shell Console).

pub mod common;
#[cfg(feature = "diff")]
pub mod diff;
#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "git")]
pub mod git;
#[cfg(feature = "shell")]
pub mod shell;

use dc_core::{DcError, DcErrorCode, default_config_dir};
use std::path::PathBuf;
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
    #[cfg(feature = "editor")]
    pub editors: Arc<Mutex<HashMap<String, dc_editor_core::EditorSession>>>,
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
            #[cfg(feature = "editor")]
            editors: Arc::new(Mutex::new(HashMap::new())),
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

    pub fn has_any_unsaved_changes(&self) -> bool {
        if self.has_unsaved_changes.load(Ordering::SeqCst) {
            return true;
        }
        #[cfg(feature = "editor")]
        {
            if self
                .editors
                .lock()
                .map(|guard| guard.values().any(dc_editor_core::EditorSession::is_dirty))
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
}

pub(crate) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

pub fn resolve_config_dir(config_dir: Option<String>) -> PathBuf {
    config_dir
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_config_dir)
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
