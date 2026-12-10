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

/// Hoch-A: DevContainer trust authority stays stable (`name`, not ephemeral `container_id`) across
/// container auto-start, and post-start `workspace_folder` rewrites ALWAYS re-verify Workspace Trust.
#[tokio::test]
async fn hoch_a_devcontainer_stable_trust_uri_and_post_start_workspace_folder_recheck() {
    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    let mut target = RemoteTargetSpec::DevContainer {
        name: "Rust Dev".to_string(),
        container_id: None,
        config_path: Some(".devcontainer/devcontainer.json".to_string()),
        local_workspace_root: None,
        image: Some("rust:1-bookworm".to_string()),
        remote_user: None,
        remote_server_path: None,
    };
    let initial_uri = target.trust_uri("/").expect("initial uri");
    assert_eq!(initial_uri, "remote://devcontainer/Rust-Dev");
    trust_folder(trust_dir.path(), Path::new(&initial_uri)).expect("trust devcontainer root");

    // Simulate Dev Container auto-start attaching an ephemeral Docker container ID.
    if let RemoteTargetSpec::DevContainer {
        ref mut container_id,
        ..
    } = target
    {
        *container_id = Some("8f3c21a9b012".to_string());
    }
    let after_start_uri = target.trust_uri("/workspaces/app").expect("post-start uri");
    assert_eq!(
        after_start_uri,
        "remote://devcontainer/Rust-Dev/workspaces/app"
    );
    let verified =
        crate::remote_commands::verify_final_remote_connect_trust(&target, "/workspaces/app")
            .await
            .expect("stable DevContainer trust URI must stay trusted after setting container_id");
    assert_eq!(verified, after_start_uri);

    // If the rewritten `workspace_folder` is explicitly restricted, post-start re-check MUST fail!
    let restricted_folder = "/workspaces/restricted-sub";
    let restricted_uri = target.trust_uri(restricted_folder).expect("restricted uri");
    revoke_trust(trust_dir.path(), Path::new(&restricted_uri)).expect("restrict subfolder");

    let mut remote_path = "/".to_string();
    crate::remote_commands::apply_devcontainer_post_start_workspace_folder(
        &mut remote_path,
        Some(restricted_folder),
    );
    assert_eq!(remote_path, restricted_folder);

    let err = crate::remote_commands::verify_final_remote_connect_trust(&target, &remote_path)
        .await
        .expect_err("explicitly restricted rewritten workspace_folder MUST be denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

/// Hoch-B: Interactive Built-in AI Agent commands (`approval`, `plan`, `budget`, `sessions`)
/// succeed in trusted Remote Workspaces without a local workspace, fail in untrusted Remote
/// Workspaces, and never unlock unrelated untrusted local paths.
#[tokio::test]
async fn hoch_b_interactive_ai_agent_commands_honor_remote_trust_and_isolate_local_paths() {
    use tauri::Manager;

    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let untrusted_local = TempDir::new().expect("untrusted_local");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    // Explicitly NO local workspace active!
    backend.set_active_workspace_root(None);
    let remote_uri = "remote://ssh/devbox/srv/app";
    backend.connection.set_remote_descriptor(
        remote_uri.to_string(),
        "/srv/app".to_string(),
        "SSH: devbox".to_string(),
    );
    app.manage(backend);
    let state = app.state::<BackendState>();

    // 1. Untrusted Remote Workspace -> all 6 interactive AI Agent commands MUST return PermissionDenied.
    assert_eq!(
        crate::ai_commands::ai_agent_respond_approval(
            "sess-1".into(),
            "call-1".into(),
            true,
            state.clone(),
        )
        .await
        .expect_err("approval untrusted")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::ai_commands::ai_agent_respond_plan(
            "sess-1".into(),
            "approve".into(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect_err("plan untrusted")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::ai_commands::ai_agent_respond_budget(
            "sess-1".into(),
            true,
            None,
            None,
            None,
            state.clone(),
        )
        .await
        .expect_err("budget untrusted")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::ai_commands::ai_agent_list_sessions("/srv/app".into(), state.clone())
            .await
            .expect_err("list_sessions untrusted")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::ai_commands::ai_agent_load_session(
            "/srv/app".into(),
            "sess-1".into(),
            state.clone(),
        )
        .await
        .expect_err("load_session untrusted")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::ai_commands::ai_agent_delete_session(
            "/srv/app".into(),
            "sess-1".into(),
            state.clone(),
        )
        .await
        .expect_err("delete_session untrusted")
        .code,
        DcErrorCode::PermissionDenied
    );

    // 2. Trust the Remote Workspace -> all 6 commands pass trust even with NO local workspace!
    trust_folder(trust_dir.path(), Path::new(remote_uri)).expect("trust remote uri");

    assert!(
        !crate::ai_commands::ai_agent_respond_approval(
            "sess-1".into(),
            "call-1".into(),
            true,
            state.clone(),
        )
        .await
        .expect("approval passes trust")
    );
    assert!(
        !crate::ai_commands::ai_agent_respond_plan(
            "sess-1".into(),
            "approve".into(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect("plan passes trust")
    );
    assert!(
        !crate::ai_commands::ai_agent_respond_budget(
            "sess-1".into(),
            true,
            None,
            None,
            None,
            state.clone(),
        )
        .await
        .expect("budget passes trust")
    );
    assert!(
        crate::ai_commands::ai_agent_list_sessions("/srv/app".into(), state.clone())
            .await
            .expect("list_sessions passes trust")
            .is_empty()
    );
    let load_err = crate::ai_commands::ai_agent_load_session(
        "/srv/app".into(),
        "nonexistent-session".into(),
        state.clone(),
    )
    .await
    .expect_err("missing session should be NotFound, not PermissionDenied");
    assert_ne!(load_err.code, DcErrorCode::PermissionDenied);
    assert!(
        !crate::ai_commands::ai_agent_delete_session(
            "/srv/app".into(),
            "nonexistent-session".into(),
            state.clone(),
        )
        .await
        .expect("delete_session passes trust")
    );

    // 3. Blocker-1 isolation: passing an unrelated untrusted local path MUST still fail closed!
    let local_err = crate::ai_commands::ai_agent_list_sessions(
        untrusted_local.path().to_string_lossy().into_owned(),
        state.clone(),
    )
    .await
    .expect_err("unrelated untrusted local path must still be denied");
    assert_eq!(local_err.code, DcErrorCode::PermissionDenied);
}

/// Mittel-A: Invokes all 5 real dangerous `remote_*` Tauri commands via `tauri::test::mock_app()`
/// in Restricted Mode and asserts every single one returns `DcErrorCode::PermissionDenied`.
#[tokio::test]
async fn mittel_a_direct_mock_app_calls_to_all_five_dangerous_remote_commands_fail_closed() {
    use dc_remote::RemoteConnectRequest;
    use tauri::Manager;

    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    let target = RemoteTargetSpec::Ssh {
        host_alias: "restricted-host".to_string(),
        host_name: Some("127.0.0.1".to_string()),
        user: Some("dev".to_string()),
        port: Some(2222),
        identity_file: None,
        proxy_jump: None,
        forward_agent: false,
        ssh_config_file: None,
        remote_server_path: None,
    };
    let remote_uri = target.trust_uri("/srv/restricted").expect("uri");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.connection.set_remote_descriptor(
        remote_uri,
        "/srv/restricted".to_string(),
        "SSH: restricted-host".to_string(),
    );
    app.manage(backend);
    let state = app.state::<BackendState>();

    // 1. remote_bootstrap_server
    let err_boot = crate::remote_commands::remote_bootstrap_server(
        target.clone(),
        "/srv/restricted".to_string(),
        Some(false),
        state.clone(),
    )
    .await
    .expect_err("remote_bootstrap_server must fail in Restricted Mode");
    assert_eq!(err_boot.code, DcErrorCode::PermissionDenied);

    // 2. remote_connect_workspace
    let err_conn = crate::remote_commands::remote_connect_workspace(
        RemoteConnectRequest {
            target: target.clone(),
            remote_path: "/srv/restricted".to_string(),
            auto_bootstrap: false,
            allow_version_upgrade: false,
            auto_forward_ports: false,
        },
        state.clone(),
    )
    .await
    .expect_err("remote_connect_workspace must fail in Restricted Mode");
    assert_eq!(err_conn.code, DcErrorCode::PermissionDenied);

    // 3. remote_browse_host_dirs
    let err_browse = crate::remote_commands::remote_browse_host_dirs(
        target,
        Some("/srv/restricted".to_string()),
        state.clone(),
    )
    .await
    .expect_err("remote_browse_host_dirs must fail in Restricted Mode");
    assert_eq!(err_browse.code, DcErrorCode::PermissionDenied);

    // 4. remote_reconnect_workspace
    let err_reconn = crate::remote_commands::remote_reconnect_workspace(state.clone())
        .await
        .expect_err("remote_reconnect_workspace must fail in Restricted Mode");
    assert_eq!(err_reconn.code, DcErrorCode::PermissionDenied);

    // 5. remote_forward_port
    let err_fwd = crate::remote_commands::remote_forward_port(
        3000,
        Some(3000),
        Some("dev-server".to_string()),
        state.clone(),
    )
    .await
    .expect_err("remote_forward_port must fail in Restricted Mode");
    assert_eq!(err_fwd.code, DcErrorCode::PermissionDenied);
}

/// Niedrig-B: `RemoteEditorMirror::seed_from_dirty_snapshot` restores `LanguageId` across reconnect.
#[test]
fn niedrig_b_remote_editor_mirror_preserves_language_on_dirty_snapshot_seed() {
    use crate::remote_editor_mirror::RemoteEditorMirror;
    use dc_editor_core::LanguageId;
    use dc_remote::RemoteDirtyBufferSnapshot;

    let mirror = RemoteEditorMirror::new();
    mirror.seed_from_dirty_snapshot(&RemoteDirtyBufferSnapshot {
        buffer_id: "rbuf-rust-1".to_string(),
        path: Some("/srv/app/src/lib.rs".to_string()),
        content: "pub fn answer() -> u32 { 42 }\n".to_string(),
        language: "rust".to_string(),
        caret_line: 1,
        caret_col: 1,
        revision: 4,
    });

    let restored_lang = mirror
        .store()
        .with_session("rbuf-rust-1", |s| Ok(s.language()))
        .expect("mirrored rust buffer");
    assert_eq!(restored_lang, LanguageId::Rust);
}

/// Final Re-Audit Hoch & Niedrig-3:
/// Even when the active Remote Workspace path happens to collide with an existing, UNTRUSTED local
/// directory (containing `.dcaiignore` / `AGENTS.md`), `resolve_trusted_ai_workspace_access` MUST
/// return `local_workspace_path = None` and `allow_local_read_tools = false`, and
/// `AgentSessionEngine::new_remote` MUST NEVER read files from the colliding local directory.
#[tokio::test]
async fn final_hoch_and_niedrig3_remote_ai_workspace_never_reads_colliding_untrusted_local_dir() {
    use crate::remote_routing::resolve_trusted_ai_workspace_access;
    use dc_ai::{AgentApprovalPolicy, AgentSessionEngine};

    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    // Create a REAL existing, UNTRUSTED local directory whose path collides with remote_workspace_root!
    let colliding_local = TempDir::new().expect("colliding_local");
    std::fs::write(
        colliding_local.path().join(".dcaiignore"),
        "COLLISION_RULE_ONLY\n",
    )
    .expect("write local .dcaiignore");
    std::fs::write(
        colliding_local.path().join("AGENTS.md"),
        "# UNTRUSTED LOCAL RULE\n",
    )
    .expect("write local AGENTS.md");
    let colliding_str = colliding_local.path().to_string_lossy().into_owned();

    let other_untrusted = TempDir::new().expect("other_untrusted");
    let other_untrusted_str = other_untrusted.path().to_string_lossy().into_owned();

    let remote_uri = format!(
        "remote://ssh/devbox/{}",
        colliding_str.trim_start_matches('/')
    );
    trust_folder(trust_dir.path(), Path::new(&remote_uri)).expect("trust remote uri only");

    let state = BackendState::default();
    state.set_active_workspace_root(None);
    state.connection.set_remote_descriptor(
        remote_uri,
        colliding_str.clone(),
        "SSH: devbox".to_string(),
    );

    // 1. Remote active + workspace_root == colliding local path:
    //    Authorized via remote trust, but local filesystem access & local read tools are STRICTLY disabled!
    let remote_access = resolve_trusted_ai_workspace_access(Some(&colliding_str), true, &state)
        .await
        .expect("trusted remote workspace succeeds");
    assert!(remote_access.is_remote_target);
    assert!(
        remote_access.local_workspace_path.is_none(),
        "remote AI command must NEVER receive a local Path for a remote workspace root"
    );
    assert!(
        !remote_access.allow_local_read_tools,
        "remote AI command must NEVER enable local filesystem read tools"
    );

    // 2. Niedrig-3: AgentSessionEngine::new_remote must NOT read the colliding local `.dcaiignore`!
    let hist_dir = TempDir::new().expect("hist_dir");
    let engine = AgentSessionEngine::new_remote(
        colliding_local.path(),
        hist_dir.path(),
        true,
        AgentApprovalPolicy::Ask,
    )
    .expect("new_remote engine");
    assert!(engine.is_remote_workspace());
    assert!(
        !engine.ignore_rules().is_ignored("COLLISION_RULE_ONLY"),
        "remote AgentSessionEngine must NEVER read .dcaiignore from a colliding local directory"
    );

    // 3. Explicit path NOT matching active remote root MUST still be denied locally!
    let err_other = resolve_trusted_ai_workspace_access(Some(&other_untrusted_str), true, &state)
        .await
        .expect_err("different untrusted local path must still be denied");
    assert_eq!(err_other.code, DcErrorCode::PermissionDenied);

    // 4. Local mode against a genuinely trusted local directory preserves local path + read tools.
    let trusted_local = TempDir::new().expect("trusted_local");
    trust_folder(trust_dir.path(), trusted_local.path()).expect("trust local dir");
    let local_state = BackendState::default();
    let trusted_str = trusted_local.path().to_string_lossy().into_owned();
    let local_access = resolve_trusted_ai_workspace_access(Some(&trusted_str), true, &local_state)
        .await
        .expect("trusted local workspace succeeds");
    assert!(!local_access.is_remote_target);
    assert_eq!(
        local_access.local_workspace_path.as_deref(),
        Some(trusted_local.path())
    );
    assert!(local_access.allow_local_read_tools);
}
