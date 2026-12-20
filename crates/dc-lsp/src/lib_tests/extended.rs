use super::*;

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
