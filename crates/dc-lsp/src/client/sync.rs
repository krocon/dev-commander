use super::*;

impl LspClient {
    /// Performs the LSP `initialize` handshake with a single workspace root.
    pub async fn initialize(&self, workspace_root: &Path) -> DcResult<Value> {
        self.initialize_with_folders(workspace_root, &[workspace_root.to_path_buf()])
            .await
    }

    /// Performs the LSP `initialize` handshake negotiating `positionEncodings: ["utf-8", "utf-16"]`
    /// and advertising multi-root `workspaceFolders` and full LSP 3.17 client capabilities.
    pub async fn initialize_with_folders(
        &self,
        workspace_root: &Path,
        workspace_folders: &[PathBuf],
    ) -> DcResult<Value> {
        let root_uri = path_to_file_uri(workspace_root);
        let folders_wire: Vec<Value> = if workspace_folders.is_empty() {
            let root_name = workspace_root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace");
            vec![json!({ "uri": root_uri, "name": root_name })]
        } else {
            workspace_folders
                .iter()
                .map(|folder| {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    json!({
                        "uri": path_to_file_uri(folder),
                        "name": name,
                    })
                })
                .collect()
        };

        let text_doc_caps = build_text_document_capabilities();
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "Dev Commander",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": folders_wire,
            "capabilities": {
                "general": {
                    "positionEncodings": ["utf-8", "utf-16"]
                },
                "workspace": {
                    "applyEdit": true,
                    "configuration": true,
                    "workspaceEdit": {
                        "documentChanges": true,
                        "resourceOperations": ["create", "rename", "delete"]
                    },
                    "workspaceFolders": true,
                    "didChangeWatchedFiles": { "dynamicRegistration": false },
                    "symbol": { "dynamicRegistration": false },
                    "diagnostics": { "refreshSupport": false }
                },
                "window": {
                    "workDoneProgress": true
                },
                "textDocument": text_doc_caps
            }
        });

        if self.kind == LspServerKind::TypeScript
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert(
                "initializationOptions".to_owned(),
                json!({
                    "preferences": {
                        "includeCompletionsForModuleExports": true,
                        "includeCompletionsWithInsertText": true,
                        "providePrefixAndSuffixTextForRename": false
                    }
                }),
            );
        }

        if self.kind == LspServerKind::Java
            && let Some(obj) = params.as_object_mut()
        {
            let bundles: Vec<String> = if self.workspace_trusted {
                match self.java_bundles.read() {
                    Ok(g) => g.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                }
            } else {
                Vec::new()
            };
            obj.insert(
                "initializationOptions".to_owned(),
                json!({
                    "bundles": bundles,
                    "settings": {
                        "java": crate::java_env::java_lsp_settings_json(self.workspace_trusted)
                    },
                    "extendedClientCapabilities": {
                        "classFileContentsSupport": true
                    }
                }),
            );
        }

        let extra_init_options = match self.initialization_options.read() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        if let Some(extra) = extra_init_options
            && !extra.is_null()
            && !matches!(&extra, Value::Object(map) if map.is_empty())
            && let Some(obj) = params.as_object_mut()
        {
            match obj.get_mut("initializationOptions") {
                Some(existing) => merge_json_value(existing, extra),
                None => {
                    obj.insert("initializationOptions".to_owned(), extra);
                }
            }
        }

        let result = self.send_request("initialize", params).await?;
        let mut negotiated_encoding = PositionEncoding::Utf16;
        if let Some(caps) = result.get("capabilities") {
            let summary = parse_server_capabilities_summary(caps);
            negotiated_encoding = summary.position_encoding;
            {
                let mut enc_guard = match self.position_encoding.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *enc_guard = negotiated_encoding;
            }
            {
                let mut guard = match self.capabilities_summary.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard = summary;
            }
            if let Some(legend) = parse_semantic_token_legend(caps) {
                let mut guard = match self.semantic_legend.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard = Some(legend);
            }
        }
        self.send_notification("initialized", json!({}))?;
        self.update_status(|st| {
            st.state = LspServerState::Ready;
            st.workspace_root = Some(workspace_root.to_string_lossy().into_owned());
            st.position_encoding = negotiated_encoding;
            if let Some(ver) = result
                .get("serverInfo")
                .and_then(|s| s.get("version"))
                .and_then(Value::as_str)
            {
                st.version = Some(ver.to_owned());
            }
            st.message = Some("Ready".to_owned());
        });
        Ok(result)
    }

    /// Notifies the server of added/removed workspace folders via `workspace/didChangeWorkspaceFolders`.
    pub fn did_change_workspace_folders(
        &self,
        added: &[PathBuf],
        removed: &[PathBuf],
    ) -> DcResult<()> {
        if added.is_empty() && removed.is_empty() {
            return Ok(());
        }
        let to_wire = |paths: &[PathBuf]| -> Vec<Value> {
            paths
                .iter()
                .map(|p| {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    json!({ "uri": path_to_file_uri(p), "name": name })
                })
                .collect()
        };
        self.send_notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {
                    "added": to_wire(added),
                    "removed": to_wire(removed),
                }
            }),
        )
    }

    /// Notifies the language server that a document has been opened in the editor.
    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> DcResult<()> {
        if self.ropes.get_open(uri).is_none() {
            self.ropes.upsert(uri, Rope::from_str(text));
        }
        {
            let mut opened = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            opened.insert(normalize_uri_key(uri), version);
        }
        self.send_notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    /// Low-level wire `textDocument/didChange` sender (updates standalone Rope store when invoked directly).
    pub fn did_change(
        &self,
        uri: &str,
        version: i32,
        changes: Vec<TextDocumentContentChange>,
    ) -> DcResult<()> {
        let enc = self.position_encoding();
        if let Some(mut rope) = self.ropes.get_open(uri) {
            for change in &changes {
                apply_wire_change_to_rope(&mut rope, change.range, &change.text, enc);
            }
            self.ropes.upsert(uri, rope);
        }
        self.send_did_change_wire(uri, version, changes)
    }

    pub(super) fn send_did_change_wire(
        &self,
        uri: &str,
        version: i32,
        changes: Vec<TextDocumentContentChange>,
    ) -> DcResult<()> {
        {
            let mut opened = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            opened.insert(normalize_uri_key(uri), version);
        }
        let wire_changes: Vec<Value> = changes
            .into_iter()
            .map(|change| match change.range {
                Some(range) => json!({ "range": range, "text": change.text }),
                None => json!({ "text": change.text }),
            })
            .collect();

        self.send_notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": wire_changes,
            }),
        )
    }

    /// Sends Rust-internal Rope mutation events to this server using its negotiated
    /// `PositionEncoding` and `textDocumentSync` capability (incremental when supported, full fallback).
    pub fn send_sync_mutations(
        &self,
        uri: &str,
        version: i32,
        post_edit_rope: &Rope,
        mutations: &[LspSyncMutation],
    ) -> DcResult<()> {
        if mutations.is_empty() {
            return Ok(());
        }
        let incremental_supported = self.capabilities_summary().incremental_sync;
        let has_full_reset = mutations
            .iter()
            .any(|m| matches!(m, LspSyncMutation::FullReset));

        if !incremental_supported || has_full_reset {
            return self.send_did_change_wire(
                uri,
                version,
                vec![TextDocumentContentChange::full(post_edit_rope.to_string())],
            );
        }

        let encoding = self.position_encoding();
        let mut wire_changes = Vec::new();
        for mutation in mutations {
            if let LspSyncMutation::Incremental(records) = mutation {
                for rec in records {
                    wire_changes.push(TextDocumentContentChange::incremental(
                        rec.to_wire_range(encoding),
                        rec.new_text.clone(),
                    ));
                }
            }
        }
        if wire_changes.is_empty() {
            return Ok(());
        }
        self.send_did_change_wire(uri, version, wire_changes)
    }

    /// Notifies the language server that a document was saved.
    pub fn did_save(&self, uri: &str, text: Option<&str>) -> DcResult<()> {
        let params = match text {
            Some(content) => json!({ "textDocument": { "uri": uri }, "text": content }),
            None => json!({ "textDocument": { "uri": uri } }),
        };
        self.send_notification("textDocument/didSave", params)
    }

    /// Notifies the language server that a document was closed and clears per-document caches.
    pub fn did_close(&self, uri: &str) -> DcResult<()> {
        let key = normalize_uri_key(uri);
        {
            let mut guard = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        {
            let mut guard = match self.diagnostics.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
            guard.remove(uri);
        }
        {
            let mut guard = match self.diagnostic_result_ids.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        {
            let mut guard = match self.semantic_cache.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        self.send_notification(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        )
    }
}
