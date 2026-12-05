use crate::commands::BackendState;
use dc_core::{
    CliLaunchAction, DcError, DcErrorCode, DcResult, EditorConfigProps, ListeningPortInfo,
    ParsedCliInvocation, ProfileStoreState, SafeDeleteReport, SafeMovePreview, ScratchFileEntry,
    TodoEntry, WorkspaceTask, check_safe_delete, create_scratch_file, default_config_dir,
    detect_listening_ports, list_scratches, load_profile_store, load_workspace_tasks,
    parse_cli_args, parse_cli_args_strict, preview_safe_move_file, resolve_editorconfig,
    save_profile_store, scan_workspace_todos,
};
use dc_debug::{
    DetectedDebugAdapter, LaunchConfigFile, WorkspaceLaunchConfigs, detect_debug_adapters,
    load_workspace_launch_configs, save_dev_commander_launch_config,
};
use dc_editor_core::{
    BracketColorSpan, Document, LanguageId, PostfixExpansion, SsrMatch,
    compute_bracket_color_spans, expand_postfix, structural_search,
};
use dc_ext::{
    ExtensionRegistryState, ImportPreviewItem, ImportedSnippet, ImportedThemeTokens,
    InstalledExtension, discover_extensions, import_vscode_snippets_json, import_vscode_theme_json,
    import_webstorm_live_templates_xml, load_registry_state, preview_vscode_migration,
    set_extension_enabled,
};
use dc_git::{
    PullRequestSummary, RebasePlanItem, list_pull_requests, stage_hunk_patch,
    suggest_conventional_scopes, validate_rebase_plan,
};
use dc_http::{
    CodeSnippetLanguage, HISTORY_FILE_NAME, HttpDocument, HttpExecutionOptions, HttpHistoryEntry,
    HttpHistoryStore, HttpRequestBlock, HttpResponseData, generate_snippet, import_curl,
    parse_http_document, send_http_request_with_jar,
};
use dc_test::{
    CoverageReport, LiveTestingPlan, TestDiscoveryResult, TestNode, discover_workspace_tests,
    parse_coverage_auto, plan_affected_tests,
};
use std::path::PathBuf;

fn resolve_config_dir(config_dir: Option<String>) -> PathBuf {
    config_dir
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_config_dir)
}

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
    let root = workspace_root
        .filter(|w| !w.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    tokio::task::spawn_blocking(move || Ok(detect_debug_adapters(&root)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn debug_load_launch_configs(workspace_root: String) -> DcResult<WorkspaceLaunchConfigs> {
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
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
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
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_workspace_tests(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn test_parse_coverage(
    content: String,
    path_hint: Option<String>,
) -> DcResult<CoverageReport> {
    tokio::task::spawn_blocking(move || {
        let hint = path_hint.map(PathBuf::from);
        parse_coverage_auto(hint.as_deref(), &content)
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
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        plan_affected_tests(&changed_files, &root, &discovered_tests)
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
    state: tauri::State<'_, BackendState>,
) -> DcResult<HttpResponseData> {
    let opts = options.unwrap_or_default();
    let response = send_http_request_with_jar(
        &request,
        &opts,
        Some(std::sync::Arc::clone(&state.http_cookie_jar)),
    )
    .await?;

    let dir = resolve_config_dir(None);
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
pub async fn http_load_history(config_dir: Option<String>) -> DcResult<Vec<HttpHistoryEntry>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        store.load()
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 021-023 & 028: Super-Editor Wave-2 Operations (SSR, Postfix, Brackets)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn editor_structural_search(
    text: String,
    pattern: String,
    replacement: Option<String>,
) -> DcResult<Vec<SsrMatch>> {
    tokio::task::spawn_blocking(move || {
        Ok(structural_search(&text, &pattern, replacement.as_deref()))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_expand_postfix(
    line_prefix: String,
    language: LanguageId,
) -> DcResult<Option<PostfixExpansion>> {
    Ok(expand_postfix(&line_prefix, language))
}

#[tauri::command]
pub async fn editor_compute_brackets(
    text: String,
    first_line: usize,
    visible_rows: usize,
) -> DcResult<Vec<BracketColorSpan>> {
    tokio::task::spawn_blocking(move || {
        let doc = Document::from_text(&text);
        Ok(compute_bracket_color_spans(&doc, first_line, visible_rows))
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 028-030: Core Productivity, Refactoring, EditorConfig, Profiles & Tasks
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn core_resolve_editorconfig(file_path: String) -> DcResult<EditorConfigProps> {
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || resolve_editorconfig(&path))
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
pub async fn core_list_scratches(config_dir: Option<String>) -> DcResult<Vec<ScratchFileEntry>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || list_scratches(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_create_scratch(
    name: Option<String>,
    language: String,
    initial_content: String,
    config_dir: Option<String>,
) -> DcResult<ScratchFileEntry> {
    let dir = resolve_config_dir(config_dir);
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
pub async fn core_load_profiles(config_dir: Option<String>) -> DcResult<ProfileStoreState> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_profile_store(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_save_profiles(
    state: ProfileStoreState,
    config_dir: Option<String>,
) -> DcResult<ProfileStoreState> {
    let dir = resolve_config_dir(config_dir);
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
    tokio::task::spawn_blocking(detect_listening_ports)
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_parse_cli_args(args: Vec<String>) -> DcResult<CliLaunchAction> {
    Ok(parse_cli_args(&args))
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
        if args.is_empty() {
            return Self { invocation: None };
        }
        let invocation = parse_cli_args_strict(&args).ok();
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
    tokio::task::spawn_blocking(move || stage_hunk_patch(&repo, &patch))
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
    tokio::task::spawn_blocking(move || list_pull_requests(&repo))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn git_validate_rebase_plan(plan: Vec<RebasePlanItem>) -> DcResult<()> {
    validate_rebase_plan(&plan)
}

// ---------------------------------------------------------------------------
// Prompt 032: Extensions & VS Code / WebStorm Importer
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ext_discover_extensions(
    workspace_root: Option<String>,
    profile_id: Option<String>,
    config_dir: Option<String>,
) -> DcResult<Vec<InstalledExtension>> {
    let cfg = resolve_config_dir(config_dir);
    let global_dir = cfg.join("extensions");
    let ws_dir = workspace_root
        .filter(|w| !w.trim().is_empty())
        .map(|w| PathBuf::from(w).join(".dev-commander").join("extensions"));

    tokio::task::spawn_blocking(move || {
        let state = load_registry_state(&cfg)?;
        discover_extensions(
            Some(&global_dir),
            ws_dir.as_deref(),
            &[],
            &state,
            profile_id.as_deref(),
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
    config_dir: Option<String>,
) -> DcResult<ExtensionRegistryState> {
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        set_extension_enabled(&cfg, &profile_id, &extension_id, enabled)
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
