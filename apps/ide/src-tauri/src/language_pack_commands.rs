//! Thin `async` Tauri IPC commands for Language Packs (`dc-editor-core` + `dc-ext`),
//! LSP Server Registry & Auto-Installer (`dc-lsp`), and Custom LSP Servers (Prompt 019).
//!
//! Security invariants:
//! - NO command accepts a `config_dir` parameter; all storage lives under `app_config_dir()`.
//! - All mutating/install/approval commands enforce Workspace Trust (`require_trusted_workspace*`)
//!   and explicit user confirmation (`confirmed: true`) where applicable.
//! - All blocking disk/archive/registry work runs on `tokio::task::spawn_blocking`.

use crate::commands::{BackendState, app_config_dir};
use crate::editor_commands::reload_all_open_buffer_language_packs;
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{
    LanguagePackStatus, LanguagePackSuggestion, list_language_packs, suggest_language_pack_for_path,
};
use dc_ext::{
    InstalledLanguagePackResult, install_language_pack_extension, set_language_pack_enabled,
    sync_language_packs_into_registry, uninstall_language_pack_extension,
};
use dc_lsp::{
    CustomLspServerSpec, CustomLspServersSnapshot, LspInstallProgress, LspInstallResult,
    LspRegistryServerStatus, LspServerInstaller, approve_project_lsp_server,
    list_lsp_registry_statuses, load_custom_servers_snapshot, save_user_custom_servers,
};
use std::path::{Path, PathBuf};
use tauri::State;
use tauri::ipc::Channel;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

#[tauri::command]
pub async fn language_pack_list() -> DcResult<Vec<LanguagePackStatus>> {
    tokio::task::spawn_blocking(|| {
        let cfg = app_config_dir();
        let res = sync_language_packs_into_registry(&cfg).or_else(|_| Ok(list_language_packs()));
        crate::test_runner_helpers::sync_language_pack_test_runners();
        res
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn language_pack_suggest_for_path(path: String) -> DcResult<LanguagePackSuggestion> {
    tokio::task::spawn_blocking(move || Ok(suggest_language_pack_for_path(Path::new(&path))))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn language_pack_set_enabled(
    pack_id: String,
    enabled: bool,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<LanguagePackStatus> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let editors = std::sync::Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        let status = set_language_pack_enabled(&cfg, &pack_id, enabled)?;
        reload_all_open_buffer_language_packs(&editors);
        crate::test_runner_helpers::sync_language_pack_test_runners();
        Ok(status)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn language_pack_install_extension(
    source_path: String,
    confirmed: bool,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InstalledLanguagePackResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing a language pack extension requires explicit user confirmation.",
        ));
    }
    let editors = std::sync::Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        let result = install_language_pack_extension(&cfg, Path::new(&source_path), confirmed)?;
        reload_all_open_buffer_language_packs(&editors);
        crate::test_runner_helpers::sync_language_pack_test_runners();
        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn language_pack_uninstall_extension(
    pack_id: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let editors = std::sync::Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        uninstall_language_pack_extension(&cfg, &pack_id)?;
        reload_all_open_buffer_language_packs(&editors);
        crate::test_runner_helpers::sync_language_pack_test_runners();
        Ok(())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn lsp_registry_list(
    workspace_root: Option<String>,
    active_file_path: Option<String>,
) -> DcResult<Vec<LspRegistryServerStatus>> {
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        let servers_dir = cfg.join("lsp-servers");
        let root_str = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(".");
        let root_path = Path::new(root_str);
        let trusted = is_workspace_trusted(root_path);
        let active_path = active_file_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(Path::new);
        list_lsp_registry_statuses(&servers_dir, root_path, trusted, active_path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn lsp_install_server(
    server_id: String,
    workspace_root: Option<String>,
    confirmed: bool,
    on_progress: Channel<LspInstallProgress>,
    state: State<'_, BackendState>,
) -> DcResult<LspInstallResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Installing LSP server '{server_id}' requires explicit user confirmation (confirmed: true)."
            ),
        ));
    }
    let cfg = app_config_dir();
    let servers_dir = cfg.join("lsp-servers");
    state.lsp.set_config_dir(cfg);
    let root_path = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let installer = LspServerInstaller::new(servers_dir);
    installer
        .install_from_registry(&server_id, &root_path, confirmed, |progress| {
            let _ = on_progress.send(progress);
        })
        .await
}

#[tauri::command]
pub async fn lsp_uninstall_server(
    server_id: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || {
        let servers_dir = app_config_dir().join("lsp-servers");
        let installer = LspServerInstaller::new(servers_dir);
        installer.uninstall_server(&server_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn lsp_load_custom_servers(
    workspace_root: Option<String>,
) -> DcResult<CustomLspServersSnapshot> {
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        let ws_path = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(Path::new);
        let trusted = ws_path.is_some_and(is_workspace_trusted);
        load_custom_servers_snapshot(&cfg, ws_path, trusted)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn lsp_save_user_custom_servers(
    servers: Vec<CustomLspServerSpec>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<CustomLspServerSpec>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        save_user_custom_servers(&cfg, &servers)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn lsp_approve_project_server(
    workspace_root: String,
    server_id: String,
    spec_hash: String,
    approved: bool,
    confirmed: bool,
) -> DcResult<CustomLspServersSnapshot> {
    let ws_path = PathBuf::from(&workspace_root);
    if approved {
        require_trusted_workspace(&ws_path)?;
        if !confirmed {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Approving a project .dc/lsp.json server requires explicit user confirmation.",
            ));
        }
    }
    tokio::task::spawn_blocking(move || {
        let cfg = app_config_dir();
        let trusted = is_workspace_trusted(&ws_path);
        approve_project_lsp_server(
            &cfg, &ws_path, &server_id, &spec_hash, approved, confirmed, trusted,
        )
    })
    .await
    .map_err(join_err)?
}
