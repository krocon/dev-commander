//! Direct `tauri::test::mock_app()` Restricted Mode & Local/Remote Trust Isolation tests
//! for all dangerous Prompt 029 Settings Sync & Onboarding Tauri IPC commands.

use crate::commands::BackendState;
use crate::sync_onboarding_commands::{
    onboarding_apply_editor_import, onboarding_get_state, onboarding_preview_editor_import,
    onboarding_save_provider_key, save_onboarding_provider_key_with_store,
    settings_sync_export_profile_file, settings_sync_import_profile_file,
    settings_sync_import_profile_json, settings_sync_resolve_conflict, settings_sync_run,
    settings_sync_save_config,
};
use crate::trust::TestTrustDirGuard;
use dc_ai::{InMemorySecretStore, SecretStore};
use dc_core::{
    DcErrorCode, SettingsSyncConfig, SyncBackendMode, SyncConflictResolution, trust_folder,
};
use dc_ext::{OnboardingImportApplyRequest, OnboardingSourceEditor};
use std::path::Path;
use std::sync::Arc;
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
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("onboarding_save_provider_key must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // [Niedrig-3] Read-only `onboarding_get_state` & `onboarding_preview_editor_import` must NOT
    // read untrusted workspace files/rules in Restricted Mode.
    std::fs::write(
        untrusted_ws.path().join(".cursorrules"),
        "UNTRUSTED_WORKSPACE_RULE_MARKER",
    )
    .expect("write untrusted .cursorrules");
    let state_res = onboarding_get_state(Some(ws_str.clone()), state.clone())
        .await
        .expect("onboarding_get_state returns safe global state in Restricted Mode");
    assert!(
        state_res.detected_editors.iter().all(|ed| ed
            .config_dir
            .as_deref()
            .is_none_or(|p| !p.contains(&ws_str))),
        "onboarding_get_state must not read untrusted workspace paths in Restricted Mode"
    );
    let preview = onboarding_preview_editor_import(
        OnboardingSourceEditor::Cursor,
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect("preview succeeds without reading untrusted workspace");
    assert!(
        preview
            .rules
            .iter()
            .all(|r| !r.source_file.contains(&ws_str) && !r.source_file.contains(".cursorrules")),
        "untrusted workspace .cursorrules must not be read in Restricted Mode"
    );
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

    // Also prove remote workspace active WITHOUT explicit workspace_root still blocks onboarding!
    let err_remote_apply = onboarding_apply_editor_import(
        OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Cursor,
            source_dir: None,
            workspace_root: None,
            selected_categories: vec!["settings".to_string()],
        },
        state.clone(),
    )
    .await
    .expect_err("active remote workspace must block local onboarding apply");
    assert_eq!(err_remote_apply.code, DcErrorCode::PermissionDenied);

    let err_remote_key = onboarding_save_provider_key(
        "openai".to_string(),
        "sk-test-1234567890abcdef".to_string(),
        None,
        state.clone(),
    )
    .await
    .expect_err("active remote workspace must block local provider key save");
    assert_eq!(err_remote_key.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn welcome_screen_first_run_onboarding_works_without_open_workspace_while_blocking_sensitive_dirs()
 {
    let cfg_dir = TempDir::new().expect("cfg_dir");
    let _guard = TestTrustDirGuard::new(cfg_dir.path());
    let editor_src = TempDir::new().expect("editor_src");
    std::fs::write(
        editor_src.path().join("settings.json"),
        r#"{ "workbench.colorTheme": "One Dark Pro", "editor.tabSize": 4 }"#,
    )
    .expect("write fixture settings");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    // Genuine Welcome Screen: NO active workspace open (`active_workspace_root == None`)!
    backend.set_active_workspace_root(None);
    app.manage(backend);
    let state = app.state::<BackendState>();

    // 1. Sensitive system paths like /etc MUST still be rejected on Welcome Screen!
    let etc_err = onboarding_preview_editor_import(
        OnboardingSourceEditor::VsCode,
        Some("/etc".to_string()),
        None,
        state.clone(),
    )
    .await
    .expect_err("preview against /etc must fail closed");
    assert_eq!(etc_err.code, DcErrorCode::PermissionDenied);

    // 2. User-global editor import works on Welcome Screen without an open workspace!
    let applied = onboarding_apply_editor_import(
        OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::VsCode,
            source_dir: Some(editor_src.path().to_string_lossy().into_owned()),
            workspace_root: None,
            selected_categories: vec!["theme".to_string(), "settings".to_string()],
        },
        state.clone(),
    )
    .await
    .expect("Welcome Screen user-settings onboarding import must succeed");
    assert!(applied.applied_categories.contains(&"theme".to_string()));
    assert!(applied.applied_categories.contains(&"settings".to_string()));

    // 3. Provider key save works on Welcome Screen (tested with isolated InMemorySecretStore)!
    let mem_store = Arc::new(InMemorySecretStore::default());
    let statuses = save_onboarding_provider_key_with_store(
        "anthropic-claude".to_string(),
        "sk-ant-welcome-screen-1234567890".to_string(),
        None,
        &state,
        Arc::clone(&mem_store) as Arc<dyn SecretStore>,
    )
    .await
    .expect("Welcome Screen provider key save must succeed");
    assert!(
        statuses
            .iter()
            .any(|s| s.id == "anthropic-claude" && s.has_credentials)
    );
    assert_eq!(
        mem_store
            .get_secret("ANTHROPIC_API_KEY")
            .expect("get secret")
            .as_deref(),
        Some("sk-ant-welcome-screen-1234567890")
    );
}
