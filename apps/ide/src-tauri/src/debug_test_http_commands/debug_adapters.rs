use super::join_err;
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    DebugAdapterInstallProgress, DebugAdapterInstallResult, DebugAdapterInstaller,
    DebugAdapterKind, DebugAdapterRegistryStatus, LaunchConfiguration,
    default_extension_search_dirs, detect_debug_adapters_with_adapters_dir,
    list_adapter_registry_for_trust, resolve_java_debug_plugin_jar,
};
use std::path::{Path, PathBuf};
use tauri::State;
use tauri::ipc::Channel;

/// Returns the IDE-owned debug adapter installation directory determined strictly in Rust.
pub(crate) fn debug_adapters_dir() -> PathBuf {
    app_config_dir().join("debug-adapters")
}

/// Synchronizes any installed `java-debug` OSGi bundle JAR into `LspOrchestrator` for `jdtls`.
pub(crate) fn sync_java_debug_bundles_to_lsp(lsp: &dc_lsp::LspOrchestrator) {
    let adapters_dir = debug_adapters_dir();
    let ext_dirs = default_extension_search_dirs();
    let bundles: Vec<String> = resolve_java_debug_plugin_jar(Some(&adapters_dir), &ext_dirs)
        .map(|p| vec![p.to_string_lossy().into_owned()])
        .unwrap_or_default();
    lsp.set_java_bundles(bundles);
}

// ---------------------------------------------------------------------------
// Prompt 020: Debug Adapter Registry & Verified Installation Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn debug_list_adapter_registry(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
        .unwrap_or_else(|| PathBuf::from("."));
    let adapters_dir = debug_adapters_dir();
    tokio::task::spawn_blocking(move || {
        let trusted = crate::trust::is_workspace_trusted(&root);
        list_adapter_registry_for_trust(&root, Some(&adapters_dir), trusted)
    })
    .await
    .map_err(join_err)?
}

/// Resolves the [`DebugAdapterKind`] for a launch configuration, supporting both built-in
/// launch types and extension-contributed DAP adapters (by `id` or `adapter_type`).
pub(crate) fn resolve_launch_adapter_kind(
    config: &LaunchConfiguration,
    trusted: bool,
) -> Option<DebugAdapterKind> {
    if let Some(kind) = config.try_adapter_kind() {
        return Some(kind);
    }
    if !trusted {
        return None;
    }
    dc_debug::list_extension_debug_adapters()
        .into_iter()
        .find(|ext| {
            ext.id.eq_ignore_ascii_case(&config.r#type)
                || ext.adapter_type.eq_ignore_ascii_case(&config.r#type)
        })
        .map(|ext| {
            DebugAdapterKind::from_launch_type(&ext.adapter_type)
                .unwrap_or(DebugAdapterKind::LldbDap)
        })
}

/// Resolves an available [`dc_debug::DetectedDebugAdapter`] for `debug_start_session`, including
/// extension-contributed DAP adapters ONLY when `trusted` is `true`.
///
/// When `trusted == true` and `launch_type` matches a registered extension DAP adapter (by `id`
/// or `adapter_type`), ONLY that extension's detected adapter (matched by its `ext.id`) is
/// returned -- or `None` (`NotFound`) if its executable is unavailable -- never falling back to a
/// system `lldb-dap` or a different extension.
pub(crate) fn resolve_launch_debug_adapter_with_env(
    root: &Path,
    adapters_dir: Option<&Path>,
    launch_type: &str,
    adapter_kind: DebugAdapterKind,
    trusted: bool,
    path_env: Option<&std::ffi::OsStr>,
) -> Option<dc_debug::DetectedDebugAdapter> {
    if trusted {
        let ext_adapters = dc_debug::list_extension_debug_adapters();
        let matched_ext_id = ext_adapters
            .iter()
            .find(|ext| ext.id.eq_ignore_ascii_case(launch_type))
            .or_else(|| {
                ext_adapters
                    .iter()
                    .find(|ext| ext.adapter_type.eq_ignore_ascii_case(launch_type))
            })
            .map(|ext| ext.id.clone());
        if let Some(ext_id) = matched_ext_id {
            return dc_debug::list_extension_detected_debug_adapters(path_env)
                .into_iter()
                .find(|a| {
                    a.available
                        && a.adapter_id
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&ext_id))
                });
        }
    }

    let detected = detect_debug_adapters_with_adapters_dir(root, adapters_dir);
    detected
        .iter()
        .find(|a| {
            a.available
                && a.adapter_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(launch_type))
        })
        .or_else(|| {
            detected
                .iter()
                .find(|a| a.kind == adapter_kind && a.available)
        })
        .or_else(|| {
            if adapter_kind == DebugAdapterKind::CodeLldb {
                detected
                    .iter()
                    .find(|a| a.kind == DebugAdapterKind::LldbDap && a.available)
            } else {
                None
            }
        })
        .cloned()
}

#[tauri::command]
pub async fn debug_install_adapter(
    adapter_id: String,
    confirmed: bool,
    workspace_root: Option<String>,
    on_progress: Channel<DebugAdapterInstallProgress>,
    state: State<'_, BackendState>,
) -> DcResult<DebugAdapterInstallResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::Cancelled,
            "Debug adapter installation requires explicit user confirmation.",
        ));
    }

    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
        .unwrap_or_else(|| PathBuf::from("."));
    let adapters_dir = debug_adapters_dir();
    let installer = DebugAdapterInstaller::new(adapters_dir);
    let result = installer
        .install_from_manifest(&adapter_id, &root, |progress| {
            let _ = on_progress.send(progress);
        })
        .await?;

    if adapter_id == "java-debug" {
        sync_java_debug_bundles_to_lsp(&state.lsp);
    }

    Ok(result)
}

#[tauri::command]
pub async fn debug_uninstall_adapter(
    adapter_id: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let adapters_dir = debug_adapters_dir();
    let id_clone = adapter_id.clone();
    let removed = tokio::task::spawn_blocking(move || {
        let installer = DebugAdapterInstaller::new(adapters_dir);
        installer.uninstall(&id_clone)
    })
    .await
    .map_err(join_err)??;

    if adapter_id == "java-debug" {
        sync_java_debug_bundles_to_lsp(&state.lsp);
    }

    Ok(removed)
}
