
use super::*;
use std::io::Cursor;

#[test]
fn roundtrips_utf8_framed_messages_sync() {
    let msg1 = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "note": "Gruezi Welt" } });
    let msg2 = json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} });

    let mut stream = encode_rpc_message(&msg1).expect("encode msg1");
    stream.extend_from_slice(&encode_rpc_message(&msg2).expect("encode msg2"));

    let mut cursor = Cursor::new(stream);
    let decoded1 = read_rpc_message_sync(&mut cursor)
        .expect("read msg1")
        .expect("msg1 present");
    let decoded2 = read_rpc_message_sync(&mut cursor)
        .expect("read msg2")
        .expect("msg2 present");
    let eof = read_rpc_message_sync(&mut cursor).expect("clean eof");

    assert_eq!(decoded1, msg1);
    assert_eq!(decoded2, msg2);
    assert!(eof.is_none());
}

#[tokio::test]
async fn roundtrips_framed_message_async_with_content_type() {
    let payload = json!({ "jsonrpc": "2.0", "id": 7, "result": { "ok": true } });
    let body = serde_json::to_vec(&payload).expect("serialize");
    let raw = format!(
        "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        String::from_utf8(body).expect("utf8")
    );

    let mut reader = tokio::io::BufReader::new(raw.as_bytes());
    let decoded = read_rpc_message(&mut reader)
        .await
        .expect("async read")
        .expect("message present");
    assert_eq!(decoded, payload);
}

#[test]
fn rejects_missing_content_length() {
    let raw = b"Content-Type: application/json\r\n\r\n{}";
    let mut cursor = Cursor::new(&raw[..]);
    let err = read_rpc_message_sync(&mut cursor).expect_err("should fail without length");
    assert_eq!(err.code, DcErrorCode::InvalidInput);
}

#[tokio::test]
async fn rejects_unbounded_header_lines_over_16kib() {
    let giant_header = format!(
        "X-Evil: {}\r\nContent-Length: 2\r\n\r\n{{}}",
        "A".repeat(20_000)
    );
    let mut async_reader = tokio::io::BufReader::new(giant_header.as_bytes());
    let async_err = read_rpc_message(&mut async_reader)
        .await
        .expect_err("must reject header > 16 KiB");
    assert_eq!(async_err.code, DcErrorCode::InvalidInput);

    let mut sync_cursor = Cursor::new(giant_header.as_bytes());
    let sync_err = read_rpc_message_sync(&mut sync_cursor)
        .expect_err("sync codec must reject header > 16 KiB");
    assert_eq!(sync_err.code, DcErrorCode::InvalidInput);
}

#[test]
fn parses_lsp_wire_responses_cleanly() {
    let diag_params = json!({
        "uri": "file:///workspace/src/main.rs",
        "diagnostics": [
            {
                "range": { "start": { "line": 3, "character": 4 }, "end": { "line": 3, "character": 10 } },
                "severity": 1,
                "code": "E0425",
                "source": "rustc",
                "message": "cannot find value `foo` in this scope",
                "tags": [1]
            }
        ]
    });
    let (uri, diags) = parse_publish_diagnostics(&diag_params).expect("parse diagnostics");
    assert_eq!(uri, "file:///workspace/src/main.rs");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
    assert_eq!(diags[0].code.as_deref(), Some("E0425"));
    assert_eq!(diags[0].tags, vec!["unnecessary".to_owned()]);

    let hover = parse_hover_response(&json!({
        "contents": { "kind": "markdown", "value": "```rust\nfn main()\n```" },
        "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 7 } }
    }))
    .expect("parse hover");
    assert!(hover.contents.contains("fn main()"));
}

#[test]
fn parses_full_lsp_317_completion_list_and_capabilities() {
    let list_payload = json!({
        "isIncomplete": true,
        "items": [
            {
                "label": "useEffect",
                "kind": 3,
                "labelDetails": {
                    "detail": "(effect: EffectCallback)",
                    "description": "react"
                },
                "detail": "Auto import from 'react'",
                "sortText": "0001",
                "filterText": "useEffect",
                "preselect": true,
                "tags": [1],
                "insertText": "useEffect(() => {\n  $0\n})",
                "insertTextFormat": 2,
                "textEdit": {
                    "newText": "useEffect",
                    "insert": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 3 } },
                    "replace": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 9 } }
                },
                "commitCharacters": ["(", "."],
                "data": { "entryName": "useEffect", "source": "react" }
            },
            {
                "label": "legacyFn",
                "kind": 3,
                "deprecated": true,
                "textEdit": {
                    "range": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 6 } },
                    "newText": "legacyFn()"
                }
            }
        ]
    });

    let parsed = parse_completion_list(&list_payload);
    assert!(parsed.is_incomplete);
    assert_eq!(parsed.items.len(), 2);

    let first = &parsed.items[0];
    assert_eq!(first.label, "useEffect");
    assert_eq!(
        first.label_details,
        Some(LspCompletionLabelDetails {
            detail: Some("(effect: EffectCallback)".to_owned()),
            description: Some("react".to_owned()),
        })
    );
    assert_eq!(first.sort_text.as_deref(), Some("0001"));
    assert_eq!(first.filter_text.as_deref(), Some("useEffect"));
    assert!(first.preselect);
    assert!(first.deprecated);
    assert_eq!(
        first.commit_characters,
        vec!["(".to_owned(), ".".to_owned()]
    );
    assert_eq!(
        first.data,
        Some(json!({ "entryName": "useEffect", "source": "react" }))
    );
    assert_eq!(
        first.text_edit,
        Some(LspCompletionTextEdit::InsertReplace {
            new_text: "useEffect".to_owned(),
            insert: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 4)),
            replace: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 10)),
        })
    );

    let wire = completion_item_to_lsp_wire(first);
    let roundtripped = parse_completion_item(&wire).expect("wire roundtrip");
    assert_eq!(roundtripped, *first);

    let second = &parsed.items[1];
    assert!(second.deprecated);
    assert_eq!(
        second.text_edit,
        Some(LspCompletionTextEdit::TextEdit {
            range: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 7)),
            new_text: "legacyFn()".to_owned(),
        })
    );

    let array_list = parse_completion_list(&json!([{ "label": "plain", "kind": 6 }]));
    assert!(!array_list.is_incomplete);
    assert_eq!(array_list.items.len(), 1);
    assert!(!array_list.items[0].deprecated);

    let caps = parse_server_capabilities_summary(&json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": {
            "triggerCharacters": [".", ":", "@"],
            "allCommitCharacters": [";", "("],
            "resolveProvider": true
        },
        "signatureHelpProvider": {
            "triggerCharacters": ["(", ","],
            "retriggerCharacters": [","]
        }
    }));
    assert_eq!(caps.completion_trigger_characters, vec![".", ":", "@"]);
    assert_eq!(caps.completion_commit_characters, vec![";", "("]);
    assert!(caps.completion_resolve_provider);
    assert_eq!(caps.signature_help_trigger_characters, vec!["(", ","]);
    assert_eq!(caps.signature_help_retrigger_characters, vec![","]);
    assert!(caps.incremental_sync);
}
