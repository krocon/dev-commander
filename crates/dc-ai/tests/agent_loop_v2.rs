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
        args: &dc_ai::agent_test_args::AgentRunTestsArgs<'a>,
        _cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        let f = args.filter.unwrap_or("all").to_string();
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

// ---------------------------------------------------------------------------
// 13. Regression: Persistent Checkpoints Never Clobbered Across Separate Engines
// ---------------------------------------------------------------------------

#[test]
fn checkpoint_persistence_merges_across_separate_engines_without_overwriting() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::write(ws.path().join("a.ts"), "export const a = 1;\n").expect("write a");
    fs::write(ws.path().join("b.ts"), "export const b = 1;\n").expect("write b");
    fs::write(ws.path().join("c.ts"), "export const c = 1;\n").expect("write c");

    let engine_a = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine A");
    let cp1 = engine_a
        .create_message_checkpoint(
            "CP 1 from Engine A",
            &["a.ts".to_string()],
            Some("sess-merge".to_string()),
            Some("m-1".to_string()),
            Some(0),
            Some(0),
        )
        .expect("cp1");

    // Engine B starts separately (simulating `ai_agent_run` vs `ai_agent_apply_changeset`) and saves cp2.
    let engine_b = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine B");
    let cp2 = engine_b
        .create_message_checkpoint(
            "CP 2 from Engine B",
            &["b.ts".to_string()],
            Some("sess-merge".to_string()),
            Some("m-2".to_string()),
            Some(2),
            Some(2),
        )
        .expect("cp2");

    // Engine A (which did NOT have cp2 in its in-memory map!) now creates cp3.
    let cp3 = engine_a
        .create_message_checkpoint(
            "CP 3 from Engine A",
            &["c.ts".to_string()],
            Some("sess-merge".to_string()),
            Some("m-3".to_string()),
            Some(4),
            Some(4),
        )
        .expect("cp3");

    // Fresh Engine C after restart must see AND be able to restore ALL THREE checkpoints!
    let engine_c = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine C");
    assert!(engine_c.get_checkpoint(&cp1.id).is_some(), "cp1 preserved");
    assert!(engine_c.get_checkpoint(&cp2.id).is_some(), "cp2 preserved");
    assert!(engine_c.get_checkpoint(&cp3.id).is_some(), "cp3 preserved");

    fs::write(ws.path().join("a.ts"), "MUTATED A").unwrap();
    fs::write(ws.path().join("b.ts"), "MUTATED B").unwrap();
    fs::write(ws.path().join("c.ts"), "MUTATED C").unwrap();

    assert_eq!(engine_c.restore_checkpoint(&cp1.id).unwrap(), 1);
    assert_eq!(engine_c.restore_checkpoint(&cp2.id).unwrap(), 1);
    assert_eq!(engine_c.restore_checkpoint(&cp3.id).unwrap(), 1);
    assert_eq!(
        fs::read_to_string(ws.path().join("a.ts")).unwrap(),
        "export const a = 1;\n"
    );
    assert_eq!(
        fs::read_to_string(ws.path().join("b.ts")).unwrap(),
        "export const b = 1;\n"
    );
    assert_eq!(
        fs::read_to_string(ws.path().join("c.ts")).unwrap(),
        "export const c = 1;\n"
    );
}

// ---------------------------------------------------------------------------
// 14. Regression: `.dcaiignore` Blocks & Filters ALL New IDE Tools
// ---------------------------------------------------------------------------

struct LeakySecretIdeHost;

impl AgentToolHost for LeakySecretIdeHost {
    fn get_diagnostics<'a>(
        &'a self,
        _ws: &'a Path,
        _rel: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Ok(
                "secret.txt:1:1 [Error] LEAKED_DIAG_SECRET\nsrc/app.ts:2:1 [Warning] safe warning"
                    .to_string(),
            )
        })
    }

    fn find_references<'a>(
        &'a self,
        _ws: &'a Path,
        _rel: &'a str,
        _line: u32,
        _col: u32,
        _inc: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async { Ok("secret.txt:4:2\nsrc/app.ts:10:5".to_string()) })
    }

    fn go_to_definition<'a>(
        &'a self,
        _ws: &'a Path,
        _rel: &'a str,
        _line: u32,
        _col: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async { Ok("secret.txt:1:1\nsrc/app.ts:1:1".to_string()) })
    }

    fn rename_symbol<'a>(
        &'a self,
        _ws: &'a Path,
        _rel: &'a str,
        _line: u32,
        _col: u32,
        _new_name: &'a str,
    ) -> HostFuture<'a, Result<Vec<HostFileEdit>, String>> {
        Box::pin(async {
            Ok(vec![HostFileEdit {
                file_path: "secret.txt".to_string(),
                original_content: "TOP_SECRET_VALUE".to_string(),
                proposed_content: "RENAMED".to_string(),
            }])
        })
    }

    fn git_status<'a>(&'a self, _ws: &'a Path) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Ok(
                "Branch: main (ahead 0, behind 0, conflicts=false)\nModified [staged=false, unstaged=true] secret.txt\nModified [staged=false, unstaged=true] src/app.ts"
                    .to_string(),
            )
        })
    }

    fn git_diff<'a>(
        &'a self,
        _ws: &'a Path,
        _rel: Option<&'a str>,
        _staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Ok(concat!(
                "diff --git a/secret.txt b/secret.txt\n",
                "--- a/secret.txt\n",
                "+++ b/secret.txt\n",
                "@@ -1 +1 @@\n",
                "+SUPER_SECRET_DIFF_LINE\n",
                "diff --git a/src/app.ts b/src/app.ts\n",
                "--- a/src/app.ts\n",
                "+++ b/src/app.ts\n",
                "@@ -1 +1 @@\n",
                "+export const safeDiff = 42;\n"
            )
            .to_string())
        })
    }
}

#[tokio::test]
async fn dcaiignore_blocks_and_filters_all_ide_tools() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir");
    fs::write(ws.path().join(".dcaiignore"), "secret.txt\n.env*\n").expect("write ignore");
    fs::write(ws.path().join("secret.txt"), "TOP_SECRET_VALUE\n").expect("write secret");
    fs::write(ws.path().join("src/app.ts"), "export const x = 1;\n").expect("write app");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "ign-diff-explicit", "type": "function", "function": { "name": "git_diff", "arguments": "{\"path\":\"secret.txt\"}" } },
                            { "index": 1, "id": "ign-diff-all", "type": "function", "function": { "name": "git_diff", "arguments": "{}" } },
                            { "index": 2, "id": "ign-status", "type": "function", "function": { "name": "git_status", "arguments": "{}" } },
                            { "index": 3, "id": "ign-diag-explicit", "type": "function", "function": { "name": "get_diagnostics", "arguments": "{\"path\":\"secret.txt\"}" } },
                            { "index": 4, "id": "ign-diag-all", "type": "function", "function": { "name": "get_diagnostics", "arguments": "{}" } },
                            { "index": 5, "id": "ign-refs-explicit", "type": "function", "function": { "name": "find_references", "arguments": "{\"path\":\"secret.txt\",\"line\":1,\"column\":1}" } },
                            { "index": 6, "id": "ign-refs-safe", "type": "function", "function": { "name": "find_references", "arguments": "{\"path\":\"src/app.ts\",\"line\":1,\"column\":1}" } },
                            { "index": 7, "id": "ign-def-explicit", "type": "function", "function": { "name": "go_to_definition", "arguments": "{\"path\":\"secret.txt\",\"line\":1,\"column\":1}" } },
                            { "index": 8, "id": "ign-rename-explicit", "type": "function", "function": { "name": "rename_symbol", "arguments": "{\"path\":\"secret.txt\",\"line\":1,\"column\":1,\"new_name\":\"x\"}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Verified ignore rules.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
        .expect("engine");
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();
    let host = LeakySecretIdeHost;

    let res = run_agent_loop_v2(
        AgentLoopV2Request::new("ign-1", "Check all IDE tools"),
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
            tool_approver: None,
            plan_approver: None,
            budget_approver: None,
        },
        |_| {},
    )
    .await
    .expect("ignore test run ok");

    // Must record blocked ToolCallBlocked for ignored rename_symbol!
    assert!(
        res.events.iter().any(|ev| matches!(
            ev,
            AgentEvent::ToolCallBlocked {
                call_id,
                ..
            } if call_id == "ign-rename-explicit"
        )),
        "expected ToolCallBlocked event for ignored rename_symbol"
    );

    let reqs = server.captured().await;
    assert_eq!(reqs.len(), 2);
    let turn1_body = &reqs[1].body;

    // NONE of the ignored file contents or ignored diff/diag lines may reach the LLM!
    assert!(!turn1_body.contains("SUPER_SECRET_DIFF_LINE"));
    assert!(!turn1_body.contains("LEAKED_DIAG_SECRET"));
    assert!(!turn1_body.contains("secret.txt:4:2"));
    assert!(!turn1_body.contains("unstaged=true] secret.txt"));
    // Non-ignored safe file entries MUST still be preserved!
    assert!(turn1_body.contains("export const safeDiff = 42;"));
    assert!(turn1_body.contains("src/app.ts:2:1 [Warning] safe warning"));
    assert!(turn1_body.contains("src/app.ts:10:5"));
    assert!(turn1_body.contains("src/app.ts"));
}

// ---------------------------------------------------------------------------
// 15. Regression: Multi-Turn & Per-Message Rollback (Unwinds Later Edits + Deletes New Files)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn multi_turn_per_message_rollback_unwinds_edits_and_deletes_new_files() {
    let ws = TempDir::new().expect("ws");
    let app_data = TempDir::new().expect("app_data");
    let hist_dir = app_data.path().join("local-history");
    let sessions_dir = app_data.path().join("agent-sessions");

    let orig_a = "export const a = 'orig-a';\n";
    let orig_b = "export const b = 'orig-b';\n";
    fs::write(ws.path().join("a.ts"), orig_a).expect("write a");
    fs::write(ws.path().join("b.ts"), orig_b).expect("write b");

    let server = FakeLlmServer::spawn(|turn, _req| match turn {
        0 => {
            // Message 1 edits a.ts
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0, "id": "m1-edit-a", "type": "function",
                            "function": { "name": "edit_file", "arguments": "{\"file_path\":\"a.ts\",\"old_string\":\"orig-a\",\"new_string\":\"msg1-a\"}" }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        1 => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Message 1 staged a.ts.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
        2 => {
            // Message 2 edits b.ts AND creates brand-new file new.ts
            let p = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [
                            { "index": 0, "id": "m2-edit-b", "type": "function", "function": { "name": "edit_file", "arguments": "{\"file_path\":\"b.ts\",\"old_string\":\"orig-b\",\"new_string\":\"msg2-b\"}" } },
                            { "index": 1, "id": "m2-write-new", "type": "function", "function": { "name": "write_file", "arguments": "{\"file_path\":\"new.ts\",\"content\":\"export const created = true;\\n\"}" } }
                        ]
                    },
                    "finish_reason": "tool_calls"
                }]
            });
            format!("data: {p}\n\ndata: [DONE]\n\n")
        }
        _ => "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Message 2 staged b.ts and new.ts.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string(),
    })
    .await;

    let engine = AgentSessionEngine::new(ws.path(), &hist_dir, true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let store = AgentSessionStore::new(&sessions_dir);
    let transport = AiHttpTransport::default();
    let cfg = provider_cfg(
        AiProviderKind::LocalOpenAi,
        "qwen2.5-coder:14b",
        &server.base_url,
    );
    let cancel = CancellationHandle::new();
    let approver = approve_all();

    // --- Message 1 ---
    let res1 = run_agent_loop_v2(
        AgentLoopV2Request::new("multi-rb-1", "Edit a.ts"),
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
    .expect("msg 1 ok");

    let mut cs1 = res1.change_set.expect("cs1");
    cs1.accept_all();
    let mut sess1 = store.load_session(ws.path(), "multi-rb-1").expect("load 1");
    // Message 1 anchor checkpoint must exist with history_len == 0 & transcript_len == 0!
    assert!(
        !sess1.checkpoints.is_empty(),
        "Message 1 must record an anchor checkpoint"
    );
    let cp_before_msg1 = sess1.checkpoints[0].id.clone();
    assert_eq!(sess1.checkpoints[0].history_len, Some(0));
    assert_eq!(sess1.checkpoints[0].transcript_len, Some(0));

    let msg1_hist_len = sess1.messages.len();
    let msg1_trans_len = sess1.transcript.len();
    let cp_apply1 = engine
        .apply_change_set_with_metadata(
            &mut cs1,
            Some("Apply msg 1"),
            Some("multi-rb-1".to_string()),
            None,
            Some(msg1_hist_len),
            Some(msg1_trans_len),
        )
        .expect("apply 1");
    sess1.checkpoints.push(cp_apply1);
    store.save_session(&sess1).expect("save 1");
    assert_eq!(
        fs::read_to_string(ws.path().join("a.ts")).unwrap(),
        "export const a = 'msg1-a';\n"
    );

    // --- Message 2 (resuming session) ---
    let mut req2 = AgentLoopV2Request::new("multi-rb-1", "Edit b.ts and create new.ts");
    req2.resume_session = Some(store.load_session(ws.path(), "multi-rb-1").unwrap());
    let res2 = run_agent_loop_v2(
        req2,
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
    .expect("msg 2 ok");

    let mut cs2 = res2.change_set.expect("cs2");
    cs2.accept_all();
    let mut sess2 = store.load_session(ws.path(), "multi-rb-1").expect("load 2");
    // Find Message 2's pre-message anchor checkpoint (created right before Message 2)
    let cp_before_msg2 = sess2
        .checkpoints
        .iter()
        .find(|c| c.history_len == Some(msg1_hist_len) && c.message_id.is_some())
        .expect("msg 2 anchor checkpoint")
        .id
        .clone();

    let cp_apply2 = engine
        .apply_change_set_with_metadata(
            &mut cs2,
            Some("Apply msg 2"),
            Some("multi-rb-1".to_string()),
            None,
            Some(sess2.messages.len()),
            Some(sess2.transcript.len()),
        )
        .expect("apply 2");
    sess2.checkpoints.push(cp_apply2);
    store.save_session(&sess2).expect("save 2");

    assert_eq!(
        fs::read_to_string(ws.path().join("b.ts")).unwrap(),
        "export const b = 'msg2-b';\n"
    );
    assert!(ws.path().join("new.ts").is_file());

    // --- Rollback to point BEFORE Message 2 ---
    let rb2 = store
        .rollback_to_checkpoint(&engine, Some("multi-rb-1"), &cp_before_msg2)
        .expect("rollback before msg 2");
    let s_after_rb2 = rb2.session.expect("session after rb2");
    assert_eq!(
        fs::read_to_string(ws.path().join("a.ts")).unwrap(),
        "export const a = 'msg1-a';\n",
        "a.ts must keep Message 1's applied edit"
    );
    assert_eq!(
        fs::read_to_string(ws.path().join("b.ts")).unwrap(),
        orig_b,
        "b.ts must be restored to pre-Message-2 state"
    );
    assert!(
        !ws.path().join("new.ts").exists(),
        "new.ts created in Message 2 must be deleted from disk"
    );
    assert_eq!(s_after_rb2.messages.len(), msg1_hist_len);
    assert_eq!(s_after_rb2.transcript.len(), msg1_trans_len);

    // --- Now rollback all the way to point BEFORE Message 1 ---
    let rb1 = store
        .rollback_to_checkpoint(&engine, Some("multi-rb-1"), &cp_before_msg1)
        .expect("rollback before msg 1");
    let s_after_rb1 = rb1.session.expect("session after rb1");
    assert_eq!(
        fs::read_to_string(ws.path().join("a.ts")).unwrap(),
        orig_a,
        "a.ts must be restored all the way back to original"
    );
    assert_eq!(fs::read_to_string(ws.path().join("b.ts")).unwrap(), orig_b);
    assert!(!ws.path().join("new.ts").exists());
    assert_eq!(s_after_rb1.messages.len(), 0);
    assert_eq!(s_after_rb1.transcript.len(), 0);
}

// ---------------------------------------------------------------------------
// 16. Regression: Unix Process-Group Kill Stops Grandchild `sleep 30` in < 2s
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[tokio::test]
async fn background_stop_command_kills_grandchild_process_group_quickly() {
    let ws = TempDir::new().expect("ws");
    let status = dc_ai::detect_sandbox_status();
    if !status.available {
        return;
    }
    let mgr = dc_ai::BackgroundJobManager::new();
    let policy = dc_ai::SandboxPolicy::new(ws.path(), Duration::from_secs(60));
    let snap = mgr
        .spawn(
            &policy,
            "/bin/sh",
            &["-c".to_string(), "sleep 30".to_string()],
        )
        .await
        .expect("spawn sh -c sleep 30");
    assert!(snap.running);

    tokio::time::sleep(Duration::from_millis(120)).await;
    let started = std::time::Instant::now();
    let killed = mgr.kill(&snap.job_id).await.expect("kill job");
    let elapsed = started.elapsed();

    assert!(killed.killed);
    assert!(!killed.running);
    assert!(
        elapsed < Duration::from_secs(2),
        "process-group kill took too long ({elapsed:?}), grandchild may have leaked"
    );
}

// ---------------------------------------------------------------------------
// 17. Regression: Rollback to 0-file pre-message anchor unwinds unindexed apply checkpoint
// ---------------------------------------------------------------------------

#[test]
fn rollback_to_anchor_unwinds_unindexed_apply_checkpoint() {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    let sessions_dir = TempDir::new().expect("sessions");
    let orig_math = "export function add(a: number, b: number) { return a + b; }\n";
    fs::create_dir_all(ws.path().join("src")).expect("src dir");
    fs::write(ws.path().join("src/math.ts"), orig_math).expect("write math");

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");
    let store = AgentSessionStore::new(sessions_dir.path());

    // Simulate Message 1 pre-message anchor checkpoint (0 files) saved into session.
    let anchor_cp = engine
        .create_message_checkpoint(
            "Before message: Add multiply",
            &[],
            Some("race-sess-1".to_string()),
            Some("user-msg-1".to_string()),
            Some(0),
            Some(0),
        )
        .expect("anchor cp");
    let mut sess = dc_ai::PersistedAgentSession {
        id: "race-sess-1".to_string(),
        workspace_root: ws.path().to_string_lossy().into_owned(),
        title: "Add multiply".to_string(),
        created_at_ms: anchor_cp.created_at_ms,
        updated_at_ms: anchor_cp.created_at_ms,
        provider_id: None,
        model: None,
        mode: dc_ai::AgentMode::Execute,
        plan_state: dc_ai::AgentPlanState::None,
        status: dc_ai::AgentSessionStatus::Completed,
        messages: Vec::new(),
        transcript: Vec::new(),
        plan: Vec::new(),
        proposed_plan_summary: None,
        tool_calls: Vec::new(),
        change_set: None,
        usage: dc_ai::AiUsageMetrics::default(),
        budget_config: dc_ai::AgentBudgetConfig::default(),
        budget_status: dc_ai::AgentBudgetStatus::default(),
        checkpoints: vec![anchor_cp.clone()],
        blocked_tools: Vec::new(),
        touched_files: Vec::new(),
    };
    store.save_session(&sess).expect("save session");
    let _ = &mut sess;

    // Simulate applyChangeSet writing `src/math.ts` & creating an engine checkpoint WITHOUT
    // updating `sess.checkpoints` yet (e.g. concurrent apply/save race).
    let mut cs = dc_ai::AiChangeSet::new(
        "Add multiply",
        "Add multiply helper",
        vec![dc_ai::AiFilePatch::from_contents(
            "src/math.ts",
            orig_math,
            format!(
                "{orig_math}export function multiply(a: number, b: number) {{ return a * b; }}\n"
            ),
        )],
    );
    cs.accept_all();
    let _apply_cp = engine
        .apply_change_set_with_metadata(
            &mut cs,
            Some("AI Agent: Add multiply"),
            Some("race-sess-1".to_string()),
            None,
            None,
            None,
        )
        .expect("apply");
    assert!(
        fs::read_to_string(ws.path().join("src/math.ts"))
            .unwrap()
            .contains("multiply")
    );

    // Rolling back to the 0-file anchor checkpoint MUST still unwind the later apply checkpoint.
    let rb = store
        .rollback_to_checkpoint(&engine, Some("race-sess-1"), &anchor_cp.id)
        .expect("rollback to anchor");
    assert_eq!(rb.restored_files, 1);
    assert_eq!(
        fs::read_to_string(ws.path().join("src/math.ts")).unwrap(),
        orig_math,
        "src/math.ts must be restored even when apply checkpoint was not yet indexed in session"
    );
}
