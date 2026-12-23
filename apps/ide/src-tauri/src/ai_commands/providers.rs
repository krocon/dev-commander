use super::{
    ai_join_err, ai_no_active_ws, get_or_refresh_claude_auth, resolve_provider_for_discovery,
};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_ai::{
    ApiProviderConfig, CancellationHandle, ClaudeLoginMode, CliAuthStatus, DiscoveredModelsResult,
    ProviderCredentialStatus, SandboxStatus, SecretStore, detect_sandbox_status,
    load_api_providers, provider_credential_statuses_with_store, run_claude_auth_login,
    run_claude_auth_logout, save_api_providers,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn ai_sandbox_status() -> DcResult<SandboxStatus> {
    tokio::task::spawn_blocking(detect_sandbox_status)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))
}

#[tauri::command]
pub async fn ai_list_providers(
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        Ok(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_providers(
    providers: Vec<ApiProviderConfig>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        save_api_providers(&dir, &providers)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_set_provider_api_key(
    provider_id: String,
    api_key: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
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
        secret_store.set_secret(account, &api_key)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_delete_provider_api_key(
    provider_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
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
        let _ = secret_store.delete_secret(account)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_claude_auth_status(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    Ok(get_or_refresh_claude_auth(&state, true).await)
}

#[tauri::command]
pub async fn ai_claude_auth_login(
    mode: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let cancel = CancellationHandle::new();
    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }

    let login_mode = ClaudeLoginMode::parse_optional(mode.as_deref());
    let result = run_claude_auth_login(login_mode, &cancel).await;

    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        *active = None;
    }

    if let Ok(ref status) = result {
        *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    }
    result
}

#[tauri::command]
pub async fn ai_claude_auth_cancel(state: State<'_, BackendState>) -> DcResult<bool> {
    let mut active = state.ai_registry.active_claude_login.lock().await;
    if let Some(handle) = active.take() {
        handle.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_claude_auth_logout(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let status = run_claude_auth_logout().await?;
    *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn ai_discover_models(
    provider_id: String,
    force_refresh: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<DiscoveredModelsResult> {
    let is_remote = state.connection.is_remote();
    if is_remote {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
    }
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let active_local = state.active_workspace_root();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        if !is_remote {
            let root = active_local.ok_or_else(ai_no_active_ws)?;
            require_trusted_workspace(&root)?;
        }
        resolve_provider_for_discovery(&dir, &provider_id, secret_store.as_ref())
    })
    .await
    .map_err(ai_join_err)??;

    Ok(state
        .ai_registry
        .model_discovery
        .discover(
            &provider_cfg,
            api_key.as_deref(),
            &state.ai_registry.transport,
            force_refresh.unwrap_or(false),
        )
        .await)
}
