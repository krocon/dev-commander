use super::*;

pub(super) fn parse_editor_position_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspPosition> {
    let wire = parse_wire_position(value)?;
    Some(ropes.wire_to_editor(uri, wire, encoding))
}

pub(super) fn parse_editor_range_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspRange> {
    let wire = parse_wire_range(value)?;
    Some(ropes.wire_range_to_editor(uri, wire, encoding))
}

pub(super) fn parse_text_edit_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspTextEdit> {
    let range = parse_editor_range_for_uri(value.get("range")?, uri, ropes, encoding)?;
    let new_text = value.get("newText")?.as_str()?.to_owned();
    Some(LspTextEdit { range, new_text })
}

pub(super) fn parse_documentation(value: Option<&Value>) -> Option<String> {
    let doc = value?;
    if let Some(s) = doc.as_str() {
        return Some(s.to_owned());
    }
    doc.get("value")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

pub(super) fn parse_diagnostic_code(value: Option<&Value>) -> Option<String> {
    let code = value?;
    if let Some(s) = code.as_str() {
        return Some(s.to_owned());
    }
    if let Some(n) = code.as_i64() {
        return Some(n.to_string());
    }
    code.as_u64().map(|n| n.to_string())
}

pub(super) fn parse_diagnostic_tags(value: Option<&Value>) -> Vec<String> {
    let Some(arr) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tag| match tag.as_u64() {
            Some(1) => Some("unnecessary".to_owned()),
            Some(2) => Some("deprecated".to_owned()),
            _ => tag.as_str().map(ToOwned::to_owned),
        })
        .collect()
}

pub(super) fn parse_diagnostic_list(
    uri: &str,
    raw_items: &[Value],
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDiagnostic> {
    let mut diagnostics = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        let Some(range) = item
            .get("range")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
        else {
            continue;
        };
        let Some(message) = item.get("message").and_then(Value::as_str) else {
            continue;
        };
        let severity = item
            .get("severity")
            .and_then(Value::as_u64)
            .map(DiagnosticSeverity::from_lsp_code)
            .unwrap_or(DiagnosticSeverity::Error);
        let code = parse_diagnostic_code(item.get("code"));
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| server_kind.map(|k| k.short_label().to_owned()));
        let tags = parse_diagnostic_tags(item.get("tags"));

        diagnostics.push(LspDiagnostic {
            uri: uri.to_owned(),
            range,
            severity,
            code,
            source,
            server_kind,
            message: message.to_owned(),
            tags,
        });
    }
    diagnostics
}

/// Parses a `textDocument/publishDiagnostics` payload converting ranges against `ropes`.
pub fn parse_publish_diagnostics_with_ropes(
    params: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<(String, Vec<LspDiagnostic>)> {
    let uri = params.get("uri")?.as_str()?.to_owned();
    let raw_items = params.get("diagnostics")?.as_array()?;
    let diagnostics = parse_diagnostic_list(&uri, raw_items, server_kind, ropes, encoding);
    Some((uri, diagnostics))
}

/// Parses a `textDocument/publishDiagnostics` notification payload into `(uri, diagnostics)`.
pub fn parse_publish_diagnostics(params: &Value) -> Option<(String, Vec<LspDiagnostic>)> {
    parse_publish_diagnostics_with_ropes(
        params,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/diagnostic` pull response (`FullDocumentDiagnosticReport | UnchangedDocumentDiagnosticReport`),
/// returning the primary document report plus any `relatedDocuments` reports.
pub fn parse_document_diagnostic_report(
    uri: &str,
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspPullDiagnosticsResult> {
    if result.is_null() {
        return Vec::new();
    }
    let mut reports = Vec::new();
    let kind = result.get("kind").and_then(Value::as_str).unwrap_or("full");
    let result_id = result
        .get("resultId")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if kind == "unchanged" {
        reports.push(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id,
            unchanged: true,
            used_pull_protocol: true,
            diagnostics: Vec::new(),
        });
    } else {
        let items = result
            .get("items")
            .and_then(Value::as_array)
            .map(|arr| parse_diagnostic_list(uri, arr, server_kind, ropes, encoding))
            .unwrap_or_default();
        reports.push(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id,
            unchanged: false,
            used_pull_protocol: true,
            diagnostics: items,
        });
    }

    if let Some(related) = result.get("relatedDocuments").and_then(Value::as_object) {
        for (rel_uri, rel_val) in related {
            let rel_kind = rel_val
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("full");
            let rel_id = rel_val
                .get("resultId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            if rel_kind == "unchanged" {
                reports.push(LspPullDiagnosticsResult {
                    uri: rel_uri.clone(),
                    result_id: rel_id,
                    unchanged: true,
                    used_pull_protocol: true,
                    diagnostics: Vec::new(),
                });
            } else {
                let items = rel_val
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|arr| parse_diagnostic_list(rel_uri, arr, server_kind, ropes, encoding))
                    .unwrap_or_default();
                reports.push(LspPullDiagnosticsResult {
                    uri: rel_uri.clone(),
                    result_id: rel_id,
                    unchanged: false,
                    used_pull_protocol: true,
                    diagnostics: items,
                });
            }
        }
    }

    reports
}

/// Parses a `workspace/diagnostic` pull response (`WorkspaceDiagnosticReport`).
pub fn parse_workspace_diagnostic_report(
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspPullDiagnosticsResult> {
    let Some(items) = result.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut reports = Vec::with_capacity(items.len());
    for entry in items {
        let Some(uri) = entry.get("uri").and_then(Value::as_str) else {
            continue;
        };
        let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("full");
        let result_id = entry
            .get("resultId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if kind == "unchanged" {
            reports.push(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id,
                unchanged: true,
                used_pull_protocol: true,
                diagnostics: Vec::new(),
            });
        } else {
            let diagnostics = entry
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| parse_diagnostic_list(uri, arr, server_kind, ropes, encoding))
                .unwrap_or_default();
            reports.push(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id,
                unchanged: false,
                used_pull_protocol: true,
                diagnostics,
            });
        }
    }
    reports
}

/// Converts a typed `LspDiagnostic` (Editor coordinates) back into standard LSP 3.17 wire JSON
/// using `ropes` and `encoding` (e.g. for `textDocument/codeAction`).
pub fn diagnostic_to_lsp_wire_with_ropes(
    diag: &LspDiagnostic,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Value {
    let wire_range = ropes.editor_range_to_wire(&diag.uri, diag.range, encoding);
    let mut obj = json!({
        "range": wire_range,
        "severity": diag.severity.to_lsp_code(),
        "message": diag.message,
    });
    if let Some(map) = obj.as_object_mut() {
        if let Some(code) = &diag.code {
            map.insert("code".to_owned(), Value::String(code.clone()));
        }
        if let Some(source) = &diag.source {
            map.insert("source".to_owned(), Value::String(source.clone()));
        }
    }
    obj
}

/// Converts a typed `LspDiagnostic` back into wire JSON using default UTF-16 fallback.
pub fn diagnostic_to_lsp_wire(diag: &LspDiagnostic) -> Value {
    diagnostic_to_lsp_wire_with_ropes(diag, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub(super) fn parse_completion_label_details(
    val: Option<&Value>,
) -> Option<LspCompletionLabelDetails> {
    let obj = val?.as_object()?;
    let detail = obj
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if detail.is_none() && description.is_none() {
        return None;
    }
    Some(LspCompletionLabelDetails {
        detail,
        description,
    })
}

pub(super) fn parse_completion_text_edit_for_uri(
    val: Option<&Value>,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCompletionTextEdit> {
    let obj = val?.as_object()?;
    let new_text = obj.get("newText")?.as_str()?.to_owned();
    if let (Some(insert), Some(replace)) = (
        obj.get("insert")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding)),
        obj.get("replace")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding)),
    ) {
        return Some(LspCompletionTextEdit::InsertReplace {
            new_text,
            insert,
            replace,
        });
    }
    let range = obj
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))?;
    Some(LspCompletionTextEdit::TextEdit { range, new_text })
}

pub(super) fn parse_string_array(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Parses a single LSP 3.17 `CompletionItem`, converting ranges against `ropes` + `encoding`.
pub fn parse_completion_item_with_ropes(
    item: &Value,
    uri: &str,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCompletionItem> {
    let label = item.get("label")?.as_str()?.to_owned();
    let kind = item
        .get("kind")
        .and_then(Value::as_u64)
        .map(CompletionItemKind::from_lsp_code)
        .unwrap_or(CompletionItemKind::Text);
    let label_details = parse_completion_label_details(item.get("labelDetails"));
    let detail = item
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let documentation = parse_documentation(item.get("documentation"));
    let sort_text = item
        .get("sortText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let filter_text = item
        .get("filterText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let preselect = item
        .get("preselect")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let deprecated_flag = item
        .get("deprecated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let deprecated_tag = item
        .get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| tags.iter().any(|t| t.as_u64() == Some(1)));
    let deprecated = deprecated_flag || deprecated_tag;
    let insert_text = item
        .get("insertText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let insert_text_format = item
        .get("insertTextFormat")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let text_edit = parse_completion_text_edit_for_uri(item.get("textEdit"), uri, ropes, encoding);
    let additional_text_edits = item
        .get("additionalTextEdits")
        .and_then(Value::as_array)
        .map(|edits| {
            edits
                .iter()
                .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
                .collect()
        })
        .unwrap_or_default();
    let commit_characters = parse_string_array(item.get("commitCharacters"));
    let data = item.get("data").filter(|v| !v.is_null()).cloned();
    let source_label = server_kind.map(|k| k.short_label().to_owned());

    Some(LspCompletionItem {
        label,
        kind,
        label_details,
        detail,
        documentation,
        sort_text,
        filter_text,
        preselect,
        deprecated,
        insert_text,
        insert_text_format,
        text_edit,
        additional_text_edits,
        commit_characters,
        server_kind,
        source_label,
        data,
    })
}

/// Parses a single LSP 3.17 `CompletionItem`.
pub fn parse_completion_item(item: &Value) -> Option<LspCompletionItem> {
    parse_completion_item_with_ropes(
        item,
        "",
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Converts an [`LspCompletionItem`] (Editor coords) back into LSP 3.17 wire format for
/// `completionItem/resolve`, projecting ranges into `encoding` against `ropes`.
pub fn completion_item_to_lsp_wire_with_ropes(
    item: &LspCompletionItem,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("label".to_owned(), Value::String(item.label.clone()));
    obj.insert("kind".to_owned(), json!(item.kind.to_lsp_code()));
    if let Some(ld) = &item.label_details {
        let mut ld_obj = serde_json::Map::new();
        if let Some(d) = &ld.detail {
            ld_obj.insert("detail".to_owned(), Value::String(d.clone()));
        }
        if let Some(desc) = &ld.description {
            ld_obj.insert("description".to_owned(), Value::String(desc.clone()));
        }
        if !ld_obj.is_empty() {
            obj.insert("labelDetails".to_owned(), Value::Object(ld_obj));
        }
    }
    if let Some(detail) = &item.detail {
        obj.insert("detail".to_owned(), Value::String(detail.clone()));
    }
    if let Some(doc) = &item.documentation {
        obj.insert(
            "documentation".to_owned(),
            json!({ "kind": "markdown", "value": doc }),
        );
    }
    if let Some(sort_text) = &item.sort_text {
        obj.insert("sortText".to_owned(), Value::String(sort_text.clone()));
    }
    if let Some(filter_text) = &item.filter_text {
        obj.insert("filterText".to_owned(), Value::String(filter_text.clone()));
    }
    if item.preselect {
        obj.insert("preselect".to_owned(), Value::Bool(true));
    }
    if item.deprecated {
        obj.insert("deprecated".to_owned(), Value::Bool(true));
        obj.insert("tags".to_owned(), json!([1]));
    }
    if let Some(insert_text) = &item.insert_text {
        obj.insert("insertText".to_owned(), Value::String(insert_text.clone()));
    }
    if let Some(fmt) = item.insert_text_format {
        obj.insert("insertTextFormat".to_owned(), json!(fmt));
    }
    if let Some(edit) = &item.text_edit {
        let wire_edit = match edit {
            LspCompletionTextEdit::TextEdit { range, new_text } => {
                let wr = ropes.editor_range_to_wire(uri, *range, encoding);
                json!({ "range": wr, "newText": new_text })
            }
            LspCompletionTextEdit::InsertReplace {
                new_text,
                insert,
                replace,
            } => {
                let wi = ropes.editor_range_to_wire(uri, *insert, encoding);
                let wr = ropes.editor_range_to_wire(uri, *replace, encoding);
                json!({ "newText": new_text, "insert": wi, "replace": wr })
            }
        };
        obj.insert("textEdit".to_owned(), wire_edit);
    }
    if !item.additional_text_edits.is_empty() {
        let wire_edits: Vec<Value> = item
            .additional_text_edits
            .iter()
            .map(|e| {
                let wr = ropes.editor_range_to_wire(uri, e.range, encoding);
                json!({ "range": wr, "newText": e.new_text })
            })
            .collect();
        obj.insert("additionalTextEdits".to_owned(), Value::Array(wire_edits));
    }
    if !item.commit_characters.is_empty() {
        obj.insert("commitCharacters".to_owned(), json!(item.commit_characters));
    }
    if let Some(data) = &item.data {
        obj.insert("data".to_owned(), data.clone());
    }
    Value::Object(obj)
}

/// Converts an [`LspCompletionItem`] back into LSP 3.17 JSON wire format.
pub fn completion_item_to_lsp_wire(item: &LspCompletionItem) -> Value {
    completion_item_to_lsp_wire_with_ropes(
        item,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`)
/// with Rope-backed coordinate conversion and server attribution.
pub fn parse_completion_list_with_ropes(
    result: &Value,
    uri: &str,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> LspCompletionList {
    if let Some(arr) = result.as_array() {
        return LspCompletionList {
            is_incomplete: false,
            items: arr
                .iter()
                .filter_map(|it| {
                    parse_completion_item_with_ropes(it, uri, server_kind, ropes, encoding)
                })
                .collect(),
        };
    }
    if let Some(arr) = result.get("items").and_then(Value::as_array) {
        let is_incomplete = result
            .get("isIncomplete")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return LspCompletionList {
            is_incomplete,
            items: arr
                .iter()
                .filter_map(|it| {
                    parse_completion_item_with_ropes(it, uri, server_kind, ropes, encoding)
                })
                .collect(),
        };
    }
    LspCompletionList::default()
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`)
/// preserving the `isIncomplete` flag.
pub fn parse_completion_list(result: &Value) -> LspCompletionList {
    parse_completion_list_with_ropes(
        result,
        "",
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`).
pub fn parse_completion_response(result: &Value) -> Vec<LspCompletionItem> {
    parse_completion_list(result).items
}
