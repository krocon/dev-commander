//! Targeted regression integration tests for Prompt 016 audit fixes (Blockers #1-#4):
//! 1. Chat replaces legacy `ProjectRules` items and injects root + `.cursor/rules/*` + user rules.
//! 2. `codebase_search` inside Agent & Chat forwards `EmbeddingConfig` and returns real `hybrid` vector scores.
//! 3. Multimodal `@image` (`image_base64` + `mime_type`) serializes cleanly into Anthropic, OpenAI (Responses + Chat), Gemini & Ollama requests.
//! 4. `propose_memory` tool emits `AgentEvent::MemoryProposed` without writing to `.dc/memory/` until explicit user confirmation.

use dc_ai::providers::{
    AiChatRequest, AnthropicProvider, GeminiProvider, HttpAiProvider, LocalOpenAiProvider,
    OpenAiProvider,
};
use dc_ai::{
    AgentApprovalPolicy, AgentEvent, AgentLoopV2Context, AgentLoopV2Request, AgentSessionEngine,
    AiHttpTransport, AiProviderKind, AiTransportConfig, AiWorkflow, ApiProviderConfig,
    CancellationHandle, ChatMessage, ChatRole, ContextBundle, ContextItem, ContextItemKind,
    HttpProviderConfig, SaveProjectMemoryRequest, UserRuleEntry, run_agent_loop_v2,
    run_streaming_chat_with_context_options, save_project_memory,
};
use dc_index::{EmbeddingConfig, EmbeddingProviderKind, WorkspaceIndexStore};
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut expected_total: Option<usize> = None;
    while let Ok(n) = stream.read(&mut tmp).await {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if expected_total.is_none()
            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
        {
            let header_str = String::from_utf8_lossy(&buf[..pos]);
            let cl = header_str
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.eq_ignore_ascii_case("content-length") {
                        v.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            expected_total = Some(pos + 4 + cl);
        }
        if let Some(total) = expected_total
            && buf.len() >= total
        {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn extract_http_body(raw_req: &str) -> &str {
    raw_req.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("")
}

#[test]
fn multimodal_image_attachment_serializes_for_all_four_providers() {
    let fake_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let mut bundle = ContextBundle::default();
    bundle.add_item(ContextItem {
        id: "img-1".to_string(),
        kind: ContextItemKind::Image,
        label: "@image:mockup.png".to_string(),
        path: Some("docs/mockup.png".to_string()),
        content: "Attached image docs/mockup.png (image/png, 68 bytes)".to_string(),
        byte_len: 68,
        token_estimate: 256,
        truncated: false,
        original_bytes: None,
        truncation_notice: None,
        redacted_secrets: 0,
        mime_type: Some("image/png".to_string()),
        image_base64: Some(fake_b64.to_string()),
        included: true,
    });

    let base_req = AiChatRequest {
        model: String::new(),
        system_prompt: Some("You are helpful.".to_string()),
        messages: vec![ChatMessage {
            id: "u1".to_string(),
            role: ChatRole::User,
            content: "Describe this UI screenshot.".to_string(),
            timestamp: "2026-12-09T00:00:00Z".to_string(),
            blocks: Vec::new(),
        }],
        context: bundle,
        stream: false,
        ..AiChatRequest::default()
    };

    // 1. Anthropic
    let anth_cfg = HttpProviderConfig::try_from_for_workflow(
        &ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic".to_string(),
            model: "claude-sonnet-4-6".to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        AiWorkflow::Chat,
    )
    .expect("anthropic http cfg");
    let anth_http = AnthropicProvider
        .build_request(&anth_cfg, &base_req, Some("sk-ant-test"))
        .expect("anthropic req");
    let anth_content = anth_http.body["messages"][0]["content"]
        .as_array()
        .expect("anthropic content array");
    assert!(anth_content.iter().any(|blk| {
        blk["type"] == "image"
            && blk["source"]["type"] == "base64"
            && blk["source"]["media_type"] == "image/png"
            && blk["source"]["data"] == fake_b64
    }));

    // 2a. OpenAI Responses API (gpt-5.4 uses Responses API)
    let oai_resp_cfg = HttpProviderConfig::try_from_for_workflow(
        &ApiProviderConfig {
            id: "openai".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI".to_string(),
            model: "gpt-5.4".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        AiWorkflow::Chat,
    )
    .expect("openai responses http cfg");
    let oai_resp_http = OpenAiProvider
        .build_request(&oai_resp_cfg, &base_req, Some("sk-openai-test"))
        .expect("openai responses req");
    assert!(oai_resp_http.url.ends_with("/responses"));
    let expected_data_url = format!("data:image/png;base64,{fake_b64}");
    let oai_input = oai_resp_http.body["input"][0]["content"]
        .as_array()
        .expect("openai responses input content array");
    assert!(
        oai_input
            .iter()
            .any(|blk| { blk["type"] == "input_image" && blk["image_url"] == expected_data_url })
    );

    // 2b. OpenAI Chat Completions (gpt-4o uses Chat Completions)
    let oai_chat_cfg = HttpProviderConfig::try_from_for_workflow(
        &ApiProviderConfig {
            id: "openai".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI".to_string(),
            model: "gpt-4o".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        AiWorkflow::Chat,
    )
    .expect("openai chat http cfg");
    let oai_chat_http = OpenAiProvider
        .build_request(&oai_chat_cfg, &base_req, Some("sk-openai-test"))
        .expect("openai chat req");
    assert!(oai_chat_http.url.ends_with("/chat/completions"));
    let oai_chat_user = oai_chat_http.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "user")
        .expect("user msg");
    assert!(
        oai_chat_user["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blk| {
                blk["type"] == "image_url" && blk["image_url"]["url"] == expected_data_url
            })
    );

    // 3. Gemini
    let gem_cfg = HttpProviderConfig::try_from_for_workflow(
        &ApiProviderConfig {
            id: "google-gemini".to_string(),
            kind: AiProviderKind::Gemini,
            label: "Gemini".to_string(),
            model: "gemini-2.5-pro".to_string(),
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        AiWorkflow::Chat,
    )
    .expect("gemini http cfg");
    let gem_http = GeminiProvider
        .build_request(&gem_cfg, &base_req, Some("gem-key-test"))
        .expect("gemini req");
    let gem_parts = gem_http.body["contents"][0]["parts"]
        .as_array()
        .expect("gemini parts");
    assert!(gem_parts.iter().any(|p| {
        p["inlineData"]["mimeType"] == "image/png" && p["inlineData"]["data"] == fake_b64
    }));

    // 4. Local / Ollama (includes BOTH OpenAI-compat image_url AND Ollama `images: [b64]`)
    let ollama_cfg = HttpProviderConfig::try_from_for_workflow(
        &ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Ollama".to_string(),
            model: "llava:latest".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        AiWorkflow::Chat,
    )
    .expect("ollama http cfg");
    let ollama_http = LocalOpenAiProvider
        .build_request(&ollama_cfg, &base_req, None)
        .expect("ollama req");
    let ollama_user = ollama_http.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "user")
        .expect("ollama user msg");
    assert!(
        ollama_user["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blk| {
                blk["type"] == "image_url" && blk["image_url"]["url"] == expected_data_url
            })
    );
    assert_eq!(ollama_user["images"][0], fake_b64);
}

#[tokio::test]
async fn chat_replaces_legacy_project_rules_and_injects_root_cursor_and_user_rules() {
    let ws = TempDir::new().expect("ws");
    fs::write(ws.path().join("AGENTS.md"), "ROOT_AGENTS_RULE_MARKER").expect("agents");
    fs::create_dir_all(ws.path().join(".cursor/rules")).expect("mkdir cursor");
    fs::write(
        ws.path().join(".cursor/rules/ts.mdc"),
        "---\nglobs:\n  - \"**/*.ts\"\n---\nCURSOR_TS_RULE_MARKER\n",
    )
    .expect("cursor rule");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(ws.path().join("src/app.ts"), "export const x = 1;").expect("app.ts");

    let captured_body = Arc::new(Mutex::new(String::new()));
    let captured_clone = Arc::clone(&captured_body);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let raw = read_http_request(&mut stream).await;
            *captured_clone.lock().unwrap() = extract_http_body(&raw).to_string();
            let sse = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"OK\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    // Simulate a legacy stale ProjectRules item already inside ContextBundle!
    let mut ctx = ContextBundle::default();
    ctx.add_item(ContextItem::new(
        "legacy-rules",
        ContextItemKind::ProjectRules,
        "AGENTS.md",
        Some("AGENTS.md".to_string()),
        "STALE_LEGACY_ONLY_RULES",
        true,
    ));
    ctx.add_item(ContextItem::new(
        "file-1",
        ContextItemKind::OpenFile,
        "@file:app.ts",
        Some("src/app.ts".to_string()),
        "export const x = 1;",
        true,
    ));

    let user_rules = vec![UserRuleEntry {
        id: "u1".to_string(),
        title: "Global User Rule".to_string(),
        content: "USER_GLOBAL_RULE_MARKER".to_string(),
        globs: Vec::new(),
        enabled: true,
    }];

    let provider = ApiProviderConfig {
        id: "anthropic-claude".to_string(),
        kind: AiProviderKind::Anthropic,
        label: "Anthropic Mock".to_string(),
        model: "claude-sonnet-4-6".to_string(),
        base_url: format!("http://{addr}"),
        api_key_env_var: None,
        enabled: true,
    };

    let transport = AiHttpTransport::new(AiTransportConfig::default()).expect("transport");
    let cancel = CancellationHandle::new();
    let _res = run_streaming_chat_with_context_options(
        &provider,
        "claude-sonnet-4-6",
        Some("sk-ant-test"),
        vec![ChatMessage {
            id: "u1".to_string(),
            role: ChatRole::User,
            content: "Review src/app.ts".to_string(),
            timestamp: "2026-12-09T00:00:00Z".to_string(),
            blocks: Vec::new(),
        }],
        ctx,
        None,
        None,
        false,
        Some(ws.path()),
        None,
        None,
        &user_rules,
        None,
        None,
        &transport,
        &cancel,
        |_| {},
    )
    .await
    .expect("chat stream");
    let _ = server.await;

    let sent = captured_body.lock().unwrap().clone();
    assert!(
        sent.contains("ROOT_AGENTS_RULE_MARKER"),
        "must include root AGENTS.md: {sent}"
    );
    assert!(
        sent.contains("CURSOR_TS_RULE_MARKER"),
        "must include .cursor/rules/ts.mdc: {sent}"
    );
    assert!(
        sent.contains("USER_GLOBAL_RULE_MARKER"),
        "must include user-wide rule: {sent}"
    );
    assert!(
        !sent.contains("STALE_LEGACY_ONLY_RULES"),
        "stale legacy ProjectRules item must be replaced"
    );
}

#[tokio::test]
async fn agent_codebase_search_uses_live_embeddings_and_propose_memory_never_writes_to_disk() {
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir");
    fs::write(
        ws.path().join("src/auth.ts"),
        "export function verifyJwtSignature(token: string): boolean { return token.startsWith('eyJ'); }\n",
    )
    .expect("write auth.ts");

    let db_dir = TempDir::new().expect("db");
    let db_path = db_dir.path().join("index.sqlite3");

    // Local loopback mock Ollama embed server returning deterministic semantic vectors
    let embed_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind embed");
    let embed_addr = embed_listener.local_addr().expect("embed addr");
    let embed_server = tokio::spawn(async move {
        for _ in 0..8 {
            let Ok((mut stream, _)) = embed_listener.accept().await else {
                break;
            };
            let raw = read_http_request(&mut stream).await;
            let body: Value = serde_json::from_str(extract_http_body(&raw)).unwrap_or(json!({}));
            let inputs = body
                .get("input")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let embeddings: Vec<Vec<f32>> = inputs
                .iter()
                .map(|v| {
                    let s = v.as_str().unwrap_or("").to_ascii_lowercase();
                    if s.contains("jwt") || s.contains("token") || s.contains("credential") {
                        vec![0.95, 0.05, 0.0, 0.0]
                    } else {
                        vec![0.1, 0.9, 0.0, 0.0]
                    }
                })
                .collect();
            let resp_body = json!({ "embeddings": embeddings }).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    let embed_cfg = EmbeddingConfig {
        provider: EmbeddingProviderKind::Ollama,
        endpoint: format!("http://{embed_addr}"),
        model: "mock-embed".to_string(),
        cloud_embeddings_consent: false,
        batch_size: 16,
    };

    // Index workspace & embed chunks against mock Ollama
    {
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open db");
        store.index_workspace(ws.path(), None).expect("index");
    }
    let (embedded_cnt, _skipped) =
        dc_index::embed_pending_chunks_async(&db_path, &embed_cfg, None, Some(64))
            .await
            .expect("embed chunks");
    assert!(embedded_cnt >= 1);

    // Local loopback mock Anthropic server:
    // Turn 1 -> invokes `codebase_search` + `propose_memory`
    // Turn 2 -> captures tool_results and responds "Done"
    let tool_results_seen = Arc::new(Mutex::new(String::new()));
    let tool_results_clone = Arc::clone(&tool_results_seen);
    let llm_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind llm");
    let llm_addr = llm_listener.local_addr().expect("llm addr");
    let llm_server = tokio::spawn(async move {
        // Turn 1
        if let Ok((mut stream, _)) = llm_listener.accept().await {
            let _ = read_http_request(&mut stream).await;
            let sse = concat!(
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":100}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_search\",\"name\":\"codebase_search\",\"input\":{}}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"credential check\\\"}\"}}\n\n",
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_mem\",\"name\":\"propose_memory\",\"input\":{}}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"title\\\":\\\"Auth Rule\\\",\\\"content\\\":\\\"Always verify JWT signatures.\\\",\\\"tags\\\":[\\\"security\\\"],\\\"reason\\\":\\\"Found in src/auth.ts\\\"}\"}}\n\n",
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":30}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
        // Turn 2
        if let Ok((mut stream, _)) = llm_listener.accept().await {
            let raw = read_http_request(&mut stream).await;
            *tool_results_clone.lock().unwrap() = extract_http_body(&raw).to_string();
            let sse = concat!(
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m2\",\"usage\":{\"input_tokens\":120}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Inspected and proposed memory.\"}}\n\n",
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":10}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                sse.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });

    let engine = AgentSessionEngine::new(
        ws.path().to_path_buf(),
        db_dir.path().to_path_buf(),
        true,
        AgentApprovalPolicy::default(),
    )
    .expect("engine");
    let provider = ApiProviderConfig {
        id: "anthropic-claude".to_string(),
        kind: AiProviderKind::Anthropic,
        label: "Anthropic Mock".to_string(),
        model: "claude-sonnet-4-6".to_string(),
        base_url: format!("http://{llm_addr}"),
        api_key_env_var: None,
        enabled: true,
    };
    let mut req = AgentLoopV2Request::new("sess-audit", "Search credential check and suggest rule");
    req.embed_config = Some(embed_cfg);

    let transport = AiHttpTransport::new(AiTransportConfig::default()).expect("transport");
    let cancel = CancellationHandle::new();
    let mut events = Vec::new();
    let ctx = AgentLoopV2Context {
        engine: &engine,
        provider_config: &provider,
        api_key: Some("sk-ant-test"),
        transport: &transport,
        mcp_manager: None,
        index_db_path: Some(&db_path),
        tool_host: None,
        session_store: None,
        cancel: &cancel,
        tool_approver: None,
        plan_approver: None,
        budget_approver: None,
    };

    let _result = run_agent_loop_v2(req, ctx, |ev| events.push(ev))
        .await
        .expect("agent loop v2");
    let _ = llm_server.await;
    embed_server.abort();

    // Verify 1: codebase_search ran in REAL hybrid mode with vector cosine score (`vec=`)!
    let turn2_body = tool_results_seen.lock().unwrap().clone();
    assert!(
        turn2_body.contains("mode=hybrid"),
        "expected real hybrid mode in codebase_search output, got: {turn2_body}"
    );
    assert!(
        turn2_body.contains("vec="),
        "expected real vector similarity score in codebase_search output, got: {turn2_body}"
    );
    assert!(turn2_body.contains("verifyJwtSignature"));

    // Verify 2: propose_memory emitted AgentEvent::MemoryProposed AND NEVER wrote to disk!
    let proposed = events.iter().find_map(|ev| match ev {
        AgentEvent::MemoryProposed { proposal } => Some(proposal.clone()),
        _ => None,
    });
    let proposal = proposed.expect("AgentEvent::MemoryProposed must be emitted");
    assert_eq!(proposal.suggested_slug, "auth-rule");
    assert_eq!(proposal.title, "Auth Rule");
    assert!(
        !ws.path().join(".dc/memory/auth-rule.md").exists(),
        "propose_memory MUST NOT write to disk before explicit user confirmation!"
    );

    // Verify 3: After explicit user confirmation (`save_project_memory`), file exists on disk!
    let saved = save_project_memory(
        ws.path(),
        &SaveProjectMemoryRequest {
            slug: Some(proposal.suggested_slug),
            title: proposal.title,
            content: proposal.content,
            tags: proposal.tags,
            source: "agent-confirmed".to_string(),
        },
    )
    .expect("user confirm save");
    assert!(ws.path().join(&saved.rel_path).is_file());
}
