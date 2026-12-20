use super::*;

pub(super) async fn write_framed<W: AsyncWrite + Unpin>(writer: &mut W, payload: &Value) {
    let bytes = encode_rpc_message(payload).expect("encode mock rpc message");
    writer.write_all(&bytes).await.expect("write mock message");
    writer.flush().await.expect("flush mock message");
}

/// Deterministic in-memory JSON-RPC 2.0 Mock LSP Server running over `tokio::io::duplex`.
pub(super) async fn run_mock_lsp_server<R, W>(reader: R, mut writer: W)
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

pub(super) async fn publish_mock_diagnostics<W: AsyncWrite + Unpin>(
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
