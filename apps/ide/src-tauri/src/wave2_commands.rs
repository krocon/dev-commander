use crate::commands::BackendState;
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_core::{
    DcError, DcErrorCode, DcResult, EditorConfigProps, ListeningPortInfo, ParsedCliInvocation,
    ProfileStoreState, SafeDeleteReport, SafeMovePreview, ScratchFileEntry, TodoEntry,
    WorkspaceTask, check_safe_delete, create_scratch_file, detect_listening_ports, list_scratches,
    load_profile_store, load_workspace_tasks, parse_cli_args_strict, preview_safe_move_file,
    resolve_editorconfig_confined, save_profile_store, scan_workspace_todos,
};
use dc_debug::{
    DetectedDebugAdapter, LaunchConfigFile, WorkspaceLaunchConfigs,
    detect_debug_adapters_with_adapters_dir, load_workspace_launch_configs,
    save_dev_commander_launch_config,
};
use dc_ext::{
    ExtensionRegistryState, ImportPreviewItem, ImportedSnippet, ImportedThemeTokens,
    InstalledExtension, import_vscode_snippets_json, import_vscode_theme_json,
    import_webstorm_live_templates_xml, preview_vscode_migration, set_extension_enabled,
};
use dc_git::{
    PullRequestSummary, list_pull_requests, stage_hunk_patch, suggest_conventional_scopes,
};
use dc_http::{
    CodeSnippetLanguage, HISTORY_FILE_NAME, HttpDocument, HttpExecutionOptions, HttpHistoryEntry,
    HttpHistoryStore, HttpRequestBlock, HttpResponseData, generate_snippet, import_curl,
    parse_http_document, send_http_request_with_jar,
};
use dc_test::{
    LiveTestingPlan, TestDiscoveryResult, TestNode, TestRunnerDescriptor,
    list_registered_test_runners, plan_affected_tests_with_arch,
};
use std::path::PathBuf;

use crate::commands::app_config_dir;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

// ---------------------------------------------------------------------------
// Prompt 025: Debugger (DAP)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn debug_detect_adapters(
    workspace_root: Option<String>,
) -> DcResult<Vec<DetectedDebugAdapter>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "debug.detect_adapters",
            serde_json::json!({}),
        )
        .await;
    }
    let root = workspace_root
        .filter(|w| !w.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let adapters_dir = crate::debug_test_http_commands::debug_adapters_dir();
    tokio::task::spawn_blocking(move || {
        let trusted = crate::trust::is_workspace_trusted(&root);
        let mut adapters = detect_debug_adapters_with_adapters_dir(&root, Some(&adapters_dir));
        if trusted {
            let path_env = std::env::var_os("PATH");
            for ext in dc_debug::list_extension_detected_debug_adapters(path_env.as_deref()) {
                if !adapters.iter().any(|a| a.adapter_id == ext.adapter_id) {
                    adapters.push(ext);
                }
            }
        }
        Ok(adapters)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn debug_load_launch_configs(workspace_root: String) -> DcResult<WorkspaceLaunchConfigs> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "debug.load_launch_configs",
            serde_json::json!({}),
        )
        .await;
    }
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || load_workspace_launch_configs(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn debug_save_launch_configs(
    workspace_root: String,
    config_file: LaunchConfigFile,
) -> DcResult<String> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "debug.save_launch_configs",
            serde_json::json!({ "configFile": config_file }),
        )
        .await;
    }
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let saved = save_dev_commander_launch_config(&root, &config_file)?;
        Ok(saved.to_string_lossy().into_owned())
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 026: Test Runner, Live Unit Testing & Coverage
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn test_discover_workspace(workspace_root: String) -> DcResult<TestDiscoveryResult> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "test.discover",
            serde_json::json!({}),
        )
        .await;
    }
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        crate::test_runner_helpers::discover_tests_for_workspace(&root)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn test_plan_live_affected(
    changed_files: Vec<String>,
    workspace_root: String,
    discovered_tests: Vec<TestNode>,
) -> DcResult<LiveTestingPlan> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "test.plan_live_affected",
            serde_json::json!({
                "changedFiles": changed_files,
                "discoveredTests": discovered_tests,
            }),
        )
        .await;
    }
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        plan_affected_tests_with_arch(&changed_files, &root, &discovered_tests)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn test_list_runners() -> DcResult<Vec<TestRunnerDescriptor>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "test.list_runners",
            serde_json::json!({}),
        )
        .await;
    }
    tokio::task::spawn_blocking(|| {
        crate::test_runner_helpers::sync_language_pack_test_runners();
        Ok(list_registered_test_runners())
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 027: HTTP / REST / GraphQL Client
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn http_parse_document(source: String) -> DcResult<HttpDocument> {
    Ok(parse_http_document(&source))
}

#[tauri::command]
pub async fn http_execute_request(
    request: HttpRequestBlock,
    options: Option<HttpExecutionOptions>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<HttpResponseData> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let opts = options.unwrap_or_default();
    let response = send_http_request_with_jar(
        &request,
        &opts,
        Some(std::sync::Arc::clone(&state.http_cookie_jar)),
    )
    .await?;

    let dir = app_config_dir();
    let req_clone = request.clone();
    let resp_clone = response.clone();
    let env_name = opts.environment.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        let _ = store.record(&req_clone, &resp_clone, env_name.as_deref(), &[]);
    })
    .await;

    Ok(response)
}

#[tauri::command]
pub async fn http_import_curl(curl_command: String) -> DcResult<HttpRequestBlock> {
    import_curl(&curl_command)
}

#[tauri::command]
pub async fn http_generate_snippet(
    request: HttpRequestBlock,
    language: CodeSnippetLanguage,
) -> DcResult<String> {
    Ok(generate_snippet(&request, language))
}

#[tauri::command]
pub async fn http_load_history() -> DcResult<Vec<HttpHistoryEntry>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        store.load()
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 028-030: Core Productivity, Refactoring, EditorConfig, Profiles & Tasks
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn core_resolve_editorconfig(
    file_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<EditorConfigProps> {
    let path = PathBuf::from(file_path);
    let workspace_root = state.active_workspace_root();
    tokio::task::spawn_blocking(move || {
        resolve_editorconfig_confined(workspace_root.as_deref(), &path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn core_preview_safe_move(
    workspace_root: String,
    old_path: String,
    new_path: String,
) -> DcResult<SafeMovePreview> {
    let root = PathBuf::from(workspace_root);
    let old_p = PathBuf::from(old_path);
    let new_p = PathBuf::from(new_path);
    tokio::task::spawn_blocking(move || preview_safe_move_file(&root, &old_p, &new_p))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_check_safe_delete(
    workspace_root: String,
    target_path: String,
) -> DcResult<SafeDeleteReport> {
    let root = PathBuf::from(workspace_root);
    let target = PathBuf::from(target_path);
    tokio::task::spawn_blocking(move || check_safe_delete(&root, &target))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_list_scratches() -> DcResult<Vec<ScratchFileEntry>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || list_scratches(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_create_scratch(
    name: Option<String>,
    language: String,
    initial_content: String,
) -> DcResult<ScratchFileEntry> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        create_scratch_file(&dir, name.as_deref(), &language, &initial_content)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn core_scan_todos(
    workspace_root: String,
    tags: Option<Vec<String>>,
) -> DcResult<Vec<TodoEntry>> {
    let root = PathBuf::from(workspace_root);
    let tag_list = tags.unwrap_or_default();
    tokio::task::spawn_blocking(move || scan_workspace_todos(&root, &tag_list))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_load_profiles() -> DcResult<ProfileStoreState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_profile_store(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_save_profiles(state: ProfileStoreState) -> DcResult<ProfileStoreState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_profile_store(&dir, state))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_load_tasks(workspace_root: String) -> DcResult<Vec<WorkspaceTask>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || load_workspace_tasks(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_detect_listening_ports() -> DcResult<Vec<ListeningPortInfo>> {
    let mut ports = tokio::task::spawn_blocking(detect_listening_ports)
        .await
        .map_err(join_err)??;
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        ports.extend(conn.forwarded_ports_as_listening());
    }
    Ok(ports)
}

/// Process-level CLI arguments captured when `dev-commander` was launched (e.g. via `dc`).
#[derive(Debug, Default)]
pub struct IdeCliLaunchState {
    pub invocation: Option<ParsedCliInvocation>,
}

impl IdeCliLaunchState {
    pub fn from_env() -> Self {
        let args: Vec<String> = std::env::args()
            .skip(1)
            .filter(|a| !a.starts_with("-psn_"))
            .collect();
        let invocation = if args.is_empty() {
            None
        } else {
            parse_cli_args_strict(&args).ok()
        };
        // The desktop E2E driver names its workspace through the environment (see the harness).
        #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
        let invocation = crate::e2e_harness::workspace_invocation_from_env().or(invocation);
        Self { invocation }
    }
}

#[tauri::command]
pub async fn get_ide_cli_launch_context(
    state: tauri::State<'_, IdeCliLaunchState>,
) -> DcResult<Option<ParsedCliInvocation>> {
    Ok(state.invocation.clone())
}

// ---------------------------------------------------------------------------
// Prompt 031: Advanced Git (Hunk Staging, Scopes, Rebase Plan, PRs)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn git_stage_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    let repo = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&repo)?;
        stage_hunk_patch(&repo, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_suggest_conventional_scopes(changed_paths: Vec<String>) -> DcResult<Vec<String>> {
    Ok(suggest_conventional_scopes(&changed_paths))
}

#[tauri::command]
pub async fn git_list_pull_requests(repo_path: String) -> DcResult<Vec<PullRequestSummary>> {
    let repo = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&repo)?;
        list_pull_requests(&repo)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 032: Extensions & VS Code / WebStorm Importer
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ext_discover_extensions(
    workspace_root: Option<String>,
    profile_id: Option<String>,
    state: tauri::State<'_, crate::commands::BackendState>,
) -> DcResult<Vec<InstalledExtension>> {
    let cfg = app_config_dir();
    let ws_root = workspace_root
        .filter(|w| !w.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root());
    let workspace_trusted = ws_root
        .as_deref()
        .map(crate::trust::is_workspace_trusted)
        .unwrap_or(false);

    tokio::task::spawn_blocking(move || {
        dc_ext::discover_extensions_unified(
            &cfg,
            ws_root.as_deref(),
            profile_id.as_deref(),
            workspace_trusted,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_set_enabled(
    profile_id: String,
    extension_id: String,
    enabled: bool,
    state: tauri::State<'_, crate::commands::BackendState>,
) -> DcResult<ExtensionRegistryState> {
    let cfg = app_config_dir();
    let host = std::sync::Arc::clone(&state.extension_host);
    let editors = std::sync::Arc::clone(&state.editors);
    let active_ws = state.active_workspace_root();
    tokio::task::spawn_blocking(move || {
        let updated = set_extension_enabled(&cfg, &profile_id, &extension_id, enabled)?;
        if !enabled {
            let _ = host.unload_extension(&extension_id);
        }
        let trusted = active_ws
            .as_deref()
            .is_some_and(crate::trust::is_workspace_trusted);
        crate::extension_contributions_sync::sync_all_extension_contributions(
            &cfg,
            active_ws.as_deref(),
            trusted,
            Some(&host),
            Some(&editors),
        );
        Ok(updated)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_import_vscode_theme(
    json_content: String,
    fallback_name: Option<String>,
) -> DcResult<ImportedThemeTokens> {
    import_vscode_theme_json(&json_content, fallback_name.as_deref())
}

#[tauri::command]
pub async fn ext_import_vscode_snippets(
    json_content: String,
    default_language: Option<String>,
) -> DcResult<Vec<ImportedSnippet>> {
    import_vscode_snippets_json(&json_content, default_language.as_deref())
}

#[tauri::command]
pub async fn ext_import_webstorm_templates(
    xml_content: String,
    default_language: Option<String>,
) -> DcResult<Vec<ImportedSnippet>> {
    import_webstorm_live_templates_xml(&xml_content, default_language.as_deref())
}

#[tauri::command]
pub async fn ext_preview_migration(source_dir: String) -> DcResult<Vec<ImportPreviewItem>> {
    let path = PathBuf::from(source_dir);
    tokio::task::spawn_blocking(move || preview_vscode_migration(&path))
        .await
        .map_err(join_err)?
}
