use super::*;

pub(super) fn slice_str_by_encoding(
    text: &str,
    start: usize,
    end: usize,
    encoding: PositionEncoding,
) -> String {
    if start >= end {
        return String::new();
    }
    match encoding {
        PositionEncoding::Utf8 => {
            let s = start.min(text.len());
            let e = end.clamp(s, text.len());
            let mut s_char = s;
            while s_char > 0 && !text.is_char_boundary(s_char) {
                s_char -= 1;
            }
            let mut e_char = e;
            while e_char < text.len() && !text.is_char_boundary(e_char) {
                e_char += 1;
            }
            text.get(s_char..e_char).unwrap_or_default().to_owned()
        }
        PositionEncoding::Utf16 => {
            let mut u16_pos = 0_usize;
            let mut out = String::new();
            for ch in text.chars() {
                let next = u16_pos + ch.len_utf16();
                if next > start && u16_pos < end {
                    out.push(ch);
                }
                u16_pos = next;
                if u16_pos >= end {
                    break;
                }
            }
            out
        }
        PositionEncoding::Utf32 => text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect(),
    }
}

/// Parses a `textDocument/signatureHelp` response respecting negotiated `PositionEncoding`
/// for `[start, end]` parameter label offsets.
pub fn parse_signature_help_with_encoding(
    result: &Value,
    encoding: PositionEncoding,
) -> Option<LspSignatureHelp> {
    if result.is_null() {
        return None;
    }
    let raw_sigs = result.get("signatures")?.as_array()?;
    let mut signatures = Vec::with_capacity(raw_sigs.len());
    for sig in raw_sigs {
        let Some(label) = sig.get("label").and_then(Value::as_str) else {
            continue;
        };
        let documentation = parse_documentation(sig.get("documentation"));
        let parameters = sig
            .get("parameters")
            .and_then(Value::as_array)
            .map(|params| {
                params
                    .iter()
                    .filter_map(|p| {
                        let p_label = match p.get("label")? {
                            Value::String(s) => s.clone(),
                            Value::Array(pair) if pair.len() == 2 => {
                                let start = pair[0].as_u64()? as usize;
                                let end = pair[1].as_u64()? as usize;
                                slice_str_by_encoding(label, start, end, encoding)
                            }
                            _ => return None,
                        };
                        Some(LspParameterInfo {
                            label: p_label,
                            documentation: parse_documentation(p.get("documentation")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        signatures.push(LspSignatureInfo {
            label: label.to_owned(),
            documentation,
            parameters,
        });
    }
    if signatures.is_empty() {
        return None;
    }
    let active_signature = result
        .get("activeSignature")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let active_parameter = result
        .get("activeParameter")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    Some(LspSignatureHelp {
        signatures,
        active_signature,
        active_parameter,
    })
}

/// Parses a `textDocument/signatureHelp` response.
pub fn parse_signature_help(result: &Value) -> Option<LspSignatureHelp> {
    parse_signature_help_with_encoding(result, PositionEncoding::Utf16)
}

/// Parses a `textDocument/prepareRename` response
/// (`Range | { range, placeholder } | { defaultBehavior: boolean } | null`)
/// with Rope coordinate conversion.
pub fn parse_prepare_rename_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspPrepareRenameResult> {
    if result.is_null() {
        return None;
    }
    if let Some(default_behavior) = result.get("defaultBehavior").and_then(Value::as_bool) {
        if !default_behavior {
            return None;
        }
        return Some(LspPrepareRenameResult {
            range: LspRange::default(),
            placeholder: None,
            default_behavior: true,
        });
    }
    if let Some(range) = result
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
    {
        let placeholder = result
            .get("placeholder")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        return Some(LspPrepareRenameResult {
            range,
            placeholder,
            default_behavior: false,
        });
    }
    let range = parse_editor_range_for_uri(result, uri, ropes, encoding)?;
    Some(LspPrepareRenameResult {
        range,
        placeholder: None,
        default_behavior: false,
    })
}

/// Parses a `textDocument/prepareRename` response (`Range | { range, placeholder } | null`).
pub fn parse_prepare_rename(result: &Value) -> Option<LspPrepareRenameResult> {
    parse_prepare_rename_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/codeLens` response with Rope coordinate conversion.
pub fn parse_code_lenses_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCodeLens> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let cmd = item.get("command");
            let title = cmd
                .and_then(|c| c.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Lens")
                .to_owned();
            let command = cmd
                .and_then(|c| c.get("command"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let arguments = cmd
                .and_then(|c| c.get("arguments"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            Some(LspCodeLens {
                range,
                title,
                command,
                arguments,
            })
        })
        .collect()
}

/// Parses a `textDocument/codeLens` response.
pub fn parse_code_lenses(result: &Value) -> Vec<LspCodeLens> {
    parse_code_lenses_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

pub(super) fn parse_single_document_symbol_with_ropes(
    item: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspDocumentSymbol> {
    let name = item.get("name")?.as_str()?.to_owned();
    let kind = item
        .get("kind")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(13);
    let detail = item
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if let Some(range) = item
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
    {
        let selection_range = item
            .get("selectionRange")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
            .unwrap_or(range);
        let children = item
            .get("children")
            .and_then(Value::as_array)
            .map(|c| {
                c.iter()
                    .filter_map(|child| {
                        parse_single_document_symbol_with_ropes(child, uri, ropes, encoding)
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Some(LspDocumentSymbol {
            name,
            detail,
            kind,
            range,
            selection_range,
            children,
        });
    }
    // SymbolInformation fallback
    let sym_uri = item
        .get("location")
        .and_then(|l| l.get("uri"))
        .and_then(Value::as_str)
        .unwrap_or(uri);
    let range = item
        .get("location")
        .and_then(|l| l.get("range"))
        .and_then(|v| parse_editor_range_for_uri(v, sym_uri, ropes, encoding))?;
    Some(LspDocumentSymbol {
        name,
        detail,
        kind,
        range,
        selection_range: range,
        children: Vec::new(),
    })
}

/// Parses a `textDocument/documentSymbol` response with Rope coordinate conversion.
pub fn parse_document_symbols_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentSymbol> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|it| parse_single_document_symbol_with_ropes(it, uri, ropes, encoding))
        .collect()
}

/// Parses a `textDocument/documentSymbol` response (`DocumentSymbol[] | SymbolInformation[]`).
pub fn parse_document_symbols(result: &Value) -> Vec<LspDocumentSymbol> {
    parse_document_symbols_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `workspace/symbol` response converting each symbol's location against its URI Rope.
pub fn parse_workspace_symbols_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspSymbolInformation> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_owned();
            let kind = item
                .get("kind")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(13);
            let loc = item.get("location")?;
            let uri = loc.get("uri")?.as_str()?.to_owned();
            let range = loc
                .get("range")
                .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
                .unwrap_or_default();
            let container_name = item
                .get("containerName")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspSymbolInformation {
                name,
                kind,
                location: LspLocation { uri, range },
                container_name,
            })
        })
        .collect()
}

/// Parses a `workspace/symbol` response (`SymbolInformation[] | WorkspaceSymbol[]`).
pub fn parse_workspace_symbols(result: &Value) -> Vec<LspSymbolInformation> {
    parse_workspace_symbols_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub fn parse_call_hierarchy_item_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCallHierarchyItem> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let range = parse_editor_range_for_uri(item.get("range")?, &uri, ropes, encoding)?;
    let selection_range = item
        .get("selectionRange")
        .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
        .unwrap_or(range);
    Some(LspCallHierarchyItem {
        name: item.get("name")?.as_str()?.to_owned(),
        kind: item
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(12),
        uri,
        range,
        selection_range,
        detail: item
            .get("detail")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        raw: Some(item.clone()),
    })
}

pub fn parse_call_hierarchy_item(item: &Value) -> Option<LspCallHierarchyItem> {
    parse_call_hierarchy_item_with_ropes(item, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub fn parse_call_hierarchy_calls_with_ropes(
    result: &Value,
    item_field: &str,
    from_ranges_uri: Option<&str>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCallHierarchyCall> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            let item =
                parse_call_hierarchy_item_with_ropes(entry.get(item_field)?, ropes, encoding)?;
            let range_uri = from_ranges_uri.unwrap_or(item.uri.as_str());
            let from_ranges = entry
                .get("fromRanges")
                .and_then(Value::as_array)
                .map(|rs| {
                    rs.iter()
                        .filter_map(|v| parse_editor_range_for_uri(v, range_uri, ropes, encoding))
                        .collect()
                })
                .unwrap_or_default();
            Some(LspCallHierarchyCall { item, from_ranges })
        })
        .collect()
}

pub fn parse_call_hierarchy_calls(result: &Value, item_field: &str) -> Vec<LspCallHierarchyCall> {
    parse_call_hierarchy_calls_with_ropes(
        result,
        item_field,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

pub fn parse_type_hierarchy_item_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspTypeHierarchyItem> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let range = parse_editor_range_for_uri(item.get("range")?, &uri, ropes, encoding)?;
    let selection_range = item
        .get("selectionRange")
        .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
        .unwrap_or(range);
    Some(LspTypeHierarchyItem {
        name: item.get("name")?.as_str()?.to_owned(),
        kind: item
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(5),
        uri,
        range,
        selection_range,
        detail: item
            .get("detail")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        raw: Some(item.clone()),
    })
}

pub fn parse_type_hierarchy_item(item: &Value) -> Option<LspTypeHierarchyItem> {
    parse_type_hierarchy_item_with_ropes(item, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

/// Parses a `textDocument/linkedEditingRange` response with Rope coordinate conversion.
pub fn parse_linked_editing_ranges_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspLinkedEditingRanges> {
    if result.is_null() {
        return None;
    }
    let ranges: Vec<LspRange> = result
        .get("ranges")?
        .as_array()?
        .iter()
        .filter_map(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
        .collect();
    if ranges.is_empty() {
        return None;
    }
    let word_pattern = result
        .get("wordPattern")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Some(LspLinkedEditingRanges {
        ranges,
        word_pattern,
    })
}

/// Parses a `textDocument/linkedEditingRange` response.
pub fn parse_linked_editing_ranges(result: &Value) -> Option<LspLinkedEditingRanges> {
    parse_linked_editing_ranges_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/documentHighlight` response with Rope coordinate conversion.
pub fn parse_document_highlights_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentHighlight> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let kind = item
                .get("kind")
                .and_then(Value::as_u64)
                .map(LspDocumentHighlightKind::from_lsp_code)
                .unwrap_or(LspDocumentHighlightKind::Text);
            Some(LspDocumentHighlight { range, kind })
        })
        .collect()
}

/// Parses a `textDocument/foldingRange` response, converting 0-based LSP lines to 1-based Editor lines.
pub fn parse_folding_ranges(result: &Value) -> Vec<LspFoldingRange> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let start_line_0 = u32::try_from(item.get("startLine")?.as_u64()?).ok()?;
            let end_line_0 = u32::try_from(item.get("endLine")?.as_u64()?).ok()?;
            if end_line_0 <= start_line_0 {
                return None;
            }
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .and_then(|k| match k {
                    "comment" => Some(LspFoldingRangeKind::Comment),
                    "imports" => Some(LspFoldingRangeKind::Imports),
                    "region" => Some(LspFoldingRangeKind::Region),
                    _ => None,
                });
            let collapsed_text = item
                .get("collapsedText")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspFoldingRange {
                start_line: start_line_0.saturating_add(1),
                end_line: end_line_0.saturating_add(1),
                kind,
                collapsed_text,
            })
        })
        .collect()
}

pub(super) fn parse_single_selection_range_with_ropes(
    item: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
    depth: usize,
) -> Option<LspSelectionRange> {
    if depth > 64 {
        return None;
    }
    let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
    let parent = item
        .get("parent")
        .filter(|p| !p.is_null())
        .and_then(|p| parse_single_selection_range_with_ropes(p, uri, ropes, encoding, depth + 1))
        .map(Box::new);
    Some(LspSelectionRange { range, parent })
}

/// Parses a `textDocument/selectionRange` response with Rope coordinate conversion.
pub fn parse_selection_ranges_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspSelectionRange> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| parse_single_selection_range_with_ropes(item, uri, ropes, encoding, 0))
        .collect()
}

/// Parses a `textDocument/documentLink` response with Rope coordinate conversion.
pub fn parse_document_links_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentLink> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let target = item
                .get("target")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let tooltip = item
                .get("tooltip")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspDocumentLink {
                range,
                target,
                tooltip,
            })
        })
        .collect()
}
