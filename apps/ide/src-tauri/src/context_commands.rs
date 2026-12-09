//! Thin async Tauri 2 IPC commands for Prompt 016 (Context Engine):
//! - Real `@`-Mention resolution & fuzzy candidate listing (`ai_resolve_mention`, `ai_list_mention_candidates`)
//! - Multi-format Rule Engine + user-wide rules (`ai_resolve_effective_rules`, `ai_load_user_rules`, `ai_save_user_rules`)
//! - Semantic Index, Embeddings & Hybrid Retrieval (`index_semantic_status`, `index_load_embedding_config`,
//!   `index_save_embedding_config`, `index_rebuild_semantic`, `index_hybrid_search`)
//! - Persistent Chat History (`ai_chat_list_sessions`, `ai_chat_load_session`, `ai_chat_save_session`,
//!   `ai_chat_delete_session`, `ai_chat_search_sessions`)
//! - Project Memory in `.dc/memory/` (`ai_memory_list`, `ai_memory_save`, `ai_memory_delete`)

use crate::commands::{BackendState, app_config_dir};
use crate::indexer_arch_commands::workspace_index_db_path;
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_ai::{
    ActiveSelectionSnapshot, AiIgnoreRules, ChatHistoryStore, ChatSearchHit, ContextItem,
    MentionCandidate, MentionHostSnapshot, MentionKind, OpenTabSnapshot, PersistedChatSession,
    PersistedChatSessionSummary, ProblemSnapshot, ProjectMemoryNote, ResolveMentionRequest,
    ResolvedRulesReport, SaveProjectMemoryRequest, SecretStore, TerminalOutputSnapshot,
    TestFailureSnapshot, UserRuleEntry, delete_project_memory, list_mention_candidates,
    list_project_memories, load_user_rules, resolve_effective_rules, resolve_mention,
    save_project_memory, save_user_rules,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::{
    EmbeddingConfig, EmbeddingProviderKind, HybridSearchOptions, HybridSearchResult,
    IndexProgressEvent, SemanticIndexStatus, WorkspaceIndexStore, embed_pending_chunks_async,
    hybrid_search_async, load_embedding_config, save_embedding_config,
};
use std::path::{Path, PathBuf};
use tauri::State;
use tauri::ipc::Channel;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn resolve_ws_root(explicit: Option<&str>, state: &BackendState) -> Option<PathBuf> {
    explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
}

fn collect_open_tab_snapshots(state: &BackendState) -> Vec<OpenTabSnapshot> {
    let order = state
        .editor_order
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let titles = state
        .editor_titles
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let mut tabs = Vec::new();
    for id in order {
        let Some(handle) = state.editors.get(&id) else {
            continue;
        };
        let Ok(session) = handle.lock() else {
            continue;
        };
        let path = session
            .document()
            .path()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| id.clone());
        let title = titles.get(&id).cloned().unwrap_or_else(|| {
            Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&id)
                .to_string()
        });
        let content = if session.large_file_profile().disable_full_text_sync {
            String::new()
        } else {
            session.text()
        };
        tabs.push(OpenTabSnapshot {
            path,
            title,
            dirty: session.is_dirty(),
            content,
        });
    }
    tabs
}

fn collect_active_selection_snapshot(state: &BackendState) -> Option<ActiveSelectionSnapshot> {
    let active_id = state
        .editor_order
        .lock()
        .ok()
        .and_then(|g| g.last().cloned())?;
    let handle = state.editors.get(&active_id)?;
    let session = handle.lock().ok()?;
    let selected = session.get_selected_texts().join("\n");
    if selected.trim().is_empty() {
        return None;
    }
    let caret = session.primary_caret();
    let (start_line, end_line) = if caret.anchor.line <= caret.head.line {
        (caret.anchor.line + 1, caret.head.line + 1)
    } else {
        (caret.head.line + 1, caret.anchor.line + 1)
    };
    Some(ActiveSelectionSnapshot {
        path: session
            .document()
            .path()
            .map(|p| p.to_string_lossy().into_owned()),
        start_line: u32::try_from(start_line).unwrap_or(u32::MAX),
        end_line: u32::try_from(end_line).unwrap_or(u32::MAX),
        text: selected,
    })
}

fn collect_problem_snapshots(state: &BackendState) -> Vec<ProblemSnapshot> {
    state
        .lsp
        .all_diagnostics()
        .into_iter()
        .map(|d| {
            let path = dc_lsp::file_uri_to_path(&d.uri)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| d.uri.clone());
            ProblemSnapshot {
                path,
                line: d.range.start.line,
                column: d.range.start.column,
                severity: format!("{:?}", d.severity).to_ascii_lowercase(),
                source: d.source,
                message: d.message,
            }
        })
        .collect()
}

fn collect_terminal_snapshot(
    state: &BackendState,
    requested_session_id: Option<&str>,
) -> Option<TerminalOutputSnapshot> {
    let target_sid = requested_session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            state
                .last_terminal_session_id
                .lock()
                .ok()
                .and_then(|g| g.clone())
        })?;
    let guard = state.recent_terminal_output.lock().ok()?;
    let (cwd, lines) = guard.get(&target_sid)?;
    Some(TerminalOutputSnapshot {
        session_id: target_sid,
        cwd: cwd.clone(),
        lines: lines.iter().cloned().collect(),
    })
}

fn collect_test_failure_snapshots(state: &BackendState) -> Vec<TestFailureSnapshot> {
    state
        .test_registry
        .last_failures_snapshot()
        .into_iter()
        .map(|tc| {
            let (msg, stack) = match tc.failure {
                Some(f) => {
                    let st = if f.stack_frames.is_empty() {
                        None
                    } else {
                        Some(
                            f.stack_frames
                                .iter()
                                .map(|sf| {
                                    let fn_part = sf
                                        .function_name
                                        .as_deref()
                                        .map(|n| format!("{n} "))
                                        .unwrap_or_default();
                                    let line_part =
                                        sf.line.map(|l| format!(":{l}")).unwrap_or_default();
                                    format!("  at {fn_part}({}{line_part})", sf.file_path)
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    };
                    (f.message, st)
                }
                None => (
                    tc.stderr
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Test failed".to_string()),
                    None,
                ),
            };
            TestFailureSnapshot {
                suite: tc.test_id,
                test_name: tc.full_name,
                file_path: tc.file_path,
                line: tc.line,
                message: msg,
                stack,
            }
        })
        .collect()
}

pub(crate) fn resolve_embedding_api_key_from_store(
    config: &EmbeddingConfig,
    secret_store: &dyn SecretStore,
) -> Option<String> {
    if config.provider.is_cloud() && !config.cloud_embeddings_consent {
        return None;
    }
    let env_name = match config.provider {
        EmbeddingProviderKind::OpenAi => "OPENAI_API_KEY",
        EmbeddingProviderKind::Gemini => "GEMINI_API_KEY",
        EmbeddingProviderKind::Ollama | EmbeddingProviderKind::Disabled => return None,
    };
    if let Ok(val) = std::env::var(env_name)
        && !val.trim().is_empty()
    {
        return Some(val);
    }
    let provider_id = match config.provider {
        EmbeddingProviderKind::OpenAi => "openai-gpt",
        EmbeddingProviderKind::Gemini => "google-gemini",
        _ => return None,
    };
    secret_store
        .get_secret(provider_id)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
}

/// Loads the effective `(EmbeddingConfig, Option<api_key>)` synchronously (call inside `spawn_blocking`).
///
/// Security guarantee:
/// - In Restricted Mode (`!trusted`), forces `EmbeddingProviderKind::Disabled` and `None` API key
///   so ZERO outbound network embedding requests (neither Cloud nor Ollama) ever fire.
/// - Cloud embeddings require `cloud_embeddings_consent == true`; otherwise downgraded to `Disabled`.
pub(crate) fn load_effective_embedding_runtime_sync(
    cfg_dir: &Path,
    trusted: bool,
    secret_store: &dyn SecretStore,
) -> (EmbeddingConfig, Option<String>) {
    let mut embed = load_embedding_config(cfg_dir).unwrap_or_default();
    if !trusted || (embed.provider.is_cloud() && !embed.cloud_embeddings_consent) {
        embed.provider = EmbeddingProviderKind::Disabled;
        return (embed, None);
    }
    let api_key = resolve_embedding_api_key_from_store(&embed, secret_store);
    (embed, api_key)
}

// ---------------------------------------------------------------------------
// A. @-Mentions (Real Rust Resolution & Fuzzy Candidates)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_resolve_mention(
    workspace_root: Option<String>,
    request: ResolveMentionRequest,
    state: State<'_, BackendState>,
) -> DcResult<ContextItem> {
    let kind = request
        .kind
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Mention kind must be specified"))?;
    if kind.requires_trusted_workspace() {
        require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    }

    let ws_root = resolve_ws_root(workspace_root.as_deref(), &state);
    let cfg = app_config_dir();
    let index_db = ws_root
        .as_deref()
        .map(|ws| workspace_index_db_path(&cfg, ws));

    let mut snapshot = MentionHostSnapshot {
        open_tabs: collect_open_tab_snapshots(&state),
        active_selection: collect_active_selection_snapshot(&state),
        problems: collect_problem_snapshots(&state),
        terminal_output: collect_terminal_snapshot(&state, request.target.as_deref()),
        test_failures: collect_test_failure_snapshots(&state),
        mcp_resource_content: None,
    };

    if kind == MentionKind::McpResource {
        let raw_target = request
            .target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "@mcp requires target '<serverId>::<uri>'",
                )
            })?;
        let (server_id, uri) = raw_target.split_once("::").ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "@mcp target must be formatted as '<serverId>::<uri>'",
            )
        })?;
        let res = state
            .ai_registry
            .mcp_manager
            .read_resource(server_id.trim(), uri.trim())
            .await?;
        snapshot.mcp_resource_content = Some((res.server_id, res.uri, res.text));
    }

    if kind == MentionKind::Url {
        return resolve_mention(ws_root.as_deref(), index_db.as_deref(), &request, &snapshot).await;
    }

    let ws_owned = ws_root;
    let db_owned = index_db;
    let req_owned = request;
    tokio::task::spawn_blocking(move || {
        tokio::runtime::Handle::current().block_on(resolve_mention(
            ws_owned.as_deref(),
            db_owned.as_deref(),
            &req_owned,
            &snapshot,
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_list_mention_candidates(
    workspace_root: Option<String>,
    kind: MentionKind,
    query: String,
    limit: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<MentionCandidate>> {
    let ws_root = resolve_ws_root(workspace_root.as_deref(), &state);
    let cap = limit.unwrap_or(20).clamp(1, 50);

    if kind == MentionKind::McpResource {
        // Security: Never query or enumerate external MCP resources in Restricted Mode.
        let trusted = ws_root.as_deref().is_some_and(is_workspace_trusted);
        if !trusted {
            return Ok(Vec::new());
        }
        let statuses = state.ai_registry.mcp_manager.list_all_statuses().await;
        let q_lower = query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for st in statuses {
            if let Ok(resources) = state
                .ai_registry
                .mcp_manager
                .list_resources(&st.server_id)
                .await
            {
                for r in resources {
                    if !q_lower.is_empty()
                        && !r.name.to_ascii_lowercase().contains(&q_lower)
                        && !r.uri.to_ascii_lowercase().contains(&q_lower)
                    {
                        continue;
                    }
                    out.push(MentionCandidate {
                        kind: MentionKind::McpResource,
                        target: format!("{}::{}", r.server_id, r.uri),
                        label: format!("@mcp:{}", r.name),
                        detail: format!("{} ({})", r.uri, r.server_id),
                    });
                    if out.len() >= cap {
                        return Ok(out);
                    }
                }
            }
        }
        return Ok(out);
    }

    let cfg = app_config_dir();
    let index_db = ws_root
        .as_deref()
        .map(|ws| workspace_index_db_path(&cfg, ws));
    let open_tabs = collect_open_tab_snapshots(&state);
    let trusted = ws_root.as_deref().is_some_and(is_workspace_trusted);

    tokio::task::spawn_blocking(move || {
        list_mention_candidates(
            ws_root.as_deref(),
            index_db.as_deref(),
            kind,
            &query,
            &open_tabs,
            trusted,
            cap,
        )
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// B. Multi-Format Rule Engine & User-Wide Rules
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_resolve_effective_rules(
    workspace_root: Option<String>,
    referenced_paths: Vec<String>,
    state: State<'_, BackendState>,
) -> DcResult<ResolvedRulesReport> {
    let ws_root = resolve_ws_root(workspace_root.as_deref(), &state);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let user_rules = load_user_rules(&cfg).unwrap_or_default();
        resolve_effective_rules(ws_root.as_deref(), &referenced_paths, &user_rules)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_load_user_rules() -> DcResult<Vec<UserRuleEntry>> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || load_user_rules(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_save_user_rules(rules: Vec<UserRuleEntry>) -> DcResult<Vec<UserRuleEntry>> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || save_user_rules(&cfg, &rules))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// C. Semantic Index, Embeddings & Hybrid Retrieval (`codebase_search`)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn index_semantic_status(workspace_root: String) -> DcResult<SemanticIndexStatus> {
    let root = PathBuf::from(&workspace_root);
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let embed_cfg = load_embedding_config(&cfg_dir).unwrap_or_default();
        let db_path = workspace_index_db_path(&cfg_dir, &root);
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.semantic_status(&embed_cfg, None)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_load_embedding_config() -> DcResult<EmbeddingConfig> {
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_embedding_config(&cfg_dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn index_save_embedding_config(config: EmbeddingConfig) -> DcResult<EmbeddingConfig> {
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_embedding_config(&cfg_dir, &config))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn index_rebuild_semantic(
    workspace_root: String,
    on_progress: Channel<IndexProgressEvent>,
    state: State<'_, BackendState>,
) -> DcResult<SemanticIndexStatus> {
    let root = PathBuf::from(&workspace_root);
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            &root,
        ));
    }
    let cfg_dir = app_config_dir();
    let cfg_read = cfg_dir.clone();
    let root_for_setup = root.clone();
    let secret_store = std::sync::Arc::clone(&state.ai_registry.secret_store);
    let (raw_embed_cfg, effective_embed_cfg, embed_api_key, db_path, trusted) =
        tokio::task::spawn_blocking(move || -> DcResult<_> {
            let trusted = is_workspace_trusted(&root_for_setup);
            let raw = load_embedding_config(&cfg_read)?;
            let (eff, key) =
                load_effective_embedding_runtime_sync(&cfg_read, trusted, secret_store.as_ref());
            let db = workspace_index_db_path(&cfg_read, &root_for_setup);
            Ok((raw, eff, key, db, trusted))
        })
        .await
        .map_err(join_err)??;

    // Cloud embeddings require explicit consent and a trusted workspace; in Restricted Mode
    // ALL network embeddings (both Cloud and Ollama) fall back to pure local FTS5 indexing.
    if raw_embed_cfg.provider.is_cloud() && !trusted {
        require_trusted_workspace(&root)?;
    }

    let db_for_idx = db_path.clone();
    let root_for_idx = root.clone();
    let progress_cb = on_progress.clone();
    tokio::task::spawn_blocking(move || -> DcResult<()> {
        let mut store = WorkspaceIndexStore::open(&db_for_idx)?;
        store.invalidate_caches()?;
        let cb = |ev: IndexProgressEvent| {
            let _ = progress_cb.send(ev);
        };
        store.index_workspace(&root_for_idx, Some(&cb))?;
        Ok(())
    })
    .await
    .map_err(join_err)??;

    let mut embed_error: Option<String> =
        if !trusted && raw_embed_cfg.provider != EmbeddingProviderKind::Disabled {
            Some(
            "Restricted Mode: outbound network embeddings disabled; using local FTS5-only index."
                .to_string(),
        )
        } else {
            None
        };
    if effective_embed_cfg.provider != EmbeddingProviderKind::Disabled {
        match embed_pending_chunks_async(
            &db_path,
            &effective_embed_cfg,
            embed_api_key.as_deref(),
            None,
        )
        .await
        {
            Ok((embedded_new, _)) => {
                let _ = on_progress.send(IndexProgressEvent {
                    phase: "embedding".to_string(),
                    processed_files: u64::try_from(embedded_new).unwrap_or(u64::MAX),
                    total_files: u64::try_from(embedded_new).unwrap_or(u64::MAX),
                    current_file: Some(effective_embed_cfg.model.clone()),
                    elapsed_ms: 0,
                });
            }
            Err(err) => {
                embed_error = Some(err.message);
            }
        }
    }

    tokio::task::spawn_blocking(move || {
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.semantic_status(&effective_embed_cfg, embed_error.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_hybrid_search(
    workspace_root: String,
    query: String,
    limit: Option<usize>,
    path_prefix: Option<String>,
    context_files: Option<Vec<String>>,
    state: State<'_, BackendState>,
) -> DcResult<HybridSearchResult> {
    let root = PathBuf::from(&workspace_root);
    let cfg_dir = app_config_dir();
    let secret_store = std::sync::Arc::clone(&state.ai_registry.secret_store);
    let cfg_read = cfg_dir.clone();
    let root_init = root.clone();
    let (db_path, embed_cfg, api_key, ignore_rules) =
        tokio::task::spawn_blocking(move || -> DcResult<_> {
            let trusted = is_workspace_trusted(&root_init);
            let (embed, key) =
                load_effective_embedding_runtime_sync(&cfg_read, trusted, secret_store.as_ref());
            let db = workspace_index_db_path(&cfg_read, &root_init);
            let mut store = WorkspaceIndexStore::open(&db)?;
            if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 && root_init.is_dir() {
                let _ = store.index_workspace(&root_init, None);
            }
            let ignore = AiIgnoreRules::load_from_workspace(&root_init).unwrap_or_default();
            Ok((db, embed, key, ignore))
        })
        .await
        .map_err(join_err)??;

    let mut res = hybrid_search_async(
        &db_path,
        &query,
        &embed_cfg,
        api_key.as_deref(),
        HybridSearchOptions {
            limit: limit.unwrap_or(10).clamp(1, 50),
            context_files: context_files.unwrap_or_default(),
            path_prefix,
        },
        move |rel| ignore_rules.is_ignored(rel),
    )
    .await?;

    for hit in &mut res.hits {
        let (clean, _) = dc_ai::redact_agent_secrets(&hit.snippet);
        hit.snippet = clean;
    }
    Ok(res)
}

// ---------------------------------------------------------------------------
// D1. Persistent Chat History (SQLite WAL + FTS5 under app_config_dir)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_chat_list_sessions(
    workspace_root: Option<String>,
    limit: Option<usize>,
) -> DcResult<Vec<PersistedChatSessionSummary>> {
    let cfg = app_config_dir();
    let ws = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let cap = limit.unwrap_or(100);
    tokio::task::spawn_blocking(move || {
        let store = ChatHistoryStore::open_for_workspace(&cfg, ws.as_deref())?;
        store.list_sessions(cap)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_chat_load_session(
    workspace_root: Option<String>,
    session_id: String,
) -> DcResult<Option<PersistedChatSession>> {
    let cfg = app_config_dir();
    let ws = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    tokio::task::spawn_blocking(move || {
        let store = ChatHistoryStore::open_for_workspace(&cfg, ws.as_deref())?;
        store.load_session(&session_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_chat_save_session(
    workspace_root: Option<String>,
    session: PersistedChatSession,
) -> DcResult<PersistedChatSessionSummary> {
    let cfg = app_config_dir();
    let ws = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    tokio::task::spawn_blocking(move || {
        let mut store = ChatHistoryStore::open_for_workspace(&cfg, ws.as_deref())?;
        store.save_session(&session)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_chat_delete_session(
    workspace_root: Option<String>,
    session_id: String,
) -> DcResult<bool> {
    let cfg = app_config_dir();
    let ws = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    tokio::task::spawn_blocking(move || {
        let mut store = ChatHistoryStore::open_for_workspace(&cfg, ws.as_deref())?;
        store.delete_session(&session_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_chat_search_sessions(
    workspace_root: Option<String>,
    query: String,
    limit: Option<usize>,
) -> DcResult<Vec<ChatSearchHit>> {
    let cfg = app_config_dir();
    let ws = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let cap = limit.unwrap_or(30);
    tokio::task::spawn_blocking(move || {
        let store = ChatHistoryStore::open_for_workspace(&cfg, ws.as_deref())?;
        store.search_sessions(&query, cap)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// D2. Project Memory (`.dc/memory/*.md`, confined, user-confirmed only!)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_memory_list(workspace_root: String) -> DcResult<Vec<ProjectMemoryNote>> {
    let root = PathBuf::from(&workspace_root);
    tokio::task::spawn_blocking(move || {
        let ignore = AiIgnoreRules::load_from_workspace(&root).ok();
        list_project_memories(&root, ignore.as_ref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_memory_save(
    workspace_root: String,
    request: SaveProjectMemoryRequest,
) -> DcResult<ProjectMemoryNote> {
    let root = PathBuf::from(&workspace_root);
    require_trusted_workspace(&root)?;
    tokio::task::spawn_blocking(move || save_project_memory(&root, &request))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_memory_delete(workspace_root: String, slug: String) -> DcResult<bool> {
    let root = PathBuf::from(&workspace_root);
    require_trusted_workspace(&root)?;
    tokio::task::spawn_blocking(move || delete_project_memory(&root, &slug))
        .await
        .map_err(join_err)?
}
