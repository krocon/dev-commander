//! Pure, Tauri-free Language Server Protocol orchestrator (`crates/dc-lsp`): JSON-RPC 2.0
//! framing (`protocol`), server discovery & pre-flight probing (`discovery`, `preflight`), and
//! async multi-server [`LspClient`] / [`LspOrchestrator`] (`client`).

pub mod angular_launch;
pub mod client;
pub mod custom;
pub mod discovery;
pub mod installer;
pub mod java_env;
pub mod position;
pub mod preflight;
pub mod protocol;
pub mod python_env;
pub mod registry;
pub mod semantic_tokens;
pub mod workspace_edit;

pub use client::{
    LocationQueryKind, LspClient, LspEvent, LspOrchestrator,
    build_workspace_configuration_response, build_workspace_configuration_response_full,
    build_workspace_configuration_response_with_python,
    build_workspace_configuration_response_with_trust, file_uri_to_path, path_to_file_uri,
    server_kind_for_language_id, server_kind_for_path,
};
pub use custom::{
    CustomLspConfigFile, CustomLspServerSpec, CustomLspServersSnapshot,
    PROJECT_CUSTOM_LSP_REL_PATH, PROJECT_LSP_APPROVALS_FILE, ProjectLspServerEntry,
    USER_CUSTOM_LSP_FILE, approve_project_lsp_server, compute_custom_server_spec_hash,
    effective_custom_servers_for_workspace, load_custom_servers_snapshot,
    load_project_custom_servers_confined, load_user_custom_servers, save_user_custom_servers,
    validate_custom_server_spec,
};
pub use discovery::{
    DetectedServer, DocumentServerPlan, RustRunnableKind, RustRunnableTarget,
    ServerDiscoverySource, detect_cargo_workspace_root, detect_language_servers,
    detect_language_servers_for_trust, detect_language_servers_for_trust_with_dir,
    detect_language_servers_with_env, detect_language_servers_with_env_and_trust,
    detect_project_root_for_file, extract_rust_runnable_targets, find_executable_in_path,
    server_kinds_for_language_id, server_kinds_for_path,
};
pub use installer::{
    LspServerInstaller, MAX_LSP_ARCHIVE_ENTRIES, MAX_LSP_DOWNLOAD_BYTES, MAX_LSP_EXTRACTED_BYTES,
};
pub use java_env::{
    JDTLS_INSTALL_HINT, JavaBuildTool, JavaEnvProbeConfig, JavaEnvironmentInfo, JdkInstallation,
    JdtlsInstallation, JdtlsLaunchMode, MIN_JDTLS_JAVA_MAJOR, build_jdtls_launch_command,
    clean_java_workspace_cache, compute_jdtls_data_dir, default_os_cache_dir,
    detect_java_build_tool, detect_java_environment, detect_java_environment_with_probe,
    java_lsp_settings_json, parse_java_major_version,
};
pub use position::{
    DocumentRopeStore, LspIncrementalChange, LspSyncMutation, PositionEncoding, WirePosition,
    WireRange, apply_editor_text_edits, apply_wire_change_to_rope, editor_pos_to_rope_char,
    editor_pos_to_wire, editor_range_to_wire, normalize_uri_key, rope_line_content_chars,
    wire_pos_to_editor, wire_pos_to_rope_char, wire_range_to_editor, wire_semantic_span_to_scalar,
};
pub use preflight::{
    DEFAULT_PREFLIGHT_TIMEOUT, PreFlightFailure, PreFlightFailureKind, PreFlightOutcome,
    RUST_ANALYZER_INSTALL_HINT, classify_probe_output, is_likely_rustup_shim_path,
    is_rustup_proxied_lsp_binary, probe_server_binary, probe_server_binary_with_timeout,
    requires_preflight_probe, verify_server_preflight,
};
pub use protocol::{
    CompletionItemKind, DiagnosticSeverity, FileChangeType, LspCallHierarchyCall,
    LspCallHierarchyItem, LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext,
    LspCompletionItem, LspCompletionLabelDetails, LspCompletionList, LspCompletionTextEdit,
    LspDiagnostic, LspDocumentHighlight, LspDocumentHighlightKind, LspDocumentLink,
    LspDocumentSymbol, LspFileEvent, LspFoldingRange, LspFoldingRangeKind, LspHover, LspInlayHint,
    LspLinkedEditingRanges, LspLocation, LspParameterInfo, LspPosition, LspPrepareRenameResult,
    LspProgressStatus, LspPullDiagnosticsResult, LspRange, LspSelectionRange,
    LspServerCapabilitiesSummary, LspServerInstanceKey, LspServerKind, LspServerState,
    LspServerStatus, LspSignatureHelp, LspSignatureInfo, LspSymbolInformation, LspTextEdit,
    LspTypeHierarchyItem, LspTypeHierarchyResult, LspWorkspaceDiagnosticsResult, LspWorkspaceEdit,
    MAX_HEADER_LINE_BYTES, MAX_HEADERS_PER_MESSAGE, MAX_RPC_MESSAGE_BYTES,
    TextDocumentContentChange, completion_item_to_lsp_wire, completion_item_to_lsp_wire_with_ropes,
    diagnostic_to_lsp_wire, diagnostic_to_lsp_wire_with_ropes, encode_rpc_bytes,
    encode_rpc_message, parse_call_hierarchy_calls, parse_call_hierarchy_calls_with_ropes,
    parse_call_hierarchy_item, parse_call_hierarchy_item_with_ropes, parse_code_actions,
    parse_code_actions_with_ropes, parse_code_lenses, parse_code_lenses_with_ropes,
    parse_completion_item, parse_completion_item_with_ropes, parse_completion_list,
    parse_completion_list_with_ropes, parse_completion_response, parse_document_diagnostic_report,
    parse_document_highlights_with_ropes, parse_document_links_with_ropes, parse_document_symbols,
    parse_document_symbols_with_ropes, parse_folding_ranges, parse_hover_response,
    parse_hover_response_with_ropes, parse_inlay_hints, parse_inlay_hints_with_ropes,
    parse_linked_editing_ranges, parse_linked_editing_ranges_with_ropes, parse_location_response,
    parse_location_response_with_ropes, parse_prepare_rename, parse_prepare_rename_with_ropes,
    parse_progress_params, parse_publish_diagnostics, parse_publish_diagnostics_with_ropes,
    parse_selection_ranges_with_ropes, parse_server_capabilities_summary, parse_signature_help,
    parse_signature_help_with_encoding, parse_text_edits, parse_text_edits_with_ropes,
    parse_type_hierarchy_item, parse_type_hierarchy_item_with_ropes,
    parse_workspace_diagnostic_report, parse_workspace_edit, parse_workspace_edit_with_ropes,
    parse_workspace_symbols, parse_workspace_symbols_with_ropes, read_rpc_message,
    read_rpc_message_sync,
};
pub use python_env::{
    PythonDiscoveryEnv, PythonEnvDiscoveryResult, PythonEnvSource, PythonEnvironment,
    detect_python_environment, detect_python_environment_with_env, find_python_in_venv,
    read_pyvenv_cfg_version, venv_bin_dir, workspace_venv_bin_dirs,
};
pub use registry::{
    InstalledLspLockFile, InstalledLspServerLock, LspArchiveKind, LspInstallProgress,
    LspInstallResult, LspInstallStage, LspInstallStrategy, LspRegistryArtifact, LspRegistryEntry,
    LspRegistryFile, LspRegistryServerStatus, current_target_platform, find_registry_entry,
    list_lsp_registry_statuses, load_installed_servers_lock, lsp_registry_entries,
    save_installed_servers_lock,
};
pub use semantic_tokens::{
    DetectedWebLspServer, LspDecodedSemanticToken, LspSemanticTokenLegend,
    LspSemanticTokensDeltaResponse, LspSemanticTokensEdit, WebLspServerKind,
    apply_lsp_semantic_delta, decode_lsp_semantic_tokens, decode_lsp_semantic_tokens_with_rope,
    detect_web_language_servers, detect_web_language_servers_with_env, parse_semantic_token_legend,
    parse_semantic_tokens_response,
};
pub use workspace_edit::{
    LspAppliedWorkspaceEdit, LspDocumentChangeStep, LspResourceOperation, LspResourceOperationKind,
    LspResourceOperationPreview, LspWorkspaceEditFilePreview, LspWorkspaceEditPreview,
    ValidatedEditStep, apply_workspace_edit_confined, effective_ordered_steps,
    preview_workspace_edit, validate_workspace_edit_steps,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Arc;
    use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

    async fn write_framed<W: AsyncWrite + Unpin>(writer: &mut W, payload: &Value) {
        let bytes = encode_rpc_message(payload).expect("encode mock rpc message");
        writer.write_all(&bytes).await.expect("write mock message");
        writer.flush().await.expect("flush mock message");
    }

    /// Deterministic in-memory JSON-RPC 2.0 Mock LSP Server running over `tokio::io::duplex`.
    async fn run_mock_lsp_server<R, W>(reader: R, mut writer: W)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let mut buf_reader = BufReader::new(reader);
        let mut documents: HashMap<String, String> = HashMap::new();

        while let Ok(Some(msg)) = read_rpc_message(&mut buf_reader).await {
            let id = msg.get("id").cloned();
            let Some(method) = msg.get("method").and_then(Value::as_str) else {
                continue;
            };
            let params = msg.get("params").unwrap_or(&Value::Null);

            match method {
                "initialize" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "serverInfo": { "name": "dc-mock-lsp", "version": "1.0.0" },
                                "capabilities": {
                                    "textDocumentSync": 2,
                                    "completionProvider": { "triggerCharacters": ["."] },
                                    "hoverProvider": true,
                                    "definitionProvider": true,
                                    "referencesProvider": true,
                                    "renameProvider": true,
                                    "codeActionProvider": true,
                                    "inlayHintProvider": true,
                                    "documentFormattingProvider": true,
                                    "declarationProvider": true,
                                    "typeDefinitionProvider": true,
                                    "semanticTokensProvider": {
                                        "legend": {
                                            "tokenTypes": ["namespace", "function", "parameter", "variable"],
                                            "tokenModifiers": ["declaration", "readonly"]
                                        },
                                        "full": { "delta": true },
                                        "range": true
                                    }
                                }
                            }
                        }),
                    )
                    .await;
                }
                "initialized" => {
                    // Emit a $/progress sequence to verify progress tracking.
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "$/progress",
                            "params": {
                                "token": "idx-1",
                                "value": { "kind": "begin", "title": "Indexing workspace", "percentage": 50 }
                            }
                        }),
                    )
                    .await;
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "$/progress",
                            "params": {
                                "token": "idx-1",
                                "value": { "kind": "end", "title": "Indexing workspace", "message": "Done" }
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/didOpen" => {
                    let uri = params["textDocument"]["uri"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    let text = params["textDocument"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    documents.insert(uri.clone(), text.clone());
                    publish_mock_diagnostics(&mut writer, &uri, &text).await;
                }
                "textDocument/didChange" => {
                    let uri = params["textDocument"]["uri"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    if let Some(changes) = params["contentChanges"].as_array() {
                        let doc = documents.entry(uri.clone()).or_default();
                        for change in changes {
                            if let Some(text) = change.get("text").and_then(Value::as_str) {
                                if change.get("range").is_some() {
                                    doc.push('\n');
                                    doc.push_str(text);
                                } else {
                                    *doc = text.to_owned();
                                }
                            }
                        }
                        let current = doc.clone();
                        publish_mock_diagnostics(&mut writer, &uri, &current).await;
                    }
                }
                "textDocument/completion" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "isIncomplete": false,
                                "items": [
                                    {
                                        "label": "computeSum",
                                        "kind": 3,
                                        "detail": "(a: number, b: number) => number",
                                        "documentation": { "kind": "markdown", "value": "Adds two numbers." },
                                        "insertText": "computeSum($1, $2)",
                                        "insertTextFormat": 2,
                                        "additionalTextEdits": [
                                            {
                                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                                                "newText": "import { computeSum } from './math';\n"
                                            }
                                        ]
                                    },
                                    {
                                        "label": "configPath",
                                        "kind": 6,
                                        "detail": "string"
                                    }
                                ]
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/hover" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "contents": {
                                    "kind": "markdown",
                                    "value": "```ts\nfunction computeSum(a: number, b: number): number\n```"
                                },
                                "range": {
                                    "start": { "line": 1, "character": 6 },
                                    "end": { "line": 1, "character": 16 }
                                }
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/definition" => {
                    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "uri": uri,
                                    "range": {
                                        "start": { "line": 0, "character": 9 },
                                        "end": { "line": 0, "character": 19 }
                                    }
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/references" => {
                    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "uri": uri,
                                    "range": { "start": { "line": 0, "character": 9 }, "end": { "line": 0, "character": 19 } }
                                },
                                {
                                    "uri": uri,
                                    "range": { "start": { "line": 3, "character": 12 }, "end": { "line": 3, "character": 22 } }
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/rename" => {
                    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                    let new_name = params["newName"].as_str().unwrap_or("renamed");
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "changes": {
                                    uri: [
                                        {
                                            "range": { "start": { "line": 0, "character": 9 }, "end": { "line": 0, "character": 19 } },
                                            "newText": new_name
                                        },
                                        {
                                            "range": { "start": { "line": 3, "character": 12 }, "end": { "line": 3, "character": 22 } },
                                            "newText": new_name
                                        }
                                    ]
                                }
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/codeAction" => {
                    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "title": "Replace `BROKEN_SYMBOL` with `computeSum`",
                                    "kind": "quickfix",
                                    "isPreferred": true,
                                    "edit": {
                                        "changes": {
                                            uri: [
                                                {
                                                    "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 2, "character": 13 } },
                                                    "newText": "computeSum"
                                                }
                                            ]
                                        }
                                    }
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/inlayHint" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "position": { "line": 1, "character": 11 },
                                    "label": ": number",
                                    "kind": 1,
                                    "paddingLeft": false,
                                    "paddingRight": false
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/formatting" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                                    "newText": "// formatted\n"
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/declaration" | "textDocument/typeDefinition" => {
                    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [
                                {
                                    "uri": uri,
                                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 8 } }
                                }
                            ]
                        }),
                    )
                    .await;
                }
                "textDocument/semanticTokens/full" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "resultId": "sem-1",
                                "data": [0, 9, 10, 1, 1, 0, 11, 1, 2, 2]
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/semanticTokens/full/delta" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "resultId": "sem-2",
                                "edits": [
                                    { "start": 5, "deleteCount": 5, "data": [0, 11, 1, 3, 2] }
                                ]
                            }
                        }),
                    )
                    .await;
                }
                "textDocument/semanticTokens/range" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "data": [0, 9, 10, 1, 1]
                            }
                        }),
                    )
                    .await;
                }
                "shutdown" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": null
                        }),
                    )
                    .await;
                }
                "exit" => {
                    break;
                }
                _ => {
                    if let Some(req_id) = id {
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": req_id,
                                "result": null
                            }),
                        )
                        .await;
                    }
                }
            }
        }
    }

    async fn publish_mock_diagnostics<W: AsyncWrite + Unpin>(
        writer: &mut W,
        uri: &str,
        text: &str,
    ) {
        let mut diagnostics = Vec::new();
        if text.contains("BROKEN_SYMBOL") {
            diagnostics.push(json!({
                "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 2, "character": 13 } },
                "severity": 1,
                "code": "TS2304",
                "source": "ts",
                "message": "Cannot find name 'BROKEN_SYMBOL'."
            }));
        }
        if text.contains("unusedVar") {
            diagnostics.push(json!({
                "range": { "start": { "line": 1, "character": 6 }, "end": { "line": 1, "character": 15 } },
                "severity": 2,
                "code": "TS6133",
                "source": "ts",
                "message": "'unusedVar' is declared but its value is never read.",
                "tags": [1]
            }));
        }

        write_framed(
            writer,
            &json!({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {
                    "uri": uri,
                    "diagnostics": diagnostics
                }
            }),
        )
        .await;
    }

    #[tokio::test]
    async fn mock_lsp_server_end_to_end_lifecycle() {
        let (client_to_server_tx, client_to_server_rx) = tokio::io::duplex(64 * 1024);
        let (server_to_client_tx, server_to_client_rx) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(run_mock_lsp_server(
            client_to_server_rx,
            server_to_client_tx,
        ));

        let client = Arc::new(LspClient::from_io(
            LspServerKind::TypeScript,
            "vtsls (mock)",
            server_to_client_rx,
            client_to_server_tx,
            Some("/workspace/demo".to_owned()),
            Some("/usr/local/bin/vtsls".to_owned()),
            0,
        ));

        let orchestrator = LspOrchestrator::new();
        orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client));

        let mut events = client.subscribe();

        // 1. Initialize handshake.
        let init = client
            .initialize(Path::new("/workspace/demo"))
            .await
            .expect("initialize succeeds");
        assert_eq!(init["serverInfo"]["name"], "dc-mock-lsp");
        assert_eq!(client.status().state, LspServerState::Ready);

        // 2. didOpen with an unused warning.
        let doc_uri = "file:///workspace/demo/src/app.ts";
        client
            .did_open(
                doc_uri,
                "typescript",
                1,
                "function computeSum(a: number, b: number) { return a + b; }\nconst unusedVar = 1;",
            )
            .expect("did_open succeeds");

        // Wait for the diagnostics event from didOpen.
        let first_diags = loop {
            if let Ok(LspEvent::Diagnostics {
                uri, diagnostics, ..
            }) = events.recv().await
                && uri == doc_uri
            {
                break diagnostics;
            }
        };
        assert_eq!(first_diags.len(), 1);
        assert_eq!(first_diags[0].severity, DiagnosticSeverity::Warning);
        assert_eq!(first_diags[0].code.as_deref(), Some("TS6133"));

        // 3. Incremental didChange introducing an error diagnostic.
        client
            .did_change(
                doc_uri,
                2,
                vec![TextDocumentContentChange::incremental(
                    WireRange::new(WirePosition::new(1, 20), WirePosition::new(1, 20)),
                    "\nBROKEN_SYMBOL();",
                )],
            )
            .expect("did_change succeeds");

        let second_diags = loop {
            if let Ok(LspEvent::Diagnostics {
                uri, diagnostics, ..
            }) = events.recv().await
                && uri == doc_uri
                && diagnostics.len() == 2
            {
                break diagnostics;
            }
        };
        assert!(second_diags.iter().any(
            |d| d.severity == DiagnosticSeverity::Error && d.code.as_deref() == Some("TS2304")
        ));
        assert_eq!(orchestrator.all_diagnostics().len(), 2);

        // 4. Completion with auto-import edits.
        let completions = client
            .request_completion(doc_uri, LspPosition::new(3, 5))
            .await
            .expect("completion succeeds");
        assert_eq!(completions.len(), 2);
        assert_eq!(completions[0].label, "computeSum");
        assert_eq!(completions[0].kind, CompletionItemKind::Function);
        assert_eq!(completions[0].additional_text_edits.len(), 1);

        // 5. Hover documentation.
        let hover = client
            .request_hover(doc_uri, LspPosition::new(2, 11))
            .await
            .expect("hover succeeds")
            .expect("hover present");
        assert!(hover.contents.contains("computeSum"));

        // 6. Go to Definition & Find References.
        let defs = client
            .request_definition(doc_uri, LspPosition::new(3, 6))
            .await
            .expect("definition succeeds");
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].uri, doc_uri);
        assert_eq!(defs[0].range.start, LspPosition::new(1, 10));

        let refs = client
            .request_references(doc_uri, LspPosition::new(1, 11), true)
            .await
            .expect("references succeeds");
        assert_eq!(refs.len(), 2);

        // 7. Rename symbol across document occurrences.
        let rename_edit = client
            .request_rename(doc_uri, LspPosition::new(1, 11), "addNumbers")
            .await
            .expect("rename succeeds")
            .expect("workspace edit present");
        let file_edits = rename_edit.changes.get(doc_uri).expect("edits for uri");
        assert_eq!(file_edits.len(), 2);
        assert!(file_edits.iter().all(|e| e.new_text == "addNumbers"));

        // 8. Code Actions / Quick Fixes, Inlay Hints, and Formatting.
        let actions = client
            .request_code_actions(
                doc_uri,
                LspRange::new(LspPosition::new(3, 1), LspPosition::new(3, 14)),
                &second_diags,
            )
            .await
            .expect("code actions succeed");
        assert_eq!(actions.len(), 1);
        assert!(actions[0].is_preferred);
        assert!(actions[0].edit.is_some());

        let hints = client
            .request_inlay_hints(
                doc_uri,
                LspRange::new(LspPosition::new(1, 1), LspPosition::new(4, 1)),
            )
            .await
            .expect("inlay hints succeed");
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].label, ": number");

        let format_edits = client
            .request_formatting(doc_uri, 2, true)
            .await
            .expect("formatting succeeds");
        assert_eq!(format_edits.len(), 1);
        assert_eq!(format_edits[0].new_text, "// formatted\n");

        // 8b. Declaration, Type Definition, and Semantic Tokens (full, delta, range).
        let decls = client
            .request_declaration(doc_uri, LspPosition::new(3, 6))
            .await
            .expect("declaration succeeds");
        assert_eq!(decls.len(), 1);

        let type_defs = client
            .request_type_definition(doc_uri, LspPosition::new(3, 6))
            .await
            .expect("typeDefinition succeeds");
        assert_eq!(type_defs.len(), 1);

        let legend = parse_semantic_token_legend(&init["capabilities"]).expect("legend");
        let sem_full = client
            .request_semantic_tokens_full(doc_uri)
            .await
            .expect("semanticTokens/full")
            .expect("full payload");
        assert_eq!(sem_full.result_id.as_deref(), Some("sem-1"));
        let raw_v1 = apply_lsp_semantic_delta(&[], &sem_full);
        let decoded_v1 = decode_lsp_semantic_tokens(&raw_v1, &legend);
        assert_eq!(decoded_v1.len(), 2);
        assert_eq!(decoded_v1[0].token_type, "function");
        assert_eq!(decoded_v1[1].token_type, "parameter");

        let sem_delta = client
            .request_semantic_tokens_delta(doc_uri, "sem-1")
            .await
            .expect("semanticTokens/full/delta")
            .expect("delta payload");
        let raw_v2 = apply_lsp_semantic_delta(&raw_v1, &sem_delta);
        let decoded_v2 = decode_lsp_semantic_tokens(&raw_v2, &legend);
        assert_eq!(decoded_v2.len(), 2);
        assert_eq!(decoded_v2[1].token_type, "variable");

        let sem_range = client
            .request_semantic_tokens_range(
                doc_uri,
                LspRange::new(LspPosition::new(1, 1), LspPosition::new(2, 1)),
            )
            .await
            .expect("semanticTokens/range")
            .expect("range payload");
        let range_tokens =
            decode_lsp_semantic_tokens(&apply_lsp_semantic_delta(&[], &sem_range), &legend);
        assert_eq!(range_tokens.len(), 1);

        // 9. Clean shutdown + exit.
        orchestrator.shutdown_all().await.expect("shutdown_all");
        assert_eq!(client.status().state, LspServerState::Stopped);
        server_task.await.expect("mock server exited cleanly");
    }

    #[test]
    fn maps_languages_and_paths_to_stage_1_servers() {
        assert_eq!(
            server_kind_for_language_id("typescript"),
            Some(LspServerKind::TypeScript)
        );
        assert_eq!(
            server_kind_for_language_id("rust"),
            Some(LspServerKind::RustAnalyzer)
        );
        assert_eq!(
            server_kind_for_language_id("angular-html"),
            Some(LspServerKind::Angular)
        );
        assert_eq!(
            server_kind_for_path(Path::new("crates/dc-lsp/src/lib.rs")),
            Some(LspServerKind::RustAnalyzer)
        );
        assert_eq!(
            server_kind_for_path(Path::new("packages/ide-workbench/src/lsp/lsp.service.ts")),
            Some(LspServerKind::TypeScript)
        );
        assert_eq!(
            server_kind_for_path(Path::new("src/App.vue")),
            Some(LspServerKind::Vue)
        );
        assert_eq!(
            server_kind_for_path(Path::new("index.html")),
            Some(LspServerKind::Html)
        );
        assert_eq!(
            server_kind_for_path(Path::new("styles.scss")),
            Some(LspServerKind::Css)
        );
        assert_eq!(
            server_kind_for_path(Path::new("schema.sql")),
            Some(LspServerKind::Sql)
        );
        assert_eq!(
            server_kind_for_path(Path::new("Widget.svelte")),
            Some(LspServerKind::Svelte)
        );
    }

    #[test]
    fn percent_encodes_and_decodes_rfc3986_file_uris_across_unix_and_windows() {
        let tricky = Path::new("/Users/dev/my project/c#?%100/ümlaut.ts");
        let uri = path_to_file_uri(tricky);
        assert_eq!(
            uri,
            "file:///Users/dev/my%20project/c%23%3F%25100/%C3%BCmlaut.ts"
        );
        assert_eq!(file_uri_to_path(&uri).as_deref(), Some(tricky));

        let win_uri = path_to_file_uri(Path::new("C:\\Users\\Dev\\a #1\\app.ts"));
        assert_eq!(win_uri, "file:///C:/Users/Dev/a%20%231/app.ts");
        assert_eq!(
            file_uri_to_path(&win_uri),
            Some(std::path::PathBuf::from("C:/Users/Dev/a #1/app.ts"))
        );
    }

    #[tokio::test]
    async fn strict_lsp_317_workspace_configuration_length_and_extended_methods() {
        let (client_to_server_tx, client_to_server_rx) = tokio::io::duplex(64 * 1024);
        let (server_to_client_tx, server_to_client_rx) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(client_to_server_rx);
            let mut writer = server_to_client_tx;
            let mut saw_config_len_3 = false;

            while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
                if msg.get("method").is_none() && msg.get("id").and_then(Value::as_u64) == Some(99)
                {
                    let arr = msg["result"].as_array().expect("config array response");
                    assert_eq!(
                        arr.len(),
                        3,
                        "workspace/configuration MUST return exact items.len()"
                    );
                    saw_config_len_3 = true;
                    continue;
                }
                let id = msg.get("id").cloned();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                match method {
                    "initialize" => {
                        let caps = &msg["params"]["capabilities"];
                        assert!(caps["textDocument"]["semanticTokens"].is_object());
                        assert!(caps["textDocument"]["signatureHelp"].is_object());
                        assert!(caps["textDocument"]["callHierarchy"].is_object());
                        assert!(caps["textDocument"]["typeHierarchy"].is_object());
                        assert!(caps["textDocument"]["codeLens"].is_object());
                        assert!(caps["textDocument"]["documentSymbol"].is_object());
                        assert!(caps["textDocument"]["linkedEditingRange"].is_object());
                        assert_eq!(caps["workspace"]["configuration"], json!(true));
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "capabilities": {} }
                            }),
                        )
                        .await;
                    }
                    "initialized" => {
                        // Server requests 3 configuration sections like vtsls / rust-analyzer!
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": 99,
                                "method": "workspace/configuration",
                                "params": {
                                    "items": [
                                        { "section": "typescript" },
                                        { "section": "rust-analyzer" },
                                        { "section": "editor" }
                                    ]
                                }
                            }),
                        )
                        .await;
                    }
                    "textDocument/signatureHelp" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "signatures": [{
                                    "label": "add(a: number, b: number): number",
                                    "parameters": [{ "label": "a: number" }, { "label": "b: number" }]
                                }],
                                "activeSignature": 0,
                                "activeParameter": 1
                            }
                        })).await;
                    }
                    "textDocument/prepareRename" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 3 } },
                                "placeholder": "add"
                            }
                        })).await;
                    }
                    "textDocument/codeLens" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [{
                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 3 } },
                                "command": { "title": "2 references", "command": "editor.peekReferences" }
                            }]
                        })).await;
                    }
                    "textDocument/documentSymbol" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [{
                                "name": "add",
                                "kind": 12,
                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 2, "character": 1 } },
                                "selectionRange": { "start": { "line": 0, "character": 9 }, "end": { "line": 0, "character": 12 } }
                            }]
                        })).await;
                    }
                    "workspace/symbol" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": [{
                                "name": "add",
                                "kind": 12,
                                "location": {
                                    "uri": "file:///workspace/math.ts",
                                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 3 } }
                                }
                            }]
                        })).await;
                    }
                    "textDocument/linkedEditingRange" => {
                        write_framed(&mut writer, &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "ranges": [
                                    { "start": { "line": 0, "character": 1 }, "end": { "line": 0, "character": 4 } },
                                    { "start": { "line": 0, "character": 10 }, "end": { "line": 0, "character": 13 } }
                                ]
                            }
                        })).await;
                    }
                    "shutdown" => {
                        write_framed(
                            &mut writer,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                        )
                        .await;
                    }
                    "exit" => break,
                    _ => {}
                }
            }
            assert!(
                saw_config_len_3,
                "server never received workspace/configuration reply"
            );
        });

        let client = LspClient::from_io(
            LspServerKind::TypeScript,
            "vtsls-strict",
            server_to_client_rx,
            client_to_server_tx,
            Some("/workspace".to_owned()),
            None,
            0,
        );
        client
            .initialize(Path::new("/workspace"))
            .await
            .expect("init");

        let sig = client
            .request_signature_help("file:///workspace/math.ts", LspPosition::new(1, 6))
            .await
            .expect("sig")
            .expect("some");
        assert_eq!(sig.active_parameter, 1);
        assert_eq!(sig.signatures[0].parameters.len(), 2);

        let prep = client
            .request_prepare_rename("file:///workspace/math.ts", LspPosition::new(1, 2))
            .await
            .expect("prep")
            .expect("some");
        assert_eq!(prep.placeholder.as_deref(), Some("add"));

        let lenses = client
            .request_code_lens("file:///workspace/math.ts")
            .await
            .expect("lenses");
        assert_eq!(lenses[0].title, "2 references");

        let doc_syms = client
            .request_document_symbol("file:///workspace/math.ts")
            .await
            .expect("doc syms");
        assert_eq!(doc_syms[0].name, "add");

        let ws_syms = client
            .request_workspace_symbol("add")
            .await
            .expect("ws syms");
        assert_eq!(ws_syms[0].name, "add");

        let linked = client
            .request_linked_editing_range("file:///workspace/index.html", LspPosition::new(1, 3))
            .await
            .expect("linked")
            .expect("some");
        assert_eq!(linked.ranges.len(), 2);

        client.shutdown().await.expect("shutdown");
        server_task.await.expect("server exited cleanly");
    }

    #[tokio::test]
    async fn completion_context_resolve_and_cancel_request_work_end_to_end() {
        let (client_to_server_tx, client_to_server_rx) = tokio::io::duplex(64 * 1024);
        let (server_to_client_tx, server_to_client_rx) = tokio::io::duplex(64 * 1024);

        let (first_seen_tx, first_seen_rx) = tokio::sync::oneshot::channel::<u64>();
        let (cancel_seen_tx, cancel_seen_rx) = tokio::sync::oneshot::channel::<u64>();

        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(client_to_server_rx);
            let mut writer = server_to_client_tx;
            let mut first_seen = Some(first_seen_tx);
            let mut cancel_seen = Some(cancel_seen_tx);
            let mut completion_call_count = 0_u32;

            while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
                let id = msg.get("id").cloned();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let params = msg.get("params").unwrap_or(&Value::Null);

                match method {
                    "initialize" => {
                        let comp_caps =
                            &params["capabilities"]["textDocument"]["completion"]["completionItem"];
                        assert_eq!(comp_caps["insertReplaceSupport"], json!(true));
                        assert_eq!(comp_caps["labelDetailsSupport"], json!(true));
                        assert_eq!(comp_caps["tagSupport"]["valueSet"], json!([1]));
                        assert_eq!(comp_caps["commitCharactersSupport"], json!(true));
                        assert_eq!(comp_caps["preselectSupport"], json!(true));

                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "capabilities": {
                                        "textDocumentSync": 2,
                                        "completionProvider": {
                                            "triggerCharacters": [".", "@"],
                                            "allCommitCharacters": ["(", ";"],
                                            "resolveProvider": true
                                        },
                                        "signatureHelpProvider": {
                                            "triggerCharacters": ["(", ","],
                                            "retriggerCharacters": [","]
                                        }
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "textDocument/completion" => {
                        completion_call_count += 1;
                        if completion_call_count == 1 {
                            // Verify CompletionContext payload and hold response to test $/cancelRequest.
                            assert_eq!(params["context"]["triggerKind"], json!(2));
                            assert_eq!(params["context"]["triggerCharacter"], json!("."));
                            if let (Some(tx), Some(req_id)) =
                                (first_seen.take(), id.as_ref().and_then(Value::as_u64))
                            {
                                let _ = tx.send(req_id);
                            }
                        } else {
                            assert_eq!(params["context"]["triggerKind"], json!(3));
                            write_framed(
                                &mut writer,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "isIncomplete": true,
                                        "items": [
                                            {
                                                "label": "map",
                                                "kind": 2,
                                                "labelDetails": {
                                                    "detail": "<U>(fn: (v: T) => U)",
                                                    "description": "Array<T>"
                                                },
                                                "preselect": true,
                                                "commitCharacters": ["("],
                                                "textEdit": {
                                                    "newText": "map($1)",
                                                    "insert": { "start": { "line": 1, "character": 4 }, "end": { "line": 1, "character": 6 } },
                                                    "replace": { "start": { "line": 1, "character": 4 }, "end": { "line": 1, "character": 9 } }
                                                },
                                                "insertTextFormat": 2,
                                                "data": { "symbol": "Array.prototype.map" }
                                            }
                                        ]
                                    }
                                }),
                            )
                            .await;
                        }
                    }
                    "$/cancelRequest" => {
                        if let (Some(tx), Some(cancelled_id)) =
                            (cancel_seen.take(), params["id"].as_u64())
                        {
                            let _ = tx.send(cancelled_id);
                        }
                    }
                    "completionItem/resolve" => {
                        assert_eq!(params["label"], json!("map"));
                        assert_eq!(params["data"]["symbol"], json!("Array.prototype.map"));
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "label": "map",
                                    "kind": 2,
                                    "detail": "(method) Array<T>.map<U>(callbackfn: (value: T) => U): U[]",
                                    "documentation": {
                                        "kind": "markdown",
                                        "value": "Calls a defined callback function on each element of an array."
                                    },
                                    "additionalTextEdits": [
                                        {
                                            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                                            "newText": "import { mapHelper } from './utils';\n"
                                        }
                                    ],
                                    "data": params["data"]
                                }
                            }),
                        )
                        .await;
                    }
                    "shutdown" => {
                        write_framed(
                            &mut writer,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                        )
                        .await;
                    }
                    "exit" => break,
                    _ => {}
                }
            }
        });

        let client = Arc::new(LspClient::from_io(
            LspServerKind::TypeScript,
            "vtsls-317",
            server_to_client_rx,
            client_to_server_tx,
            Some("/workspace".to_owned()),
            None,
            0,
        ));
        client
            .initialize(Path::new("/workspace"))
            .await
            .expect("init");

        let caps = client.capabilities_summary();
        assert_eq!(caps.completion_trigger_characters, vec![".", "@"]);
        assert_eq!(caps.completion_commit_characters, vec!["(", ";"]);
        assert!(caps.completion_resolve_provider);
        assert_eq!(caps.signature_help_trigger_characters, vec!["(", ","]);
        assert!(caps.incremental_sync);

        let uri = "file:///workspace/src/main.ts";
        let client_clone = Arc::clone(&client);
        let first_req = tokio::spawn(async move {
            client_clone
                .request_completion_with_context(
                    uri,
                    LspPosition::new(1, 5),
                    Some(LspCompletionContext {
                        trigger_kind: 2,
                        trigger_character: Some(".".to_owned()),
                    }),
                )
                .await
        });

        let first_id = first_seen_rx.await.expect("server saw first request");

        let second_list = client
            .request_completion_with_context(
                uri,
                LspPosition::new(1, 6),
                Some(LspCompletionContext {
                    trigger_kind: 3,
                    trigger_character: None,
                }),
            )
            .await
            .expect("second completion succeeds");

        let cancelled_id = cancel_seen_rx.await.expect("server saw $/cancelRequest");
        assert_eq!(cancelled_id, first_id);

        let first_err = first_req
            .await
            .expect("first task joined")
            .expect_err("first request must be cancelled");
        assert_eq!(first_err.code, dc_core::DcErrorCode::Cancelled);

        assert!(second_list.is_incomplete);
        assert_eq!(second_list.items.len(), 1);
        let unresolved = &second_list.items[0];
        assert!(unresolved.documentation.is_none());
        assert!(unresolved.additional_text_edits.is_empty());

        let resolved = client
            .resolve_completion_item(unresolved)
            .await
            .expect("resolve succeeds");
        assert!(
            resolved
                .documentation
                .as_deref()
                .is_some_and(|d| d.contains("callback function"))
        );
        assert_eq!(resolved.additional_text_edits.len(), 1);
        assert_eq!(
            resolved.additional_text_edits[0].new_text,
            "import { mapHelper } from './utils';\n"
        );
        // Preserves original fields omitted by resolve response.
        assert!(resolved.preselect);
        assert!(resolved.text_edit.is_some());

        client.shutdown().await.expect("shutdown");
        server_task.await.expect("server exited cleanly");
    }

    #[test]
    fn builds_targeted_workspace_configuration_for_typescript_and_rust_analyzer() {
        let ts_reply = build_workspace_configuration_response(
            LspServerKind::TypeScript,
            &json!({
                "items": [
                    { "section": "typescript" },
                    { "section": "javascript.suggest" },
                    { "section": "unknown.section" }
                ]
            }),
        );
        let ts_arr = ts_reply.as_array().expect("ts array");
        assert_eq!(ts_arr.len(), 3);
        assert_eq!(ts_arr[0]["suggest"]["autoImports"], json!(true));
        assert_eq!(ts_arr[0]["suggest"]["completeFunctionCalls"], json!(false));
        assert_eq!(
            ts_arr[0]["preferences"]["includeCompletionsForModuleExports"],
            json!(true)
        );
        assert_eq!(ts_arr[1]["autoImports"], json!(true));
        assert!(ts_arr[2].is_null());

        let rust_reply = build_workspace_configuration_response(
            LspServerKind::RustAnalyzer,
            &json!({
                "items": [
                    { "section": "rust-analyzer" },
                    { "section": "rust-analyzer.completion.callable" },
                    { "section": "other" }
                ]
            }),
        );
        let rust_arr = rust_reply.as_array().expect("rust array");
        assert_eq!(rust_arr.len(), 3);
        assert_eq!(
            rust_arr[0]["completion"]["autoimport"]["enable"],
            json!(true)
        );
        assert_eq!(rust_arr[0]["completion"]["postfix"]["enable"], json!(true));
        assert_eq!(
            rust_arr[0]["completion"]["callable"]["snippets"],
            json!("fill_arguments")
        );
        assert_eq!(rust_arr[1]["snippets"], json!("fill_arguments"));
        assert!(rust_arr[2].is_null());

        let py_reply = build_workspace_configuration_response_with_python(
            LspServerKind::Python,
            &json!({
                "items": [
                    { "section": "python" },
                    { "section": "basedpyright" },
                    { "section": "pyright.analysis" },
                    { "section": "unknown" }
                ]
            }),
            Some("/repo/.venv/bin/python3"),
        );
        let py_arr = py_reply.as_array().expect("python array");
        assert_eq!(py_arr.len(), 4);
        assert_eq!(py_arr[0]["pythonPath"], json!("/repo/.venv/bin/python3"));
        assert_eq!(py_arr[0]["analysis"]["autoImportCompletions"], json!(true));
        assert_eq!(py_arr[0]["analysis"]["typeCheckingMode"], json!("standard"));
        assert_eq!(py_arr[0]["analysis"]["useLibraryCodeForTypes"], json!(true));
        assert_eq!(
            py_arr[0]["analysis"]["inlayHints"]["variableTypes"],
            json!(true)
        );
        assert_eq!(py_arr[1]["analysis"]["autoImportCompletions"], json!(true));
        assert_eq!(py_arr[2]["typeCheckingMode"], json!("standard"));
        assert!(py_arr[3].is_null());

        let java_trusted = build_workspace_configuration_response_with_trust(
            LspServerKind::Java,
            &json!({
                "items": [
                    { "section": "java" },
                    { "section": "java.completion" },
                    { "section": "java.import.maven" },
                    { "section": "java.import.gradle" },
                    { "section": "java.inlayHints.parameterNames" }
                ]
            }),
            true,
        );
        let jt = java_trusted.as_array().expect("java trusted array");
        assert_eq!(jt.len(), 5);
        assert_eq!(jt[0]["autobuild"]["enabled"], json!(true));
        assert_eq!(jt[1]["guessMethodArguments"], json!(true));
        assert_eq!(jt[2]["enabled"], json!(true));
        assert_eq!(jt[3]["enabled"], json!(true));
        assert_eq!(jt[4]["enabled"], json!("all"));

        let java_untrusted = build_workspace_configuration_response_with_trust(
            LspServerKind::Java,
            &json!({
                "items": [
                    { "section": "java.autobuild" },
                    { "section": "java.import.maven" },
                    { "section": "java.import.gradle" }
                ]
            }),
            false,
        );
        let ju = java_untrusted.as_array().expect("java untrusted array");
        assert_eq!(ju[0]["enabled"], json!(false));
        assert_eq!(ju[1]["enabled"], json!(false));
        assert_eq!(ju[2]["enabled"], json!(false));
    }

    #[tokio::test]
    async fn python_mock_lsp_receives_workspace_configuration_with_python_path() {
        assert_eq!(
            server_kind_for_language_id("python"),
            Some(LspServerKind::Python)
        );
        assert_eq!(
            server_kind_for_path(Path::new("src/main.py")),
            Some(LspServerKind::Python)
        );
        assert_eq!(
            server_kind_for_path(Path::new("stubs/api.pyi")),
            Some(LspServerKind::Python)
        );

        let (c_read, s_write) = tokio::io::duplex(64 * 1024);
        let (s_read, c_write) = tokio::io::duplex(64 * 1024);
        let (cfg_tx, cfg_rx) = tokio::sync::oneshot::channel::<Value>();

        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(s_read);
            let mut writer = s_write;
            let mut cfg_tx = Some(cfg_tx);
            while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
                let id = msg.get("id").cloned();
                if let Some(method) = msg.get("method").and_then(Value::as_str) {
                    match method {
                        "initialize" => {
                            write_framed(
                                &mut writer,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": { "capabilities": { "completionProvider": { "triggerCharacters": ["."] } } }
                                }),
                            )
                            .await;
                        }
                        "initialized" => {
                            write_framed(
                                &mut writer,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 99,
                                    "method": "workspace/configuration",
                                    "params": {
                                        "items": [
                                            { "section": "python" },
                                            { "section": "basedpyright.analysis" }
                                        ]
                                    }
                                }),
                            )
                            .await;
                        }
                        "shutdown" => {
                            write_framed(
                                &mut writer,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                            )
                            .await;
                            break;
                        }
                        _ => {}
                    }
                } else if id == Some(json!(99))
                    && let Some(tx) = cfg_tx.take()
                {
                    let _ = tx.send(msg.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        });

        let client = LspClient::from_io(
            LspServerKind::Python,
            "basedpyright",
            c_read,
            c_write,
            Some("/workspace/pyapp".to_owned()),
            Some("/usr/local/bin/basedpyright-langserver".to_owned()),
            0,
        );
        client.set_python_path(Some("/workspace/pyapp/.venv/bin/python3".to_owned()));
        client
            .initialize(Path::new("/workspace/pyapp"))
            .await
            .expect("init");

        let received_cfg = tokio::time::timeout(std::time::Duration::from_secs(3), cfg_rx)
            .await
            .expect("config response within timeout")
            .expect("oneshot recv");
        assert_eq!(
            received_cfg[0]["pythonPath"],
            json!("/workspace/pyapp/.venv/bin/python3")
        );
        assert_eq!(
            received_cfg[0]["analysis"]["autoImportCompletions"],
            json!(true)
        );
        assert_eq!(received_cfg[1]["typeCheckingMode"], json!("standard"));

        client.shutdown().await.expect("shutdown");
        let _ = server_task.await;
    }

    #[tokio::test]
    async fn mock_jdtls_server_handles_java_config_auto_import_and_classfile_contents() {
        assert_eq!(
            server_kind_for_language_id("java"),
            Some(LspServerKind::Java)
        );
        assert_eq!(
            server_kind_for_path(Path::new("src/main/java/App.java")),
            Some(LspServerKind::Java)
        );
        assert!(LspServerKind::Java.install_hint().contains("jdtls"));

        let (client_read, server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);
        let (init_tx, init_rx) = tokio::sync::oneshot::channel::<Value>();
        let (cfg_tx, cfg_rx) = tokio::sync::oneshot::channel::<Value>();

        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(server_read);
            let mut writer = server_write;
            let mut init_tx = Some(init_tx);
            let mut cfg_tx = Some(cfg_tx);

            while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
                if msg.get("method").is_none() && msg.get("id") == Some(&json!(77)) {
                    if let Some(tx) = cfg_tx.take() {
                        let _ = tx.send(msg.get("result").cloned().unwrap_or(Value::Null));
                    }
                    continue;
                }
                let id = msg.get("id").cloned();
                let Some(method) = msg.get("method").and_then(Value::as_str) else {
                    continue;
                };
                match method {
                    "initialize" => {
                        if let Some(tx) = init_tx.take() {
                            let _ = tx.send(msg.get("params").cloned().unwrap_or(Value::Null));
                        }
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "capabilities": {
                                        "textDocumentSync": 2,
                                        "completionProvider": { "triggerCharacters": [".", "@", "#"] }
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "initialized" => {
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": 77,
                                "method": "workspace/configuration",
                                "params": {
                                    "items": [
                                        { "section": "java.import.maven" },
                                        { "section": "java.import.gradle" },
                                        { "section": "java.signatureHelp" }
                                    ]
                                }
                            }),
                        )
                        .await;
                    }
                    "textDocument/completion" => {
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "isIncomplete": false,
                                    "items": [
                                        {
                                            "label": "List",
                                            "kind": 8,
                                            "detail": "java.util.List",
                                            "insertText": "List<${1:E}>",
                                            "insertTextFormat": 2,
                                            "additionalTextEdits": [
                                                {
                                                    "range": {
                                                        "start": { "line": 1, "character": 0 },
                                                        "end": { "line": 1, "character": 0 }
                                                    },
                                                    "newText": "import java.util.List;\n"
                                                }
                                            ]
                                        }
                                    ]
                                }
                            }),
                        )
                        .await;
                    }
                    "java/classFileContents" => {
                        let uri = msg["params"]["uri"].as_str().unwrap_or("");
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": format!("// Decompiled from {uri}\npackage java.lang;\npublic final class String {{}}\n")
                            }),
                        )
                        .await;
                    }
                    "shutdown" => {
                        write_framed(
                            &mut writer,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                        )
                        .await;
                    }
                    "exit" => break,
                    _ => {}
                }
            }
        });

        // Start in untrusted mode to verify Restricted Mode trust gate over the wire!
        let client = LspClient::from_io_with_trust(
            LspServerKind::Java,
            "mock-jdtls",
            client_read,
            client_write,
            Some("/tmp/java-ws".to_owned()),
            Some("/opt/homebrew/bin/jdtls".to_owned()),
            0,
            false,
        );
        client
            .initialize(Path::new("/tmp/java-ws"))
            .await
            .expect("initialize jdtls");

        let init_params = init_rx.await.expect("init params");
        assert_eq!(
            init_params["initializationOptions"]["settings"]["java"]["import"]["maven"]["enabled"],
            json!(false)
        );
        assert_eq!(
            init_params["initializationOptions"]["settings"]["java"]["import"]["gradle"]["enabled"],
            json!(false)
        );
        assert_eq!(
            init_params["initializationOptions"]["extendedClientCapabilities"]["classFileContentsSupport"],
            json!(true)
        );

        let cfg_reply = cfg_rx.await.expect("cfg reply");
        assert_eq!(cfg_reply[0]["enabled"], json!(false));
        assert_eq!(cfg_reply[1]["enabled"], json!(false));
        assert_eq!(cfg_reply[2]["enabled"], json!(true));

        let completions = client
            .request_completion_with_context(
                "file:///tmp/java-ws/src/App.java",
                LspPosition {
                    line: 5,
                    column: 13,
                },
                None,
            )
            .await
            .expect("java completions");
        assert_eq!(completions.items.len(), 1);
        assert_eq!(completions.items[0].label, "List");
        assert_eq!(
            completions.items[0].additional_text_edits[0].new_text,
            "import java.util.List;\n"
        );
        let jdt_uri = "jdt://contents/java.base/java.lang/String.class";
        let decompiled = client
            .request_java_classfile_contents(jdt_uri)
            .await
            .expect("jdt classfile contents")
            .expect("some decompiled content");
        assert!(decompiled.contains("public final class String"));
        assert!(
            client
                .request_java_classfile_contents("file:///etc/passwd")
                .await
                .is_err()
        );
        client.shutdown().await.expect("shutdown jdtls");
        server_task.await.expect("server exited cleanly");
    }
}
