//! Comprehensive loopback HTTP/SSE integration & protocol-fidelity test suite for Agent-Loop v2
//! (`crates/dc-ai`, Prompt 012).
//!
//! Covers:
//! - Protocol fidelity for Anthropic Messages, OpenAI Responses, OpenAI Chat Completions, and Gemini
//! - Parallel read-only vs. serial mutating tool execution
//! - 5,000-line file surgical `edit_file` (unique, ambiguous rejection, `replace_all`) & `write_file`
//! - Mid-stream SSE cancellation
//! - Plan Mode state machine (write hard-block -> `submit_plan` -> Revise -> Approve -> Execute)
//! - Configurable budget exceeded pause & user extension + > 8 turns (no fixed 8-turn cap)
//! - Context compaction preserving stable system/rules prefix and protocol pairing
//! - Scoped parent-directory `AGENTS.md`/`CLAUDE.md`/`GEMINI.md` rule injection
//! - Persistent session resume after simulated restart + per-message checkpoint rollback
//! - Isolated `task` subagent execution
//! - Sandboxed background `run_command` + `get_command_output` + `stop_command`
//! - IDE-native tools (`get_diagnostics`, `find_references`, `go_to_definition`, `rename_symbol`,
//!   `run_tests`, `git_status`, `git_diff`) via `AgentToolHost`

use dc_ai::{
    AgentApprovalPolicy, AgentBudgetConfig, AgentBudgetDecision, AgentEvent, AgentLoopV2Context,
    AgentLoopV2Request, AgentMode, AgentPlanDecision, AgentPlanState, AgentSessionEngine,
    AgentSessionStore, AgentToolHost, AgentToolKind, AiHttpTransport, AiProviderKind,
    ApiProviderConfig, AsyncBudgetApprover, AsyncPlanApprover, AsyncToolApprover,
    CancellationHandle, HostFileEdit, HostFuture, run_agent_loop_v2,
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Barrier, Mutex};

#[derive(Debug, Clone)]
struct CapturedReq {
    path: String,
    body: String,
}

impl CapturedReq {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("captured request body should be valid JSON")
    }
}

struct FakeLlmServer {
    base_url: String,
    captured: Arc<Mutex<Vec<CapturedReq>>>,
    handle: tokio::task::JoinHandle<()>,
}

impl FakeLlmServer {
    async fn spawn<F>(responder: F) -> Self
    where
        F: Fn(usize, &CapturedReq) -> String + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let hits = Arc::new(AtomicUsize::new(0));
        let cap_bg = Arc::clone(&captured);
        let hits_bg = Arc::clone(&hits);
        let resp_fn = Arc::new(responder);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let cap_conn = Arc::clone(&cap_bg);
                let hits_conn = Arc::clone(&hits_bg);
                let resp_conn = Arc::clone(&resp_fn);
                tokio::spawn(async move {
                    if let Some(req) = read_http_request(&mut socket).await {
                        let idx = hits_conn.fetch_add(1, Ordering::SeqCst);
                        cap_conn.lock().await.push(req.clone());
                        let sse_body = resp_conn(idx, &req);
                        let raw = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse_body.len(),
                            sse_body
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
            handle,
        }
    }

    async fn captured(&self) -> Vec<CapturedReq> {
        self.captured.lock().await.clone()
    }
}

impl Drop for FakeLlmServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<CapturedReq> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;

    loop {
        let n = socket.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none()
            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let headers_str = String::from_utf8_lossy(&buf[..pos]);
            for line in headers_str.lines().skip(1) {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(end) = header_end
            && buf.len() >= end + content_len
        {
            break;
        }
    }

    let end = header_end?;
    let head = String::from_utf8_lossy(&buf[..end - 4]);
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let body = String::from_utf8_lossy(&buf[end..end + content_len]).into_owned();
    Some(CapturedReq { path, body })
}

fn provider_cfg(kind: AiProviderKind, model: &str, base_url: &str) -> ApiProviderConfig {
    ApiProviderConfig {
        id: format!("test-{kind:?}"),
        kind,
        label: format!("Test {kind:?}"),
        model: model.to_string(),
        base_url: base_url.to_string(),
        api_key_env_var: None,
        enabled: true,
    }
}

fn approve_all() -> AsyncToolApprover {
    Box::new(|_call| Box::pin(async { true }))
}

// ---------------------------------------------------------------------------
// Protocol-Fidelity Validators (Anthropic, OpenAI Responses, Chat Completions, Gemini)
// ---------------------------------------------------------------------------

fn assert_valid_anthropic_payload(body: &Value) {
    let messages = body["messages"]
        .as_array()
        .expect("Anthropic payload must contain messages array");
    assert!(!messages.is_empty(), "messages must not be empty");

    for (idx, msg) in messages.iter().enumerate() {
        let role = msg["role"].as_str().expect("message role");
        if role == "assistant"
            && let Some(blocks) = msg["content"].as_array()
        {
            let tool_use_ids: Vec<&str> = blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| b["id"].as_str().expect("tool_use id"))
                .collect();
            if !tool_use_ids.is_empty() {
                let next = messages
                    .get(idx + 1)
                    .expect("assistant tool_use must be immediately followed by user tool_result");
                assert_eq!(next["role"], "user");
                let next_blocks = next["content"]
                    .as_array()
                    .expect("Anthropic tool_result message content MUST be block array, NEVER plaintext string");
                assert_eq!(
                    next_blocks.len(),
                    tool_use_ids.len(),
                    "tool_result count must match tool_use count 1:1"
                );
                for (expected_id, res_blk) in tool_use_ids.iter().zip(next_blocks.iter()) {
                    assert_eq!(res_blk["type"], "tool_result");
                    assert_eq!(res_blk["tool_use_id"], *expected_id);
                    assert!(
                        res_blk["content"].is_string(),
                        "tool_result content must be string"
                    );
                }
            }
        }
        // Verify no legacy plaintext "Tool execution results (turn" ever appears in any user message.
        if role == "user"
            && let Some(text) = msg["content"].as_str()
        {
            assert!(
                !text.contains("Tool execution results"),
                "Legacy plaintext tool-result user message is strictly forbidden"
            );
        }
    }
}

fn assert_valid_openai_responses_payload(body: &Value) {
    let input = body["input"]
        .as_array()
        .expect("OpenAI Responses payload must contain input array");
    let mut pending_call_ids: Vec<String> = Vec::new();
    for item in input {
        if item.get("role").and_then(Value::as_str) == Some("user")
            && let Some(content) = item.get("content").and_then(Value::as_str)
        {
            assert!(
                !content.contains("Tool execution results"),
                "OpenAI Responses must never send plaintext user tool results"
            );
        }
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                let cid = item["call_id"]
                    .as_str()
                    .expect("function_call requires call_id");
                pending_call_ids.push(cid.to_string());
            }
            Some("function_call_output") => {
                let cid = item["call_id"]
                    .as_str()
                    .expect("function_call_output requires call_id");
                let expected = pending_call_ids.remove(0);
                assert_eq!(
                    cid, expected,
                    "function_call_output call_id must match function_call order 1:1"
                );
            }
            _ => {}
        }
    }
    assert!(
        pending_call_ids.is_empty(),
        "Every function_call must have a matching function_call_output: leftover={pending_call_ids:?}"
    );
}

fn assert_valid_openai_chat_completions_payload(body: &Value) {
    let messages = body["messages"]
        .as_array()
        .expect("Chat Completions payload must contain messages array");
    let mut i = 0;
    while i < messages.len() {
        let msg = &messages[i];
        if msg["role"] == "user"
            && let Some(content) = msg["content"].as_str()
        {
            assert!(
                !content.contains("Tool execution results"),
                "Chat Completions must never send plaintext user tool results"
            );
        }
        if msg["role"] == "assistant"
            && let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array)
        {
            for (offset, tc) in tcs.iter().enumerate() {
                let expected_id = tc["id"].as_str().expect("tool_call id");
                let tool_msg = messages
                    .get(i + 1 + offset)
                    .expect("tool_call must be immediately followed by role=tool message");
                assert_eq!(tool_msg["role"], "tool");
                assert_eq!(tool_msg["tool_call_id"], expected_id);
            }
            i += 1 + tcs.len();
            continue;
        }
        i += 1;
    }
}

fn assert_valid_gemini_payload(body: &Value) {
    let contents = body["contents"]
        .as_array()
        .expect("Gemini payload must contain contents array");
    for (idx, item) in contents.iter().enumerate() {
        let role = item["role"].as_str().expect("Gemini role");
        let parts = item["parts"].as_array().expect("Gemini parts");
        if role == "model" {
            let fn_names: Vec<&str> = parts
                .iter()
                .filter_map(|p| p.get("functionCall").and_then(|fc| fc["name"].as_str()))
                .collect();
            if !fn_names.is_empty() {
                let next = contents
                    .get(idx + 1)
                    .expect("Gemini functionCall must be followed by user functionResponse");
                assert_eq!(next["role"], "user");
                let next_parts = next["parts"].as_array().expect("next parts");
                assert_eq!(next_parts.len(), fn_names.len());
                for (expected_name, part) in fn_names.iter().zip(next_parts.iter()) {
                    assert!(
                        part.get("text").is_none(),
                        "Gemini tool result turn must use functionResponse, not plaintext text"
                    );
                    assert_eq!(part["functionResponse"]["name"], *expected_name);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Anthropic Multi-Turn Protocol Fidelity + Thinking + RedactedThinking + Scoped Rules
// ---------------------------------------------------------------------------

#[tokio::test]
async fn protocol_fidelity_anthropic_multi_turn_thinking_redacted_and_scoped_rules() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(
        ws.path().join("AGENTS.md"),
        "# Root Rules\nAlways use strict types.\n",
    )
    .expect("root agents");
    fs::create_dir_all(ws.path().join("packages/core")).expect("mkdir");
    fs::write(
        ws.path().join("packages/core/AGENTS.md"),
        "# Core Scoped Rules\nPrefer pure functions.\n",
    )
    .expect("scoped agents");
    fs::write(
        ws.path().join("packages/core/lib.ts"),
        "export const version = 1;\n",
    )
    .expect("lib.ts");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":100,\"cache_creation_input_tokens\":40}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"text\":\"\",\"thinking\":\"Inspecting packages/core/lib.ts\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig_ant_001\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"opaque_redacted_blob\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_01\",\"name\":\"read_file\",\"input\":{}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"packages/core/\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"lib.ts\\\"}\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":30}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        )
        .to_string(),
        1 => concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_2\",\"usage\":{\"input_tokens\":120,\"cache_read_input_tokens\":40}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_02\",\"name\":\"edit_file\",\"input\":{}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"file_path\\\":\\\"packages/core/lib.ts\\\",\\\"old_string\\\":\\\"version = 1\\\",\\\"new_string\\\":\\\"version = 2\\\"}\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":35}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        )
        .to_string(),
        _ => concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_3\",\"usage\":{\"input_tokens\":140,\"cache_read_input_tokens\":40}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Bumped version to 2.\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":12}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        )
        .to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let approver = approve_all();
    let mut streamed_thinking = String::new();
    let mut streamed_arg_deltas = String::new();
    let mut approval_diff_preview = String::new();

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new("ant-proto-1", "Bump version in packages/core/lib.ts"),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: Some("test-ant-key"),
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: None,
            budget_approver: None,
        },
        |ev| match ev {
            AgentEvent::ThinkingDelta { text } => streamed_thinking.push_str(&text),
            AgentEvent::ToolCallArgumentsDelta {
                arguments_delta, ..
            } => streamed_arg_deltas.push_str(&arguments_delta),
            AgentEvent::ToolCallRequested { call } => {
                if let Some(prev) = call.approval_preview {
                    approval_diff_preview = prev;
                }
            }
            _ => {}
        },
    )
    .await
    .expect("anthropic loop ok");

    assert!(!res.cancelled);
    assert!(streamed_thinking.contains("Inspecting packages/core/lib.ts"));
    assert!(streamed_arg_deltas.contains("packages/core/"));
    assert!(approval_diff_preview.contains("-export const version = 1;"));
    assert!(approval_diff_preview.contains("+export const version = 2;"));
    assert!(res.change_set.is_some());

    let captured = server.captured().await;
    assert_eq!(captured.len(), 3);
    for req in &captured {
        assert_eq!(req.path, "/v1/messages");
        let body = req.json();
        assert_valid_anthropic_payload(&body);
        // Prompt caching markers present on system & tools.
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        let tools = body["tools"].as_array().expect("tools array");
        assert_eq!(tools.last().unwrap()["cache_control"]["type"], "ephemeral");
    }

    // Turn 2 must preserve verbatim thinking + signature + redacted_thinking AND inject scoped AGENTS.md!
    let turn2 = captured[1].json();
    let turn2_sys = turn2["system"].to_string();
    assert!(turn2_sys.contains("Always use strict types."));
    assert!(turn2_sys.contains("Prefer pure functions."));
    let asst_blocks = turn2["messages"][1]["content"].as_array().unwrap();
    assert_eq!(asst_blocks[0]["type"], "thinking");
    assert_eq!(asst_blocks[0]["signature"], "sig_ant_001");
    assert_eq!(asst_blocks[1]["type"], "redacted_thinking");
    assert_eq!(asst_blocks[1]["data"], "opaque_redacted_blob");
    assert_eq!(asst_blocks[2]["type"], "tool_use");
    assert_eq!(asst_blocks[2]["id"], "toolu_01");
}

// ---------------------------------------------------------------------------
// 2. OpenAI Responses API & OpenAI Chat Completions Protocol Fidelity
// ---------------------------------------------------------------------------

#[tokio::test]
async fn protocol_fidelity_openai_responses_and_chat_completions_multi_turn() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("hello.txt"), "hello world\n").expect("write");

    // 2a. OpenAI Responses API (`gpt-6.2-sol` -> `/v1/responses`)
    let resp_server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => concat!(
            "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"enc_openai_xyz\"}}\n\n",
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"output_index\":0,\"delta\":\"Checking hello.txt\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"enc_openai_xyz\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"Checking hello.txt\"}]}}\n\n",
            "data: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_resp_1\",\"name\":\"read_file\",\"arguments\":\"\"}}\n\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\"{\\\"path\\\":\\\"hello.txt\\\"}\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_resp_1\",\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"hello.txt\\\"}\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":50,\"output_tokens\":20,\"total_tokens\":70}}}\n\n"
        )
        .to_string(),
        _ => concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Read hello.txt cleanly.\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":80,\"output_tokens\":10,\"total_tokens\":90}}}\n\n"
        )
        .to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let cfg_resp = provider_cfg(AiProviderKind::OpenAi, "gpt-6.2-sol", &resp_server.base_url);
    let res = run_agent_loop_v2(
        AgentLoopV2Request::new("oai-resp-1", "Read hello.txt"),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg_resp,
            api_key: Some("test-oai-key"),
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("openai responses ok");
    assert!(res.assistant_summary.contains("Read hello.txt cleanly."));

    let resp_reqs = resp_server.captured().await;
    assert_eq!(resp_reqs.len(), 2);
    for r in &resp_reqs {
        assert_eq!(r.path, "/v1/responses");
        assert_valid_openai_responses_payload(&r.json());
    }
    let second_body = resp_reqs[1].json();
    let input_str = second_body["input"].to_string();
    assert!(input_str.contains("enc_openai_xyz"));
    assert!(input_str.contains("function_call_output"));
    assert!(input_str.contains("call_resp_1"));

    // 2b. OpenAI Chat Completions (`gpt-4o` -> `/v1/chat/completions`)
    let cc_server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_cc_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"hello.txt\\\"}\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":10,\"total_tokens\":50}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string(),
        _ => concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Done via chat completions.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":60,\"completion_tokens\":10,\"total_tokens\":70}}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string(),
    })
    .await;

    let cfg_cc = provider_cfg(AiProviderKind::OpenAi, "gpt-4o", &cc_server.base_url);
    let res_cc = run_agent_loop_v2(
        AgentLoopV2Request::new("oai-cc-1", "Read hello.txt"),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg_cc,
            api_key: Some("test-oai-key"),
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("openai chat completions ok");
    assert!(
        res_cc
            .assistant_summary
            .contains("Done via chat completions.")
    );

    let cc_reqs = cc_server.captured().await;
    assert_eq!(cc_reqs.len(), 2);
    for r in &cc_reqs {
        assert_eq!(r.path, "/v1/chat/completions");
        assert_valid_openai_chat_completions_payload(&r.json());
    }
}

// ---------------------------------------------------------------------------
// 3. Gemini Multi-Turn Protocol Fidelity + thoughtSignature Roundtrip
// ---------------------------------------------------------------------------

#[tokio::test]
async fn protocol_fidelity_gemini_multi_turn_thought_signature_and_function_response() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("gem.txt"), "gemini data\n").expect("write");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"thought\":true,\"text\":\"Plan to read gem.txt\",\"thoughtSignature\":\"gsig_thought_1\"},{\"functionCall\":{\"id\":\"gem-call-1\",\"name\":\"read_file\",\"args\":{\"path\":\"gem.txt\"}},\"thoughtSignature\":\"gsig_fc_1\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":60,\"candidatesTokenCount\":20,\"thoughtsTokenCount\":15,\"totalTokenCount\":95}}\n\n"
            .to_string(),
        _ => "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Gemini verified gem.txt.\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":90,\"candidatesTokenCount\":10,\"totalTokenCount\":100}}\n\n"
            .to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(AiProviderKind::Gemini, "gemini-4-neon", &server.base_url);
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new("gem-1", "Read gem.txt"),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: Some("test-gem-key"),
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("gemini ok");
    assert!(res.assistant_summary.contains("Gemini verified gem.txt."));

    let reqs = server.captured().await;
    assert_eq!(reqs.len(), 2);
    for r in &reqs {
        assert_valid_gemini_payload(&r.json());
    }
    let turn2 = reqs[1].json();
    let model_parts = turn2["contents"][1]["parts"].as_array().unwrap();
    assert_eq!(model_parts[0]["thoughtSignature"], "gsig_thought_1");
    assert_eq!(model_parts[1]["thoughtSignature"], "gsig_fc_1");
    assert_eq!(model_parts[1]["functionCall"]["name"], "read_file");
}

// ---------------------------------------------------------------------------
// 4. Parallel Read-Only Tool Calls vs. Serial Write Tool Calls
// ---------------------------------------------------------------------------

struct BarrierToolHost {
    barrier: Arc<Barrier>,
}

impl AgentToolHost for BarrierToolHost {
    fn get_diagnostics<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        let b = Arc::clone(&self.barrier);
        let p = rel_path.unwrap_or("*").to_string();
        Box::pin(async move {
            // Would time out / deadlock if the two read calls ran sequentially!
            tokio::time::timeout(Duration::from_secs(3), b.wait())
                .await
                .map_err(|_| "Read tools did not execute concurrently!".to_string())?;
            Ok(format!("0 diagnostics for {p}"))
        })
    }
}

#[tokio::test]
async fn parallel_read_tools_run_concurrently_while_write_tools_run_serially() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("app.ts"), "const a = 1;\nconst b = 2;\n").expect("write");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            // Single turn emits 2 read tools (must run in parallel!) followed by 2 edit_file tools on the SAME file (must run serially so edit #2 sees edit #1's staged overlay!).
            let payload = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "par-1", "type": "function", "function": { "name": "get_diagnostics", "arguments": "{\"path\":\"app.ts\"}" } },
                            { "index": 1, "id": "par-2", "type": "function", "function": { "name": "get_diagnostics", "arguments": "{\"path\":\"other.ts\"}" } },
                            { "index": 2, "id": "ser-1", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"app.ts\",\"old_string\":\"const a = 1;\",\"new_string\":\"const a = 10;\"}" } },
                            { "index": 3, "id": "ser-2", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"app.ts\",\"old_string\":\"const a = 10;\\nconst b = 2;\",\"new_string\":\"const a = 10;\\nconst b = 20;\"}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {payload}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"All parallel reads and serial edits done.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let host = BarrierToolHost {
        barrier: Arc::new(Barrier::new(2)),
    };
    let approver = approve_all();

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new(
            "par-ser-1",
            "Check diagnostics in parallel and apply sequential edits",
        ),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: Some(&host),
            session_store: None,
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("parallel/serial loop ok");

    let cs = res.change_set.expect("staged changeset");
    assert_eq!(cs.files.len(), 1);
    assert_eq!(
        cs.files[0].proposed_content,
        "const a = 10;\nconst b = 20;\n"
    );

    // Verify exact order of tool_call_id responses in Turn 2!
    let reqs = server.captured().await;
    assert_valid_openai_chat_completions_payload(&reqs[1].json());
}

// ---------------------------------------------------------------------------
// 5. Surgical `edit_file` on a 5,000-line File + `replace_all` + `write_file`
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_file_on_5000_line_file_unique_ambiguous_replace_all_and_write_file() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");

    let mut big = String::with_capacity(180_000);
    for i in 1..=5000 {
        if i == 2500 {
            big.push_str("export const TARGET_LINE_2500 = \"old_value\";\n");
        } else if i == 100 || i == 4000 {
            big.push_str("// DUPLICATE_MARKER\n");
        } else {
            big.push_str(&format!("export const line_{i} = {i};\n"));
        }
    }
    fs::write(ws.path().join("huge.ts"), &big).expect("write 5000 lines");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "c-read", "type": "function", "function": { "name": "read_file", "arguments": "{\"path\":\"huge.ts\",\"start_line\":2498,\"end_line\":2502}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        1 => {
            // Try an ambiguous edit (must error!), then a unique edit on line 2500, then replace_all on DUPLICATE_MARKER, then write_file for a brand new file!
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "c-ambig", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"huge.ts\",\"old_string\":\"// DUPLICATE_MARKER\",\"new_string\":\"// ONCE\"}" } },
                            { "index": 1, "id": "c-uniq", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"huge.ts\",\"old_string\":\"export const TARGET_LINE_2500 = \\\"old_value\\\";\",\"new_string\":\"export const TARGET_LINE_2500 = \\\"new_value\\\";\"}" } },
                            { "index": 2, "id": "c-all", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"huge.ts\",\"old_string\":\"// DUPLICATE_MARKER\",\"new_string\":\"// UPDATED_MARKER\",\"replace_all\":true}" } },
                            { "index": 3, "id": "c-new", "type": "function", "function": { "name": "write_file", "arguments": "{\"file_path\":\"created.ts\",\"content\":\"export const created = true;\\n\"}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Edited 5000-line file and created created.ts.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let approver = approve_all();

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new(
            "big-edit-1",
            "Update line 2500 in huge.ts and create created.ts",
        ),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("5000-line edit ok");

    // Verify turn 2 saw line-numbered slice AND turn 3 saw ambiguous error for c-ambig!
    let reqs = server.captured().await;
    assert!(reqs[1].body.contains("2500: export const TARGET_LINE_2500"));
    assert!(reqs[2].body.contains("matched 2 locations"));

    let mut cs = res.change_set.expect("changeset");
    cs.accept_all();
    let cp = engine
        .apply_change_set(&mut cs, Some("Apply 5000-line edit"))
        .expect("apply");

    let disk_huge = fs::read_to_string(ws.path().join("huge.ts")).expect("read huge");
    let lines: Vec<&str> = disk_huge.lines().collect();
    assert_eq!(lines.len(), 5000);
    assert_eq!(lines[0], "export const line_1 = 1;");
    assert_eq!(lines[99], "// UPDATED_MARKER");
    assert_eq!(
        lines[2499],
        "export const TARGET_LINE_2500 = \"new_value\";"
    );
    assert_eq!(lines[3999], "// UPDATED_MARKER");
    assert_eq!(lines[4999], "export const line_5000 = 5000;");
    assert_eq!(
        fs::read_to_string(ws.path().join("created.ts")).expect("created"),
        "export const created = true;\n"
    );

    // Rollback restores exact original 5000-line file AND deletes created.ts!
    engine.restore_checkpoint(&cp.id).expect("rollback");
    assert_eq!(fs::read_to_string(ws.path().join("huge.ts")).unwrap(), big);
    assert!(!ws.path().join("created.ts").exists());
}

// ---------------------------------------------------------------------------
// 6. Mid-Stream SSE Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn cancel_mid_sse_stream_stops_promptly() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().unwrap().port();
    let server_handle = tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let _ = read_http_request(&mut socket).await;
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
            let _ = socket.write_all(head.as_bytes()).await;
            let frame =
                "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Partial \"}}]}\n\n";
            let chunk = format!("{:x}\r\n{}\r\n", frame.len(), frame);
            let _ = socket.write_all(chunk.as_bytes()).await;
            let _ = socket.flush().await;
            // Hold stream open until client cancels.
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &format!("http://127.0.0.1:{port}"),
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let cancel_bg = cancel.clone();

    let res = tokio::time::timeout(
        Duration::from_secs(5),
        run_agent_loop_v2(
            AgentLoopV2Request::new("cancel-1", "Long streaming task"),
            AgentLoopV2Context {
                engine: &engine,
                provider_config: &cfg,
                api_key: None,
                transport: &transport,
                mcp_manager: None,
                index_db_path: None,
                tool_host: None,
                session_store: None,
                cancel: &cancel,
                tool_approver: None,
                plan_approver: None,
                budget_approver: None,
            },
            move |ev| {
                if matches!(ev, AgentEvent::MessageDelta { .. }) {
                    cancel_bg.cancel();
                }
            },
        ),
    )
    .await
    .expect("must cancel promptly, not hang")
    .expect("cancelled result");

    assert!(res.cancelled);
    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, AgentEvent::Cancelled { .. }))
    );
    server_handle.abort();
}

// ---------------------------------------------------------------------------
// 7. Plan Mode State Machine (Hard-Block Writes -> Submit -> Revise -> Approve -> Execute)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn plan_mode_blocks_writes_requires_approval_supports_revision_then_executes() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("src.ts"), "export const x = 1;\n").expect("write");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            // In Plan Mode, model tries to sneak an edit_file AND run_command alongside read_file.
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "p-read", "type": "function", "function": { "name": "read_file", "arguments": "{\"path\":\"src.ts\"}" } },
                            { "index": 1, "id": "p-bad-edit", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"src.ts\",\"old_string\":\"1\",\"new_string\":\"99\"}" } },
                            { "index": 2, "id": "p-bad-cmd", "type": "function", "function": { "name": "run_command", "arguments": "{\"command\":\"echo\",\"args\":[\"nope\"]}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        1 => {
            // Model submits initial plan.
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "p-sub-1", "type": "function", "function": { "name": "submit_plan", "arguments": "{\"summary\":\"Update x to 2\",\"steps\":[{\"title\":\"Edit src.ts\"}]}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        2 => {
            // After user requests revision, model submits revised plan.
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "p-sub-2", "type": "function", "function": { "name": "submit_plan", "arguments": "{\"summary\":\"Update x to 2 and add comment\",\"steps\":[{\"title\":\"Edit src.ts with comment\"}]}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        3 => {
            // Now in Execute mode -> edit_file succeeds!
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "e-1", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"src.ts\",\"old_string\":\"export const x = 1;\",\"new_string\":\"// updated\\nexport const x = 2;\"}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Executed approved plan.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let tool_approvals = Arc::new(AtomicUsize::new(0));
    let tool_approvals_cb = Arc::clone(&tool_approvals);
    let tool_approver: AsyncToolApprover = Box::new(move |_call| {
        tool_approvals_cb.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { true })
    });

    let plan_calls = Arc::new(AtomicUsize::new(0));
    let plan_calls_cb = Arc::clone(&plan_calls);
    let plan_approver: AsyncPlanApprover = Box::new(move |_summary, _steps| {
        let idx = plan_calls_cb.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if idx == 0 {
                AgentPlanDecision::Revise {
                    feedback: "Please also add an explanatory comment".to_string(),
                }
            } else {
                AgentPlanDecision::Approve {
                    modified_steps: None,
                }
            }
        })
    });

    let mut req = AgentLoopV2Request::new("plan-1", "Update x in src.ts");
    req.mode = AgentMode::Plan;

    let res = run_agent_loop_v2(
        req,
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: Some(&tool_approver),
            plan_approver: Some(&plan_approver),
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("plan mode ok");

    assert_eq!(res.mode, AgentMode::Execute);
    assert_eq!(res.plan_state, AgentPlanState::Approved);
    assert!(res.blocked_tools.contains(&AgentToolKind::EditFile));
    assert!(res.blocked_tools.contains(&AgentToolKind::RunShellCommand));
    // Tool approver was ONLY called once (in Execute mode after plan approval, NEVER during Plan Mode)!
    assert_eq!(tool_approvals.load(Ordering::SeqCst), 1);
    assert_eq!(plan_calls.load(Ordering::SeqCst), 2);
    let cs = res.change_set.expect("changeset after plan approval");
    assert!(cs.files[0].proposed_content.contains("export const x = 2;"));

    // Verify tool list sent in Turn 0 omitted edit_file/write_file/run_command and included submit_plan!
    let reqs = server.captured().await;
    let req0_json = reqs[0].json();
    let turn0_tools: Vec<&str> = req0_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(turn0_tools.contains(&"submit_plan"));
    assert!(!turn0_tools.contains(&"edit_file"));
    assert!(!turn0_tools.contains(&"run_command"));

    // Turn 3 (after Plan Approval) MUST expose edit_file and omit submit_plan!
    let req3_json = reqs[3].json();
    let turn3_tools: Vec<&str> = req3_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(turn3_tools.contains(&"edit_file"));
    assert!(turn3_tools.contains(&"write_file"));
    assert!(!turn3_tools.contains(&"submit_plan"));
}

// ---------------------------------------------------------------------------
// 8. Budget Exceeded Pause + Extend AND > 8 Turns (No Fixed 8-Turn Limit)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn budget_exceeded_pauses_and_resumes_beyond_8_turns() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("note.txt"), "hello\n").expect("write");

    let server = FakeLlmServer::spawn(|turn, _req| {
        if turn < 10 {
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": format!("t-{turn}"),
                            "type": "function",
                            "function": { "name": "read_file", "arguments": "{\"path\":\"note.txt\"}" }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 100, "completion_tokens": 50, "total_tokens": 150 }
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        } else {
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Completed 11 turns cleanly!\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":20,\"total_tokens\":120}}\n\ndata: [DONE]\n\n".to_string()
        }
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let budget_prompts = Arc::new(AtomicUsize::new(0));
    let bp_cb = Arc::clone(&budget_prompts);
    let budget_approver: AsyncBudgetApprover = Box::new(move |_reason, _status| {
        bp_cb.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            AgentBudgetDecision::Extend {
                add_tokens: 5_000,
                add_cost_usd: None,
                add_duration_secs: None,
            }
        })
    });

    let mut req = AgentLoopV2Request::new("budget-10-turns", "Run more than 8 turns");
    req.budget = AgentBudgetConfig {
        max_tokens: 400, // Will be exceeded on turn 3 (450 tokens) -> triggers pause & extend!
        max_cost_usd: None,
        max_duration_secs: Some(60),
        context_window_override: None,
        compaction_trigger_ratio: None,
    };

    let res = run_agent_loop_v2(
        req,
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: Some(&budget_approver),
        },
        |_| {},
    )
    .await
    .expect("11 turns ok");

    assert!(!res.cancelled);
    assert_eq!(res.budget_status.turns, 11);
    assert_eq!(budget_prompts.load(Ordering::SeqCst), 1);
    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, AgentEvent::BudgetExceeded { .. }))
    );
    assert!(
        res.assistant_summary
            .contains("Completed 11 turns cleanly!")
    );
}

// ---------------------------------------------------------------------------
// 9. Context Compaction Preserving Stable Prefix & Protocol Validity
// ---------------------------------------------------------------------------

#[tokio::test]
async fn context_compaction_shrinks_old_tool_results_preserving_prefix_and_protocol() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("AGENTS.md"), "# Stable Root Prefix Rule\n").expect("agents");
    let big_body = "A".repeat(4_000);
    fs::write(ws.path().join("a.txt"), &big_body).expect("a");
    fs::write(ws.path().join("b.txt"), &big_body).expect("b");
    fs::write(ws.path().join("c.txt"), &big_body).expect("c");
    fs::write(ws.path().join("d.txt"), &big_body).expect("d");

    let server = FakeLlmServer::spawn(|turn, _req| {
        let files = ["a.txt", "b.txt", "c.txt", "d.txt"];
        if turn < files.len() {
            let f = files[turn];
            let id = format!("tu_{turn}");
            let input_json = format!("{{\"path\":\"{f}\"}}");
            format!(
                "event: message_start\ndata: {{\"type\":\"message_start\",\"message\":{{\"usage\":{{\"input_tokens\":50}}}}}}\n\n\
                 event: content_block_start\ndata: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"read_file\",\"input\":{{}}}}}}\n\n\
                 event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"input_json_delta\",\"partial_json\":{}}}}}\n\n\
                 event: content_block_stop\ndata: {{\"type\":\"content_block_stop\",\"index\":0}}\n\n\
                 event: message_delta\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"tool_use\"}},\"usage\":{{\"output_tokens\":20}}}}\n\n\
                 event: message_stop\ndata: {{\"type\":\"message_stop\"}}\n\n",
                serde_json::to_string(&input_json).unwrap()
            )
        } else {
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"Compacted cleanly.\"}}\n\n\
             event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
             event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":10}}\n\n\
             event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                .to_string()
        }
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::Anthropic,
        "claude-sonnet-5-5",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let mut req = AgentLoopV2Request::new("compact-1", "Read a, b, c, d");
    req.budget.context_window_override = Some(3_000);
    req.budget.compaction_trigger_ratio = Some(0.5);

    let res = run_agent_loop_v2(
        req,
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: Some("test-ant-key"),
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("compaction run ok");

    assert!(res.budget_status.compactions_count >= 1);
    assert!(res
        .events
        .iter()
        .any(|e| matches!(e, AgentEvent::ContextCompacted { compacted_blocks, .. } if *compacted_blocks >= 1)));

    let reqs = server.captured().await;
    assert_eq!(reqs.len(), 5);
    // Stable system prefix (system[0] & root AGENTS.md) stays byte-identical across all turns!
    let first_sys0 = reqs[0].json()["system"][0].clone();
    for r in &reqs {
        let body = r.json();
        assert_valid_anthropic_payload(&body);
        assert_eq!(body["system"][0], first_sys0);
    }
    // Last request must contain compacted marker on oldest tool result while keeping ID pairing!
    let last_body = reqs.last().unwrap().json();
    let oldest_tool_res = last_body["messages"][2]["content"][0]["content"]
        .as_str()
        .unwrap();
    assert!(oldest_tool_res.starts_with("[compacted tool output: read_file"));
}

// ---------------------------------------------------------------------------
// 10. Persistent Session Resume After Simulated Restart + Per-Message Rollback
// ---------------------------------------------------------------------------

#[tokio::test]
async fn session_persistence_resume_after_restart_and_per_message_rollback() {
    let ws = TempDir::new().expect("ws");
    let app_data = TempDir::new().expect("app_data");
    let hist_dir = app_data.path().join("local-history");
    let sessions_dir = app_data.path().join("agent-sessions");

    let original_code = "export const count = 1;\n";
    fs::write(ws.path().join("counter.ts"), original_code).expect("write");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": "r-edit-1",
                            "type": "function",
                            "function": { "name": "edit_file", "arguments": "{\"file_path\":\"counter.ts\",\"old_string\":\"count = 1\",\"new_string\":\"count = 2\"}" }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        1 => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Session step 1 done.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Resumed after restart cleanly.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let transport = AiHttpTransport::default();
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let cancel = CancellationHandle::new();
    let approver = approve_all();

    // --- Run 1 (before simulated restart) ---
    let cp_id = {
        let engine = AgentSessionEngine::new(ws.path(), &hist_dir, true, AgentApprovalPolicy::Ask)
            .expect("engine 1");
        let store = AgentSessionStore::new(&sessions_dir);

        let res1 = run_agent_loop_v2(
            AgentLoopV2Request::new("persist-sess-1", "Increment counter to 2"),
            AgentLoopV2Context {
                engine: &engine,
                provider_config: &cfg,
                api_key: None,
                transport: &transport,
                mcp_manager: None,
                index_db_path: None,
                tool_host: None,
                session_store: Some(&store),
                cancel: &cancel,
                tool_approver: Some(&approver),
                plan_approver: None,
                budget_approver: None,
            },
            |_| {},
        )
        .await
        .expect("run 1 ok");

        let mut cs = res1.change_set.expect("cs 1");
        cs.accept_all();
        let loaded = store
            .load_session(ws.path(), "persist-sess-1")
            .expect("loaded 1");
        let cp = engine
            .apply_change_set_with_metadata(
                &mut cs,
                Some("Before message 1 apply"),
                Some("persist-sess-1".to_string()),
                loaded.transcript.first().map(|t| t.id.clone()),
                Some(loaded.messages.len()),
                Some(loaded.transcript.len()),
            )
            .expect("apply 1");
        let mut updated_sess = loaded;
        updated_sess.checkpoints.push(cp.clone());
        store.save_session(&updated_sess).expect("save cp");
        assert_eq!(
            fs::read_to_string(ws.path().join("counter.ts")).unwrap(),
            "export const count = 2;\n"
        );
        cp.id
    };

    // --- Simulated Restart: brand new Engine & Store pointing at the same app_data dir! ---
    let engine2 = AgentSessionEngine::new(ws.path(), &hist_dir, true, AgentApprovalPolicy::Ask)
        .expect("engine 2 after restart");
    let store2 = AgentSessionStore::new(&sessions_dir);

    let list = store2.list_sessions(ws.path()).expect("list after restart");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "persist-sess-1");

    let resumed = store2
        .load_session(ws.path(), "persist-sess-1")
        .expect("load after restart");
    let msg_count_before_followup = resumed.messages.len();
    assert!(!resumed.transcript.is_empty());

    // Resume with follow-up prompt after restart!
    let mut follow_req = AgentLoopV2Request::new("persist-sess-1", "Follow-up after restart");
    follow_req.resume_session = Some(resumed);
    let res2 = run_agent_loop_v2(
        follow_req,
        AgentLoopV2Context {
            engine: &engine2,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: Some(&store2),
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("resume run ok");
    assert!(
        res2.assistant_summary
            .contains("Resumed after restart cleanly.")
    );

    let after_resume = store2
        .load_session(ws.path(), "persist-sess-1")
        .expect("load post-resume");
    assert!(after_resume.messages.len() > msg_count_before_followup);

    // Rollback to message checkpoint after restart -> restores disk file AND rewinds transcript/messages!
    let rb = store2
        .rollback_to_checkpoint(&engine2, Some("persist-sess-1"), &cp_id)
        .expect("rollback across restart");
    assert_eq!(rb.restored_files, 1);
    assert_eq!(
        fs::read_to_string(ws.path().join("counter.ts")).unwrap(),
        original_code
    );
    let rewound = rb.session.expect("rewound session");
    assert_eq!(rewound.messages.len(), msg_count_before_followup);
}

// ---------------------------------------------------------------------------
// 11. Subagent `task` Tool (Isolated Context + Compact Summary)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn subagent_task_tool_runs_isolated_context_and_returns_compact_summary() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(
        ws.path().join("secret_design.txt"),
        "Architecture: layered crates\n",
    )
    .expect("write");

    let server = FakeLlmServer::spawn(|_turn, req| {
        if req.body.contains("research subagent") {
            // Child subagent loop!
            if !req.body.contains("Architecture: layered crates") {
                let p = json!({
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "role": "assistant",
                            "tool_calls": [{
                                "index": 0,
                                "id": "sub-read-1",
                                "type": "function",
                                "function": { "name": "read_file", "arguments": "{\"path\":\"secret_design.txt\"}" }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": { "prompt_tokens": 30, "completion_tokens": 10, "total_tokens": 40 }
                });
                format!("data: {p}\n\ndata: [DONE]\n\n")
            } else {
                "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Subagent summary: layered crates.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":10,\"total_tokens\":50}}\n\ndata: [DONE]\n\n".to_string()
            }
        } else if !req.body.contains("Subagent summary: layered crates.") {
            // Parent Turn 1: delegate to `task` subagent
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": "parent-task-1",
                            "type": "function",
                            "function": { "name": "task", "arguments": "{\"prompt\":\"Inspect secret_design.txt and summarize\"}" }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 50, "completion_tokens": 15, "total_tokens": 65 }
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        } else {
            // Parent Turn 2: consume compact subagent result
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Parent completed using subagent summary.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":70,\"completion_tokens\":12,\"total_tokens\":82}}\n\ndata: [DONE]\n\n".to_string()
        }
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new(
            "sub-parent-1",
            "PARENT_SECRET_CONTEXT_MARKER summarize design",
        ),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: None,
            session_store: None,
            cancel: &cancel,
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("subagent parent ok");

    assert!(
        res.assistant_summary
            .contains("Parent completed using subagent summary.")
    );
    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, AgentEvent::SubagentCompleted { .. }))
    );

    let reqs = server.captured().await;
    // Verify child requests NEVER leaked parent's conversation context!
    let child_reqs: Vec<&CapturedReq> = reqs
        .iter()
        .filter(|r| r.body.contains("research subagent"))
        .collect();
    assert_eq!(child_reqs.len(), 2);
    for cr in child_reqs {
        assert!(!cr.body.contains("PARENT_SECRET_CONTEXT_MARKER"));
    }
}

// ---------------------------------------------------------------------------
// 12. Background Sandboxed `run_command` + `get_command_output` + IDE Tools + `grep`/`glob`
// ---------------------------------------------------------------------------

struct FullMockIdeHost;

impl AgentToolHost for FullMockIdeHost {
    fn get_diagnostics<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        let p = rel_path.unwrap_or("workspace").to_string();
        Box::pin(async move { Ok(format!("{p}:1:1 warning unused variable")) })
    }

    fn find_references<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        _include_declaration: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        let out = format!("{rel_path}:{line}:{column}\nsrc/caller.ts:4:10");
        Box::pin(async move { Ok(out) })
    }

    fn go_to_definition<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: &'a str,
        _line: u32,
        _column: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move { Ok("src/math.ts:1:17".to_string()) })
    }

    fn rename_symbol<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: &'a str,
        _line: u32,
        _column: u32,
        new_name: &'a str,
    ) -> HostFuture<'a, Result<Vec<HostFileEdit>, String>> {
        let proposed = format!("export function {new_name}() {{ return 42; }}\n");
        Box::pin(async move {
            Ok(vec![HostFileEdit {
                file_path: "src/math.ts".to_string(),
                original_content: "export function answer() { return 42; }\n".to_string(),
                proposed_content: proposed,
            }])
        })
    }

    fn run_tests<'a>(
        &'a self,
        _workspace_root: &'a Path,
        filter: Option<&'a str>,
        _file_path: Option<&'a str>,
        _framework: Option<&'a str>,
        _cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        let f = filter.unwrap_or("all").to_string();
        Box::pin(async move { Ok(format!("dc-test ({f}): 2 passed, 0 failed")) })
    }

    fn git_status<'a>(
        &'a self,
        _workspace_root: &'a Path,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move { Ok("branch: main\nM src/math.ts".to_string()) })
    }

    fn git_diff<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: Option<&'a str>,
        _staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(
            async move { Ok("diff --git a/src/math.ts b/src/math.ts\n+const ok = 1;".to_string()) },
        )
    }
}

#[tokio::test]
async fn ide_tools_grep_glob_and_sandboxed_background_command_output() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir");
    fs::write(
        ws.path().join("src/math.ts"),
        "export function answer() { return 42; }\n",
    )
    .expect("write");

    let bg_job_id_holder: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let bg_holder_srv = Arc::clone(&bg_job_id_holder);

    let server = FakeLlmServer::spawn(move |turn, req| match turn {
        0 => {
            // Exercise grep, glob, all read IDE tools, rename_symbol, run_tests, and background run_command!
            let bg_cmd = if cfg!(windows) {
                json!({ "command": "cmd.exe", "args": ["/C", "echo", "BG_SANDBOX_OK"], "background": true })
            } else {
                json!({ "command": "/bin/sh", "args": ["-c", "echo BG_SANDBOX_OK"], "background": true })
            };
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "t-grep", "type": "function", "function": { "name": "grep", "arguments": "{\"pattern\":\"return \\\\d+\",\"glob\":\"**/*.ts\"}" } },
                            { "index": 1, "id": "t-glob", "type": "function", "function": { "name": "glob", "arguments": "{\"pattern\":\"**/*.ts\"}" } },
                            { "index": 2, "id": "t-diag", "type": "function", "function": { "name": "get_diagnostics", "arguments": "{\"path\":\"src/math.ts\"}" } },
                            { "index": 3, "id": "t-refs", "type": "function", "function": { "name": "find_references", "arguments": "{\"path\":\"src/math.ts\",\"line\":1,\"column\":17}" } },
                            { "index": 4, "id": "t-def", "type": "function", "function": { "name": "go_to_definition", "arguments": "{\"path\":\"src/math.ts\",\"line\":1,\"column\":17}" } },
                            { "index": 5, "id": "t-gstat", "type": "function", "function": { "name": "git_status", "arguments": "{}" } },
                            { "index": 6, "id": "t-gdiff", "type": "function", "function": { "name": "git_diff", "arguments": "{}" } },
                            { "index": 7, "id": "t-ren", "type": "function", "function": { "name": "rename_symbol", "arguments": "{\"path\":\"src/math.ts\",\"line\":1,\"column\":17,\"new_name\":\"getAnswer\"}" } },
                            { "index": 8, "id": "t-tests", "type": "function", "function": { "name": "run_tests", "arguments": "{\"filter\":\"math\"}" } },
                            { "index": 9, "id": "t-bg", "type": "function", "function": { "name": "run_command", "arguments": bg_cmd.to_string() } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        1 => {
            // Extract jobId from Turn 1 tool output and poll via get_command_output!
            let parsed = req.json();
            let tool_msgs = parsed["messages"].as_array().unwrap();
            let bg_msg = tool_msgs
                .iter()
                .find(|m| m["tool_call_id"] == "t-bg")
                .and_then(|m| m["content"].as_str())
                .unwrap_or("{}");
            let job_id = serde_json::from_str::<Value>(bg_msg)
                .ok()
                .and_then(|v| v["jobId"].as_str().map(ToOwned::to_owned))
                .unwrap_or_else(|| "bg-1".to_string());
            if let Ok(mut g) = bg_holder_srv.try_lock() {
                *g = Some(job_id.clone());
            }
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": "t-bg-out",
                            "type": "function",
                            "function": { "name": "get_command_output", "arguments": json!({ "job_id": job_id, "wait_ms": 3000 }).to_string() }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"All IDE tools and background sandbox command succeeded.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let approver = approve_all();
    let host = FullMockIdeHost;

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new("ide-tools-1", "Run all IDE tools and background command"),
        AgentLoopV2Context {
            engine: &engine,
            provider_config: &cfg,
            api_key: None,
            transport: &transport,
            mcp_manager: None,
            index_db_path: None,
            tool_host: Some(&host),
            session_store: None,
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("ide tools run ok");

    assert!(!res.cancelled);
    // rename_symbol staged into Diff Review Queue!
    let cs = res.change_set.expect("rename staged in review queue");
    assert!(
        cs.files[0]
            .proposed_content
            .contains("export function getAnswer()")
    );

    let reqs = server.captured().await;
    assert_eq!(reqs.len(), 3);
    assert!(
        reqs[1]
            .body
            .contains("src/math.ts:1: export function answer()")
    );
    assert!(reqs[1].body.contains("dc-test (math): 2 passed, 0 failed"));
    assert!(reqs[1].body.contains("branch: main"));
    assert!(reqs[2].body.contains("BG_SANDBOX_OK"));
    assert!(bg_job_id_holder.lock().await.is_some());
}
