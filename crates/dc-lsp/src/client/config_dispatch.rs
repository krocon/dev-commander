use super::*;

pub(super) fn build_semantic_tokens_capabilities() -> Value {
    json!({
        "requests": {
            "range": true,
            "full": { "delta": true }
        },
        "tokenTypes": [
            "namespace", "type", "class", "enum", "interface", "struct",
            "typeParameter", "parameter", "variable", "property", "enumMember",
            "event", "function", "method", "macro", "keyword", "modifier",
            "comment", "string", "number", "regexp", "operator", "decorator"
        ],
        "tokenModifiers": [
            "declaration", "definition", "readonly", "static", "deprecated",
            "abstract", "async", "modification", "documentation", "defaultLibrary"
        ],
        "formats": ["relative"],
        "multilineTokenSupport": false,
        "overlappingTokenSupport": false
    })
}

pub(super) fn build_text_document_capabilities() -> Value {
    let completion = json!({
        "completionItem": {
            "snippetSupport": true,
            "commitCharactersSupport": true,
            "documentationFormat": ["markdown", "plaintext"],
            "deprecatedSupport": true,
            "preselectSupport": true,
            "tagSupport": { "valueSet": [1] },
            "insertReplaceSupport": true,
            "labelDetailsSupport": true,
            "resolveSupport": { "properties": ["documentation", "detail", "additionalTextEdits"] }
        }
    });
    let signature_help = json!({
        "signatureInformation": {
            "documentationFormat": ["markdown", "plaintext"],
            "parameterInformation": { "labelOffsetSupport": true },
            "activeParameterSupport": true
        }
    });
    let code_action = json!({
        "codeActionLiteralSupport": {
            "codeActionKind": {
                "valueSet": [
                    "quickfix", "refactor", "refactor.extract", "refactor.inline",
                    "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"
                ]
            }
        }
    });
    let semantic_tokens = build_semantic_tokens_capabilities();

    json!({
        "synchronization": {
            "didSave": true,
            "willSave": false,
            "dynamicRegistration": false
        },
        "completion": completion,
        "hover": { "contentFormat": ["markdown", "plaintext"] },
        "signatureHelp": signature_help,
        "declaration": { "linkSupport": true },
        "definition": { "linkSupport": true },
        "typeDefinition": { "linkSupport": true },
        "implementation": { "linkSupport": true },
        "references": {},
        "documentHighlight": {},
        "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
        "foldingRange": { "lineFoldingOnly": true },
        "selectionRange": {},
        "documentLink": { "tooltipSupport": true },
        "codeLens": {},
        "linkedEditingRange": {},
        "callHierarchy": {},
        "typeHierarchy": {},
        "rename": { "prepareSupport": true },
        "codeAction": code_action,
        "inlayHint": {},
        "formatting": {},
        "diagnostic": {
            "dynamicRegistration": false,
            "relatedDocumentSupport": true
        },
        "semanticTokens": semantic_tokens,
        "publishDiagnostics": {
            "tagSupport": { "valueSet": [1, 2] },
            "relatedInformation": true
        }
    })
}

/// Builds a 1:1 `workspace/configuration` JSON array tailored to each [`LspServerKind`].
pub fn build_workspace_configuration_response(kind: LspServerKind, params: &Value) -> Value {
    build_workspace_configuration_response_full(kind, params, None, true)
}

/// Builds a 1:1 `workspace/configuration` JSON array tailored to each [`LspServerKind`],
/// optionally injecting a discovered `python_path` for Python language servers.
pub fn build_workspace_configuration_response_with_python(
    kind: LspServerKind,
    params: &Value,
    python_path: Option<&str>,
) -> Value {
    build_workspace_configuration_response_full(kind, params, python_path, true)
}

/// Builds a 1:1 `workspace/configuration` JSON array with explicit Workspace Trust enforcement.
pub fn build_workspace_configuration_response_with_trust(
    kind: LspServerKind,
    params: &Value,
    workspace_trusted: bool,
) -> Value {
    build_workspace_configuration_response_full(kind, params, None, workspace_trusted)
}

/// Builds a 1:1 `workspace/configuration` JSON array for all 14 [`LspServerKind`] variants
/// with both Python path and Workspace Trust enforcement.
pub fn build_workspace_configuration_response_full(
    kind: LspServerKind,
    params: &Value,
    python_path: Option<&str>,
    workspace_trusted: bool,
) -> Value {
    let Some(items) = params.get("items").and_then(Value::as_array) else {
        return Value::Array(Vec::new());
    };
    let values: Vec<Value> = items
        .iter()
        .map(|item| {
            let section = item.get("section").and_then(Value::as_str).unwrap_or("");
            workspace_configuration_value(kind, section, python_path, workspace_trusted)
        })
        .collect();
    Value::Array(values)
}

pub(super) fn typescript_suggest_config() -> Value {
    json!({
        "autoImports": true,
        "completeFunctionCalls": false
    })
}

pub(super) fn typescript_preferences_config() -> Value {
    json!({
        "includeCompletionsForModuleExports": true,
        "includeCompletionsWithInsertText": true,
        "providePrefixAndSuffixTextForRename": false,
        "useAliasesForRenames": false
    })
}

pub(super) fn typescript_language_config() -> Value {
    json!({
        "suggest": typescript_suggest_config(),
        "preferences": typescript_preferences_config()
    })
}

pub(super) fn rust_analyzer_completion_config() -> Value {
    json!({
        "autoimport": { "enable": true },
        "postfix": { "enable": true },
        "callable": { "snippets": "fill_arguments" }
    })
}

pub(super) fn python_analysis_config() -> Value {
    json!({
        "autoImportCompletions": true,
        "typeCheckingMode": "standard",
        "useLibraryCodeForTypes": true,
        "inlayHints": {
            "variableTypes": true,
            "functionReturnTypes": true,
            "callArgumentNames": true,
            "pytestParameters": true
        }
    })
}

pub(super) fn python_language_config(python_path: Option<&str>) -> Value {
    let mut obj = serde_json::Map::new();
    if let Some(path) = python_path
        && !path.trim().is_empty()
    {
        obj.insert("pythonPath".to_owned(), Value::String(path.to_owned()));
    }
    obj.insert("analysis".to_owned(), python_analysis_config());
    Value::Object(obj)
}

pub(super) fn workspace_configuration_value(
    kind: LspServerKind,
    section: &str,
    python_path: Option<&str>,
    workspace_trusted: bool,
) -> Value {
    match kind {
        LspServerKind::TypeScript => match section {
            "" => json!({
                "typescript": typescript_language_config(),
                "javascript": typescript_language_config(),
                "vtsls": {
                    "autoUseWorkspaceTsdk": true,
                    "experimental": {
                        "completion": { "enableServerSideFuzzyMatch": true }
                    }
                }
            }),
            "typescript" | "javascript" => typescript_language_config(),
            "typescript.suggest" | "javascript.suggest" => typescript_suggest_config(),
            "typescript.preferences" | "javascript.preferences" => typescript_preferences_config(),
            "vtsls" => json!({
                "autoUseWorkspaceTsdk": true,
                "experimental": {
                    "completion": { "enableServerSideFuzzyMatch": true }
                }
            }),
            _ => Value::Null,
        },
        LspServerKind::Eslint => match section {
            "" | "eslint" => json!({
                "validate": ["javascript", "javascriptreact", "typescript", "typescriptreact", "vue", "svelte"],
                "format": { "enable": false },
                "codeAction": {
                    "disableRuleComment": { "enable": true, "location": "separateLine" },
                    "showDocumentation": { "enable": true }
                },
                "workingDirectory": { "mode": "auto" },
                "run": "onType"
            }),
            _ => Value::Null,
        },
        LspServerKind::Angular => match section {
            "" | "angular" => json!({
                "strictTemplates": true,
                "suggestFromAngular": true
            }),
            "typescript" => typescript_language_config(),
            _ => Value::Null,
        },
        LspServerKind::Vue => match section {
            "" | "vue" | "volar" => json!({
                "autoInsert": { "dotValue": true },
                "inlayHints": { "missingProps": true }
            }),
            "typescript" => typescript_language_config(),
            _ => Value::Null,
        },
        LspServerKind::Svelte => match section {
            "" | "svelte" => json!({
                "plugin": {
                    "typescript": { "enable": true, "diagnostics": { "enable": true } },
                    "css": { "enable": true },
                    "html": { "enable": true }
                }
            }),
            _ => Value::Null,
        },
        LspServerKind::Html => match section {
            "" | "html" => json!({
                "format": { "enable": true },
                "suggest": { "html5": true },
                "autoClosingTags": true
            }),
            _ => Value::Null,
        },
        LspServerKind::Css => match section {
            "" | "css" | "scss" | "less" => json!({
                "validate": true,
                "lint": { "unknownAtRules": "warning" },
                "completion": { "triggerPropertyValueCompletion": true }
            }),
            _ => Value::Null,
        },
        LspServerKind::Json => match section {
            "" | "json" => json!({
                "format": { "enable": true },
                "validate": { "enable": true }
            }),
            _ => Value::Null,
        },
        LspServerKind::Tailwind => match section {
            "" | "tailwindCSS" => json!({
                "validate": true,
                "lint": { "cssConflict": "warning" },
                "emmetCompletions": false
            }),
            _ => Value::Null,
        },
        LspServerKind::Sql => match section {
            "" | "sqls" | "sql" => json!({
                "lowercaseKeywords": false
            }),
            _ => Value::Null,
        },
        LspServerKind::RustAnalyzer => match section {
            "" | "rust-analyzer" => json!({
                "completion": rust_analyzer_completion_config()
            }),
            "rust-analyzer.completion" => rust_analyzer_completion_config(),
            "rust-analyzer.completion.autoimport" => json!({ "enable": true }),
            "rust-analyzer.completion.postfix" => json!({ "enable": true }),
            "rust-analyzer.completion.callable" => json!({ "snippets": "fill_arguments" }),
            _ => Value::Null,
        },
        LspServerKind::Python => match section {
            "" => json!({
                "python": python_language_config(python_path),
                "basedpyright": {
                    "analysis": python_analysis_config()
                },
                "pyright": {
                    "analysis": python_analysis_config()
                }
            }),
            "python" => python_language_config(python_path),
            "python.analysis" | "basedpyright.analysis" | "pyright.analysis" => {
                python_analysis_config()
            }
            "basedpyright" | "pyright" => json!({
                "analysis": python_analysis_config()
            }),
            _ => Value::Null,
        },
        LspServerKind::PythonRuff => match section {
            "" | "ruff" => json!({
                "organizeImports": true,
                "fixAll": true
            }),
            _ => Value::Null,
        },
        LspServerKind::Java => {
            let java_cfg = crate::java_env::java_lsp_settings_json(workspace_trusted);
            match section {
                "" => json!({ "java": java_cfg }),
                "java" => java_cfg,
                "java.autobuild" => java_cfg["autobuild"].clone(),
                "java.completion" => java_cfg["completion"].clone(),
                "java.import" => java_cfg["import"].clone(),
                "java.import.maven" => java_cfg["import"]["maven"].clone(),
                "java.import.gradle" => java_cfg["import"]["gradle"].clone(),
                "java.signatureHelp" => java_cfg["signatureHelp"].clone(),
                "java.inlayHints" => java_cfg["inlayHints"].clone(),
                "java.inlayHints.parameterNames" => {
                    java_cfg["inlayHints"]["parameterNames"].clone()
                }
                "java.sources" => java_cfg["sources"].clone(),
                _ => Value::Null,
            }
        }
        LspServerKind::Go => match section {
            "" | "gopls" => json!({ "staticcheck": true, "usePlaceholders": true }),
            _ => Value::Null,
        },
        LspServerKind::Clangd
        | LspServerKind::CSharp
        | LspServerKind::Php
        | LspServerKind::Ruby
        | LspServerKind::Kotlin
        | LspServerKind::Swift
        | LspServerKind::Bash
        | LspServerKind::Yaml
        | LspServerKind::Toml
        | LspServerKind::Dockerfile
        | LspServerKind::Lua
        | LspServerKind::Zig
        | LspServerKind::Terraform
        | LspServerKind::GraphQl
        | LspServerKind::Protobuf
        | LspServerKind::Custom => Value::Null,
    }
}

pub(super) fn push_bounded_log(logs: &Arc<RwLock<VecDeque<String>>>, line: String) {
    let mut guard = match logs.write() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if guard.len() >= MAX_RECENT_LOGS {
        guard.pop_front();
    }
    guard.push_back(line);
}

pub(super) async fn dispatch_incoming_message(ctx: &ReaderContext, msg: Value) {
    let has_id = msg.get("id").is_some();
    let method = msg.get("method").and_then(Value::as_str);

    // 1. Response to a client-initiated request (has `id`, no `method`).
    if has_id && method.is_none() {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            let sender = {
                let mut guard = ctx.pending.lock().await;
                guard.remove(&id)
            };
            if let Some(tx) = sender {
                let outcome = if let Some(err) = msg.get("error") {
                    let message = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("LSP server returned an error");
                    Err(DcError::new(DcErrorCode::Internal, message))
                } else {
                    Ok(msg.get("result").cloned().unwrap_or(Value::Null))
                };
                let _ = tx.send(outcome);
            }
        }
        return;
    }

    let encoding = match ctx.position_encoding.read() {
        Ok(g) => *g,
        Err(poisoned) => *poisoned.into_inner(),
    };

    // 2. Server-initiated request (has both `id` and `method`).
    if has_id && let Some(req_method) = method {
        let req_id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").unwrap_or(&Value::Null);

        if req_method == "workspace/applyEdit" {
            let label = params
                .get("label")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let parsed_edit = params
                .get("edit")
                .and_then(|e| parse_workspace_edit_with_ropes(e, &ctx.ropes, encoding));
            let Some(edit) = parsed_edit else {
                let reply = json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": { "applied": false, "failureReason": "empty workspace edit" }
                });
                if let Ok(framed) = encode_rpc_message(&reply) {
                    let _ = ctx.write_tx.send(framed);
                }
                return;
            };

            let seq = ctx.next_apply_edit_id.fetch_add(1, Ordering::Relaxed);
            let edit_id = format!("{:?}-{seq}", ctx.kind);
            let (tx, rx) = oneshot::channel::<(bool, Option<String>)>();
            {
                let mut guard = ctx.pending_apply_edits.lock().await;
                guard.insert(edit_id.clone(), tx);
            }
            let _ = ctx.events.send(LspEvent::ApplyEdit {
                edit_id: edit_id.clone(),
                kind: ctx.kind,
                label,
                edit,
            });

            // Wait asynchronously for user preview decision without blocking the reader pump!
            let write_tx = ctx.write_tx.clone();
            let pending_map = Arc::clone(&ctx.pending_apply_edits);
            tokio::spawn(async move {
                let (applied, failure_reason) =
                    match tokio::time::timeout(APPLY_EDIT_CONFIRM_TIMEOUT, rx).await {
                        Ok(Ok(decision)) => decision,
                        Ok(Err(_)) => (false, Some("workspace edit cancelled".to_owned())),
                        Err(_) => {
                            let mut guard = pending_map.lock().await;
                            guard.remove(&edit_id);
                            (
                                false,
                                Some("workspace edit preview confirmation timed out".to_owned()),
                            )
                        }
                    };
                let mut result_obj = json!({ "applied": applied });
                if let (Some(reason), Some(map)) = (failure_reason, result_obj.as_object_mut()) {
                    map.insert("failureReason".to_owned(), Value::String(reason));
                }
                let reply = json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": result_obj,
                });
                if let Ok(framed) = encode_rpc_message(&reply) {
                    let _ = write_tx.send(framed);
                }
            });
            return;
        }

        let response_result = match req_method {
            // LSP 3.17 requires the returned array to match `params.items.len()` 1:1.
            "workspace/configuration" => {
                let resolved_py = match ctx.python_path.read() {
                    Ok(g) => g.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                };
                build_workspace_configuration_response_full(
                    ctx.kind,
                    params,
                    resolved_py.as_deref(),
                    ctx.workspace_trusted,
                )
            }
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability" => Value::Null,
            _ => Value::Null,
        };
        let reply = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": response_result,
        });
        if let Ok(framed) = encode_rpc_message(&reply) {
            let _ = ctx.write_tx.send(framed);
        }
        return;
    }

    // 3. Server notification (has `method`, no `id`).
    let Some(notif_method) = method else {
        return;
    };
    let params = msg.get("params").unwrap_or(&Value::Null);

    match notif_method {
        "textDocument/publishDiagnostics" => {
            if let Some((uri, items)) =
                parse_publish_diagnostics_with_ropes(params, Some(ctx.kind), &ctx.ropes, encoding)
            {
                let key = normalize_uri_key(&uri);
                {
                    let mut guard = match ctx.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if items.is_empty() {
                        guard.remove(&key);
                        guard.remove(&uri);
                    } else {
                        guard.insert(key, items.clone());
                    }
                }
                let _ = ctx.events.send(LspEvent::Diagnostics {
                    kind: ctx.kind,
                    uri,
                    diagnostics: items,
                });
            }
        }
        "$/progress" => {
            if let Some(progress) = parse_progress_params(params) {
                let active_snapshot = {
                    let mut active = match ctx.active_progress.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if progress.done {
                        active.remove(&progress.token);
                    } else {
                        active.insert(progress.token.clone(), progress.clone());
                    }
                    active.values().next_back().cloned()
                };

                let snapshot = {
                    let mut guard = match ctx.status.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if let Some(current) = active_snapshot {
                        guard.state = LspServerState::Indexing;
                        guard.message = current
                            .message
                            .clone()
                            .or_else(|| Some(current.title.clone()));
                        guard.progress = Some(current);
                    } else {
                        guard.state = LspServerState::Ready;
                        guard.progress = None;
                        guard.message = Some("Ready".to_owned());
                    }
                    guard.clone()
                };
                let _ = ctx.events.send(LspEvent::Progress {
                    kind: ctx.kind,
                    progress,
                });
                let _ = ctx
                    .events
                    .send(LspEvent::StatusChanged { status: snapshot });
            }
        }
        "window/logMessage" | "window/showMessage" => {
            if let Some(message) = params.get("message").and_then(Value::as_str) {
                push_bounded_log(&ctx.logs, message.to_owned());
                let _ = ctx.events.send(LspEvent::LogMessage {
                    kind: ctx.kind,
                    message: message.to_owned(),
                });
            }
        }
        _ => {}
    }
}

pub(super) async fn mark_transport_closed(
    pending: &PendingMap,
    status: &Arc<RwLock<LspServerStatus>>,
    events: &broadcast::Sender<LspEvent>,
) {
    let mut guard = pending.lock().await;
    for (_, tx) in guard.drain() {
        let _ = tx.send(Err(DcError::new(
            DcErrorCode::IoError,
            "LSP server exited unexpectedly",
        )));
    }
    drop(guard);

    let snapshot = {
        let mut st = match status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if st.state != LspServerState::Stopped {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Disconnected".to_owned());
        }
        st.clone()
    };
    let _ = events.send(LspEvent::StatusChanged { status: snapshot });
}

pub(super) async fn mark_transport_error(
    error_message: &str,
    pending: &PendingMap,
    status: &Arc<RwLock<LspServerStatus>>,
    events: &broadcast::Sender<LspEvent>,
) {
    let mut guard = pending.lock().await;
    for (_, tx) in guard.drain() {
        let _ = tx.send(Err(DcError::new(DcErrorCode::IoError, error_message)));
    }
    drop(guard);

    let snapshot = {
        let mut st = match status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        st.state = LspServerState::Error;
        st.progress = None;
        st.message = Some(error_message.to_owned());
        st.clone()
    };
    let _ = events.send(LspEvent::StatusChanged { status: snapshot });
}
