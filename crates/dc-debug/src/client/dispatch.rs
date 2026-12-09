use super::*;

// ---------------------------------------------------------------------------
// Incoming DAP message dispatch and wire-to-DTO parsers
// ---------------------------------------------------------------------------

pub(super) struct DispatchContext<'a> {
    pub(super) session_id: &'a str,
    pub(super) pending: &'a PendingMap,
    pub(super) runtime: &'a Arc<RwLock<SessionRuntimeState>>,
    pub(super) events: &'a broadcast::Sender<DebugEvent>,
    pub(super) write_tx: &'a mpsc::UnboundedSender<Vec<u8>>,
    pub(super) next_seq: &'a Arc<AtomicU64>,
    pub(super) reverse_hooks: &'a ReverseRequestHooks,
}

pub(super) async fn dispatch_incoming_message(ctx: &DispatchContext<'_>, msg: DapMessage) {
    match msg {
        DapMessage::Response(response) => {
            let sender = {
                let mut map = ctx.pending.lock().await;
                map.remove(&response.request_seq)
            };
            if let Some(tx) = sender {
                let _ = tx.send(Ok(response));
            }
        }
        DapMessage::Event(event_msg) => {
            handle_dap_event(ctx.session_id, &event_msg, ctx.runtime, ctx.events);
        }
        DapMessage::Request(reverse_req) => {
            handle_reverse_request(
                ctx.session_id,
                reverse_req,
                ctx.write_tx,
                ctx.next_seq,
                ctx.events,
                ctx.reverse_hooks,
            );
        }
    }
}

pub(super) fn handle_reverse_request(
    session_id: &str,
    req: DapRequest,
    write_tx: &mpsc::UnboundedSender<Vec<u8>>,
    next_seq: &Arc<AtomicU64>,
    events: &broadcast::Sender<DebugEvent>,
    reverse_hooks: &ReverseRequestHooks,
) {
    let sid = session_id.to_owned();
    let tx = write_tx.clone();
    let seq_gen = Arc::clone(next_seq);
    let ev_tx = events.clone();

    match req.command.as_str() {
        "runInTerminal" => {
            let hook = reverse_hooks.run_in_terminal.clone();
            tokio::spawn(async move {
                let seq = seq_gen.fetch_add(1, Ordering::Relaxed);
                let reply = handle_run_in_terminal_async(&sid, seq, &req, &ev_tx, hook).await;
                if let Ok(framed) = encode_dap_message(&reply) {
                    let _ = tx.send(framed);
                }
            });
        }
        "startDebugging" => {
            let hook = reverse_hooks.start_debugging.clone();
            tokio::spawn(async move {
                let seq = seq_gen.fetch_add(1, Ordering::Relaxed);
                let reply = handle_start_debugging_async(&sid, seq, &req, &ev_tx, hook).await;
                if let Ok(framed) = encode_dap_message(&reply) {
                    let _ = tx.send(framed);
                }
            });
        }
        _ => {
            let seq = next_seq.fetch_add(1, Ordering::Relaxed);
            let reply = DapMessage::response_err(
                seq,
                req.seq,
                req.command.clone(),
                format!(
                    "reverse request '{}' is not supported by client",
                    req.command
                ),
            );
            if let Ok(framed) = encode_dap_message(&reply) {
                let _ = write_tx.send(framed);
            }
        }
    }
}

pub(super) async fn handle_start_debugging_async(
    session_id: &str,
    reply_seq: u64,
    req: &DapRequest,
    events: &broadcast::Sender<DebugEvent>,
    hook: Option<mpsc::UnboundedSender<StartDebuggingRequest>>,
) -> DapMessage {
    let request_kind = match req
        .arguments
        .as_ref()
        .and_then(|v| v.get("request"))
        .and_then(Value::as_str)
    {
        Some("attach") => LaunchRequestKind::Attach,
        _ => LaunchRequestKind::Launch,
    };
    let configuration = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("configuration"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    let Some(sender) = hook else {
        let child_name = configuration
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("child target");
        let _ = events.send(DebugEvent::Output {
            session_id: session_id.to_owned(),
            category: OutputCategory::Console,
            output: format!("[DAP] Accepted child debug target request: {child_name}\n"),
            source: None,
            line: None,
        });
        return DapMessage::response_ok(reply_seq, req.seq, "startDebugging", None);
    };

    let (reply_tx, reply_rx) = oneshot::channel();
    if sender
        .send(StartDebuggingRequest {
            parent_session_id: session_id.to_owned(),
            request_kind,
            configuration,
            reply_tx,
        })
        .is_err()
    {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "session manager unavailable to start child debug session",
        );
    }

    match tokio::time::timeout(Duration::from_secs(15), reply_rx).await {
        Ok(Ok(Ok(()))) => DapMessage::response_ok(reply_seq, req.seq, "startDebugging", None),
        Ok(Ok(Err(err))) => DapMessage::response_err(reply_seq, req.seq, "startDebugging", err),
        Ok(Err(_)) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "child debug session starter dropped response channel",
        ),
        Err(_) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "timed out starting child debug session",
        ),
    }
}

pub(super) async fn handle_run_in_terminal_async(
    session_id: &str,
    reply_seq: u64,
    req: &DapRequest,
    events: &broadcast::Sender<DebugEvent>,
    hook: Option<mpsc::UnboundedSender<RunInTerminalRequest>>,
) -> DapMessage {
    let Some(args_arr) = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("args"))
        .and_then(Value::as_array)
    else {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request missing 'args' array",
        );
    };
    let argv: Vec<String> = args_arr
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if argv.is_empty() {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request 'args' array is empty",
        );
    }

    let kind = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("kind"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let title = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("title"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let cwd = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("cwd"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let args_can_be_interpreted_by_shell = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("argsCanBeInterpretedByShell"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut env = BTreeMap::new();
    if let Some(env_map) = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("env"))
        .and_then(Value::as_object)
    {
        for (k, v) in env_map {
            if let Some(val_str) = v.as_str() {
                env.insert(k.clone(), Some(val_str.to_owned()));
            } else if v.is_null() {
                env.insert(k.clone(), None);
            }
        }
    }

    if let Some(sender) = hook {
        let (reply_tx, reply_rx) = oneshot::channel();
        let command_display = argv.join(" ");
        if sender
            .send(RunInTerminalRequest {
                session_id: session_id.to_owned(),
                kind,
                title: title.clone(),
                cwd: cwd.clone(),
                args: argv,
                env,
                args_can_be_interpreted_by_shell,
                reply_tx,
            })
            .is_err()
        {
            return DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "integrated terminal runner unavailable",
            );
        }

        return match tokio::time::timeout(Duration::from_secs(15), reply_rx).await {
            Ok(Ok(Ok(resp))) => {
                let mut body = serde_json::Map::new();
                if let Some(pid) = resp.process_id
                    && pid <= i32::MAX as u32
                {
                    body.insert("processId".to_owned(), json!(pid));
                }
                if let Some(shell_pid) = resp.shell_process_id
                    && shell_pid <= i32::MAX as u32
                {
                    body.insert("shellProcessId".to_owned(), json!(shell_pid));
                }
                if let Some(term_id) = resp.terminal_session_id {
                    let _ = events.send(DebugEvent::RunInTerminal {
                        session_id: session_id.to_owned(),
                        terminal_session_id: term_id,
                        title,
                        command: command_display,
                        cwd,
                        pid: resp.process_id.or(resp.shell_process_id),
                    });
                }
                DapMessage::response_ok(
                    reply_seq,
                    req.seq,
                    "runInTerminal",
                    Some(Value::Object(body)),
                )
            }
            Ok(Ok(Err(err))) => DapMessage::response_err(reply_seq, req.seq, "runInTerminal", err),
            Ok(Err(_)) => DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "integrated terminal runner dropped response channel",
            ),
            Err(_) => DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "timed out spawning command in integrated terminal",
            ),
        };
    }

    // Fallback for standalone unit tests without a registered TerminalRunner.
    let Some((program, rest)) = argv.split_first() else {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request 'args' array is empty",
        );
    };
    let mut cmd = std::process::Command::new(program);
    cmd.args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(ref dir) = cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in &env {
        match v {
            Some(val_str) => {
                cmd.env(k, val_str);
            }
            None => {
                cmd.env_remove(k);
            }
        }
    }
    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id();
            let _ = events.send(DebugEvent::Output {
                session_id: session_id.to_owned(),
                category: OutputCategory::Console,
                output: format!(
                    "[DAP runInTerminal] Spawned '{}' (pid={pid})\n",
                    argv.join(" ")
                ),
                source: None,
                line: None,
            });
            DapMessage::response_ok(
                reply_seq,
                req.seq,
                "runInTerminal",
                Some(json!({ "processId": pid })),
            )
        }
        Err(err) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            format!("failed to spawn runInTerminal command '{program}': {err}"),
        ),
    }
}

pub(super) fn parse_hex_or_dec_address(raw: &str) -> u64 {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        trimmed.parse::<u64>().unwrap_or(0)
    }
}

pub(super) fn encode_base64_standard(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub(super) fn decode_base64_standard(input: &str) -> DcResult<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "invalid base64 memory payload length",
        ));
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "invalid base64 character"))?;
        let b = val(chunk[1])
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "invalid base64 character"))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "invalid base64 character")
            })?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| {
                    DcError::new(DcErrorCode::InvalidInput, "invalid base64 character")
                })?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

pub(super) fn handle_dap_event(
    session_id: &str,
    event_msg: &DapEventMessage,
    runtime: &Arc<RwLock<SessionRuntimeState>>,
    events: &broadcast::Sender<DebugEvent>,
) {
    let body = event_msg.body.as_ref();
    match event_msg.event.as_str() {
        "initialized" => {
            let _ = events.send(DebugEvent::Initialized {
                session_id: session_id.to_owned(),
            });
        }
        "stopped" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("pause")
                .to_owned();
            let description = body
                .and_then(|v| v.get("description"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let thread_id = body.and_then(|v| v.get("threadId")).and_then(Value::as_u64);
            let all_threads_stopped = body
                .and_then(|v| v.get("allThreadsStopped"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let hit_breakpoint_ids = body
                .and_then(|v| v.get("hitBreakpointIds"))
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default();

            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Paused;
                rt.state_epoch += 1;
                rt.active_thread_id = thread_id;
                rt.stop_reason = Some(reason.clone());
                if !rt.current_vars.is_empty() {
                    let prev = std::mem::take(&mut rt.current_vars);
                    rt.previous_vars = prev;
                }
            }

            let _ = events.send(DebugEvent::Stopped {
                session_id: session_id.to_owned(),
                reason,
                description,
                thread_id,
                all_threads_stopped,
                hit_breakpoint_ids,
            });
        }
        "continued" => {
            let thread_id = body
                .and_then(|v| v.get("threadId"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let all_threads_continued = body
                .and_then(|v| v.get("allThreadsContinued"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Running;
                rt.state_epoch += 1;
                rt.stop_reason = None;
            }
            let _ = events.send(DebugEvent::Continued {
                session_id: session_id.to_owned(),
                thread_id,
                all_threads_continued,
            });
        }
        "output" => {
            let category = OutputCategory::from_dap_str(
                body.and_then(|v| v.get("category")).and_then(Value::as_str),
            );
            let output = body
                .and_then(|v| v.get("output"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let source = body
                .and_then(|v| v.get("source"))
                .and_then(|s| s.get("path").or_else(|| s.get("name")))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let line = body
                .and_then(|v| v.get("line"))
                .and_then(Value::as_u64)
                .map(|l| l as u32);
            let _ = events.send(DebugEvent::Output {
                session_id: session_id.to_owned(),
                category,
                output,
                source,
                line,
            });
        }
        "breakpoint" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("changed")
                .to_owned();
            if let Some(bp_val) = body.and_then(|v| v.get("breakpoint")) {
                let id = bp_val
                    .get("id")
                    .and_then(Value::as_u64)
                    .map(|id| format!("adapter-{id}"))
                    .unwrap_or_else(|| "adapter-bp".to_owned());
                let file_path = bp_val
                    .get("source")
                    .and_then(|s| s.get("path").or_else(|| s.get("name")))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let line = bp_val.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
                let mut bp = BreakpointSpec::new(id, file_path, line);
                bp.verified = bp_val
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                bp.adapter_id = bp_val.get("id").and_then(Value::as_u64);
                bp.message = bp_val
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let _ = events.send(DebugEvent::Breakpoint {
                    session_id: session_id.to_owned(),
                    reason,
                    breakpoint: bp,
                });
            }
        }
        "thread" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("started")
                .to_owned();
            let thread_id = body
                .and_then(|v| v.get("threadId"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let _ = events.send(DebugEvent::Thread {
                session_id: session_id.to_owned(),
                reason,
                thread_id,
            });
        }
        "exited" => {
            let exit_code = body
                .and_then(|v| v.get("exitCode"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let _ = events.send(DebugEvent::Exited {
                session_id: session_id.to_owned(),
                exit_code,
            });
        }
        "terminated" => {
            let restart = body
                .and_then(|v| v.get("restart"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Terminated;
                rt.state_epoch += 1;
            }
            let _ = events.send(DebugEvent::Terminated {
                session_id: session_id.to_owned(),
                restart,
            });
        }
        _ => {}
    }
}

pub(super) async fn mark_transport_closed(
    session_id: &str,
    pending: &PendingMap,
    runtime: &Arc<RwLock<SessionRuntimeState>>,
    events: &broadcast::Sender<DebugEvent>,
    error_message: Option<String>,
) {
    {
        let mut map = pending.lock().await;
        for (_, tx) in map.drain() {
            let _ = tx.send(Err(DcError::new(
                DcErrorCode::IoError,
                error_message
                    .clone()
                    .unwrap_or_else(|| "DAP connection closed".to_owned()),
            )));
        }
    }

    let next_state = if error_message.is_some() {
        DebugSessionState::Error
    } else {
        DebugSessionState::Terminated
    };

    {
        let mut rt = runtime
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if rt.state != DebugSessionState::Terminated {
            rt.state = next_state;
            rt.state_epoch += 1;
        }
    }

    let _ = events.send(DebugEvent::StateChanged {
        session_id: session_id.to_owned(),
        state: next_state,
        message: error_message,
    });
}

pub(super) fn parse_stack_frame(item: &Value) -> Option<DebugStackFrame> {
    let id = item.get("id").and_then(Value::as_u64)?;
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("<anonymous>")
        .to_owned();
    let source = item.get("source");
    let file_path = source
        .and_then(|s| s.get("path"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let source_name = source
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let line = item.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
    let column = item.get("column").and_then(Value::as_u64).unwrap_or(0) as u32;
    let end_line = item
        .get("endLine")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let end_column = item
        .get("endColumn")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let presentation_hint = item
        .get("presentationHint")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let source_hint = source
        .and_then(|s| s.get("presentationHint"))
        .and_then(Value::as_str);

    let is_async_boundary = presentation_hint.as_deref() == Some("label");
    let is_library = presentation_hint.as_deref() == Some("subtle")
        || source_hint == Some("deemphasize")
        || file_path
            .as_deref()
            .is_some_and(|p| p.contains("node_modules") || p.starts_with("<node_internals>"));

    let instruction_pointer_reference = item
        .get("instructionPointerReference")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(DebugStackFrame {
        id,
        name,
        file_path,
        source_name,
        line,
        column,
        end_line,
        end_column,
        is_library,
        is_async_boundary,
        presentation_hint,
        instruction_pointer_reference,
    })
}

pub(super) fn parse_scope(item: &Value) -> Option<DebugScope> {
    let name = item.get("name").and_then(Value::as_str)?.to_owned();
    let variables_reference = item
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let expensive = item
        .get("expensive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let named_variables = item
        .get("namedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let indexed_variables = item
        .get("indexedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let presentation_hint = item
        .get("presentationHint")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(DebugScope {
        name,
        variables_reference,
        expensive,
        named_variables,
        indexed_variables,
        presentation_hint,
    })
}

pub(super) fn parse_variable(item: &Value) -> Option<DebugVariable> {
    let name = item.get("name").and_then(Value::as_str)?.to_owned();
    let value = item
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let var_type = item.get("type").and_then(Value::as_str).map(str::to_owned);
    let variables_reference = item
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let evaluate_name = item
        .get("evaluateName")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let named_variables = item
        .get("namedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let indexed_variables = item
        .get("indexedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);

    let memory_reference = item
        .get("memoryReference")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(DebugVariable {
        name,
        value,
        var_type,
        variables_reference,
        evaluate_name,
        named_variables,
        indexed_variables,
        changed: false,
        pinned: false,
        memory_reference,
    })
}
