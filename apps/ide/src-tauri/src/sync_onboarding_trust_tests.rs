//! Direct `tauri::test::mock_app()` Restricted Mode & Local/Remote Trust Isolation tests
//! for all dangerous Prompt 029 Settings Sync & Onboarding Tauri IPC commands.

use crate::commands::BackendState;
use crate::sync_onboarding_commands::{
    onboarding_apply_editor_import, onboarding_save_provider_key,
    settings_sync_export_profile_file, settings_sync_import_profile_file,
    settings_sync_import_profile_json, settings_sync_resolve_conflict, settings_sync_run,
    settings_sync_save_config,
};
use crate::trust::TestTrustDirGuard;
use dc_core::{
    DcErrorCode, SettingsSyncConfig, SyncBackendMode, SyncConflictResolution, trust_folder,
};
use dc_ext::{OnboardingImportApplyRequest, OnboardingSourceEditor};
use std::path::Path;
use tauri::Manager;
use tempfile::TempDir;

#[tokio::test]
async fn all_dangerous_prompt_029_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_ws = TempDir::new().expect("untrusted_ws");
    let ws_str = untrusted_ws.path().to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let err = settings_sync_save_config(
        SettingsSyncConfig {
            mode: SyncBackendMode::Folder,
            folder_path: Some("/tmp/sync".to_string()),
            ..SettingsSyncConfig::default()
        },
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("settings_sync_save_config must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = settings_sync_export_profile_file(
        "/tmp/export.json".to_string(),
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("settings_sync_export_profile_file must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err =
        settings_sync_import_profile_json("{}".to_string(), Some(ws_str.clone()), state.clone())
            .await
            .expect_err("settings_sync_import_profile_json must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = settings_sync_import_profile_file(
        "/tmp/in.json".to_string(),
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("settings_sync_import_profile_file must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = settings_sync_run(Some(ws_str.clone()), state.clone())
        .await
        .expect_err("settings_sync_run must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = settings_sync_resolve_conflict(
        SyncConflictResolution::UseLocal,
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("settings_sync_resolve_conflict must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = onboarding_apply_editor_import(
        OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::VsCode,
            source_dir: None,
            workspace_root: Some(ws_str.clone()),
            selected_categories: vec!["theme".to_string()],
        },
        state.clone(),
    )
    .await
    .expect_err("onboarding_apply_editor_import must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = onboarding_save_provider_key(
        "openai".to_string(),
        "sk-test-1234567890abcdef".to_string(),
        Some(ws_str),
        state.clone(),
    )
    .await
    .expect_err("onboarding_save_provider_key must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn prompt_029_local_remote_trust_isolation_blocks_untrusted_local_paths() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_local = TempDir::new().expect("untrusted_local");

    // Trust ONLY a remote:// URI — must NEVER authorize an untrusted local workspace!
    trust_folder(trust_dir.path(), Path::new("remote://ssh/devbox/srv/app"))
        .expect("trust remote uri");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(Path::new("remote://ssh/devbox/srv/app").to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let err = settings_sync_run(
        Some(untrusted_local.path().to_string_lossy().into_owned()),
        state.clone(),
    )
    .await
    .expect_err("trusted remote URI must not bypass trust for untrusted local workspace");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = onboarding_apply_editor_import(
        OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Cursor,
            source_dir: None,
            workspace_root: Some(untrusted_local.path().to_string_lossy().into_owned()),
            selected_categories: vec!["settings".to_string()],
        },
        state.clone(),
    )
    .await
    .expect_err("trusted remote URI must not bypass trust for onboarding import on local path");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
