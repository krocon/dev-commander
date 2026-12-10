//! Productive Tauri IPC commands for the Prompt 027 Extension Platform:
//! - Unified `dc-extension.toml` / `.json` installation & per-workspace disable
//! - Live WebAssembly Component Model (WIT v1) host activation, commands, diagnostics,
//!   completions, hover, code actions, and AI Chat slash commands / context providers
//! - SHA-256-verified SSRF-hardened LSP/DAP binary downloads
//! - Static/private extension registries, `.dc/extensions.json` recommendations, and
//!   honest Open VSX VSIX declarative-vs-code compatibility audits.

use crate::commands::{BackendState, app_config_dir};
use crate::extension_contributions_sync::sync_all_extension_contributions;
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_ext::{
    ExtensionBinaryDownloadResult, ExtensionChatResponseDto, ExtensionCodeActionDto,
    ExtensionCommandExecutionResult, ExtensionCompletionDto, ExtensionDiagnosticDto,
    ExtensionDocumentSnapshot, ExtensionHostManager, ExtensionHostSnapshot, ExtensionHoverDto,
    ExtensionNetworkPolicy, ExtensionPermission, ExtensionPositionDto, ExtensionRegistrySourceDto,
    ExtensionRegistryState, MAX_EXT_BINARY_DOWNLOAD_BYTES, StaticRegistryIndex,
    UnifiedExtensionInstallResult, VsixCompatibilityReport, WorkspaceRecommendations,
    audit_extracted_vsix_dir, audit_vsix_archive_bytes, discover_extensions_unified,
    download_verified_extension_binary, fetch_static_registry_index, install_from_static_registry,
    install_unified_extension, load_registry_sources, parse_workspace_recommendations_unified,
    preview_unified_extension_source, resolve_installed_vsix_dir, save_registry_sources,
    set_extension_workspace_disabled,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Background extension host task failed: {err}"),
    )
}

fn resolve_workspace_root_for_ext(
    workspace_root: Option<&str>,
    state: &BackendState,
) -> DcResult<PathBuf> {
    if let Some(raw) = workspace_root.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(raw));
    }
    state.active_workspace_root().ok_or_else(|| {
        DcError::new(
            DcErrorCode::PermissionDenied,
            "No active trusted local workspace for extension operation",
        )
    })
}

fn extract_https_host(raw: &str) -> Option<String> {
    let rest = raw
        .trim()
        .strip_prefix("https://")
        .or_else(|| raw.trim().strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = host_port.split(':').next()?.trim();
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Mirrors `trust::require_trusted_workspace_or_active`: checks BOTH the active local workspace
/// AND any explicit `workspace_root` when both are set (fail-closed if either is untrusted).
pub(crate) fn check_local_workspace_trusted(
    workspace_root: Option<&str>,
    state: &BackendState,
) -> bool {
    let explicit = workspace_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let active = state.active_workspace_root();
    match (explicit.as_deref(), active.as_deref()) {
        (Some(exp), Some(act)) => is_workspace_trusted(act) && is_workspace_trusted(exp),
        (Some(exp), None) => is_workspace_trusted(exp),
        (None, Some(act)) => is_workspace_trusted(act),
        (None, None) => false,
    }
}

// ---------------------------------------------------------------------------
// 1. Unified Extension Preview, Install, Uninstall & Per-Workspace Disable
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ext_preview_local_folder(folder_path: String) -> DcResult<dc_ext::InstalledExtension> {
    let path = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || preview_unified_extension_source(&path))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_uninstall_extension(
    extension_id: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);
    let editors = Arc::clone(&state.editors);
    let ws_opt = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());
    tokio::task::spawn_blocking(move || {
        let removed = dc_ext::uninstall_unified_extension(&cfg, &extension_id, Some(&host))?;
        sync_all_extension_contributions(
            &cfg,
            ws_opt.as_deref(),
            true,
            Some(&host),
            Some(&editors),
        );
        Ok(removed)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_install_unified(
    source_path: String,
    confirmed: bool,
    approved_permissions: Vec<ExtensionPermission>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<UnifiedExtensionInstallResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let source = PathBuf::from(source_path.trim());
    if source.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension source path must not be empty",
        ));
    }
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);
    let editors = Arc::clone(&state.editors);
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;

    tokio::task::spawn_blocking(move || {
        let result =
            install_unified_extension(&cfg, &source, confirmed, true, &approved_permissions)?;
        if result.extension.manifest.wasm.is_some() {
            let discovered = discover_extensions_unified(&cfg, Some(&ws_root), None, true)?;
            let _ = host.activate_for_event(&discovered, "onStartup", &ws_root, &cfg, true);
        }
        sync_all_extension_contributions(&cfg, Some(&ws_root), true, Some(&host), Some(&editors));
        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_set_workspace_disabled(
    workspace_root: String,
    extension_id: String,
    disabled: bool,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionRegistryState> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let cfg = app_config_dir();
    let ws_root = PathBuf::from(workspace_root);
    let host = Arc::clone(&state.extension_host);
    let editors = Arc::clone(&state.editors);

    tokio::task::spawn_blocking(move || {
        let updated = set_extension_workspace_disabled(&cfg, &ws_root, &extension_id, disabled)?;
        if disabled {
            let _ = host.unload_extension(&extension_id);
        }
        sync_all_extension_contributions(&cfg, Some(&ws_root), true, Some(&host), Some(&editors));
        Ok(updated)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// 2. Productive WASM Component Host Runtime Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ext_host_snapshot(
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionHostSnapshot> {
    let trusted = check_local_workspace_trusted(workspace_root.as_deref(), &state);
    let cfg = app_config_dir();
    let ws_opt = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());
    let host = Arc::clone(&state.extension_host);
    tokio::task::spawn_blocking(move || {
        if !trusted {
            host.sync_workspace_trust(false)?;
            sync_all_extension_contributions(&cfg, ws_opt.as_deref(), false, Some(&host), None);
        }
        let discovered =
            discover_extensions_unified(&cfg, ws_opt.as_deref(), None, trusted).unwrap_or_default();
        host.snapshot_for_workspace(&discovered, &cfg, ws_opt.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_activate_event(
    activation_event: String,
    workspace_root: Option<String>,
    profile_id: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionHostSnapshot> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);
    let editors = Arc::clone(&state.editors);

    tokio::task::spawn_blocking(move || {
        let discovered =
            discover_extensions_unified(&cfg, Some(&ws_root), profile_id.as_deref(), true)?;
        let _ = host.activate_for_event(&discovered, &activation_event, &ws_root, &cfg, true)?;
        sync_all_extension_contributions(&cfg, Some(&ws_root), true, Some(&host), Some(&editors));
        host.snapshot_for_workspace(&discovered, &cfg, Some(&ws_root))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_execute_command(
    command_id: String,
    args_json: Option<String>,
    active_doc: Option<ExtensionDocumentSnapshot>,
    workspace_root: Option<String>,
    profile_id: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionCommandExecutionResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);
    let args = args_json.unwrap_or_else(|| "{}".to_string());

    tokio::task::spawn_blocking(move || {
        let discovered =
            discover_extensions_unified(&cfg, Some(&ws_root), profile_id.as_deref(), true)?;
        let res = host.execute_command(
            &discovered,
            &command_id,
            &args,
            active_doc.as_ref(),
            &ws_root,
            &cfg,
            true,
        )?;
        sync_all_extension_contributions(&cfg, Some(&ws_root), true, Some(&host), None);
        Ok(res)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_analyze_document(
    doc: ExtensionDocumentSnapshot,
    workspace_root: Option<String>,
    profile_id: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ExtensionDiagnosticDto>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered =
            discover_extensions_unified(&cfg, Some(&ws_root), profile_id.as_deref(), true)?;
        host.analyze_document(&discovered, &doc, &ws_root, &cfg, true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_provide_completions(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ExtensionCompletionDto>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered = discover_extensions_unified(&cfg, Some(&ws_root), None, true)?;
        host.provide_completions(&discovered, &doc, position, &ws_root, &cfg, true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_provide_hover(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ExtensionHoverDto>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered = discover_extensions_unified(&cfg, Some(&ws_root), None, true)?;
        host.provide_hover(&discovered, &doc, position, &ws_root, &cfg, true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_provide_code_actions(
    doc: ExtensionDocumentSnapshot,
    line: u32,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ExtensionCodeActionDto>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered = discover_extensions_unified(&cfg, Some(&ws_root), None, true)?;
        host.provide_code_actions(&discovered, &doc, line, &ws_root, &cfg, true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_chat_slash_command(
    name: String,
    prompt: String,
    active_doc: Option<ExtensionDocumentSnapshot>,
    workspace_root: Option<String>,
    profile_id: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionChatResponseDto> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered =
            discover_extensions_unified(&cfg, Some(&ws_root), profile_id.as_deref(), true)?;
        host.handle_chat_slash_command(
            &discovered,
            &name,
            &prompt,
            active_doc.as_ref(),
            &ws_root,
            &cfg,
            true,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_host_chat_context(
    provider_id: String,
    query: String,
    active_doc: Option<ExtensionDocumentSnapshot>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);

    tokio::task::spawn_blocking(move || {
        let discovered = discover_extensions_unified(&cfg, Some(&ws_root), None, true)?;
        host.resolve_chat_context(
            &discovered,
            &provider_id,
            &query,
            active_doc.as_ref(),
            &ws_root,
            &cfg,
            true,
        )
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// 3. SHA-256-Verified Binary Download for Extension LSP/DAP Servers
// ---------------------------------------------------------------------------

/// Verifies that `(url, expected_sha256)` matches an explicitly declared binary download artifact
/// in `extension_id`'s manifest OR a live WIT `configure-server` entry from that extension,
/// returning the exact allowlisted download + redirect hosts. Rejects any undeclared URL/SHA-256!
pub(crate) fn resolve_declared_binary_download_hosts(
    cfg: &Path,
    ws_opt: Option<&Path>,
    host: &ExtensionHostManager,
    extension_id: &str,
    url: &str,
    expected_sha256: &str,
) -> DcResult<Vec<String>> {
    let discovered = discover_extensions_unified(cfg, ws_opt, None, true)?;
    let ext = discovered
        .into_iter()
        .find(|e| e.manifest.id == extension_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Installed extension '{extension_id}' not found"),
            )
        })?;

    let mut hosts: BTreeSet<String> = ext
        .manifest
        .allowed_network_hosts
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();

    let mut artifact_matched = false;
    let check_spec =
        |spec: &dc_ext::BinaryDownloadSpec, hosts: &mut BTreeSet<String>, matched: &mut bool| {
            let mut this_spec_matched = false;
            if let (Some(u), Some(s)) = (&spec.url, &spec.sha256)
                && u.trim() == url.trim()
                && s.trim().eq_ignore_ascii_case(expected_sha256.trim())
            {
                this_spec_matched = true;
                if let Some(h) = extract_https_host(u) {
                    hosts.insert(h);
                }
            }
            for p in &spec.platforms {
                if p.url.trim() == url.trim()
                    && p.sha256.trim().eq_ignore_ascii_case(expected_sha256.trim())
                {
                    this_spec_matched = true;
                    if let Some(h) = extract_https_host(&p.url) {
                        hosts.insert(h);
                    }
                }
            }
            if this_spec_matched {
                *matched = true;
                for rh in &spec.allowed_redirect_hosts {
                    let clean = rh.trim().to_ascii_lowercase();
                    if !clean.is_empty() {
                        hosts.insert(clean);
                    }
                }
            }
        };

    for ls in &ext.manifest.contributes.language_servers {
        if let Some(ref dl) = ls.download {
            check_spec(dl, &mut hosts, &mut artifact_matched);
        }
    }
    for dap in &ext.manifest.contributes.debug_adapters {
        if let Some(ref dl) = dap.download {
            check_spec(dl, &mut hosts, &mut artifact_matched);
        }
    }

    // Also accept artifacts dynamically registered by this extension via WIT `configure-server`.
    if let Ok(wit_servers) = host.active_server_configs() {
        for srv in wit_servers {
            if srv.extension_id != extension_id {
                continue;
            }
            if let (Some(u), Some(s)) = (&srv.download_url, &srv.sha256)
                && u.trim() == url.trim()
                && s.trim().eq_ignore_ascii_case(expected_sha256.trim())
            {
                artifact_matched = true;
                if let Some(h) = extract_https_host(u) {
                    hosts.insert(h);
                }
            }
        }
    }

    if !artifact_matched {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Binary download URL '{url}' with SHA-256 '{expected_sha256}' is not declared in extension '{extension_id}' manifest or WIT configure-server entries"
            ),
        ));
    }

    Ok(hosts.into_iter().collect())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ext_download_verified_binary(
    extension_id: String,
    server_id: String,
    url: String,
    expected_sha256: String,
    binary_name: String,
    confirmed: bool,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ExtensionBinaryDownloadResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Downloading a server/adapter binary requires explicit user confirmation",
        ));
    }
    let cfg = app_config_dir();
    let cfg_lookup = cfg.clone();
    let ext_id_lookup = extension_id.clone();
    let url_lookup = url.clone();
    let sha_lookup = expected_sha256.clone();
    let ws_opt = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());
    let ws_sync = ws_opt.clone();
    let host_lookup = Arc::clone(&state.extension_host);
    let host_sync = Arc::clone(&state.extension_host);

    let allowed_hosts = tokio::task::spawn_blocking(move || {
        resolve_declared_binary_download_hosts(
            &cfg_lookup,
            ws_opt.as_deref(),
            &host_lookup,
            &ext_id_lookup,
            &url_lookup,
            &sha_lookup,
        )
    })
    .await
    .map_err(join_err)??;

    let policy = ExtensionNetworkPolicy::for_hosts(allowed_hosts)
        .with_max_body_bytes(MAX_EXT_BINARY_DOWNLOAD_BYTES);
    let safe_ext = extension_id.replace(['/', '\\', '.'], "_");
    let safe_srv = server_id.replace(['/', '\\', '.'], "_");
    let dest_dir = cfg
        .join("extensions")
        .join("binaries")
        .join(safe_ext)
        .join(safe_srv);

    let (binary_path, sha256, bytes_downloaded) = download_verified_extension_binary(
        &url,
        &expected_sha256,
        &dest_dir,
        &binary_name,
        &policy,
    )
    .await?;

    let cfg_sync = cfg.clone();
    let _ = tokio::task::spawn_blocking(move || {
        sync_all_extension_contributions(
            &cfg_sync,
            ws_sync.as_deref(),
            true,
            Some(&host_sync),
            None,
        );
    })
    .await;

    Ok(ExtensionBinaryDownloadResult {
        extension_id,
        server_id,
        binary_path: binary_path.to_string_lossy().into_owned(),
        sha256,
        bytes_downloaded,
    })
}

// ---------------------------------------------------------------------------
// 4. Static / Private Registries, Workspace Recommendations & VSIX Audit
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ext_registry_list_sources() -> DcResult<Vec<ExtensionRegistrySourceDto>> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || load_registry_sources(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_registry_save_sources(
    sources: Vec<ExtensionRegistrySourceDto>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ExtensionRegistrySourceDto>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || save_registry_sources(&cfg, &sources))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_registry_fetch_index(
    base_url: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<StaticRegistryIndex> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    fetch_static_registry_index(&base_url, false).await
}

#[tauri::command]
pub async fn ext_registry_install_package(
    base_url: String,
    package_id: String,
    version: Option<String>,
    confirmed: bool,
    approved_permissions: Vec<ExtensionPermission>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<UnifiedExtensionInstallResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let ws_root = resolve_workspace_root_for_ext(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let result = install_from_static_registry(
        &base_url,
        &package_id,
        version.as_deref(),
        &cfg,
        confirmed,
        true,
        &approved_permissions,
        false,
    )
    .await?;

    let host = Arc::clone(&state.extension_host);
    let editors = Arc::clone(&state.editors);
    let has_wasm = result.extension.manifest.wasm.is_some();
    let cfg_sync = cfg.clone();
    tokio::task::spawn_blocking(move || {
        if has_wasm
            && let Ok(discovered) =
                discover_extensions_unified(&cfg_sync, Some(&ws_root), None, true)
        {
            let _ = host.activate_for_event(&discovered, "onStartup", &ws_root, &cfg_sync, true);
        }
        sync_all_extension_contributions(
            &cfg_sync,
            Some(&ws_root),
            true,
            Some(&host),
            Some(&editors),
        );
    })
    .await
    .map_err(join_err)?;

    Ok(result)
}

#[tauri::command]
pub async fn ext_workspace_recommendations(
    workspace_root: String,
) -> DcResult<WorkspaceRecommendations> {
    let ws = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || parse_workspace_recommendations_unified(&ws))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_audit_vsix_path(
    package_id: String,
    target_path: Option<String>,
) -> DcResult<VsixCompatibilityReport> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let path = match target_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => PathBuf::from(raw),
            None => resolve_installed_vsix_dir(&cfg, &package_id).unwrap_or_else(|| {
                let sanitized = package_id.replace(['/', '\\'], "_");
                cfg.join("marketplace").join("packages").join(sanitized)
            }),
        };
        if path.is_dir() {
            audit_extracted_vsix_dir(&package_id, &path)
        } else if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|err| DcError::from_io(err, &path))?;
            audit_vsix_archive_bytes(&package_id, &bytes)
        } else {
            Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!("VSIX directory or archive not found for '{package_id}'"),
                &path,
            ))
        }
    })
    .await
    .map_err(join_err)?
}

/// Validates that a local extension source folder or archive is trusted before installation.
#[allow(dead_code)]
pub(crate) fn require_trusted_extension_source(path: &Path) -> DcResult<()> {
    require_trusted_workspace(path)
}

// ---------------------------------------------------------------------------
// 5. ts-rs Type Declarations & Golden IPC Contract Fixtures
// ---------------------------------------------------------------------------

pub fn extension_ipc_ts_declarations() -> Vec<(String, String)> {
    use ts_rs::TS;
    let cfg = ts_rs::Config::default();
    vec![
        (
            "ExtensionPositionDto".to_string(),
            dc_ext::ExtensionPositionDto::decl(&cfg),
        ),
        (
            "ExtensionTextRangeDto".to_string(),
            dc_ext::ExtensionTextRangeDto::decl(&cfg),
        ),
        (
            "ExtensionTextEditDto".to_string(),
            dc_ext::ExtensionTextEditDto::decl(&cfg),
        ),
        (
            "ExtensionDocumentSnapshot".to_string(),
            dc_ext::ExtensionDocumentSnapshot::decl(&cfg),
        ),
        (
            "ExtensionRuntimeCommandDto".to_string(),
            dc_ext::ExtensionRuntimeCommandDto::decl(&cfg),
        ),
        (
            "ExtensionStatusBarItemDto".to_string(),
            dc_ext::ExtensionStatusBarItemDto::decl(&cfg),
        ),
        (
            "ExtensionNotificationDto".to_string(),
            dc_ext::ExtensionNotificationDto::decl(&cfg),
        ),
        (
            "ExtensionDiagnosticDto".to_string(),
            dc_ext::ExtensionDiagnosticDto::decl(&cfg),
        ),
        (
            "ExtensionCompletionDto".to_string(),
            dc_ext::ExtensionCompletionDto::decl(&cfg),
        ),
        (
            "ExtensionHoverDto".to_string(),
            dc_ext::ExtensionHoverDto::decl(&cfg),
        ),
        (
            "ExtensionCodeActionDto".to_string(),
            dc_ext::ExtensionCodeActionDto::decl(&cfg),
        ),
        (
            "ExtensionServerConfigDto".to_string(),
            dc_ext::ExtensionServerConfigDto::decl(&cfg),
        ),
        (
            "ExtensionChatSlashCommandDto".to_string(),
            dc_ext::ExtensionChatSlashCommandDto::decl(&cfg),
        ),
        (
            "ExtensionChatContextProviderDto".to_string(),
            dc_ext::ExtensionChatContextProviderDto::decl(&cfg),
        ),
        (
            "ExtensionChatResponseDto".to_string(),
            dc_ext::ExtensionChatResponseDto::decl(&cfg),
        ),
        (
            "ExtensionCommandExecutionResult".to_string(),
            dc_ext::ExtensionCommandExecutionResult::decl(&cfg),
        ),
        (
            "ExtensionRuntimeStatusDto".to_string(),
            dc_ext::ExtensionRuntimeStatusDto::decl(&cfg),
        ),
        (
            "ExtensionHostSnapshot".to_string(),
            dc_ext::ExtensionHostSnapshot::decl(&cfg),
        ),
        (
            "VsixCompatibilityReport".to_string(),
            dc_ext::VsixCompatibilityReport::decl(&cfg),
        ),
        (
            "UnifiedExtensionInstallResult".to_string(),
            dc_ext::UnifiedExtensionInstallResult::decl(&cfg),
        ),
        (
            "ExtensionBinaryDownloadResult".to_string(),
            dc_ext::ExtensionBinaryDownloadResult::decl(&cfg),
        ),
        (
            "StaticRegistryRelease".to_string(),
            dc_ext::StaticRegistryRelease::decl(&cfg),
        ),
        (
            "StaticRegistryPackage".to_string(),
            dc_ext::StaticRegistryPackage::decl(&cfg),
        ),
        (
            "StaticRegistryIndex".to_string(),
            dc_ext::StaticRegistryIndex::decl(&cfg),
        ),
        (
            "ExtensionRegistrySourceDto".to_string(),
            dc_ext::ExtensionRegistrySourceDto::decl(&cfg),
        ),
        (
            "WorkspaceRecommendations".to_string(),
            dc_ext::WorkspaceRecommendations::decl(&cfg),
        ),
    ]
}

pub fn extension_ipc_golden_fixtures() -> Value {
    json!({
        "extensionHostSnapshot": ExtensionHostSnapshot {
            restricted_mode: false,
            has_installed_wasm_extensions: true,
            disabled_for_active_workspace: vec![],
            loaded_extensions: vec![dc_ext::ExtensionRuntimeStatusDto {
                extension_id: "dev-commander.reference-todo-linter".to_string(),
                version: "1.0.0".to_string(),
                active: true,
                fuel_consumed_total: 24930,
                activation_events: vec!["onStartup".to_string()],
                last_error: None,
            }],
            commands: vec![dc_ext::ExtensionRuntimeCommandDto {
                extension_id: "dev-commander.reference-todo-linter".to_string(),
                id: "referenceTodo.scanSummary".to_string(),
                title: "TODO Linter: Summarize Open TODOs".to_string(),
                category: Some("TODO Linter".to_string()),
            }],
            status_bar_items: vec![dc_ext::ExtensionStatusBarItemDto {
                extension_id: "dev-commander.reference-todo-linter".to_string(),
                id: "referenceTodo.counter".to_string(),
                text: "TODOs: 2".to_string(),
                tooltip: Some("Click to summarize open TODOs".to_string()),
                command_id: Some("referenceTodo.scanSummary".to_string()),
            }],
            notifications: vec![],
            diagnostics: vec![],
            server_configs: vec![],
            chat_slash_commands: vec![dc_ext::ExtensionChatSlashCommandDto {
                extension_id: "dev-commander.reference-todo-linter".to_string(),
                name: "todo-audit".to_string(),
                description: "Summarize open TODO/FIXME items".to_string(),
                argument_hint: Some("[filter]".to_string()),
            }],
            chat_context_providers: vec![dc_ext::ExtensionChatContextProviderDto {
                extension_id: "dev-commander.reference-todo-linter".to_string(),
                id: "todo-list".to_string(),
                label: "Active File TODOs".to_string(),
                description: "Provides open TODO annotations".to_string(),
            }],
            logs: vec!["[INFO] Activated reference-todo-linter".to_string()],
        },
        "vsixCompatibilityReport": VsixCompatibilityReport {
            package_id: "acme.sample-hybrid".to_string(),
            has_unexecuted_code: true,
            adopted_declarative: vec!["Color Themes (1)".to_string()],
            ignored_code_parts: vec!["JS entrypoint './dist/extension.js' is NOT executed".to_string()],
            summary: "Declarative assets adopted; JS code is not executed.".to_string(),
        },
        "staticRegistryIndex": StaticRegistryIndex {
            schema_version: 1,
            registry_id: "local-team-registry".to_string(),
            name: "Team Static Registry".to_string(),
            updated_at: "2026-12-10T00:00:00Z".to_string(),
            packages: vec![],
        },
    })
}
