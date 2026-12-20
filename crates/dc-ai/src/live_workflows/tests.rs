use super::*;
use crate::agent::{AgentApprovalPolicy, CommandRiskLevel, DCAIIGNORE_FILE_NAME, ReviewSeverity};
use crate::models::AiProviderKind;
use serde_json::json;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut content_len = None;
    let mut header_end = None;
    loop {
        let n = socket.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none()
            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let hdrs = String::from_utf8_lossy(&buf[..pos]);
            for line in hdrs.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse::<usize>().ok();
                }
            }
        }
        if let Some(h_end) = header_end
            && buf.len() >= h_end + content_len.unwrap_or(0)
        {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test]
async fn live_agent_loop_executes_tools_stages_real_diff_and_respects_restricted_mode() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(
        ws.path().join("src/math.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    )
    .expect("write math.rs");
    fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), ".env\n").expect("write ignore");
    fs::write(ws.path().join(".env"), "SECRET=never-expose").expect("write .env");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base_url = format!("http://127.0.0.1:{}", addr.port());
    let turn_num = Arc::new(AtomicUsize::new(0));
    let turn_num_srv = Arc::clone(&turn_num);

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let _raw = read_request(&mut socket).await;
            let n = turn_num_srv.fetch_add(1, Ordering::SeqCst);
            let body = match n {
                0 => json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Reading src/math.rs first.",
                            "tool_calls": [
                                { "id": "c1", "type": "function", "function": { "name": "read_file", "arguments": "{\"path\":\"src/math.rs\"}" } },
                                { "id": "c2", "type": "function", "function": { "name": "run_command", "arguments": "{\"command\":\"echo\",\"args\":[\"hi\"]}" } }
                            ]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": { "prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70 }
                }),
                1 => json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Staging doc comment edit.",
                            "tool_calls": [
                                {
                                    "id": "c3",
                                    "type": "function",
                                    "function": {
                                        "name": "propose_edit",
                                        "arguments": serde_json::to_string(&json!({
                                            "file_path": "src/math.rs",
                                            "proposed_content": "/// Adds two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\n"
                                        })).expect("json")
                                    }
                                }
                            ]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": { "prompt_tokens": 80, "completion_tokens": 30, "total_tokens": 110 }
                }),
                _ => json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Staged documentation patch for src/math.rs."
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 90, "completion_tokens": 15, "total_tokens": 105 }
                }),
            };
            let body_str = body.to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body_str.len(),
                body_str
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    // Untrusted workspace: read_file & propose_edit succeed, run_command MUST be blocked!
    let engine = AgentSessionEngine::new(
        ws.path(),
        hist.path(),
        false,
        AgentApprovalPolicy::Allowlist,
    )
    .expect("engine");
    let cfg = ApiProviderConfig {
        id: "local".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Local".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url,
        api_key_env_var: None,
        enabled: true,
    };
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let res = run_live_agent_session(
        &engine,
        "Add doc comment to math.rs",
        &cfg,
        None,
        &transport,
        None,
        None,
        16_000,
        &cancel,
        None,
        |_| {},
    )
    .await
    .expect("run live agent");

    assert!(!res.cancelled);
    assert!(res.blocked_tools.contains(&AgentToolKind::RunShellCommand));
    let cs = res.change_set.expect("proposed change set");
    assert_eq!(cs.files.len(), 1);
    assert_eq!(cs.files[0].file_path, "src/math.rs");
    assert!(
        cs.files[0]
            .proposed_content
            .contains("/// Adds two numbers.")
    );
    assert_eq!(res.usage.total_tokens, Some(285));
    assert!(res.assistant_summary.contains("src/math.rs"));

    server.abort();
}

#[tokio::test]
async fn live_codebase_qa_review_docs_and_terminal_ai_use_http_and_dc_index() {
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(
        ws.path().join("src/auth.rs"),
        "pub fn verify_session_token(tok: &str) -> bool { !tok.is_empty() }\n",
    )
    .expect("write auth.rs");
    fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), "secret.env\n").expect("write ignore");
    fs::write(
        ws.path().join("secret.env"),
        "verify_session_token=sk-ant-api03-never-leak",
    )
    .expect("write secret");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let raw = read_request(&mut socket).await;
            let reply = if raw.contains("Codebase Q&A") {
                assert!(!raw.contains("sk-ant-api03-never-leak"));
                "Session verification is handled in src/auth.rs:1 (`verify_session_token`)."
            } else if raw.contains("senior code reviewer") {
                r#"[{"filePath":"src/auth.rs","line":1,"category":"security","severity":"high","title":"Use constant-time comparison","message":"Avoid timing attacks on tokens.","suggestedFix":"Use subtle::ConstantTimeEq"}]"#
            } else if raw.contains("shell command") {
                r#"{"command":"rm -rf ./dist","explanation":"Deletes dist recursively"}"#
            } else {
                "```rust\n/// Verifies a session token.\n```"
            };
            let body = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": reply },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 30, "completion_tokens": 20, "total_tokens": 50 }
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    let cfg = ApiProviderConfig {
        id: "local".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Local".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url,
        api_key_env_var: None,
        enabled: true,
    };
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    // 1. Live Codebase Q&A via dc-index FTS5 + LLM
    let qa = answer_codebase_question_live(
        ws.path(),
        "Where is verify_session_token defined?",
        8_000,
        &cfg,
        "",
        None,
        None,
        &transport,
        &cancel,
    )
    .await
    .expect("live qa");
    assert!(qa.answer.contains("src/auth.rs:1"));
    assert!(!qa.citations.is_empty());
    assert_eq!(qa.citations[0].file_path, "src/auth.rs");
    assert_eq!(qa.budget.excluded_by_ignore, 1);

    // 2. Live Code Review
    let findings = run_ai_code_review_live(
        &cfg,
        "",
        None,
        "+pub fn verify_session_token(tok: &str) -> bool { tok == \"AKIAIOSFODNN7EXAMPLE\" }",
        "src/auth.rs",
        None,
        &transport,
        &cancel,
    )
    .await
    .expect("live review");
    assert!(
        findings
            .iter()
            .any(|f| f.severity == ReviewSeverity::Critical)
    );
    assert!(findings.iter().any(|f| f.title.contains("constant-time")));

    // 3. Live Terminal AI always classifies destructive commands locally & requires confirmation
    let suggestion = suggest_terminal_command_live(
        &cfg,
        "",
        None,
        "wipe dist folder",
        "zsh",
        "macos",
        Some("/tmp"),
        &transport,
        &cancel,
    )
    .await
    .expect("live terminal ai");
    assert_eq!(suggestion.command, "rm -rf ./dist");
    assert_eq!(suggestion.risk, CommandRiskLevel::Destructive);
    assert!(suggestion.requires_confirmation);

    // 4. Live Doc Gen
    let doc = generate_doc_comment_live(
        &cfg,
        "",
        None,
        "pub fn verify_session_token(tok: &str) -> bool { !tok.is_empty() }",
        "rust",
        "verify_session_token",
        None,
        &transport,
        &cancel,
    )
    .await
    .expect("live docs");
    assert_eq!(doc, "/// Verifies a session token.");

    server.abort();
}
