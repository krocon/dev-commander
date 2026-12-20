use super::*;

impl LspOrchestrator {
    // -----------------------------------------------------------------------
    // Multi-server merged intelligence operations
    // -----------------------------------------------------------------------

    /// Pulls and merges document diagnostics across all matching servers for `uri`
    /// (falling back to cached push diagnostics per server when pull is unsupported).
    pub async fn pull_document_diagnostics(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<LspPullDiagnosticsResult> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut merged_diags = Vec::new();
        let mut any_pull = false;
        let mut all_unchanged = !clients.is_empty();
        let mut last_result_id = None;

        for client in clients {
            if let Ok(report) = client.request_document_diagnostics(uri).await {
                any_pull |= report.used_pull_protocol;
                all_unchanged &= report.unchanged;
                if report.result_id.is_some() {
                    last_result_id = report.result_id;
                }
                merged_diags.extend(report.diagnostics);
            }
        }

        Ok(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id: last_result_id,
            unchanged: all_unchanged && any_pull,
            used_pull_protocol: any_pull,
            diagnostics: deduplicate_diagnostics(merged_diags),
        })
    }

    /// Pulls and merges workspace diagnostics across all running language servers.
    pub async fn pull_workspace_diagnostics(&self) -> DcResult<LspWorkspaceDiagnosticsResult> {
        let clients = self.all_clients();
        let mut merged_items = Vec::new();
        let mut merged_diags = Vec::new();
        let mut any_pull = false;

        for client in clients {
            if let Ok(res) = client.request_workspace_diagnostics().await {
                any_pull |= res.used_pull_protocol;
                merged_items.extend(res.documents);
                merged_diags.extend(res.diagnostics);
            }
        }

        Ok(LspWorkspaceDiagnosticsResult {
            used_pull_protocol: any_pull,
            documents: merged_items,
            diagnostics: deduplicate_diagnostics(merged_diags),
        })
    }

    /// Queries all matching servers for `uri` and merges completions with server source attribution.
    pub async fn merged_completion(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
        context: Option<LspCompletionContext>,
    ) -> DcResult<LspCompletionList> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        if clients.is_empty() {
            return Ok(LspCompletionList::default());
        }

        let mut is_incomplete = false;
        let mut merged: Vec<(usize, LspCompletionItem)> = Vec::new();
        let mut seen: HashSet<(String, Option<LspServerKind>)> = HashSet::new();

        for (priority_idx, client) in clients.into_iter().enumerate() {
            if let Ok(list) = client
                .request_completion_with_context(uri, position, context.clone())
                .await
            {
                is_incomplete |= list.is_incomplete;
                for item in list.items {
                    let key = (item.label.clone(), item.server_kind);
                    if seen.insert(key) {
                        merged.push((priority_idx, item));
                    }
                }
            }
        }

        merged.sort_by(|(p_a, a), (p_b, b)| {
            b.preselect
                .cmp(&a.preselect)
                .then_with(|| p_a.cmp(p_b))
                .then_with(|| {
                    a.sort_text
                        .as_deref()
                        .unwrap_or(&a.label)
                        .cmp(b.sort_text.as_deref().unwrap_or(&b.label))
                })
        });

        Ok(LspCompletionList {
            is_incomplete,
            items: merged.into_iter().map(|(_, it)| it).collect(),
        })
    }

    /// Resolves a completion item against the originating server (`item.server_kind`), falling back
    /// to the primary matching server.
    pub async fn resolve_completion_item(
        &self,
        uri: &str,
        language_id: Option<&str>,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let target = item
            .server_kind
            .and_then(|k| clients.iter().find(|c| c.kind() == k).cloned())
            .or_else(|| clients.into_iter().next());
        let Some(client) = target else {
            return Ok(item.clone());
        };
        client.resolve_completion_item_for_uri(uri, item).await
    }

    /// Queries all matching servers for hover at `position` and merges non-empty documentation blocks.
    pub async fn merged_hover(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspHover>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut blocks = Vec::new();
        let mut range = None;
        for client in clients {
            if let Ok(Some(hover)) = client.request_hover(uri, position).await {
                if range.is_none() {
                    range = hover.range;
                }
                if !hover.contents.trim().is_empty() {
                    blocks.push(hover.contents);
                }
            }
        }
        if blocks.is_empty() {
            Ok(None)
        } else {
            Ok(Some(LspHover {
                contents: blocks.join("\n\n---\n\n"),
                range,
            }))
        }
    }

    /// Queries all matching servers for `textDocument/codeAction` (routing diagnostics by `server_kind`)
    /// and merges preferred/quickfix actions.
    pub async fn merged_code_actions(
        &self,
        uri: &str,
        language_id: Option<&str>,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> DcResult<Vec<LspCodeAction>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut actions = Vec::new();
        for client in clients {
            let matching_diags: Vec<LspDiagnostic> = diagnostics
                .iter()
                .filter(|d| d.server_kind.is_none() || d.server_kind == Some(client.kind()))
                .cloned()
                .collect();
            if let Ok(items) = client
                .request_code_actions(uri, range, &matching_diags)
                .await
            {
                actions.extend(items);
            }
        }
        actions.sort_by_key(|a| std::cmp::Reverse(a.is_preferred));
        Ok(actions)
    }

    /// Requests document formatting honoring configured per-language server priority
    /// (`set_formatting_priority`), falling back to document server plan order.
    pub async fn formatted_edits(
        &self,
        uri: &str,
        language_id: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> DcResult<Vec<LspTextEdit>> {
        self.ensure_document_synced(uri, Some(language_id));
        let mut clients = self.clients_for_uri(uri, Some(language_id));
        if clients.is_empty() {
            return Ok(Vec::new());
        }

        let priority = self.formatting_priority_for(language_id);
        if !priority.is_empty() {
            clients.sort_by_key(|c| {
                priority
                    .iter()
                    .position(|&k| k == c.kind())
                    .unwrap_or(usize::MAX)
            });
        }

        for client in clients {
            if !client.capabilities_summary().supports_formatting {
                continue;
            }
            if let Ok(edits) = client
                .request_formatting(uri, tab_size, insert_spaces)
                .await
            {
                return Ok(edits);
            }
        }
        Ok(Vec::new())
    }

    /// Merges navigation locations across matching servers (`definition`, `declaration`,
    /// `typeDefinition`, `implementation`, `references`).
    pub async fn merged_locations(
        &self,
        uri: &str,
        language_id: Option<&str>,
        query: LocationQueryKind,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut out = Vec::new();
        for client in clients {
            let res = match query {
                LocationQueryKind::Definition => client.request_definition(uri, position).await,
                LocationQueryKind::Declaration => client.request_declaration(uri, position).await,
                LocationQueryKind::TypeDefinition => {
                    client.request_type_definition(uri, position).await
                }
                LocationQueryKind::Implementation => {
                    client.request_implementation(uri, position).await
                }
                LocationQueryKind::References {
                    include_declaration,
                } => {
                    client
                        .request_references(uri, position, include_declaration)
                        .await
                }
            };
            if let Ok(locs) = res {
                for loc in locs {
                    if !out.contains(&loc) {
                        out.push(loc);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Refreshes and decodes semantic tokens (in 0-based Unicode scalar coordinates) from the
    /// highest-priority matching server supporting semantic tokens.
    pub async fn refresh_semantic_tokens(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDecodedSemanticToken>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if client.semantic_token_legend().is_some()
                && let Ok(tokens) = client.request_semantic_tokens_decoded(uri).await
                && !tokens.is_empty()
            {
                return Ok(tokens);
            }
        }
        Ok(Vec::new())
    }

    /// Queries all active servers for `workspace/symbol` and merges results.
    pub async fn merged_workspace_symbols(
        &self,
        query: &str,
    ) -> DcResult<Vec<LspSymbolInformation>> {
        let mut symbols = Vec::new();
        for client in self.all_clients() {
            if let Ok(items) = client.request_workspace_symbol(query).await {
                symbols.extend(items);
            }
        }
        Ok(symbols)
    }

    /// Queries matching servers for `textDocument/documentSymbol`, returning the first non-empty hierarchy.
    pub async fn document_symbols(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDocumentSymbol>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(syms) = client.request_document_symbol(uri).await
                && !syms.is_empty()
            {
                return Ok(syms);
            }
        }
        Ok(Vec::new())
    }

    /// Queries matching servers for `textDocument/signatureHelp`.
    pub async fn signature_help(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspSignatureHelp>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(help)) = client.request_signature_help(uri, position).await {
                return Ok(Some(help));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/prepareRename`.
    pub async fn prepare_rename(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspPrepareRenameResult>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(prep)) = client.request_prepare_rename(uri, position).await {
                return Ok(Some(prep));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/rename`.
    pub async fn rename(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
        new_name: &str,
    ) -> DcResult<Option<LspWorkspaceEdit>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(edit)) = client.request_rename(uri, position, new_name).await {
                return Ok(Some(edit));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/inlayHint` and merges hints.
    pub async fn merged_inlay_hints(
        &self,
        uri: &str,
        language_id: Option<&str>,
        range: LspRange,
    ) -> DcResult<Vec<LspInlayHint>> {
        self.ensure_document_synced(uri, language_id);
        let mut hints = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_inlay_hints(uri, range).await {
                hints.extend(items);
            }
        }
        Ok(hints)
    }

    /// Queries matching servers for `textDocument/codeLens` and merges lenses.
    pub async fn merged_code_lenses(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspCodeLens>> {
        self.ensure_document_synced(uri, language_id);
        let mut lenses = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_code_lens(uri).await {
                lenses.extend(items);
            }
        }
        Ok(lenses)
    }

    /// Queries matching servers for `textDocument/callHierarchy`.
    pub async fn call_hierarchy(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<LspCallHierarchyResult> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(res) = client.request_call_hierarchy(uri, position).await
                && res.root.is_some()
            {
                return Ok(res);
            }
        }
        Ok(LspCallHierarchyResult::default())
    }

    /// Queries matching servers for `textDocument/typeHierarchy`.
    pub async fn type_hierarchy(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<LspTypeHierarchyResult> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(res) = client.request_type_hierarchy(uri, position).await
                && res.root.is_some()
            {
                return Ok(res);
            }
        }
        Ok(LspTypeHierarchyResult::default())
    }

    /// Queries matching servers for `textDocument/linkedEditingRange`.
    pub async fn linked_editing_range(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspLinkedEditingRanges>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(res)) = client.request_linked_editing_range(uri, position).await {
                return Ok(Some(res));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/documentHighlight` and merges occurrences.
    pub async fn merged_document_highlights(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Vec<LspDocumentHighlight>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_document_highlight(uri, position).await {
                for item in items {
                    if !out.contains(&item) {
                        out.push(item);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Queries matching servers for `textDocument/foldingRange` and merges unique fold ranges.
    pub async fn merged_folding_ranges(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspFoldingRange>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_folding_ranges(uri).await {
                for item in items {
                    if !out.iter().any(|e: &LspFoldingRange| {
                        e.start_line == item.start_line && e.end_line == item.end_line
                    }) {
                        out.push(item);
                    }
                }
            }
        }
        out.sort_by_key(|r| (r.start_line, r.end_line));
        Ok(out)
    }

    /// Queries matching servers for `textDocument/selectionRange`.
    pub async fn selection_ranges(
        &self,
        uri: &str,
        language_id: Option<&str>,
        positions: &[LspPosition],
    ) -> DcResult<Vec<LspSelectionRange>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(ranges) = client.request_selection_ranges(uri, positions).await
                && !ranges.is_empty()
            {
                return Ok(ranges);
            }
        }
        Ok(Vec::new())
    }

    /// Queries matching servers for `textDocument/documentLink` and merges unique links.
    pub async fn merged_document_links(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDocumentLink>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_document_links(uri).await {
                for item in items {
                    if !out.contains(&item) {
                        out.push(item);
                    }
                }
            }
        }
        Ok(out)
    }
}
