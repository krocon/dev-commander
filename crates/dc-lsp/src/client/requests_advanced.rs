use super::*;

impl LspClient {
    /// Validates whether the symbol at Editor `position` can be renamed via `textDocument/prepareRename`.
    pub async fn request_prepare_rename(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspPrepareRenameResult>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/prepareRename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let mut parsed = parse_prepare_rename_with_ropes(&res, uri, &self.ropes, enc);
        if let Some(ref mut prep) = parsed
            && prep.default_behavior
            && let Some(rope) = self.ropes.get_open(uri)
        {
            let line_idx = position.line.saturating_sub(1) as usize;
            if line_idx < rope.len_lines() {
                let mut line_str = rope.line(line_idx).to_string();
                while line_str.ends_with('\n') || line_str.ends_with('\r') {
                    line_str.pop();
                }
                let chars: Vec<char> = line_str.chars().collect();
                let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                let col_idx = (position.column.saturating_sub(1) as usize).min(chars.len());
                let anchor = if col_idx < chars.len() && is_ident(chars[col_idx]) {
                    Some(col_idx)
                } else if col_idx > 0 && is_ident(chars[col_idx - 1]) {
                    Some(col_idx - 1)
                } else {
                    None
                };
                if let Some(mid) = anchor {
                    let mut start = mid;
                    while start > 0 && is_ident(chars[start - 1]) {
                        start -= 1;
                    }
                    let mut end = mid + 1;
                    while end < chars.len() && is_ident(chars[end]) {
                        end += 1;
                    }
                    let word: String = chars[start..end].iter().collect();
                    prep.range = LspRange {
                        start: LspPosition::new(position.line, (start as u32) + 1),
                        end: LspPosition::new(position.line, (end as u32) + 1),
                    };
                    prep.placeholder = Some(word);
                }
            }
        }
        Ok(parsed)
    }

    /// Requests actionable CodeLenses via `textDocument/codeLens`.
    pub async fn request_code_lens(&self, uri: &str) -> DcResult<Vec<LspCodeLens>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/codeLens",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_code_lenses_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests hierarchical document symbols via `textDocument/documentSymbol`.
    pub async fn request_document_symbol(&self, uri: &str) -> DcResult<Vec<LspDocumentSymbol>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/documentSymbol",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_document_symbols_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Queries workspace symbols via `workspace/symbol`.
    pub async fn request_workspace_symbol(
        &self,
        query: &str,
    ) -> DcResult<Vec<LspSymbolInformation>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "workspace/symbol",
                json!({
                    "query": query,
                }),
            )
            .await?;
        Ok(parse_workspace_symbols_with_ropes(&res, &self.ropes, enc))
    }

    /// Prepares call hierarchy at Editor `position` and fetches incoming + outgoing calls.
    pub async fn request_call_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspCallHierarchyResult> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let prepared = self
            .send_request(
                "textDocument/prepareCallHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspCallHierarchyResult::default());
        };
        let Some(root) = parse_call_hierarchy_item_with_ropes(&first_raw, &self.ropes, enc) else {
            return Ok(LspCallHierarchyResult::default());
        };
        let incoming_raw = self
            .send_request("callHierarchy/incomingCalls", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let outgoing_raw = self
            .send_request("callHierarchy/outgoingCalls", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let incoming =
            parse_call_hierarchy_calls_with_ropes(&incoming_raw, "from", None, &self.ropes, enc);
        let outgoing = parse_call_hierarchy_calls_with_ropes(
            &outgoing_raw,
            "to",
            Some(&root.uri),
            &self.ropes,
            enc,
        );
        Ok(LspCallHierarchyResult {
            root: Some(root),
            incoming,
            outgoing,
        })
    }

    /// Prepares type hierarchy at Editor `position` and fetches supertypes + subtypes.
    pub async fn request_type_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspTypeHierarchyResult> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let prepared = self
            .send_request(
                "textDocument/prepareTypeHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspTypeHierarchyResult::default());
        };
        let Some(root) = parse_type_hierarchy_item_with_ropes(&first_raw, &self.ropes, enc) else {
            return Ok(LspTypeHierarchyResult::default());
        };
        let super_raw = self
            .send_request("typeHierarchy/supertypes", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let sub_raw = self
            .send_request("typeHierarchy/subtypes", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let supertypes = super_raw
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|it| parse_type_hierarchy_item_with_ropes(it, &self.ropes, enc))
                    .collect()
            })
            .unwrap_or_default();
        let subtypes = sub_raw
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|it| parse_type_hierarchy_item_with_ropes(it, &self.ropes, enc))
                    .collect()
            })
            .unwrap_or_default();
        Ok(LspTypeHierarchyResult {
            root: Some(root),
            supertypes,
            subtypes,
        })
    }

    /// Requests linked editing ranges at Editor `position` via `textDocument/linkedEditingRange`.
    pub async fn request_linked_editing_range(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspLinkedEditingRanges>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/linkedEditingRange",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_linked_editing_ranges_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests symbol occurrences in the current document via `textDocument/documentHighlight`.
    pub async fn request_document_highlight(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspDocumentHighlight>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/documentHighlight",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_document_highlights_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests server-computed code folding ranges via `textDocument/foldingRange`.
    pub async fn request_folding_ranges(&self, uri: &str) -> DcResult<Vec<LspFoldingRange>> {
        let res = self
            .send_request(
                "textDocument/foldingRange",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_folding_ranges(&res))
    }

    /// Requests semantic selection hierarchy via `textDocument/selectionRange` (Expand/Shrink Selection).
    pub async fn request_selection_ranges(
        &self,
        uri: &str,
        positions: &[LspPosition],
    ) -> DcResult<Vec<LspSelectionRange>> {
        let enc = self.position_encoding();
        let wire_positions: Vec<_> = positions
            .iter()
            .map(|&p| self.ropes.editor_to_wire(uri, p, enc))
            .collect();
        let res = self
            .send_request(
                "textDocument/selectionRange",
                json!({
                    "textDocument": { "uri": uri },
                    "positions": wire_positions,
                }),
            )
            .await?;
        Ok(parse_selection_ranges_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests clickable document links via `textDocument/documentLink`.
    pub async fn request_document_links(&self, uri: &str) -> DcResult<Vec<LspDocumentLink>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/documentLink",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_document_links_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Pulls document diagnostics via LSP 3.17 `textDocument/diagnostic` (using `previousResultId`
    /// and respecting `unchanged` responses), falling back to cached push diagnostics when the
    /// server does not advertise `diagnosticProvider`.
    pub async fn request_document_diagnostics(
        &self,
        uri: &str,
    ) -> DcResult<LspPullDiagnosticsResult> {
        let caps = self.capabilities_summary();
        if !caps.supports_pull_diagnostics {
            return Ok(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id: None,
                unchanged: false,
                used_pull_protocol: false,
                diagnostics: self.diagnostics_for_uri(uri),
            });
        }

        let key = normalize_uri_key(uri);
        let prev_id = {
            let guard = match self.diagnostic_result_ids.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.get(&key).cloned()
        };

        let mut params = json!({ "textDocument": { "uri": uri } });
        if let Some(id) = prev_id
            && let Some(map) = params.as_object_mut()
        {
            map.insert("previousResultId".to_owned(), Value::String(id));
        }

        let enc = self.position_encoding();
        let res = self.send_request("textDocument/diagnostic", params).await?;
        let reports =
            parse_document_diagnostic_report(uri, &res, Some(self.kind), &self.ropes, enc);

        let mut primary_report: Option<LspPullDiagnosticsResult> = None;
        for mut report in reports {
            let r_key = normalize_uri_key(&report.uri);
            if let Some(ref next_id) = report.result_id {
                let mut ids = match self.diagnostic_result_ids.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                ids.insert(r_key.clone(), next_id.clone());
            }
            if report.unchanged {
                report.diagnostics = self.diagnostics_for_uri(&report.uri);
            } else {
                {
                    let mut diags = match self.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if report.diagnostics.is_empty() {
                        diags.remove(&r_key);
                    } else {
                        diags.insert(r_key, report.diagnostics.clone());
                    }
                }
                let _ = self.events.send(LspEvent::Diagnostics {
                    kind: self.kind,
                    uri: report.uri.clone(),
                    diagnostics: report.diagnostics.clone(),
                });
            }
            if primary_report.is_none() {
                primary_report = Some(report);
            }
        }

        Ok(primary_report.unwrap_or(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id: None,
            unchanged: false,
            used_pull_protocol: true,
            diagnostics: Vec::new(),
        }))
    }

    /// Pulls workspace diagnostics via LSP 3.17 `workspace/diagnostic`, falling back to cached
    /// push diagnostics when the server does not advertise `workspaceDiagnostics`.
    pub async fn request_workspace_diagnostics(&self) -> DcResult<LspWorkspaceDiagnosticsResult> {
        let caps = self.capabilities_summary();
        if !caps.supports_workspace_pull_diagnostics {
            return Ok(LspWorkspaceDiagnosticsResult {
                used_pull_protocol: false,
                documents: Vec::new(),
                diagnostics: self.all_diagnostics(),
            });
        }

        let prev_entries: Vec<Value> = {
            let guard = match self.diagnostic_result_ids.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .map(|(uri, id)| json!({ "uri": uri, "value": id }))
                .collect()
        };

        let enc = self.position_encoding();
        let res = self
            .send_request(
                "workspace/diagnostic",
                json!({ "previousResultIds": prev_entries }),
            )
            .await?;
        let mut reports =
            parse_workspace_diagnostic_report(&res, Some(self.kind), &self.ropes, enc);

        for report in &mut reports {
            let r_key = normalize_uri_key(&report.uri);
            if let Some(ref next_id) = report.result_id {
                let mut ids = match self.diagnostic_result_ids.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                ids.insert(r_key.clone(), next_id.clone());
            }
            if report.unchanged {
                report.diagnostics = self.diagnostics_for_uri(&report.uri);
            } else {
                {
                    let mut diags = match self.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if report.diagnostics.is_empty() {
                        diags.remove(&r_key);
                    } else {
                        diags.insert(r_key, report.diagnostics.clone());
                    }
                }
                let _ = self.events.send(LspEvent::Diagnostics {
                    kind: self.kind,
                    uri: report.uri.clone(),
                    diagnostics: report.diagnostics.clone(),
                });
            }
        }

        Ok(LspWorkspaceDiagnosticsResult {
            used_pull_protocol: true,
            documents: reports,
            diagnostics: self.all_diagnostics(),
        })
    }

    /// Sends a `workspace/didChangeWatchedFiles` notification.
    pub fn did_change_watched_files(&self, changes: &[LspFileEvent]) -> DcResult<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let wire: Vec<Value> = changes
            .iter()
            .map(|ev| {
                json!({
                    "uri": ev.uri,
                    "type": ev.change_type as u32,
                })
            })
            .collect();
        self.send_notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": wire }),
        )
    }

    /// Sends Eclipse `jdtls` custom `java/classFileContents` request for a read-only `jdt://` URI.
    pub async fn request_java_classfile_contents(&self, uri: &str) -> DcResult<Option<String>> {
        let trimmed = uri.trim();
        if !trimmed.starts_with("jdt://") {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("java/classFileContents requires a jdt:// URI, got '{trimmed}'"),
            ));
        }
        let result = self
            .send_request("java/classFileContents", json!({ "uri": trimmed }))
            .await?;
        Ok(result.as_str().map(ToOwned::to_owned))
    }

    /// Performs an orderly LSP `shutdown` request followed by a flushed `exit` notification.
    pub async fn shutdown(&self) -> DcResult<()> {
        self.shutting_down.store(true, Ordering::SeqCst);
        let shutdown_result = self.send_request("shutdown", Value::Null).await;
        let _ = self.send_notification("exit", Value::Null);

        self.update_status(|st| {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Stopped".to_owned());
        });

        // Cancel any pending applyEdit waiters so spawned tasks exit immediately.
        {
            let mut apply_guard = self.pending_apply_edits.lock().await;
            for (_, tx) in apply_guard.drain() {
                let _ = tx.send((false, Some("LSP client shut down".to_owned())));
            }
        }

        // Allow writer pump to flush the `exit` notification before stopping child/tasks.
        tokio::time::sleep(Duration::from_millis(25)).await;

        {
            let mut child_guard = self.child.lock().await;
            if let Some(mut child) = child_guard.take()
                && tokio::time::timeout(SHUTDOWN_EXIT_GRACE, child.wait())
                    .await
                    .is_err()
            {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }

        {
            let mut tasks = self.tasks.lock().await;
            for handle in tasks.drain(..) {
                handle.abort();
            }
        }

        shutdown_result.map(|_| ())
    }

    pub(super) fn update_status(&self, f: impl FnOnce(&mut LspServerStatus)) {
        let snapshot = {
            let mut guard = match self.status.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            f(&mut guard);
            guard.clone()
        };
        let _ = self
            .events
            .send(LspEvent::StatusChanged { status: snapshot });
    }
}
