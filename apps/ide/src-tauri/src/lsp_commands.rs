//! Thin async Tauri IPC layer for the live `dc_lsp::LspOrchestrator` (Prompt 018 & 051).
//!
//! Document synchronization (`didOpen` / incremental `didChange` / `didSave` / `didClose`) runs
//! exclusively inside Rust directly from `editor_commands` + `dc-editor-core` Ropes with zero
//! full-text IPC roundtrips. Every query below flushes pending Rope mutations first and converts
//! coordinates exclusively inside `dc-lsp` against the live Rope.

use crate::commands::BackendState;
use crate::editor_commands::{
    apply_workspace_edit_with_open_buffers, ensure_uri_synced_from_editors,
    install_folding_ranges_for_uri, install_semantic_tokens_for_uri,
};
use crate::trust::{is_workspace_trusted, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_lsp::{
    JavaEnvironmentInfo, LocationQueryKind, LspCallHierarchyResult, LspCodeAction, LspCodeLens,
    LspCompletionContext, LspCompletionItem, LspCompletionList, LspDecodedSemanticToken,
    LspDiagnostic, LspDocumentHighlight, LspDocumentLink, LspDocumentSymbol, LspEvent,
    LspFoldingRange, LspHover, LspInlayHint, LspLinkedEditingRanges, LspLocation, LspPosition,
    LspPrepareRenameResult, LspPullDiagnosticsResult, LspRange, LspSelectionRange,
    LspServerCapabilitiesSummary, LspServerKind, LspServerState, LspServerStatus, LspSignatureHelp,
    LspSymbolInformation, LspTextEdit, LspTypeHierarchyResult, LspWorkspaceDiagnosticsResult,
    LspWorkspaceEdit, LspWorkspaceEditPreview, PositionEncoding, PythonEnvDiscoveryResult,
    clean_java_workspace_cache, detect_java_environment, detect_python_environment,
    file_uri_to_path, preview_workspace_edit,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

fn infer_language_for_uri(uri: &str, editor_lang: Option<&'static str>) -> String {
    if let Some(lang) = editor_lang {
        return lang.to_owned();
    }
    if let Some(path) = file_uri_to_path(uri) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower == "dockerfile"
                || lower.starts_with("dockerfile.")
                || lower == "containerfile"
                || lower.starts_with("containerfile.")
            {
                return "dockerfile".to_owned();
            }
            if matches!(
                lower.as_str(),
                "gemfile" | "rakefile" | "guardfile" | "vagrantfile"
            ) {
                return "ruby".to_owned();
            }
            if matches!(lower.as_str(), "go.mod" | "go.work") {
                return "go".to_owned();
            }
            if lower == "package.swift" {
                return "swift".to_owned();
            }
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            return match ext.to_ascii_lowercase().as_str() {
                "ts" | "mts" | "cts" => "typescript",
                "tsx" => "typescriptreact",
                "js" | "mjs" | "cjs" => "javascript",
                "jsx" => "javascriptreact",
                "rs" => "rust",
                "py" | "pyi" | "pyw" => "python",
                "java" => "java",
                "html" | "htm" => "html",
                "css" | "scss" | "less" => "css",
                "json" | "jsonc" => "json",
                "vue" => "vue",
                "svelte" => "svelte",
                "sql" | "ddl" | "dml" => "sql",
                "go" => "go",
                "c" | "h" => "c",
                "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
                "cs" | "csx" => "csharp",
                "php" | "phtml" => "php",
                "rb" | "rake" | "gemspec" => "ruby",
                "kt" | "kts" => "kotlin",
                "swift" => "swift",
                "sh" | "bash" | "zsh" => "bash",
                "yaml" | "yml" => "yaml",
                "toml" => "toml",
                "dockerfile" | "containerfile" => "dockerfile",
                "graphql" | "gql" => "graphql",
                "lua" => "lua",
                "zig" | "zon" => "zig",
                "tf" | "tfvars" | "hcl" => "hcl",
                "proto" => "protobuf",
                _ => "plaintext",
            }
            .to_owned();
        }
    }
    "plaintext".to_owned()
}

#[tauri::command]
pub async fn lsp_list_statuses(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspServerStatus>> {
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
        let running = lsp.statuses();
        let root_str = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(".");
        let root_path = Path::new(root_str);
        let trusted = is_workspace_trusted(root_path);
        let servers_dir = crate::commands::app_config_dir().join("lsp-servers");
        let detected = dc_lsp::detect_language_servers_for_trust_with_dir(
            root_path,
            trusted,
            Some(&servers_dir),
        );

        let mut merged = Vec::new();
        let core_kinds = [
            LspServerKind::TypeScript,
            LspServerKind::Eslint,
            LspServerKind::RustAnalyzer,
            LspServerKind::Python,
            LspServerKind::PythonRuff,
            LspServerKind::Java,
            LspServerKind::Angular,
            LspServerKind::Vue,
            LspServerKind::Html,
            LspServerKind::Css,
            LspServerKind::Json,
            LspServerKind::Tailwind,
            LspServerKind::Svelte,
            LspServerKind::Sql,
            LspServerKind::Go,
            LspServerKind::Clangd,
            LspServerKind::CSharp,
            LspServerKind::Php,
            LspServerKind::Ruby,
            LspServerKind::Kotlin,
            LspServerKind::Swift,
            LspServerKind::Bash,
            LspServerKind::Yaml,
            LspServerKind::Toml,
            LspServerKind::Dockerfile,
            LspServerKind::Lua,
            LspServerKind::Zig,
            LspServerKind::Terraform,
            LspServerKind::GraphQl,
            LspServerKind::Protobuf,
        ];

        for kind in core_kinds {
            let matching_running: Vec<&LspServerStatus> =
                running.iter().filter(|s| s.kind == kind).collect();
            if !matching_running.is_empty() {
                for active in matching_running {
                    merged.push(active.clone());
                }
            } else if let Some(found) = detected.iter().find(|d| d.kind == kind) {
                merged.push(LspServerStatus {
                    kind,
                    server_id: found.server_id.clone(),
                    name: found.name.clone(),
                    version: None,
                    state: LspServerState::Stopped,
                    binary_path: Some(found.command.to_string_lossy().into_owned()),
                    workspace_root: Some(root_str.to_owned()),
                    position_encoding: PositionEncoding::Utf16,
                    progress: None,
                    message: Some("Detected (click to start)".to_owned()),
                    restart_count: 0,
                });
            } else if matches!(
                kind,
                LspServerKind::TypeScript | LspServerKind::RustAnalyzer | LspServerKind::Python
            ) {
                merged.push(LspServerStatus {
                    kind,
                    server_id: None,
                    name: kind.display_name().to_owned(),
                    version: None,
                    state: LspServerState::Stopped,
                    binary_path: None,
                    workspace_root: Some(root_str.to_owned()),
                    position_encoding: PositionEncoding::Utf16,
                    progress: None,
                    message: Some(format!("Not found - install: {}", kind.install_hint())),
                    restart_count: 0,
                });
            }
        }
        Ok(merged)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_start_server(
    workspace_root: String,
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    state
        .lsp
        .start_server_with_trust(&root_path, kind, true)
        .await
}

#[tauri::command]
pub async fn lsp_stop_server(kind: LspServerKind, state: State<'_, BackendState>) -> DcResult<()> {
    state.lsp.stop_server(kind).await
}

#[tauri::command]
pub async fn lsp_restart_server(
    workspace_root: String,
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    state
        .lsp
        .restart_server_with_trust(&root_path, kind, true)
        .await
}

#[tauri::command]
pub async fn lsp_subscribe_events(
    on_event: Channel<LspEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let mut rx = state.lsp.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if on_event.send(ev).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn lsp_get_diagnostics(
    uri: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDiagnostic>> {
    Ok(match uri.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(target_uri) => state.lsp.diagnostics_for_uri(target_uri),
        None => state.lsp.all_diagnostics(),
    })
}

#[tauri::command]
pub async fn lsp_pull_diagnostics(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<LspPullDiagnosticsResult> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.pull_document_diagnostics(&uri, lang).await
}

#[tauri::command]
pub async fn lsp_pull_workspace_diagnostics(
    state: State<'_, BackendState>,
) -> DcResult<LspWorkspaceDiagnosticsResult> {
    state.lsp.pull_workspace_diagnostics().await
}

#[tauri::command]
pub async fn lsp_get_logs(
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    Ok(state.lsp.recent_logs(kind))
}

#[tauri::command]
pub async fn lsp_update_workspace_folders(
    folders: Vec<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let paths: Vec<PathBuf> = folders
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    state.lsp.update_workspace_folders(paths);
    Ok(())
}

#[tauri::command]
pub async fn lsp_set_formatting_priority(
    language_id: String,
    order: Vec<LspServerKind>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    state.lsp.set_formatting_priority(language_id, order);
    Ok(())
}

#[tauri::command]
pub async fn lsp_completion(
    uri: String,
    position: LspPosition,
    context: Option<LspCompletionContext>,
    state: State<'_, BackendState>,
) -> DcResult<LspCompletionList> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_completion(&uri, lang, position, context)
        .await
}

#[tauri::command]
pub async fn lsp_completion_resolve(
    uri: String,
    item: LspCompletionItem,
    state: State<'_, BackendState>,
) -> DcResult<LspCompletionItem> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.resolve_completion_item(&uri, lang, &item).await
}

#[tauri::command]
pub async fn lsp_server_capabilities(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspServerCapabilitiesSummary>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    let clients = state.lsp.clients_for_uri(&uri, lang);
    Ok(clients.first().map(|c| c.capabilities_summary()))
}

#[tauri::command]
pub async fn lsp_hover(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspHover>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.merged_hover(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_signature_help(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspSignatureHelp>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.signature_help(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_definition(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_locations(&uri, lang, LocationQueryKind::Definition, position)
        .await
}

#[tauri::command]
pub async fn lsp_declaration(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_locations(&uri, lang, LocationQueryKind::Declaration, position)
        .await
}

#[tauri::command]
pub async fn lsp_type_definition(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_locations(&uri, lang, LocationQueryKind::TypeDefinition, position)
        .await
}

#[tauri::command]
pub async fn lsp_implementation(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_locations(&uri, lang, LocationQueryKind::Implementation, position)
        .await
}

#[tauri::command]
pub async fn lsp_references(
    uri: String,
    position: LspPosition,
    include_declaration: bool,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_locations(
            &uri,
            lang,
            LocationQueryKind::References {
                include_declaration,
            },
            position,
        )
        .await
}

#[tauri::command]
pub async fn lsp_prepare_rename(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspPrepareRenameResult>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.prepare_rename(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_rename(
    uri: String,
    position: LspPosition,
    new_name: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspWorkspaceEdit>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.rename(&uri, lang, position, &new_name).await
}

#[tauri::command]
pub async fn lsp_code_action(
    uri: String,
    range: LspRange,
    diagnostics: Vec<LspDiagnostic>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspCodeAction>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_code_actions(&uri, lang, range, &diagnostics)
        .await
}

#[tauri::command]
pub async fn lsp_inlay_hints(
    uri: String,
    range: LspRange,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspInlayHint>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.merged_inlay_hints(&uri, lang, range).await
}

#[tauri::command]
pub async fn lsp_formatting(
    uri: String,
    tab_size: u32,
    insert_spaces: bool,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspTextEdit>> {
    let editor_lang = ensure_uri_synced_from_editors(&state, &uri);
    let lang = infer_language_for_uri(&uri, editor_lang);
    state
        .lsp
        .formatted_edits(&uri, &lang, tab_size, insert_spaces)
        .await
}

#[tauri::command]
pub async fn lsp_semantic_tokens(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDecodedSemanticToken>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    let tokens = state.lsp.refresh_semantic_tokens(&uri, lang).await?;
    install_semantic_tokens_for_uri(&state, &uri, &tokens);
    Ok(tokens)
}

#[tauri::command]
pub async fn lsp_code_lens(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspCodeLens>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.merged_code_lenses(&uri, lang).await
}

#[tauri::command]
pub async fn lsp_document_symbol(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDocumentSymbol>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.document_symbols(&uri, lang).await
}

#[tauri::command]
pub async fn lsp_workspace_symbol(
    query: String,
    kind: Option<LspServerKind>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspSymbolInformation>> {
    if let Some(target_kind) = kind {
        let mut results = Vec::new();
        for client in state.lsp.all_clients() {
            if client.kind() == target_kind
                && let Ok(mut items) = client.request_workspace_symbol(&query).await
            {
                results.append(&mut items);
            }
        }
        return Ok(results);
    }
    state.lsp.merged_workspace_symbols(&query).await
}

#[tauri::command]
pub async fn lsp_call_hierarchy(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<LspCallHierarchyResult> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.call_hierarchy(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_type_hierarchy(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<LspTypeHierarchyResult> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.type_hierarchy(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_linked_editing_range(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspLinkedEditingRanges>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.linked_editing_range(&uri, lang, position).await
}

#[tauri::command]
pub async fn lsp_document_highlight(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDocumentHighlight>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state
        .lsp
        .merged_document_highlights(&uri, lang, position)
        .await
}

#[tauri::command]
pub async fn lsp_folding_ranges(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspFoldingRange>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    let ranges = state.lsp.merged_folding_ranges(&uri, lang).await?;
    install_folding_ranges_for_uri(&state, &uri, &ranges);
    Ok(ranges)
}

#[tauri::command]
pub async fn lsp_selection_ranges(
    uri: String,
    positions: Vec<LspPosition>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspSelectionRange>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.selection_ranges(&uri, lang, &positions).await
}

#[tauri::command]
pub async fn lsp_document_links(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDocumentLink>> {
    let lang = ensure_uri_synced_from_editors(&state, &uri);
    state.lsp.merged_document_links(&uri, lang).await
}

#[tauri::command]
pub async fn lsp_detect_python_env(
    workspace_root: String,
    explicit_python_path: Option<String>,
) -> DcResult<PythonEnvDiscoveryResult> {
    tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&workspace_root);
        let trusted = is_workspace_trusted(root_path);
        let explicit = explicit_python_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Ok(detect_python_environment(
            root_path,
            explicit.as_deref(),
            trusted,
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_detect_java_env(workspace_root: String) -> DcResult<JavaEnvironmentInfo> {
    tokio::task::spawn_blocking(move || {
        let root_path = PathBuf::from(&workspace_root);
        let trusted = is_workspace_trusted(&root_path);
        Ok(detect_java_environment(&root_path, trusted))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_clean_java_workspace_cache(
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    tokio::task::spawn_blocking(move || clean_java_workspace_cache(&root_path, None))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_java_classfile_contents(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<String>> {
    if !uri.trim().starts_with("jdt://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("lsp_java_classfile_contents requires a jdt:// URI, got '{uri}'"),
        ));
    }
    let Ok(client) = state.lsp.ensure_client_alive(LspServerKind::Java).await else {
        return Ok(None);
    };
    client.request_java_classfile_contents(&uri).await
}

/// Validates Workspace Trust + path confinement and returns a before/after diff & resource-op
/// preview for an [`LspWorkspaceEdit`] without modifying disk.
#[tauri::command]
pub async fn lsp_preview_workspace_edit(
    workspace_root: String,
    edit: LspWorkspaceEdit,
    label: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<LspWorkspaceEditPreview> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    let ropes = state.lsp.ropes();
    tokio::task::spawn_blocking(move || preview_workspace_edit(&root_path, &edit, label, &ropes))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Applies an LSP [`LspWorkspaceEdit`] (including `CreateFile` / `RenameFile` / `DeleteFile`
/// resource operations and 1-based Unicode scalar text edits) in exact `documentChanges` order
/// inside a trusted, confined workspace. Open dirty buffers are edited strictly in-memory via
/// `EditorSession::apply_batch_edits` without losing unsaved edits; closed files are written
/// atomically to disk.
#[tauri::command]
pub async fn lsp_apply_workspace_edit(
    workspace_root: String,
    edit: LspWorkspaceEdit,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let root_path = PathBuf::from(&workspace_root);
    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let applied = tokio::task::spawn_blocking(move || {
        apply_workspace_edit_with_open_buffers(&root_path, &edit, &editors, &titles, &lsp)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let touched = applied.all_touched_paths();
    state
        .lsp
        .did_change_watched_files_all(&applied.watched_file_events);
    Ok(touched)
}

/// Completes a pending server-initiated `workspace/applyEdit` request after the user reviews
/// the preview dialog, replying `{ applied: false }` immediately on rejection and enforcing
/// Workspace Trust and confinement before applying approved edits.
#[tauri::command]
pub async fn lsp_respond_apply_edit(
    workspace_root: String,
    edit_id: String,
    approved: bool,
    edit: Option<LspWorkspaceEdit>,
    failure_reason: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    if !approved {
        let reason = failure_reason.unwrap_or_else(|| "Rejected by user".to_owned());
        let _ = state
            .lsp
            .respond_apply_edit(&edit_id, false, Some(reason))
            .await;
        return Ok(Vec::new());
    }

    if let Err(err) = require_trusted_workspace_or_active(Some(&workspace_root), &state) {
        let _ = state
            .lsp
            .respond_apply_edit(&edit_id, false, Some(err.message.clone()))
            .await;
        return Err(err);
    }
    let root_path = PathBuf::from(&workspace_root);

    let Some(ws_edit) = edit else {
        let _ = state
            .lsp
            .respond_apply_edit(
                &edit_id,
                false,
                Some("Missing workspace edit payload".to_owned()),
            )
            .await;
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Missing workspace edit payload for approval",
        ));
    };

    let editors = Arc::clone(&state.editors);
    let titles = Arc::clone(&state.editor_titles);
    let lsp = Arc::clone(&state.lsp);
    let apply_res = tokio::task::spawn_blocking(move || {
        apply_workspace_edit_with_open_buffers(&root_path, &ws_edit, &editors, &titles, &lsp)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?;

    match apply_res {
        Ok(applied) => {
            let touched = applied.all_touched_paths();
            state
                .lsp
                .did_change_watched_files_all(&applied.watched_file_events);
            let _ = state.lsp.respond_apply_edit(&edit_id, true, None).await;
            Ok(touched)
        }
        Err(err) => {
            let _ = state
                .lsp
                .respond_apply_edit(&edit_id, false, Some(err.message.clone()))
                .await;
            Err(err)
        }
    }
}

#[cfg(test)]
pub(crate) fn apply_workspace_edit_to_disk(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
) -> DcResult<Vec<String>> {
    crate::trust::require_trusted_workspace(workspace_root)?;
    let applied = dc_lsp::apply_workspace_edit_confined(workspace_root, edit)?;
    Ok(applied.all_touched_paths())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    #[test]
    fn applies_multifile_lsp_workspace_edit_with_scalar_offsets_resource_ops_and_trust_enforcement()
    {
        let dir = TempDir::new().expect("tempdir");
        let cfg_dir = dir.path().join("cfg");
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
        std::fs::create_dir_all(&ws).expect("ws dir");

        let file_a = ws.join("a.ts");
        let file_b = ws.join("b.ts");
        let file_created = ws.join("new_mod.ts");
        std::fs::write(&file_a, "const 🚀 = oldName();\nconst x = oldName();\n").expect("write a");
        std::fs::write(&file_b, "export function oldName() {}\n").expect("write b");

        let mut changes = BTreeMap::new();
        changes.insert(
            dc_lsp::path_to_file_uri(&file_a),
            vec![
                // 1-based Unicode scalar columns: "const "(6) + '🚀'(1) + " = "(3) = 10 -> col 11..18
                LspTextEdit {
                    range: LspRange::new(LspPosition::new(1, 11), LspPosition::new(1, 18)),
                    new_text: "newName".to_owned(),
                },
                LspTextEdit {
                    range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 18)),
                    new_text: "newName".to_owned(),
                },
            ],
        );
        changes.insert(
            dc_lsp::path_to_file_uri(&file_b),
            vec![LspTextEdit {
                range: LspRange::new(LspPosition::new(1, 17), LspPosition::new(1, 24)),
                new_text: "newName".to_owned(),
            }],
        );
        let edit = LspWorkspaceEdit {
            changes,
            resource_operations: vec![dc_lsp::LspResourceOperation::CreateFile {
                uri: dc_lsp::path_to_file_uri(&file_created),
                overwrite: false,
                ignore_if_exists: false,
            }],
            ordered_operations: Vec::new(),
        };
        let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);

        // Untrusted workspace MUST fail
        let denied =
            apply_workspace_edit_to_disk(&ws, &edit).expect_err("untrusted edit must fail");
        assert_eq!(denied.code, DcErrorCode::PermissionDenied);
        assert!(!file_created.exists());

        // Trust workspace and apply
        dc_core::trust_folder(&cfg_dir, &ws).expect("trust folder");

        let modified =
            apply_workspace_edit_to_disk(&ws, &edit).expect("trusted multi-file rename succeeds");
        assert_eq!(modified.len(), 3);
        assert!(file_created.is_file());
        assert_eq!(
            std::fs::read_to_string(&file_a).expect("read a"),
            "const 🚀 = newName();\nconst x = newName();\n"
        );
        assert_eq!(
            std::fs::read_to_string(&file_b).expect("read b"),
            "export function newName() {}\n"
        );
    }

    #[tokio::test]
    async fn dirty_open_buffer_workspace_edit_preserves_unsaved_edits_without_offset_corruption() {
        use tauri::Manager;

        let dir = TempDir::new().expect("tempdir");
        let cfg_dir = dir.path().join("cfg");
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
        std::fs::create_dir_all(&ws).expect("ws dir");

        let file_a = ws.join("a.ts");
        let file_b = ws.join("b.ts");
        let orig_disk_a = "const 🚀 = oldFn();\n";
        std::fs::write(&file_a, orig_disk_a).expect("write a.ts");
        std::fs::write(&file_b, "export function oldFn() {}\n").expect("write b.ts");

        let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
        dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

        let app = tauri::test::mock_app();
        let backend = BackendState::default();
        backend.set_active_workspace_root(Some(ws.clone()));
        app.manage(backend);
        let state = app.state::<BackendState>();

        // Open `a.ts` in EditorSession and make an UNSAVED edit that shifts line 1 down to line 2!
        let opened = crate::editor_commands::editor_open_file(
            file_a.to_string_lossy().into_owned(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect("open a.ts");
        let _ = crate::editor_commands::editor_apply_edit(
            opened.id.clone(),
            crate::editor_commands::EditorEditRequest::ReplaceRange {
                start: dc_editor_core::EditorPosition::new(1, 1),
                end: dc_editor_core::EditorPosition::new(1, 1),
                text: "// unsaved draft 🚀\n".to_owned(),
            },
            None,
            state.clone(),
        )
        .await
        .expect("insert unsaved line");

        // Verify `a.ts` is dirty in memory while disk still has original 1-line content.
        {
            let handle = state.editors.get(&opened.id).expect("session");
            let sess = handle.lock().expect("lock editor");
            assert!(
                sess.is_dirty(),
                "buffer must be dirty before workspace edit"
            );
            assert_eq!(sess.text(), "// unsaved draft 🚀\nconst 🚀 = oldFn();\n");
        }
        assert_eq!(
            std::fs::read_to_string(&file_a).expect("disk a"),
            orig_disk_a
        );

        // LSP computes workspace edit against the LIVE dirty Rope (where `oldFn` is on LINE 2, cols 11..16).
        let mut changes = BTreeMap::new();
        changes.insert(
            dc_lsp::path_to_file_uri(&file_a),
            vec![LspTextEdit {
                range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 16)),
                new_text: "renamedFn".to_owned(),
            }],
        );
        changes.insert(
            dc_lsp::path_to_file_uri(&file_b),
            vec![LspTextEdit {
                range: LspRange::new(LspPosition::new(1, 17), LspPosition::new(1, 22)),
                new_text: "renamedFn".to_owned(),
            }],
        );
        let edit = LspWorkspaceEdit {
            changes,
            resource_operations: Vec::new(),
            ordered_operations: Vec::new(),
        };

        // Preview MUST read live dirty Rope (line 2) cleanly.
        let preview = lsp_preview_workspace_edit(
            ws.to_string_lossy().into_owned(),
            edit.clone(),
            Some("Rename oldFn".to_owned()),
            state.clone(),
        )
        .await
        .expect("preview on dirty buffer");
        assert_eq!(preview.file_edits.len(), 2);
        let preview_a = preview
            .file_edits
            .iter()
            .find(|f| f.path.ends_with("a.ts"))
            .expect("preview for a.ts");
        assert!(preview_a.after_snippet.contains("// unsaved draft 🚀"));
        assert!(preview_a.after_snippet.contains("const 🚀 = renamedFn();"));

        // Apply workspace edit: MUST edit open dirty buffer IN-MEMORY without data loss or offset corruption!
        let touched =
            lsp_apply_workspace_edit(ws.to_string_lossy().into_owned(), edit, state.clone())
                .await
                .expect("apply on dirty buffer");
        assert_eq!(touched.len(), 2);

        // 1. Open dirty buffer preserves BOTH unsaved edit and workspace edit at exact offsets!
        {
            let handle = state.editors.get(&opened.id).expect("session");
            let sess = handle.lock().expect("lock editor");
            assert!(sess.is_dirty(), "dirty buffer must remain dirty");
            assert_eq!(
                sess.text(),
                "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
            );
        }
        // 2. Disk for dirty `a.ts` was NOT overwritten with unconfirmed unsaved changes!
        assert_eq!(
            std::fs::read_to_string(&file_a).expect("disk a"),
            orig_disk_a
        );
        // 3. Closed file `b.ts` WAS atomically written to disk!
        assert_eq!(
            std::fs::read_to_string(&file_b).expect("disk b"),
            "export function renamedFn() {}\n"
        );
        // 4. Undo reverts ONLY the workspace edit while keeping the user's unsaved draft!
        let _ = crate::editor_commands::editor_undo(opened.id.clone(), None, state.clone())
            .await
            .expect("undo workspace edit");
        {
            let handle = state.editors.get(&opened.id).expect("session");
            let sess = handle.lock().expect("lock editor");
            assert_eq!(sess.text(), "// unsaved draft 🚀\nconst 🚀 = oldFn();\n");
        }
    }

    #[tokio::test]
    async fn save_as_switches_lsp_rope_from_old_uri_to_new_uri() {
        use tauri::Manager;

        let dir = TempDir::new().expect("tempdir");
        let cfg_dir = dir.path().join("cfg");
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
        std::fs::create_dir_all(&ws).expect("ws dir");

        let old_file = ws.join("old.ts");
        let new_file = ws.join("new.ts");
        std::fs::write(&old_file, "export const v = 1;\n").expect("write old.ts");

        let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
        dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

        let app = tauri::test::mock_app();
        let backend = BackendState::default();
        backend.set_active_workspace_root(Some(ws.clone()));
        app.manage(backend);
        let state = app.state::<BackendState>();

        let opened = crate::editor_commands::editor_open_file(
            old_file.to_string_lossy().into_owned(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect("open old.ts");
        let old_uri = dc_lsp::path_to_file_uri(&old_file);
        let new_uri = dc_lsp::path_to_file_uri(&new_file);
        assert!(state.lsp.ropes().get_open(&old_uri).is_some());

        // Save As to `new.ts` -> must close `old_uri` and open `new_uri` in `state.lsp`.
        let saved = crate::editor_commands::editor_save_file(
            opened.id,
            Some(new_file.to_string_lossy().into_owned()),
            state.clone(),
        )
        .await
        .expect("save as new.ts");
        assert!(saved.path.as_deref().unwrap_or("").ends_with("new.ts"));
        assert!(
            state.lsp.ropes().get_open(&old_uri).is_none(),
            "old URI must be closed in LSP after Save As"
        );
        assert!(
            state.lsp.ropes().get_open(&new_uri).is_some(),
            "new URI must be opened in LSP after Save As"
        );
    }

    #[tokio::test]
    async fn ordered_rename_then_text_edit_on_dirty_open_buffer_handles_non_canonical_paths() {
        use tauri::Manager;

        let dir = TempDir::new().expect("tempdir");
        let cfg_dir = dir.path().join("cfg");
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
        std::fs::create_dir_all(&ws).expect("ws dir");

        // On macOS, `TempDir` lives under `/var/folders/...` (a symlink to `/private/var/folders/...`).
        // Also test via an explicit symlink alias on every Unix OS so non-canonical vs canonical
        // matching is guaranteed exercised across macOS and Linux CI.
        #[cfg(unix)]
        let open_ws = {
            let link = dir.path().join("ws-symlink");
            std::os::unix::fs::symlink(&ws, &link).expect("create symlink");
            link
        };
        #[cfg(not(unix))]
        let open_ws = ws.clone();

        let file_a_non_canon = open_ws.join("a.ts");
        let file_b_non_canon = open_ws.join("b.ts");
        let file_a_canon = ws.join("a.ts");
        let file_b_canon = ws.join("b.ts");
        std::fs::write(&file_a_canon, "const 🚀 = oldFn();\n").expect("write a.ts");

        let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
        dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

        let app = tauri::test::mock_app();
        let backend = BackendState::default();
        backend.set_active_workspace_root(Some(ws.clone()));
        app.manage(backend);
        let state = app.state::<BackendState>();

        // Open `a.ts` via the non-canonical symlink path and make an UNSAVED edit shifting line 1 -> line 2.
        let opened = crate::editor_commands::editor_open_file(
            file_a_non_canon.to_string_lossy().into_owned(),
            None,
            None,
            state.clone(),
        )
        .await
        .expect("open non-canonical a.ts");
        let _ = crate::editor_commands::editor_apply_edit(
            opened.id.clone(),
            crate::editor_commands::EditorEditRequest::ReplaceRange {
                start: dc_editor_core::EditorPosition::new(1, 1),
                end: dc_editor_core::EditorPosition::new(1, 1),
                text: "// unsaved draft 🚀\n".to_owned(),
            },
            None,
            state.clone(),
        )
        .await
        .expect("insert unsaved line");

        let old_non_canon_uri = dc_lsp::path_to_file_uri(&file_a_non_canon);
        let old_canon_uri = dc_lsp::path_to_file_uri(
            &std::fs::canonicalize(&file_a_canon).unwrap_or_else(|_| file_a_canon.clone()),
        );
        let new_uri = dc_lsp::path_to_file_uri(&file_b_non_canon);
        assert!(state.lsp.ropes().get_open(&old_non_canon_uri).is_some());

        // Ordered WorkspaceEdit: [RenameFile(a -> b), TextDocumentEdit(b, line 2 cols 11..16 -> "renamedFn")]
        let edit = LspWorkspaceEdit {
            changes: BTreeMap::new(),
            resource_operations: vec![dc_lsp::LspResourceOperation::RenameFile {
                old_uri: old_non_canon_uri.clone(),
                new_uri: new_uri.clone(),
                overwrite: false,
                ignore_if_exists: false,
            }],
            ordered_operations: vec![
                dc_lsp::LspDocumentChangeStep::ResourceOp {
                    operation: dc_lsp::LspResourceOperation::RenameFile {
                        old_uri: old_non_canon_uri.clone(),
                        new_uri: new_uri.clone(),
                        overwrite: false,
                        ignore_if_exists: false,
                    },
                },
                dc_lsp::LspDocumentChangeStep::TextEdits {
                    uri: new_uri.clone(),
                    edits: vec![LspTextEdit {
                        range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 16)),
                        new_text: "renamedFn".to_owned(),
                    }],
                },
            ],
        };

        let touched =
            lsp_apply_workspace_edit(open_ws.to_string_lossy().into_owned(), edit, state.clone())
                .await
                .expect("ordered rename + text edit on dirty buffer succeeds");
        assert!(!touched.is_empty());
        assert!(
            !file_a_canon.exists(),
            "a.ts must have been renamed on disk"
        );
        assert!(file_b_canon.exists(), "b.ts must exist on disk");

        // 1. Open session path was migrated to `b.ts` and preserves BOTH dirty draft + post-rename edit!
        let canon_b = std::fs::canonicalize(&file_b_canon).unwrap_or_else(|_| file_b_canon.clone());
        {
            let handle = state.editors.get(&opened.id).expect("session");
            let sess = handle.lock().expect("lock editor");
            let sess_path = sess.document().path().expect("session has path");
            assert_eq!(
                std::fs::canonicalize(sess_path).unwrap_or_else(|_| sess_path.to_path_buf()),
                canon_b,
                "open session path must be updated to b.ts"
            );
            assert!(
                sess.is_dirty(),
                "dirty buffer must remain dirty after rename+edit"
            );
            assert_eq!(
                sess.text(),
                "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
            );
        }

        // 2. Old URIs closed in LSP, new canonical URI open with exact live dirty+edited Rope!
        assert!(
            state.lsp.ropes().get_open(&old_non_canon_uri).is_none(),
            "old non-canonical URI must be closed in LSP"
        );
        assert!(
            state.lsp.ropes().get_open(&old_canon_uri).is_none(),
            "old canonical URI must be closed in LSP"
        );
        let new_canon_uri = dc_lsp::path_to_file_uri(&canon_b);
        let open_new_rope = state
            .lsp
            .ropes()
            .get_open(&new_canon_uri)
            .expect("new b.ts URI must be open in LSP");
        assert_eq!(
            open_new_rope.to_string(),
            "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
        );
    }

    #[test]
    fn infers_language_id_for_extensionless_dockerfile_containerfile_gemfile_rakefile() {
        assert_eq!(
            infer_language_for_uri("file:///repo/Dockerfile", None),
            "dockerfile"
        );
        assert_eq!(
            infer_language_for_uri("file:///repo/Dockerfile.dev", None),
            "dockerfile"
        );
        assert_eq!(
            infer_language_for_uri("file:///repo/Containerfile", None),
            "dockerfile"
        );
        assert_eq!(infer_language_for_uri("file:///repo/Gemfile", None), "ruby");
        assert_eq!(
            infer_language_for_uri("file:///repo/Rakefile", None),
            "ruby"
        );
    }
}
