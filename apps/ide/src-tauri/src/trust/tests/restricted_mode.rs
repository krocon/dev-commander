use crate::commands::BackendState;
use crate::trust::TestTrustDirGuard;
use dc_core::DcErrorCode;
use std::collections::BTreeMap;
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

#[tokio::test]
async fn dangerous_commands_all_return_permission_denied_in_restricted_mode() {
    let cfg = TempDir::new().expect("cfg tempdir");
    let forged_cfg = TempDir::new().expect("forged cfg tempdir");
    let ws = TempDir::new().expect("ws tempdir");
    let _guard = TestTrustDirGuard::new(cfg.path());

    let ws_str = ws.path().to_string_lossy().into_owned();
    // Trust inside a separate forged trust store to prove only the Rust-owned store is consulted.
    dc_core::trust_folder(forged_cfg.path(), ws.path()).expect("forged trust");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(ws.path().to_path_buf()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    // 1. Shell & external process execution
    let shell_err = crate::commands::shell_spawn_session(
        dc_shell::SpawnShellRequest {
            profile_id: None,
            command: Some("/bin/sh".to_string()),
            args: vec!["-c".to_string(), "echo hi".to_string()],
            cwd: Some(ws_str.clone()),
            cols: 80,
            rows: 24,
            env: BTreeMap::new(),
            env_remove: None,
        },
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("shell_spawn_session must fail in Restricted Mode");
    assert_eq!(shell_err.code, DcErrorCode::PermissionDenied);

    let ext_term_err = crate::wave3_commands::external_terminal_open(ws_str.clone(), None)
        .await
        .expect_err("external_terminal_open must fail");
    assert_eq!(ext_term_err.code, DcErrorCode::PermissionDenied);

    let assoc_err = crate::commands::open_in_associated_app(ws_str.clone())
        .await
        .expect_err("open_in_associated_app must fail");
    assert_eq!(assoc_err.code, DcErrorCode::PermissionDenied);

    let ext_url_err =
        crate::commands::open_external_url("https://example.com".to_string(), state.clone())
            .await
            .expect_err("open_external_url must fail in Restricted Mode");
    assert_eq!(ext_url_err.code, DcErrorCode::PermissionDenied);

    let reveal_err = crate::commands::reveal_in_os_file_manager(ws_str.clone(), state.clone())
        .await
        .expect_err("reveal_in_os_file_manager must fail in Restricted Mode");
    assert_eq!(reveal_err.code, DcErrorCode::PermissionDenied);

    // 2. Debugger & Test Runner
    let debug_cfg: dc_debug::LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Node",
        "type": "node",
        "request": "launch",
        "program": "index.js",
        "cwd": ws_str,
    }))
    .expect("debug config");
    let dbg_err = crate::debug_test_http_commands::debug_start_session(
        debug_cfg,
        Vec::new(),
        Some(ws_str.clone()),
        None,
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("debug_start_session must fail in Restricted Mode");
    assert_eq!(dbg_err.code, DcErrorCode::PermissionDenied);

    let dbg_install_err = crate::debug_test_http_commands::debug_install_adapter(
        "vscode-js-debug".to_string(),
        true,
        Some(ws_str.clone()),
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("debug_install_adapter must fail in Restricted Mode");
    assert_eq!(dbg_install_err.code, DcErrorCode::PermissionDenied);

    let dbg_uninstall_err = crate::debug_test_http_commands::debug_uninstall_adapter(
        "vscode-js-debug".to_string(),
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("debug_uninstall_adapter must fail in Restricted Mode");
    assert_eq!(dbg_uninstall_err.code, DcErrorCode::PermissionDenied);

    let test_err = crate::debug_test_http_commands::test_run_suite(
        dc_test::TestRunRequest {
            run_id: "r1".into(),
            framework: dc_test::TestFramework::Vitest,
            runner_id: None,
            workspace_root: ws_str.clone(),
            scope: dc_test::TestRunScope::All,
            target_files: Vec::new(),
            test_name_pattern: None,
            test_ids: Vec::new(),
            collect_coverage: false,
            watch: false,
            extra_args: Vec::new(),
        },
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("test_run_suite must fail in Restricted Mode");
    assert_eq!(test_err.code, DcErrorCode::PermissionDenied);
    let watch_err = crate::debug_test_http_commands::test_start_live_watch(
        ws_str.clone(),
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("test_start_live_watch must fail in Restricted Mode");
    assert_eq!(watch_err.code, DcErrorCode::PermissionDenied);

    // 3. LSP spawn & workspace mutations
    let lsp_start_err = crate::lsp_commands::lsp_start_server(
        ws_str.clone(),
        dc_lsp::LspServerKind::TypeScript,
        state.clone(),
    )
    .await
    .expect_err("lsp_start_server must fail in Restricted Mode");
    assert_eq!(lsp_start_err.code, DcErrorCode::PermissionDenied);

    let lsp_restart_err = crate::lsp_commands::lsp_restart_server(
        ws_str.clone(),
        dc_lsp::LspServerKind::RustAnalyzer,
        state.clone(),
    )
    .await
    .expect_err("lsp_restart_server must fail in Restricted Mode");
    assert_eq!(lsp_restart_err.code, DcErrorCode::PermissionDenied);

    let lsp_clean_java_err =
        crate::lsp_commands::lsp_clean_java_workspace_cache(ws_str.clone(), state.clone())
            .await
            .expect_err("lsp_clean_java_workspace_cache must fail in Restricted Mode");
    assert_eq!(lsp_clean_java_err.code, DcErrorCode::PermissionDenied);

    let lsp_preview_err = crate::lsp_commands::lsp_preview_workspace_edit(
        ws_str.clone(),
        dc_lsp::LspWorkspaceEdit::default(),
        None,
        state.clone(),
    )
    .await
    .expect_err("lsp_preview_workspace_edit must fail in Restricted Mode");
    assert_eq!(lsp_preview_err.code, DcErrorCode::PermissionDenied);

    let lsp_apply_err = crate::lsp_commands::lsp_apply_workspace_edit(
        ws_str.clone(),
        dc_lsp::LspWorkspaceEdit::default(),
        state.clone(),
    )
    .await
    .expect_err("lsp_apply_workspace_edit must fail in Restricted Mode");
    assert_eq!(lsp_apply_err.code, DcErrorCode::PermissionDenied);

    let lsp_respond_approve_err = crate::lsp_commands::lsp_respond_apply_edit(
        ws_str.clone(),
        "edit-1".to_string(),
        true,
        Some(dc_lsp::LspWorkspaceEdit::default()),
        None,
        state.clone(),
    )
    .await
    .expect_err("lsp_respond_apply_edit(approved=true) must fail in Restricted Mode");
    assert_eq!(lsp_respond_approve_err.code, DcErrorCode::PermissionDenied);

    // Rejecting a pending applyEdit (`approved=false`) must still reply cleanly without blocking.
    let lsp_respond_reject = crate::lsp_commands::lsp_respond_apply_edit(
        ws_str.clone(),
        "edit-1".to_string(),
        false,
        None,
        Some("User declined".to_string()),
        state.clone(),
    )
    .await
    .expect("lsp_respond_apply_edit(approved=false) replies cleanly even when restricted");
    assert!(lsp_respond_reject.is_empty());

    // 4. AI Agent, CLI/Network AI & MCP
    let agent_err = crate::ai_commands::ai_agent_run(
        "sess-1".to_string(),
        ws_str.clone(),
        "Run shell".to_string(),
        None,
        None,
        "ask".to_string(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("ai_agent_run must fail in Restricted Mode");
    assert_eq!(agent_err.code, DcErrorCode::PermissionDenied);

    let agent_approve_err = crate::ai_commands::ai_agent_respond_approval(
        "sess-1".to_string(),
        "call-1".to_string(),
        true,
        state.clone(),
    )
    .await
    .expect_err("ai_agent_respond_approval must fail in Restricted Mode");
    assert_eq!(agent_approve_err.code, DcErrorCode::PermissionDenied);

    let agent_plan_err = crate::ai_commands::ai_agent_respond_plan(
        "sess-1".to_string(),
        "approve".to_string(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_agent_respond_plan must fail in Restricted Mode");
    assert_eq!(agent_plan_err.code, DcErrorCode::PermissionDenied);

    let agent_budget_err = crate::ai_commands::ai_agent_respond_budget(
        "sess-1".to_string(),
        true,
        Some(10_000),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_agent_respond_budget must fail in Restricted Mode");
    assert_eq!(agent_budget_err.code, DcErrorCode::PermissionDenied);

    let agent_list_err = crate::ai_commands::ai_agent_list_sessions(ws_str.clone(), state.clone())
        .await
        .expect_err("ai_agent_list_sessions must fail in Restricted Mode");
    assert_eq!(agent_list_err.code, DcErrorCode::PermissionDenied);

    let agent_load_err = crate::ai_commands::ai_agent_load_session(
        ws_str.clone(),
        "sess-1".to_string(),
        state.clone(),
    )
    .await
    .expect_err("ai_agent_load_session must fail in Restricted Mode");
    assert_eq!(agent_load_err.code, DcErrorCode::PermissionDenied);

    let agent_del_err = crate::ai_commands::ai_agent_delete_session(
        ws_str.clone(),
        "sess-1".to_string(),
        state.clone(),
    )
    .await
    .expect_err("ai_agent_delete_session must fail in Restricted Mode");
    assert_eq!(agent_del_err.code, DcErrorCode::PermissionDenied);

    let agent_rb_err = crate::ai_commands::ai_agent_rollback_to_checkpoint(
        ws_str.clone(),
        "cp-1".to_string(),
        Some("sess-1".to_string()),
        state.clone(),
    )
    .await
    .expect_err("ai_agent_rollback_to_checkpoint must fail in Restricted Mode");
    assert_eq!(agent_rb_err.code, DcErrorCode::PermissionDenied);

    let ai_auth_err = crate::ai_commands::ai_claude_auth_status(state.clone())
        .await
        .expect_err("ai_claude_auth_status must fail in Restricted Mode");
    assert_eq!(ai_auth_err.code, DcErrorCode::PermissionDenied);

    let ai_disc_err =
        crate::ai_commands::ai_discover_models("openai".to_string(), None, state.clone())
            .await
            .expect_err("ai_discover_models must fail in Restricted Mode");
    assert_eq!(ai_disc_err.code, DcErrorCode::PermissionDenied);

    let ai_fim_err = crate::ai_commands::ai_detect_local_fim_models(None, state.clone())
        .await
        .expect_err("ai_detect_local_fim_models must fail in Restricted Mode");
    assert_eq!(ai_fim_err.code, DcErrorCode::PermissionDenied);

    let ic_status_err = crate::ai_commands::ai_inline_completion_status(
        dc_ai::InlineCompletionMode::LocalFim,
        false,
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_inline_completion_status must fail in Restricted Mode");
    assert_eq!(ic_status_err.code, DcErrorCode::PermissionDenied);

    let ne_err = crate::ai_commands::ai_next_edit_predict(
        dc_ai::NextEditRequest {
            request_id: "r-trust".to_string(),
            buffer_id: "b1".to_string(),
            file_path: "src/app.ts".to_string(),
            language: "typescript".to_string(),
            document_version: 1,
            caret_line: 1,
            caret_column: 1,
            window_start_line: 1,
            document_window: "const a = 1;".to_string(),
            recent_edits: Vec::new(),
            open_files: Vec::new(),
            mode: dc_ai::NextEditMode::LocalEditModel,
            model: None,
            provider_id: None,
            base_url: None,
            workspace_root: Some(ws_str.clone()),
        },
        state.clone(),
    )
    .await
    .expect_err("ai_next_edit_predict must fail in Restricted Mode");
    assert_eq!(ne_err.code, DcErrorCode::PermissionDenied);

    let git_commit_err = crate::ai_commands::ai_git_generate_commit_message(
        ws_str.clone(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_git_generate_commit_message must fail in Restricted Mode");
    assert_eq!(git_commit_err.code, DcErrorCode::PermissionDenied);

    let git_pr_err = crate::ai_commands::ai_git_generate_pr_description(
        ws_str.clone(),
        "main".to_string(),
        None,
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_git_generate_pr_description must fail in Restricted Mode");
    assert_eq!(git_pr_err.code, DcErrorCode::PermissionDenied);

    let git_explain_err = crate::ai_commands::ai_git_explain_changes(
        ws_str.clone(),
        "HEAD".to_string(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_git_explain_changes must fail in Restricted Mode");
    assert_eq!(git_explain_err.code, DcErrorCode::PermissionDenied);

    let git_merge_err = crate::ai_commands::ai_git_suggest_merge_resolution(
        Some(ws_str.clone()),
        "src/a.ts".to_string(),
        "a".to_string(),
        "b".to_string(),
        "c".to_string(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_git_suggest_merge_resolution must fail in Restricted Mode");
    assert_eq!(git_merge_err.code, DcErrorCode::PermissionDenied);

    let git_review_err = crate::ai_commands::ai_git_review_branch_diff(
        ws_str.clone(),
        "main".to_string(),
        None,
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_git_review_branch_diff must fail in Restricted Mode");
    assert_eq!(git_review_err.code, DcErrorCode::PermissionDenied);

    let term_fix_err = crate::ai_commands::ai_terminal_explain_and_fix(
        "Error: EACCES".to_string(),
        Some("pnpm test".to_string()),
        Some(1),
        "zsh".to_string(),
        "macos".to_string(),
        Some(ws_str.clone()),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("ai_terminal_explain_and_fix must fail in Restricted Mode");
    assert_eq!(term_fix_err.code, DcErrorCode::PermissionDenied);

    let stream_inline_err = crate::ai_commands::ai_stream_inline_edit(
        "ie-trust-1".to_string(),
        None,
        None,
        "src/a.ts".to_string(),
        "typescript".to_string(),
        "const a = 1;".to_string(),
        "rename to b".to_string(),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(ws_str.clone()),
        tauri::ipc::Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("ai_stream_inline_edit must fail in Restricted Mode");
    assert_eq!(stream_inline_err.code, DcErrorCode::PermissionDenied);

    let mcp_start_err =
        crate::ai_commands::mcp_start_server("srv-1".to_string(), ws_str.clone(), state.clone())
            .await
            .expect_err("mcp_start_server must fail in Restricted Mode");
    assert_eq!(mcp_start_err.code, DcErrorCode::PermissionDenied);

    let mcp_call_err = crate::ai_commands::mcp_call_tool(
        "srv-1".to_string(),
        "exec".to_string(),
        serde_json::json!({}),
        ws_str.clone(),
        state.clone(),
    )
    .await
    .expect_err("mcp_call_tool must fail in Restricted Mode");
    assert_eq!(mcp_call_err.code, DcErrorCode::PermissionDenied);

    let mcp_prompt_err = crate::mcp_commands::mcp_get_prompt(
        "srv-1".to_string(),
        "review".to_string(),
        serde_json::json!({}),
        ws_str.clone(),
        state.clone(),
    )
    .await
    .expect_err("mcp_get_prompt must fail in Restricted Mode");
    assert_eq!(mcp_prompt_err.code, DcErrorCode::PermissionDenied);

    let mcp_oauth_err =
        crate::mcp_commands::mcp_oauth_start("srv-1".to_string(), ws_str.clone(), state.clone())
            .await
            .expect_err("mcp_oauth_start must fail in Restricted Mode");
    assert_eq!(mcp_oauth_err.code, DcErrorCode::PermissionDenied);

    let mcp_approve_proj_err = crate::mcp_commands::mcp_approve_project_server(
        ws_str.clone(),
        "proj-1".to_string(),
        "abc123".to_string(),
    )
    .await
    .expect_err("mcp_approve_project_server must fail in Restricted Mode");
    assert_eq!(mcp_approve_proj_err.code, DcErrorCode::PermissionDenied);

    let mcp_import_err =
        crate::mcp_commands::mcp_import_external_servers(Vec::new(), state.clone())
            .await
            .expect_err("mcp_import_external_servers must fail in Restricted Mode");
    assert_eq!(mcp_import_err.code, DcErrorCode::PermissionDenied);

    let mcp_write_toggle_err =
        crate::mcp_commands::mcp_ide_server_set_write_tools(true, state.clone())
            .await
            .expect_err("mcp_ide_server_set_write_tools(true) must fail in Restricted Mode");
    assert_eq!(mcp_write_toggle_err.code, DcErrorCode::PermissionDenied);

    let mcp_write_disable_ok =
        crate::mcp_commands::mcp_ide_server_set_write_tools(false, state.clone())
            .await
            .expect("mcp_ide_server_set_write_tools(false) must succeed even in Restricted Mode");
    assert!(!mcp_write_disable_ok.allow_write_tools);

    // Live IDE MCP Host Git subprocess tools must be blocked in Restricted Mode
    {
        use dc_mcp::IdeMcpHost;
        let (ev_tx, _) = tokio::sync::broadcast::channel(8);
        let ide_host = crate::mcp_commands::IdeMcpHostImpl::from_state(&state);
        for (tool, args) in [
            ("ide_git_status", serde_json::json!({})),
            ("ide_git_diff", serde_json::json!({})),
            ("ide_git_log", serde_json::json!({ "limit": 5 })),
            ("ide_git_blame", serde_json::json!({ "path": "README.md" })),
        ] {
            let err = ide_host
                .call_tool(tool, args, &ev_tx)
                .await
                .expect_err(&format!("{tool} must be blocked in Restricted Mode"));
            assert_eq!(
                err.code,
                DcErrorCode::PermissionDenied,
                "{tool} must return PermissionDenied in Restricted Mode"
            );
        }
    }

    let mcp_ide_approve_err = crate::mcp_commands::mcp_ide_server_respond_approval(
        "req-1".to_string(),
        true,
        state.clone(),
    )
    .await
    .expect_err("mcp_ide_server_respond_approval(approved=true) must fail in Restricted Mode");
    assert_eq!(mcp_ide_approve_err.code, DcErrorCode::PermissionDenied);

    let mcp_ide_deny_ok = crate::mcp_commands::mcp_ide_server_respond_approval(
        "req-1".to_string(),
        false,
        state.clone(),
    )
    .await
    .expect("mcp_ide_server_respond_approval(approved=false) must succeed even in Restricted Mode");
    assert!(!mcp_ide_deny_ok);

    // 4b. ACP Host commands
    let acp_start_err = crate::acp_commands::acp_start_session(
        "acp-1".to_string(),
        dc_acp::AcpStartSessionRequest {
            agent_id: "claude-code".to_string(),
            workspace_root: ws_str.clone(),
            resume_acp_session_id: None,
            extra_env: BTreeMap::new(),
        },
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("acp_start_session must fail in Restricted Mode");
    assert_eq!(acp_start_err.code, DcErrorCode::PermissionDenied);

    let acp_prompt_err = crate::acp_commands::acp_send_prompt(
        "acp-1".to_string(),
        "hello".to_string(),
        None,
        state.clone(),
    )
    .await
    .expect_err("acp_send_prompt must fail in Restricted Mode");
    assert_eq!(acp_prompt_err.code, DcErrorCode::PermissionDenied);

    let acp_perm_err = crate::acp_commands::acp_respond_permission(
        "acp-1".to_string(),
        "perm-1".to_string(),
        Some("allow_once".to_string()),
        false,
        state.clone(),
    )
    .await
    .expect_err("acp_respond_permission(selected) must fail in Restricted Mode");
    assert_eq!(acp_perm_err.code, DcErrorCode::PermissionDenied);

    let acp_perm_cancel = crate::acp_commands::acp_respond_permission(
        "acp-1".to_string(),
        "perm-1".to_string(),
        None,
        true,
        state.clone(),
    )
    .await
    .expect("acp_respond_permission(cancelled=true) must succeed even in Restricted Mode");
    assert!(!acp_perm_cancel);

    let acp_reg_fetch_err =
        crate::acp_commands::acp_fetch_public_registry(None, Some(ws_str.clone()), state.clone())
            .await
            .expect_err("acp_fetch_public_registry must fail in Restricted Mode");
    assert_eq!(acp_reg_fetch_err.code, DcErrorCode::PermissionDenied);

    let acp_reg_save_err = crate::acp_commands::acp_save_registry_settings(
        dc_acp::AcpRegistrySettings::default(),
        state.clone(),
    )
    .await
    .expect_err("acp_save_registry_settings must fail in Restricted Mode");
    assert_eq!(acp_reg_save_err.code, DcErrorCode::PermissionDenied);

    let acp_mode_err =
        crate::acp_commands::acp_set_mode("acp-1".to_string(), "code".to_string(), state.clone())
            .await
            .expect_err("acp_set_mode must fail in Restricted Mode");
    assert_eq!(acp_mode_err.code, DcErrorCode::PermissionDenied);

    let acp_cfg_err = crate::acp_commands::acp_set_config_option(
        "acp-1".to_string(),
        "model".to_string(),
        "pro".to_string(),
        Some(false),
        state.clone(),
    )
    .await
    .expect_err("acp_set_config_option must fail in Restricted Mode");
    assert_eq!(acp_cfg_err.code, DcErrorCode::PermissionDenied);

    let acp_restart_err = crate::acp_commands::acp_restart_session(
        "acp-1".to_string(),
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("acp_restart_session must fail in Restricted Mode");
    assert_eq!(acp_restart_err.code, DcErrorCode::PermissionDenied);

    super::restricted_mode_infra::assert_infra_git_collab_and_trusted_guards(
        cfg.path(),
        ws.path(),
        ws_str,
        state,
    )
    .await;
}
