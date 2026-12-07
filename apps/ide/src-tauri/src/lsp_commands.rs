//! Thin async Tauri IPC layer for the live `dc_lsp::LspOrchestrator` (Prompt 051).

use crate::commands::{BackendState, ensure_workspace_trusted};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path};
use dc_lsp::{
    JavaEnvironmentInfo, LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext,
    LspCompletionItem, LspCompletionList, LspDecodedSemanticToken, LspDiagnostic,
    LspDocumentSymbol, LspEvent, LspHover, LspInlayHint, LspLinkedEditingRanges, LspLocation,
    LspPosition, LspPrepareRenameResult, LspRange, LspServerCapabilitiesSummary, LspServerKind,
    LspServerState, LspServerStatus, LspSignatureHelp, LspSymbolInformation, LspTextEdit,
    LspTypeHierarchyResult, LspWorkspaceEdit, PythonEnvDiscoveryResult, TextDocumentContentChange,
    apply_lsp_semantic_delta, clean_java_workspace_cache, decode_lsp_semantic_tokens,
    detect_java_environment, detect_language_servers_for_trust, detect_python_environment,
    file_uri_to_path, server_kind_for_language_id, server_kind_for_path,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

fn resolve_server_kind_for_uri(uri: &str, language_id: Option<&str>) -> Option<LspServerKind> {
    if uri.trim().starts_with("jdt://") {
        return Some(LspServerKind::Java);
    }
    if let Some(lang) = language_id
        && let Some(kind) = server_kind_for_language_id(lang)
    {
        return Some(kind);
    }
    let path = file_uri_to_path(uri).unwrap_or_else(|| PathBuf::from(uri));
    server_kind_for_path(&path)
}

async fn resolve_running_client(
    state: &BackendState,
    uri: &str,
    language_id: Option<&str>,
) -> DcResult<Arc<dc_lsp::LspClient>> {
    let kind = resolve_server_kind_for_uri(uri, language_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("no language server mapping for URI '{uri}'"),
        )
    })?;
    state.lsp.ensure_client_alive(kind).await
}

#[tauri::command]
pub async fn lsp_list_statuses(
    workspace_root: Option<String>,
    config_dir: Option<String>,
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
        let trusted = ensure_workspace_trusted(root_path, config_dir.as_deref()).is_ok();
        let detected = detect_language_servers_for_trust(root_path, trusted);

        let mut merged = Vec::new();
        let core_kinds = [
            LspServerKind::TypeScript,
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
        ];

        for kind in core_kinds {
            if let Some(active) = running.iter().find(|s| s.kind == kind) {
                merged.push(active.clone());
            } else if let Some(found) = detected.iter().find(|d| d.kind == kind) {
                merged.push(LspServerStatus {
                    kind,
                    name: found.name.clone(),
                    state: LspServerState::Stopped,
                    binary_path: Some(found.command.to_string_lossy().into_owned()),
                    workspace_root: Some(root_str.to_owned()),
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
                    name: kind.display_name().to_owned(),
                    state: LspServerState::Stopped,
                    binary_path: None,
                    workspace_root: Some(root_str.to_owned()),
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    let root_path = PathBuf::from(&workspace_root);
    let trusted = ensure_workspace_trusted(&root_path, config_dir.as_deref()).is_ok();
    state
        .lsp
        .start_server_with_trust(&root_path, kind, trusted)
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<LspServerStatus> {
    let root_path = PathBuf::from(&workspace_root);
    let trusted = ensure_workspace_trusted(&root_path, config_dir.as_deref()).is_ok();
    state
        .lsp
        .restart_server_with_trust(&root_path, kind, trusted)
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
pub async fn lsp_get_logs(
    kind: LspServerKind,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    Ok(state.lsp.recent_logs(kind))
}

#[tauri::command]
pub async fn lsp_did_open(
    uri: String,
    language_id: String,
    version: i32,
    text: String,
    workspace_root: Option<String>,
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let Some(kind) = resolve_server_kind_for_uri(&uri, Some(&language_id)) else {
        return Ok(());
    };
    let client = if let Some(existing) = state.lsp.client(kind) {
        existing
    } else if let Some(root) = workspace_root.as_deref().filter(|s| !s.trim().is_empty()) {
        let root_path = Path::new(root);
        let trusted = ensure_workspace_trusted(root_path, config_dir.as_deref()).is_ok();
        // Workspace Trust gate: never auto-start Eclipse jdtls (Maven/Gradle import) in Restricted Mode.
        if kind == LspServerKind::Java && !trusted {
            return Ok(());
        }
        match state
            .lsp
            .start_server_with_trust(root_path, kind, trusted)
            .await
        {
            Ok(_) => match state.lsp.client(kind) {
                Some(c) => c,
                None => return Ok(()),
            },
            Err(_) => return Ok(()),
        }
    } else {
        return Ok(());
    };
    client.did_open(&uri, &language_id, version, &text)
}

#[tauri::command]
pub async fn lsp_did_change(
    uri: String,
    version: i32,
    changes: Vec<TextDocumentContentChange>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(());
    };
    client.did_change(&uri, version, changes)
}

#[tauri::command]
pub async fn lsp_did_save(
    uri: String,
    text: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(());
    };
    client.did_save(&uri, text.as_deref())
}

#[tauri::command]
pub async fn lsp_did_close(uri: String, state: State<'_, BackendState>) -> DcResult<()> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(());
    };
    client.did_close(&uri)
}

#[tauri::command]
pub async fn lsp_completion(
    uri: String,
    position: LspPosition,
    context: Option<LspCompletionContext>,
    state: State<'_, BackendState>,
) -> DcResult<LspCompletionList> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(LspCompletionList::default());
    };
    client
        .request_completion_with_context(&uri, position, context)
        .await
}

#[tauri::command]
pub async fn lsp_completion_resolve(
    uri: String,
    item: LspCompletionItem,
    state: State<'_, BackendState>,
) -> DcResult<LspCompletionItem> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(item);
    };
    client.resolve_completion_item(&item).await
}

#[tauri::command]
pub async fn lsp_server_capabilities(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspServerCapabilitiesSummary>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    Ok(Some(client.capabilities_summary()))
}

#[tauri::command]
pub async fn lsp_hover(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspHover>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    client.request_hover(&uri, position).await
}

#[tauri::command]
pub async fn lsp_signature_help(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspSignatureHelp>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    client.request_signature_help(&uri, position).await
}

#[tauri::command]
pub async fn lsp_definition(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_definition(&uri, position).await
}

#[tauri::command]
pub async fn lsp_declaration(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_declaration(&uri, position).await
}

#[tauri::command]
pub async fn lsp_type_definition(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_type_definition(&uri, position).await
}

#[tauri::command]
pub async fn lsp_references(
    uri: String,
    position: LspPosition,
    include_declaration: bool,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspLocation>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client
        .request_references(&uri, position, include_declaration)
        .await
}

#[tauri::command]
pub async fn lsp_prepare_rename(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspPrepareRenameResult>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    client.request_prepare_rename(&uri, position).await
}

#[tauri::command]
pub async fn lsp_rename(
    uri: String,
    position: LspPosition,
    new_name: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspWorkspaceEdit>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    client.request_rename(&uri, position, &new_name).await
}

#[tauri::command]
pub async fn lsp_code_action(
    uri: String,
    range: LspRange,
    diagnostics: Vec<LspDiagnostic>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspCodeAction>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_code_actions(&uri, range, &diagnostics).await
}

#[tauri::command]
pub async fn lsp_inlay_hints(
    uri: String,
    range: LspRange,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspInlayHint>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_inlay_hints(&uri, range).await
}

#[tauri::command]
pub async fn lsp_formatting(
    uri: String,
    tab_size: u32,
    insert_spaces: bool,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspTextEdit>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client
        .request_formatting(&uri, tab_size, insert_spaces)
        .await
}

#[tauri::command]
pub async fn lsp_semantic_tokens(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDecodedSemanticToken>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    let Some(legend) = client.semantic_token_legend() else {
        return Ok(Vec::new());
    };
    let Some(payload) = client.request_semantic_tokens_full(&uri).await? else {
        return Ok(Vec::new());
    };
    let raw = apply_lsp_semantic_delta(&[], &payload);
    Ok(decode_lsp_semantic_tokens(&raw, &legend))
}

#[tauri::command]
pub async fn lsp_code_lens(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspCodeLens>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_code_lens(&uri).await
}

#[tauri::command]
pub async fn lsp_document_symbol(
    uri: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspDocumentSymbol>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(Vec::new());
    };
    client.request_document_symbol(&uri).await
}

#[tauri::command]
pub async fn lsp_workspace_symbol(
    query: String,
    kind: Option<LspServerKind>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LspSymbolInformation>> {
    let mut results = Vec::new();
    let targets: Vec<LspServerKind> = match kind {
        Some(k) => vec![k],
        None => state.lsp.statuses().into_iter().map(|s| s.kind).collect(),
    };
    for server_kind in targets {
        if let Some(client) = state.lsp.client(server_kind)
            && let Ok(mut items) = client.request_workspace_symbol(&query).await
        {
            results.append(&mut items);
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn lsp_call_hierarchy(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<LspCallHierarchyResult> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(LspCallHierarchyResult::default());
    };
    client.request_call_hierarchy(&uri, position).await
}

#[tauri::command]
pub async fn lsp_type_hierarchy(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<LspTypeHierarchyResult> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(LspTypeHierarchyResult::default());
    };
    client.request_type_hierarchy(&uri, position).await
}

#[tauri::command]
pub async fn lsp_linked_editing_range(
    uri: String,
    position: LspPosition,
    state: State<'_, BackendState>,
) -> DcResult<Option<LspLinkedEditingRanges>> {
    let Ok(client) = resolve_running_client(&state, &uri, None).await else {
        return Ok(None);
    };
    client.request_linked_editing_range(&uri, position).await
}

#[tauri::command]
pub async fn lsp_detect_python_env(
    workspace_root: String,
    explicit_python_path: Option<String>,
    config_dir: Option<String>,
) -> DcResult<PythonEnvDiscoveryResult> {
    tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&workspace_root);
        let trusted = ensure_workspace_trusted(root_path, config_dir.as_deref()).is_ok();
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
pub async fn lsp_detect_java_env(
    workspace_root: String,
    config_dir: Option<String>,
) -> DcResult<JavaEnvironmentInfo> {
    tokio::task::spawn_blocking(move || {
        let root_path = PathBuf::from(&workspace_root);
        let trusted = ensure_workspace_trusted(&root_path, config_dir.as_deref()).is_ok();
        Ok(detect_java_environment(&root_path, trusted))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn lsp_clean_java_workspace_cache(workspace_root: String) -> DcResult<bool> {
    tokio::task::spawn_blocking(move || {
        clean_java_workspace_cache(Path::new(&workspace_root), None)
    })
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
/// Applies an LSP [`LspWorkspaceEdit`] atomically across confined workspace files after verifying
/// Workspace Trust. Returns the list of updated filesystem paths.
#[tauri::command]
pub async fn lsp_apply_workspace_edit(
    workspace_root: String,
    edit: LspWorkspaceEdit,
    config_dir: Option<String>,
) -> DcResult<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        apply_workspace_edit_to_disk(Path::new(&workspace_root), &edit, config_dir.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

pub(crate) fn apply_workspace_edit_to_disk(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    config_dir: Option<&str>,
) -> DcResult<Vec<String>> {
    ensure_workspace_trusted(workspace_root, config_dir)?;

    let mut staged: Vec<(PathBuf, String)> = Vec::with_capacity(edit.changes.len());
    for (uri, file_edits) in &edit.changes {
        if file_edits.is_empty() {
            continue;
        }
        let target_path = file_uri_to_path(uri).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid file URI: {uri}"),
            )
        })?;
        let confined = resolve_confined_path(workspace_root, &target_path)?;
        let original =
            std::fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        let updated = apply_lsp_text_edits(&original, file_edits);
        staged.push((confined, updated));
    }

    let mut modified_paths = Vec::with_capacity(staged.len());
    for (path, content) in staged {
        atomic_write_bytes(&path, content.as_bytes())?;
        modified_paths.push(path.to_string_lossy().into_owned());
    }
    Ok(modified_paths)
}

/// Applies LSP UTF-16 `TextEdit`s to `source` in reverse position order so offsets never drift.
pub(crate) fn apply_lsp_text_edits(source: &str, edits: &[LspTextEdit]) -> String {
    if edits.is_empty() {
        return source.to_owned();
    }

    let line_starts = compute_line_byte_starts(source);
    let mut byte_edits: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            let start = lsp_pos_to_byte_offset(source, &line_starts, e.range.start);
            let end = lsp_pos_to_byte_offset(source, &line_starts, e.range.end).max(start);
            (start, end, e.new_text.as_str())
        })
        .collect();

    // Sort in reverse order by (start, end) to apply cleanly without shifting earlier ranges.
    byte_edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let mut out = source.to_owned();
    for (start, end, replacement) in byte_edits {
        let s = start.min(out.len());
        let e = end.clamp(s, out.len());
        if out.is_char_boundary(s) && out.is_char_boundary(e) {
            out.replace_range(s..e, replacement);
        }
    }
    out
}

fn compute_line_byte_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0_usize];
    for (idx, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn lsp_pos_to_byte_offset(source: &str, line_starts: &[usize], pos: LspPosition) -> usize {
    let line_idx = (pos.line as usize).min(line_starts.len().saturating_sub(1));
    let line_start = line_starts[line_idx];
    let line_end = line_starts
        .get(line_idx + 1)
        .copied()
        .unwrap_or(source.len());
    let line_slice = &source[line_start..line_end];

    let mut utf16_col = 0_u32;
    for (rel_byte, ch) in line_slice.char_indices() {
        if ch == '\n' || ch == '\r' || utf16_col >= pos.character {
            return line_start + rel_byte;
        }
        utf16_col = utf16_col.saturating_add(ch.len_utf16() as u32);
    }
    line_end
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    #[test]
    fn applies_multifile_lsp_workspace_edit_with_utf16_offsets_and_trust_enforcement() {
        let dir = TempDir::new().expect("tempdir");
        let cfg_dir = dir.path().join("cfg");
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
        std::fs::create_dir_all(&ws).expect("ws dir");

        let file_a = ws.join("a.ts");
        let file_b = ws.join("b.ts");
        std::fs::write(&file_a, "const 🚀 = oldName();\nconst x = oldName();\n").expect("write a");
        std::fs::write(&file_b, "export function oldName() {}\n").expect("write b");

        let mut changes = BTreeMap::new();
        changes.insert(
            dc_lsp::path_to_file_uri(&file_a),
            vec![
                // 'const ' (6) + '🚀' (2 UTF-16 code units) + ' = ' (3) = char 11..18
                LspTextEdit {
                    range: LspRange::new(LspPosition::new(0, 11), LspPosition::new(0, 18)),
                    new_text: "newName".to_owned(),
                },
                LspTextEdit {
                    range: LspRange::new(LspPosition::new(1, 10), LspPosition::new(1, 17)),
                    new_text: "newName".to_owned(),
                },
            ],
        );
        changes.insert(
            dc_lsp::path_to_file_uri(&file_b),
            vec![LspTextEdit {
                range: LspRange::new(LspPosition::new(0, 16), LspPosition::new(0, 23)),
                new_text: "newName".to_owned(),
            }],
        );
        let edit = LspWorkspaceEdit { changes };
        let cfg_str = cfg_dir.to_string_lossy().into_owned();

        // Untrusted workspace MUST fail
        let denied = apply_workspace_edit_to_disk(&ws, &edit, Some(&cfg_str))
            .expect_err("untrusted edit must fail");
        assert_eq!(denied.code, DcErrorCode::PermissionDenied);

        // Trust workspace and apply
        dc_core::trust_folder(&cfg_dir, &ws).expect("trust folder");

        let modified = apply_workspace_edit_to_disk(&ws, &edit, Some(&cfg_str))
            .expect("trusted multi-file rename succeeds");
        assert_eq!(modified.len(), 2);
        assert_eq!(
            std::fs::read_to_string(&file_a).expect("read a"),
            "const 🚀 = newName();\nconst x = newName();\n"
        );
        assert_eq!(
            std::fs::read_to_string(&file_b).expect("read b"),
            "export function newName() {}\n"
        );
    }
}
