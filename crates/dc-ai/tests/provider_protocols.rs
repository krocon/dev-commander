//! Loopback HTTP/SSE protocol, model catalog, discovery, routing, caching, thinking,
//! and streaming tool-use integration tests for `crates/dc-ai` (Prompt 011).

use dc_ai::{
    AgentApprovalPolicy, AgentSessionEngine, AiChatRequest, AiHttpTransport, AiProviderKind,
    AiStreamChunk, AiUsageMetrics, AiWorkflow, ApiProviderConfig, CancellationHandle,
    ChatContentBlock, ChatMessage, ChatRole, ChatToolEventStatus, ContextBundle, ContextItem,
    ContextItemKind, HttpMethod, HttpProviderConfig, HttpProviderKind, InlineCompletionCoordinator,
    InlineCompletionMode, InlineCompletionRequest, LlmToolSpec, ModelApiMode, ModelCatalog,
    ModelDiscoveryCache, ModelThinkingMode, ResolvedAiRoute, ThinkingConfig, ThinkingEffort,
    embedded_model_catalog, estimate_cost_for_usage, estimate_cost_usd, http_provider_for_kind,
    run_live_agent_session, run_streaming_chat_with_read_tools,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
struct CapturedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

impl CapturedHttpRequest {
    fn json_body(&self) -> Value {
        serde_json::from_str(&self.body).expect("captured HTTP body should be valid JSON")
    }
}

#[derive(Debug, Clone)]
struct StubHttpResponse {
    status: u16,
    content_type: String,
    body: String,
}

impl StubHttpResponse {
    fn json(status: u16, payload: &Value) -> Self {
        Self {
            status,
            content_type: "application/json".to_string(),
            body: serde_json::to_string(payload).expect("serialize JSON stub response"),
        }
    }

    fn sse(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            content_type: "text/event-stream".to_string(),
            body: body.into(),
        }
    }
}

struct LoopbackServer {
    base_url: String,
    captured: Arc<Mutex<Vec<CapturedHttpRequest>>>,
    hits: Arc<AtomicUsize>,
    handle: tokio::task::JoinHandle<()>,
}

impl LoopbackServer {
    async fn spawn<F>(responder: F) -> Self
    where
        F: Fn(usize, &CapturedHttpRequest) -> StubHttpResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback listener");
        let addr = listener.local_addr().expect("listener addr");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let hits = Arc::new(AtomicUsize::new(0));
        let captured_bg = Arc::clone(&captured);
        let hits_bg = Arc::clone(&hits);
        let responder = Arc::new(responder);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let captured_conn = Arc::clone(&captured_bg);
                let hits_conn = Arc::clone(&hits_bg);
                let responder_conn = Arc::clone(&responder);
                tokio::spawn(async move {
                    if let Some(req) = read_http_request(&mut socket).await {
                        let idx = hits_conn.fetch_add(1, Ordering::SeqCst);
                        captured_conn.lock().await.push(req.clone());
                        let resp = responder_conn(idx, &req);
                        let status_text = match resp.status {
                            200 => "OK",
                            400 => "Bad Request",
                            404 => "Not Found",
                            _ => "Error",
                        };
                        let raw = format!(
                            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp.status,
                            status_text,
                            resp.content_type,
                            resp.body.len(),
                            resp.body
                        );
                        let _ = socket.write_all(raw.as_bytes()).await;
                        let _ = socket.shutdown().await;
                    }
                });
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{}", addr.port()),
            captured,
            hits,
            handle,
        }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    async fn captured(&self) -> Vec<CapturedHttpRequest> {
        self.captured.lock().await.clone()
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<CapturedHttpRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = socket.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut headers = HashMap::new();
    let mut content_length: usize = 0;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }

    let mut body_bytes = buf[header_end..].to_vec();
    while body_bytes.len() < content_length {
        let n = socket.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&tmp[..n]);
    }
    body_bytes.truncate(content_length);

    Some(CapturedHttpRequest {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
}

fn provider_config(
    id: &str,
    kind: AiProviderKind,
    model: &str,
    base_url: &str,
    env_var: Option<&str>,
) -> ApiProviderConfig {
    ApiProviderConfig {
        id: id.to_string(),
        kind,
        label: format!("{kind:?} Test"),
        model: model.to_string(),
        base_url: base_url.to_string(),
        api_key_env_var: env_var.map(ToOwned::to_owned),
        enabled: true,
    }
}

// ---------------------------------------------------------------------------
// 1. Versioned Model Catalog, Current Defaults & Exact Pricing (Zero Substring Guessing)
// ---------------------------------------------------------------------------

#[test]
fn catalog_json_parses_cleanly_current_defaults_and_no_substring_pricing() {
    let raw = include_str!("../data/model-catalog.json");
    let catalog = ModelCatalog::from_json_str(raw)
        .expect("crates/dc-ai/data/model-catalog.json must parse cleanly without fallback");
    assert_eq!(catalog.schema_version(), 1);
    assert!(!catalog.updated_at().is_empty());

    // Current Dec 2026 defaults verified against provider documentation.
    assert_eq!(
        catalog.default_model_for(AiProviderKind::Anthropic),
        "claude-sonnet-5-5"
    );
    assert_eq!(
        catalog.default_model_for(AiProviderKind::ClaudeCodeCli),
        "claude-sonnet-5-5"
    );
    assert_eq!(
        catalog.default_model_for(AiProviderKind::OpenAi),
        "gpt-6.2-sol"
    );
    assert_eq!(
        catalog.default_model_for(AiProviderKind::Gemini),
        "gemini-4-neon"
    );
    assert_eq!(
        catalog.default_model_for(AiProviderKind::LocalOpenAi),
        "qwen2.5-coder:14b"
    );

    // All four current Anthropic models exist with exact metadata.
    for id in [
        "claude-fable-5-2",
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
    ] {
        let entry = catalog
            .find_model(AiProviderKind::Anthropic, id)
            .unwrap_or_else(|| panic!("expected Anthropic catalog entry for {id}"));
        assert_eq!(entry.api_mode, ModelApiMode::AnthropicMessages);
        assert!(entry.pricing.is_some());
    }
    assert_eq!(
        catalog
            .find_model(AiProviderKind::Anthropic, "claude-opus-5-5")
            .expect("opus 5.5")
            .thinking_mode,
        ModelThinkingMode::AdaptiveRequired
    );
    assert_eq!(
        catalog
            .find_model(AiProviderKind::Anthropic, "claude-fable-5-2")
            .expect("fable 5.2")
            .thinking_mode,
        ModelThinkingMode::AdaptiveRequired
    );

    // Unknown model must report None ("Cost unknown") — even with deceptive substrings.
    let unknown_metrics = AiUsageMetrics {
        input_tokens: Some(10_000),
        output_tokens: Some(2_000),
        total_tokens: Some(12_000),
        ..AiUsageMetrics::default()
    };
    assert_eq!(
        estimate_cost_for_usage(
            Some(AiProviderKind::OpenAi),
            "custom-mini-flash-o4-mini-haiku-opus-sonnet",
            &unknown_metrics,
        ),
        None
    );
    assert_eq!(
        estimate_cost_usd("my-custom-sonnet-mini-flash", Some(10_000), Some(2_000)),
        None
    );

    // Exact Anthropic cost calculation including cache write ($2.50/M) + cache read ($0.10/M).
    let anthropic_usage = AiUsageMetrics {
        input_tokens: Some(1_000_000),
        output_tokens: Some(1_000_000),
        cache_creation_input_tokens: Some(1_000_000),
        cache_read_input_tokens: Some(1_000_000),
        ..AiUsageMetrics::default()
    };
    let ant_cost = estimate_cost_for_usage(
        Some(AiProviderKind::Anthropic),
        "claude-sonnet-5-5",
        &anthropic_usage,
    )
    .expect("known Anthropic model must compute exact cost");
    // $2.00 + $10.00 + $2.50 + $0.10 = $14.60
    assert!((ant_cost - 14.60).abs() < 1e-6, "got {ant_cost}");

    // Exact Gemini cost calculation: cached tokens subtracted from input, thinking tokens billed as output.
    let gemini_usage = AiUsageMetrics {
        input_tokens: Some(1_000_000),
        cache_read_input_tokens: Some(500_000),
        output_tokens: Some(500_000),
        thinking_tokens: Some(500_000),
        ..AiUsageMetrics::default()
    };
    let gem_cost =
        estimate_cost_for_usage(Some(AiProviderKind::Gemini), "gemini-4-neon", &gemini_usage)
            .expect("known Gemini model must compute exact cost");
    // Uncached input: 0.5M * $3 = $1.50; Cached read: 0.5M * $0.30 = $0.15; Output+thinking: 1.0M * $15 = $15.00 => $16.65
    assert!((gem_cost - 16.65).abs() < 1e-6, "got {gem_cost}");
}

// ---------------------------------------------------------------------------
// 2. Type-Safe Routing Regression: No Workflow Ever Produces HTTP Method "CLI"
// ---------------------------------------------------------------------------

#[tokio::test]
async fn routing_regression_no_workflow_ever_sends_cli_http_method() {
    let cli_caps = AiProviderKind::ClaudeCodeCli.capabilities();
    assert!(!cli_caps.supports_http_chat);
    assert!(!cli_caps.supports_tools);
    assert!(!cli_caps.supports_agent_loop);
    assert!(cli_caps.is_cli);

    for http_kind in [
        AiProviderKind::Anthropic,
        AiProviderKind::OpenAi,
        AiProviderKind::Gemini,
        AiProviderKind::LocalOpenAi,
    ] {
        let caps = http_kind.capabilities();
        assert!(caps.supports_http_chat);
        assert!(caps.supports_tools);
        assert!(caps.supports_agent_loop);
        assert!(!caps.is_cli);
    }

    // Type-level rejection: ClaudeCodeCli cannot convert into HttpProviderKind or HttpProviderConfig.
    assert!(HttpProviderKind::try_from(AiProviderKind::ClaudeCodeCli).is_err());

    let trap_server = LoopbackServer::spawn(|_, _| {
        StubHttpResponse::json(500, &json!({ "error": "CLI must never reach HTTP" }))
    })
    .await;

    let cli_cfg = provider_config(
        "claude-code-cli",
        AiProviderKind::ClaudeCodeCli,
        "claude-sonnet-5-5",
        &trap_server.base_url,
        None,
    );
    assert!(HttpProviderConfig::try_from(&cli_cfg).is_err());

    // Verify routing across EVERY AiWorkflow variant.
    let all_workflows = [
        AiWorkflow::Chat,
        AiWorkflow::InlineCode,
        AiWorkflow::InlineFim,
        AiWorkflow::AgentLoop,
        AiWorkflow::CodeReview,
        AiWorkflow::DocGeneration,
        AiWorkflow::TerminalSuggest,
        AiWorkflow::CodebaseQa,
    ];
    for wf in all_workflows {
        match wf {
            AiWorkflow::AgentLoop | AiWorkflow::InlineFim => {
                let err = ResolvedAiRoute::for_workflow(&cli_cfg, wf)
                    .expect_err("CLI must be rejected for HTTP-only workflows");
                assert!(!err.message.is_empty());
            }
            _ => {
                let route = ResolvedAiRoute::for_workflow(&cli_cfg, wf)
                    .expect("CLI text workflow should resolve to Cli route");
                assert!(
                    matches!(route, ResolvedAiRoute::Cli(_)),
                    "CLI provider must never resolve to ResolvedAiRoute::Http for {wf:?}"
                );
            }
        }
    }

    // Executing live Agent Loop with ClaudeCodeCli returns clear ACP (Prompt 013) error and makes ZERO HTTP calls.
    let tmp = TempDir::new().expect("tempdir");
    let engine = AgentSessionEngine::new(
        tmp.path().to_path_buf(),
        tmp.path().join(".history"),
        true,
        AgentApprovalPolicy::Allowlist,
    )
    .expect("create agent engine");
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let agent_err = run_live_agent_session(
        &engine,
        "Inspect repository",
        &cli_cfg,
        None,
        &transport,
        None,
        None,
        16_384,
        &cancel,
        None,
        |_| {},
    )
    .await
    .expect_err("AgentLoop must reject ClaudeCodeCli before any HTTP call");
    assert!(
        agent_err.message.contains("ACP") && agent_err.message.contains("013"),
        "expected ACP (Prompt 013) guidance, got: {}",
        agent_err.message
    );
    assert_eq!(trap_server.hits(), 0, "CLI provider must never hit HTTP");

    // Executing Cloud FIM InlineCompletion with ClaudeCodeCli also rejects cleanly with ZERO HTTP calls.
    let coordinator = InlineCompletionCoordinator::default();
    let fim_req = InlineCompletionRequest {
        request_id: "fim-cli-guard".to_string(),
        buffer_id: "buf-1".to_string(),
        file_path: "src/lib.rs".to_string(),
        language: "rust".to_string(),
        prefix: "fn add(a: i32, b: i32) -> i32 { ".to_string(),
        suffix: " }".to_string(),
        mode: InlineCompletionMode::CloudFim,
        multiline: false,
        max_candidates: 1,
        model: Some("claude-sonnet-5-5".to_string()),
        provider_id: Some("claude-code-cli".to_string()),
        base_url: Some(trap_server.base_url.clone()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let fim_err = coordinator
        .complete(&fim_req, Some((&cli_cfg, None)), &transport)
        .await
        .expect_err("CloudFim must reject ClaudeCodeCli before any HTTP call");
    assert!(fim_err.message.contains("CLI"));
    assert_eq!(trap_server.hits(), 0, "CLI provider must never hit HTTP");

    // Verify all HttpProviderKind request builders emit only valid HTTP methods (never "CLI").
    for http_kind in [
        HttpProviderKind::Anthropic,
        HttpProviderKind::OpenAi,
        HttpProviderKind::Gemini,
        HttpProviderKind::LocalOpenAi,
    ] {
        let cfg = provider_config(
            "http-test",
            http_kind.as_provider_kind(),
            embedded_model_catalog().default_model_for(http_kind.as_provider_kind()),
            &trap_server.base_url,
            Some("TEST_KEY"),
        );
        let http_cfg = HttpProviderConfig::try_from(&cfg).expect("valid HTTP config");
        let req = AiChatRequest {
            model: cfg.model.clone(),
            messages: vec![ChatMessage::text("m1", ChatRole::User, "hello", "")],
            ..AiChatRequest::default()
        };
        let built = http_provider_for_kind(http_kind)
            .build_request(&http_cfg, &req, Some("test-key"))
            .expect("build HTTP request");
        assert_eq!(built.method, HttpMethod::Post);
        assert_ne!(built.method.as_str(), "CLI");
    }
}

// ---------------------------------------------------------------------------
// 3. Model Discovery across All 4 Providers + TTL Cache + Offline Fallback
// ---------------------------------------------------------------------------

#[tokio::test]
async fn discovery_loopback_all_four_providers_ttl_cache_and_offline_fallback() {
    let server = LoopbackServer::spawn(|_, req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/models") if req.headers.contains_key("x-api-key") => {
            assert_eq!(
                req.headers.get("anthropic-version").map(String::as_str),
                Some("2023-06-01")
            );
            StubHttpResponse::json(
                200,
                &json!({
                    "data": [
                        { "id": "claude-sonnet-5-5", "display_name": "Claude Sonnet 5.5" },
                        { "id": "claude-future-6-preview", "display_name": "Claude Future 6 Preview" }
                    ]
                }),
            )
        }
        ("GET", "/v1/models") if req.headers.contains_key("authorization") => {
            StubHttpResponse::json(
                200,
                &json!({
                    "data": [
                        { "id": "gpt-6.2-sol" },
                        { "id": "text-embedding-3-large" },
                        { "id": "gpt-6.5-preview" }
                    ]
                }),
            )
        }
        ("GET", "/v1beta/models") => {
            assert_eq!(
                req.headers.get("x-goog-api-key").map(String::as_str),
                Some("gem-test-key")
            );
            StubHttpResponse::json(
                200,
                &json!({
                    "models": [
                        {
                            "name": "models/gemini-4-neon",
                            "displayName": "Gemini 4 Neon",
                            "inputTokenLimit": 1048576,
                            "outputTokenLimit": 65536,
                            "supportedGenerationMethods": ["generateContent", "streamGenerateContent"]
                        },
                        {
                            "name": "models/embedding-001",
                            "supportedGenerationMethods": ["embedContent"]
                        }
                    ]
                }),
            )
        }
        ("GET", "/api/tags") => StubHttpResponse::json(
            200,
            &json!({
                "models": [
                    { "name": "qwen2.5-coder:14b" },
                    { "name": "deepseek-r1:14b" }
                ]
            }),
        ),
        _ => StubHttpResponse::json(404, &json!({ "error": "not found" })),
    })
    .await;

    let transport = AiHttpTransport::default();
    let cache = ModelDiscoveryCache::new(Duration::from_secs(300));

    // Anthropic unauthenticated offline fallback must NOT be cached in TTL cache;
    // subsequent call with an API key (force_refresh=false) must immediately perform live discovery.
    let ant_cfg = provider_config(
        "anthropic-claude",
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &server.base_url,
        Some("ANTHROPIC_API_KEY"),
    );
    let ant_unauth = cache.discover(&ant_cfg, None, &transport, false).await;
    assert!(!ant_unauth.from_discovery);
    assert!(!ant_unauth.from_cache);
    assert_eq!(
        server.hits(),
        0,
        "unauthenticated discovery makes no HTTP hit"
    );

    // Second unauthenticated call also stays uncached (offline fallback never pinned for 10 min).
    let ant_unauth2 = cache.discover(&ant_cfg, None, &transport, false).await;
    assert!(!ant_unauth2.from_discovery);
    assert!(!ant_unauth2.from_cache);

    // Anthropic discovery + TTL cache verification once API key is provided.
    let ant1 = cache
        .discover(&ant_cfg, Some("ant-test-key"), &transport, false)
        .await;
    assert!(ant1.from_discovery);
    assert!(!ant1.from_cache);
    assert!(
        ant1.models
            .iter()
            .any(|m| m.id == "claude-sonnet-5-5" && m.pricing.is_some())
    );
    let novel = ant1
        .models
        .iter()
        .find(|m| m.id == "claude-future-6-preview")
        .expect("novel discovered model must be surfaced");
    assert!(novel.discovered);
    assert!(
        novel.pricing.is_none(),
        "novel discovered model must have pricing=None"
    );

    let hits_after_first = server.hits();
    let ant2 = cache
        .discover(&ant_cfg, Some("ant-test-key"), &transport, false)
        .await;
    assert!(ant2.from_cache, "second call within TTL must hit cache");
    assert_eq!(
        server.hits(),
        hits_after_first,
        "cached call must make zero HTTP hits"
    );

    let ant3 = cache
        .discover(&ant_cfg, Some("ant-test-key"), &transport, true)
        .await;
    assert!(!ant3.from_cache, "force_refresh=true must bypass cache");
    assert_eq!(server.hits(), hits_after_first + 1);

    // OpenAI discovery (filters out embedding model).
    let oai_cfg = provider_config(
        "openai-gpt",
        AiProviderKind::OpenAi,
        "gpt-6.2-sol",
        &server.base_url,
        Some("OPENAI_API_KEY"),
    );
    let oai = cache
        .discover(&oai_cfg, Some("oai-test-key"), &transport, false)
        .await;
    assert!(oai.from_discovery);
    assert!(oai.models.iter().any(|m| m.id == "gpt-6.2-sol"));
    assert!(oai.models.iter().any(|m| m.id == "gpt-6.5-preview"));
    assert!(!oai.models.iter().any(|m| m.id == "text-embedding-3-large"));

    // Gemini discovery (strips models/ prefix, filters embedContent-only models).
    let gem_cfg = provider_config(
        "google-gemini",
        AiProviderKind::Gemini,
        "gemini-4-neon",
        &server.base_url,
        Some("GEMINI_API_KEY"),
    );
    let gem = cache
        .discover(&gem_cfg, Some("gem-test-key"), &transport, false)
        .await;
    assert!(gem.from_discovery);
    assert!(gem.models.iter().any(|m| m.id == "gemini-4-neon"));
    assert!(!gem.models.iter().any(|m| m.id == "embedding-001"));

    // Ollama discovery via /api/tags.
    let local_cfg = provider_config(
        "local-ollama",
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
        None,
    );
    let local = cache.discover(&local_cfg, None, &transport, false).await;
    assert!(local.from_discovery);
    assert!(local.models.iter().any(|m| m.id == "deepseek-r1:14b"));

    // Local OpenAI-compatible server without /api/tags falls back to /v1/models.
    let vllm_server = LoopbackServer::spawn(|_, req| match req.path.as_str() {
        "/api/tags" => StubHttpResponse::json(404, &json!({ "error": "no ollama" })),
        "/v1/models" => {
            StubHttpResponse::json(200, &json!({ "data": [{ "id": "local-vllm-coder-32b" }] }))
        }
        _ => StubHttpResponse::json(404, &json!({})),
    })
    .await;
    let vllm_cfg = provider_config(
        "local-vllm",
        AiProviderKind::LocalOpenAi,
        "local-vllm-coder-32b",
        &vllm_server.base_url,
        None,
    );
    let vllm = cache.discover(&vllm_cfg, None, &transport, false).await;
    assert!(vllm.from_discovery);
    assert!(vllm.models.iter().any(|m| m.id == "local-vllm-coder-32b"));

    // Offline / unreachable provider falls back cleanly to embedded versioned JSON catalog.
    let closed_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let dead_port = closed_listener.local_addr().expect("addr").port();
    drop(closed_listener);
    let offline_cfg = provider_config(
        "anthropic-offline",
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &format!("http://127.0.0.1:{dead_port}"),
        Some("ANTHROPIC_API_KEY"),
    );
    let offline = cache
        .discover(&offline_cfg, Some("ant-test-key"), &transport, false)
        .await;
    assert!(!offline.from_discovery);
    assert!(!offline.from_cache);
    assert!(offline.warning.is_some());
    assert!(offline.models.iter().any(|m| m.id == "claude-sonnet-5-5"));

    // Offline fallback must NOT be stored in TTL cache either.
    let offline_again = cache
        .discover(&offline_cfg, Some("ant-test-key"), &transport, false)
        .await;
    assert!(!offline_again.from_discovery);
    assert!(!offline_again.from_cache);
}

// ---------------------------------------------------------------------------
// 4. Anthropic Loopback: Prompt Caching, Adaptive Thinking, Verbatim History & Streamed Tools
// ---------------------------------------------------------------------------

#[tokio::test]
async fn anthropic_loopback_caching_thinking_streamed_tools_and_verbatim_history() {
    let tmp = TempDir::new().expect("tempdir");
    fs::write(tmp.path().join("lib.rs"), "pub fn answer() -> u32 { 42 }\n").expect("write file");

    let server = LoopbackServer::spawn(|turn, _| {
        if turn == 0 {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":500,\"cache_creation_input_tokens\":1200,\"cache_read_input_tokens\":800}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Need to inspect \"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"lib.rs first.\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig_part1_\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig_part2\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"opaque_redacted_payload_xyz\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_01\",\"name\":\"read_file\",\"input\":{}}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"lib.rs\\\"}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":90}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        } else {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_2\",\"usage\":{\"input_tokens\":200,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":2000}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lib.rs returns 42.\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":30}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        }
    })
    .await;

    let engine = AgentSessionEngine::new(
        tmp.path().to_path_buf(),
        tmp.path().join(".history"),
        true,
        AgentApprovalPolicy::Allowlist,
    )
    .expect("create agent engine");
    let cfg = provider_config(
        "anthropic-claude",
        AiProviderKind::Anthropic,
        "claude-opus-5-5",
        &server.base_url,
        Some("ANTHROPIC_API_KEY"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let result = run_live_agent_session(
        &engine,
        "Read lib.rs and report the return value",
        &cfg,
        Some("ant-test-key"),
        &transport,
        None,
        None,
        64_000,
        &cancel,
        None,
        |_| {},
    )
    .await
    .expect("Anthropic multi-turn agent session must succeed");

    assert_eq!(result.assistant_summary, "lib.rs returns 42.");
    assert_eq!(
        result.usage.total_tokens,
        Some(4820),
        "Anthropic multi-turn total_tokens must be (500+1200+800+90) + (200+0+2000+30) = 4820"
    );
    assert_eq!(result.usage.cache_creation_input_tokens, Some(1200));
    assert_eq!(result.usage.cache_read_input_tokens, Some(2800));
    assert!(result.usage.cost_known);
    assert!(result.usage.estimated_cost_usd.unwrap_or(0.0) > 0.0);

    let captured = server.captured().await;
    assert_eq!(
        captured.len(),
        2,
        "expected 2 turns (tool_use + final text)"
    );

    // Inspect Turn 1 request shape.
    let turn1 = captured[0].json_body();
    assert_eq!(captured[0].path, "/v1/messages");
    assert_eq!(turn1["stream"], json!(true));
    assert_eq!(turn1["max_tokens"], json!(16384));
    assert_eq!(turn1["thinking"], json!({ "type": "adaptive" }));
    assert!(
        turn1.get("temperature").is_none(),
        "temperature must NEVER be sent when thinking is active / unsupported"
    );
    // System block carries ephemeral cache_control.
    let sys_blocks = turn1["system"].as_array().expect("system array");
    assert!(
        sys_blocks
            .iter()
            .any(|b| b["cache_control"] == json!({ "type": "ephemeral" })),
        "system prompt must carry cache_control ephemeral"
    );
    // Last tool definition carries ephemeral cache_control.
    let tools = turn1["tools"].as_array().expect("tools array");
    assert!(
        !tools.is_empty()
            && tools.last().unwrap()["cache_control"] == json!({ "type": "ephemeral" }),
        "last tool definition must carry cache_control ephemeral"
    );

    // Inspect Turn 2 request: assistant history MUST preserve thinking + signature + redacted_thinking verbatim!
    let turn2 = captured[1].json_body();
    let msgs = turn2["messages"].as_array().expect("turn2 messages");
    let assistant_msg = msgs
        .iter()
        .find(|m| m["role"] == json!("assistant"))
        .expect("assistant message in turn 2");
    let blocks = assistant_msg["content"]
        .as_array()
        .expect("assistant content blocks");
    assert_eq!(blocks[0]["type"], json!("thinking"));
    assert_eq!(
        blocks[0]["thinking"],
        json!("Need to inspect lib.rs first.")
    );
    assert_eq!(blocks[0]["signature"], json!("sig_part1_sig_part2"));
    assert_eq!(blocks[1]["type"], json!("redacted_thinking"));
    assert_eq!(blocks[1]["data"], json!("opaque_redacted_payload_xyz"));
    assert_eq!(blocks[2]["type"], json!("tool_use"));
    assert_eq!(blocks[2]["id"], json!("toolu_01"));
    assert_eq!(blocks[2]["name"], json!("read_file"));

    let tool_result_msg = msgs.last().expect("user tool_result message");
    assert_eq!(tool_result_msg["role"], json!("user"));
    let tr_blocks = tool_result_msg["content"]
        .as_array()
        .expect("tool_result content array");
    assert_eq!(tr_blocks[0]["type"], json!("tool_result"));
    assert_eq!(tr_blocks[0]["tool_use_id"], json!("toolu_01"));
    assert!(
        tr_blocks[0]["content"]
            .as_str()
            .unwrap_or("")
            .contains("pub fn answer() -> u32 { 42 }")
    );

    // Also verify claude-fable-5-2 NEVER sends thinking.type="disabled" or temperature even if caller sets enabled=false.
    let fable_cfg = HttpProviderConfig::try_from(&provider_config(
        "ant-fable",
        AiProviderKind::Anthropic,
        "claude-fable-5-2",
        &server.base_url,
        Some("ANTHROPIC_API_KEY"),
    ))
    .expect("http config");
    let fable_req = AiChatRequest {
        model: "claude-fable-5-2".to_string(),
        messages: vec![ChatMessage::text("u1", ChatRole::User, "Hello", "")],
        temperature: Some(0.7),
        thinking: Some(ThinkingConfig {
            enabled: false,
            effort: ThinkingEffort::Off,
            budget_tokens: None,
        }),
        ..AiChatRequest::default()
    };
    let built_fable = http_provider_for_kind(HttpProviderKind::Anthropic)
        .build_request(&fable_cfg, &fable_req, Some("ant-key"))
        .expect("build fable request");
    assert_eq!(built_fable.body["thinking"], json!({ "type": "adaptive" }));
    assert!(built_fable.body.get("temperature").is_none());
}

// ---------------------------------------------------------------------------
// 5. OpenAI Loopback: Responses API + Streamed Tools + Reasoning & GPT-4o Chat Completions
// ---------------------------------------------------------------------------

#[tokio::test]
async fn openai_responses_loopback_streamed_tools_reasoning_and_chat_completions_fallback() {
    let tmp = TempDir::new().expect("tempdir");
    fs::write(tmp.path().join("notes.txt"), "OPENAI_OK_99\n").expect("write notes");

    let server = LoopbackServer::spawn(|turn, _| {
        if turn == 0 {
            let sse = concat!(
                "event: response.output_item.added\n",
                "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\"}}\n\n",
                "event: response.reasoning_summary_text.delta\n",
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Checking notes.txt\"}\n\n",
                "event: response.output_item.added\n",
                "data: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call_abc\",\"name\":\"read_file\",\"arguments\":\"\"}}\n\n",
                "event: response.function_call_arguments.delta\n",
                "data: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\"{\\\"path\\\":\\\"notes\"}\n\n",
                "event: response.function_call_arguments.delta\n",
                "data: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\".txt\\\"}\"}\n\n",
                "event: response.output_item.done\n",
                "data: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call_abc\",\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"notes.txt\\\"}\"}}\n\n",
                "event: response.completed\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":400,\"output_tokens\":80,\"total_tokens\":480,\"input_tokens_details\":{\"cached_tokens\":200},\"output_tokens_details\":{\"reasoning_tokens\":50}}}}\n\n",
            );
            StubHttpResponse::sse(sse)
        } else {
            let sse = concat!(
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Found OPENAI_OK_99\"}\n\n",
                "event: response.completed\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":300,\"output_tokens\":20,\"total_tokens\":320,\"input_tokens_details\":{\"cached_tokens\":100},\"output_tokens_details\":{\"reasoning_tokens\":0}}}}\n\n",
            );
            StubHttpResponse::sse(sse)
        }
    })
    .await;

    let engine = AgentSessionEngine::new(
        tmp.path().to_path_buf(),
        tmp.path().join(".history"),
        true,
        AgentApprovalPolicy::Allowlist,
    )
    .expect("create agent engine");
    let cfg = provider_config(
        "openai-gpt",
        AiProviderKind::OpenAi,
        "gpt-6.2-sol",
        &server.base_url,
        Some("OPENAI_API_KEY"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let result = run_live_agent_session(
        &engine,
        "Inspect notes.txt",
        &cfg,
        Some("sk-test-openai"),
        &transport,
        None,
        None,
        64_000,
        &cancel,
        None,
        |_| {},
    )
    .await
    .expect("OpenAI Responses multi-turn agent session must succeed");

    assert_eq!(result.assistant_summary, "Found OPENAI_OK_99");
    assert_eq!(
        result.usage.total_tokens,
        Some(800),
        "OpenAI multi-turn total_tokens must be 480 + 320 = 800 (never double-counting cached_tokens)"
    );
    assert_eq!(result.usage.cache_read_input_tokens, Some(300));
    assert_eq!(result.usage.thinking_tokens, Some(50));
    assert!(result.usage.cost_known);

    let captured = server.captured().await;
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[0].path, "/v1/responses");
    let turn1 = captured[0].json_body();
    assert_eq!(turn1["max_output_tokens"], json!(16384));
    assert!(turn1.get("max_tokens").is_none());
    assert!(turn1.get("temperature").is_none());
    assert!(turn1["instructions"].is_string());
    assert!(turn1["input"].is_array());
    assert!(turn1["reasoning"]["effort"].is_string());
    // Flat tool shape for Responses API.
    let first_tool = &turn1["tools"][0];
    assert_eq!(first_tool["type"], json!("function"));
    assert!(first_tool["name"].is_string());
    assert!(first_tool["parameters"].is_object());

    // Turn 2 input includes function_call + function_call_output.
    let turn2 = captured[1].json_body();
    let input = turn2["input"].as_array().expect("turn2 input array");
    assert!(
        input
            .iter()
            .any(|item| item["type"] == json!("function_call")
                && item["call_id"] == json!("call_abc"))
    );
    assert!(input.iter().any(|item| {
        item["type"] == json!("function_call_output")
            && item["call_id"] == json!("call_abc")
            && item["output"]
                .as_str()
                .unwrap_or("")
                .contains("OPENAI_OK_99")
    }));

    // Verify gpt-4o uses Chat Completions with `max_completion_tokens` (NOT `max_tokens`).
    let gpt4o_cfg = HttpProviderConfig::try_from(&provider_config(
        "openai-4o",
        AiProviderKind::OpenAi,
        "gpt-4o",
        &server.base_url,
        Some("OPENAI_API_KEY"),
    ))
    .expect("http config");
    let gpt4o_req = AiChatRequest {
        model: "gpt-4o".to_string(),
        messages: vec![ChatMessage::text("u1", ChatRole::User, "Hello", "")],
        temperature: Some(0.3),
        ..AiChatRequest::default()
    };
    let built_4o = http_provider_for_kind(HttpProviderKind::OpenAi)
        .build_request(&gpt4o_cfg, &gpt4o_req, Some("sk-test"))
        .expect("build gpt-4o request");
    assert!(built_4o.url.ends_with("/v1/chat/completions"));
    assert_eq!(built_4o.body["max_completion_tokens"], json!(8192));
    assert!(built_4o.body.get("max_tokens").is_none());

    // Verify local Ollama streaming with reasoning_content + tool_calls works end-to-end.
    let ollama_server = LoopbackServer::spawn(|_, _| {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Thinking locally...\",\"tool_calls\":[{\"index\":0,\"id\":\"lc_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\".rs\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":15,\"total_tokens\":55}}\n\n",
            "data: [DONE]\n\n",
        );
        StubHttpResponse::sse(sse)
    })
    .await;
    let local_cfg = HttpProviderConfig::try_from(&provider_config(
        "local-ollama",
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &ollama_server.base_url,
        None,
    ))
    .expect("local http cfg");
    let local_req = AiChatRequest {
        model: "qwen2.5-coder:14b".to_string(),
        messages: vec![ChatMessage::text("u1", ChatRole::User, "Read a.rs", "")],
        stream: true,
        ..AiChatRequest::default()
    };
    let local_tools = vec![LlmToolSpec {
        name: "read_file".to_string(),
        description: "Read file".to_string(),
        input_schema: json!({ "type": "object", "properties": { "path": { "type": "string" } } }),
    }];
    let local_turn = transport
        .stream_chat_with_tools(
            &local_cfg,
            &local_req,
            &local_tools,
            None,
            None,
            &cancel,
            |_| {},
        )
        .await
        .expect("local streaming tool call must succeed");
    assert_eq!(local_turn.thinking_text, "Thinking locally...");
    assert_eq!(local_turn.tool_calls.len(), 1);
    assert_eq!(local_turn.tool_calls[0].name, "read_file");
    assert_eq!(
        local_turn.tool_calls[0].arguments,
        json!({ "path": "a.rs" })
    );
}

// ---------------------------------------------------------------------------
// 6. Gemini Loopback: thinkingConfig, thoughtSignature Preservation & Streamed Tools
// ---------------------------------------------------------------------------

#[tokio::test]
async fn gemini_loopback_thinking_thought_signature_and_streamed_tools() {
    let tmp = TempDir::new().expect("tempdir");
    fs::write(tmp.path().join("gem.txt"), "GEMINI_VAL_77\n").expect("write gem.txt");

    let server = LoopbackServer::spawn(|turn, _| {
        if turn == 0 {
            let sse = "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Checking gem.txt\",\"thought\":true,\"thoughtSignature\":\"gsig_thought_01\"},{\"functionCall\":{\"name\":\"read_file\",\"args\":{\"path\":\"gem.txt\"}},\"thoughtSignature\":\"gsig_fc_01\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":600,\"candidatesTokenCount\":40,\"thoughtsTokenCount\":120,\"cachedContentTokenCount\":300,\"totalTokenCount\":760}}\n\n";
            StubHttpResponse::sse(sse)
        } else {
            let sse = "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Value is GEMINI_VAL_77.\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":700,\"candidatesTokenCount\":25,\"thoughtsTokenCount\":10,\"cachedContentTokenCount\":400,\"totalTokenCount\":735}}\n\n";
            StubHttpResponse::sse(sse)
        }
    })
    .await;

    let engine = AgentSessionEngine::new(
        tmp.path().to_path_buf(),
        tmp.path().join(".history"),
        true,
        AgentApprovalPolicy::Allowlist,
    )
    .expect("create agent engine");
    let cfg = provider_config(
        "google-gemini",
        AiProviderKind::Gemini,
        "gemini-4-neon",
        &server.base_url,
        Some("GEMINI_API_KEY"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let result = run_live_agent_session(
        &engine,
        "Read gem.txt",
        &cfg,
        Some("gem-secret-key"),
        &transport,
        None,
        None,
        64_000,
        &cancel,
        None,
        |_| {},
    )
    .await
    .expect("Gemini multi-turn agent session must succeed");

    assert_eq!(result.assistant_summary, "Value is GEMINI_VAL_77.");
    assert_eq!(
        result.usage.total_tokens,
        Some(1495),
        "Gemini multi-turn total_tokens must be 760 + 735 = 1495 (including thinking_tokens, never double-counting cached)"
    );
    assert_eq!(result.usage.cache_read_input_tokens, Some(700));
    assert_eq!(result.usage.thinking_tokens, Some(130));
    assert!(result.usage.cost_known);

    let captured = server.captured().await;
    assert_eq!(captured.len(), 2);
    assert!(
        captured[0]
            .path
            .contains("/v1beta/models/gemini-4-neon:streamGenerateContent")
    );
    assert!(
        !captured[0].path.contains("gem-secret-key"),
        "Gemini API key must travel in x-goog-api-key header, never in URL"
    );
    assert_eq!(
        captured[0]
            .headers
            .get("x-goog-api-key")
            .map(String::as_str),
        Some("gem-secret-key")
    );

    let turn1 = captured[0].json_body();
    assert!(turn1["generationConfig"]["thinkingConfig"]["thinkingLevel"].is_string());
    assert_eq!(
        turn1["generationConfig"]["thinkingConfig"]["includeThoughts"],
        json!(true)
    );
    assert!(turn1["tools"][0]["functionDeclarations"].is_array());

    // Turn 2 MUST preserve thought + thoughtSignature + functionCall thoughtSignature + functionResponse verbatim!
    let turn2 = captured[1].json_body();
    let contents = turn2["contents"].as_array().expect("gemini contents");
    let model_msg = contents
        .iter()
        .find(|c| c["role"] == json!("model"))
        .expect("model turn in history");
    let parts = model_msg["parts"].as_array().expect("model parts");
    assert_eq!(parts[0]["thought"], json!(true));
    assert_eq!(parts[0]["text"], json!("Checking gem.txt"));
    assert_eq!(parts[0]["thoughtSignature"], json!("gsig_thought_01"));
    assert_eq!(parts[1]["functionCall"]["name"], json!("read_file"));
    assert_eq!(parts[1]["thoughtSignature"], json!("gsig_fc_01"));

    let last_user = contents.last().expect("functionResponse turn");
    let fr = &last_user["parts"][0]["functionResponse"];
    assert_eq!(fr["name"], json!("read_file"));
    assert!(
        fr["response"]["result"]
            .as_str()
            .unwrap_or("")
            .contains("GEMINI_VAL_77")
    );

    // Verify Gemini 2.5 Pro emits thinkingBudget + optional cachedContent pass-through.
    let g25_cfg = HttpProviderConfig::try_from(&provider_config(
        "gem-25",
        AiProviderKind::Gemini,
        "gemini-2.5-pro",
        &server.base_url,
        Some("GEMINI_API_KEY"),
    ))
    .expect("http cfg");
    let g25_req = AiChatRequest {
        model: "gemini-2.5-pro".to_string(),
        messages: vec![ChatMessage::text("u1", ChatRole::User, "Hello", "")],
        thinking: Some(ThinkingConfig {
            enabled: true,
            effort: ThinkingEffort::High,
            budget_tokens: Some(4096),
        }),
        gemini_cached_content: Some("cachedContents/demo-123".to_string()),
        ..AiChatRequest::default()
    };
    let built_g25 = http_provider_for_kind(HttpProviderKind::Gemini)
        .build_request(&g25_cfg, &g25_req, Some("gem-key"))
        .expect("build gemini 2.5 request");
    assert_eq!(
        built_g25.body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        json!(4096)
    );
    assert_eq!(
        built_g25.body["cachedContent"],
        json!("cachedContents/demo-123")
    );

    // Verify Gemini 3.8 Flash clamps ThinkingEffort::XHigh down to allowed "HIGH" (while gemini-4-neon allows "XHIGH").
    let g38_cfg = HttpProviderConfig::try_from(&provider_config(
        "gem-38",
        AiProviderKind::Gemini,
        "gemini-3.8-flash",
        &server.base_url,
        Some("GEMINI_API_KEY"),
    ))
    .expect("http cfg");
    let g38_req = AiChatRequest {
        model: "gemini-3.8-flash".to_string(),
        messages: vec![ChatMessage::text("u1", ChatRole::User, "Hello", "")],
        thinking: Some(ThinkingConfig {
            enabled: true,
            effort: ThinkingEffort::XHigh,
            budget_tokens: None,
        }),
        ..AiChatRequest::default()
    };
    let built_g38 = http_provider_for_kind(HttpProviderKind::Gemini)
        .build_request(&g38_cfg, &g38_req, Some("gem-key"))
        .expect("build gemini-3.8-flash request");
    assert_eq!(
        built_g38.body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        json!("HIGH")
    );
}

// ---------------------------------------------------------------------------
// 7. Chat Read-Only Workspace Tools, Custom System Prompt, Rules & Catalog max_tokens
// ---------------------------------------------------------------------------

#[tokio::test]
async fn chat_read_only_tools_custom_system_prompt_rules_and_catalog_max_tokens() {
    let tmp = TempDir::new().expect("tempdir");
    fs::write(
        tmp.path().join("AGENTS.md"),
        "# Workspace Rule: Use pure Rust\n",
    )
    .expect("AGENTS.md");
    fs::write(tmp.path().join(".dcaiignore"), "secret.env\n").expect(".dcaiignore");
    fs::write(
        tmp.path().join("secret.env"),
        "API_KEY=sk-ant-neverleak99999999\n",
    )
    .expect("secret");
    fs::create_dir_all(tmp.path().join("src")).expect("src dir");
    fs::write(
        tmp.path().join("src/alpha.rs"),
        "pub fn compute_alpha() -> i32 {\n    42\n}\n",
    )
    .expect("alpha.rs");

    let server = LoopbackServer::spawn(|turn, _| {
        if turn == 0 {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"c1\",\"usage\":{\"input_tokens\":300,\"cache_creation_input_tokens\":100,\"cache_read_input_tokens\":0}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t_read\",\"name\":\"read_file\",\"input\":{}}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"src/alpha.rs\\\"}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t_ignore\",\"name\":\"read_file\",\"input\":{}}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"secret.env\\\"}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t_write\",\"name\":\"propose_edit\",\"input\":{}}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"src/alpha.rs\\\"}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":60}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        } else {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"c2\",\"usage\":{\"input_tokens\":400,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":300}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"- compute_alpha returns 42.\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":20}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        }
    })
    .await;

    let cfg = provider_config(
        "anthropic-claude",
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &server.base_url,
        Some("ANTHROPIC_API_KEY"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let mut chunks: Vec<AiStreamChunk> = Vec::new();

    let res = run_streaming_chat_with_read_tools(
        &cfg,
        "claude-sonnet-5-5",
        Some("ant-test-key"),
        vec![ChatMessage::text(
            "u1",
            ChatRole::User,
            "What does compute_alpha return?",
            "2026-12-08T00:00:00Z",
        )],
        ContextBundle::new(vec![ContextItem::new(
            "open-1",
            ContextItemKind::OpenFile,
            "src/alpha.rs",
            Some("src/alpha.rs".to_string()),
            "// active file",
            true,
        )]),
        Some("Always answer with concise bullet points."),
        Some(ThinkingConfig {
            enabled: true,
            effort: ThinkingEffort::Low,
            budget_tokens: None,
        }),
        true,
        Some(tmp.path()),
        None,
        None,
        &transport,
        &cancel,
        |chunk| chunks.push(chunk),
    )
    .await
    .expect("streaming chat with read tools must succeed");

    assert_eq!(res.text, "- compute_alpha returns 42.");

    // Verify Turn 1 payload has custom system prompt, AGENTS.md rules, catalog max_tokens (16384 != 4096), and strictly 3 read-only tools.
    let captured = server.captured().await;
    assert_eq!(captured.len(), 2);
    let turn1 = captured[0].json_body();
    assert_eq!(turn1["max_tokens"], json!(16384));
    let sys_text: String = turn1["system"]
        .as_array()
        .expect("system blocks")
        .iter()
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(sys_text.contains("Always answer with concise bullet points."));
    assert!(sys_text.contains("Workspace Rule: Use pure Rust"));

    let tool_names: Vec<&str> = turn1["tools"]
        .as_array()
        .expect("chat tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        tool_names,
        vec![
            "read_file",
            "codebase_search",
            "search_workspace",
            "list_symbols"
        ]
    );

    // Verify Turn 2 tool results enforce .dcaiignore and read-only boundary.
    let turn2 = captured[1].json_body();
    let tr_blocks = turn2["messages"]
        .as_array()
        .expect("messages")
        .last()
        .expect("last user msg")["content"]
        .as_array()
        .expect("tool_result blocks");
    assert!(
        tr_blocks[0]["content"]
            .as_str()
            .unwrap_or("")
            .contains("compute_alpha")
    );
    assert_eq!(tr_blocks[1]["is_error"], json!(true));
    assert!(
        !tr_blocks[1]["content"]
            .as_str()
            .unwrap_or("")
            .contains("neverleak")
    );
    assert_eq!(tr_blocks[2]["is_error"], json!(true));
    assert!(
        tr_blocks[2]["content"]
            .as_str()
            .unwrap_or("")
            .contains("read-only")
    );

    // Verify live ChatToolEvents streamed to caller.
    let tool_events: Vec<_> = chunks
        .iter()
        .filter_map(|c| c.tool_execution_event.as_ref())
        .collect();
    assert!(tool_events.iter().any(|e| {
        e.call_id == "t_read"
            && e.tool_name == "read_file"
            && e.status == ChatToolEventStatus::Completed
    }));
    assert!(
        tool_events
            .iter()
            .any(|e| { e.call_id == "t_write" && e.status == ChatToolEventStatus::Error })
    );

    // Verify ChatContentBlock round-trip retains non-empty structure.
    let msg_with_blocks = ChatMessage {
        id: "a1".to_string(),
        role: ChatRole::Assistant,
        content: res.text.clone(),
        timestamp: String::new(),
        blocks: vec![ChatContentBlock::Text {
            text: res.text.clone(),
        }],
    };
    assert_eq!(msg_with_blocks.blocks.len(), 1);
}

#[tokio::test]
async fn chat_read_tools_round_separator_precedes_second_round_deltas() {
    let tmp = TempDir::new().expect("tempdir");
    fs::create_dir_all(tmp.path().join("src")).expect("src dir");
    fs::write(
        tmp.path().join("src/beta.rs"),
        "pub fn beta() -> i32 { 7 }\n",
    )
    .expect("beta.rs");

    let server = LoopbackServer::spawn(|turn, _| {
        if turn == 0 {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"r1\",\"usage\":{\"input_tokens\":100}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Runde1\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t_beta\",\"name\":\"read_file\",\"input\":{}}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"src/beta.rs\\\"}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":20}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        } else {
            let sse = concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"id\":\"r2\",\"usage\":{\"input_tokens\":120}}}\n\n",
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Runde2\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_delta\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":15}}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n",
            );
            StubHttpResponse::sse(sse)
        }
    })
    .await;

    let cfg = provider_config(
        "anthropic-claude",
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &server.base_url,
        Some("ANTHROPIC_API_KEY"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let mut streamed_text = String::new();

    let res = run_streaming_chat_with_read_tools(
        &cfg,
        "claude-sonnet-5-5",
        Some("ant-test-key"),
        vec![ChatMessage::text(
            "u1",
            ChatRole::User,
            "Inspect beta.rs",
            "",
        )],
        ContextBundle::default(),
        None,
        None,
        true,
        Some(tmp.path()),
        None,
        None,
        &transport,
        &cancel,
        |chunk| {
            streamed_text.push_str(&chunk.delta_text);
        },
    )
    .await
    .expect("two-round chat with text + tool_use must succeed");

    assert_eq!(res.text, "Runde1\n\nRunde2");
    assert_eq!(
        res.usage.total_tokens,
        Some(255),
        "Anthropic two-round chat total_tokens must be (100+20) + (120+15) = 255"
    );
    assert_eq!(
        streamed_text, "Runde1\n\nRunde2",
        "streamed delta_text chunks must emit round separator BEFORE round 2 text, matching res.text"
    );
}

// ---------------------------------------------------------------------------
// 8. Optional Env-Gated Live API Smoke Test (Never Runs in CI without Secret)
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "Requires DC_AI_LIVE_SMOKE=1 and provider API key env var (ANTHROPIC_API_KEY / OPENAI_API_KEY / GEMINI_API_KEY)"]
async fn live_api_smoke_test_optional() {
    if std::env::var("DC_AI_LIVE_SMOKE").as_deref() != Ok("1") {
        return;
    }
    let transport = AiHttpTransport::default();
    let cache = ModelDiscoveryCache::default();

    if let Ok(key) = std::env::var("ANTHROPIC_API_KEY")
        && !key.trim().is_empty()
    {
        let cfg = provider_config(
            "anthropic-live",
            AiProviderKind::Anthropic,
            embedded_model_catalog().default_model_for(AiProviderKind::Anthropic),
            "https://api.anthropic.com",
            Some("ANTHROPIC_API_KEY"),
        );
        let res = cache.discover(&cfg, Some(&key), &transport, true).await;
        assert!(
            res.from_discovery,
            "Anthropic live discovery failed: {:?}",
            res.warning
        );
        assert!(!res.models.is_empty());
    }

    if let Ok(key) = std::env::var("OPENAI_API_KEY")
        && !key.trim().is_empty()
    {
        let cfg = provider_config(
            "openai-live",
            AiProviderKind::OpenAi,
            embedded_model_catalog().default_model_for(AiProviderKind::OpenAi),
            "https://api.openai.com",
            Some("OPENAI_API_KEY"),
        );
        let res = cache.discover(&cfg, Some(&key), &transport, true).await;
        assert!(
            res.from_discovery,
            "OpenAI live discovery failed: {:?}",
            res.warning
        );
        assert!(!res.models.is_empty());
    }

    if let Ok(key) = std::env::var("GEMINI_API_KEY")
        && !key.trim().is_empty()
    {
        let cfg = provider_config(
            "gemini-live",
            AiProviderKind::Gemini,
            embedded_model_catalog().default_model_for(AiProviderKind::Gemini),
            "https://generativelanguage.googleapis.com",
            Some("GEMINI_API_KEY"),
        );
        let res = cache.discover(&cfg, Some(&key), &transport, true).await;
        assert!(
            res.from_discovery,
            "Gemini live discovery failed: {:?}",
            res.warning
        );
        assert!(!res.models.is_empty());
    }
}
