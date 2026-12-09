use crate::commands::BackendState;
use crate::trust::require_trusted_workspace;
use dc_arch::{
    ArchBoundaryRule, ArchBoundaryViolation, ArchGraphReport, ImpactAnalysisReport,
    compute_impact_analysis, extract_external_lockfile_graph, extract_file_import_graph,
    extract_type_component_graph, extract_workspace_graph, load_arch_rules, validate_boundaries,
};
use dc_core::{
    BackupGenerationEntry, DcError, DcErrorCode, DcResult, DependencyAuditReport, EnvProfile,
    LogEntry, LogLevel, RecoveryJournal, SafeMovePreview, ScratchFileEntry, SecretFinding,
    apply_safe_move_file, delete_scratch_file, discover_env_files, read_log_entries,
    read_scratch_file, run_dependency_audit, save_scratch_file, scan_text_for_secrets,
};
use dc_editor_core::{SsrMatch, structural_search};
use dc_index::{
    BackgroundIndexerHandle, CodeCloneGroup, DeadCodeIssue, FullTextQueryHit, IndexProgressEvent,
    IndexStats, WorkspaceIndexStore, collect_workspace_text_files, detect_code_clones,
    detect_dead_code, start_background_indexer_with_embeddings,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;

/// Runtime registry owning live background workspace indexers + file watchers per workspace root.
#[derive(Default)]
pub struct IndexRuntimeRegistry {
    handles: Mutex<HashMap<String, BackgroundIndexerHandle>>,
}

impl IndexRuntimeRegistry {
    pub fn replace(&self, key: String, handle: BackgroundIndexerHandle) {
        if let Ok(mut guard) = self.handles.lock()
            && let Some(prev) = guard.insert(key, handle)
        {
            prev.cancel();
        }
    }

    pub fn cancel(&self, key: &str) -> bool {
        if let Ok(mut guard) = self.handles.lock()
            && let Some(prev) = guard.remove(key)
        {
            prev.cancel();
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchRulesCheckResult {
    pub rules: Vec<ArchBoundaryRule>,
    pub violations: Vec<ArchBoundaryViolation>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSsrMatch {
    pub file_path: String,
    pub match_item: SsrMatch,
}

use crate::commands::app_config_dir;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn normalize_ws_key(workspace_root: &str) -> String {
    workspace_root
        .trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

fn extract_graph_for_level(root: &std::path::Path, level: &str) -> DcResult<ArchGraphReport> {
    match level.trim().to_ascii_lowercase().as_str() {
        "file" | "files" | "file-imports" | "fileimports" | "fileimportsgraph" => {
            extract_file_import_graph(root)
        }
        "type" | "types" | "type-di" | "typedi" | "typecomponent" | "component" => {
            let files = collect_workspace_text_files(root)?;
            Ok(extract_type_component_graph(&files))
        }
        "external" | "lockfile" | "lockfiles" | "deps" => extract_external_lockfile_graph(root),
        _ => extract_workspace_graph(root),
    }
}

// ---------------------------------------------------------------------------
// Background Indexer & Code Analysis (Prompt 056)
// ---------------------------------------------------------------------------

/// Single authoritative SQLite index database path shared by Background Indexer,
/// AI Chat, Agent Loop, Session Hub, and IDE MCP Server.
pub(crate) fn workspace_index_db_path(
    config_dir: &std::path::Path,
    workspace_root: &std::path::Path,
) -> PathBuf {
    let canonical =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    WorkspaceIndexStore::default_cache_db_path(config_dir, &canonical)
}

#[tauri::command]
pub async fn index_start_background(
    workspace_root: String,
    on_progress: Channel<IndexProgressEvent>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    let key = normalize_ws_key(&workspace_root);
    if key.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace root must not be empty",
        ));
    }
    let root = PathBuf::from(&workspace_root);
    let cfg = app_config_dir();
    let root_setup = root.clone();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (db_path, embed_cfg, embed_api_key) = tokio::task::spawn_blocking(move || {
        let trusted = crate::trust::is_workspace_trusted(&root_setup);
        let db = workspace_index_db_path(&cfg, &root_setup);
        let (eff_cfg, api_key) = crate::context_commands::load_effective_embedding_runtime_sync(
            &cfg,
            trusted,
            secret_store.as_ref(),
        );
        let active_cfg =
            (eff_cfg.provider != dc_index::EmbeddingProviderKind::Disabled).then_some(eff_cfg);
        (db, active_cfg, api_key)
    })
    .await
    .map_err(join_err)?;

    let handle = start_background_indexer_with_embeddings(
        root,
        db_path,
        true,
        embed_cfg,
        embed_api_key,
        Arc::new(move |event| {
            let _ = on_progress.send(event);
        }),
    )?;
    state.index_registry.replace(key.clone(), handle);
    Ok(key)
}

#[tauri::command]
pub async fn index_cancel_background(
    workspace_root: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    let key = normalize_ws_key(&workspace_root);
    Ok(state.index_registry.cancel(&key))
}

#[tauri::command]
pub async fn index_invalidate_caches(workspace_root: String) -> DcResult<IndexStats> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let db_path = workspace_index_db_path(&cfg, &root);
        let mut store = WorkspaceIndexStore::open(&db_path)?;
        store.invalidate_caches()?;
        store.stats()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_stats(workspace_root: String) -> DcResult<IndexStats> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let db_path = workspace_index_db_path(&cfg, &root);
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.stats()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_search_fulltext(
    workspace_root: String,
    query: String,
    limit: usize,
) -> DcResult<Vec<FullTextQueryHit>> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let db_path = workspace_index_db_path(&cfg, &root);
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.search_fulltext(&query, limit)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn analysis_code_clones(
    workspace_root: String,
    min_tokens: Option<usize>,
) -> DcResult<Vec<CodeCloneGroup>> {
    let root = PathBuf::from(workspace_root);
    let min_toks = min_tokens.unwrap_or(25);
    tokio::task::spawn_blocking(move || {
        let files = collect_workspace_text_files(&root)?;
        Ok(detect_code_clones(&files, min_toks))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn analysis_dead_code(workspace_root: String) -> DcResult<Vec<DeadCodeIssue>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let files = collect_workspace_text_files(&root)?;
        let pkg_json = std::fs::read_to_string(root.join("package.json")).ok();
        Ok(detect_dead_code(&files, pkg_json.as_deref()))
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Real Security, Dependency Audit, Logs, Recovery & Env Files (Prompt 056)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn security_run_dependency_audit(
    workspace_root: String,
) -> DcResult<DependencyAuditReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        run_dependency_audit(&root, true)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_scan_workspace_secrets(
    workspace_root: String,
) -> DcResult<Vec<SecretFinding>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let files = collect_workspace_text_files(&root)?;
        let mut findings = Vec::new();
        for (rel_path, content) in files {
            findings.extend(scan_text_for_secrets(&rel_path, &content));
            if findings.len() >= 500 {
                findings.truncate(500);
                break;
            }
        }
        Ok(findings)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_list_logs(
    level: Option<LogLevel>,
    subsystem: Option<String>,
    text: Option<String>,
    limit: Option<usize>,
) -> DcResult<Vec<LogEntry>> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        read_log_entries(
            &cfg,
            level,
            subsystem.as_deref(),
            text.as_deref(),
            Some(limit.unwrap_or(500)),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn recovery_discard(
    workspace_root: String,
    buffer_id: Option<String>,
) -> DcResult<usize> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.discard_recovery(buffer_id.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn recovery_list_backups(workspace_root: String) -> DcResult<Vec<BackupGenerationEntry>> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.list_config_backups()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn recovery_create_backup(
    workspace_root: String,
    label: String,
    max_generations: Option<usize>,
) -> DcResult<BackupGenerationEntry> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.create_config_backup(&label, max_generations.unwrap_or(10))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn recovery_restore_backup(
    workspace_root: String,
    backup_id: String,
) -> DcResult<BackupGenerationEntry> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.restore_config_backup(&backup_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn workspace_discover_env_files(workspace_root: String) -> DcResult<Vec<EnvProfile>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_env_files(&root))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Architecture Graph Commands (Prompt 056)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn arch_file_import_graph(workspace_root: String) -> DcResult<ArchGraphReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || extract_file_import_graph(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_type_di_graph(workspace_root: String) -> DcResult<ArchGraphReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let files = collect_workspace_text_files(&root)?;
        Ok(extract_type_component_graph(&files))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_lockfile_graph(workspace_root: String) -> DcResult<ArchGraphReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || extract_external_lockfile_graph(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_impact_analysis(
    workspace_root: String,
    level: String,
    node_id: String,
) -> DcResult<ImpactAnalysisReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let report = extract_graph_for_level(&root, &level)?;
        Ok(compute_impact_analysis(
            &node_id,
            &report.nodes,
            &report.edges,
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_check_rules(
    workspace_root: String,
    level: Option<String>,
) -> DcResult<ArchRulesCheckResult> {
    let root = PathBuf::from(workspace_root);
    let level_name = level.unwrap_or_else(|| "workspace".to_string());
    tokio::task::spawn_blocking(move || {
        let rules = load_arch_rules(&root)?;
        let report = extract_graph_for_level(&root, &level_name)?;
        let violations = validate_boundaries(&report.nodes, &report.edges, &rules);
        Ok(ArchRulesCheckResult { rules, violations })
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Productivity Commands (Scratch CRUD, Safe Move Apply, Workspace SSR)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn core_read_scratch(name: String) -> DcResult<String> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || read_scratch_file(&cfg, &name))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_save_scratch(name: String, content: String) -> DcResult<ScratchFileEntry> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || save_scratch_file(&cfg, &name, &content))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_delete_scratch(name: String) -> DcResult<()> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || delete_scratch_file(&cfg, &name))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn core_apply_safe_move(
    workspace_root: String,
    old_path: String,
    new_path: String,
) -> DcResult<SafeMovePreview> {
    let root = PathBuf::from(workspace_root);
    let old_p = PathBuf::from(old_path);
    let new_p = PathBuf::from(new_path);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        apply_safe_move_file(&root, &old_p, &new_p, &cfg)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn core_workspace_structural_search(
    workspace_root: String,
    pattern: String,
    replacement: Option<String>,
    max_matches: Option<usize>,
) -> DcResult<Vec<WorkspaceSsrMatch>> {
    let root = PathBuf::from(workspace_root);
    let limit = max_matches.unwrap_or(200);
    tokio::task::spawn_blocking(move || {
        let files = collect_workspace_text_files(&root)?;
        let mut results = Vec::new();
        for (rel_path, content) in files {
            for item in structural_search(&content, &pattern, replacement.as_deref()) {
                results.push(WorkspaceSsrMatch {
                    file_path: rel_path.clone(),
                    match_item: item,
                });
                if results.len() >= limit {
                    return Ok(results);
                }
            }
        }
        Ok(results)
    })
    .await
    .map_err(join_err)?
}
