//! Central Workspace Trust enforcement and native OS trust confirmation for `dev-commander-ide`.
//!
//! Every dangerous Tauri command (process execution, network access, filesystem/Git mutation,
//! Docker/Kubernetes/SSH/DevContainer actions, extension install/execution, AI agent execution)
//! MUST pass through [`require_trusted_workspace`] or [`require_trusted_workspace_or_active`].
//!
//! In production builds the trust store path is resolved solely from the OS application config
//! directory ([`dc_core::app_trust_config_dir`]) and can never be overridden by WebView IPC args.

use crate::commands::BackendState;
use dc_core::{DcError, DcErrorCode, DcResult, canonical_display_path};
use std::path::{Path, PathBuf};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

#[cfg(test)]
static TEST_TRUST_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
static TEST_TRUST_DIR_OVERRIDE: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Scoped RAII guard for unit tests to isolate the Workspace Trust store inside a `TempDir`
/// across both async tasks and `tokio::task::spawn_blocking` worker threads without ever touching
/// the user's real OS config directory.
#[cfg(test)]
pub(crate) struct TestTrustDirGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<PathBuf>,
}

#[cfg(test)]
impl TestTrustDirGuard {
    pub(crate) fn new(dir: &Path) -> Self {
        let lock = TEST_TRUST_DIR_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = slot.replace(dir.to_path_buf());
        drop(slot);
        Self { _lock: lock, prev }
    }
}

#[cfg(test)]
impl Drop for TestTrustDirGuard {
    fn drop(&mut self) {
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = self.prev.take();
    }
}

/// Returns the authoritative trust store directory determined strictly in Rust.
pub(crate) fn trust_store_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_TRUST_DIR_OVERRIDE
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return dir;
        }
    }
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    {
        if let Some(dir) = std::env::var_os("DC_DESKTOP_E2E_CONFIG_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir);
        }
    }
    dc_core::app_trust_config_dir()
}

/// Single authoritative Workspace Trust guard for every dangerous IDE command.
pub(crate) fn require_trusted_workspace(target: &Path) -> DcResult<()> {
    let dir = trust_store_dir();
    dc_core::require_trusted_workspace_in(&dir, target)
}

/// Enforces Workspace Trust on both the active workspace (when one is open in [`BackendState`])
/// and any caller-supplied `explicit_root`.
///
/// If an active workspace is open and untrusted, passing an unrelated trusted `explicit_root`
/// cannot bypass Restricted Mode. If neither is set, fails closed with `PermissionDenied`.
pub(crate) fn require_trusted_workspace_or_active(
    explicit_root: Option<&str>,
    state: &BackendState,
) -> DcResult<()> {
    let active = state.active_workspace_root();
    let explicit = explicit_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    if let Some(active_root) = active.as_ref() {
        require_trusted_workspace(active_root)?;
    }
    if let Some(explicit_path) = explicit.as_ref() {
        require_trusted_workspace(explicit_path)?;
    }
    if active.is_none() && explicit.is_none() {
        return require_trusted_workspace(Path::new(""));
    }
    Ok(())
}

/// Read-only helper used by discovery/status commands that degrade gracefully in Restricted Mode.
pub(crate) fn is_workspace_trusted(target: &Path) -> bool {
    require_trusted_workspace(target).is_ok()
}

/// Presents a native OS confirmation dialog outside the WebView before persisting Workspace Trust.
///
/// The WebView cannot programmatically accept or dismiss this native modal dialog.
pub(crate) async fn confirm_trust_folder_natively(
    app: &tauri::AppHandle,
    folder: &Path,
) -> DcResult<()> {
    if folder.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not be empty",
        ));
    }

    let display_path = canonical_display_path(folder);
    let message = format!(
        "Do you trust the authors of the files in this folder?\n\n\
         {display_path}\n\n\
         Trusting this folder enables terminals, build/test tasks, language servers, debuggers, \
         extensions, Docker/Kubernetes/SSH commands, and AI agent actions for this workspace."
    );

    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app
        .dialog()
        .message(message)
        .title("Confirm Workspace Trust - Dev Commander")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Trust Folder".to_string(),
            "Keep Restricted".to_string(),
        ));

    if let Some(main_window) = app.get_webview_window("main") {
        builder = builder.parent(&main_window);
    }

    builder.show(move |confirmed| {
        let _ = tx.send(confirmed);
    });

    let confirmed = rx.await.unwrap_or(false);
    if !confirmed {
        return Err(DcError::with_path(
            DcErrorCode::Cancelled,
            "Workspace trust confirmation was cancelled by the user.",
            folder,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tauri::ipc::Channel;
    use tempfile::TempDir;

    #[test]
    fn app_command_manifest_contains_core_and_dangerous_commands() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"shell_spawn_session"));
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"ai_sandbox_status"));
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"security_trust_folder"));
        let state = BackendState::default();
        state.register_preview_port(41730);
        assert_eq!(state.active_preview_ports_snapshot(), vec![41730]);
        state.unregister_preview_port(41730);
        assert!(state.active_preview_ports_snapshot().is_empty());
    }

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

        let agent_list_err =
            crate::ai_commands::ai_agent_list_sessions(ws_str.clone(), state.clone())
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

        let mcp_start_err = crate::ai_commands::mcp_start_server(
            "srv-1".to_string(),
            ws_str.clone(),
            state.clone(),
        )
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

        let mcp_oauth_err = crate::mcp_commands::mcp_oauth_start(
            "srv-1".to_string(),
            ws_str.clone(),
            state.clone(),
        )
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
                .expect(
                    "mcp_ide_server_set_write_tools(false) must succeed even in Restricted Mode",
                );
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
        .expect(
            "mcp_ide_server_respond_approval(approved=false) must succeed even in Restricted Mode",
        );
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

        let acp_reg_fetch_err = crate::acp_commands::acp_fetch_public_registry(
            None,
            Some(ws_str.clone()),
            state.clone(),
        )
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

        let acp_mode_err = crate::acp_commands::acp_set_mode(
            "acp-1".to_string(),
            "code".to_string(),
            state.clone(),
        )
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

        // 5. Docker & Compose
        let docker_run_err = crate::sql_docker_commands::docker_run_container(
            dc_docker::ContainerRunRequest {
                image: "alpine:latest".to_string(),
                name: None,
                ports: Vec::new(),
                env: Vec::new(),
                detach: true,
            },
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("docker_run_container must fail in Restricted Mode");
        assert_eq!(docker_run_err.code, DcErrorCode::PermissionDenied);

        let docker_exec_err = crate::sql_docker_commands::docker_build_exec_shell_args(
            "cid".to_string(),
            None,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("docker_build_exec_shell_args must fail in Restricted Mode");
        assert_eq!(docker_exec_err.code, DcErrorCode::PermissionDenied);

        let docker_build_err = crate::sql_docker_commands::docker_build_image(
            ws.path().join("Dockerfile").to_string_lossy().into_owned(),
            ws_str.clone(),
            "test:latest".to_string(),
            None,
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("docker_build_image must fail in Restricted Mode");
        assert_eq!(docker_build_err.code, DcErrorCode::PermissionDenied);

        let docker_act_err = crate::commands::docker_container_action(
            "cid".to_string(),
            dc_docker::ContainerAction::Start,
            None,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("docker_container_action must fail in Restricted Mode");
        assert_eq!(docker_act_err.code, DcErrorCode::PermissionDenied);

        let compose_err = crate::commands::docker_compose_action(
            ws.path()
                .join("docker-compose.yml")
                .to_string_lossy()
                .into_owned(),
            dc_docker::ComposeAction::Up,
            None,
        )
        .await
        .expect_err("docker_compose_action must fail in Restricted Mode");
        assert_eq!(compose_err.code, DcErrorCode::PermissionDenied);

        // 6. Kubernetes apply / scale / restart / exec / port-forward / logs
        let k8s_apply_err = crate::platform_wave4_commands::k8s_apply_yaml_live(
            None,
            "default".to_string(),
            "kind: Pod".to_string(),
            false,
            false,
            false,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("k8s_apply_yaml_live must fail in Restricted Mode");
        assert_eq!(k8s_apply_err.code, DcErrorCode::PermissionDenied);

        let k8s_scale_err = crate::platform_wave4_commands::k8s_scale_workload_live(
            None,
            "default".to_string(),
            dc_k8s::K8sResourceKind::Deployment,
            "api".to_string(),
            2,
            false,
            false,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("k8s_scale_workload_live must fail in Restricted Mode");
        assert_eq!(k8s_scale_err.code, DcErrorCode::PermissionDenied);

        let k8s_exec_err = crate::platform_wave4_commands::k8s_build_pod_exec_command(
            None,
            "default".to_string(),
            "api-0".to_string(),
            None,
            None,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("k8s_build_pod_exec_command must fail in Restricted Mode");
        assert_eq!(k8s_exec_err.code, DcErrorCode::PermissionDenied);

        let k8s_pf_err = crate::platform_wave4_commands::k8s_start_port_forward(
            "pf-1".to_string(),
            None,
            "default".to_string(),
            "svc/api".to_string(),
            8080,
            80,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("k8s_start_port_forward must fail in Restricted Mode");
        assert_eq!(k8s_pf_err.code, DcErrorCode::PermissionDenied);

        // 7. Remote SSH / SFTP / DevContainer
        let ssh_host = dc_remote::SshHostConfig {
            alias: "prod".to_string(),
            host_name: Some("10.0.0.1".to_string()),
            user: Some("dev".to_string()),
            port: Some(22),
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        };
        let ssh_tunnel_err = crate::platform_wave4_commands::remote_start_ssh_tunnel(
            ssh_host,
            dc_remote::SshTunnelSpec {
                id: "t1".to_string(),
                kind: dc_remote::SshTunnelKind::Local,
                bind_address: Some("127.0.0.1".to_string()),
                local_port: 5432,
                remote_host: Some("127.0.0.1".to_string()),
                remote_port: Some(5432),
                label: None,
            },
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("remote_start_ssh_tunnel must fail in Restricted Mode");
        assert_eq!(ssh_tunnel_err.code, DcErrorCode::PermissionDenied);

        let sftp_err = crate::platform_wave4_commands::remote_list_sftp_dir_live(
            "prod".to_string(),
            "/".to_string(),
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("remote_list_sftp_dir_live must fail in Restricted Mode");
        assert_eq!(sftp_err.code, DcErrorCode::PermissionDenied);

        // 8. Marketplace VSIX / Extensions / WASM Host / Docker CLI / K8s list / CDP / Git PR
        let vsix_err = crate::platform_wave4_commands::marketplace_install_vsix(
            dc_ext::VsixInstallRequest {
                package_id: "rust-lang.rust-analyzer".to_string(),
                version: Some("0.3.0".to_string()),
                download_url: None,
                expected_sha256: None,
                workspace_trusted: true,
                approved_permissions: Vec::new(),
            },
            None,
            Some(ws_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("marketplace_install_vsix must fail in Restricted Mode");
        assert_eq!(vsix_err.code, DcErrorCode::PermissionDenied);

        let mkt_search_err = crate::platform_wave4_commands::marketplace_search_live(
            dc_ext::MarketplaceSearchQuery {
                query: "rust".to_string(),
                ..dc_ext::MarketplaceSearchQuery::default()
            },
            None,
            state.clone(),
        )
        .await
        .expect_err("marketplace_search_live must fail in Restricted Mode");
        assert_eq!(mkt_search_err.code, DcErrorCode::PermissionDenied);

        let docker_status_err = crate::commands::docker_daemon_status(state.clone())
            .await
            .expect_err("docker_daemon_status must fail in Restricted Mode");
        assert_eq!(docker_status_err.code, DcErrorCode::PermissionDenied);

        let docker_list_err = crate::commands::docker_list_containers(None, state.clone())
            .await
            .expect_err("docker_list_containers must fail in Restricted Mode");
        assert_eq!(docker_list_err.code, DcErrorCode::PermissionDenied);

        let k8s_pods_err = crate::platform_wave4_commands::k8s_list_pods_live(
            None,
            "default".to_string(),
            state.clone(),
        )
        .await
        .expect_err("k8s_list_pods_live must fail in Restricted Mode");
        assert_eq!(k8s_pods_err.code, DcErrorCode::PermissionDenied);

        let cdp_disc_err =
            crate::devtools_profiler_commands::devtools_discover_cdp_targets(9222, state.clone())
                .await
                .expect_err("devtools_discover_cdp_targets must fail in Restricted Mode");
        assert_eq!(cdp_disc_err.code, DcErrorCode::PermissionDenied);

        let pr_list_err = crate::wave2_commands::git_list_pull_requests(ws_str.clone())
            .await
            .expect_err("git_list_pull_requests must fail in Restricted Mode");
        assert_eq!(pr_list_err.code, DcErrorCode::PermissionDenied);

        let cl_err =
            crate::git_commands::git_create_changelist(ws_str.clone(), "feat".to_string(), None)
                .await
                .expect_err("git_create_changelist must fail in Restricted Mode");
        assert_eq!(cl_err.code, DcErrorCode::PermissionDenied);

        let wasm_err = crate::platform_wave4_commands::marketplace_run_wasm_sandbox(
            ws_str.clone(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect_err("marketplace_run_wasm_sandbox must fail in Restricted Mode");
        assert_eq!(wasm_err.code, DcErrorCode::PermissionDenied);

        // 9. Preview server, Git, Security audit, Collab
        let preview_err = crate::devtools_profiler_commands::devtools_start_preview_server(
            ws_str.clone(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect_err("devtools_start_preview_server must fail in Restricted Mode");
        assert_eq!(preview_err.code, DcErrorCode::PermissionDenied);

        let audit_err = crate::indexer_arch_commands::security_run_dependency_audit(ws_str.clone())
            .await
            .expect_err("security_run_dependency_audit must fail in Restricted Mode");
        assert_eq!(audit_err.code, DcErrorCode::PermissionDenied);

        let git_push_err = crate::git_commands::git_push(ws_str.clone(), None, None, None, None)
            .await
            .expect_err("git_push must fail in Restricted Mode");
        assert_eq!(git_push_err.code, DcErrorCode::PermissionDenied);

        let git_commit_err =
            crate::commands::git_commit(ws_str.clone(), "test".to_string(), None, None)
                .await
                .expect_err("git_commit must fail in Restricted Mode");
        assert_eq!(git_commit_err.code, DcErrorCode::PermissionDenied);

        let collab_err = crate::platform_wave4_commands::collab_host_start(
            "Host".to_string(),
            None,
            Vec::new(),
            Some(ws_str.clone()),
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("collab_host_start must fail in Restricted Mode");
        assert_eq!(collab_err.code, DcErrorCode::PermissionDenied);

        // 10. Even when workspace IS trusted, Mock DAP MUST remain rejected in the desktop IDE,
        // and adapter install without explicit user confirmation MUST fail with Cancelled.
        dc_core::trust_folder(cfg.path(), ws.path()).expect("trust workspace");
        let unconfirmed_err = crate::debug_test_http_commands::debug_install_adapter(
            "vscode-js-debug".to_string(),
            false,
            Some(ws_str.clone()),
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("debug_install_adapter(confirmed=false) must fail with Cancelled");
        assert_eq!(unconfirmed_err.code, DcErrorCode::Cancelled);

        let mock_cfg: dc_debug::LaunchConfiguration = serde_json::from_value(serde_json::json!({
            "name": "Mock",
            "type": "mock",
            "request": "launch",
            "program": "app.js",
            "cwd": ws_str,
        }))
        .expect("mock debug config");
        let mock_err = crate::debug_test_http_commands::debug_start_session(
            mock_cfg,
            Vec::new(),
            Some(ws_str),
            None,
            None,
            Channel::new(|_| Ok(())),
            state,
        )
        .await
        .expect_err("Mock DAP must be rejected even in a trusted desktop workspace");
        assert_eq!(mock_err.code, DcErrorCode::InvalidInput);
    }

    #[tokio::test]
    async fn traversal_bypass_cross_workspace_spoofing_and_target_paths_are_blocked() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let parent = TempDir::new().expect("parent tempdir");
        let trusted_ws = parent.path().join("trusted-ws");
        let untrusted_ws = parent.path().join("untrusted-ws");
        let outside_dir = parent.path().join("outside");
        std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
        std::fs::create_dir_all(&untrusted_ws).expect("create untrusted ws");
        std::fs::create_dir_all(&outside_dir).expect("create outside dir");

        let _guard = TestTrustDirGuard::new(cfg.path());
        dc_core::trust_folder(cfg.path(), &trusted_ws).expect("trust trusted_ws");

        let trusted_str = trusted_ws.to_string_lossy().into_owned();
        let outside_str = outside_dir.to_string_lossy().into_owned();

        let app = tauri::test::mock_app();
        let backend = BackendState::default();
        backend.set_active_workspace_root(Some(untrusted_ws.clone()));
        app.manage(backend);
        let state = app.state::<BackendState>();

        // 1. Path traversal escape via non-existent child + `..` must NEVER pass trust check!
        let traversal_pwn = trusted_ws
            .join("nonexistent")
            .join("..")
            .join("..")
            .join("outside")
            .join("pwn.txt");
        let err1 = crate::commands::write_text_file(
            traversal_pwn.to_string_lossy().into_owned(),
            "pwn".to_string(),
            state.clone(),
        )
        .await
        .expect_err("traversal outside trusted workspace must return PermissionDenied");
        assert_eq!(err1.code, DcErrorCode::PermissionDenied);
        assert!(!outside_dir.join("pwn.txt").exists());

        let traversal_store = trusted_ws
            .join("ghost")
            .join("..")
            .join("..")
            .join("workspace-trust.json");
        let err2 = require_trusted_workspace(&traversal_store)
            .expect_err("ghost/../../workspace-trust.json must return PermissionDenied");
        assert_eq!(err2.code, DcErrorCode::PermissionDenied);

        // 2. Cross-workspace spoofing: active workspace is untrusted, caller passes unrelated trusted_ws.

        let spoof_err = require_trusted_workspace_or_active(Some(&trusted_str), &state).expect_err(
            "untrusted active workspace must block spoofing with unrelated trusted root",
        );
        assert_eq!(spoof_err.code, DcErrorCode::PermissionDenied);

        // 3. Switch active workspace to trusted_ws, then verify untrusted secondary target paths are blocked!
        state.set_active_workspace_root(Some(trusted_ws.clone()));

        let diag_err = crate::wave3_commands::diagnostics_export_bundle(
            outside_dir.join("diag.json").to_string_lossy().into_owned(),
            Some(trusted_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("diagnostics_export_bundle outside trusted root must fail");
        assert_eq!(diag_err.code, DcErrorCode::PermissionDenied);

        let wt_err = crate::commands::git_add_worktree(
            trusted_str.clone(),
            outside_dir.join("wt").to_string_lossy().into_owned(),
            "feat".to_string(),
            true,
        )
        .await
        .expect_err("git_add_worktree to untrusted worktree_path must fail");
        assert_eq!(wt_err.code, DcErrorCode::PermissionDenied);

        let ext_err = crate::platform_wave4_commands::ext_install_from_folder(
            outside_str.clone(),
            Some(trusted_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("ext_install_from_folder from untrusted folder_path must fail");
        assert_eq!(ext_err.code, DcErrorCode::PermissionDenied);

        let mig_err = crate::platform_wave4_commands::ext_run_migration(
            outside_str.clone(),
            Vec::new(),
            Some(trusted_str.clone()),
            state.clone(),
        )
        .await
        .expect_err("ext_run_migration from untrusted source_dir must fail");
        assert_eq!(mig_err.code, DcErrorCode::PermissionDenied);

        let build_err = crate::sql_docker_commands::docker_build_image(
            outside_dir
                .join("Dockerfile")
                .to_string_lossy()
                .into_owned(),
            trusted_str,
            "evil:latest".to_string(),
            None,
            Channel::new(|_| Ok(())),
            state,
        )
        .await
        .expect_err("docker_build_image with untrusted dockerfile_path must fail");
        assert_eq!(build_err.code, DcErrorCode::PermissionDenied);
    }

    #[tokio::test]
    async fn read_only_git_commands_and_second_audit_hardening_reject_untrusted_and_escapes() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let parent = TempDir::new().expect("parent tempdir");
        let trusted_ws = parent.path().join("trusted-ws");
        let untrusted_ws = parent.path().join("untrusted-ws");
        let outside_dir = parent.path().join("outside");
        std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
        std::fs::create_dir_all(&untrusted_ws).expect("create untrusted ws");
        std::fs::create_dir_all(&outside_dir).expect("create outside dir");

        let _guard = TestTrustDirGuard::new(cfg.path());
        dc_core::trust_folder(cfg.path(), &trusted_ws).expect("trust trusted_ws");

        let trusted_str = trusted_ws.to_string_lossy().into_owned();
        let untrusted_str = untrusted_ws.to_string_lossy().into_owned();

        // 1. All read-only Git commands MUST fail with PermissionDenied on an untrusted repo
        //    (preventing zero-click `.git/config` / `.gitattributes` filter/gpg RCE).
        assert_eq!(
            crate::commands::git_status(untrusted_str.clone())
                .await
                .expect_err("git_status must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_log_graph(untrusted_str.clone(), None)
                .await
                .expect_err("git_log_graph must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_branches(untrusted_str.clone())
                .await
                .expect_err("git_branches must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_commit_detail(untrusted_str.clone(), "HEAD".to_string())
                .await
                .expect_err("git_commit_detail must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_worktrees(untrusted_str.clone())
                .await
                .expect_err("git_worktrees must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_stash_list(untrusted_str.clone())
                .await
                .expect_err("git_stash_list must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_create_patch(untrusted_str.clone(), None)
                .await
                .expect_err("git_create_patch must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_blame_file(untrusted_str.clone(), "README.md".to_string(), None)
                .await
                .expect_err("git_blame_file must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_file_history(
                untrusted_str.clone(),
                "README.md".to_string(),
                None,
                None,
                None,
                None
            )
            .await
            .expect_err("git_file_history must fail in Restricted Mode")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_gutter_diff_hunks(untrusted_str.clone(), "README.md".to_string())
                .await
                .expect_err("git_gutter_diff_hunks must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_list_remotes(untrusted_str.clone())
                .await
                .expect_err("git_list_remotes must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::commands::git_file_diff_pair(
                untrusted_str.clone(),
                "README.md".to_string(),
                None,
                None,
                None
            )
            .await
            .expect_err("git_file_diff_pair must fail in Restricted Mode")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::git_commands::git_diff_file_unified(
                untrusted_str.clone(),
                "README.md".to_string(),
                None
            )
            .await
            .expect_err("git_diff_file_unified must fail in Restricted Mode")
            .code,
            DcErrorCode::PermissionDenied
        );
        assert_eq!(
            crate::git_commands::git_conflict_versions(untrusted_str, "README.md".to_string())
                .await
                .expect_err("git_conflict_versions must fail in Restricted Mode")
                .code,
            DcErrorCode::PermissionDenied
        );

        // 2. Cross-workspace spoofing: active workspace is untrusted, caller passes trusted_ws.
        let app = tauri::test::mock_app();
        let backend = BackendState::default();
        backend.set_active_workspace_root(Some(untrusted_ws.clone()));
        app.manage(backend);
        let state = app.state::<BackendState>();

        let shell_spoof = crate::commands::shell_spawn_session(
            dc_shell::SpawnShellRequest {
                profile_id: None,
                command: Some("/bin/sh".to_string()),
                args: vec!["-c".to_string(), "echo spoof".to_string()],
                cwd: Some(trusted_str.clone()),
                cols: 80,
                rows: 24,
                env: BTreeMap::new(),
                env_remove: None,
            },
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("shell_spawn_session must block cross-workspace spoofing");
        assert_eq!(shell_spoof.code, DcErrorCode::PermissionDenied);

        let dbg_spoof_cfg: dc_debug::LaunchConfiguration =
            serde_json::from_value(serde_json::json!({
                "name": "Spoof",
                "type": "node",
                "request": "launch",
                "program": "index.js",
                "cwd": trusted_str,
            }))
            .expect("debug spoof config");
        let dbg_spoof = crate::debug_test_http_commands::debug_start_session(
            dbg_spoof_cfg,
            Vec::new(),
            Some(trusted_str.clone()),
            None,
            None,
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("debug_start_session must block cross-workspace spoofing");
        assert_eq!(dbg_spoof.code, DcErrorCode::PermissionDenied);

        // 3. Switch active workspace to trusted_ws; verify relative & variable-expanded escapes fail!
        state.set_active_workspace_root(Some(trusted_ws.clone()));

        let dbg_escape_cfg: dc_debug::LaunchConfiguration =
            serde_json::from_value(serde_json::json!({
                "name": "EscapeCwd",
                "type": "node",
                "request": "launch",
                "program": "index.js",
                "cwd": "${workspaceFolder}/../outside",
            }))
            .expect("debug escape config");
        let dbg_escape = crate::debug_test_http_commands::debug_start_session(
            dbg_escape_cfg,
            Vec::new(),
            Some(trusted_str.clone()),
            None,
            None,
            Channel::new(|_| Ok(())),
            state.clone(),
        )
        .await
        .expect_err("debug_start_session must block expanded.cwd escaping trusted workspace");
        assert_eq!(dbg_escape.code, DcErrorCode::PermissionDenied);

        let rel_wt_add = crate::commands::git_add_worktree(
            trusted_str.clone(),
            "../outside/rel-wt".to_string(),
            "feat".to_string(),
            true,
        )
        .await
        .expect_err("git_add_worktree must block relative worktree_path escaping repo_path");
        assert_eq!(rel_wt_add.code, DcErrorCode::PermissionDenied);

        let rel_wt_rm = crate::commands::git_remove_worktree(
            trusted_str.clone(),
            "../outside/rel-wt".to_string(),
            Some(true),
        )
        .await
        .expect_err("git_remove_worktree must block relative worktree_path escaping repo_path");
        assert_eq!(rel_wt_rm.code, DcErrorCode::PermissionDenied);

        let rel_dockerfile = crate::sql_docker_commands::docker_build_image(
            "../outside/Dockerfile".to_string(),
            trusted_str,
            "evil:latest".to_string(),
            None,
            Channel::new(|_| Ok(())),
            state,
        )
        .await
        .expect_err("docker_build_image must block relative dockerfile_path escaping context_dir");
        assert_eq!(rel_dockerfile.code, DcErrorCode::PermissionDenied);
    }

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
        .expect("ai_list_mention_candidates(McpResource) should succeed with empty list in Restricted Mode");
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
    async fn prompt019_language_pack_and_lsp_registry_dangerous_commands_blocked_in_restricted_mode()
     {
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
}
