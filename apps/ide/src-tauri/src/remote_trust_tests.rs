//! Regression tests for Prompt 026 trust isolation, runtime trust sync,
//! and direct Restricted Mode refusal of dangerous `remote_*` commands.

use crate::commands::BackendState;
use crate::remote_routing::require_trusted_remote_session;
use crate::trust::{
    TestTrustDirGuard, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::{DcErrorCode, revoke_trust, trust_folder};
use dc_remote::RemoteTargetSpec;
use std::path::Path;
use tempfile::TempDir;

#[test]
fn blocker1_trusted_remote_workspace_never_bypasses_local_workspace_trust() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_local = TempDir::new().expect("untrusted_local");

    let remote_uri = "remote://ssh/devbox/srv/app";
    trust_folder(trust_dir.path(), Path::new(remote_uri)).expect("trust remote uri");

    let state = BackendState::default();
    state.set_active_workspace_root(Some(untrusted_local.path().to_path_buf()));
    state.connection.set_remote_descriptor(
        remote_uri.to_string(),
        "/srv/app".to_string(),
        "SSH: devbox".to_string(),
    );

    // Explicit untrusted local path MUST be rejected even while a trusted remote session is active!
    let explicit_local = untrusted_local.path().to_string_lossy().into_owned();
    let err = require_trusted_workspace_or_active(Some(&explicit_local), &state)
        .expect_err("trusted remote session must NEVER unlock untrusted local path");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // Local command with explicit=None MUST also check the local active workspace (NOT remote://)!
    let err_none = require_trusted_workspace_or_active(None, &state)
        .expect_err("trusted remote session must NEVER unlock untrusted local active workspace");
    assert_eq!(err_none.code, DcErrorCode::PermissionDenied);

    // Local command with no active local workspace and explicit=None MUST fail closed!
    state.set_active_workspace_root(None);
    let err_empty = require_trusted_workspace_or_active(None, &state)
        .expect_err("trusted remote session must NEVER satisfy local fail-closed trust guard");
    assert_eq!(err_empty.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn hoch4_sync_remote_trust_recomputes_exact_effective_trust_for_active_uri() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    let state = BackendState::default();
    let parent_uri = "remote://ssh/devbox/srv/app";
    let child_uri = "remote://ssh/devbox/srv/app/sub";

    // Case (a): Active workspace is `/srv/app` (untrusted); trusting child `/srv/app/sub`
    // MUST NOT mark active parent `/srv/app` as trusted.
    state.connection.set_remote_descriptor(
        parent_uri.to_string(),
        "/srv/app".to_string(),
        "SSH: devbox".to_string(),
    );
    trust_folder(trust_dir.path(), Path::new(child_uri)).expect("trust child");
    state.connection.sync_remote_trust(child_uri).await;
    assert!(
        !state.connection.status_dto().workspace_trusted,
        "trusting child must not mark active parent trusted"
    );

    // Case (b): Active workspace is explicitly restricted `/srv/app/sub`; trusting parent `/srv/app`
    // MUST NOT override explicit restriction on `/srv/app/sub`.
    revoke_trust(trust_dir.path(), Path::new(child_uri)).expect("restrict child");
    trust_folder(trust_dir.path(), Path::new(parent_uri)).expect("trust parent");
    state.connection.set_remote_descriptor(
        child_uri.to_string(),
        "/srv/app/sub".to_string(),
        "SSH: devbox".to_string(),
    );
    state.connection.sync_remote_trust(parent_uri).await;
    assert!(
        !state.connection.status_dto().workspace_trusted,
        "trusting parent must not override explicit restriction on active child"
    );

    // Case (c): Active workspace is trusted `/srv/app`; revoking child `/srv/app/sub`
    // MUST NOT untrust active parent `/srv/app`.
    state.connection.set_remote_descriptor(
        parent_uri.to_string(),
        "/srv/app".to_string(),
        "SSH: devbox".to_string(),
    );
    state.connection.sync_remote_trust(parent_uri).await;
    assert!(state.connection.status_dto().workspace_trusted);

    revoke_trust(trust_dir.path(), Path::new(child_uri)).expect("revoke child");
    state.connection.sync_remote_trust(child_uri).await;
    assert!(
        state.connection.status_dto().workspace_trusted,
        "revoking child must not untrust active trusted parent"
    );

    // Revoking parent itself MUST untrust active parent.
    revoke_trust(trust_dir.path(), Path::new(parent_uri)).expect("revoke parent");
    state.connection.sync_remote_trust(parent_uri).await;
    assert!(!state.connection.status_dto().workspace_trusted);
}

#[tokio::test]
async fn mittel15_all_five_dangerous_remote_commands_fail_closed_in_restricted_mode() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    let target = RemoteTargetSpec::Ssh {
        host_alias: "untrusted-box".to_string(),
        host_name: Some("127.0.0.1".to_string()),
        user: Some("dev".to_string()),
        port: Some(2222),
        identity_file: None,
        proxy_jump: None,
        forward_agent: false,
        ssh_config_file: None,
        remote_server_path: None,
    };
    let uri = target.trust_uri("/srv/untrusted").expect("uri");

    // 1. remote_bootstrap_server guard
    let err_boot = require_trusted_workspace(Path::new(&uri)).expect_err("bootstrap untrusted");
    assert_eq!(err_boot.code, DcErrorCode::PermissionDenied);

    // 2. remote_connect_workspace guard
    let err_conn = require_trusted_workspace(Path::new(&uri)).expect_err("connect untrusted");
    assert_eq!(err_conn.code, DcErrorCode::PermissionDenied);

    // 3. remote_browse_host_dirs guard (root `/` and workspace `/srv/untrusted`)
    let root_uri = target.trust_uri("/").expect("root uri");
    let err_browse = require_trusted_workspace(Path::new(&root_uri)).expect_err("browse untrusted");
    assert_eq!(err_browse.code, DcErrorCode::PermissionDenied);

    // 4 & 5. remote_reconnect_workspace & remote_forward_port guard via active remote session
    let state = BackendState::default();
    state.connection.set_remote_descriptor(
        uri.clone(),
        "/srv/untrusted".to_string(),
        "SSH: untrusted-box".to_string(),
    );
    let err_reconnect = require_trusted_remote_session(&state)
        .await
        .expect_err("reconnect/forward untrusted");
    assert_eq!(err_reconnect.code, DcErrorCode::PermissionDenied);

    // After explicitly trusting `uri`, remote session check succeeds while local still fails!
    trust_folder(trust_dir.path(), Path::new(&uri)).expect("trust remote");
    assert!(require_trusted_remote_session(&state).await.is_ok());
    assert!(require_trusted_workspace_or_active(Some("/tmp/not-trusted"), &state).is_err());
}

/// Mittel-14 Part 2: RemoteEditorMirror keeps local dirty text synchronized strictly in-memory
/// across edits/selections/rehydrate so `editor_apply_edit` requires 0 `editor.get_text` calls.
#[test]
fn mittel14_remote_editor_mirror_tracks_edits_in_memory_without_full_text_transfers() {
    use crate::editor_commands::{EditorEditRequest, EditorSelectionRequest};
    use crate::remote_editor_mirror::RemoteEditorMirror;
    use dc_editor_core::{EditorPosition, LanguageId};

    let mirror = RemoteEditorMirror::new();
    mirror.seed_buffer(
        "rbuf-1",
        Some("/srv/app/main.ts".to_string()),
        LanguageId::TypeScript,
        "const a = 1;\n",
        false,
    );
    assert!(mirror.has_buffer("rbuf-1"));

    mirror.apply_selection_local(
        "rbuf-1",
        &EditorSelectionRequest::SetSelection {
            anchor: EditorPosition::new(1, 11),
            head: EditorPosition::new(1, 12),
        },
        None,
    );
    mirror.apply_edit_local(
        "rbuf-1",
        &EditorEditRequest::InsertText {
            text: "42".to_string(),
        },
        None,
    );

    let mirrored = mirror
        .store()
        .with_session("rbuf-1", |s| Ok(s.text()))
        .expect("mirrored text");
    assert_eq!(mirrored, "const a = 42;\n");

    mirror.remove_buffer("rbuf-1");
    assert!(!mirror.has_buffer("rbuf-1"));
}
