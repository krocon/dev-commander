//! Thin `async` Tauri IPC commands for Prompt 029:
//! - OS locale detection & live native menu localization (`i18n_*`)
//! - Secret-free Settings & Profile Sync (`settings_sync_*`)
//! - First-run Onboarding Wizard, Editor Importer & AI Environment Discovery (`onboarding_*`)

use crate::commands::{BackendState, app_config_dir};
use crate::menu::{MenuLocale, build_native_menu_for_locale};
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_acp::discover_agents_with_trust;
use dc_ai::{
    LocalAiModelInfo, ProviderCredentialStatus, SecretStore, load_api_providers,
    probe_local_ai_runtimes, provider_credential_statuses_with_store, validate_secret_value,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, KeymapProfileId, SettingsSyncConfig, SyncBackendMode,
    SyncConflictPayload, SyncConflictResolution, SyncExportResult, SyncImportPreview,
    SyncImportResult, SyncOutcomeStatus, SyncRunOutcome, SyncSecretStripReport,
    SyncedAiProviderEntry, SyncedExtensionsSnapshot, SyncedSnippetEntry, VALID_LOCALE_PREFERENCES,
    detect_system_locale, export_sync_profile_bundle, export_sync_profile_to_file,
    import_sync_profile_from_file, import_sync_profile_json, load_appearance_settings,
    load_keymap_config, load_settings_sync_config, normalize_locale_tag,
    preview_sync_profile_import, resolve_effective_locale, resolve_sync_conflict,
    save_appearance_settings, save_keymap_config, save_settings_sync_config, sync_settings_now,
    validate_sync_target_path,
};
use dc_ext::{
    DetectedExternalEditor, OnboardingImportApplyRequest, OnboardingImportApplyResult,
    OnboardingImportPreview, OnboardingMappedSettings, OnboardingMcpServerPreview,
    OnboardingPreviewItem, OnboardingRulePreview, OnboardingSkippedItem, OnboardingSourceEditor,
    apply_onboarding_editor_import, detect_installed_editors, is_known_editor_config_dir,
    preview_onboarding_editor_import,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};

pub type OnboardingLocalModelInfo = LocalAiModelInfo;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingAcpAgentSummary {
    pub id: String,
    pub name: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingStateDto {
    pub os_locale: String,
    pub saved_locale: String,
    pub effective_locale: String,
    pub onboarding_completed: bool,
    pub detected_editors: Vec<DetectedExternalEditor>,
    pub local_models: Vec<OnboardingLocalModelInfo>,
    pub detected_acp_agents: Vec<OnboardingAcpAgentSummary>,
    pub provider_statuses: Vec<ProviderCredentialStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingCompleteRequest {
    pub locale: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub keymap_profile: Option<String>,
}

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("Task join error: {err}"))
}

#[tauri::command]
pub async fn i18n_detect_os_locale() -> DcResult<String> {
    tokio::task::spawn_blocking(detect_system_locale)
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn i18n_set_native_menu_locale(locale: String, app: AppHandle) -> DcResult<String> {
    let resolved = normalize_locale_tag(&locale).to_string();
    let menu_locale = MenuLocale::from_tag(&resolved);
    let menu = build_native_menu_for_locale(&app, menu_locale).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to build localized native menu: {err}"),
        )
    })?;
    app.set_menu(menu).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to apply localized native menu: {err}"),
        )
    })?;
    Ok(resolved)
}

#[tauri::command]
pub async fn settings_sync_get_config() -> DcResult<SettingsSyncConfig> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_settings_sync_config(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_save_config(
    config: SettingsSyncConfig,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SettingsSyncConfig> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_settings_sync_config(&dir, config))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_export_profile_json(
    device_label: Option<String>,
) -> DcResult<SyncExportResult> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || export_sync_profile_bundle(&dir, device_label.as_deref()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_export_profile_file(
    target_path: String,
    device_label: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SyncExportResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        export_sync_profile_to_file(&dir, &PathBuf::from(target_path), device_label.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_preview_import_json(
    profile_json: String,
) -> DcResult<SyncImportPreview> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || preview_sync_profile_import(&dir, &profile_json))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_import_profile_json(
    profile_json: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SyncImportResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || import_sync_profile_json(&dir, &profile_json))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_import_profile_file(
    source_path: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SyncImportResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        import_sync_profile_from_file(&dir, &PathBuf::from(source_path))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_run(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SyncRunOutcome> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || sync_settings_now(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn settings_sync_resolve_conflict(
    resolution: SyncConflictResolution,
    merged_json: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SyncRunOutcome> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        resolve_sync_conflict(&dir, resolution, merged_json.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn onboarding_get_state(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<OnboardingStateDto> {
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let ws_path = if state.connection.is_remote() {
        None
    } else {
        workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| state.active_workspace_root())
            .filter(|ws| is_workspace_trusted(ws))
    };

    let local_models = probe_local_ai_runtimes(&state.ai_registry.transport).await;

    tokio::task::spawn_blocking(move || {
        let os_locale = detect_system_locale();
        let appearance = load_appearance_settings(&dir)?;
        let effective_locale = resolve_effective_locale(&appearance.locale);
        let detected_editors = detect_installed_editors(ws_path.as_deref());
        let acp_agents =
            discover_agents_with_trust(&dir, ws_path.as_deref(), false).unwrap_or_default();
        let detected_acp_agents = acp_agents
            .into_iter()
            .map(|a| OnboardingAcpAgentSummary {
                id: a.id,
                name: a.name,
                installed: a.installed,
                command: Some(a.command),
            })
            .collect();
        let providers = load_api_providers(&dir).unwrap_or_default();
        let provider_statuses =
            provider_credential_statuses_with_store(&providers, secret_store.as_ref(), None);

        Ok(OnboardingStateDto {
            os_locale,
            saved_locale: appearance.locale,
            effective_locale,
            onboarding_completed: appearance.onboarding_completed,
            detected_editors,
            local_models,
            detected_acp_agents,
            provider_statuses,
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn onboarding_complete(
    request: OnboardingCompleteRequest,
    app: AppHandle,
) -> DcResult<String> {
    let dir = app_config_dir();
    let effective = tokio::task::spawn_blocking(move || {
        let mut appearance = load_appearance_settings(&dir)?;
        let trimmed_locale = request.locale.trim();
        appearance.locale = if VALID_LOCALE_PREFERENCES.contains(&trimmed_locale) {
            trimmed_locale.to_string()
        } else {
            "auto".to_string()
        };
        appearance.onboarding_completed = true;
        let saved = save_appearance_settings(&dir, appearance)?;

        if let Some(ref km_prof) = request.keymap_profile {
            let mut km = load_keymap_config(&dir)?;
            km.active_profile = match km_prof.trim() {
                "vscode" => KeymapProfileId::VsCode,
                "webstorm-win-linux" => KeymapProfileId::WebstormWinLinux,
                _ => KeymapProfileId::WebstormMacos,
            };
            save_keymap_config(&dir, km)?;
        }
        Ok::<String, DcError>(resolve_effective_locale(&saved.locale))
    })
    .await
    .map_err(join_err)??;

    let menu_locale = MenuLocale::from_tag(&effective);
    if let Ok(menu) = build_native_menu_for_locale(&app, menu_locale) {
        let _ = app.set_menu(menu);
    }
    Ok(effective)
}

/// Trust guard for first-run Welcome-Screen onboarding commands:
/// - Blocks whenever connected to a remote workspace (`state.connection.is_remote()` or `remote://`).
/// - Whenever ANY local workspace is open (`active_workspace_root().is_some()`) OR `explicit_root`
///   is supplied, strictly enforces `require_trusted_workspace_or_active` (Restricted Mode stays
///   100% locked!).
/// - Only when NO workspace is open AND no `explicit_root` is supplied (genuine Welcome Screen
///   first-start!) allows global user-config onboarding actions (never writing workspace files).
pub(crate) fn require_welcome_or_trusted_local_workspace(
    explicit_root: Option<&str>,
    state: &BackendState,
) -> DcResult<bool> {
    if state.connection.is_remote() {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.restrictedMode",
            BTreeMap::new(),
            "Local onboarding mutations are blocked while connected to a remote workspace.",
        ));
    }
    let active = state.active_workspace_root();
    if let Some(ref active_root) = active
        && active_root.to_string_lossy().starts_with("remote://")
    {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.restrictedMode",
            BTreeMap::new(),
            "Trusted remote workspace cannot authorize local onboarding mutations.",
        ));
    }
    let explicit = explicit_root.map(str::trim).filter(|s| !s.is_empty());
    if active.is_some() || explicit.is_some() {
        require_trusted_workspace_or_active(explicit_root, state)?;
        return Ok(false);
    }
    Ok(true)
}

#[tauri::command]
pub async fn onboarding_preview_editor_import(
    editor: OnboardingSourceEditor,
    source_dir: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<OnboardingImportPreview> {
    let dir = app_config_dir();
    let ws_path = if state.connection.is_remote() {
        None
    } else {
        workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| state.active_workspace_root())
            .filter(|ws| is_workspace_trusted(ws))
    };
    let src_override = source_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    if let Some(ref custom) = src_override {
        validate_sync_target_path(custom, Some(&dir), false)?;
        if !is_known_editor_config_dir(editor, custom) {
            require_welcome_or_trusted_local_workspace(workspace_root.as_deref(), &state)?;
        }
    }
    // `ws_path` is already filtered to trusted local workspaces only (None in Restricted or Remote mode).
    tokio::task::spawn_blocking(move || {
        preview_onboarding_editor_import(editor, src_override.as_deref(), ws_path.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn onboarding_apply_editor_import(
    mut request: OnboardingImportApplyRequest,
    state: State<'_, BackendState>,
) -> DcResult<OnboardingImportApplyResult> {
    let is_welcome_mode =
        require_welcome_or_trusted_local_workspace(request.workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    if let Some(ref src) = request.source_dir
        && !src.trim().is_empty()
    {
        validate_sync_target_path(std::path::Path::new(src.trim()), Some(&dir), false)?;
    }
    if is_welcome_mode {
        // On Welcome Screen (no open workspace), guarantee zero workspace files are read or written.
        request.workspace_root = None;
    }
    tokio::task::spawn_blocking(move || apply_onboarding_editor_import(&dir, &request))
        .await
        .map_err(join_err)?
}

pub(crate) async fn save_onboarding_provider_key_with_store(
    provider_id: String,
    api_key: String,
    workspace_root: Option<String>,
    state: &BackendState,
    secret_store: Arc<dyn SecretStore>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    require_welcome_or_trusted_local_workspace(workspace_root.as_deref(), state)?;
    validate_secret_value(&api_key)?;
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Unknown AI provider: {provider_id}"),
                )
            })?;
        let account = target
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Provider '{}' does not use an API key", target.label),
                )
            })?;
        // Store strictly in OS Keychain — never written to JSON or Settings Sync!
        secret_store.set_secret(account, api_key.trim())?;
        Ok(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            None,
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn onboarding_save_provider_key(
    provider_id: String,
    api_key: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    require_welcome_or_trusted_local_workspace(workspace_root.as_deref(), &state)?;
    let secret_store: Arc<dyn SecretStore> =
        Arc::clone(&state.ai_registry.secret_store) as Arc<dyn SecretStore>;
    save_onboarding_provider_key_with_store(
        provider_id,
        api_key,
        workspace_root,
        &state,
        secret_store,
    )
    .await
}

pub fn sync_onboarding_ipc_ts_declarations() -> Vec<(String, String)> {
    use ts_rs::TS;
    let cfg = ts_rs::Config::new().with_large_int("number");
    vec![
        ("DcErrorCode".to_string(), DcErrorCode::decl(&cfg)),
        ("DcError".to_string(), DcError::decl(&cfg)),
        ("SyncBackendMode".to_string(), SyncBackendMode::decl(&cfg)),
        (
            "SettingsSyncConfig".to_string(),
            SettingsSyncConfig::decl(&cfg),
        ),
        (
            "SyncSecretStripReport".to_string(),
            SyncSecretStripReport::decl(&cfg),
        ),
        (
            "SyncedSnippetEntry".to_string(),
            SyncedSnippetEntry::decl(&cfg),
        ),
        (
            "SyncedExtensionsSnapshot".to_string(),
            SyncedExtensionsSnapshot::decl(&cfg),
        ),
        (
            "SyncedAiProviderEntry".to_string(),
            SyncedAiProviderEntry::decl(&cfg),
        ),
        ("SyncExportResult".to_string(), SyncExportResult::decl(&cfg)),
        (
            "SyncImportPreview".to_string(),
            SyncImportPreview::decl(&cfg),
        ),
        ("SyncImportResult".to_string(), SyncImportResult::decl(&cfg)),
        (
            "SyncOutcomeStatus".to_string(),
            SyncOutcomeStatus::decl(&cfg),
        ),
        (
            "SyncConflictPayload".to_string(),
            SyncConflictPayload::decl(&cfg),
        ),
        (
            "SyncConflictResolution".to_string(),
            SyncConflictResolution::decl(&cfg),
        ),
        ("SyncRunOutcome".to_string(), SyncRunOutcome::decl(&cfg)),
        (
            "OnboardingSourceEditor".to_string(),
            OnboardingSourceEditor::decl(&cfg),
        ),
        (
            "DetectedExternalEditor".to_string(),
            DetectedExternalEditor::decl(&cfg),
        ),
        (
            "OnboardingMappedSettings".to_string(),
            OnboardingMappedSettings::decl(&cfg),
        ),
        (
            "OnboardingPreviewItem".to_string(),
            OnboardingPreviewItem::decl(&cfg),
        ),
        (
            "OnboardingSkippedItem".to_string(),
            OnboardingSkippedItem::decl(&cfg),
        ),
        (
            "OnboardingMcpServerPreview".to_string(),
            OnboardingMcpServerPreview::decl(&cfg),
        ),
        (
            "OnboardingRulePreview".to_string(),
            OnboardingRulePreview::decl(&cfg),
        ),
        (
            "OnboardingImportPreview".to_string(),
            OnboardingImportPreview::decl(&cfg),
        ),
        (
            "OnboardingImportApplyRequest".to_string(),
            OnboardingImportApplyRequest::decl(&cfg),
        ),
        (
            "OnboardingImportApplyResult".to_string(),
            OnboardingImportApplyResult::decl(&cfg),
        ),
        ("LocalAiModelInfo".to_string(), LocalAiModelInfo::decl(&cfg)),
        (
            "OnboardingAcpAgentSummary".to_string(),
            OnboardingAcpAgentSummary::decl(&cfg),
        ),
        (
            "OnboardingStateDto".to_string(),
            OnboardingStateDto::decl(&cfg),
        ),
        (
            "OnboardingCompleteRequest".to_string(),
            OnboardingCompleteRequest::decl(&cfg),
        ),
    ]
}

pub fn sync_onboarding_ipc_golden_fixtures() -> Value {
    json!({
        "syncConfig": SettingsSyncConfig {
            mode: SyncBackendMode::Folder,
            folder_path: Some("/Users/dev/Sync/dev-commander".to_string()),
            git_repo_url: None,
            git_branch: "main".to_string(),
            device_label: Some("MacBook".to_string()),
            last_sync_at_ms: Some(1_765_300_000_000),
            last_sync_hash: Some("abc123".to_string()),
        },
        "syncRunOutcome": SyncRunOutcome {
            status: SyncOutcomeStatus::UpToDate,
            message_key: "settingsSync.status.upToDate".to_string(),
            changed_sections: Vec::new(),
            secret_audit: SyncSecretStripReport {
                stripped_count: 0,
                stripped_paths: Vec::new(),
            },
            conflict: None,
            config: SettingsSyncConfig::default(),
        },
        "onboardingState": OnboardingStateDto {
            os_locale: "de".to_string(),
            saved_locale: "auto".to_string(),
            effective_locale: "de".to_string(),
            onboarding_completed: false,
            detected_editors: vec![DetectedExternalEditor {
                editor: OnboardingSourceEditor::VsCode,
                display_name: "VS Code".to_string(),
                installed: false,
                config_dir: None,
                detected_categories: Vec::new(),
            }],
            local_models: Vec::new(),
            detected_acp_agents: Vec::new(),
            provider_statuses: Vec::new(),
        },
        "onboardingPreview": OnboardingImportPreview {
            editor: OnboardingSourceEditor::Cursor,
            display_name: "Cursor".to_string(),
            found: true,
            source_dir: Some("/tmp/cursor".to_string()),
            recommended_keymap_profile: "vscode".to_string(),
            mapped_settings: OnboardingMappedSettings::default(),
            will_import: Vec::new(),
            will_not_import: Vec::new(),
            keybindings_count: 0,
            snippets_count: 0,
            mcp_servers: Vec::new(),
            rules: Vec::new(),
        }
    })
}
