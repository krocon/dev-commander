//! Direct `tauri::test::mock_app()` Restricted Mode & Local/Remote Trust Isolation tests
//! for all dangerous Prompt 028 `collab_*` Tauri IPC commands.

use crate::collab_commands::{
    CollabGuestJoinRequest, CollabHostStartRequest, collab_approve_guest, collab_guest_join,
    collab_host_start, collab_kick_participant, collab_list_shared_workspace_files,
    collab_open_shared_file, collab_reject_guest, collab_rename_shared_file,
    collab_search_shared_workspace, collab_send_chat, collab_set_participant_role,
    collab_set_terminal_write, collab_share_agent_session, collab_share_file,
    collab_share_terminal, collab_spotlight_all, collab_terminal_write,
    collab_update_ignore_pattern,
};
use crate::commands::BackendState;
use crate::trust::TestTrustDirGuard;
use dc_collab::{CollabConnectionMode, ParticipantRole};
use dc_core::{DcErrorCode, trust_folder};
use std::path::Path;
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

#[tokio::test]
async fn all_dangerous_prompt_028_collab_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_ws = TempDir::new().expect("untrusted_ws");
    let ws_str = untrusted_ws.path().to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let host_req = CollabHostStartRequest {
        host_name: "Host".to_string(),
        mode: CollabConnectionMode::Localhost,
        bind_interface: None,
        relay_url: None,
        relay_auth_token: None,
        tls_cert_path: None,
        tls_key_path: None,
        tls_ca_cert_path: None,
        pinned_relay_cert_sha256: None,
        enable_ephemeral_lan_tls: Some(false),
        ignore_patterns: Vec::new(),
        workspace_root: Some(ws_str.clone()),
    };
    let err = collab_host_start(host_req, Channel::new(|_| Ok(())), state.clone())
        .await
        .expect_err("collab_host_start must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let join_req = CollabGuestJoinRequest {
        invite_link: "dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A9&room=r1#t=tok&k=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string(),
        guest_name: "Guest".to_string(),
        fingerprint: "fp-1".to_string(),
        requested_role: ParticipantRole::ReadOnly,
        relay_auth_token: None,
        tls_ca_cert_path: None,
        workspace_root: Some(ws_str.clone()),
    };
    let err = collab_guest_join(join_req, Channel::new(|_| Ok(())), state.clone())
        .await
        .expect_err("collab_guest_join must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_share_file("src/main.ts".to_string(), None, state.clone())
        .await
        .expect_err("collab_share_file must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_approve_guest(
        "req-1".to_string(),
        ParticipantRole::ReadOnly,
        state.clone(),
    )
    .await
    .expect_err("collab_approve_guest must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_reject_guest("req-1".to_string(), None, state.clone())
        .await
        .expect_err("collab_reject_guest must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_set_participant_role(
        "p-1".to_string(),
        ParticipantRole::ReadWrite,
        Some(false),
        state.clone(),
    )
    .await
    .expect_err("collab_set_participant_role must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_kick_participant("p-1".to_string(), state.clone())
        .await
        .expect_err("collab_kick_participant must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_send_chat("hi".to_string(), None, state.clone())
        .await
        .expect_err("collab_send_chat must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_spotlight_all("src/main.ts".to_string(), 1, 1, state.clone())
        .await
        .expect_err("collab_spotlight_all must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_update_ignore_pattern("secrets/**".to_string(), false, state.clone())
        .await
        .expect_err("collab_update_ignore_pattern must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_open_shared_file("src/main.ts".to_string(), state.clone())
        .await
        .expect_err("collab_open_shared_file must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_list_shared_workspace_files(state.clone())
        .await
        .expect_err("collab_list_shared_workspace_files must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_search_shared_workspace("foo".to_string(), None, None, None, state.clone())
        .await
        .expect_err("collab_search_shared_workspace must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_rename_shared_file(
        "src/a.ts".to_string(),
        "src/b.ts".to_string(),
        state.clone(),
    )
    .await
    .expect_err("collab_rename_shared_file must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_share_terminal("term-1".to_string(), "zsh".to_string(), true, state.clone())
        .await
        .expect_err("collab_share_terminal must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_set_terminal_write("p-1".to_string(), true, state.clone())
        .await
        .expect_err("collab_set_terminal_write must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_terminal_write("term-1".to_string(), "ls\n".to_string(), state.clone())
        .await
        .expect_err("collab_terminal_write must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = collab_share_agent_session(
        "agent-1".to_string(),
        true,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("collab_share_agent_session must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn remote_trust_never_bypasses_local_untrusted_workspace_for_collab_host_start() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_local = TempDir::new().expect("untrusted_local");

    // Trust a remote:// pseudo-root while leaving the local directory untrusted!
    trust_folder(trust_dir.path(), Path::new("remote://ssh/devbox/workspace"))
        .expect("trust remote root");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(
        Path::new("remote://ssh/devbox/workspace").to_path_buf(),
    ));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let err = collab_host_start(
        CollabHostStartRequest {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            bind_interface: None,
            relay_url: None,
            relay_auth_token: None,
            tls_cert_path: None,
            tls_key_path: None,
            tls_ca_cert_path: None,
            pinned_relay_cert_sha256: None,
            enable_ephemeral_lan_tls: Some(false),
            ignore_patterns: Vec::new(),
            workspace_root: Some(untrusted_local.path().to_string_lossy().into_owned()),
        },
        Channel::new(|_| Ok(())),
        state,
    )
    .await
    .expect_err("trusted remote:// workspace must NEVER authorize untrusted local collab host");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
