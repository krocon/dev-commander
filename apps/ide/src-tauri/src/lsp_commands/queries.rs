use crate::commands::BackendState;
use crate::editor_commands::{
    ensure_uri_synced_from_editors, install_folding_ranges_for_uri, install_semantic_tokens_for_uri,
};
use crate::remote_routing::infer_language_for_uri;
use dc_core::DcResult;
use dc_lsp::{
    LocationQueryKind, LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext,
    LspCompletionItem, LspCompletionList, LspDecodedSemanticToken, LspDiagnostic,
    LspDocumentHighlight, LspDocumentLink, LspDocumentSymbol, LspFoldingRange, LspHover,
    LspInlayHint, LspLinkedEditingRanges, LspLocation, LspPosition, LspPrepareRenameResult,
    LspRange, LspSelectionRange, LspServerCapabilitiesSummary, LspServerKind, LspSignatureHelp,
    LspSymbolInformation, LspTextEdit, LspTypeHierarchyResult, LspWorkspaceEdit,
};
use tauri::State;

#[tauri::command]
pub async fn lsp_completion(
    uri: String,
    position: LspPosition,
    context: Option<LspCompletionContext>,
    state: State<'_, BackendState>,
) -> DcResult<LspCompletionList> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.completion",
            serde_json::json!({ "uri": uri, "position": position, "context": context }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.hover",
            serde_json::json!({ "uri": uri, "position": position }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.definition",
            serde_json::json!({ "uri": uri, "position": position }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(&state, "lsp.references", serde_json::json!({ "uri": uri, "position": position, "includeDeclaration": include_declaration })).await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.prepare_rename",
            serde_json::json!({ "uri": uri, "position": position }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "lsp.rename",
            serde_json::json!({ "uri": uri, "position": position, "newName": new_name }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.code_action",
            serde_json::json!({ "uri": uri, "range": range, "diagnostics": diagnostics }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        let lang = infer_language_for_uri(&uri, None);
        return crate::remote_routing::remote_call(&state, "lsp.format", serde_json::json!({ "uri": uri, "tabSize": tab_size, "insertSpaces": insert_spaces, "languageId": lang })).await;
    }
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
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "lsp.document_symbols",
            serde_json::json!({ "uri": uri }),
        )
        .await;
    }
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
