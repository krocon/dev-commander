use super::*;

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
            if msg.get("method").is_none() && msg.get("id").and_then(Value::as_u64) == Some(99) {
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
