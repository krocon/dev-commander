//! Direct `tauri::test::mock_app()` Workspace Trust tests for `notebook_*` commands.

use crate::commands::BackendState;
use crate::notebook_commands::{
    notebook_execute_cell, notebook_interrupt_kernel, notebook_load, notebook_restart_kernel,
    notebook_save, notebook_shutdown_kernel, notebook_start_kernel,
};
use crate::trust::TestTrustDirGuard;
use dc_core::{DcErrorCode, trust_folder};
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

#[tokio::test]
async fn restricted_mode_blocks_all_notebook_mutations_and_kernel_execution_but_allows_read() {
    let trust_dir = TempDir::new().expect("trust dir");
    let _trust_guard = TestTrustDirGuard::new(trust_dir.path());
    let ws = TempDir::new().expect("ws");
    let nb_path = ws.path().join("demo.ipynb");
    std::fs::write(
        &nb_path,
        r#"{"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":5}"#,
    )
    .expect("write nb");

    let app = tauri::test::mock_app();
    let state_val = BackendState::default();
    state_val.set_active_workspace_root(Some(ws.path().to_path_buf()));
    app.manage(state_val);
    let state = app.state::<BackendState>();

    // 1. Read-only load succeeds in Restricted Mode so users can inspect notebooks safely.
    let doc = notebook_load(nb_path.to_string_lossy().into_owned())
        .await
        .expect("read-only notebook_load must succeed in Restricted Mode");
    assert_eq!(doc.nbformat, 4);

    // 2. All mutating / executing notebook commands MUST fail closed in Restricted Mode.
    let err = notebook_save(
        nb_path.to_string_lossy().into_owned(),
        doc.clone(),
        Some(doc.revision.clone()),
        state.clone(),
    )
    .await
    .expect_err("notebook_save denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(err.message_key.as_deref(), Some("errors.restrictedMode"));

    let err = notebook_start_kernel(
        ws.path().to_string_lossy().into_owned(),
        "python3".to_owned(),
        nb_path.to_string_lossy().into_owned(),
        state.clone(),
    )
    .await
    .expect_err("notebook_start_kernel denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = notebook_execute_cell(
        "nb-sess-1".to_owned(),
        "cell-1".to_owned(),
        "1 + 1".to_owned(),
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("notebook_execute_cell denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = notebook_interrupt_kernel("nb-sess-1".to_owned(), state.clone())
        .await
        .expect_err("notebook_interrupt_kernel denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = notebook_restart_kernel("nb-sess-1".to_owned(), state.clone())
        .await
        .expect_err("notebook_restart_kernel denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = notebook_shutdown_kernel("nb-sess-1".to_owned(), state.clone())
        .await
        .expect_err("notebook_shutdown_kernel denied in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 3. After explicitly trusting the workspace folder, `notebook_save` succeeds cleanly.
    trust_folder(trust_dir.path(), ws.path()).expect("trust folder");
    let saved = notebook_save(
        nb_path.to_string_lossy().into_owned(),
        doc.clone(),
        Some(doc.revision),
        state.clone(),
    )
    .await
    .expect("notebook_save allowed in trusted workspace");
    assert!(saved.bytes_written > 0);
}
