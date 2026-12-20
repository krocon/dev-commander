use super::*;

impl LspClient {
    /// Requests completion items at Editor `position` (1-based scalar) with optional LSP 3.17 context.
    pub async fn request_completion_with_context(
        &self,
        uri: &str,
        position: LspPosition,
        context: Option<LspCompletionContext>,
    ) -> DcResult<LspCompletionList> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let previous_id = {
            let mut active = self.active_completion_requests.lock().await;
            active.insert(uri.to_owned(), id)
        };
        if let Some(prev_id) = previous_id {
            {
                let mut pending = self.pending.lock().await;
                if let Some(tx) = pending.remove(&prev_id) {
                    let _ = tx.send(Err(DcError::new(
                        DcErrorCode::Cancelled,
                        format!("superseded completion request {prev_id}"),
                    )));
                }
            }
            let _ = self.send_notification("$/cancelRequest", json!({ "id": prev_id }));
        }

        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let mut params = json!({
            "textDocument": { "uri": uri },
            "position": wire_pos,
        });
        if let Some(ctx) = context
            && let Some(map) = params.as_object_mut()
        {
            let mut ctx_obj = serde_json::Map::new();
            ctx_obj.insert("triggerKind".to_owned(), json!(ctx.trigger_kind));
            if let Some(ch) = ctx.trigger_character {
                ctx_obj.insert("triggerCharacter".to_owned(), Value::String(ch));
            }
            map.insert("context".to_owned(), Value::Object(ctx_obj));
        }

        let res = self
            .send_request_with_id(id, "textDocument/completion", params)
            .await;

        {
            let mut active = self.active_completion_requests.lock().await;
            if active.get(uri).copied() == Some(id) {
                active.remove(uri);
            }
        }

        Ok(parse_completion_list_with_ropes(
            &res?,
            uri,
            Some(self.kind),
            &self.ropes,
            enc,
        ))
    }

    /// Requests completion items at Editor `position`.
    pub async fn request_completion(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspCompletionItem>> {
        self.request_completion_with_context(uri, position, None)
            .await
            .map(|list| list.items)
    }

    /// Resolves additional metadata for a completion item via `completionItem/resolve`
    /// converting edit ranges against `uri`'s Rope.
    pub async fn resolve_completion_item_for_uri(
        &self,
        uri: &str,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        let enc = self.position_encoding();
        let wire = completion_item_to_lsp_wire_with_ropes(item, uri, &self.ropes, enc);
        let res = self.send_request("completionItem/resolve", wire).await?;
        let Some(mut resolved) =
            parse_completion_item_with_ropes(&res, uri, Some(self.kind), &self.ropes, enc)
        else {
            return Ok(item.clone());
        };
        if resolved.label_details.is_none() {
            resolved.label_details.clone_from(&item.label_details);
        }
        if resolved.detail.is_none() {
            resolved.detail.clone_from(&item.detail);
        }
        if resolved.documentation.is_none() {
            resolved.documentation.clone_from(&item.documentation);
        }
        if resolved.sort_text.is_none() {
            resolved.sort_text.clone_from(&item.sort_text);
        }
        if resolved.filter_text.is_none() {
            resolved.filter_text.clone_from(&item.filter_text);
        }
        if resolved.insert_text.is_none() {
            resolved.insert_text.clone_from(&item.insert_text);
        }
        if resolved.insert_text_format.is_none() {
            resolved.insert_text_format = item.insert_text_format;
        }
        if resolved.text_edit.is_none() {
            resolved.text_edit.clone_from(&item.text_edit);
        }
        if resolved.additional_text_edits.is_empty() && !item.additional_text_edits.is_empty() {
            resolved
                .additional_text_edits
                .clone_from(&item.additional_text_edits);
        }
        if resolved.commit_characters.is_empty() && !item.commit_characters.is_empty() {
            resolved
                .commit_characters
                .clone_from(&item.commit_characters);
        }
        if resolved.data.is_none() {
            resolved.data.clone_from(&item.data);
        }
        if resolved.server_kind.is_none() {
            resolved.server_kind = item.server_kind.or(Some(self.kind));
        }
        if resolved.source_label.is_none() {
            resolved.source_label.clone_from(&item.source_label);
        }
        resolved.preselect |= item.preselect;
        resolved.deprecated |= item.deprecated;
        Ok(resolved)
    }

    /// Resolves additional metadata for a completion item via `completionItem/resolve`.
    pub async fn resolve_completion_item(
        &self,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        self.resolve_completion_item_for_uri("", item).await
    }

    /// Requests hover documentation at Editor `position`.
    pub async fn request_hover(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspHover>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_hover_response_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests symbol definition location(s) at Editor `position`.
    pub async fn request_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol declaration location(s) via `textDocument/declaration`.
    pub async fn request_declaration(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/declaration",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol type definition location(s) via `textDocument/typeDefinition`.
    pub async fn request_type_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/typeDefinition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol implementation location(s) via `textDocument/implementation`.
    pub async fn request_implementation(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/implementation",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests full semantic tokens for `uri` via `textDocument/semanticTokens/full`.
    pub async fn request_semantic_tokens_full(
        &self,
        uri: &str,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let res = self
            .send_request(
                "textDocument/semanticTokens/full",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Requests incremental semantic token deltas via `textDocument/semanticTokens/full/delta`.
    pub async fn request_semantic_tokens_delta(
        &self,
        uri: &str,
        previous_result_id: &str,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let res = self
            .send_request(
                "textDocument/semanticTokens/full/delta",
                json!({
                    "textDocument": { "uri": uri },
                    "previousResultId": previous_result_id,
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Requests semantic tokens for a specific Editor `range` via `textDocument/semanticTokens/range`.
    pub async fn request_semantic_tokens_range(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let res = self
            .send_request(
                "textDocument/semanticTokens/range",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Fetches semantic tokens for `uri` using `full/delta` when cached and supported (falling
    /// back to `full`), updates the per-URI delta cache, and decodes directly into 0-based
    /// Unicode scalar coordinates against `self.ropes`.
    pub async fn request_semantic_tokens_decoded(
        &self,
        uri: &str,
    ) -> DcResult<Vec<LspDecodedSemanticToken>> {
        let Some(legend) = self.semantic_token_legend() else {
            return Ok(Vec::new());
        };
        let caps = self.capabilities_summary();
        let key = normalize_uri_key(uri);
        let cached = {
            let guard = match self.semantic_cache.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.get(&key).cloned()
        };

        let (prev_data, response) = if caps.supports_semantic_tokens_delta
            && let Some((Some(prev_id), prev_vec)) = cached
        {
            match self.request_semantic_tokens_delta(uri, &prev_id).await {
                Ok(Some(resp)) => (prev_vec, Some(resp)),
                _ => (Vec::new(), self.request_semantic_tokens_full(uri).await?),
            }
        } else {
            (Vec::new(), self.request_semantic_tokens_full(uri).await?)
        };

        let Some(resp) = response else {
            return Ok(Vec::new());
        };
        let next_data = apply_lsp_semantic_delta(&prev_data, &resp);
        {
            let mut guard = match self.semantic_cache.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.insert(key, (resp.result_id.clone(), next_data.clone()));
        }

        let rope = self.ropes.resolve_rope(uri);
        let enc = self.position_encoding();
        Ok(decode_lsp_semantic_tokens_with_rope(
            &next_data,
            &legend,
            rope.as_ref(),
            enc,
        ))
    }

    /// Requests all references to the symbol at Editor `position`.
    pub async fn request_references(
        &self,
        uri: &str,
        position: LspPosition,
        include_declaration: bool,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/references",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                    "context": { "includeDeclaration": include_declaration },
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests workspace-wide symbol rename edits at Editor `position`.
    pub async fn request_rename(
        &self,
        uri: &str,
        position: LspPosition,
        new_name: &str,
    ) -> DcResult<Option<LspWorkspaceEdit>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/rename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                    "newName": new_name,
                }),
            )
            .await?;
        Ok(parse_workspace_edit_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests quick fixes and refactorings for Editor `range` and matching diagnostics.
    pub async fn request_code_actions(
        &self,
        uri: &str,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> DcResult<Vec<LspCodeAction>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let wire_diags: Vec<Value> = diagnostics
            .iter()
            .map(|d| diagnostic_to_lsp_wire_with_ropes(d, &self.ropes, enc))
            .collect();
        let res = self
            .send_request(
                "textDocument/codeAction",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                    "context": { "diagnostics": wire_diags },
                }),
            )
            .await?;
        Ok(parse_code_actions_with_ropes(
            &res,
            Some(self.kind),
            &self.ropes,
            enc,
        ))
    }

    /// Requests type and parameter inlay hints for Editor `range`.
    pub async fn request_inlay_hints(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Vec<LspInlayHint>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let res = self
            .send_request(
                "textDocument/inlayHint",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                }),
            )
            .await?;
        Ok(parse_inlay_hints_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests document formatting edits via `textDocument/formatting`.
    pub async fn request_formatting(
        &self,
        uri: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> DcResult<Vec<LspTextEdit>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/formatting",
                json!({
                    "textDocument": { "uri": uri },
                    "options": {
                        "tabSize": tab_size,
                        "insertSpaces": insert_spaces,
                    },
                }),
            )
            .await?;
        Ok(parse_text_edits_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests signature help at Editor `position` via `textDocument/signatureHelp`.
    pub async fn request_signature_help(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspSignatureHelp>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/signatureHelp",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_signature_help_with_encoding(&res, enc))
    }
}
