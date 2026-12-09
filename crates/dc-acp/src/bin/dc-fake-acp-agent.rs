//! Repo-local deterministic ACP v1 Fake Agent binary (`dc-fake-acp-agent`)
//! built with the official `agent-client-protocol` Rust SDK (`Agent.v1()`).
//!
//! Used by Rust integration tests (`crates/dc-acp/tests/`) and real Tauri Desktop E2E
//! tests (`e2e/desktop/acp-host.spec.ts`) to exercise genuine ACP JSON-RPC 2.0 over stdio
//! without paid API calls.

use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, AvailableCommand, AvailableCommandsUpdate, CancelNotification, ContentBlock,
    ContentChunk, Cost, CreateTerminalRequest, CurrentModeUpdate, Diff, Implementation,
    InitializeRequest, InitializeResponse, KillTerminalRequest, LoadSessionRequest,
    LoadSessionResponse, McpCapabilities, NewSessionRequest, NewSessionResponse, PermissionOption,
    PermissionOptionKind, Plan, PlanEntry, PlanEntryPriority, PlanEntryStatus, PromptCapabilities,
    PromptRequest, PromptResponse, ReadTextFileRequest, ReleaseTerminalRequest,
    RequestPermissionOutcome, RequestPermissionRequest, SessionConfigOption,
    SessionConfigOptionCategory, SessionConfigSelectOption, SessionMode, SessionModeState,
    SessionNotification, SessionUpdate, SetSessionConfigOptionRequest,
    SetSessionConfigOptionResponse, SetSessionModeRequest, SetSessionModeResponse, StopReason,
    Terminal, TerminalOutputRequest, TextContent, ToolCall, ToolCallContent, ToolCallLocation,
    ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind, UsageUpdate,
    WaitForTerminalExitRequest, WriteTextFileRequest,
};
use agent_client_protocol::{Agent, ByteStreams, Client};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Mutex;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

#[derive(Default)]
struct AgentState {
    cwd: PathBuf,
    mcp_names: Vec<String>,
    current_mode: String,
    current_model: String,
    loaded_history: Vec<String>,
}

fn build_config_options(current_model: &str) -> Vec<SessionConfigOption> {
    vec![
        SessionConfigOption::select(
            "model",
            "Model",
            current_model.to_string(),
            vec![
                SessionConfigSelectOption::new("fake-model-fast", "Fake Model Fast"),
                SessionConfigSelectOption::new("fake-model-pro", "Fake Model Pro"),
            ],
        )
        .category(SessionConfigOptionCategory::Model)
        .description("Model exposed by dc-fake-acp-agent"),
    ]
}

fn build_modes(current_mode: &str) -> SessionModeState {
    SessionModeState::new(
        current_mode.to_string(),
        vec![
            SessionMode::new("code", "Code").description("Edit and run tools"),
            SessionMode::new("ask", "Ask").description("Read-only analysis"),
            SessionMode::new("architect", "Architect").description("Planning mode"),
        ],
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("[dc-fake-acp-agent] booting ACP v1 stdio agent");

    let state = Arc::new(Mutex::new(AgentState {
        cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
        mcp_names: Vec::new(),
        current_mode: "code".to_string(),
        current_model: "fake-model-fast".to_string(),
        loaded_history: Vec::new(),
    }));
    let cancel_flag = Arc::new(AtomicBool::new(false));

    let st_new = Arc::clone(&state);
    let st_load = Arc::clone(&state);
    let st_mode = Arc::clone(&state);
    let st_cfg = Arc::clone(&state);
    let st_prompt = Arc::clone(&state);
    let cancel_on_notif = Arc::clone(&cancel_flag);
    let cancel_on_prompt = Arc::clone(&cancel_flag);

    let transport = ByteStreams::new(
        tokio::io::stdout().compat_write(),
        tokio::io::stdin().compat(),
    );

    Agent
        .v1()
        .name("dc-fake-acp-agent")
        .on_receive_request(
            async move |init: InitializeRequest, responder, _cx| {
                let caps = AgentCapabilities::new()
                    .load_session(true)
                    .prompt_capabilities(
                        PromptCapabilities::new()
                            .embedded_context(true)
                            .image(true),
                    )
                    .mcp_capabilities(McpCapabilities::new().http(true).sse(true));
                responder.respond(
                    InitializeResponse::new(init.protocol_version)
                        .agent_capabilities(caps)
                        .agent_info(
                            Implementation::new("dc-fake-acp-agent", "1.0.0")
                                .title("Dev Commander Fake ACP Agent"),
                        ),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: NewSessionRequest, responder, cx| {
                let mut st = st_new.lock().await;
                st.cwd = req.cwd.clone();
                st.mcp_names = req
                    .mcp_servers
                    .iter()
                    .map(|s| match s {
                        agent_client_protocol::v1::schema::McpServer::Stdio(x) => x.name.clone(),
                        agent_client_protocol::v1::schema::McpServer::Http(x) => x.name.clone(),
                        agent_client_protocol::v1::schema::McpServer::Sse(x) => x.name.clone(),
                        _ => "unknown".to_string(),
                    })
                    .collect();
                let mode_state = build_modes(&st.current_mode);
                let cfg_opts = build_config_options(&st.current_model);
                drop(st);

                let session_id = "fake-acp-sess-1";
                let _ = cx.send_notification(SessionNotification::new(
                    session_id,
                    SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(vec![
                        AvailableCommand::new("review", "Review active changes"),
                        AvailableCommand::new("test", "Run workspace tests"),
                    ])),
                ));

                responder.respond(
                    NewSessionResponse::new(session_id)
                        .modes(mode_state)
                        .config_options(cfg_opts),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: LoadSessionRequest, responder, cx| {
                let mut st = st_load.lock().await;
                st.cwd = req.cwd.clone();
                let mode_state = build_modes(&st.current_mode);
                let cfg_opts = build_config_options(&st.current_model);
                let hist = st.loaded_history.clone();
                drop(st);

                for line in hist {
                    let _ = cx.send_notification(SessionNotification::new(
                        req.session_id.clone(),
                        SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(
                            TextContent::new(line),
                        ))),
                    ));
                }

                responder.respond(
                    LoadSessionResponse::new()
                        .modes(mode_state)
                        .config_options(cfg_opts),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: SetSessionModeRequest, responder, cx| {
                let mut st = st_mode.lock().await;
                st.current_mode = req.mode_id.to_string();
                drop(st);
                let _ = cx.send_notification(SessionNotification::new(
                    req.session_id,
                    SessionUpdate::CurrentModeUpdate(CurrentModeUpdate::new(req.mode_id)),
                ));
                responder.respond(SetSessionModeResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: SetSessionConfigOptionRequest, responder, _cx| {
                let mut st = st_cfg.lock().await;
                if req.config_id.0.as_ref() == "model"
                    && let Some(val) = req.value.as_value_id()
                {
                    st.current_model = val.to_string();
                }
                let opts = build_config_options(&st.current_model);
                drop(st);
                responder.respond(SetSessionConfigOptionResponse::new(opts))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_cancel: CancelNotification, _cx| {
                cancel_on_notif.store(true, Ordering::SeqCst);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: PromptRequest, responder, cx: ConnectionTo<Client>| {
                let state = Arc::clone(&st_prompt);
                let cancel = Arc::clone(&cancel_on_prompt);
                let cx_task = cx.clone();
                let _ = cx.spawn(async move {
                    let cx = cx_task;
                    cancel.store(false, Ordering::SeqCst);
                    let sid = req.session_id.clone();

                    let prompt_text = req
                        .prompt
                        .iter()
                        .filter_map(|b| match b {
                            ContentBlock::Text(t) => Some(t.text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n");

                    let attached_resources: Vec<String> = req
                        .prompt
                        .iter()
                        .filter_map(|b| match b {
                            ContentBlock::Resource(r) => match &r.resource {
                                agent_client_protocol::v1::schema::EmbeddedResourceResource::TextResourceContents(t) => {
                                    Some(format!("embedded:{}:len={}", t.uri, t.text.len()))
                                }
                                _ => None,
                            },
                            ContentBlock::ResourceLink(l) => Some(format!("link:{}", l.uri)),
                            _ => None,
                        })
                        .collect();

                    if prompt_text.contains("[crash]") {
                        eprintln!("[dc-fake-acp-agent] simulated crash requested");
                        std::process::exit(42);
                    }

                    // Stream thinking chunk + plan
                    let _ = cx.send_notification(SessionNotification::new(
                        sid.clone(),
                        SessionUpdate::AgentThoughtChunk(ContentChunk::new(ContentBlock::Text(
                            TextContent::new("Analyzing workspace request via ACP v1..."),
                        ))),
                    ));

                    let _ = cx.send_notification(SessionNotification::new(
                        sid.clone(),
                        SessionUpdate::Plan(Plan::new(vec![
                            PlanEntry::new(
                                "Inspect target file",
                                PlanEntryPriority::High,
                                PlanEntryStatus::InProgress,
                            ),
                            PlanEntry::new(
                                "Apply requested changes",
                                PlanEntryPriority::Medium,
                                PlanEntryStatus::Pending,
                            ),
                        ])),
                    ));

                    // Cancellation scenario
                    if prompt_text.contains("[cancel-me]") {
                        let _ = cx.send_notification(SessionNotification::new(
                            sid.clone(),
                            SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(
                                TextContent::new("Starting long operation..."),
                            ))),
                        ));
                        for _ in 0..100 {
                            if cancel.load(Ordering::SeqCst) {
                                let _ = responder.respond(PromptResponse::new(StopReason::Cancelled));
                                return Ok(());
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        }
                        let _ = responder.respond(PromptResponse::new(StopReason::EndTurn));
                        return Ok(());
                    }

                    let (cwd, mcp_names, mode, model) = {
                        let st = state.lock().await;
                        (
                            st.cwd.clone(),
                            st.mcp_names.clone(),
                            st.current_mode.clone(),
                            st.current_model.clone(),
                        )
                    };

                    // Unsaved buffer read scenario: `[read:<path>:<line>:<limit>]` or `[read-unsaved:<path>]`
                    if let Some(target_spec) = extract_bracket_arg(&prompt_text, "read:") {
                        let parts: Vec<&str> = target_spec.split(':').collect();
                        let rel = parts[0];
                        let line = parts.get(1).and_then(|s| s.parse::<u32>().ok());
                        let limit = parts.get(2).and_then(|s| s.parse::<u32>().ok());
                        let target_path = if PathBuf::from(rel).is_absolute() {
                            PathBuf::from(rel)
                        } else {
                            cwd.join(rel)
                        };

                        let mut read_req = ReadTextFileRequest::new(sid.clone(), target_path);
                        if let Some(l) = line {
                            read_req = read_req.line(l);
                        }
                        if let Some(lim) = limit {
                            read_req = read_req.limit(lim);
                        }

                        match cx.send_request(read_req).block_task().await {
                            Ok(resp) => {
                                let _ = cx.send_notification(SessionNotification::new(
                                    sid.clone(),
                                    SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                        ContentBlock::Text(TextContent::new(format!(
                                            "READ_OK:{}",
                                            resp.content
                                        ))),
                                    )),
                                ));
                            }
                            Err(err) => {
                                let _ = cx.send_notification(SessionNotification::new(
                                    sid.clone(),
                                    SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                        ContentBlock::Text(TextContent::new(format!(
                                            "READ_ERR:{err}"
                                        ))),
                                    )),
                                ));
                            }
                        }
                    }

                    // Write with permission + diff + location scenario: `[edit:<rel_path>]`
                    // or `[edit:<rel_path>:<fn_name>]`, and `[auto-edit:<rel_path>:<fn_name>]` (no permission pause).
                    let auto_edit_spec = extract_bracket_arg(&prompt_text, "auto-edit:");
                    let perm_edit_spec = extract_bracket_arg(&prompt_text, "edit:");
                    let (edit_spec, require_perm) = match (auto_edit_spec, perm_edit_spec) {
                        (Some(spec), _) => (Some(spec), false),
                        (None, Some(spec)) => (Some(spec), true),
                        (None, None) => (None, true),
                    };
                    if let Some(raw_spec) = edit_spec {
                        let mut parts = raw_spec.splitn(2, ':');
                        let rel = parts.next().unwrap_or("").to_string();
                        let fn_name = parts
                            .next()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("acpMultiply");
                        let target_path = cwd.join(&rel);
                        let old_content = cx
                            .send_request(ReadTextFileRequest::new(sid.clone(), target_path.clone()))
                            .block_task()
                            .await
                            .map(|r| r.content)
                            .unwrap_or_default();
                        let new_content = format!(
                            "{old_content}\nexport function {fn_name}(a: number, b: number): number {{\n  return a * b;\n}}\n"
                        );

                        let tc_id = "fake-tc-edit-1";
                        let tc = ToolCall::new(tc_id, format!("Edit {rel}"))
                            .name("write_text_file")
                            .kind(ToolKind::Edit)
                            .status(ToolCallStatus::Pending)
                            .locations(vec![ToolCallLocation::new(target_path.clone()).line(1)]);

                        let _ = cx.send_notification(SessionNotification::new(
                            sid.clone(),
                            SessionUpdate::ToolCall(tc.clone()),
                        ));

                        let allowed_option = if require_perm {
                            let perm_req = RequestPermissionRequest::new(
                                sid.clone(),
                                ToolCallUpdate::from(tc),
                                vec![
                                    PermissionOption::new(
                                        "allow_once",
                                        "Allow Once",
                                        PermissionOptionKind::AllowOnce,
                                    ),
                                    PermissionOption::new(
                                        "allow_always",
                                        "Allow Always",
                                        PermissionOptionKind::AllowAlways,
                                    ),
                                    PermissionOption::new(
                                        "reject_once",
                                        "Reject Once",
                                        PermissionOptionKind::RejectOnce,
                                    ),
                                ],
                            );

                            let perm_resp = cx.send_request(perm_req).block_task().await;
                            match perm_resp {
                                Ok(resp) => match resp.outcome {
                                    RequestPermissionOutcome::Selected(sel) => {
                                        let id = sel.option_id.to_string();
                                        if id.starts_with("allow") {
                                            Some(id)
                                        } else {
                                            None
                                        }
                                    }
                                    _ => None,
                                },
                                Err(_) => None,
                            }
                        } else {
                            Some("auto".to_string())
                        };

                        if let Some(opt_id) = allowed_option {
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                                    tc_id,
                                    ToolCallUpdateFields::new().status(ToolCallStatus::InProgress),
                                )),
                            ));

                            let write_res = cx
                                .send_request(WriteTextFileRequest::new(
                                    sid.clone(),
                                    target_path.clone(),
                                    new_content.clone(),
                                ))
                                .block_task()
                                .await;

                            match write_res {
                                Ok(_) => {
                                    let _ = cx.send_notification(SessionNotification::new(
                                        sid.clone(),
                                        SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                                            tc_id,
                                            ToolCallUpdateFields::new()
                                                .status(ToolCallStatus::Completed)
                                                .content(vec![ToolCallContent::Diff(
                                                    Diff::new(target_path.clone(), new_content)
                                                        .old_text(old_content),
                                                )])
                                                .locations(vec![
                                                    ToolCallLocation::new(target_path).line(1),
                                                ]),
                                        )),
                                    ));
                                    let _ = cx.send_notification(SessionNotification::new(
                                        sid.clone(),
                                        SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                            ContentBlock::Text(TextContent::new(format!(
                                                "EDIT_APPLIED:{rel}:option={opt_id}"
                                            ))),
                                        )),
                                    ));
                                }
                                Err(err) => {
                                    let _ = cx.send_notification(SessionNotification::new(
                                        sid.clone(),
                                        SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                                            tc_id,
                                            ToolCallUpdateFields::new()
                                                .status(ToolCallStatus::Failed),
                                        )),
                                    ));
                                    let _ = cx.send_notification(SessionNotification::new(
                                        sid.clone(),
                                        SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                            ContentBlock::Text(TextContent::new(format!(
                                                "WRITE_ERR:{err}"
                                            ))),
                                        )),
                                    ));
                                }
                            }
                        } else {
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                                    tc_id,
                                    ToolCallUpdateFields::new().status(ToolCallStatus::Failed),
                                )),
                            ));
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                    ContentBlock::Text(TextContent::new("EDIT_REJECTED")),
                                )),
                            ));
                        }
                    }

                    // Terminal lifecycle scenario: `[terminal]` or `[terminal-kill]`
                    if prompt_text.contains("[terminal]") {
                        #[cfg(unix)]
                        let (cmd, args) = (
                            "/bin/sh".to_string(),
                            vec!["-c".to_string(), "printf 'ACP_TERM_OK\\n'".to_string()],
                        );
                        #[cfg(windows)]
                        let (cmd, args) = (
                            "cmd".to_string(),
                            vec!["/C".to_string(), "echo ACP_TERM_OK".to_string()],
                        );

                        let created = cx
                            .send_request(
                                CreateTerminalRequest::new(sid.clone(), cmd)
                                    .args(args)
                                    .cwd(cwd.clone())
                                    .output_byte_limit(4096),
                            )
                            .block_task()
                            .await;

                        if let Ok(c) = created {
                            let tid = c.terminal_id;
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::ToolCall(
                                    ToolCall::new("fake-tc-term", "Run terminal check")
                                        .kind(ToolKind::Execute)
                                        .status(ToolCallStatus::InProgress)
                                        .content(vec![ToolCallContent::Terminal(Terminal::new(
                                            tid.clone(),
                                        ))]),
                                ),
                            ));
                            let exit = cx
                                .send_request(WaitForTerminalExitRequest::new(
                                    sid.clone(),
                                    tid.clone(),
                                ))
                                .block_task()
                                .await;
                            let out = cx
                                .send_request(TerminalOutputRequest::new(sid.clone(), tid.clone()))
                                .block_task()
                                .await;
                            let _ = cx
                                .send_request(ReleaseTerminalRequest::new(sid.clone(), tid))
                                .block_task()
                                .await;

                            let output_str = out.map(|o| o.output).unwrap_or_default();
                            let code = exit.ok().and_then(|e| e.exit_status.exit_code).unwrap_or(99);
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                    ContentBlock::Text(TextContent::new(format!(
                                        "TERM_DONE:code={code}:out={}",
                                        output_str.trim()
                                    ))),
                                )),
                            ));
                        }
                    }

                    if prompt_text.contains("[terminal-kill]") {
                        #[cfg(unix)]
                        let (cmd, args) = (
                            "/bin/sh".to_string(),
                            vec!["-c".to_string(), "sleep 30".to_string()],
                        );
                        #[cfg(windows)]
                        let (cmd, args) = (
                            "cmd".to_string(),
                            vec!["/C".to_string(), "ping -n 30 127.0.0.1".to_string()],
                        );

                        if let Ok(c) = cx
                            .send_request(
                                CreateTerminalRequest::new(sid.clone(), cmd)
                                    .args(args)
                                    .cwd(cwd.clone()),
                            )
                            .block_task()
                            .await
                        {
                            let tid = c.terminal_id;
                            let _ = cx
                                .send_request(KillTerminalRequest::new(sid.clone(), tid.clone()))
                                .block_task()
                                .await;
                            let _ = cx
                                .send_request(ReleaseTerminalRequest::new(sid.clone(), tid))
                                .block_task()
                                .await;
                            let _ = cx.send_notification(SessionNotification::new(
                                sid.clone(),
                                SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                    ContentBlock::Text(TextContent::new("TERM_KILLED")),
                                )),
                            ));
                        }
                    }

                    // Final summary + usage + completed plan
                    let _ = cx.send_notification(SessionNotification::new(
                        sid.clone(),
                        SessionUpdate::Plan(Plan::new(vec![
                            PlanEntry::new(
                                "Inspect target file",
                                PlanEntryPriority::High,
                                PlanEntryStatus::Completed,
                            ),
                            PlanEntry::new(
                                "Apply requested changes",
                                PlanEntryPriority::Medium,
                                PlanEntryStatus::Completed,
                            ),
                        ])),
                    ));

                    let summary = format!(
                        "ACP_SUMMARY mode={mode} model={model} mcp=[{}] attachments=[{}]",
                        mcp_names.join(","),
                        attached_resources.join(",")
                    );
                    let _ = cx.send_notification(SessionNotification::new(
                        sid.clone(),
                        SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(
                            TextContent::new(summary.clone()),
                        ))),
                    ));
                    let _ = cx.send_notification(SessionNotification::new(
                        sid.clone(),
                        SessionUpdate::UsageUpdate(
                            UsageUpdate::new(1_250, 200_000).cost(Cost::new(0.0042, "USD")),
                        ),
                    ));

                    state.lock().await.loaded_history.push(summary);

                    let _ = responder.respond(PromptResponse::new(StopReason::EndTurn));
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(transport)
        .await?;

    Ok(())
}

fn extract_bracket_arg(text: &str, prefix: &str) -> Option<String> {
    let needle = format!("[{prefix}");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let end = rest.find(']')?;
    Some(rest[..end].to_string())
}
