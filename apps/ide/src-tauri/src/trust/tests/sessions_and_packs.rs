use crate::commands::BackendState;
use crate::trust::TestTrustDirGuard;
use dc_core::DcErrorCode;
use tauri::Manager;
use tempfile::TempDir;

#[tokio::test]
async fn restricted_mode_blocks_agent_session_worktree_and_integration_commands() {
    let cfg = TempDir::new().expect("temp trust dir");
    let _guard = TestTrustDirGuard::new(cfg.path());
    let untrusted_dir = TempDir::new().expect("untrusted ws");
    let untrusted_str = untrusted_dir.path().to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    app.manage(BackendState::default());
    let state = app.state::<BackendState>();
    state.set_active_workspace_root(Some(untrusted_dir.path().to_path_buf()));

    let err_save = crate::session_commands::agent_session_save_settings(
        dc_ai::AgentSessionGlobalSettings::default(),
        state.clone(),
    )
    .await
    .expect_err("agent_session_save_settings must fail in Restricted Mode");
    assert_eq!(err_save.code, DcErrorCode::PermissionDenied);

    let err_list = crate::session_commands::agent_session_list(
        untrusted_str.clone(),
        Some(false),
        state.clone(),
    )
    .await
    .expect_err("agent_session_list must fail in Restricted Mode");
    assert_eq!(err_list.code, DcErrorCode::PermissionDenied);

    let err_create = crate::session_commands::agent_session_create_and_start(
        dc_ai::CreateAgentSessionRequest {
            workspace_root: untrusted_str.clone(),
            title: "Blocked".to_string(),
            prompt: "Do work".to_string(),
            agent_kind: dc_ai::AgentSessionKind::BuiltIn,
            agent_id: "builtin".to_string(),
            agent_label: None,
            provider_id: None,
            model: None,
            isolation: dc_ai::SessionIsolationMode::Worktree,
            worktree_base_policy: dc_ai::WorktreeBasePolicy::CleanHead,
            mode: dc_ai::AgentMode::Execute,
            approval_policy: dc_ai::AgentApprovalPolicy::Ask,
            budget: None,
            setup_command_override: None,
            copy_ignored_files_override: None,
            gate_config: None,
            comparison_group_id: None,
            entry_source: None,
            auto_start: true,
        },
        state.clone(),
    )
    .await
    .expect_err("agent_session_create_and_start must fail in Restricted Mode");
    assert_eq!(err_create.code, DcErrorCode::PermissionDenied);

    let err_gates = crate::session_commands::agent_session_run_gates(
        untrusted_str.clone(),
        "s-1".to_string(),
        dc_ai::SessionGateConfig::default(),
        state.clone(),
    )
    .await
    .expect_err("agent_session_run_gates must fail in Restricted Mode");
    assert_eq!(err_gates.code, DcErrorCode::PermissionDenied);

    let err_integrate = crate::session_commands::agent_session_integrate(
        untrusted_str.clone(),
        "s-1".to_string(),
        dc_ai::SessionIntegrationStrategy::Merge,
        None,
        state.clone(),
    )
    .await
    .expect_err("agent_session_integrate must fail in Restricted Mode");
    assert_eq!(err_integrate.code, DcErrorCode::PermissionDenied);

    let err_stop = crate::session_commands::agent_session_stop(
        untrusted_str.clone(),
        "s-1".to_string(),
        state.clone(),
    )
    .await
    .expect_err("agent_session_stop must fail in Restricted Mode");
    assert_eq!(err_stop.code, DcErrorCode::PermissionDenied);

    let err_del_wt = crate::session_commands::agent_session_delete_worktree(
        untrusted_str.clone(),
        "s-1".to_string(),
        true,
        true,
        state.clone(),
    )
    .await
    .expect_err("agent_session_delete_worktree must fail in Restricted Mode");
    assert_eq!(err_del_wt.code, DcErrorCode::PermissionDenied);

    let err_pr = crate::session_commands::agent_session_create_pr(
        dc_ai::SessionCreatePrRequest {
            workspace_root: untrusted_str.clone(),
            session_id: "s-1".to_string(),
            title: "PR".to_string(),
            body: "Body".to_string(),
            base_branch: None,
            draft: false,
            push_branch: true,
        },
        state.clone(),
    )
    .await
    .expect_err("agent_session_create_pr must fail in Restricted Mode");
    assert_eq!(err_pr.code, DcErrorCode::PermissionDenied);

    // Prompt 016: Restricted Mode MUST block @url, @git-diff, @commit, @mcp, ai_memory_save, ai_memory_delete
    for kind in [
        dc_ai::MentionKind::Url,
        dc_ai::MentionKind::GitDiff,
        dc_ai::MentionKind::Commit,
        dc_ai::MentionKind::McpResource,
    ] {
        let err = crate::context_commands::ai_resolve_mention(
            Some(untrusted_str.clone()),
            dc_ai::ResolveMentionRequest {
                kind: Some(kind),
                target: Some("https://example.com".to_string()),
                ..Default::default()
            },
            state.clone(),
        )
        .await
        .expect_err(&format!(
            "ai_resolve_mention({kind:?}) must fail in Restricted Mode"
        ));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    let err_mem_save = crate::context_commands::ai_memory_save(
        untrusted_str.clone(),
        dc_ai::SaveProjectMemoryRequest {
            slug: None,
            title: "Untrusted".to_string(),
            content: "Blocked write".to_string(),
            tags: Vec::new(),
            source: "user".to_string(),
        },
    )
    .await
    .expect_err("ai_memory_save must fail in Restricted Mode");
    assert_eq!(err_mem_save.code, DcErrorCode::PermissionDenied);

    let err_mem_del =
        crate::context_commands::ai_memory_delete(untrusted_str.clone(), "note".to_string())
            .await
            .expect_err("ai_memory_delete must fail in Restricted Mode");
    assert_eq!(err_mem_del.code, DcErrorCode::PermissionDenied);

    // Prompt 016 Finding #5: Restricted Mode MUST return zero MCP candidates and disable ALL network embeddings
    let mcp_cands = crate::context_commands::ai_list_mention_candidates(
        Some(untrusted_str.clone()),
        dc_ai::MentionKind::McpResource,
        String::new(),
        Some(20),
        state.clone(),
    )
    .await
    .expect(
        "ai_list_mention_candidates(McpResource) should succeed with empty list in Restricted Mode",
    );
    assert!(
        mcp_cands.is_empty(),
        "Restricted Mode must never enumerate external MCP resources"
    );

    let temp_cfg = TempDir::new().expect("temp cfg");
    let _ = dc_index::save_embedding_config(
        temp_cfg.path(),
        &dc_index::EmbeddingConfig {
            provider: dc_index::EmbeddingProviderKind::Ollama,
            endpoint: "http://127.0.0.1:11434".to_string(),
            model: "nomic-embed-text".to_string(),
            cloud_embeddings_consent: false,
            batch_size: 16,
        },
    );
    let mem_store = dc_ai::credentials::InMemorySecretStore::default();
    let (eff_untrusted, key_untrusted) =
        crate::context_commands::load_effective_embedding_runtime_sync(
            temp_cfg.path(),
            false,
            &mem_store,
        );
    assert_eq!(
        eff_untrusted.provider,
        dc_index::EmbeddingProviderKind::Disabled,
        "Restricted Mode must force Disabled embeddings even for Ollama"
    );
    assert!(key_untrusted.is_none());

    let hybrid_untrusted = crate::context_commands::index_hybrid_search(
        untrusted_str,
        "hello".to_string(),
        Some(5),
        None,
        None,
        state.clone(),
    )
    .await
    .expect("index_hybrid_search must succeed locally in Restricted Mode");
    assert_eq!(hybrid_untrusted.mode, dc_index::SemanticIndexMode::Fts5Only);
}

#[tokio::test]
async fn prompt019_language_pack_and_lsp_registry_dangerous_commands_blocked_in_restricted_mode() {
    let cfg = TempDir::new().expect("temp trust dir");
    let _guard = TestTrustDirGuard::new(cfg.path());
    let untrusted = TempDir::new().expect("untrusted workspace");
    let untrusted_str = untrusted.path().to_string_lossy().into_owned();
    let app = tauri::test::mock_app();
    app.manage(crate::commands::BackendState::default());
    let state = app.state::<crate::commands::BackendState>();
    state.set_active_workspace_root(Some(untrusted.path().to_path_buf()));

    let err = crate::language_pack_commands::language_pack_set_enabled(
        "go".to_owned(),
        false,
        Some(untrusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("language_pack_set_enabled must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = crate::language_pack_commands::language_pack_install_extension(
        untrusted_str.clone(),
        true,
        Some(untrusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("language_pack_install_extension must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = crate::language_pack_commands::language_pack_uninstall_extension(
        "demo".to_owned(),
        Some(untrusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("language_pack_uninstall_extension must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let ch = tauri::ipc::Channel::<dc_lsp::LspInstallProgress>::new(|_| Ok(()));
    let err = crate::language_pack_commands::lsp_install_server(
        "gopls".to_owned(),
        Some(untrusted_str.clone()),
        true,
        ch,
        state.clone(),
    )
    .await
    .expect_err("lsp_install_server must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = crate::language_pack_commands::lsp_uninstall_server(
        "gopls".to_owned(),
        Some(untrusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("lsp_uninstall_server must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = crate::language_pack_commands::lsp_save_user_custom_servers(
        Vec::new(),
        Some(untrusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("lsp_save_user_custom_servers must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let err = crate::language_pack_commands::lsp_approve_project_server(
        untrusted_str,
        "proj-go".to_owned(),
        "a".repeat(64),
        true,
        true,
    )
    .await
    .expect_err("lsp_approve_project_server must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
