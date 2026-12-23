use super::{
    CdpSessionState, MockCdpServer, compute_css_specificity, export_network_entry_as_curl,
    export_network_entry_as_http,
};
use crate::models::{CdpCommand, CdpEvent, ConsoleEntryLevel, NetworkRequestEntry, NetworkTiming};
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn mock_cdp_server_populates_console_network_dom_and_css_with_overrides() {
    let mut server = MockCdpServer::new("http://127.0.0.1:1460");
    let mut session = CdpSessionState::new();
    server
        .populate_session(&mut session)
        .expect("populate mock session");

    // Console logs with source-map resolved frame hints
    assert_eq!(session.console_logs().len(), 3);
    let errors = session.filter_console_logs(Some(ConsoleEntryLevel::Error), "metrics");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].stack_trace.len(), 2);
    assert_eq!(
        errors[0].stack_trace[0].source_file.as_deref(),
        Some("src/app/web-studio.ts")
    );
    assert_eq!(errors[0].stack_trace[0].source_line, Some(88));

    // Network lifecycle & response bodies
    assert_eq!(session.network_requests().len(), 4);
    let post_req = session
        .network_request("req-api-4")
        .expect("POST request present");
    assert_eq!(post_req.method, "POST");
    assert_eq!(post_req.status, 201);
    assert_eq!(post_req.mime_type, "application/json");
    assert!(post_req.completed);
    assert_eq!(
        post_req.response_body.as_deref(),
        Some(r#"{"created":true,"id":42}"#)
    );
    assert!(post_req.duration_ms > 0.0);

    // DOM snapshot & selector search
    let doc = session.dom_document().expect("DOM document loaded");
    assert_eq!(doc.node_name, "#document");
    let card_nodes = session.search_dom_nodes("#hero-card");
    assert_eq!(card_nodes.len(), 1);
    assert_eq!(card_nodes[0].node_id, 6);
    assert_eq!(session.search_dom_nodes(".active").len(), 1);

    // CSS matched rules with overridden properties, computed styles & box model
    let css = session
        .css_inspection(6)
        .expect("CSS inspection for node 6");
    assert_eq!(css.selector_summary, "section#hero-card.card.active");
    assert_eq!(css.matched_rules.len(), 4);
    let hero_rule = css
        .matched_rules
        .iter()
        .find(|r| r.selector == "#hero-card.card.active")
        .expect("hero rule");
    let card_rule = css
        .matched_rules
        .iter()
        .find(|r| r.selector == ".card")
        .expect("card rule");

    let hero_color = hero_rule
        .properties
        .iter()
        .find(|p| p.name == "color")
        .expect("hero color");
    assert!(!hero_color.overridden);
    assert_eq!(
        hero_color.variable_ref.as_deref(),
        Some("--dc-text-primary")
    );

    let card_color = card_rule
        .properties
        .iter()
        .find(|p| p.name == "color")
        .expect("card color");
    assert!(
        card_color.overridden,
        ".card color must be overridden by #hero-card.card.active"
    );

    let card_padding = card_rule
        .properties
        .iter()
        .find(|p| p.name == "padding")
        .expect("card padding");
    assert!(card_padding.overridden, ".card padding must be overridden");

    assert!(!css.computed_styles.is_empty());
    assert_eq!(css.box_model.content_width, 640.0);
    assert_eq!(css.box_model.content_height, 240.0);
    assert_eq!(css.box_model.padding.top, 16.0);
    assert_eq!(css.box_model.border.left, 1.0);
    assert_eq!(css.box_model.margin.top, 12.0);
}

#[test]
fn resolves_real_source_map_v3_vlq_mappings() {
    let mut session = CdpSessionState::new();
    // Mapping line 0: gen_col=0 -> source 0, orig_line=4 (1-based 5), orig_col=2 (1-based 3)
    // VLQ for [0, 0, 4, 2] = A (0), A (0), I (4 -> 8 -> 'I'), E (2 -> 4 -> 'E') => "AAIE"
    let smap = r#"{
        "version": 3,
        "sourceRoot": "packages/ide-workbench",
        "sources": ["src/preview.ts"],
        "mappings": "AAIE"
    }"#;
    session
        .register_source_map_json("http://localhost:1460/bundle.js", smap)
        .expect("register source map");

    let raw_event = r#"{
        "method": "Runtime.consoleAPICalled",
        "params": {
            "type": "log",
            "args": [{"type": "string", "value": "rendered"}],
            "timestamp": 1700000000.5,
            "stackTrace": {
                "callFrames": [{
                    "functionName": "render",
                    "url": "http://localhost:1460/bundle.js",
                    "lineNumber": 0,
                    "columnNumber": 0
                }]
            }
        }
    }"#;
    session
        .ingest_event_json(raw_event)
        .expect("ingest console event");

    let frame = &session.console_logs()[0].stack_trace[0];
    assert_eq!(
        frame.source_file.as_deref(),
        Some("packages/ide-workbench/src/preview.ts")
    );
    assert_eq!(frame.source_line, Some(5));
    assert_eq!(frame.source_column, Some(3));
}

#[test]
fn exports_network_request_as_http_and_curl() {
    let mut headers = BTreeMap::new();
    headers.insert(":method".to_owned(), "POST".to_owned());
    headers.insert("Authorization".to_owned(), "Bearer tok-1".to_owned());
    headers.insert("Content-Type".to_owned(), "application/json".to_owned());

    let entry = NetworkRequestEntry {
        request_id: "req-1".to_owned(),
        method: "POST".to_owned(),
        url: "http://127.0.0.1:1460/api/items?tag=o'neil".to_owned(),
        status: 201,
        status_text: "Created".to_owned(),
        mime_type: "application/json".to_owned(),
        resource_type: "Fetch".to_owned(),
        size_bytes: 64,
        duration_ms: 14.5,
        request_headers: headers,
        response_headers: BTreeMap::new(),
        request_body: Some(r#"{"name":"O'Neil"}"#.to_owned()),
        response_body: Some(r#"{"id":1}"#.to_owned()),
        timing: NetworkTiming::default(),
        start_timestamp_ms: 100.0,
        completed: true,
    };

    let http_text = export_network_entry_as_http(&entry);
    assert!(http_text.starts_with("### POST http://127.0.0.1:1460/api/items?tag=o'neil\n"));
    assert!(http_text.contains("Authorization: Bearer tok-1\n"));
    assert!(http_text.contains("Content-Type: application/json\n"));
    assert!(!http_text.contains(":method"));
    assert!(http_text.ends_with("{\"name\":\"O'Neil\"}\n"));

    let curl = export_network_entry_as_curl(&entry);
    assert!(curl.contains("curl -X POST 'http://127.0.0.1:1460/api/items?tag=o'\\''neil'"));
    assert!(curl.contains("-H 'Authorization: Bearer tok-1'"));
    assert!(curl.contains("--data-raw '{\"name\":\"O'\\''Neil\"}'"));
    assert!(!curl.contains(":method"));
}

#[test]
fn computes_css_specificity_and_honors_important_overrides() {
    assert_eq!(compute_css_specificity("div"), [0, 0, 1]);
    assert_eq!(compute_css_specificity(".card.active:hover"), [0, 3, 0]);
    assert_eq!(
        compute_css_specificity("#app-root .card > h1::before"),
        [1, 1, 2]
    );

    let mut session = CdpSessionState::new();
    let raw_response = json!({
        "id": 7,
        "result": {
            "nodeId": 42,
            "matchedCSSRules": [
                {
                    "rule": {
                        "origin": "regular",
                        "selectorList": { "text": ".btn" },
                        "style": {
                            "cssProperties": [
                                { "name": "color", "value": "red", "important": true }
                            ]
                        }
                    }
                },
                {
                    "rule": {
                        "origin": "regular",
                        "selectorList": { "text": "#primary-btn" },
                        "style": {
                            "cssProperties": [
                                { "name": "color", "value": "blue", "important": false }
                            ]
                        }
                    }
                }
            ]
        }
    });
    session
        .ingest_response_json("CSS.getMatchedStylesForNode", &raw_response.to_string())
        .expect("ingest matched styles");

    let css = session.css_inspection(42).expect("inspection 42");
    let id_rule = css
        .matched_rules
        .iter()
        .find(|r| r.selector == "#primary-btn")
        .expect("id rule");
    let class_rule = css
        .matched_rules
        .iter()
        .find(|r| r.selector == ".btn")
        .expect("class rule");
    assert!(
        id_rule.properties[0].overridden,
        "non-important #id must be overridden by !important .btn"
    );
    assert!(!class_rule.properties[0].overridden);
}

#[test]
fn handles_exceptions_failed_requests_and_url_prefix_mappings() {
    let mut session = CdpSessionState::new();
    session.add_url_prefix_mapping("http://127.0.0.1:1460/", "apps/ide/src");

    session
        .ingest_event(&CdpEvent::new(
            "Runtime.exceptionThrown",
            Some(json!({
                "timestamp": 1700000005.0,
                "exceptionDetails": {
                    "text": "Uncaught",
                    "url": "http://127.0.0.1:1460/app/main.ts?t=99",
                    "lineNumber": 9,
                    "columnNumber": 3,
                    "exception": { "description": "ReferenceError: boom is not defined" }
                }
            })),
        ))
        .expect("ingest exceptionThrown");

    assert_eq!(session.console_logs().len(), 1);
    let entry = &session.console_logs()[0];
    assert_eq!(entry.level, ConsoleEntryLevel::Error);
    assert!(entry.text.contains("ReferenceError: boom is not defined"));
    assert_eq!(
        entry.stack_trace[0].source_file.as_deref(),
        Some("apps/ide/src/app/main.ts")
    );
    assert_eq!(entry.stack_trace[0].source_line, Some(10));

    session
        .ingest_event(&CdpEvent::new(
            "Network.requestWillBeSent",
            Some(json!({
                "requestId": "req-fail-1",
                "type": "XHR",
                "timestamp": 200.0,
                "request": { "method": "GET", "url": "http://127.0.0.1:1460/api/fail" }
            })),
        ))
        .expect("ingest request");
    session
        .ingest_event(&CdpEvent::new(
            "Network.loadingFailed",
            Some(json!({
                "requestId": "req-fail-1",
                "errorText": "net::ERR_CONNECTION_REFUSED"
            })),
        ))
        .expect("ingest loadingFailed");

    let failed = session
        .network_request("req-fail-1")
        .expect("failed request");
    assert!(failed.completed);
    assert_eq!(failed.status_text, "net::ERR_CONNECTION_REFUSED");
}

#[test]
fn rejects_invalid_json_and_unknown_mock_commands() {
    let mut session = CdpSessionState::new();
    assert!(session.ingest_event_json("{not json").is_err());
    assert!(
        session
            .ingest_response_json("DOM.getDocument", "{}")
            .is_err()
    );

    let mut server = MockCdpServer::default();
    let resp = server.handle_command(&CdpCommand::new(99, "Unknown.method", None));
    assert!(resp.error.is_some());
    assert!(
        session
            .ingest_response("Unknown.method", &resp, None)
            .is_err()
    );
}
