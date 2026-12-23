//! JSON-RPC 2.0 ACP v1 connection driver: reverse request handlers, handshake, and command loop.

use super::mapping::{
    dc_err_to_acp_err, map_config_options, permission_kind_label, stop_reason_label,
    tool_kind_label,
};
use super::updates::handle_session_update;
use super::{AcpSessionLaunchConfig, SessionCommand, SessionSharedState};
use crate::host::{AcpHost, handle_read_text_file, handle_write_text_file};
use crate::mcp_bridge::build_acp_mcp_servers;
use crate::models::{
    AcpEvent, AcpPermissionDecision, AcpPermissionOptionDto, AcpPermissionRequestDto,
    AcpPromptTurnResult, AcpSessionInfo, AcpSessionMode, AcpSessionStatus,
};
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ClientCapabilities, CreateTerminalRequest, CreateTerminalResponse,
    FileSystemCapabilities, Implementation, InitializeRequest, KillTerminalRequest,
    KillTerminalResponse, LoadSessionRequest, NewSessionRequest, PlanCapabilities, PromptRequest,
    ReadTextFileRequest, ReadTextFileResponse, ReleaseTerminalRequest, ReleaseTerminalResponse,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionId, SessionNotification, SessionUpdate,
    SetSessionConfigOptionRequest, SetSessionModeRequest, TerminalExitStatus,
    TerminalOutputRequest, TerminalOutputResponse, WaitForTerminalExitRequest,
    WaitForTerminalExitResponse, WriteTextFileRequest, WriteTextFileResponse,
};
use agent_client_protocol::{Agent, Client, ConnectTo};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::{mpsc, oneshot};

pub(super) async fn run_acp_connection<T>(
    transport: T,
    config: AcpSessionLaunchConfig,
    workspace_root: PathBuf,
    host: Arc<dyn AcpHost>,
    shared: Arc<SessionSharedState>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
    ready_tx: &mut Option<oneshot::Sender<DcResult<AcpSessionInfo>>>,
) -> DcResult<()>
where
    T: ConnectTo<Client> + 'static,
{
    let notif_shared = Arc::clone(&shared);
    let notif_ws = workspace_root.clone();
    let notif_host = Arc::clone(&host);

    let read_host = Arc::clone(&host);
    let read_ws = workspace_root.clone();

    let write_host = Arc::clone(&host);
    let write_ws = workspace_root.clone();
    let write_shared = Arc::clone(&shared);

    let term_create_host = Arc::clone(&host);
    let term_create_shared = Arc::clone(&shared);
    let term_output_shared = Arc::clone(&shared);
    let term_wait_shared = Arc::clone(&shared);
    let term_kill_shared = Arc::clone(&shared);
    let term_release_shared = Arc::clone(&shared);

    let perm_host = Arc::clone(&host);
    let perm_shared = Arc::clone(&shared);

    let setup_shared = Arc::clone(&shared);
    let setup_config = config.clone();
    let setup_ws = workspace_root.clone();

    // Transfer ready_tx into the connect_with closure via a Mutex<Option<_>> so we can also
    // recover on transport errors outside the closure.
    let ready_slot = Arc::new(StdMutex::new(ready_tx.take()));
    let ready_slot_inner = Arc::clone(&ready_slot);

    let conn_result = Client
        .v1()
        .name("dev-commander")
        .on_receive_notification(
            async move |notification: SessionNotification, _cx| {
                let shared = Arc::clone(&notif_shared);
                let ws = notif_ws.clone();
                let host = Arc::clone(&notif_host);
                let update = notification.update;
                if matches!(
                    update,
                    SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_)
                ) {
                    let _ = tokio::task::spawn_blocking(move || {
                        handle_session_update(&shared, host.as_ref(), &ws, update);
                    })
                    .await;
                } else {
                    handle_session_update(&shared, host.as_ref(), &ws, update);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: ReadTextFileRequest, responder, cx| {
                let host = Arc::clone(&read_host);
                let ws = read_ws.clone();
                let _ = cx.spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        handle_read_text_file(host.as_ref(), &ws, &req.path, req.line, req.limit)
                    })
                    .await;
                    match result {
                        Ok(Ok(content)) => {
                            let _ = responder.respond(ReadTextFileResponse::new(content));
                        }
                        Ok(Err(dc_err)) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                        Err(join_err) => {
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(join_err.to_string()),
                            );
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: WriteTextFileRequest, responder, cx| {
                let host = Arc::clone(&write_host);
                let ws = write_ws.clone();
                let shared = Arc::clone(&write_shared);
                let _ = cx.spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        handle_write_text_file(host.as_ref(), &ws, &req.path, &req.content, None)
                    })
                    .await;
                    match result {
                        Ok(Ok(diff_item)) => {
                            {
                                shared
                                    .recent_written_diffs
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .insert(diff_item.rel_path.clone(), diff_item.new_text.clone());
                            }
                            let sid = shared.snapshot_info().session_id;
                            shared.emit(AcpEvent::FileLocationTouched {
                                session_id: sid.clone(),
                                path: diff_item.path.clone(),
                                rel_path: diff_item.rel_path.clone(),
                                line: Some(1),
                            });
                            shared.emit(AcpEvent::DiffReported {
                                session_id: sid,
                                diff: diff_item,
                            });
                            let _ = responder.respond(WriteTextFileResponse::new());
                        }
                        Ok(Err(dc_err)) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                        Err(join_err) => {
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(join_err.to_string()),
                            );
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: CreateTerminalRequest, responder, cx| {
                let host = Arc::clone(&term_create_host);
                let shared = Arc::clone(&term_create_shared);
                let _ = cx.spawn(async move {
                    let env: BTreeMap<String, String> =
                        req.env.into_iter().map(|e| (e.name, e.value)).collect();
                    let out_shared = Arc::clone(&shared);
                    let sid = shared.snapshot_info().session_id;
                    let shared_for_create = Arc::clone(&shared);
                    let cmd = req.command;
                    let args = req.args;
                    let cwd = req.cwd;
                    let byte_limit = req.output_byte_limit;
                    let result = tokio::task::spawn_blocking(move || {
                        shared_for_create.terminals.create(
                            host.as_ref(),
                            cmd,
                            args,
                            env,
                            cwd.as_deref(),
                            byte_limit,
                            move |tid, chunk, exited, exit_code| {
                                out_shared.emit(AcpEvent::TerminalOutput {
                                    session_id: sid.clone(),
                                    terminal_id: tid.to_string(),
                                    output: chunk.to_string(),
                                    exited,
                                    exit_code,
                                });
                            },
                        )
                    })
                    .await
                    .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))
                    .and_then(|inner| inner);
                    match result {
                        Ok(tid) => {
                            let _ = responder.respond(CreateTerminalResponse::new(tid));
                        }
                        Err(dc_err) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: TerminalOutputRequest, responder, _cx| match term_output_shared
                .terminals
                .output(req.terminal_id.0.as_ref())
            {
                Ok(snap) => {
                    let mut resp = TerminalOutputResponse::new(snap.output, snap.truncated);
                    if let Some(exit) = snap.exit_status {
                        let mut st = TerminalExitStatus::new();
                        if let Some(code) = exit.exit_code {
                            st = st.exit_code(code);
                        }
                        if let Some(sig) = exit.signal {
                            st = st.signal(sig);
                        }
                        resp = resp.exit_status(st);
                    }
                    responder.respond(resp)
                }
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: WaitForTerminalExitRequest, responder, cx| {
                let shared = Arc::clone(&term_wait_shared);
                let _ = cx.spawn(async move {
                    match shared
                        .terminals
                        .wait_for_exit(req.terminal_id.0.as_ref())
                        .await
                    {
                        Ok(exit) => {
                            let mut st = TerminalExitStatus::new();
                            if let Some(code) = exit.exit_code {
                                st = st.exit_code(code);
                            }
                            if let Some(sig) = exit.signal {
                                st = st.signal(sig);
                            }
                            let _ = responder.respond(WaitForTerminalExitResponse::new(st));
                        }
                        Err(dc_err) => {
                            let _ = responder.respond_with_error(dc_err_to_acp_err(&dc_err));
                        }
                    }
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: KillTerminalRequest, responder, _cx| match term_kill_shared
                .terminals
                .kill(req.terminal_id.0.as_ref())
            {
                Ok(()) => responder.respond(KillTerminalResponse::new()),
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: ReleaseTerminalRequest, responder, _cx| match term_release_shared
                .terminals
                .release(req.terminal_id.0.as_ref())
            {
                Ok(()) => responder.respond(ReleaseTerminalResponse::new()),
                Err(dc_err) => responder.respond_with_error(dc_err_to_acp_err(&dc_err)),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: RequestPermissionRequest, responder, cx| {
                let host = Arc::clone(&perm_host);
                let shared = Arc::clone(&perm_shared);
                let _ = cx.spawn(async move {
                    let req_num = shared.next_perm_id.fetch_add(1, Ordering::Relaxed);
                    let request_id = format!("acp-perm-{req_num}");
                    let session_id = shared.snapshot_info().session_id;

                    let dto = AcpPermissionRequestDto {
                        request_id: request_id.clone(),
                        session_id: session_id.clone(),
                        tool_call_id: req.tool_call.tool_call_id.to_string(),
                        title: req
                            .tool_call
                            .fields
                            .title
                            .clone()
                            .unwrap_or_else(|| "Agent tool permission".to_string()),
                        tool_name: req.tool_call.fields.name.clone(),
                        kind: req
                            .tool_call
                            .fields
                            .kind
                            .map(tool_kind_label)
                            .unwrap_or_else(|| "other".to_string()),
                        preview: req
                            .tool_call
                            .fields
                            .raw_input
                            .as_ref()
                            .and_then(|v| serde_json::to_string_pretty(v).ok()),
                        options: req
                            .options
                            .iter()
                            .map(|opt| AcpPermissionOptionDto {
                                option_id: opt.option_id.to_string(),
                                name: opt.name.clone(),
                                kind: permission_kind_label(opt.kind).to_string(),
                            })
                            .collect(),
                    };

                    shared.set_status(
                        AcpSessionStatus::AwaitingPermission,
                        Some(dto.title.clone()),
                    );
                    shared.emit(AcpEvent::PermissionRequested {
                        session_id: session_id.clone(),
                        request: dto.clone(),
                    });

                    let (ui_tx, ui_rx) = oneshot::channel();
                    {
                        let mut guard = shared.pending_permissions.lock().await;
                        guard.insert(request_id.clone(), ui_tx);
                    }

                    // Race direct UI response (via `respond_permission`) with host callback.
                    let host_fut = host.request_permission(dto);
                    let decision = tokio::select! {
                        res = ui_rx => res.unwrap_or(AcpPermissionDecision::Cancelled),
                        host_dec = host_fut => host_dec,
                    };

                    {
                        let mut guard = shared.pending_permissions.lock().await;
                        guard.remove(&request_id);
                    }

                    shared.set_status(AcpSessionStatus::Running, None);

                    let response = match decision {
                        AcpPermissionDecision::Selected { option_id } => {
                            RequestPermissionResponse::new(RequestPermissionOutcome::Selected(
                                SelectedPermissionOutcome::new(option_id),
                            ))
                        }
                        AcpPermissionDecision::Cancelled => {
                            RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)
                        }
                    };
                    let _ = responder.respond(response);
                    Ok(())
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, |connection: ConnectionTo<Agent>| async move {
            // 1. Handshake: `initialize`
            let caps = ClientCapabilities::new()
                .fs(FileSystemCapabilities::new()
                    .read_text_file(true)
                    .write_text_file(true))
                .terminal(true)
                .plan(PlanCapabilities::new());

            let init_req = InitializeRequest::new(ProtocolVersion::V1)
                .client_capabilities(caps)
                .client_info(
                    Implementation::new("dev-commander", env!("CARGO_PKG_VERSION"))
                        .title("Dev Commander"),
                );

            let init_resp = connection
                .send_request(init_req)
                .block_task()
                .await
                .map_err(|err| {
                    agent_client_protocol::Error::internal_error()
                        .data(format!("ACP initialize failed: {err}"))
                })?;

            // 2. Build MCP servers respecting agent's advertised capabilities
            let (mcp_servers, forwarded_mcp_names) = build_acp_mcp_servers(
                &setup_config.mcp_servers,
                setup_config.ide_mcp_endpoint.as_ref(),
                &setup_config.mcp_policy,
                &init_resp.agent_capabilities.mcp_capabilities,
            );

            // 3. Session creation (`session/load` if requested & supported, else `session/new`)
            let (acp_session_id, modes_state, config_options) = if let Some(resume_id) =
                setup_config.resume_acp_session_id.clone()
                && init_resp.agent_capabilities.load_session
            {
                let load_req = LoadSessionRequest::new(resume_id.clone(), setup_ws.clone())
                    .mcp_servers(mcp_servers);
                let load_resp = connection.send_request(load_req).block_task().await?;
                (
                    SessionId::new(resume_id),
                    load_resp.modes,
                    load_resp.config_options,
                )
            } else {
                let new_req = NewSessionRequest::new(setup_ws.clone()).mcp_servers(mcp_servers);
                let new_resp = connection.send_request(new_req).block_task().await?;
                (new_resp.session_id, new_resp.modes, new_resp.config_options)
            };

            let mapped_modes: Vec<AcpSessionMode> = modes_state
                .as_ref()
                .map(|m| {
                    m.available_modes
                        .iter()
                        .map(|mode| AcpSessionMode {
                            id: mode.id.to_string(),
                            name: mode.name.clone(),
                            description: mode.description.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let current_mode_id = modes_state.as_ref().map(|m| m.current_mode_id.to_string());
            let mapped_config_opts = config_options
                .as_deref()
                .map(map_config_options)
                .unwrap_or_default();

            let ready_info = {
                let mut info = setup_shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.acp_session_id = acp_session_id.to_string();
                if let Some(ai) = init_resp.agent_info.as_ref() {
                    if let Some(title) = ai.title.as_deref().filter(|t| !t.is_empty()) {
                        info.agent_name = title.to_string();
                    }
                    info.agent_version = Some(ai.version.clone());
                }
                info.status = AcpSessionStatus::Ready;
                info.modes = mapped_modes;
                info.current_mode_id = current_mode_id;
                info.config_options = mapped_config_opts;
                info.supports_load_session = init_resp.agent_capabilities.load_session;
                info.supports_embedded_context = init_resp
                    .agent_capabilities
                    .prompt_capabilities
                    .embedded_context;
                info.supports_image = init_resp.agent_capabilities.prompt_capabilities.image;
                info.forwarded_mcp_servers = forwarded_mcp_names;
                info.stderr_tail = setup_shared.process.stderr_tail();
                info.clone()
            };

            setup_shared.emit(AcpEvent::SessionStateChanged {
                session_id: ready_info.session_id.clone(),
                status: AcpSessionStatus::Ready,
                detail: None,
            });

            if let Some(tx) = ready_slot_inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = tx.send(Ok(ready_info));
            }

            // 4. Command loop driving prompts, cancellations, mode/config switches concurrently.
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    SessionCommand::Prompt { blocks, reply } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        shared.set_status(AcpSessionStatus::Running, None);
                        tokio::spawn(async move {
                            let req = PromptRequest::new(sid, blocks);
                            let res = cx.send_request(req).block_task().await;
                            shared.cancel_all_pending_permissions().await;
                            let local_sid = shared.snapshot_info().session_id;
                            match res {
                                Ok(resp) => {
                                    let stop_reason =
                                        stop_reason_label(resp.stop_reason).to_string();
                                    shared.set_status(AcpSessionStatus::Ready, None);
                                    shared.emit(AcpEvent::TurnCompleted {
                                        session_id: local_sid.clone(),
                                        stop_reason: stop_reason.clone(),
                                        usage: None,
                                    });
                                    let _ = reply.send(Ok(AcpPromptTurnResult {
                                        session_id: local_sid,
                                        stop_reason,
                                        usage: None,
                                    }));
                                }
                                Err(err) => {
                                    let msg = format!("ACP prompt failed: {err}");
                                    shared.set_status(AcpSessionStatus::Error, Some(msg.clone()));
                                    shared.emit(AcpEvent::Error {
                                        session_id: local_sid,
                                        message: msg.clone(),
                                    });
                                    let _ =
                                        reply.send(Err(DcError::new(DcErrorCode::IoError, msg)));
                                }
                            }
                        });
                    }
                    SessionCommand::Cancel { reply } => {
                        let res = connection
                            .send_notification(CancelNotification::new(acp_session_id.clone()))
                            .map_err(|err| {
                                DcError::new(
                                    DcErrorCode::IoError,
                                    format!("ACP session/cancel failed: {err}"),
                                )
                            });
                        let _ = reply.send(res);
                    }
                    SessionCommand::SetMode { mode_id, reply } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        tokio::spawn(async move {
                            let res = cx
                                .send_request(SetSessionModeRequest::new(sid, mode_id.clone()))
                                .block_task()
                                .await;
                            match res {
                                Ok(_) => {
                                    let info = {
                                        let mut guard =
                                            shared.info.lock().unwrap_or_else(|e| e.into_inner());
                                        guard.current_mode_id = Some(mode_id);
                                        guard.clone()
                                    };
                                    shared.emit(AcpEvent::ModesUpdated {
                                        session_id: info.session_id.clone(),
                                        modes: info.modes.clone(),
                                        current_mode_id: info.current_mode_id.clone(),
                                    });
                                    let _ = reply.send(Ok(info));
                                }
                                Err(err) => {
                                    let _ = reply.send(Err(DcError::new(
                                        DcErrorCode::IoError,
                                        format!("ACP session/set_mode failed: {err}"),
                                    )));
                                }
                            }
                        });
                    }
                    SessionCommand::SetConfigOption {
                        config_id,
                        value,
                        reply,
                    } => {
                        let cx = connection.clone();
                        let sid = acp_session_id.clone();
                        let shared = Arc::clone(&setup_shared);
                        tokio::spawn(async move {
                            let res = cx
                                .send_request(SetSessionConfigOptionRequest::new(
                                    sid, config_id, value,
                                ))
                                .block_task()
                                .await;
                            match res {
                                Ok(resp) => {
                                    let mapped = map_config_options(&resp.config_options);
                                    let local_sid = {
                                        let mut guard =
                                            shared.info.lock().unwrap_or_else(|e| e.into_inner());
                                        guard.config_options = mapped.clone();
                                        guard.session_id.clone()
                                    };
                                    shared.emit(AcpEvent::ConfigOptionsUpdated {
                                        session_id: local_sid,
                                        config_options: mapped.clone(),
                                    });
                                    let _ = reply.send(Ok(mapped));
                                }
                                Err(err) => {
                                    let _ = reply.send(Err(DcError::new(
                                        DcErrorCode::IoError,
                                        format!("ACP session/set_config_option failed: {err}"),
                                    )));
                                }
                            }
                        });
                    }
                    SessionCommand::Shutdown => {
                        break;
                    }
                }
            }

            Ok(())
        })
        .await;

    // Restore ready_tx if it wasn't consumed inside the closure so caller gets the exact error.
    if let Some(tx) = ready_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        *ready_tx = Some(tx);
    }

    conn_result.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("ACP connection closed unexpectedly: {err}"),
        )
    })
}
