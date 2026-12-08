//! Comprehensive Prompt 018 integration & property tests against deterministic scriptable
//! in-memory Fake LSP Servers:
//! 1. Bidirectional `utf-8` & `utf-16` position conversion on lines with Emoji (`🚀`), CJK (`日本語`),
//!    and combining marks (`e\u{0301}`) across every LSP 3.17 feature.
//! 2. Property test (250+ deterministic PRNG random edits on real `dc_editor_core::Document` Rope)
//!    verifying byte-exact server buffer synchronization for both `utf-8` and `utf-16` servers.
//! 3. Multi-server merging for a single file (diagnostics, completion with source attribution,
//!    code actions, configurable formatting priority).
//! 4. Multi-root monorepo routing, `workspace/didChangeWorkspaceFolders`,
//!    `workspace/didChangeWatchedFiles`, and concurrent `$/progress` tokens.
//! 5. `workspace/applyEdit` with `CreateFile` / `RenameFile` / `DeleteFile`, preview snippets,
//!    strict path confinement, and non-blocking async confirmation reply.

use dc_editor_core::{CoalesceKind, Document, DocumentMutationEvent};
use dc_lsp::{
    DiagnosticSeverity, FileChangeType, LocationQueryKind, LspClient, LspDocumentHighlightKind,
    LspEvent, LspFileEvent, LspIncrementalChange, LspOrchestrator, LspPosition, LspRange,
    LspServerInstanceKey, LspServerKind, LspServerState, LspSyncMutation, PositionEncoding,
    WirePosition, WireRange, apply_wire_change_to_rope, apply_workspace_edit_confined,
    editor_pos_to_wire, encode_rpc_message, path_to_file_uri, preview_workspace_edit,
    read_rpc_message,
};
use ropey::Rope;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

async fn write_framed<W: AsyncWrite + Unpin>(writer: &mut W, payload: &Value) {
    let bytes = encode_rpc_message(payload).expect("encode rpc");
    writer.write_all(&bytes).await.expect("write rpc");
    writer.flush().await.expect("flush rpc");
}

fn convert_doc_mutations(events: Vec<DocumentMutationEvent>) -> Vec<LspSyncMutation> {
    events
        .into_iter()
        .map(|ev| match ev {
            DocumentMutationEvent::Incremental { changes } => LspSyncMutation::Incremental(
                changes
                    .into_iter()
                    .map(|r| LspIncrementalChange {
                        start_line: r.start_line,
                        start_col: r.start_col,
                        end_line: r.end_line,
                        end_col: r.end_col,
                        start_utf8_col: r.start_utf8_col,
                        end_utf8_col: r.end_utf8_col,
                        start_utf16_col: r.start_utf16_col,
                        end_utf16_col: r.end_utf16_col,
                        new_text: r.new_text,
                    })
                    .collect(),
            ),
            DocumentMutationEvent::FullReset => LspSyncMutation::FullReset,
        })
        .collect()
}

/// Scriptable Fake LSP Server maintaining a true `ropey::Rope` per document under a chosen
/// `PositionEncoding` (`utf-8` or `utf-16`), recording every wire coordinate received.
#[derive(Clone)]
struct FakeServerState {
    docs: Arc<Mutex<HashMap<String, Rope>>>,
    versions: Arc<Mutex<HashMap<String, i32>>>,
    watched_events: Arc<Mutex<Vec<Value>>>,
    folder_events: Arc<Mutex<Vec<Value>>>,
    received_wire_positions: Arc<Mutex<Vec<(String, u32, u32)>>>,
    apply_edit_replies: Arc<Mutex<Vec<Value>>>,
    did_change_count: Arc<Mutex<usize>>,
    full_sync_count: Arc<Mutex<usize>>,
}

impl FakeServerState {
    fn new() -> Self {
        Self {
            docs: Arc::new(Mutex::new(HashMap::new())),
            versions: Arc::new(Mutex::new(HashMap::new())),
            watched_events: Arc::new(Mutex::new(Vec::new())),
            folder_events: Arc::new(Mutex::new(Vec::new())),
            received_wire_positions: Arc::new(Mutex::new(Vec::new())),
            apply_edit_replies: Arc::new(Mutex::new(Vec::new())),
            did_change_count: Arc::new(Mutex::new(0)),
            full_sync_count: Arc::new(Mutex::new(0)),
        }
    }

    fn doc_text(&self, uri: &str) -> String {
        self.docs
            .lock()
            .expect("docs lock")
            .get(uri)
            .map(ToString::to_string)
            .unwrap_or_default()
    }
}

#[derive(Clone)]
struct FakeServerConfig {
    encoding: PositionEncoding,
    tag: String,
    completion_label: String,
    format_prefix: String,
    pull_diagnostics: bool,
    diagnostic_message: String,
}

async fn run_scriptable_fake_server<R, W>(
    reader: R,
    mut writer: W,
    cfg: FakeServerConfig,
    state: FakeServerState,
) where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let mut buf_reader = BufReader::new(reader);
    let mut pull_count = 0_u32;
    let mut sem_count = 0_u32;

    while let Ok(Some(msg)) = read_rpc_message(&mut buf_reader).await {
        // Capture client responses to server-initiated requests (e.g. workspace/applyEdit).
        if msg.get("method").is_none() && msg.get("id").is_some() {
            if let Some(res) = msg.get("result") {
                state
                    .apply_edit_replies
                    .lock()
                    .expect("replies lock")
                    .push(res.clone());
            }
            continue;
        }

        let id = msg.get("id").cloned();
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            continue;
        };
        let params = msg.get("params").unwrap_or(&Value::Null);

        if let Some(pos) = params.get("position")
            && let (Some(l), Some(c)) = (pos["line"].as_u64(), pos["character"].as_u64())
        {
            state
                .received_wire_positions
                .lock()
                .expect("pos lock")
                .push((method.to_owned(), l as u32, c as u32));
        }

        match method {
            "initialize" => {
                // Verify client advertised general.positionEncodings: ["utf-8", "utf-16"].
                let advertised = &params["capabilities"]["general"]["positionEncodings"];
                assert_eq!(advertised, &json!(["utf-8", "utf-16"]));

                let mut caps = json!({
                    "positionEncoding": cfg.encoding.as_lsp_str(),
                    "textDocumentSync": 2,
                    "completionProvider": { "triggerCharacters": ["."], "resolveProvider": true },
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "declarationProvider": true,
                    "typeDefinitionProvider": true,
                    "implementationProvider": true,
                    "referencesProvider": true,
                    "documentHighlightProvider": true,
                    "documentSymbolProvider": true,
                    "workspaceSymbolProvider": true,
                    "foldingRangeProvider": true,
                    "selectionRangeProvider": true,
                    "documentLinkProvider": { "resolveProvider": false },
                    "linkedEditingRangeProvider": true,
                    "callHierarchyProvider": true,
                    "typeHierarchyProvider": true,
                    "renameProvider": { "prepareProvider": true },
                    "codeActionProvider": true,
                    "documentFormattingProvider": true,
                    "inlayHintProvider": true,
                    "semanticTokensProvider": {
                        "legend": {
                            "tokenTypes": ["function", "variable", "parameter"],
                            "tokenModifiers": ["declaration", "readonly"]
                        },
                        "full": { "delta": true },
                        "range": true
                    }
                });
                if cfg.pull_diagnostics
                    && let Some(obj) = caps.as_object_mut()
                {
                    obj.insert(
                        "diagnosticProvider".to_owned(),
                        json!({
                            "interFileDependencies": true,
                            "workspaceDiagnostics": true
                        }),
                    );
                }
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "capabilities": caps }
                    }),
                )
                .await;
            }
            "initialized" => {}
            "textDocument/didOpen" => {
                let uri = params["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let text = params["textDocument"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let version = params["textDocument"]["version"].as_i64().unwrap_or(1) as i32;
                let rope = Rope::from_str(&text);
                state
                    .docs
                    .lock()
                    .expect("docs lock")
                    .insert(uri.clone(), rope.clone());
                state
                    .versions
                    .lock()
                    .expect("ver lock")
                    .insert(uri.clone(), version);

                if !cfg.pull_diagnostics && !cfg.diagnostic_message.is_empty() {
                    let wire_start =
                        editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                    let wire_end = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/publishDiagnostics",
                            "params": {
                                "uri": uri,
                                "diagnostics": [{
                                    "range": { "start": wire_start, "end": wire_end },
                                    "severity": 2,
                                    "source": cfg.tag,
                                    "code": format!("{}-W1", cfg.tag),
                                    "message": cfg.diagnostic_message
                                }]
                            }
                        }),
                    )
                    .await;
                }
            }
            "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let version = params["textDocument"]["version"].as_i64().unwrap_or(0) as i32;
                {
                    let mut vers = state.versions.lock().expect("ver lock");
                    let prev = vers.get(&uri).copied().unwrap_or(0);
                    assert!(
                        version > prev,
                        "didChange version must increase monotonically: prev={prev} next={version}"
                    );
                    vers.insert(uri.clone(), version);
                }
                if let Some(changes) = params["contentChanges"].as_array() {
                    let mut docs = state.docs.lock().expect("docs lock");
                    let rope = docs.entry(uri).or_default();
                    for change in changes {
                        *state.did_change_count.lock().expect("count lock") += 1;
                        let text = change["text"].as_str().unwrap_or_default();
                        let range = change.get("range").and_then(|r| {
                            Some(WireRange::new(
                                WirePosition::new(
                                    r["start"]["line"].as_u64()? as u32,
                                    r["start"]["character"].as_u64()? as u32,
                                ),
                                WirePosition::new(
                                    r["end"]["line"].as_u64()? as u32,
                                    r["end"]["character"].as_u64()? as u32,
                                ),
                            ))
                        });
                        if range.is_none() {
                            *state.full_sync_count.lock().expect("full lock") += 1;
                        }
                        apply_wire_change_to_rope(rope, range, text, cfg.encoding);
                    }
                }
            }
            "textDocument/didClose" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                state.docs.lock().expect("docs lock").remove(uri);
            }
            "workspace/didChangeWatchedFiles" => {
                state
                    .watched_events
                    .lock()
                    .expect("watched lock")
                    .push(params.clone());
            }
            "workspace/didChangeWorkspaceFolders" => {
                state
                    .folder_events
                    .lock()
                    .expect("folders lock")
                    .push(params.clone());
            }
            "textDocument/hover" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                // Highlight "日本語" at 1-based scalar cols 11..14 on line 1
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "contents": { "kind": "markdown", "value": format!("hover from {}", cfg.tag) },
                            "range": { "start": s, "end": e }
                        }
                    }),
                )
                .await;
            }
            "textDocument/completion" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "isIncomplete": false,
                            "items": [{
                                "label": cfg.completion_label,
                                "kind": 3,
                                "detail": format!("from {}", cfg.tag),
                                "textEdit": {
                                    "range": { "start": s, "end": e },
                                    "newText": cfg.completion_label
                                },
                                "data": { "origin": cfg.tag }
                            }]
                        }
                    }),
                )
                .await;
            }
            "completionItem/resolve" => {
                let mut item = params.clone();
                if let Some(obj) = item.as_object_mut() {
                    obj.insert(
                        "documentation".to_owned(),
                        json!(format!("Resolved by {}", cfg.tag)),
                    );
                }
                write_framed(
                    &mut writer,
                    &json!({ "jsonrpc": "2.0", "id": id, "result": item }),
                )
                .await;
            }
            "textDocument/definition"
            | "textDocument/typeDefinition"
            | "textDocument/implementation"
            | "textDocument/references" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{ "uri": uri, "range": { "start": s, "end": e } }]
                    }),
                )
                .await;
            }
            "textDocument/prepareRename" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "range": { "start": s, "end": e }, "placeholder": "日本語" }
                    }),
                )
                .await;
            }
            "textDocument/rename" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let new_name = params["newName"].as_str().unwrap_or("renamed");
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "changes": {
                                uri: [{ "range": { "start": s, "end": e }, "newText": new_name }]
                            }
                        }
                    }),
                )
                .await;
            }
            "textDocument/codeAction" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "title": format!("Fix via {}", cfg.tag),
                            "kind": "quickfix",
                            "isPreferred": cfg.tag == "eslint",
                            "edit": {
                                "changes": {
                                    uri: [{ "range": { "start": s, "end": e }, "newText": "fixed" }]
                                }
                            }
                        }]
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
                        "result": [{
                            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                            "newText": cfg.format_prefix
                        }]
                    }),
                )
                .await;
            }
            "textDocument/documentHighlight" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{ "range": { "start": s, "end": e }, "kind": 3 }]
                    }),
                )
                .await;
            }
            "textDocument/foldingRange" => {
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{ "startLine": 0, "endLine": 1, "kind": "region" }]
                    }),
                )
                .await;
            }
            "textDocument/selectionRange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                let line_start = editor_pos_to_wire(&rope, LspPosition::new(1, 1), cfg.encoding);
                let line_end = editor_pos_to_wire(&rope, LspPosition::new(1, 19), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "range": { "start": s, "end": e },
                            "parent": { "range": { "start": line_start, "end": line_end } }
                        }]
                    }),
                )
                .await;
            }
            "textDocument/documentLink" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 15), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 17), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "range": { "start": s, "end": e },
                            "target": "https://example.com/docs",
                            "tooltip": "Open docs"
                        }]
                    }),
                )
                .await;
            }
            "textDocument/linkedEditingRange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "ranges": [{ "start": s, "end": e }] }
                    }),
                )
                .await;
            }
            "textDocument/documentSymbol" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "name": "日本語",
                            "kind": 12,
                            "range": { "start": s, "end": e },
                            "selectionRange": { "start": s, "end": e }
                        }]
                    }),
                )
                .await;
            }
            "workspace/symbol" => {
                let (uri, rope) = state
                    .docs
                    .lock()
                    .expect("docs")
                    .iter()
                    .next()
                    .map(|(u, r)| (u.clone(), r.clone()))
                    .unwrap_or_else(|| ("file:///ws/a.ts".to_owned(), Rope::new()));
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "name": "日本語",
                            "kind": 12,
                            "location": { "uri": uri, "range": { "start": s, "end": e } }
                        }]
                    }),
                )
                .await;
            }
            "textDocument/prepareCallHierarchy" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "name": "日本語",
                            "kind": 12,
                            "uri": uri,
                            "range": { "start": s, "end": e },
                            "selectionRange": { "start": s, "end": e }
                        }]
                    }),
                )
                .await;
            }
            "callHierarchy/incomingCalls" => {
                let item = &params["item"];
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{ "from": item, "fromRanges": [item["range"]] }]
                    }),
                )
                .await;
            }
            "callHierarchy/outgoingCalls" => {
                let item = &params["item"];
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{ "to": item, "fromRanges": [item["range"]] }]
                    }),
                )
                .await;
            }
            "textDocument/prepareTypeHierarchy" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": [{
                            "name": "BaseType",
                            "kind": 5,
                            "uri": uri,
                            "range": { "start": s, "end": e },
                            "selectionRange": { "start": s, "end": e }
                        }]
                    }),
                )
                .await;
            }
            "typeHierarchy/supertypes" | "typeHierarchy/subtypes" => {
                let item = &params["item"];
                write_framed(
                    &mut writer,
                    &json!({ "jsonrpc": "2.0", "id": id, "result": [item] }),
                )
                .await;
            }
            "textDocument/semanticTokens/full" => {
                sem_count += 1;
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let rope = state
                    .docs
                    .lock()
                    .expect("docs")
                    .get(uri)
                    .cloned()
                    .unwrap_or_default();
                // Encode "日本語" (1-based scalar cols 11..14) in negotiated wire encoding!
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                let wire_len = e.character - s.character;
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "resultId": format!("sem-{sem_count}"),
                            "data": [0, s.character, wire_len, 0, 1]
                        }
                    }),
                )
                .await;
            }
            "textDocument/semanticTokens/full/delta" => {
                sem_count += 1;
                // Change token type index from 0 ("function") to 1 ("variable") with modifier 2 ("readonly").
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "resultId": format!("sem-{sem_count}"),
                            "edits": [{ "start": 3, "deleteCount": 2, "data": [1, 2] }]
                        }
                    }),
                )
                .await;
            }
            "textDocument/diagnostic" => {
                pull_count += 1;
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                let prev = params.get("previousResultId").and_then(Value::as_str);
                if prev == Some("pull-1") && pull_count >= 2 {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "kind": "unchanged", "resultId": "pull-1" }
                        }),
                    )
                    .await;
                } else {
                    let rope = state
                        .docs
                        .lock()
                        .expect("docs")
                        .get(uri)
                        .cloned()
                        .unwrap_or_default();
                    let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                    let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "kind": "full",
                                "resultId": "pull-1",
                                "items": [{
                                    "range": { "start": s, "end": e },
                                    "severity": 1,
                                    "source": cfg.tag,
                                    "code": "PULL01",
                                    "message": "Pulled diagnostic after emoji"
                                }]
                            }
                        }),
                    )
                    .await;
                }
            }
            "workspace/diagnostic" => {
                let (uri, rope) = state
                    .docs
                    .lock()
                    .expect("docs")
                    .iter()
                    .next()
                    .map(|(u, r)| (u.clone(), r.clone()))
                    .unwrap_or_else(|| ("file:///ws/a.ts".to_owned(), Rope::new()));
                let s = editor_pos_to_wire(&rope, LspPosition::new(1, 11), cfg.encoding);
                let e = editor_pos_to_wire(&rope, LspPosition::new(1, 14), cfg.encoding);
                write_framed(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "items": [{
                                "uri": uri,
                                "kind": "full",
                                "resultId": "ws-pull-1",
                                "items": [{
                                    "range": { "start": s, "end": e },
                                    "severity": 2,
                                    "source": cfg.tag,
                                    "message": "Workspace pulled diag"
                                }]
                            }]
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
            _ => {
                if let Some(req_id) = id {
                    write_framed(
                        &mut writer,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": null }),
                    )
                    .await;
                }
            }
        }
    }
}

#[tokio::test]
async fn position_encoding_roundtrip_emoji_cjk_combining_utf8_and_utf16() {
    // Line 1: `const 🚀 = 日本語(e\u{0301});`
    // 1-based scalar columns:
    //   "日本語" = 11..14
    //   "e\u{0301}" = 15..17
    //   ')' = 17
    // Wire offsets for "日本語" start (col 11):
    //   UTF-16 = 11 (`"const "`=6 + `'🚀'`=2 + `" = "`=3)
    //   UTF-8  = 13 (`"const "`=6 + `'🚀'`=4 + `" = "`=3)
    // Wire offsets for ')' (col 17):
    //   UTF-16 = 17, UTF-8 = 26
    let source = "const 🚀 = 日本語(e\u{0301});\nexport const ok = 1;\n";
    let expected_cjk_range = LspRange::new(LspPosition::new(1, 11), LspPosition::new(1, 14));
    let expected_comb_range = LspRange::new(LspPosition::new(1, 15), LspPosition::new(1, 17));

    for (encoding, expected_wire_paren_col) in [
        (PositionEncoding::Utf8, 26_u32),
        (PositionEncoding::Utf16, 17_u32),
    ] {
        let (c_to_s_tx, c_to_s_rx) = tokio::io::duplex(128 * 1024);
        let (s_to_c_tx, s_to_c_rx) = tokio::io::duplex(128 * 1024);
        let state = FakeServerState::new();
        let server = tokio::spawn(run_scriptable_fake_server(
            c_to_s_rx,
            s_to_c_tx,
            FakeServerConfig {
                encoding,
                tag: "ts".to_owned(),
                completion_label: "日本語Helper".to_owned(),
                format_prefix: "// fmt\n".to_owned(),
                pull_diagnostics: true,
                diagnostic_message: String::new(),
            },
            state.clone(),
        ));

        let orchestrator = LspOrchestrator::new();
        let client = Arc::new(LspClient::from_io_with_ropes(
            LspServerKind::TypeScript,
            "fake-ts",
            s_to_c_rx,
            c_to_s_tx,
            Some("/ws".to_owned()),
            None,
            0,
            true,
            orchestrator.ropes(),
        ));
        client.initialize(Path::new("/ws")).await.expect("init");
        assert_eq!(client.position_encoding(), encoding);
        assert_eq!(client.status().position_encoding, encoding);
        orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client));

        let uri = "file:///ws/src/emoji.ts";
        orchestrator.sync_open_document(uri, "typescript", Rope::from_str(source));

        // Query at ')' (1-based scalar col 17) after Emoji + CJK + combining acute accent.
        let pos_paren = LspPosition::new(1, 17);
        let hover = orchestrator
            .merged_hover(uri, Some("typescript"), pos_paren)
            .await
            .expect("hover")
            .expect("some hover");
        assert_eq!(hover.range, Some(expected_cjk_range));

        let first_recorded = state
            .received_wire_positions
            .lock()
            .expect("rec")
            .first()
            .cloned();
        assert_eq!(
            first_recorded,
            Some(("textDocument/hover".to_owned(), 0, expected_wire_paren_col)),
            "encoding={encoding:?} must send exact wire character offset for ')'"
        );

        // Verify ALL features convert back to exact 1-based scalar Editor coordinates!
        for query in [
            LocationQueryKind::Definition,
            LocationQueryKind::TypeDefinition,
            LocationQueryKind::Implementation,
            LocationQueryKind::References {
                include_declaration: true,
            },
        ] {
            let locs = orchestrator
                .merged_locations(uri, Some("typescript"), query, pos_paren)
                .await
                .expect("locs");
            assert_eq!(locs.len(), 1);
            assert_eq!(locs[0].range, expected_cjk_range);
        }

        let prep = orchestrator
            .prepare_rename(uri, Some("typescript"), pos_paren)
            .await
            .expect("prep")
            .expect("some");
        assert_eq!(prep.range, expected_cjk_range);
        let rename = orchestrator
            .rename(uri, Some("typescript"), pos_paren, "renamedFn")
            .await
            .expect("rename")
            .expect("some");
        assert_eq!(rename.changes[uri][0].range, expected_cjk_range);

        let comp = orchestrator
            .merged_completion(uri, Some("typescript"), pos_paren, None)
            .await
            .expect("comp");
        assert_eq!(comp.items.len(), 1);
        assert_eq!(comp.items[0].server_kind, Some(LspServerKind::TypeScript));
        assert_eq!(comp.items[0].source_label.as_deref(), Some("TS"));

        // Pull Diagnostics: first pull returns full with exact scalar range, second returns unchanged!
        let pull1 = orchestrator
            .pull_document_diagnostics(uri, Some("typescript"))
            .await
            .expect("pull1");
        assert!(pull1.used_pull_protocol);
        assert!(!pull1.unchanged);
        assert_eq!(pull1.diagnostics.len(), 1);
        assert_eq!(pull1.diagnostics[0].range, expected_cjk_range);
        assert_eq!(pull1.diagnostics[0].severity, DiagnosticSeverity::Error);

        let pull2 = orchestrator
            .pull_document_diagnostics(uri, Some("typescript"))
            .await
            .expect("pull2");
        assert!(pull2.used_pull_protocol);
        assert!(pull2.unchanged);
        assert_eq!(pull2.diagnostics.len(), 1);
        assert_eq!(pull2.diagnostics[0].range, expected_cjk_range);

        let ws_pull = orchestrator
            .pull_workspace_diagnostics()
            .await
            .expect("ws pull");
        assert!(ws_pull.used_pull_protocol);
        assert_eq!(ws_pull.diagnostics[0].range, expected_cjk_range);

        // Semantic Tokens: full + delta decoded to exact 0-based Unicode scalar offsets (start=10, len=3)!
        let sem1 = orchestrator
            .refresh_semantic_tokens(uri, Some("typescript"))
            .await
            .expect("sem1");
        assert_eq!(sem1.len(), 1);
        assert_eq!(sem1[0].line, 0);
        assert_eq!(sem1[0].start_char, 10);
        assert_eq!(sem1[0].length, 3);
        assert_eq!(sem1[0].token_type, "function");
        assert_eq!(sem1[0].modifiers, vec!["declaration"]);

        let sem2 = orchestrator
            .refresh_semantic_tokens(uri, Some("typescript"))
            .await
            .expect("sem2 delta");
        assert_eq!(sem2.len(), 1);
        assert_eq!(sem2[0].start_char, 10);
        assert_eq!(sem2[0].length, 3);
        assert_eq!(sem2[0].token_type, "variable");
        assert_eq!(sem2[0].modifiers, vec!["readonly"]);

        // Document Highlight, Folding, Selection Range, Document Links, Linked Editing, Symbols, Hierarchies
        let hls = orchestrator
            .merged_document_highlights(uri, Some("typescript"), pos_paren)
            .await
            .expect("hl");
        assert_eq!(hls.len(), 1);
        assert_eq!(hls[0].range, expected_cjk_range);
        assert_eq!(hls[0].kind, LspDocumentHighlightKind::Write);

        let folds = orchestrator
            .merged_folding_ranges(uri, Some("typescript"))
            .await
            .expect("folds");
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].start_line, 1);
        assert_eq!(folds[0].end_line, 2);

        let sel = orchestrator
            .selection_ranges(uri, Some("typescript"), &[pos_paren])
            .await
            .expect("sel");
        assert_eq!(sel[0].range, expected_cjk_range);
        assert!(sel[0].parent.is_some());

        let links = orchestrator
            .merged_document_links(uri, Some("typescript"))
            .await
            .expect("links");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].range, expected_comb_range);

        let linked = orchestrator
            .linked_editing_range(uri, Some("typescript"), pos_paren)
            .await
            .expect("linked")
            .expect("some");
        assert_eq!(linked.ranges, vec![expected_cjk_range]);

        let doc_syms = orchestrator
            .document_symbols(uri, Some("typescript"))
            .await
            .expect("doc syms");
        assert_eq!(doc_syms[0].selection_range, expected_cjk_range);

        let ws_syms = orchestrator
            .merged_workspace_symbols("日本語")
            .await
            .expect("ws syms");
        assert_eq!(ws_syms[0].location.range, expected_cjk_range);

        let call_h = orchestrator
            .call_hierarchy(uri, Some("typescript"), pos_paren)
            .await
            .expect("call h");
        assert_eq!(
            call_h.root.as_ref().expect("root").range,
            expected_cjk_range
        );
        assert_eq!(call_h.incoming[0].from_ranges[0], expected_cjk_range);
        assert_eq!(call_h.outgoing[0].from_ranges[0], expected_cjk_range);

        let type_h = orchestrator
            .type_hierarchy(uri, Some("typescript"), pos_paren)
            .await
            .expect("type h");
        assert_eq!(
            type_h.root.as_ref().expect("root").range,
            expected_cjk_range
        );
        assert_eq!(type_h.supertypes[0].range, expected_cjk_range);
        assert_eq!(type_h.subtypes[0].range, expected_cjk_range);

        orchestrator.shutdown_all().await.expect("shutdown");
        server.await.expect("server exit");
    }
}

/// Simple deterministic xorshift64 PRNG so the property test is 100% reproducible in CI.
struct XorShift64(u64);
impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, max_exclusive: usize) -> usize {
        if max_exclusive == 0 {
            0
        } else {
            (self.next_u64() as usize) % max_exclusive
        }
    }
}

#[tokio::test]
async fn property_incremental_did_change_matches_editor_rope_utf8_and_utf16() {
    let (u8_c2s_tx, u8_c2s_rx) = tokio::io::duplex(256 * 1024);
    let (u8_s2c_tx, u8_s2c_rx) = tokio::io::duplex(256 * 1024);
    let u8_state = FakeServerState::new();
    let u8_task = tokio::spawn(run_scriptable_fake_server(
        u8_c2s_rx,
        u8_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf8,
            tag: "ts-u8".to_owned(),
            completion_label: "a".to_owned(),
            format_prefix: String::new(),
            pull_diagnostics: false,
            diagnostic_message: String::new(),
        },
        u8_state.clone(),
    ));

    let (u16_c2s_tx, u16_c2s_rx) = tokio::io::duplex(256 * 1024);
    let (u16_s2c_tx, u16_s2c_rx) = tokio::io::duplex(256 * 1024);
    let u16_state = FakeServerState::new();
    let u16_task = tokio::spawn(run_scriptable_fake_server(
        u16_c2s_rx,
        u16_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf16,
            tag: "eslint-u16".to_owned(),
            completion_label: "b".to_owned(),
            format_prefix: String::new(),
            pull_diagnostics: false,
            diagnostic_message: String::new(),
        },
        u16_state.clone(),
    ));

    let orchestrator = LspOrchestrator::new();
    let client_u8 = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts-u8",
        u8_s2c_rx,
        u8_c2s_tx,
        Some("/ws".to_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    let client_u16 = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::Eslint,
        "eslint-u16",
        u16_s2c_rx,
        u16_c2s_tx,
        Some("/ws".to_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    client_u8
        .initialize(Path::new("/ws"))
        .await
        .expect("init u8");
    client_u16
        .initialize(Path::new("/ws"))
        .await
        .expect("init u16");
    orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client_u8));
    orchestrator.register_client(LspServerKind::Eslint, Arc::clone(&client_u16));

    let uri = "file:///ws/src/prop.ts";
    let mut doc = Document::from_text("const 🚀 = 日本語(e\u{0301});\nlet counter = 0;\n");
    let _ = doc.drain_pending_changes();
    orchestrator.sync_open_document(uri, "typescript", doc.rope().clone());

    let snippets = [
        "abc",
        "🚀",
        "👨‍👩‍👧‍👦",
        "日本語",
        "e\u{0301}",
        "\n",
        "foo()\nbar(🚀)\n",
        "  // comment üöä\n",
        "",
        "λx -> x + 1",
    ];
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_0018);

    for step in 0..260_usize {
        let op = rng.range(10);
        if op == 8 {
            let _ = doc.undo();
        } else if op == 9 {
            let _ = doc.redo();
        } else if op == 7 && doc.len_chars() >= 8 {
            // Atomic multi-cursor / batch edit in two non-overlapping regions!
            let mid = doc.len_chars() / 2;
            let s1 = rng.range(mid);
            let e1 = (s1 + rng.range(4)).min(mid);
            let s2 = mid + rng.range(doc.len_chars() - mid);
            let e2 = (s2 + rng.range(4)).min(doc.len_chars());
            let t1 = snippets[rng.range(snippets.len())].to_owned();
            let t2 = snippets[rng.range(snippets.len())].to_owned();
            doc.apply_edits(vec![(s1, e1, t1), (s2, e2, t2)], CoalesceKind::None);
        } else {
            let total = doc.len_chars();
            let a = rng.range(total + 1);
            let b = (a + rng.range(16)).min(total);
            let new_text = snippets[rng.range(snippets.len())].to_owned();
            doc.apply_edits(vec![(a, b, new_text)], CoalesceKind::None);
        }

        let mutations = convert_doc_mutations(doc.drain_pending_changes());
        if !mutations.is_empty() {
            orchestrator.sync_document_mutations(uri, "typescript", doc.rope().clone(), &mutations);
        }

        // Flush a roundtrip ping every 20 steps (and at the end) to verify byte-exact equality!
        if step % 20 == 19 || step == 259 {
            let _ = client_u8
                .request_hover(uri, LspPosition::new(1, 1))
                .await
                .expect("sync barrier u8");
            let _ = client_u16
                .request_hover(uri, LspPosition::new(1, 1))
                .await
                .expect("sync barrier u16");
            let expected = doc.text();
            assert_eq!(
                u8_state.doc_text(uri),
                expected,
                "UTF-8 server diverged at step {step}"
            );
            assert_eq!(
                u16_state.doc_text(uri),
                expected,
                "UTF-16 server diverged at step {step}"
            );
        }
    }

    assert!(
        *u8_state.did_change_count.lock().expect("cnt") >= 150,
        "expected many incremental didChange notifications"
    );
    assert_eq!(
        *u8_state.full_sync_count.lock().expect("full"),
        0,
        "incremental sync must NEVER fall back to full text during normal edits/undo/redo"
    );
    assert_eq!(*u16_state.full_sync_count.lock().expect("full"), 0);

    orchestrator.shutdown_all().await.expect("shutdown");
    u8_task.await.expect("u8 exit");
    u16_task.await.expect("u16 exit");
}

#[tokio::test]
async fn multi_server_merging_for_same_file_diagnostics_completion_actions_formatting_priority() {
    let (ts_c2s_tx, ts_c2s_rx) = tokio::io::duplex(64 * 1024);
    let (ts_s2c_tx, ts_s2c_rx) = tokio::io::duplex(64 * 1024);
    let ts_state = FakeServerState::new();
    let ts_task = tokio::spawn(run_scriptable_fake_server(
        ts_c2s_rx,
        ts_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf16,
            tag: "ts".to_owned(),
            completion_label: "tsSymbol".to_owned(),
            format_prefix: "// formatted-by-ts\n".to_owned(),
            pull_diagnostics: false,
            diagnostic_message: "TypeScript diagnostic".to_owned(),
        },
        ts_state,
    ));

    let (es_c2s_tx, es_c2s_rx) = tokio::io::duplex(64 * 1024);
    let (es_s2c_tx, es_s2c_rx) = tokio::io::duplex(64 * 1024);
    let es_state = FakeServerState::new();
    let es_task = tokio::spawn(run_scriptable_fake_server(
        es_c2s_rx,
        es_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf8,
            tag: "eslint".to_owned(),
            completion_label: "eslintRule".to_owned(),
            format_prefix: "// formatted-by-eslint\n".to_owned(),
            pull_diagnostics: false,
            diagnostic_message: "ESLint rule violation".to_owned(),
        },
        es_state,
    ));

    let orchestrator = LspOrchestrator::new();
    let ts_client = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts",
        ts_s2c_rx,
        ts_c2s_tx,
        Some("/ws".to_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    let es_client = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::Eslint,
        "eslint",
        es_s2c_rx,
        es_c2s_tx,
        Some("/ws".to_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    ts_client
        .initialize(Path::new("/ws"))
        .await
        .expect("ts init");
    es_client
        .initialize(Path::new("/ws"))
        .await
        .expect("es init");
    orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&ts_client));
    orchestrator.register_client(LspServerKind::Eslint, Arc::clone(&es_client));

    let uri = "file:///ws/src/app.ts";
    let mut events = orchestrator.subscribe();
    orchestrator.sync_open_document(uri, "typescript", Rope::from_str("const 🚀 = 日本語();\n"));

    // Wait for publishDiagnostics from BOTH servers.
    let mut saw_ts = false;
    let mut saw_es = false;
    while !(saw_ts && saw_es) {
        if let Ok(LspEvent::Diagnostics { kind, .. }) =
            tokio::time::timeout(std::time::Duration::from_secs(3), events.recv())
                .await
                .expect("diag timeout")
        {
            if kind == LspServerKind::TypeScript {
                saw_ts = true;
            }
            if kind == LspServerKind::Eslint {
                saw_es = true;
            }
        }
    }

    // 1. Diagnostics merged from both servers with preserved serverKind & source!
    let diags = orchestrator.diagnostics_for_uri(uri);
    assert_eq!(diags.len(), 2);
    assert!(
        diags
            .iter()
            .any(|d| d.server_kind == Some(LspServerKind::TypeScript)
                && d.source.as_deref() == Some("ts"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.server_kind == Some(LspServerKind::Eslint)
                && d.source.as_deref() == Some("eslint"))
    );

    // 2. Completions merged with source attribution & routed resolve!
    let comp = orchestrator
        .merged_completion(uri, Some("typescript"), LspPosition::new(1, 11), None)
        .await
        .expect("comp");
    assert_eq!(comp.items.len(), 2);
    let es_item = comp
        .items
        .iter()
        .find(|i| i.label == "eslintRule")
        .expect("eslint completion");
    assert_eq!(es_item.server_kind, Some(LspServerKind::Eslint));
    assert_eq!(es_item.source_label.as_deref(), Some("ESLint"));
    let resolved = orchestrator
        .resolve_completion_item(uri, Some("typescript"), es_item)
        .await
        .expect("resolve");
    assert_eq!(
        resolved.documentation.as_deref(),
        Some("Resolved by eslint")
    );

    // 3. Code actions merged across both servers (preferred first).
    let actions = orchestrator
        .merged_code_actions(
            uri,
            Some("typescript"),
            LspRange::new(LspPosition::new(1, 11), LspPosition::new(1, 14)),
            &diags,
        )
        .await
        .expect("actions");
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].server_kind, Some(LspServerKind::Eslint));
    assert!(actions[0].is_preferred);
    assert_eq!(actions[1].server_kind, Some(LspServerKind::TypeScript));

    // 4. Configurable formatting priority!
    let default_fmt = orchestrator
        .formatted_edits(uri, "typescript", 2, true)
        .await
        .expect("default fmt");
    assert_eq!(default_fmt[0].new_text, "// formatted-by-ts\n");

    orchestrator.set_formatting_priority(
        "typescript",
        vec![LspServerKind::Eslint, LspServerKind::TypeScript],
    );
    let custom_fmt = orchestrator
        .formatted_edits(uri, "typescript", 2, true)
        .await
        .expect("custom fmt");
    assert_eq!(custom_fmt[0].new_text, "// formatted-by-eslint\n");

    orchestrator.shutdown_all().await.expect("shutdown");
    ts_task.await.expect("ts exit");
    es_task.await.expect("es exit");
}

#[tokio::test]
async fn multi_root_routing_workspace_folders_watched_files_and_progress() {
    let tmp = TempDir::new().expect("tempdir");
    let mono_root = tmp.path().to_path_buf();
    let pkg_a = mono_root.join("packages").join("pkg-a");
    let pkg_b = mono_root.join("packages").join("pkg-b");
    std::fs::create_dir_all(pkg_a.join("src")).expect("pkg-a");
    std::fs::create_dir_all(pkg_b.join("src")).expect("pkg-b");
    std::fs::write(pkg_a.join("tsconfig.json"), "{}").expect("tsconfig a");
    std::fs::write(pkg_b.join("tsconfig.json"), "{}").expect("tsconfig b");

    let (a_c2s_tx, a_c2s_rx) = tokio::io::duplex(64 * 1024);
    let (a_s2c_tx, a_s2c_rx) = tokio::io::duplex(64 * 1024);
    let a_state = FakeServerState::new();
    let a_task = tokio::spawn(run_scriptable_fake_server(
        a_c2s_rx,
        a_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf16,
            tag: "pkg-a".to_owned(),
            completion_label: "fromA".to_owned(),
            format_prefix: String::new(),
            pull_diagnostics: false,
            diagnostic_message: String::new(),
        },
        a_state.clone(),
    ));

    let (b_c2s_tx, b_c2s_rx) = tokio::io::duplex(64 * 1024);
    let (b_s2c_tx, b_s2c_rx) = tokio::io::duplex(64 * 1024);
    let b_state = FakeServerState::new();
    let b_task = tokio::spawn(run_scriptable_fake_server(
        b_c2s_rx,
        b_s2c_tx,
        FakeServerConfig {
            encoding: PositionEncoding::Utf16,
            tag: "pkg-b".to_owned(),
            completion_label: "fromB".to_owned(),
            format_prefix: String::new(),
            pull_diagnostics: false,
            diagnostic_message: String::new(),
        },
        b_state.clone(),
    ));

    let orchestrator = LspOrchestrator::new();
    orchestrator.update_workspace_folders(vec![mono_root.clone()]);

    let client_a = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts-pkg-a",
        a_s2c_rx,
        a_c2s_tx,
        Some(pkg_a.to_string_lossy().into_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    let client_b = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts-pkg-b",
        b_s2c_rx,
        b_c2s_tx,
        Some(pkg_b.to_string_lossy().into_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    client_a.initialize(&pkg_a).await.expect("init a");
    client_b.initialize(&pkg_b).await.expect("init b");
    orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client_a));
    orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client_b));

    let file_a = pkg_a.join("src").join("index.ts");
    let file_b = pkg_b.join("src").join("index.ts");
    let uri_a = path_to_file_uri(&file_a);
    let uri_b = path_to_file_uri(&file_b);

    orchestrator.sync_open_document(
        &uri_a,
        "typescript",
        Rope::from_str("export const a = 1;\n"),
    );
    orchestrator.sync_open_document(
        &uri_b,
        "typescript",
        Rope::from_str("export const b = 2;\n"),
    );

    let comp_a = orchestrator
        .merged_completion(&uri_a, Some("typescript"), LspPosition::new(1, 1), None)
        .await
        .expect("comp a");
    assert_eq!(comp_a.items.len(), 1);
    assert_eq!(comp_a.items[0].label, "fromA");

    let comp_b = orchestrator
        .merged_completion(&uri_b, Some("typescript"), LspPosition::new(1, 1), None)
        .await
        .expect("comp b");
    assert_eq!(comp_b.items.len(), 1);
    assert_eq!(comp_b.items[0].label, "fromB");

    // Workspace folder addition notifies all running servers!
    let extra_folder = mono_root.join("packages").join("pkg-c");
    orchestrator.update_workspace_folders(vec![mono_root.clone(), extra_folder]);

    // Watched files broadcast reaches all servers!
    orchestrator.did_change_watched_files_all(&[LspFileEvent {
        uri: uri_a.clone(),
        change_type: FileChangeType::Changed,
    }]);

    // Barrier via hover on both servers.
    let _ = client_a.request_hover(&uri_a, LspPosition::new(1, 1)).await;
    let _ = client_b.request_hover(&uri_b, LspPosition::new(1, 1)).await;

    assert_eq!(a_state.folder_events.lock().expect("fa").len(), 1);
    assert_eq!(b_state.folder_events.lock().expect("fb").len(), 1);
    assert_eq!(a_state.watched_events.lock().expect("wa").len(), 1);
    assert_eq!(b_state.watched_events.lock().expect("wb").len(), 1);

    orchestrator.shutdown_all().await.expect("shutdown");
    a_task.await.expect("a exit");
    b_task.await.expect("b exit");
}

#[tokio::test]
async fn workspace_apply_edit_preview_resource_ops_confinement_and_async_reply() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().to_path_buf();
    let existing = ws.join("main.ts");
    let to_rename = ws.join("old.ts");
    let renamed = ws.join("moved.ts");
    let to_delete = ws.join("obsolete.ts");
    let to_create = ws.join("created.ts");

    std::fs::write(&existing, "const 🚀 = oldName();\n").expect("write existing");
    std::fs::write(&to_rename, "export const v = 1;\n").expect("write rename src");
    std::fs::write(&to_delete, "// delete me\n").expect("write delete target");

    let existing_uri = path_to_file_uri(&existing);
    let rename_old_uri = path_to_file_uri(&to_rename);
    let rename_new_uri = path_to_file_uri(&renamed);
    let delete_uri = path_to_file_uri(&to_delete);
    let create_uri = path_to_file_uri(&to_create);

    let (c2s_tx, c2s_rx) = tokio::io::duplex(64 * 1024);
    let (s2c_tx, s2c_rx) = tokio::io::duplex(64 * 1024);
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel::<Value>();
    let (progress_reply_tx, progress_reply_rx) = tokio::sync::oneshot::channel::<Value>();

    let srv_existing_uri = existing_uri.clone();
    let srv_create_uri = create_uri.clone();
    let srv_rename_old = rename_old_uri.clone();
    let srv_rename_new = rename_new_uri.clone();
    let srv_delete_uri = delete_uri.clone();

    let server_task = tokio::spawn(async move {
        let mut reader = BufReader::new(c2s_rx);
        let mut writer = s2c_tx;
        let mut reply_tx = Some(reply_tx);
        let mut progress_reply_tx = Some(progress_reply_tx);

        while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
            if msg.get("method").is_none() {
                if msg.get("id") == Some(&json!(501))
                    && let Some(tx) = reply_tx.take()
                {
                    let _ = tx.send(msg["result"].clone());
                }
                if msg.get("id") == Some(&json!(500))
                    && let Some(tx) = progress_reply_tx.take()
                {
                    let _ = tx.send(msg["result"].clone());
                }
                continue;
            }
            let id = msg.get("id").cloned();
            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
            match method {
                "initialize" => {
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "capabilities": { "positionEncoding": "utf-16", "hoverProvider": true } }
                        }),
                    )
                    .await;
                }
                "initialized" => {
                    // Test window/workDoneProgress/create + concurrent $/progress tokens
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": 500,
                            "method": "window/workDoneProgress/create",
                            "params": { "token": "tok-a" }
                        }),
                    )
                    .await;
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "$/progress",
                            "params": { "token": "tok-a", "value": { "kind": "begin", "title": "Indexing A", "percentage": 20 } }
                        }),
                    )
                    .await;
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "$/progress",
                            "params": { "token": "tok-b", "value": { "kind": "begin", "title": "Indexing B", "percentage": 60 } }
                        }),
                    )
                    .await;
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "$/progress",
                            "params": { "token": "tok-a", "value": { "kind": "end" } }
                        }),
                    )
                    .await;

                    // Send workspace/applyEdit with CreateFile, RenameFile, DeleteFile + text edits after emoji!
                    // In UTF-16: "const "(6) + "🚀"(2) + " = "(3) = 11..18 is "oldName"
                    write_framed(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": 501,
                            "method": "workspace/applyEdit",
                            "params": {
                                "label": "Refactor module",
                                "edit": {
                                    "documentChanges": [
                                        { "kind": "create", "uri": srv_create_uri },
                                        {
                                            "textDocument": { "uri": srv_create_uri, "version": null },
                                            "edits": [{
                                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                                                "newText": "export const created = true;\n"
                                            }]
                                        },
                                        {
                                            "textDocument": { "uri": srv_existing_uri, "version": null },
                                            "edits": [{
                                                "range": { "start": { "line": 0, "character": 11 }, "end": { "line": 0, "character": 18 } },
                                                "newText": "newName"
                                            }]
                                        },
                                        { "kind": "rename", "oldUri": srv_rename_old, "newUri": srv_rename_new },
                                        { "kind": "delete", "uri": srv_delete_uri }
                                    ]
                                }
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
                            "result": { "contents": "not blocked!" }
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

    let orchestrator = LspOrchestrator::new();
    let client = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts-apply",
        s2c_rx,
        c2s_tx,
        Some(ws.to_string_lossy().into_owned()),
        None,
        0,
        true,
        orchestrator.ropes(),
    ));
    orchestrator.register_client(LspServerKind::TypeScript, Arc::clone(&client));
    let mut events = orchestrator.subscribe();

    client.initialize(&ws).await.expect("init");
    assert_eq!(
        progress_reply_rx.await.expect("progress create reply"),
        Value::Null
    );

    // Wait for ApplyEdit event from server.
    let (edit_id, label, edit) = loop {
        if let Ok(LspEvent::ApplyEdit {
            edit_id,
            label,
            edit,
            ..
        }) = tokio::time::timeout(std::time::Duration::from_secs(3), events.recv())
            .await
            .expect("applyEdit timeout")
        {
            break (edit_id, label, edit);
        }
    };
    assert_eq!(label.as_deref(), Some("Refactor module"));
    assert_eq!(edit.resource_operations.len(), 3);

    // Concurrent progress token tok-b must STILL be Indexing even after tok-a finished!
    assert_eq!(client.status().state, LspServerState::Indexing);
    assert_eq!(
        client.status().progress.as_ref().map(|p| p.token.as_str()),
        Some("tok-b")
    );

    // Reader pump MUST NOT be blocked while awaiting user preview approval!
    let hover = client
        .request_hover(&existing_uri, LspPosition::new(1, 1))
        .await
        .expect("hover during pending applyEdit")
        .expect("hover payload");
    assert_eq!(hover.contents, "not blocked!");

    // Preview does NOT mutate disk yet!
    let preview = preview_workspace_edit(&ws, &edit, label.clone(), &orchestrator.ropes())
        .expect("preview succeeds");
    assert_eq!(preview.resource_operations.len(), 3);
    assert_eq!(
        preview
            .resource_operations
            .iter()
            .map(|r| r.kind)
            .collect::<Vec<_>>(),
        vec![
            dc_lsp::LspResourceOperationKind::CreateFile,
            dc_lsp::LspResourceOperationKind::RenameFile,
            dc_lsp::LspResourceOperationKind::DeleteFile,
        ]
    );
    let preview_json = serde_json::to_value(&preview).expect("serialize preview");
    assert_eq!(preview_json["resourceOperations"][0]["kind"], "createFile");
    assert_eq!(preview_json["resourceOperations"][1]["kind"], "renameFile");
    assert_eq!(preview_json["resourceOperations"][2]["kind"], "deleteFile");
    assert_eq!(preview.file_edits.len(), 2);
    assert!(!to_create.exists());
    assert!(to_rename.exists());
    assert!(to_delete.exists());

    // Confinement check rejects path traversal escaping workspace root!
    let mut escaping_edit = edit.clone();
    escaping_edit
        .resource_operations
        .push(dc_lsp::LspResourceOperation::DeleteFile {
            uri: path_to_file_uri(&ws.join("..").join("outside.ts")),
            recursive: false,
            ignore_if_not_exists: false,
        });
    assert!(
        preview_workspace_edit(&ws, &escaping_edit, None, &orchestrator.ropes()).is_err(),
        "path traversal outside workspace MUST be rejected"
    );
    assert!(
        apply_workspace_edit_confined(&ws, &escaping_edit).is_err(),
        "apply_workspace_edit_confined MUST reject path traversal"
    );

    // User approves -> apply atomically and reply to LSP server!
    let applied = apply_workspace_edit_confined(&ws, &edit).expect("apply confined");
    assert_eq!(applied.created_paths.len(), 1);
    assert_eq!(applied.renamed_paths.len(), 1);
    assert_eq!(applied.deleted_paths.len(), 1);
    assert_eq!(applied.modified_paths.len(), 2);
    assert!(!applied.watched_file_events.is_empty());

    assert_eq!(
        std::fs::read_to_string(&existing).expect("read existing"),
        "const 🚀 = newName();\n"
    );
    assert_eq!(
        std::fs::read_to_string(&to_create).expect("read created"),
        "export const created = true;\n"
    );
    assert!(!to_rename.exists());
    assert!(renamed.exists());
    assert!(!to_delete.exists());

    assert!(orchestrator.respond_apply_edit(&edit_id, true, None).await);
    let server_reply = tokio::time::timeout(std::time::Duration::from_secs(3), reply_rx)
        .await
        .expect("reply timeout")
        .expect("reply recv");
    assert_eq!(server_reply["applied"], json!(true));

    orchestrator.shutdown_all().await.expect("shutdown");
    server_task.await.expect("server exit");
}

#[test]
fn detects_monorepo_project_roots_per_language_within_workspace() {
    let tmp = TempDir::new().expect("tempdir");
    let root = tmp.path().to_path_buf();
    let ts_sub = root.join("apps").join("web");
    let py_sub = root.join("services").join("ml");
    let java_sub = root.join("services").join("billing");
    std::fs::create_dir_all(ts_sub.join("src")).expect("ts dir");
    std::fs::create_dir_all(py_sub.join("app")).expect("py dir");
    std::fs::create_dir_all(java_sub.join("src")).expect("java dir");
    std::fs::write(ts_sub.join("tsconfig.json"), "{}").expect("tsconfig");
    std::fs::write(py_sub.join("pyproject.toml"), "[project]\nname='ml'\n").expect("pyproject");
    std::fs::write(java_sub.join("pom.xml"), "<project/>").expect("pom");

    let folders = vec![root.clone()];
    assert_eq!(
        dc_lsp::detect_project_root_for_file(
            &ts_sub.join("src").join("index.ts"),
            LspServerKind::TypeScript,
            &folders,
        ),
        ts_sub
    );
    assert_eq!(
        dc_lsp::detect_project_root_for_file(
            &py_sub.join("app").join("main.py"),
            LspServerKind::Python,
            &folders,
        ),
        py_sub
    );
    assert_eq!(
        dc_lsp::detect_project_root_for_file(
            &java_sub.join("src").join("App.java"),
            LspServerKind::Java,
            &folders,
        ),
        java_sub
    );

    // Ensure instance keys distinguish roots cleanly.
    let k1 = LspServerInstanceKey::new(LspServerKind::TypeScript, "/a");
    let k2 = LspServerInstanceKey::new(LspServerKind::TypeScript, "/b");
    assert_ne!(k1, k2);
    let _ = PathBuf::from("/ok");
}

#[test]
fn ordered_document_changes_rename_then_edit_and_delete_then_create() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().to_path_buf();
    let file_a = ws.join("a.ts");
    let file_b = ws.join("b.ts");
    let file_x = ws.join("x.ts");
    // Line has Emoji 🚀 (2 UTF-16 code units, 1 scalar).
    // "const 🚀 = oldFn();\n": UTF-16 cols for "oldFn" are 11..16 (scalar 10..15).
    std::fs::write(&file_a, "const 🚀 = oldFn();\n").expect("write a.ts");
    std::fs::write(&file_x, "stale old content\n").expect("write x.ts");

    let uri_a = path_to_file_uri(&file_a);
    let uri_b = path_to_file_uri(&file_b);
    let uri_x = path_to_file_uri(&file_x);

    let ropes = dc_lsp::DocumentRopeStore::new();
    ropes.upsert(&uri_a, Rope::from_str("const 🚀 = oldFn();\n"));

    let raw_edit = json!({
        "documentChanges": [
            { "kind": "rename", "oldUri": uri_a, "newUri": uri_b },
            {
                "textDocument": { "uri": uri_b, "version": null },
                "edits": [{
                    "range": {
                        "start": { "line": 0, "character": 11 },
                        "end": { "line": 0, "character": 16 }
                    },
                    "newText": "renamedFn"
                }]
            },
            { "kind": "delete", "uri": uri_x },
            { "kind": "create", "uri": uri_x },
            {
                "textDocument": { "uri": uri_x, "version": null },
                "edits": [{
                    "range": {
                        "start": { "line": 0, "character": 0 },
                        "end": { "line": 0, "character": 0 }
                    },
                    "newText": "export const fresh = 1;\n"
                }]
            }
        ]
    });

    let parsed =
        dc_lsp::parse_workspace_edit_with_ropes(&raw_edit, &ropes, PositionEncoding::Utf16)
            .expect("parse ordered documentChanges");
    assert_eq!(parsed.ordered_operations.len(), 5);

    // Preview simulates virtual state in exact order -> zero warnings & accurate snippets!
    let preview = preview_workspace_edit(&ws, &parsed, Some("Ordered refactor".to_owned()), &ropes)
        .expect("ordered preview succeeds");
    assert!(
        preview.warnings.is_empty(),
        "expected 0 warnings for [Rename->Edit, Delete->Create->Edit], got {:?}",
        preview.warnings
    );
    assert_eq!(preview.file_edits.len(), 2);
    assert_eq!(preview.file_edits[0].before_snippet, "const 🚀 = oldFn();");
    assert_eq!(
        preview.file_edits[0].after_snippet,
        "const 🚀 = renamedFn();"
    );
    assert_eq!(preview.file_edits[1].before_snippet, "");
    assert_eq!(
        preview.file_edits[1].after_snippet,
        "export const fresh = 1;"
    );

    // Disk must still be untouched after preview.
    assert!(file_a.exists());
    assert!(!file_b.exists());
    assert_eq!(
        std::fs::read_to_string(&file_x).expect("x"),
        "stale old content\n"
    );

    // Apply in exact order -> a renamed to b AND edited after Emoji; x deleted, recreated & populated!
    let applied = apply_workspace_edit_confined(&ws, &parsed).expect("apply ordered edit");
    assert_eq!(applied.renamed_paths.len(), 1);
    assert_eq!(applied.deleted_paths.len(), 1);
    assert_eq!(applied.created_paths.len(), 1);
    assert!(!file_a.exists());
    assert_eq!(
        std::fs::read_to_string(&file_b).expect("read b.ts"),
        "const 🚀 = renamedFn();\n"
    );
    assert_eq!(
        std::fs::read_to_string(&file_x).expect("read x.ts"),
        "export const fresh = 1;\n"
    );
}

#[test]
fn prepare_rename_handles_default_behavior_true_and_false() {
    let ropes = dc_lsp::DocumentRopeStore::new();
    let uri = "file:///demo.ts";
    ropes.upsert(uri, Rope::from_str("const 🚀 = alpha();\n"));

    let allowed = dc_lsp::parse_prepare_rename_with_ropes(
        &json!({ "defaultBehavior": true }),
        uri,
        &ropes,
        PositionEncoding::Utf16,
    )
    .expect("defaultBehavior: true must return Some");
    assert!(allowed.default_behavior);

    let rejected = dc_lsp::parse_prepare_rename_with_ropes(
        &json!({ "defaultBehavior": false }),
        uri,
        &ropes,
        PositionEncoding::Utf16,
    );
    assert!(rejected.is_none());
}

#[tokio::test]
async fn diagnostics_deduplication_and_save_include_text_capability() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().to_path_buf();
    let file_path = ws.join("dup.ts");
    let source = "const x = 1;\n";
    std::fs::write(&file_path, source).expect("write dup.ts");
    let uri = path_to_file_uri(&file_path);

    let saved_with_text = Arc::new(tokio::sync::Mutex::new(Vec::<Option<String>>::new()));
    let saved_without_text = Arc::new(tokio::sync::Mutex::new(Vec::<Option<String>>::new()));

    async fn spawn_save_diag_server(
        include_text: bool,
        diag_source: &'static str,
        save_log: Arc<tokio::sync::Mutex<Vec<Option<String>>>>,
        uri_for_diag: String,
    ) -> (
        tokio::io::DuplexStream,
        tokio::io::DuplexStream,
        tokio::task::JoinHandle<()>,
    ) {
        let (c2s_tx, c2s_rx) = tokio::io::duplex(64 * 1024);
        let (s2c_tx, s2c_rx) = tokio::io::duplex(64 * 1024);
        let handle = tokio::spawn(async move {
            let mut reader = BufReader::new(c2s_rx);
            let mut writer = s2c_tx;
            while let Ok(Some(msg)) = read_rpc_message(&mut reader).await {
                let id = msg.get("id").cloned();
                let Some(method) = msg.get("method").and_then(Value::as_str) else {
                    continue;
                };
                match method {
                    "initialize" => {
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "capabilities": {
                                        "textDocumentSync": {
                                            "openClose": true,
                                            "change": 2,
                                            "save": { "includeText": include_text }
                                        },
                                        "diagnosticProvider": {
                                            "interFileDependencies": false,
                                            "workspaceDiagnostics": false
                                        }
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "textDocument/didSave" => {
                        let txt = msg
                            .pointer("/params/text")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                        save_log.lock().await.push(txt);
                    }
                    "textDocument/diagnostic" => {
                        write_framed(
                            &mut writer,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "kind": "full",
                                    "items": [{
                                        "range": {
                                            "start": { "line": 0, "character": 6 },
                                            "end": { "line": 0, "character": 7 }
                                        },
                                        "severity": 2,
                                        "code": "no-unused",
                                        "source": diag_source,
                                        "message": "Unused variable x"
                                    }]
                                }
                            }),
                        )
                        .await;
                    }
                    "shutdown" => {
                        write_framed(
                            &mut writer,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": Value::Null }),
                        )
                        .await;
                    }
                    "exit" => break,
                    _ => {}
                }
            }
            let _ = uri_for_diag;
        });
        (s2c_rx, c2s_tx, handle)
    }

    let (ts_rx, ts_tx, ts_task) =
        spawn_save_diag_server(false, "ts", Arc::clone(&saved_without_text), uri.clone()).await;
    let (es_rx, es_tx, es_task) =
        spawn_save_diag_server(true, "eslint", Arc::clone(&saved_with_text), uri.clone()).await;

    let orch = LspOrchestrator::new();
    let ts_client = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::TypeScript,
        "ts",
        ts_rx,
        ts_tx,
        Some(ws.to_string_lossy().into_owned()),
        None,
        0,
        true,
        orch.ropes(),
    ));
    let es_client = Arc::new(LspClient::from_io_with_ropes(
        LspServerKind::Eslint,
        "eslint",
        es_rx,
        es_tx,
        Some(ws.to_string_lossy().into_owned()),
        None,
        0,
        true,
        orch.ropes(),
    ));

    orch.register_client(LspServerKind::TypeScript, Arc::clone(&ts_client));
    orch.register_client(LspServerKind::Eslint, Arc::clone(&es_client));
    ts_client.initialize(&ws).await.expect("ts init");
    es_client.initialize(&ws).await.expect("eslint init");

    orch.sync_open_document(&uri, "typescript", Rope::from_str(source));
    orch.sync_save_document(&uri, Some("typescript"), Some(source));

    // Both servers emit identical (uri, range, severity, code, message) -> deduplicated to 1!
    let pulled = orch
        .pull_document_diagnostics(&uri, Some("typescript"))
        .await
        .expect("pull merged");
    assert_eq!(pulled.diagnostics.len(), 1);
    assert_eq!(orch.diagnostics_for_uri(&uri).len(), 1);

    // Flush via shutdown so both didSave notifications are guaranteed processed.
    orch.shutdown_all().await.expect("shutdown");
    ts_task.await.expect("ts exit");
    es_task.await.expect("es exit");

    // TS server advertised save.includeText = false -> didSave MUST omit `text`.
    assert_eq!(saved_without_text.lock().await.as_slice(), &[None]);
    // ESLint server advertised save.includeText = true -> didSave MUST include `text`.
    assert_eq!(
        saved_with_text.lock().await.as_slice(),
        &[Some(source.to_owned())]
    );
}
