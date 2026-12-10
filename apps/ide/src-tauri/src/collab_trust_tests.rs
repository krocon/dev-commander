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

    let err = collab_set_terminal_write("p-1".to_string(), true, None, state.clone())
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

/// Regression test [H-1]:
/// Sharing an Agent Session forwards live hub events; revoking (`shared = false`) stops
/// re-sharing immediately even if subsequent hub events arrive for that session AND survives
/// `RecvError::Lagged` without silently stopping for still-shared sessions!
#[tokio::test]
async fn revoking_shared_agent_session_prevents_silent_reshare_and_watcher_survives_lag() {
    use dc_ai::{
        AgentApprovalPolicy, AgentBudgetConfig, AgentMode, AgentSessionHubEvent, AgentSessionKind,
        AgentTranscriptEntry, AgentTranscriptKind, ManagedAgentSession, ManagedSessionStatus,
        MultiSessionStore, SessionGateConfig, SessionGateSuiteResult, SessionIsolationMode,
        WorktreeBasePolicy,
    };
    use std::time::Duration;

    let trust_dir = TempDir::new().expect("trust_dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());
    let ws = TempDir::new().expect("ws");
    let ws_str = ws.path().to_string_lossy().into_owned();
    trust_folder(trust_dir.path(), ws.path()).expect("trust ws");

    let make_session = |id: &str, title: &str| ManagedAgentSession {
        id: id.to_string(),
        workspace_root: ws_str.clone(),
        effective_root: ws_str.clone(),
        title: title.to_string(),
        agent_kind: AgentSessionKind::BuiltIn,
        agent_id: "built-in".to_string(),
        agent_label: "Built-In".to_string(),
        provider_id: None,
        model: Some("test-model".to_string()),
        acp_session_id: None,
        isolation: SessionIsolationMode::default(),
        worktree_base_policy: WorktreeBasePolicy::default(),
        worktree_path: None,
        branch_name: None,
        base_commit: None,
        base_branch: None,
        status: ManagedSessionStatus::Running,
        status_detail: None,
        mode: AgentMode::default(),
        approval_policy: AgentApprovalPolicy::Ask,
        created_at_ms: 1,
        updated_at_ms: 1,
        started_at_ms: Some(1),
        finished_at_ms: None,
        duration_ms: 0,
        used_tokens: 0,
        used_cost_usd: 0.0,
        cost_known: false,
        budget_config: AgentBudgetConfig::default(),
        changed_files_count: 0,
        additions: 0,
        deletions: 0,
        gates: SessionGateSuiteResult::default(),
        gate_config: SessionGateConfig::default(),
        comparison_group_id: None,
        entry_source: None,
        initial_prompt: "Test".to_string(),
        transcript: Vec::new(),
        change_set: None,
        setup_output: None,
        copied_ignored_files: Vec::new(),
        archived: false,
        integrated_at_ms: None,
        integration_strategy: None,
        pull_request_url: None,
        pending_approval: None,
        accepted_review_files: Vec::new(),
        accepted_review_hunks: Vec::new(),
    };

    let make_entry = |id: &str, text: &str, ts: u64| AgentTranscriptEntry {
        id: id.to_string(),
        kind: AgentTranscriptKind::Assistant,
        text: text.to_string(),
        timestamp_ms: ts,
        tool_name: None,
        call_id: None,
        status: None,
        checkpoint_id: None,
        arguments_preview: None,
        output_preview: None,
    };

    let store = MultiSessionStore::new(trust_dir.path().join("agent-sessions-hub"));
    let mut sess_a = make_session("sess-a", "Agent A");
    sess_a
        .transcript
        .push(make_entry("e1", "Initial message A", 1));
    store.save_session(&sess_a).expect("save sess_a");

    let mut sess_b = make_session("sess-b", "Agent B");
    store.save_session(&sess_b).expect("save sess_b");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let _started = collab_host_start(
        CollabHostStartRequest {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            workspace_root: Some(ws_str.clone()),
            ..Default::default()
        },
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect("start host");

    // 1) Share both Agent A and Agent B.
    let list = collab_share_agent_session(
        "sess-a".to_string(),
        true,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect("share sess-a");
    assert_eq!(list.len(), 1);
    let list = collab_share_agent_session(
        "sess-b".to_string(),
        true,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect("share sess-b");
    assert_eq!(list.len(), 2);

    // 2) Update sess-a on disk and broadcast event -> watcher pushes updated transcript!
    sess_a
        .transcript
        .push(make_entry("e2", "Live update A1", 2));
    store.save_session(&sess_a).expect("save sess_a update");
    state
        .session_hub
        .emit(AgentSessionHubEvent::TranscriptAppended {
            session_id: "sess-a".to_string(),
            entry: sess_a.transcript[1].clone(),
        });

    let mut saw_live_a1 = false;
    for _ in 0..40 {
        let host = state.collab_registry.current_host().expect("host");
        if host
            .shared_agents()
            .expect("agents")
            .iter()
            .any(|a| a.session_id == "sess-a" && a.transcript.len() >= 2)
        {
            saw_live_a1 = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        saw_live_a1,
        "Watcher must forward live updates for shared Agent A"
    );

    // 3) Revoke Agent A (`shared = false`) -> publish another hub event for Agent A ->
    //    MUST NOT silently re-share Agent A!
    let after_revoke = collab_share_agent_session(
        "sess-a".to_string(),
        false,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect("unshare sess-a");
    assert!(!after_revoke.iter().any(|a| a.session_id == "sess-a"));

    sess_a
        .transcript
        .push(make_entry("e3", "Private after revoke", 3));
    store.save_session(&sess_a).expect("save sess_a private");
    state
        .session_hub
        .emit(AgentSessionHubEvent::TranscriptAppended {
            session_id: "sess-a".to_string(),
            entry: sess_a.transcript[2].clone(),
        });
    tokio::time::sleep(Duration::from_millis(120)).await;
    let host = state.collab_registry.current_host().expect("host");
    assert!(
        !host
            .shared_agents()
            .expect("agents")
            .iter()
            .any(|a| a.session_id == "sess-a"),
        "Revoked Agent A must NEVER be silently re-shared on subsequent hub events!"
    );

    // 4) Trigger broadcast lag (> 512 events) and verify watcher STILL forwards Agent B updates!
    for i in 0..600 {
        state.session_hub.emit(AgentSessionHubEvent::StreamDelta {
            session_id: "unrelated-noise".to_string(),
            channel: "stdout".to_string(),
            text: format!("noise-{i}"),
        });
    }
    sess_b
        .transcript
        .push(make_entry("b1", "After lag B update", 4));
    store.save_session(&sess_b).expect("save sess_b update");
    state
        .session_hub
        .emit(AgentSessionHubEvent::TranscriptAppended {
            session_id: "sess-b".to_string(),
            entry: sess_b.transcript[0].clone(),
        });
    let mut saw_b_after_lag = false;
    for _ in 0..40 {
        if host
            .shared_agents()
            .expect("agents")
            .iter()
            .any(|a| a.session_id == "sess-b" && !a.transcript.is_empty())
        {
            saw_b_after_lag = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        saw_b_after_lag,
        "Watcher must survive RecvError::Lagged and continue forwarding still-shared Agent B"
    );

    // 5) Revoke last remaining shared agent -> watcher stops cleanly!
    let final_list =
        collab_share_agent_session("sess-b".to_string(), false, Some(ws_str), state.clone())
            .await
            .expect("unshare sess-b");
    assert!(final_list.is_empty());
    assert!(!state.collab_registry.has_running_agent_watch_task());

    let _ = state.collab_registry.clear_host();
}
