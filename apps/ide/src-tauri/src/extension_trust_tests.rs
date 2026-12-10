//! Direct `tauri::test::mock_app()` Restricted Mode & Remote-Trust isolation tests
//! for all dangerous Prompt 027 `ext_*` Tauri IPC commands.

use crate::commands::BackendState;
use crate::extension_host_commands::{
    ext_download_verified_binary, ext_host_activate_event, ext_host_analyze_document,
    ext_host_chat_context, ext_host_chat_slash_command, ext_host_execute_command,
    ext_host_provide_code_actions, ext_host_provide_completions, ext_host_provide_hover,
    ext_host_snapshot, ext_install_unified, ext_registry_fetch_index, ext_registry_install_package,
    ext_registry_save_sources, ext_set_workspace_disabled,
};
use crate::trust::TestTrustDirGuard;
use dc_core::{DcErrorCode, trust_folder};
use dc_ext::{
    ExtensionDocumentSnapshot, ExtensionPermission, ExtensionPositionDto,
    ExtensionRegistrySourceDto, RegistryKind,
};
use std::path::Path;
use tauri::Manager;
use tempfile::TempDir;

#[tokio::test]
async fn all_dangerous_prompt_027_ext_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_ws = TempDir::new().expect("untrusted_ws");
    let ws_str = untrusted_ws.path().to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let sample_doc = ExtensionDocumentSnapshot {
        file_path: "src/main.rs".to_string(),
        language_id: "rust".to_string(),
        text: "// TODO: test\n".to_string(),
    };
    let pos = ExtensionPositionDto { line: 1, column: 4 };

    // 1. ext_install_unified
    let err = ext_install_unified(
        ws_str.clone(),
        true,
        vec![ExtensionPermission::WasmExecution],
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_install_unified must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 2. ext_set_workspace_disabled
    let err = ext_set_workspace_disabled(
        ws_str.clone(),
        "dev-commander.reference-todo-linter".to_string(),
        true,
        state.clone(),
    )
    .await
    .expect_err("ext_set_workspace_disabled must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 3. ext_host_activate_event
    let err = ext_host_activate_event(
        "onStartup".to_string(),
        Some(ws_str.clone()),
        None,
        state.clone(),
    )
    .await
    .expect_err("ext_host_activate_event must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 4. ext_host_execute_command
    let err = ext_host_execute_command(
        "referenceTodo.scanSummary".to_string(),
        Some("{}".to_string()),
        Some(sample_doc.clone()),
        Some(ws_str.clone()),
        None,
        state.clone(),
    )
    .await
    .expect_err("ext_host_execute_command must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 5. ext_host_analyze_document
    let err = ext_host_analyze_document(
        sample_doc.clone(),
        Some(ws_str.clone()),
        None,
        state.clone(),
    )
    .await
    .expect_err("ext_host_analyze_document must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 6. ext_host_provide_completions
    let err =
        ext_host_provide_completions(sample_doc.clone(), pos, Some(ws_str.clone()), state.clone())
            .await
            .expect_err("ext_host_provide_completions must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 7. ext_host_provide_hover
    let err = ext_host_provide_hover(sample_doc.clone(), pos, Some(ws_str.clone()), state.clone())
        .await
        .expect_err("ext_host_provide_hover must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 8. ext_host_provide_code_actions
    let err =
        ext_host_provide_code_actions(sample_doc.clone(), 1, Some(ws_str.clone()), state.clone())
            .await
            .expect_err("ext_host_provide_code_actions must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 9. ext_host_chat_slash_command
    let err = ext_host_chat_slash_command(
        "todo-audit".to_string(),
        "all".to_string(),
        Some(sample_doc.clone()),
        Some(ws_str.clone()),
        None,
        state.clone(),
    )
    .await
    .expect_err("ext_host_chat_slash_command must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 10. ext_host_chat_context
    let err = ext_host_chat_context(
        "todo-list".to_string(),
        "open".to_string(),
        Some(sample_doc.clone()),
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_host_chat_context must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 11. ext_download_verified_binary
    let err = ext_download_verified_binary(
        "dev-commander.reference-lang-pack".to_string(),
        "dcm-lsp".to_string(),
        "https://github.com/clangd/clangd/releases/download/19.1.2/clangd-mac-19.1.2.zip"
            .to_string(),
        "d3b329b3f58602c57ca6501d255147af1bccad3691b1cb0c12c258fcd2da1be3".to_string(),
        "clangd".to_string(),
        true,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_download_verified_binary must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 12. ext_registry_save_sources
    let err = ext_registry_save_sources(
        vec![ExtensionRegistrySourceDto {
            id: "team".to_string(),
            name: "Team".to_string(),
            kind: RegistryKind::Private,
            base_url: "https://example.com/registry/index.json".to_string(),
            enabled: true,
            auth_keyring_key: None,
        }],
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_registry_save_sources must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 13. ext_registry_fetch_index
    let err = ext_registry_fetch_index(
        "https://example.com/registry/index.json".to_string(),
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_registry_fetch_index must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 14. ext_registry_install_package
    let err = ext_registry_install_package(
        "https://example.com/registry/index.json".to_string(),
        "dev-commander.reference-todo-linter".to_string(),
        None,
        true,
        vec![ExtensionPermission::WasmExecution],
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_registry_install_package must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // Read-only ext_host_snapshot must report restrictedMode = true with zero loaded extensions.
    let snap = ext_host_snapshot(Some(ws_str), state.clone())
        .await
        .expect("ext_host_snapshot safe read");
    assert!(snap.restricted_mode);
    assert!(snap.loaded_extensions.is_empty());
}

#[tokio::test]
async fn trusted_remote_workspace_never_bypasses_local_ext_host_trust_guard() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_local = TempDir::new().expect("untrusted_local");

    let remote_uri = "remote://ssh/devbox/srv/app";
    trust_folder(trust_dir.path(), Path::new(remote_uri)).expect("trust remote uri");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_local.path().to_path_buf()));
    backend.connection.set_remote_descriptor(
        remote_uri.to_string(),
        "/srv/app".to_string(),
        "SSH: devbox".to_string(),
    );
    app.manage(backend);
    let state = app.state::<BackendState>();

    // Even with a trusted remote workspace active, local ext_host_activate_event MUST fail closed!
    let err = ext_host_activate_event("onStartup".to_string(), None, None, state.clone())
        .await
        .expect_err("trusted remote session must never unlock local extension host");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
