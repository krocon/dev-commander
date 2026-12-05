use crate::ai_commands::{
    ai_code_review_live, ai_generate_docs_live, ai_suggest_terminal_command_live,
};
use crate::commands::BackendState;
use dc_ai::{AiCodeReviewFinding, TerminalAiSuggestion};
use dc_arch::{
    ArchGraphReport, export_graph_to_mermaid, export_graph_to_svg, extract_workspace_graph,
};
use dc_collab::{
    CollabSecurityPolicy, CollabSessionHost, CollabSessionSnapshot, is_file_allowed_for_collab,
};
use dc_core::{
    CopyReferenceOption, DcError, DcErrorCode, DcResult, DependencyVulnerability,
    DiagnosticsBundleReport, DiscoveredBuildTarget, EditorTabsSettings, EnvVarEntry,
    ExternalTerminalCommandSpec, ExternalTerminalProfile, FileTypeOverrides, HistorySnapshot,
    IgnoreFileKind, IgnoreFileStatus, LocalHistoryStore, ProcessResourceSnapshot,
    RecoveryBufferEntry, RecoveryJournal, SecretFinding, WorkspaceTrustState, add_to_ignore_file,
    build_copy_path_references, collect_process_snapshots, default_config_dir,
    detect_external_terminals, discover_build_systems, export_sanitized_diagnostics_bundle,
    inspect_ignore_status, is_path_trusted, load_editor_tabs_settings, load_file_type_overrides,
    load_workspace_trust, parse_dotenv_file, remove_or_unignore, revoke_trust,
    run_dependency_audit, save_editor_tabs_settings, scan_text_for_secrets, set_file_type_override,
    spawn_external_terminal, trust_folder,
};
use dc_debug::{OsProcessInfo, list_attachable_processes};
use dc_devtools::{DevToolsSnapshot, MockCdpServer};
use dc_editor_core::{
    ExtendedEncoding, SvgInspectInfo, SyntaxConversionResult, SyntaxConvertKind, convert_syntax,
    encode_with_loss_check, expand_css_emmet, format_svg, inspect_svg, optimize_svg,
};
use dc_ext::{
    MarketplaceClient, MarketplaceSearchQuery, MarketplaceSearchResult, SandboxHostState,
    SandboxLimits, SandboxedExtensionHost, sample_wasm_extension_package,
};
use dc_git::{CreateGistRequest, CreateGistResult, execute_create_gist};
use dc_http::{
    ApiExplorerTree, generate_http_request_for_endpoint, parse_graphql_schema, parse_openapi_json,
};
use dc_index::{
    FileMetricsSummary, IndexStats, SymbolQueryHit, WorkspaceIndexStore, analyze_workspace_metrics,
};
use dc_k8s::{K8sPodInfo, K8sYamlDryRunDiff, MockK8sCluster, dry_run_yaml_diff};
use dc_lsp::{DetectedWebLspServer, detect_web_language_servers};
use dc_profile::{
    CpuProfileReport, HeapSnapshotDeltaRow, IdeSelfProfileReport, compare_heap_snapshots,
    mock_cpu_profile_report, mock_heap_snapshot_pair, mock_ide_self_profile,
};
use dc_remote::{
    DevContainerConfig, DevContainerStartupPlan, SftpEntry, SshHostConfig, discover_devcontainers,
    mock_sftp_tree, mock_ssh_hosts, plan_devcontainer_startup,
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
// Prompt 034: Tab Actions, Ignore Files, External Terminal, Gist, Put Label
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ignore_inspect_status(
    project_root: String,
    target_path: String,
) -> DcResult<Vec<IgnoreFileStatus>> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    tokio::task::spawn_blocking(move || inspect_ignore_status(&root, &target))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ignore_add_entry(
    project_root: String,
    target_path: String,
    kind: IgnoreFileKind,
    config_dir: Option<String>,
) -> DcResult<IgnoreFileStatus> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || add_to_ignore_file(&root, &target, kind, &cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ignore_remove_or_unignore(
    project_root: String,
    target_path: String,
    kind: IgnoreFileKind,
    config_dir: Option<String>,
) -> DcResult<IgnoreFileStatus> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || remove_or_unignore(&root, &target, kind, &cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_tabs_load_settings(config_dir: Option<String>) -> DcResult<EditorTabsSettings> {
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_editor_tabs_settings(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_tabs_save_settings(
    settings: EditorTabsSettings,
    config_dir: Option<String>,
) -> DcResult<EditorTabsSettings> {
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || save_editor_tabs_settings(&cfg, settings))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_file_type_overrides_load(
    config_dir: Option<String>,
) -> DcResult<FileTypeOverrides> {
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_file_type_overrides(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_file_type_override_set(
    file_path: String,
    language_id: String,
    config_dir: Option<String>,
) -> DcResult<FileTypeOverrides> {
    let cfg = resolve_config_dir(config_dir);
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || set_file_type_override(&cfg, &path, &language_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn copy_path_build_references(
    file_path: String,
    content_root: Option<String>,
    repo_root: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    remote_url: Option<String>,
    git_ref: Option<String>,
) -> DcResult<Vec<CopyReferenceOption>> {
    let path = PathBuf::from(file_path);
    let c_root = content_root.map(PathBuf::from);
    let r_root = repo_root.map(PathBuf::from);
    build_copy_path_references(
        &path,
        c_root.as_deref(),
        r_root.as_deref(),
        line,
        column,
        remote_url.as_deref(),
        git_ref.as_deref(),
    )
}

#[tauri::command]
pub async fn external_terminal_detect() -> DcResult<Vec<ExternalTerminalProfile>> {
    tokio::task::spawn_blocking(|| Ok(detect_external_terminals()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn external_terminal_open(
    directory: String,
    profile_id: Option<String>,
    config_dir: Option<String>,
) -> DcResult<ExternalTerminalCommandSpec> {
    let dir = PathBuf::from(directory);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || spawn_external_terminal(&dir, profile_id.as_deref(), &cfg))
        .await
        .map_err(join_err)?
}

fn percent_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

#[tauri::command]
pub async fn open_file_in_new_window(
    app: tauri::AppHandle,
    file_path: String,
    title: Option<String>,
) -> DcResult<String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "File path must not be empty",
        ));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = format!("editor-tab-{stamp}");
    let encoded = percent_encode_query_value(trimmed);
    let url = tauri::WebviewUrl::App(PathBuf::from(format!("index.html?openFile={encoded}")));
    let window_title = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .map(|t| format!("{t} - Dev Commander"))
        .unwrap_or_else(|| "Dev Commander".to_string());

    tauri::WebviewWindowBuilder::new(&app, &label, url)
        .title(&window_title)
        .inner_size(1160.0, 800.0)
        .min_inner_size(760.0, 520.0)
        .resizable(true)
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to create detached editor window: {err}"),
            )
        })?;

    Ok(label)
}

#[tauri::command]
pub async fn local_history_put_label(
    file_path: String,
    content: String,
    label: String,
    config_dir: Option<String>,
) -> DcResult<HistorySnapshot> {
    let cfg = resolve_config_dir(config_dir);
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(cfg.join("local-history"));
        store.put_label(&path, content.as_bytes(), &label)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_gist_preview(request: CreateGistRequest) -> DcResult<CreateGistResult> {
    tokio::task::spawn_blocking(move || execute_create_gist(&request))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 035 & 036: Recovery, Trust, Secrets, Diagnostics, .env, Build Systems
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn recovery_list_buffers(
    workspace_root: String,
    config_dir: Option<String>,
) -> DcResult<Vec<RecoveryBufferEntry>> {
    let cfg = resolve_config_dir(config_dir);
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.list_recoverable_buffers()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_load_trust(config_dir: Option<String>) -> DcResult<WorkspaceTrustState> {
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_workspace_trust(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn security_trust_folder(
    folder_path: String,
    config_dir: Option<String>,
) -> DcResult<WorkspaceTrustState> {
    let cfg = resolve_config_dir(config_dir);
    let folder = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || trust_folder(&cfg, &folder))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn security_revoke_trust(
    folder_path: String,
    config_dir: Option<String>,
) -> DcResult<WorkspaceTrustState> {
    let cfg = resolve_config_dir(config_dir);
    let folder = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || revoke_trust(&cfg, &folder))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn security_check_path_trusted(
    folder_path: String,
    config_dir: Option<String>,
) -> DcResult<bool> {
    let cfg = resolve_config_dir(config_dir);
    let folder = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || {
        let state = load_workspace_trust(&cfg)?;
        Ok(is_path_trusted(&state, &folder))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_scan_secrets(
    file_path: String,
    text: String,
) -> DcResult<Vec<SecretFinding>> {
    Ok(scan_text_for_secrets(&file_path, &text))
}

#[tauri::command]
pub async fn security_list_vulnerabilities(
    workspace_root: Option<String>,
    config_dir: Option<String>,
) -> DcResult<Vec<DependencyVulnerability>> {
    let Some(ws) = workspace_root.filter(|w| !w.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let root = PathBuf::from(ws);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let trust = load_workspace_trust(&cfg)?;
        let trusted = is_path_trusted(&trust, &root);
        Ok(run_dependency_audit(&root, trusted)?.vulnerabilities)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diagnostics_list_processes() -> DcResult<Vec<ProcessResourceSnapshot>> {
    tokio::task::spawn_blocking(|| Ok(collect_process_snapshots()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diagnostics_export_bundle(
    output_path: String,
    config_dir: Option<String>,
) -> DcResult<DiagnosticsBundleReport> {
    let cfg = resolve_config_dir(config_dir);
    let out = PathBuf::from(output_path);
    tokio::task::spawn_blocking(move || export_sanitized_diagnostics_bundle(&cfg, &out))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn workspace_parse_dotenv(content: String) -> DcResult<Vec<EnvVarEntry>> {
    Ok(parse_dotenv_file(&content))
}

#[tauri::command]
pub async fn workspace_discover_build_systems(
    workspace_root: String,
) -> DcResult<Vec<DiscoveredBuildTarget>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_build_systems(&root))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 036 & 037: Background Indexer, Metrics, Semantic, Syntax Convert
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn index_workspace_summary(
    workspace_root: String,
    config_dir: Option<String>,
) -> DcResult<IndexStats> {
    let root = PathBuf::from(workspace_root);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let db_path = WorkspaceIndexStore::default_cache_db_path(&cfg, &root);
        let mut store = WorkspaceIndexStore::open(&db_path)?;
        store.index_workspace(&root, None)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_search_symbols(
    workspace_root: String,
    query: String,
    limit: usize,
    config_dir: Option<String>,
) -> DcResult<Vec<SymbolQueryHit>> {
    let root = PathBuf::from(workspace_root);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let db_path = WorkspaceIndexStore::default_cache_db_path(&cfg, &root);
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.search_symbols(&query, limit)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn analysis_workspace_metrics(
    workspace_root: String,
) -> DcResult<Vec<FileMetricsSummary>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || analyze_workspace_metrics(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_check_encoding_loss(
    text: String,
    encoding: ExtendedEncoding,
) -> DcResult<usize> {
    let res = encode_with_loss_check(&text, encoding);
    Ok(res.lossy_issues.len())
}

#[tauri::command]
pub async fn editor_convert_syntax(
    code: String,
    kind: SyntaxConvertKind,
) -> DcResult<Option<SyntaxConversionResult>> {
    Ok(convert_syntax(&code, kind))
}

#[tauri::command]
pub async fn editor_expand_css_emmet(abbreviation: String) -> DcResult<Option<String>> {
    Ok(expand_css_emmet(&abbreviation))
}

#[tauri::command]
pub async fn editor_inspect_svg(svg: String) -> DcResult<SvgInspectInfo> {
    Ok(inspect_svg(&svg))
}

#[tauri::command]
pub async fn editor_transform_svg(svg: String, optimize: bool) -> DcResult<String> {
    Ok(if optimize {
        optimize_svg(&svg)
    } else {
        format_svg(&svg)
    })
}

#[tauri::command]
pub async fn lsp_detect_web_servers(
    workspace_root: String,
    workspace_trusted: bool,
) -> DcResult<Vec<DetectedWebLspServer>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || Ok(detect_web_language_servers(&root, workspace_trusted)))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 038: AI Agent, Code Review, Doc Gen & Terminal AI Agent
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_code_review(
    diff_or_code: String,
    file_path: String,
    workspace_root: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    ai_code_review_live(
        workspace_root.unwrap_or_else(|| ".".to_string()),
        "activeFile".to_string(),
        Some(file_path),
        Some(diff_or_code),
        provider_id,
        model,
        None,
        state,
    )
    .await
}

#[tauri::command]
pub async fn ai_generate_docs(
    code: String,
    language: String,
    symbol_name: String,
    provider_id: Option<String>,
    model: Option<String>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    ai_generate_docs_live(
        code,
        language,
        symbol_name,
        provider_id,
        model,
        workspace_root,
        None,
        state,
    )
    .await
}

#[tauri::command]
pub async fn ai_suggest_terminal_command(
    goal: String,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<TerminalAiSuggestion> {
    ai_suggest_terminal_command_live(goal, shell, os, cwd, provider_id, model, None, state).await
}

// ---------------------------------------------------------------------------
// Prompt 039: Browser DevTools (CDP) & OpenAPI/GraphQL API Explorer
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn devtools_mock_snapshot() -> DcResult<DevToolsSnapshot> {
    let mut server = MockCdpServer::new("http://127.0.0.1:1460");
    let mut session = dc_devtools::CdpSessionState::new();
    server.populate_session(&mut session)?;
    Ok(session.snapshot())
}

#[tauri::command]
pub async fn http_parse_api_spec(spec: String, is_graphql: bool) -> DcResult<ApiExplorerTree> {
    if is_graphql {
        parse_graphql_schema(&spec)
    } else {
        parse_openapi_json(&spec)
    }
}

#[tauri::command]
pub async fn http_generate_endpoint_request(
    endpoint: dc_http::ApiEndpointNode,
    base_url_var: String,
) -> DcResult<String> {
    Ok(generate_http_request_for_endpoint(&endpoint, &base_url_var))
}

// ---------------------------------------------------------------------------
// Prompt 040: Advanced Debug & Performance Profiler
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn debug_list_attachable_processes() -> DcResult<Vec<OsProcessInfo>> {
    tokio::task::spawn_blocking(|| Ok(list_attachable_processes()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn profile_mock_cpu() -> DcResult<CpuProfileReport> {
    Ok(mock_cpu_profile_report())
}

#[tauri::command]
pub async fn profile_mock_heap_delta() -> DcResult<Vec<HeapSnapshotDeltaRow>> {
    let (before, after) = mock_heap_snapshot_pair();
    Ok(compare_heap_snapshots(&before, &after))
}

#[tauri::command]
pub async fn profile_ide_self() -> DcResult<IdeSelfProfileReport> {
    Ok(mock_ide_self_profile())
}

// ---------------------------------------------------------------------------
// Prompt 041: Marketplace & Sandboxed Extension Host
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn marketplace_search(
    query: MarketplaceSearchQuery,
) -> DcResult<MarketplaceSearchResult> {
    let client = MarketplaceClient::new_offline_mock();
    Ok(client.search(&query))
}

#[tauri::command]
pub async fn marketplace_run_sample_sandbox(workspace_root: String) -> DcResult<SandboxHostState> {
    let pkg = sample_wasm_extension_package();
    let limits = SandboxLimits {
        max_fuel: 1_000,
        max_memory_bytes: 1024 * 1024,
        workspace_root: PathBuf::from(workspace_root),
        allowed_network_hosts: Vec::new(),
        allowed_processes: Vec::new(),
    };
    let host = SandboxedExtensionHost::new(limits);
    host.execute(&pkg)
        .map_err(|err| DcError::new(DcErrorCode::PermissionDenied, format!("{err:?}")))
}

// ---------------------------------------------------------------------------
// Prompt 042: Remote SSH/DevContainers & Kubernetes Explorer
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn remote_list_ssh_hosts() -> DcResult<Vec<SshHostConfig>> {
    Ok(mock_ssh_hosts())
}

#[tauri::command]
pub async fn remote_list_sftp_dir(path: String) -> DcResult<Vec<SftpEntry>> {
    Ok(mock_sftp_tree(&path))
}

#[tauri::command]
pub async fn remote_discover_devcontainers(
    workspace_root: String,
) -> DcResult<Vec<DevContainerConfig>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_devcontainers(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn remote_plan_devcontainer(
    config: DevContainerConfig,
    workspace_trusted: bool,
) -> DcResult<DevContainerStartupPlan> {
    Ok(plan_devcontainer_startup(&config, workspace_trusted))
}

#[tauri::command]
pub async fn k8s_list_mock_pods(namespace: String) -> DcResult<Vec<K8sPodInfo>> {
    let cluster = MockK8sCluster::new();
    Ok(cluster.list_pods(Some(&namespace)))
}

#[tauri::command]
pub async fn k8s_dry_run_yaml_diff(
    original_yaml: String,
    modified_yaml: String,
) -> DcResult<K8sYamlDryRunDiff> {
    Ok(dry_run_yaml_diff(&original_yaml, &modified_yaml))
}

// ---------------------------------------------------------------------------
// Prompt 043: Architecture & Dependency Graph
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn arch_extract_workspace_graph(workspace_root: String) -> DcResult<ArchGraphReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || extract_workspace_graph(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_export_graph(report: ArchGraphReport, format: String) -> DcResult<String> {
    Ok(if format.eq_ignore_ascii_case("svg") {
        export_graph_to_svg(&report)
    } else {
        export_graph_to_mermaid(&report)
    })
}

// ---------------------------------------------------------------------------
// Prompt 044: Real-Time Collaboration / Live Share
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_check_file_allowed(
    rel_path: String,
    extra_patterns: Vec<String>,
) -> DcResult<bool> {
    Ok(is_file_allowed_for_collab(&rel_path, &extra_patterns))
}

#[tauri::command]
pub async fn collab_start_demo_session(host_name: String) -> DcResult<CollabSessionSnapshot> {
    let host = CollabSessionHost::new(host_name, CollabSecurityPolicy::default());
    Ok(host.snapshot())
}
