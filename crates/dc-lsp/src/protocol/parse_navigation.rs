use super::*;

pub(super) fn capability_enabled(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

/// Extracts negotiated encoding and server capabilities from `initialize.result.capabilities`.
pub fn parse_server_capabilities_summary(caps: &Value) -> LspServerCapabilitiesSummary {
    let position_encoding =
        PositionEncoding::from_lsp_str(caps.get("positionEncoding").and_then(Value::as_str));

    let comp = caps.get("completionProvider");
    let completion_trigger_characters =
        parse_string_array(comp.and_then(|c| c.get("triggerCharacters")));
    let completion_commit_characters =
        parse_string_array(comp.and_then(|c| c.get("allCommitCharacters")));
    let completion_resolve_provider = comp
        .and_then(|c| c.get("resolveProvider"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let sig = caps.get("signatureHelpProvider");
    let signature_help_trigger_characters =
        parse_string_array(sig.and_then(|s| s.get("triggerCharacters")));
    let signature_help_retrigger_characters =
        parse_string_array(sig.and_then(|s| s.get("retriggerCharacters")));

    let incremental_sync = match caps.get("textDocumentSync") {
        Some(Value::Number(n)) => n.as_u64() == Some(2),
        Some(Value::Object(map)) => map.get("change").and_then(Value::as_u64) == Some(2),
        _ => false,
    };

    let save_include_text = match caps.get("textDocumentSync").and_then(|s| s.get("save")) {
        Some(Value::Object(map)) => map
            .get("includeText")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        _ => false,
    };

    let diag_provider = caps.get("diagnosticProvider");
    let supports_pull_diagnostics = capability_enabled(diag_provider);
    let supports_workspace_pull_diagnostics = diag_provider
        .and_then(|d| d.get("workspaceDiagnostics"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let supports_formatting = capability_enabled(caps.get("documentFormattingProvider"));
    let supports_semantic_tokens_delta = caps
        .get("semanticTokensProvider")
        .and_then(|st| st.get("full"))
        .and_then(|f| f.get("delta"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let supports_implementation = capability_enabled(caps.get("implementationProvider"));
    let supports_type_definition = capability_enabled(caps.get("typeDefinitionProvider"));
    let supports_document_highlight = capability_enabled(caps.get("documentHighlightProvider"));
    let supports_folding_range = capability_enabled(caps.get("foldingRangeProvider"));
    let supports_selection_range = capability_enabled(caps.get("selectionRangeProvider"));
    let supports_document_link = capability_enabled(caps.get("documentLinkProvider"));
    let supports_linked_editing = capability_enabled(caps.get("linkedEditingRangeProvider"));
    let supports_call_hierarchy = capability_enabled(caps.get("callHierarchyProvider"));
    let supports_type_hierarchy = capability_enabled(caps.get("typeHierarchyProvider"));
    let supports_prepare_rename = caps
        .get("renameProvider")
        .and_then(|r| r.get("prepareProvider"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let supports_workspace_folders_change = caps
        .get("workspace")
        .and_then(|w| w.get("workspaceFolders"))
        .and_then(|wf| wf.get("changeNotifications"))
        .map(|v| match v {
            Value::Bool(b) => *b,
            Value::String(s) => !s.is_empty(),
            _ => false,
        })
        .unwrap_or(false);

    LspServerCapabilitiesSummary {
        position_encoding,
        completion_trigger_characters,
        completion_commit_characters,
        completion_resolve_provider,
        signature_help_trigger_characters,
        signature_help_retrigger_characters,
        incremental_sync,
        save_include_text,
        supports_pull_diagnostics,
        supports_workspace_pull_diagnostics,
        supports_formatting,
        supports_semantic_tokens_delta,
        supports_implementation,
        supports_type_definition,
        supports_document_highlight,
        supports_folding_range,
        supports_selection_range,
        supports_document_link,
        supports_linked_editing,
        supports_call_hierarchy,
        supports_type_hierarchy,
        supports_prepare_rename,
        supports_workspace_folders_change,
    }
}

pub(super) fn extract_hover_contents(contents: &Value) -> String {
    if let Some(s) = contents.as_str() {
        return s.to_owned();
    }
    if let Some(obj) = contents.as_object()
        && let Some(val) = obj.get("value").and_then(Value::as_str)
    {
        return val.to_owned();
    }
    if let Some(arr) = contents.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .map(extract_hover_contents)
            .filter(|s| !s.is_empty())
            .collect();
        return parts.join("\n\n");
    }
    String::new()
}

/// Parses a `textDocument/hover` response (`Hover | null`) with Rope coordinate conversion.
pub fn parse_hover_response_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspHover> {
    if result.is_null() {
        return None;
    }
    let contents = extract_hover_contents(result.get("contents")?);
    if contents.is_empty() {
        return None;
    }
    let range = result
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding));
    Some(LspHover { contents, range })
}

/// Parses a `textDocument/hover` response (`Hover | null`).
pub fn parse_hover_response(result: &Value) -> Option<LspHover> {
    parse_hover_response_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

pub(super) fn parse_single_location_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspLocation> {
    if let (Some(uri), Some(raw_range)) =
        (item.get("uri").and_then(Value::as_str), item.get("range"))
    {
        let range = parse_editor_range_for_uri(raw_range, uri, ropes, encoding)?;
        return Some(LspLocation {
            uri: uri.to_owned(),
            range,
        });
    }
    // LSP LocationLink fallback
    let target_uri = item.get("targetUri")?.as_str()?;
    let target_range = item
        .get("targetSelectionRange")
        .or_else(|| item.get("targetRange"))
        .and_then(|v| parse_editor_range_for_uri(v, target_uri, ropes, encoding))?;
    Some(LspLocation {
        uri: target_uri.to_owned(),
        range: target_range,
    })
}

/// Parses `definition`/`declaration`/`typeDefinition`/`implementation`/`references` responses
/// converting each location's range against its target URI Rope.
pub fn parse_location_response_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspLocation> {
    if result.is_null() {
        return Vec::new();
    }
    if let Some(arr) = result.as_array() {
        return arr
            .iter()
            .filter_map(|item| parse_single_location_with_ropes(item, ropes, encoding))
            .collect();
    }
    parse_single_location_with_ropes(result, ropes, encoding)
        .into_iter()
        .collect()
}

/// Parses `textDocument/definition` or `textDocument/references` responses.
pub fn parse_location_response(result: &Value) -> Vec<LspLocation> {
    parse_location_response_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub(super) fn parse_resource_operation(entry: &Value) -> Option<LspResourceOperation> {
    let kind = entry.get("kind")?.as_str()?;
    let opts = entry.get("options");
    match kind {
        "create" => {
            let uri = entry.get("uri")?.as_str()?.to_owned();
            let overwrite = opts
                .and_then(|o| o.get("overwrite"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_exists = opts
                .and_then(|o| o.get("ignoreIfExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::CreateFile {
                uri,
                overwrite,
                ignore_if_exists,
            })
        }
        "rename" => {
            let old_uri = entry.get("oldUri")?.as_str()?.to_owned();
            let new_uri = entry.get("newUri")?.as_str()?.to_owned();
            let overwrite = opts
                .and_then(|o| o.get("overwrite"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_exists = opts
                .and_then(|o| o.get("ignoreIfExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::RenameFile {
                old_uri,
                new_uri,
                overwrite,
                ignore_if_exists,
            })
        }
        "delete" => {
            let uri = entry.get("uri")?.as_str()?.to_owned();
            let recursive = opts
                .and_then(|o| o.get("recursive"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_not_exists = opts
                .and_then(|o| o.get("ignoreIfNotExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::DeleteFile {
                uri,
                recursive,
                ignore_if_not_exists,
            })
        }
        _ => None,
    }
}

/// Parses a `WorkspaceEdit` supporting `changes`, `documentChanges` (`TextDocumentEdit`),
/// and `CreateFile` / `RenameFile` / `DeleteFile` resource operations, preserving the exact
/// LSP `documentChanges` execution order and converting every edit range against its document Rope.
pub fn parse_workspace_edit_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspWorkspaceEdit> {
    if result.is_null() {
        return None;
    }
    let mut changes: BTreeMap<String, Vec<LspTextEdit>> = BTreeMap::new();
    let mut resource_operations: Vec<LspResourceOperation> = Vec::new();
    let mut ordered_operations: Vec<LspDocumentChangeStep> = Vec::new();

    if let Some(map) = result.get("changes").and_then(Value::as_object) {
        for (uri, raw_edits) in map {
            if let Some(arr) = raw_edits.as_array() {
                let edits: Vec<LspTextEdit> = arr
                    .iter()
                    .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
                    .collect();
                if !edits.is_empty() {
                    changes.entry(uri.clone()).or_default().extend(edits);
                }
            }
        }
    }

    if let Some(doc_changes) = result.get("documentChanges").and_then(Value::as_array) {
        // Track renamed URIs so a `TextDocumentEdit` following `RenameFile(a -> b)` decodes
        // UTF-8/UTF-16 wire positions against `a`'s live Rope/disk content if `b` is not yet open.
        let mut renamed_source_uri: HashMap<String, String> = HashMap::new();
        for entry in doc_changes {
            if let Some(op) = parse_resource_operation(entry) {
                if let LspResourceOperation::RenameFile {
                    old_uri, new_uri, ..
                } = &op
                {
                    let origin = renamed_source_uri
                        .get(&normalize_uri_key(old_uri))
                        .cloned()
                        .unwrap_or_else(|| old_uri.clone());
                    renamed_source_uri.insert(normalize_uri_key(new_uri), origin);
                }
                resource_operations.push(op.clone());
                ordered_operations.push(LspDocumentChangeStep::ResourceOp { operation: op });
                continue;
            }
            let Some(uri) = entry
                .get("textDocument")
                .and_then(|td| td.get("uri"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let Some(arr) = entry.get("edits").and_then(Value::as_array) else {
                continue;
            };
            let lookup_uri = if ropes.get_open(uri).is_some() {
                uri
            } else {
                renamed_source_uri
                    .get(&normalize_uri_key(uri))
                    .map(String::as_str)
                    .unwrap_or(uri)
            };
            let edits: Vec<LspTextEdit> = arr
                .iter()
                .filter_map(|e| parse_text_edit_for_uri(e, lookup_uri, ropes, encoding))
                .collect();
            if !edits.is_empty() {
                changes
                    .entry(uri.to_owned())
                    .or_default()
                    .extend(edits.clone());
                ordered_operations.push(LspDocumentChangeStep::TextEdits {
                    uri: uri.to_owned(),
                    edits,
                });
            }
        }
    }

    if changes.is_empty() && resource_operations.is_empty() && ordered_operations.is_empty() {
        None
    } else {
        Some(LspWorkspaceEdit {
            changes,
            resource_operations,
            ordered_operations,
        })
    }
}

/// Parses a `WorkspaceEdit` supporting both `changes` and `documentChanges`.
pub fn parse_workspace_edit(result: &Value) -> Option<LspWorkspaceEdit> {
    parse_workspace_edit_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

/// Parses a `textDocument/codeAction` response with Rope coordinate conversion and server tag.
pub fn parse_code_actions_with_ropes(
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCodeAction> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?.to_owned();
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let is_preferred = item
                .get("isPreferred")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let edit = item
                .get("edit")
                .and_then(|e| parse_workspace_edit_with_ropes(e, ropes, encoding));
            Some(LspCodeAction {
                title,
                kind,
                is_preferred,
                edit,
                server_kind,
            })
        })
        .collect()
}

/// Parses a `textDocument/codeAction` response.
pub fn parse_code_actions(result: &Value) -> Vec<LspCodeAction> {
    parse_code_actions_with_ropes(
        result,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/inlayHint` response with Rope coordinate conversion.
pub fn parse_inlay_hints_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspInlayHint> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let position =
                parse_editor_position_for_uri(item.get("position")?, uri, ropes, encoding)?;
            let label = match item.get("label")? {
                Value::String(s) => s.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p.get("value").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(""),
                _ => return None,
            };
            let kind = item.get("kind").and_then(Value::as_u64).map(|k| match k {
                1 => "type".to_owned(),
                2 => "parameter".to_owned(),
                _ => "other".to_owned(),
            });
            let padding_left = item
                .get("paddingLeft")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let padding_right = item
                .get("paddingRight")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspInlayHint {
                position,
                label,
                kind,
                padding_left,
                padding_right,
            })
        })
        .collect()
}

/// Parses a `textDocument/inlayHint` response.
pub fn parse_inlay_hints(result: &Value) -> Vec<LspInlayHint> {
    parse_inlay_hints_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/formatting` response (`TextEdit[] | null`) with Rope conversion.
pub fn parse_text_edits_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspTextEdit> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
        .collect()
}

/// Parses a `textDocument/formatting` response (`TextEdit[] | null`).
pub fn parse_text_edits(result: &Value) -> Vec<LspTextEdit> {
    parse_text_edits_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `$/progress` notification payload into `LspProgressStatus`.
pub fn parse_progress_params(params: &Value) -> Option<LspProgressStatus> {
    let token = match params.get("token")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let val = params.get("value")?;
    let kind = val.get("kind")?.as_str()?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Indexing")
        .to_owned();
    let message = val
        .get("message")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let percentage = val
        .get("percentage")
        .and_then(Value::as_u64)
        .and_then(|p| u32::try_from(p).ok());
    let done = kind == "end";

    Some(LspProgressStatus {
        token,
        title,
        message,
        percentage,
        done,
    })
}
