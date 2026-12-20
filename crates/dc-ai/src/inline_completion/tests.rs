use super::context::build_sanitized_context;
use super::*;
use crate::agent::AiIgnoreRules;
use crate::transport::AiHttpTransport;
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_http_server<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(String, String) -> (u16, String, Duration) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock server");
    let addr = listener.local_addr().expect("local addr");
    let handler = Arc::new(handler);

    let join = tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32 * 1024];
                let mut total = 0usize;
                let mut expected_body_len: Option<usize> = None;
                let mut header_end: Option<usize> = None;

                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    let so_far = String::from_utf8_lossy(&buf[..total]);
                    if header_end.is_none()
                        && let Some(pos) = so_far.find("\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        for line in so_far[..pos].lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                expected_body_len = v.trim().parse::<usize>().ok();
                            }
                        }
                    }
                    if let Some(h_end) = header_end {
                        let body_have = total.saturating_sub(h_end);
                        if body_have >= expected_body_len.unwrap_or(0) {
                            break;
                        }
                    }
                    if total == buf.len() {
                        break;
                    }
                }

                let raw_req = String::from_utf8_lossy(&buf[..total]).into_owned();
                let path = raw_req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let body = header_end
                    .map(|end| raw_req[end..].to_string())
                    .unwrap_or_default();

                let (status, resp_body, delay) = h(path, body);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let status_text = if status == 200 { "OK" } else { "ERROR" };
                let http = format!(
                    "HTTP/1.1 {status} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = stream.write_all(http.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    (format!("http://{addr}"), join)
}

#[test]
fn fim_templates_format_qwen_starcoder_deepseek_and_codellama() {
    assert_eq!(
        FimTokenTemplate::for_model("qwen2.5-coder:1.5b").format_prompt("fn a()", "}"),
        "<|fim_prefix|>fn a()<|fim_suffix|>}".to_string() + "<|fim_middle|>"
    );
    assert_eq!(
        FimTokenTemplate::for_model("qwen2.5-coder:3b").format_prompt("let x = ", ";"),
        "<|fim_prefix|>let x = <|fim_suffix|>;<|fim_middle|>"
    );
    assert_eq!(
        FimTokenTemplate::for_model("starcoder2:3b").format_prompt("let x = ", ";"),
        "<fim_prefix>let x = <fim_suffix>;<fim_middle>"
    );
    assert_eq!(
        FimTokenTemplate::for_model("deepseek-coder:1.3b").format_prompt("let x = ", ";"),
        "<｜fim▁begin｜>let x = <｜fim▁hole｜>;<｜fim▁end｜>"
    );
    assert_eq!(
        FimTokenTemplate::for_model("codellama:7b").format_prompt("let x = ", ";"),
        "<PRE> let x =  <SUF>; <MID>"
    );
}

#[test]
fn sensitive_files_dcaiignore_and_secret_redaction_protect_privacy() {
    assert!(is_sensitive_inline_path(".env"));
    assert!(is_sensitive_inline_path("config/.env.production"));
    assert!(is_sensitive_inline_path("certs/server.pem"));
    assert!(is_sensitive_inline_path("/Users/dev/.ssh/id_rsa"));
    assert!(is_sensitive_inline_path("tls/private.key"));
    assert!(!is_sensitive_inline_path("src/main.rs"));

    let dir = TempDir::new().expect("temp workspace");
    fs::write(
        dir.path().join(".dcaiignore"),
        "internal-secrets/**\n*.secret\n",
    )
    .expect("write .dcaiignore");
    let rules = AiIgnoreRules::load_from_workspace(dir.path()).expect("load ignore rules");
    assert!(is_inline_path_excluded(
        "internal-secrets/keys.ts",
        Some(&rules)
    ));
    assert!(is_inline_path_excluded("foo.secret", Some(&rules)));
    assert!(!is_inline_path_excluded("src/app.ts", Some(&rules)));

    let req = InlineCompletionRequest {
        request_id: "r1".to_string(),
        buffer_id: "buf-1".to_string(),
        file_path: "src/auth.ts".to_string(),
        language: "typeScript".to_string(),
        prefix: "const api = 'sk-proj-supersecret123456';\nconst gh = 'ghp_1234567890abcdef1234567890abcdef1234';\nconst aws = 'AKIAIOSFODNN7EXAMPLE';\nconst hdr = 'Bearer tok_secret_value';\n".to_string(),
        suffix: "-----BEGIN RSA PRIVATE KEY-----\nMIIE...\n-----END RSA PRIVATE KEY-----\n".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: true,
        max_candidates: 1,
        model: None,
        provider_id: None,
        base_url: None,
        workspace_root: Some(dir.path().to_string_lossy().into_owned()),
        open_tabs: vec![
            InlineCompletionOpenTabContext {
                path: ".env.local".to_string(),
                language: "plainText".to_string(),
                header: "SECRET=should_never_be_included".to_string(),
            },
            InlineCompletionOpenTabContext {
                path: "src/types.ts".to_string(),
                language: "typeScript".to_string(),
                header: "export interface User { id: string; }".to_string(),
            },
        ],
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };

    let ctx = build_sanitized_context(&req, Some(&rules)).expect("allowed file");
    assert!(ctx.redacted_secrets >= 4);
    assert!(!ctx.prefix_with_tabs.contains("sk-proj-supersecret123456"));
    assert!(!ctx.prefix_with_tabs.contains("ghp_1234567890abcdef"));
    assert!(!ctx.prefix_with_tabs.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(!ctx.prefix_with_tabs.contains("tok_secret_value"));
    assert!(!ctx.prefix_with_tabs.contains("should_never_be_included"));
    assert!(!ctx.suffix.contains("MIIE"));
    assert!(ctx.prefix_with_tabs.contains("export interface User"));
}

#[test]
fn post_processing_strips_fences_dedupes_suffix_overlap_and_caps_lines() {
    let fenced = "```ts\nreturn items.filter((x) => x > 0);\n```";
    let cleaned =
        post_process_completion(fenced, "function run() {\n  ", ");\n}", false).expect("cleaned");
    assert_eq!(cleaned, "return items.filter((x) => x > 0");

    let multiline_raw = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8";
    let capped_multi = post_process_completion(multiline_raw, "", "", true).expect("multi");
    assert_eq!(capped_multi.lines().count(), 6);

    let capped_single = post_process_completion(multiline_raw, "", "", false).expect("single");
    assert_eq!(capped_single, "line1");

    assert!(post_process_completion("   \n  \n", "", "", true).is_none());
}

#[test]
fn lru_cache_handles_continuation_slicing_and_eviction() {
    let mut cache = InlineCompletionLruCache::new(2);
    cache.insert(
        InlineCompletionCacheKey {
            file_path: "src/app.ts",
            language: "typeScript",
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            prefix: "const total = items.",
            suffix: "\n}",
        },
        vec![InlineCompletionCandidate {
            text: "reduce((acc, x) => acc + x, 0);".to_string(),
            display_text: "reduce((acc, x) => acc + x, 0);".to_string(),
            provider_label: "Local FIM (Ollama)".to_string(),
            model: "qwen2.5-coder:1.5b".to_string(),
            from_cache: false,
        }],
    );

    // User types "red" -> 0 ms continuation slicing returns "uce((acc, x) => acc + x, 0);"
    let continued = cache
        .lookup_or_continue(InlineCompletionCacheKey {
            file_path: "src/app.ts",
            language: "typeScript",
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            prefix: "const total = items.red",
            suffix: "\n}",
        })
        .expect("continuation cache hit");
    assert_eq!(continued.len(), 1);
    assert_eq!(continued[0].text, "uce((acc, x) => acc + x, 0);");
    assert!(continued[0].from_cache);

    // Insert 2 more entries -> evicts LRU entry (capacity = 2).
    cache.insert(
        InlineCompletionCacheKey {
            file_path: "src/b.ts",
            language: "typeScript",
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            prefix: "const b = ",
            suffix: "",
        },
        vec![InlineCompletionCandidate {
            text: "2;".to_string(),
            display_text: "2;".to_string(),
            provider_label: "Local FIM".to_string(),
            model: "m".to_string(),
            from_cache: false,
        }],
    );
    cache.insert(
        InlineCompletionCacheKey {
            file_path: "src/c.ts",
            language: "typeScript",
            mode: InlineCompletionMode::LocalFim,
            multiline: true,
            prefix: "const c = ",
            suffix: "",
        },
        vec![InlineCompletionCandidate {
            text: "3;".to_string(),
            display_text: "3;".to_string(),
            provider_label: "Local FIM".to_string(),
            model: "m".to_string(),
            from_cache: false,
        }],
    );
    assert_eq!(cache.len(), 2);
    assert!(
        cache
            .lookup_or_continue(InlineCompletionCacheKey {
                file_path: "src/app.ts",
                language: "typeScript",
                mode: InlineCompletionMode::LocalFim,
                multiline: true,
                prefix: "const total = items.",
                suffix: "\n}",
            })
            .is_none()
    );
}

#[test]
fn local_fim_url_validation_rejects_remote_hosts() {
    assert!(validate_local_fim_url("http://127.0.0.1:11434").is_ok());
    assert!(validate_local_fim_url("http://localhost:1234/v1").is_ok());
    assert!(validate_local_fim_url("https://api.openai.com/v1").is_err());
    assert!(validate_local_fim_url("http://10.0.0.5:11434").is_err());
}

#[tokio::test]
async fn local_mock_ollama_generate_and_continuation_cache_hit() {
    let captured_body = Arc::new(StdMutex::new(String::new()));
    let captured_clone = Arc::clone(&captured_body);
    let (base_url, _server) = spawn_mock_http_server(move |path, body| {
        if path == "/api/generate" {
            *captured_clone.lock().expect("lock body") = body;
            (
                200,
                json!({ "response": "return a + b;\n}" }).to_string(),
                Duration::ZERO,
            )
        } else {
            (404, "{}".to_string(), Duration::ZERO)
        }
    })
    .await;

    let coordinator = InlineCompletionCoordinator::default();
    let transport = AiHttpTransport::default();
    let req = InlineCompletionRequest {
        request_id: "req-ollama-1".to_string(),
        buffer_id: "buf-main".to_string(),
        file_path: "src/math.ts".to_string(),
        language: "typeScript".to_string(),
        prefix: "export function add(a: number, b: number): number {\n  ".to_string(),
        suffix: "\nexport const zero = 0;".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: true,
        max_candidates: 1,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(base_url.clone()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };

    let resp = coordinator
        .complete(&req, None, &transport)
        .await
        .expect("ollama fim response");
    assert!(!resp.cancelled);
    assert!(!resp.from_cache);
    assert_eq!(resp.candidates.len(), 1);
    assert_eq!(resp.candidates[0].text, "return a + b;\n}");

    // Verify Ollama native `prompt` + `suffix` fields were sent.
    let sent: Value =
        serde_json::from_str(&captured_body.lock().expect("read body")).expect("parse sent json");
    assert_eq!(sent["model"], "qwen2.5-coder:1.5b");
    assert!(
        sent["prompt"]
            .as_str()
            .expect("prompt")
            .contains("export function add")
    );
    assert!(
        sent["suffix"]
            .as_str()
            .expect("suffix")
            .contains("export const zero")
    );

    // Typing "ret" hits the 0 ms continuation cache without calling the server again.
    let mut req2 = req.clone();
    req2.request_id = "req-ollama-2".to_string();
    req2.prefix.push_str("ret");
    let resp2 = coordinator
        .complete(&req2, None, &transport)
        .await
        .expect("continuation response");
    assert!(resp2.from_cache);
    assert_eq!(resp2.latency_ms, 0);
    assert_eq!(resp2.candidates[0].text, "urn a + b;\n}");
}

#[tokio::test]
async fn local_mock_openai_completions_detect_models_and_cancellation() {
    let (base_url, _server) = spawn_mock_http_server(move |path, body| {
        if path == "/v1/completions" {
            let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
            let prompt = parsed["prompt"].as_str().unwrap_or("");
            let delay = if prompt.contains("SLOW_REQ") {
                Duration::from_millis(350)
            } else {
                Duration::ZERO
            };
            (
                200,
                json!({
                    "choices": [
                        { "text": "Ok(value)" },
                        { "text": "Err(DcError::internal())" }
                    ]
                })
                .to_string(),
                delay,
            )
        } else if path == "/api/tags" {
            (
                200,
                json!({
                    "models": [
                        { "name": "llama3.2:3b", "size": 2000000000u64, "details": { "family": "llama" } },
                        { "name": "qwen2.5-coder:1.5b", "size": 980000000u64, "details": { "family": "qwen2" } }
                    ]
                })
                .to_string(),
                Duration::ZERO,
            )
        } else {
            (404, "{}".to_string(), Duration::ZERO)
        }
    })
    .await;

    let transport = AiHttpTransport::default();
    let models = detect_local_fim_models(Some(&base_url), &transport)
        .await
        .expect("detect models");
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].name, "qwen2.5-coder:1.5b");
    assert!(models[0].recommended);
    assert!(models[0].supports_native_fim);

    let coordinator = Arc::new(InlineCompletionCoordinator::default());
    let openai_url = format!("{base_url}/v1");

    // Test OpenAI /v1/completions multi-candidate response.
    let fast_req = InlineCompletionRequest {
        request_id: "req-oai-1".to_string(),
        buffer_id: "buf-rs".to_string(),
        file_path: "src/lib.rs".to_string(),
        language: "rust".to_string(),
        prefix: "fn load() -> Result<i32, Error> { ".to_string(),
        suffix: " }".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 2,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(openai_url.clone()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let fast_resp = coordinator
        .complete(&fast_req, None, &transport)
        .await
        .expect("openai completions");
    assert_eq!(fast_resp.candidates.len(), 2);
    assert_eq!(fast_resp.candidates[0].text, "Ok(value)");

    // Test per-buffer cancellation: a newer request on the same buffer aborts the slow request.
    let slow_req = InlineCompletionRequest {
        request_id: "req-slow".to_string(),
        buffer_id: "buf-cancel".to_string(),
        file_path: "src/cancel.rs".to_string(),
        language: "rust".to_string(),
        prefix: "// SLOW_REQ\nlet a = ".to_string(),
        suffix: ";".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 1,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(openai_url.clone()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let coord_bg = Arc::clone(&coordinator);
    let transport_bg = transport.clone();
    let slow_task = tokio::spawn(async move {
        coord_bg
            .complete(&slow_req, None, &transport_bg)
            .await
            .expect("slow completes cancelled")
    });

    tokio::time::sleep(Duration::from_millis(30)).await;
    let newer_req = InlineCompletionRequest {
        request_id: "req-newer".to_string(),
        buffer_id: "buf-cancel".to_string(),
        file_path: "src/cancel.rs".to_string(),
        language: "rust".to_string(),
        prefix: "let b = ".to_string(),
        suffix: ";".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 1,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(openai_url),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let newer_resp = coordinator
        .complete(&newer_req, None, &transport)
        .await
        .expect("newer succeeds");
    assert!(!newer_resp.cancelled);
    assert_eq!(newer_resp.candidates[0].text, "Ok(value)");

    let slow_resp = slow_task.await.expect("join slow task");
    assert!(slow_resp.cancelled);
    assert!(slow_resp.candidates.is_empty());
}

#[tokio::test]
async fn blocks_sensitive_env_files_with_zero_network_calls() {
    let coordinator = InlineCompletionCoordinator::default();
    let transport = AiHttpTransport::default();
    let req = InlineCompletionRequest {
        request_id: "req-env".to_string(),
        buffer_id: "buf-env".to_string(),
        file_path: "/repo/.env.local".to_string(),
        language: "plainText".to_string(),
        prefix: "API_KEY=".to_string(),
        suffix: String::new(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 1,
        model: None,
        provider_id: None,
        base_url: Some("http://127.0.0.1:1".to_string()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let resp = coordinator
        .complete(&req, None, &transport)
        .await
        .expect("excluded cleanly");
    assert!(resp.excluded_by_ignore);
    assert!(resp.candidates.is_empty());
}
