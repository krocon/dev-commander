use super::{CdpSessionState, SourceMapHint};
use crate::models::{CdpCommand, CdpEvent, CdpResponse};
use dc_core::DcResult;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Deterministic in-memory mock CDP server for unit tests only.
#[derive(Debug, Clone)]
pub struct MockCdpServer {
    target_url: String,
    dom_root: Value,
    response_bodies: BTreeMap<String, String>,
}

impl Default for MockCdpServer {
    fn default() -> Self {
        Self::new("http://127.0.0.1:1460")
    }
}

impl MockCdpServer {
    #[must_use]
    pub fn new(target_url: impl Into<String>) -> Self {
        let target_url = target_url.into();
        let title_text = json!({
            "nodeId": 8,
            "nodeType": 3,
            "nodeName": "#text",
            "localName": "",
            "nodeValue": "Dev Commander Web Studio"
        });
        let title_node = json!({
            "nodeId": 7,
            "nodeType": 1,
            "nodeName": "H1",
            "localName": "h1",
            "attributes": ["class", "card-title"],
            "children": [title_text]
        });
        let card_node = json!({
            "nodeId": 6,
            "nodeType": 1,
            "nodeName": "SECTION",
            "localName": "section",
            "attributes": ["id", "hero-card", "class", "card active"],
            "children": [title_node]
        });
        let main_node = json!({
            "nodeId": 5,
            "nodeType": 1,
            "nodeName": "MAIN",
            "localName": "main",
            "attributes": ["id", "app-root", "class", "shell"],
            "children": [card_node]
        });
        let head_node = json!({
            "nodeId": 3,
            "nodeType": 1,
            "nodeName": "HEAD",
            "localName": "head",
            "attributes": [],
            "children": []
        });
        let body_node = json!({
            "nodeId": 4,
            "nodeType": 1,
            "nodeName": "BODY",
            "localName": "body",
            "attributes": ["data-theme", "dark"],
            "children": [main_node]
        });
        let html_node = json!({
            "nodeId": 2,
            "nodeType": 1,
            "nodeName": "HTML",
            "localName": "html",
            "attributes": ["lang", "en"],
            "children": [head_node, body_node]
        });
        let dom_root = json!({
            "nodeId": 1,
            "nodeType": 9,
            "nodeName": "#document",
            "localName": "",
            "nodeValue": "",
            "children": [html_node]
        });

        let mut response_bodies = BTreeMap::new();
        response_bodies.insert(
            "req-doc-1".to_owned(),
            "<!doctype html><html><body><main id=\"app-root\"></main></body></html>".to_owned(),
        );
        response_bodies.insert(
            "req-css-2".to_owned(),
            ".card { color: #888888; padding: 8px; }\n#hero-card.card.active { color: var(--dc-text-primary); padding: 16px; }".to_owned(),
        );
        response_bodies.insert(
            "req-api-3".to_owned(),
            r#"{"status":"ok","items":[{"id":1,"name":"Super Editor"}]}"#.to_owned(),
        );
        response_bodies.insert(
            "req-api-4".to_owned(),
            r#"{"created":true,"id":42}"#.to_owned(),
        );

        Self {
            target_url,
            dom_root,
            response_bodies,
        }
    }

    /// Produces realistic deterministic CDP events (console logs + network lifecycle).
    #[must_use]
    pub fn initial_events(&self) -> Vec<CdpEvent> {
        let base = self.target_url.trim_end_matches('/');
        vec![
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "info",
                    "args": [
                        { "type": "string", "value": "[WebStudio] Connected live preview" },
                        { "type": "string", "value": base }
                    ],
                    "timestamp": 1700000001.100,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "bootstrapPreview",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 11,
                                "columnNumber": 4
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "warning",
                    "args": [
                        { "type": "string", "value": "CSS variable --dc-legacy-accent is deprecated" }
                    ],
                    "timestamp": 1700000001.250,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "applyThemeTokens",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 41,
                                "columnNumber": 12
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "error",
                    "args": [
                        { "type": "string", "value": "TypeError: Cannot read properties of undefined (reading 'metrics')" }
                    ],
                    "timestamp": 1700000001.480,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "renderWidget",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 87,
                                "columnNumber": 19
                            },
                            {
                                "functionName": "onFrame",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 102,
                                "columnNumber": 8
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-doc-1",
                    "type": "Document",
                    "timestamp": 100.000,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/index.html"),
                        "headers": {
                            "Accept": "text/html,application/xhtml+xml"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-doc-1",
                    "type": "Document",
                    "timestamp": 100.018,
                    "response": {
                        "url": format!("{base}/index.html"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "text/html",
                        "headers": {
                            "Content-Type": "text/html; charset=utf-8"
                        },
                        "encodedDataLength": 1420,
                        "timing": {
                            "dnsStart": 0.0,
                            "dnsEnd": 1.2,
                            "connectStart": 1.2,
                            "connectEnd": 3.5,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 4.0,
                            "receiveHeadersEnd": 14.5
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-doc-1",
                    "timestamp": 100.021,
                    "encodedDataLength": 1420
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-css-2",
                    "type": "Stylesheet",
                    "timestamp": 100.025,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/styles.css"),
                        "headers": {
                            "Accept": "text/css"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-css-2",
                    "type": "Stylesheet",
                    "timestamp": 100.036,
                    "response": {
                        "url": format!("{base}/styles.css"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "text/css",
                        "headers": {
                            "Content-Type": "text/css; charset=utf-8"
                        },
                        "encodedDataLength": 890,
                        "timing": {
                            "dnsStart": -1.0,
                            "dnsEnd": -1.0,
                            "connectStart": -1.0,
                            "connectEnd": -1.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 1.0,
                            "receiveHeadersEnd": 9.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-css-2",
                    "timestamp": 100.038,
                    "encodedDataLength": 890
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-api-3",
                    "type": "Fetch",
                    "timestamp": 100.050,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/api/projects?limit=20"),
                        "headers": {
                            "Accept": "application/json",
                            "X-Client": "dev-commander-preview"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-api-3",
                    "type": "Fetch",
                    "timestamp": 100.095,
                    "response": {
                        "url": format!("{base}/api/projects?limit=20"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "application/json",
                        "headers": {
                            "Content-Type": "application/json; charset=utf-8",
                            "Cache-Control": "no-store"
                        },
                        "encodedDataLength": 512,
                        "timing": {
                            "dnsStart": 0.0,
                            "dnsEnd": 0.5,
                            "connectStart": 0.5,
                            "connectEnd": 2.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 3.0,
                            "receiveHeadersEnd": 41.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-api-3",
                    "timestamp": 100.099,
                    "encodedDataLength": 512
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-api-4",
                    "type": "Fetch",
                    "timestamp": 100.120,
                    "request": {
                        "method": "POST",
                        "url": format!("{base}/api/tasks"),
                        "headers": {
                            "Accept": "application/json",
                            "Content-Type": "application/json",
                            "Authorization": "Bearer dev-token"
                        },
                        "postData": r#"{"title":"Verify DevTools","priority":"high"}"#
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-api-4",
                    "type": "Fetch",
                    "timestamp": 100.172,
                    "response": {
                        "url": format!("{base}/api/tasks"),
                        "status": 201,
                        "statusText": "Created",
                        "mimeType": "application/json",
                        "headers": {
                            "Content-Type": "application/json; charset=utf-8"
                        },
                        "encodedDataLength": 128,
                        "timing": {
                            "dnsStart": -1.0,
                            "dnsEnd": -1.0,
                            "connectStart": -1.0,
                            "connectEnd": -1.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 2.0,
                            "receiveHeadersEnd": 49.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-api-4",
                    "timestamp": 100.175,
                    "encodedDataLength": 128
                })),
            ),
        ]
    }

    /// Handles a CDP command deterministically and returns a [`CdpResponse`].
    pub fn handle_command(&mut self, cmd: &CdpCommand) -> CdpResponse {
        let params = cmd.params.as_ref().unwrap_or(&Value::Null);
        match cmd.method.as_str() {
            "Runtime.enable" | "Network.enable" | "DOM.enable" | "CSS.enable" => {
                CdpResponse::ok(cmd.id, json!({}))
            }
            "Runtime.evaluate" => {
                let expr = params
                    .get("expression")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let result = match expr.trim() {
                    "document.title" => json!({
                        "result": { "type": "string", "value": "Dev Commander Web Studio" }
                    }),
                    "window.devicePixelRatio" => json!({
                        "result": { "type": "number", "value": 2, "description": "2" }
                    }),
                    other => json!({
                        "result": { "type": "string", "value": format!("mock_eval({other})") }
                    }),
                };
                CdpResponse::ok(cmd.id, result)
            }
            "DOM.getDocument" => CdpResponse::ok(cmd.id, json!({ "root": self.dom_root })),
            "CSS.getMatchedStylesForNode" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let base = self.target_url.trim_end_matches('/');
                let result = json!({
                    "nodeId": node_id,
                    "inlineStyle": {
                        "cssProperties": [
                            { "name": "border-radius", "value": "8px", "important": false }
                        ]
                    },
                    "matchedCSSRules": [
                        {
                            "rule": {
                                "origin": "user-agent",
                                "selectorList": { "text": "section" },
                                "style": {
                                    "cssProperties": [
                                        { "name": "display", "value": "block", "important": false },
                                        { "name": "color", "value": "rgb(0, 0, 0)", "important": false }
                                    ]
                                }
                            }
                        },
                        {
                            "rule": {
                                "origin": "regular",
                                "sourceURL": format!("{base}/styles.css"),
                                "selectorList": { "text": ".card" },
                                "style": {
                                    "range": { "startLine": 0 },
                                    "cssProperties": [
                                        { "name": "display", "value": "flex", "important": false },
                                        { "name": "color", "value": "#888888", "important": false },
                                        { "name": "padding", "value": "8px", "important": false },
                                        { "name": "background-color", "value": "var(--dc-surface-card)", "important": false }
                                    ]
                                }
                            }
                        },
                        {
                            "rule": {
                                "origin": "regular",
                                "sourceURL": format!("{base}/styles.css"),
                                "selectorList": { "text": "#hero-card.card.active" },
                                "style": {
                                    "range": { "startLine": 6 },
                                    "cssProperties": [
                                        { "name": "color", "value": "var(--dc-text-primary)", "important": false },
                                        { "name": "padding", "value": "16px", "important": false }
                                    ]
                                }
                            }
                        }
                    ]
                });
                CdpResponse::ok(cmd.id, result)
            }
            "CSS.getComputedStyleForNode" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let result = json!({
                    "nodeId": node_id,
                    "computedStyle": [
                        { "name": "display", "value": "flex" },
                        { "name": "color", "value": "rgb(230, 237, 243)" },
                        { "name": "background-color", "value": "rgb(22, 27, 34)" },
                        { "name": "border-radius", "value": "8px" },
                        { "name": "width", "value": "640px" },
                        { "name": "height", "value": "240px" },
                        { "name": "padding-top", "value": "16px" },
                        { "name": "padding-right", "value": "16px" },
                        { "name": "padding-bottom", "value": "16px" },
                        { "name": "padding-left", "value": "16px" },
                        { "name": "border-top-width", "value": "1px" },
                        { "name": "border-right-width", "value": "1px" },
                        { "name": "border-bottom-width", "value": "1px" },
                        { "name": "border-left-width", "value": "1px" },
                        { "name": "margin-top", "value": "12px" },
                        { "name": "margin-right", "value": "0px" },
                        { "name": "margin-bottom", "value": "12px" },
                        { "name": "margin-left", "value": "0px" }
                    ]
                });
                CdpResponse::ok(cmd.id, result)
            }
            "DOM.getBoxModel" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let result = json!({
                    "nodeId": node_id,
                    "model": {
                        "content": [100.0, 100.0, 740.0, 100.0, 740.0, 340.0, 100.0, 340.0],
                        "padding": [84.0, 84.0, 756.0, 84.0, 756.0, 356.0, 84.0, 356.0],
                        "border":  [83.0, 83.0, 757.0, 83.0, 757.0, 357.0, 83.0, 357.0],
                        "margin":  [83.0, 71.0, 757.0, 71.0, 757.0, 369.0, 83.0, 369.0],
                        "width": 674,
                        "height": 274
                    }
                });
                CdpResponse::ok(cmd.id, result)
            }
            "Network.getResponseBody" => {
                let req_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if let Some(body) = self.response_bodies.get(req_id) {
                    CdpResponse::ok(
                        cmd.id,
                        json!({
                            "requestId": req_id,
                            "body": body,
                            "base64Encoded": false
                        }),
                    )
                } else {
                    CdpResponse::err(cmd.id, -32000, format!("No response body for {req_id}"))
                }
            }
            other => CdpResponse::err(cmd.id, -32601, format!("Method not found: {other}")),
        }
    }

    /// Populates a [`CdpSessionState`] with initial events, DOM document, CSS inspection, and response bodies.
    pub fn populate_session(&mut self, state: &mut CdpSessionState) -> DcResult<()> {
        let base = self.target_url.trim_end_matches('/');
        state.register_source_map_hint(
            format!("{base}/main.js"),
            SourceMapHint {
                original_file: "src/app/web-studio.ts".to_owned(),
                line_offset: 0,
            },
        );

        for event in self.initial_events() {
            state.ingest_event(&event)?;
        }

        let doc_cmd = CdpCommand::new(1, "DOM.getDocument", Some(json!({ "depth": -1 })));
        let doc_resp = self.handle_command(&doc_cmd);
        state.ingest_response("DOM.getDocument", &doc_resp, doc_cmd.params.as_ref())?;

        let matched_cmd = CdpCommand::new(
            2,
            "CSS.getMatchedStylesForNode",
            Some(json!({ "nodeId": 6 })),
        );
        let matched_resp = self.handle_command(&matched_cmd);
        state.ingest_response(
            "CSS.getMatchedStylesForNode",
            &matched_resp,
            matched_cmd.params.as_ref(),
        )?;

        let computed_cmd = CdpCommand::new(
            3,
            "CSS.getComputedStyleForNode",
            Some(json!({ "nodeId": 6 })),
        );
        let computed_resp = self.handle_command(&computed_cmd);
        state.ingest_response(
            "CSS.getComputedStyleForNode",
            &computed_resp,
            computed_cmd.params.as_ref(),
        )?;

        let box_cmd = CdpCommand::new(4, "DOM.getBoxModel", Some(json!({ "nodeId": 6 })));
        let box_resp = self.handle_command(&box_cmd);
        state.ingest_response("DOM.getBoxModel", &box_resp, box_cmd.params.as_ref())?;

        let req_ids: Vec<String> = self.response_bodies.keys().cloned().collect();
        for (idx, req_id) in req_ids.into_iter().enumerate() {
            let body_cmd = CdpCommand::new(
                10 + idx as u64,
                "Network.getResponseBody",
                Some(json!({ "requestId": req_id })),
            );
            let body_resp = self.handle_command(&body_cmd);
            state.ingest_response(
                "Network.getResponseBody",
                &body_resp,
                body_cmd.params.as_ref(),
            )?;
        }

        Ok(())
    }
}
