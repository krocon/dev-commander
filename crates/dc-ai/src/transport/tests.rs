use super::*;
use crate::models::{
    AiProviderKind, ApiProviderConfig, ChatRole, ContextItem, ContextItemKind, HttpProviderConfig,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut content_len: Option<usize> = None;
    let mut header_end: Option<usize> = None;

    loop {
        let n = socket.read(&mut tmp).await.expect("read socket");
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none()
            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let headers_str = String::from_utf8_lossy(&buf[..pos]);
            for line in headers_str.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse::<usize>().ok();
                }
            }
        }
        if let Some(h_end) = header_end {
            let target = h_end + content_len.unwrap_or(0);
            if buf.len() >= target {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn base_chat_request(prompt: &str) -> AiChatRequest {
    AiChatRequest {
        model: String::new(),
        system_prompt: Some("You are Dev Commander AI.".to_string()),
        messages: vec![ChatMessage::text(
            "m1",
            ChatRole::User,
            prompt,
            "2026-12-08T10:00:00Z",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(256),
        temperature: Some(0.1),
        stream: true,
        ..AiChatRequest::default()
    }
}

#[tokio::test]
async fn streams_all_four_providers_and_preserves_multibyte_utf8_boundaries() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    let server = tokio::spawn(async move {
        for _ in 0..4 {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let raw_req = read_http_request(&mut socket).await;
            let first_line = raw_req.lines().next().unwrap_or("");

            if first_line.contains("/v1/messages") {
                assert!(
                    raw_req
                        .to_ascii_lowercase()
                        .contains("x-api-key: test-ant-key")
                );
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                socket
                    .write_all(header.as_bytes())
                    .await
                    .expect("write hdr");
                let full_sse = concat!(
                    "event: message_start\n",
                    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":5}}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Grüezi 🚀 Claude\"}}\n\n",
                    "event: message_delta\n",
                    "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":25}}\n\n",
                    "event: message_stop\n",
                    "data: {\"type\":\"message_stop\"}\n\n"
                );
                let bytes = full_sse.as_bytes();
                let rocket_pos = bytes
                    .windows(4)
                    .position(|w| w == "🚀".as_bytes())
                    .expect("rocket bytes");
                let split_at = rocket_pos + 2;
                socket.write_all(&bytes[..split_at]).await.expect("part 1");
                socket.flush().await.expect("flush 1");
                tokio::time::sleep(Duration::from_millis(10)).await;
                socket.write_all(&bytes[split_at..]).await.expect("part 2");
            } else if first_line.contains(":streamGenerateContent") {
                assert!(
                    raw_req
                        .to_ascii_lowercase()
                        .contains("x-goog-api-key: test-gem-key")
                );
                let body = concat!(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hallo \"}]}}]}\n\n",
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini ✓\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":12,\"candidatesTokenCount\":8,\"totalTokenCount\":20}}\n\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.expect("write gem");
            } else if first_line.contains("/v1/responses") {
                assert!(
                    raw_req
                        .to_ascii_lowercase()
                        .contains("authorization: bearer test-oai-key")
                );
                let body = concat!(
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"OpenAI \"}\n\n",
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"GPT-6.2\"}\n\n",
                    "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":15,\"output_tokens\":10,\"total_tokens\":25,\"input_tokens_details\":{\"cached_tokens\":5}}}}\n\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.expect("write oai");
            } else {
                let body = concat!(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Local \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Ollama\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: [DONE]\n\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket
                    .write_all(resp.as_bytes())
                    .await
                    .expect("write local");
            }
            let _ = socket.shutdown().await;
        }
    });

    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    // 1. Anthropic + multi-byte UTF-8 boundary check
    let ant_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
        id: "ant".to_string(),
        kind: AiProviderKind::Anthropic,
        label: "Anthropic".to_string(),
        model: "claude-sonnet-5-5".to_string(),
        base_url: base_url.clone(),
        api_key_env_var: Some("anthropic_key_lower".to_string()),
        enabled: true,
    })
    .expect("http ant");
    let mut ant_chunks = Vec::new();
    let ant_res = transport
        .stream_chat(
            &ant_cfg,
            &base_chat_request("hi"),
            Some("test-ant-key"),
            None,
            &cancel,
            |c| ant_chunks.push(c),
        )
        .await
        .expect("anthropic stream");
    assert_eq!(ant_res.text, "Grüezi 🚀 Claude");
    assert!(!ant_res.text.contains('\u{FFFD}'));
    assert_eq!(ant_res.usage.input_tokens, Some(10));
    assert_eq!(ant_res.usage.output_tokens, Some(25));
    assert_eq!(ant_res.usage.cache_read_input_tokens, Some(5));
    assert!(ant_res.usage.cost_known);
    assert!(ant_res.usage.estimated_cost_usd.is_some());

    // 2. OpenAI Responses API
    let oai_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
        id: "oai".to_string(),
        kind: AiProviderKind::OpenAi,
        label: "OpenAI".to_string(),
        model: "gpt-6.2-sol".to_string(),
        base_url: base_url.clone(),
        api_key_env_var: Some("OPENAI_API_KEY".to_string()),
        enabled: true,
    })
    .expect("http oai");
    let oai_res = transport
        .stream_chat(
            &oai_cfg,
            &base_chat_request("hi"),
            Some("test-oai-key"),
            None,
            &cancel,
            |_| {},
        )
        .await
        .expect("openai stream");
    assert_eq!(oai_res.text, "OpenAI GPT-6.2");
    assert_eq!(oai_res.usage.total_tokens, Some(25));
    assert_eq!(oai_res.usage.cache_read_input_tokens, Some(5));
    assert!(oai_res.usage.cost_known);

    // 3. Gemini
    let gem_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
        id: "gem".to_string(),
        kind: AiProviderKind::Gemini,
        label: "Gemini".to_string(),
        model: "gemini-4-neon".to_string(),
        base_url: base_url.clone(),
        api_key_env_var: Some("GEMINI_API_KEY".to_string()),
        enabled: true,
    })
    .expect("http gem");
    let gem_res = transport
        .stream_chat(
            &gem_cfg,
            &base_chat_request("hi"),
            Some("test-gem-key"),
            None,
            &cancel,
            |_| {},
        )
        .await
        .expect("gemini stream");
    assert_eq!(gem_res.text, "Hallo Gemini ✓");
    assert_eq!(gem_res.usage.total_tokens, Some(20));
    assert!(gem_res.usage.cost_known);

    // 4. Local OpenAI (Ollama)
    let loc_cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
        id: "loc".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Ollama".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url: base_url.clone(),
        api_key_env_var: None,
        enabled: true,
    })
    .expect("http loc");
    let loc_res = transport
        .stream_chat(
            &loc_cfg,
            &base_chat_request("hi"),
            None,
            None,
            &cancel,
            |_| {},
        )
        .await
        .expect("local stream");
    assert_eq!(loc_res.text, "Local Ollama");

    server.await.expect("server join");
}

#[tokio::test]
async fn enforces_dcaiignore_and_secret_redaction_before_http_send_and_supports_cancellation() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    let captured = Arc::new(tokio::sync::Mutex::new(String::new()));
    let captured_clone = Arc::clone(&captured);

    let server = tokio::spawn(async move {
        {
            let (mut socket, _) = listener.accept().await.expect("accept 1");
            let raw_req = read_http_request(&mut socket).await;
            *captured_clone.lock().await = raw_req;
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"safe\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.expect("write 1");
            let _ = socket.shutdown().await;
        }
        {
            let (mut socket, _) = listener.accept().await.expect("accept 2");
            let _ = read_http_request(&mut socket).await;
            let header =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(header.as_bytes()).await;
            let _ = socket
                .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"part1 \"}}]}\n\n")
                .await;
            let _ = socket.flush().await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let transport = AiHttpTransport::default();
    let cfg = HttpProviderConfig::try_from_config(&ApiProviderConfig {
        id: "loc".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Local".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url,
        api_key_env_var: None,
        enabled: true,
    })
    .expect("http local");

    let mut req = base_chat_request("Inspect token sk-proj-SecretValue987654321");
    req.context.add_item(ContextItem::new(
        "secret-env",
        ContextItemKind::OpenFile,
        ".env",
        Some(".env".to_string()),
        "DB_PASSWORD=top-secret-never-send",
        true,
    ));
    req.context.add_item(ContextItem::new(
        "safe-rs",
        ContextItemKind::OpenFile,
        "src/app.rs",
        Some("src/app.rs".to_string()),
        "const AWS: &str = \"AKIAIOSFODNN7EXAMPLE\";\npub fn ok() {}",
        true,
    ));

    let ignore_rules = AiIgnoreRules::parse(".env\nsecrets/\n");
    let cancel = CancellationHandle::new();
    let res = transport
        .stream_chat(&cfg, &req, None, Some(&ignore_rules), &cancel, |_| {})
        .await
        .expect("sanitized stream");
    assert_eq!(res.excluded_by_ignore, 1);
    assert!(res.redacted_secrets >= 2);

    let sent_http = captured.lock().await.clone();
    assert!(!sent_http.contains("top-secret-never-send"));
    assert!(!sent_http.contains("sk-proj-SecretValue987654321"));
    assert!(!sent_http.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(sent_http.contains("pub fn ok() {}"));

    let cancel2 = CancellationHandle::new();
    let cancel2_trigger = cancel2.clone();
    let started = std::time::Instant::now();
    let res2 = transport
        .stream_chat(
            &cfg,
            &base_chat_request("stream slowly"),
            None,
            None,
            &cancel2,
            move |chunk| {
                if chunk.delta_text.contains("part1") {
                    cancel2_trigger.cancel();
                }
            },
        )
        .await
        .expect("cancelled stream");
    assert!(res2.cancelled);
    assert_eq!(res2.text, "part1 ");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "cancellation took too long: {:?}",
        started.elapsed()
    );

    server.abort();
}

#[test]
fn validates_provider_urls_and_allows_lowercase_env_var_names() {
    let valid_lower = ApiProviderConfig {
        id: "p1".to_string(),
        kind: AiProviderKind::OpenAi,
        label: "Custom".to_string(),
        model: "gpt-6.2-sol".to_string(),
        base_url: "https://api.openai.com".to_string(),
        api_key_env_var: Some("my_openai_key_1".to_string()),
        enabled: true,
    };
    assert!(valid_lower.validate().is_ok());

    let insecure_remote = ApiProviderConfig {
        id: "p2".to_string(),
        kind: AiProviderKind::OpenAi,
        label: "Insecure".to_string(),
        model: "gpt-6.2-sol".to_string(),
        base_url: "http://api.example.com".to_string(),
        api_key_env_var: Some("OPENAI_API_KEY".to_string()),
        enabled: true,
    };
    assert!(insecure_remote.validate().is_err());

    let file_scheme = ApiProviderConfig {
        id: "p3".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Bad".to_string(),
        model: "qwen".to_string(),
        base_url: "file:///etc/passwd".to_string(),
        api_key_env_var: None,
        enabled: true,
    };
    assert!(file_scheme.validate().is_err());
}
