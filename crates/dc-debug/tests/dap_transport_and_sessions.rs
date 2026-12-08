//! Deterministic fake-adapter integration tests for DAP TCP transport,
//! `startDebugging` parent/child session trees, `runInTerminal` delegation,
//! and adapter crash resilience (`crates/dc-debug`).

use dc_core::DcErrorCode;
use dc_debug::{
    AdapterLaunchSpec, BreakpointSpec, DapMessage, DebugAdapterKind, DebugEvaluateContext,
    DebugEvent, DebugSessionManager, DebugSessionState, LaunchConfiguration, LaunchRequestKind,
    RunInTerminalResponse, TcpAdapterServer, TerminalRunner, TerminalRunnerFuture,
    TerminalSpawnRequest, read_dap_message, write_dap_message,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::BufReader;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex as AsyncMutex;

async fn send_dap(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    msg: &DapMessage,
) -> Result<(), String> {
    write_dap_message(writer, msg).await.map_err(|e| e.message)
}

#[tokio::test]
async fn tcp_server_transport_spawns_parses_banner_and_connects() {
    // Use `node` (always available in this monorepo) as a minimal TCP banner emitter.
    let script = r#"
const net = require('net');
const server = net.createServer((socket) => {
  socket.on('data', () => {});
});
server.listen(0, '127.0.0.1', () => {
  const addr = server.address();
  console.log(`Debug server listening at 127.0.0.1:${addr.port}`);
});
setTimeout(() => server.close(), 15000);
"#;

    let server = TcpAdapterServer::spawn(
        std::path::Path::new("node"),
        &["-e".to_owned(), script.to_owned()],
        None,
        &BTreeMap::new(),
        None,
        Duration::from_secs(5),
        None,
    )
    .await
    .expect("spawn TCP adapter server and parse listening banner");

    assert!(server.addr().port() > 0);
    let stream = server
        .connect(Duration::from_secs(3))
        .await
        .expect("connect to spawned TCP server");
    drop(stream);
    server.shutdown().await;

    // Verify fast failure if process exits before printing a listening banner.
    let err = TcpAdapterServer::spawn(
        std::path::Path::new("node"),
        &["-e".to_owned(), "process.exit(1)".to_owned()],
        None,
        &BTreeMap::new(),
        None,
        Duration::from_secs(3),
        None,
    )
    .await
    .expect_err("exiting process must fail startup");
    assert_eq!(err.code, DcErrorCode::IoError);
}

async fn handle_js_debug_parent_conn(
    stream: TcpStream,
    child_disconnected: Arc<AtomicBool>,
    parent_disconnected: Arc<AtomicBool>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut seq = 1u64;
    let mut pending_launch_seq: Option<u64> = None;

    while let Ok(Some(msg)) = read_dap_message(&mut reader).await {
        if let DapMessage::Request(req) = msg {
            match req.command.as_str() {
                "initialize" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "initialize",
                            Some(json!({
                                "supportsConfigurationDoneRequest": true,
                                "supportsTerminateRequest": true
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::event(seq, "initialized", None),
                    )
                    .await;
                    seq += 1;
                }
                "launch" => {
                    // Mimic vscode-js-debug: hold launch response until configurationDone arrives,
                    // and emit `startDebugging` reverse request with `__pendingTargetId`!
                    pending_launch_seq = Some(req.seq);
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::request(
                            seq,
                            "startDebugging",
                            Some(json!({
                                "request": "launch",
                                "configuration": {
                                    "type": "pwa-node",
                                    "name": "Child Node Target [pid 9001]",
                                    "__pendingTargetId": "target-xyz-777"
                                }
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "setBreakpoints" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "setBreakpoints",
                            Some(json!({ "breakpoints": [] })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "configurationDone" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "configurationDone", None),
                    )
                    .await;
                    seq += 1;
                    if let Some(lseq) = pending_launch_seq.take() {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, lseq, "launch", None),
                        )
                        .await;
                        seq += 1;
                    }
                }
                "terminate" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "terminate", None),
                    )
                    .await;
                    seq += 1;
                }
                "disconnect" => {
                    parent_disconnected.store(true, Ordering::SeqCst);
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "disconnect", None),
                    )
                    .await;
                    break;
                }
                other => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, other, None),
                    )
                    .await;
                    seq += 1;
                }
            }
        }
    }
    let _ = child_disconnected;
}

async fn handle_js_debug_child_conn(
    stream: TcpStream,
    saw_pending_target: Arc<AtomicBool>,
    saw_child_breakpoints: Arc<AtomicUsize>,
    child_disconnected: Arc<AtomicBool>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut seq = 1u64;
    let mut pending_launch_seq: Option<u64> = None;

    while let Ok(Some(msg)) = read_dap_message(&mut reader).await {
        if let DapMessage::Request(req) = msg {
            match req.command.as_str() {
                "initialize" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "initialize",
                            Some(json!({
                                "supportsConfigurationDoneRequest": true,
                                "supportsTerminateRequest": true,
                                "supportsEvaluateForHovers": true
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::event(seq, "initialized", None),
                    )
                    .await;
                    seq += 1;
                }
                "launch" => {
                    if req
                        .arguments
                        .as_ref()
                        .and_then(|v| v.get("__pendingTargetId"))
                        .and_then(Value::as_str)
                        == Some("target-xyz-777")
                    {
                        saw_pending_target.store(true, Ordering::SeqCst);
                    }
                    pending_launch_seq = Some(req.seq);
                }
                "setBreakpoints" => {
                    let count = req
                        .arguments
                        .as_ref()
                        .and_then(|v| v.get("breakpoints"))
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    saw_child_breakpoints.fetch_add(count, Ordering::SeqCst);
                    let wire_bps: Vec<Value> = (0..count)
                        .map(|idx| json!({ "id": idx + 1, "verified": true, "line": 12 }))
                        .collect();
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "setBreakpoints",
                            Some(json!({ "breakpoints": wire_bps })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "configurationDone" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "configurationDone", None),
                    )
                    .await;
                    seq += 1;
                    if let Some(lseq) = pending_launch_seq.take() {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, lseq, "launch", None),
                        )
                        .await;
                        seq += 1;
                    }
                    // Emit breakpoint stop on child session!
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::event(
                            seq,
                            "stopped",
                            Some(json!({
                                "reason": "breakpoint",
                                "threadId": 1,
                                "allThreadsStopped": true
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "threads" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "threads",
                            Some(json!({ "threads": [{ "id": 1, "name": "Node Main" }] })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "stackTrace" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "stackTrace",
                            Some(json!({
                                "stackFrames": [{
                                    "id": 100,
                                    "name": "computePrice",
                                    "source": { "name": "app.ts", "path": "/ws/src/app.ts" },
                                    "line": 12,
                                    "column": 5
                                }],
                                "totalFrames": 1
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "scopes" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "scopes",
                            Some(json!({
                                "scopes": [{ "name": "Local", "variablesReference": 500, "expensive": false }]
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "variables" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "variables",
                            Some(json!({
                                "variables": [{ "name": "answer", "value": "42", "type": "number", "variablesReference": 0 }]
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "evaluate" => {
                    let expr = req
                        .arguments
                        .as_ref()
                        .and_then(|v| v.get("expression"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(
                            seq,
                            req.seq,
                            "evaluate",
                            Some(json!({
                                "result": if expr == "answer * 2" { "84" } else { "42" },
                                "type": "number",
                                "variablesReference": 0
                            })),
                        ),
                    )
                    .await;
                    seq += 1;
                }
                "terminate" => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "terminate", None),
                    )
                    .await;
                    seq += 1;
                }
                "disconnect" => {
                    child_disconnected.store(true, Ordering::SeqCst);
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, "disconnect", None),
                    )
                    .await;
                    break;
                }
                other => {
                    let _ = send_dap(
                        &mut write_half,
                        &DapMessage::response_ok(seq, req.seq, other, None),
                    )
                    .await;
                    seq += 1;
                }
            }
        }
    }
}

#[tokio::test]
async fn start_debugging_child_session_tree_and_cascading_teardown() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let saw_pending_target = Arc::new(AtomicBool::new(false));
    let saw_child_breakpoints = Arc::new(AtomicUsize::new(0));
    let parent_disconnected = Arc::new(AtomicBool::new(false));
    let child_disconnected = Arc::new(AtomicBool::new(false));

    let spt = Arc::clone(&saw_pending_target);
    let scb = Arc::clone(&saw_child_breakpoints);
    let pd = Arc::clone(&parent_disconnected);
    let cd = Arc::clone(&child_disconnected);

    tokio::spawn(async move {
        if let Ok((parent_sock, _)) = listener.accept().await {
            let pd_c = Arc::clone(&pd);
            let cd_c = Arc::clone(&cd);
            tokio::spawn(handle_js_debug_parent_conn(parent_sock, cd_c, pd_c));
        }
        if let Ok((child_sock, _)) = listener.accept().await {
            tokio::spawn(handle_js_debug_child_conn(child_sock, spt, scb, cd));
        }
    });

    let manager = Arc::new(DebugSessionManager::new());
    let mut events = manager.subscribe();

    let cfg = LaunchConfiguration {
        name: "Launch TS App".to_owned(),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some("/ws/src/app.ts".to_owned()),
        source_maps: Some(true),
        ..LaunchConfiguration::default()
    };
    let initial_bp = BreakpointSpec::new("bp-1", "/ws/src/app.ts", 12);

    let root_snap = manager
        .start_root_session(
            DebugAdapterKind::Node,
            AdapterLaunchSpec::TcpAttach { addr },
            &cfg,
            &[initial_bp],
            &[],
        )
        .await
        .expect("start root session without deadlock");

    // Wait for child session to spawn and hit breakpoint.
    let mut child_session_id: Option<String> = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(100), events.recv()).await {
            Ok(Ok(DebugEvent::Stopped { session_id, .. }))
                if session_id != root_snap.session_id =>
            {
                child_session_id = Some(session_id);
                break;
            }
            _ => {}
        }
    }

    let child_id = child_session_id.expect("child session should stop at breakpoint");
    assert!(
        saw_pending_target.load(Ordering::SeqCst),
        "child launch must forward __pendingTargetId verbatim"
    );
    assert!(
        saw_child_breakpoints.load(Ordering::SeqCst) >= 1,
        "child session must receive initial tree breakpoints"
    );

    let all_sessions = manager.list_sessions().await;
    assert_eq!(all_sessions.len(), 2);
    let child_snap = manager
        .refresh_session_snapshot(&child_id)
        .await
        .expect("refresh child snapshot");
    assert_eq!(
        child_snap.parent_session_id.as_deref(),
        Some(root_snap.session_id.as_str())
    );
    assert_eq!(child_snap.state, DebugSessionState::Paused);
    assert_eq!(child_snap.active_file.as_deref(), Some("/ws/src/app.ts"));
    assert_eq!(child_snap.active_line, Some(12));

    let child_client = manager.get_client(&child_id).await.expect("child client");
    let vars = child_client.variables(500).await.expect("child variables");
    assert_eq!(vars[0].name, "answer");
    assert_eq!(vars[0].value, "42");

    let eval = child_client
        .evaluate("answer * 2", Some(100), DebugEvaluateContext::Repl)
        .await
        .expect("evaluate on child");
    assert_eq!(eval.result, "84");

    // Stopping parent session MUST cleanly terminate child AND parent!
    manager
        .stop_session_tree(&root_snap.session_id, true)
        .await
        .expect("stop parent tree");
    assert!(manager.list_sessions().await.is_empty());
    assert!(child_disconnected.load(Ordering::SeqCst));
    assert!(parent_disconnected.load(Ordering::SeqCst));

    // Verify zero Arc reference cycle / background task leaks after stopping the session tree.
    let weak_mgr = Arc::downgrade(&manager);
    tokio::task::yield_now().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        Arc::strong_count(&manager),
        1,
        "no background task may hold a strong Arc<DebugSessionManager> after stop_session_tree"
    );
    drop(manager);
    assert!(
        weak_mgr.upgrade().is_none(),
        "DebugSessionManager must be completely dropped with zero reference cycles"
    );
}

struct RecordingTerminalRunner {
    spawned: Arc<AsyncMutex<Vec<TerminalSpawnRequest>>>,
    closed: Arc<AsyncMutex<Vec<String>>>,
}

impl TerminalRunner for RecordingTerminalRunner {
    fn spawn_in_terminal(
        &self,
        request: TerminalSpawnRequest,
        on_output: Arc<dyn Fn(String) + Send + Sync>,
    ) -> TerminalRunnerFuture<RunInTerminalResponse> {
        let spawned = Arc::clone(&self.spawned);
        Box::pin(async move {
            spawned.lock().await.push(request);
            on_output("terminal boot ok\n".to_owned());
            Ok(RunInTerminalResponse {
                process_id: Some(4242),
                shell_process_id: None,
                terminal_session_id: Some("term-99".to_owned()),
            })
        })
    }

    fn close_terminal(&self, terminal_session_id: String) -> TerminalRunnerFuture<()> {
        let closed = Arc::clone(&self.closed);
        Box::pin(async move {
            closed.lock().await.push(terminal_session_id);
            Ok(())
        })
    }
}

#[tokio::test]
async fn run_in_terminal_reverse_request_delegates_and_closes_on_stop() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let saw_process_id = Arc::new(AtomicUsize::new(0));
    let spid = Arc::clone(&saw_process_id);

    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        let mut seq = 1u64;
        while let Ok(Some(msg)) = read_dap_message(&mut reader).await {
            match msg {
                DapMessage::Request(req) => match req.command.as_str() {
                    "initialize" => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(
                                seq,
                                req.seq,
                                "initialize",
                                Some(json!({ "supportsConfigurationDoneRequest": true })),
                            ),
                        )
                        .await;
                        seq += 1;
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::event(seq, "initialized", None),
                        )
                        .await;
                        seq += 1;
                    }
                    "launch" => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::request(
                                seq,
                                "runInTerminal",
                                Some(json!({
                                    "kind": "integrated",
                                    "title": "Node Debuggee",
                                    "cwd": "/tmp",
                                    "args": ["node", "index.js"],
                                    "argsCanBeInterpretedByShell": true,
                                    "env": {
                                        "NODE_OPTIONS": "--require loader.js",
                                        "UNSET_ME": null
                                    }
                                })),
                            ),
                        )
                        .await;
                        seq += 1;
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, req.seq, "launch", None),
                        )
                        .await;
                        seq += 1;
                    }
                    "disconnect" => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, req.seq, "disconnect", None),
                        )
                        .await;
                        break;
                    }
                    other => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, req.seq, other, None),
                        )
                        .await;
                        seq += 1;
                    }
                },
                DapMessage::Response(resp) if resp.command == "runInTerminal" && resp.success => {
                    if let Some(pid) = resp
                        .body
                        .as_ref()
                        .and_then(|b| b.get("processId"))
                        .and_then(Value::as_u64)
                    {
                        spid.store(pid as usize, Ordering::SeqCst);
                    }
                }
                _ => {}
            }
        }
    });

    let spawned = Arc::new(AsyncMutex::new(Vec::new()));
    let closed = Arc::new(AsyncMutex::new(Vec::new()));
    let runner = Arc::new(RecordingTerminalRunner {
        spawned: Arc::clone(&spawned),
        closed: Arc::clone(&closed),
    });
    let manager = Arc::new(DebugSessionManager::new().with_terminal_runner(runner));
    let mut events = manager.subscribe();

    let cfg = LaunchConfiguration {
        name: "Run In Terminal".to_owned(),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        console: Some("integratedTerminal".to_owned()),
        ..LaunchConfiguration::default()
    };

    let snap = manager
        .start_root_session(
            DebugAdapterKind::Node,
            AdapterLaunchSpec::TcpAttach { addr },
            &cfg,
            &[],
            &[],
        )
        .await
        .expect("start session");

    let mut run_in_terminal_count = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        if saw_process_id.load(Ordering::SeqCst) == 4242 && run_in_terminal_count > 0 {
            // Drain briefly to guarantee no duplicate `RunInTerminal` event is emitted.
            let drain_until = tokio::time::Instant::now() + Duration::from_millis(120);
            while tokio::time::Instant::now() < drain_until {
                if let Ok(Ok(DebugEvent::RunInTerminal { .. })) =
                    tokio::time::timeout(Duration::from_millis(30), events.recv()).await
                {
                    run_in_terminal_count += 1;
                }
            }
            break;
        }
        if let Ok(Ok(DebugEvent::RunInTerminal {
            terminal_session_id,
            pid,
            ..
        })) = tokio::time::timeout(Duration::from_millis(80), events.recv()).await
        {
            assert_eq!(terminal_session_id, "term-99");
            assert_eq!(pid, Some(4242));
            run_in_terminal_count += 1;
        }
    }

    assert_eq!(saw_process_id.load(Ordering::SeqCst), 4242);
    assert_eq!(
        run_in_terminal_count, 1,
        "each runInTerminal request must emit strictly one DebugEvent::RunInTerminal"
    );
    let calls = spawned.lock().await;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].args, vec!["node", "index.js"]);
    assert!(
        calls[0].args_can_be_interpreted_by_shell,
        "argsCanBeInterpretedByShell must be forwarded to TerminalRunner"
    );
    assert_eq!(
        calls[0].env.get("NODE_OPTIONS").and_then(|v| v.as_deref()),
        Some("--require loader.js")
    );
    assert_eq!(
        calls[0].env.get("UNSET_ME"),
        Some(&None),
        "null env entries must be forwarded as None so TerminalRunner can unset them"
    );
    drop(calls);

    manager
        .stop_session_tree(&snap.session_id, false)
        .await
        .expect("stop tree");
    assert_eq!(*closed.lock().await, vec!["term-99".to_owned()]);

    let weak_mgr = Arc::downgrade(&manager);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(Arc::strong_count(&manager), 1);
    drop(manager);
    assert!(weak_mgr.upgrade().is_none());
}

#[tokio::test]
async fn adapter_crash_mid_request_resolves_pending_requests_promptly() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        let mut seq = 1u64;
        while let Ok(Some(msg)) = read_dap_message(&mut reader).await {
            if let DapMessage::Request(req) = msg {
                match req.command.as_str() {
                    "initialize" => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(
                                seq,
                                req.seq,
                                "initialize",
                                Some(json!({ "supportsConfigurationDoneRequest": true })),
                            ),
                        )
                        .await;
                        seq += 1;
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::event(seq, "initialized", None),
                        )
                        .await;
                        seq += 1;
                    }
                    "launch" | "configurationDone" => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, req.seq, req.command, None),
                        )
                        .await;
                        seq += 1;
                    }
                    "evaluate" => {
                        // Simulate sudden adapter crash / socket drop mid-request!
                        drop(write_half);
                        return;
                    }
                    other => {
                        let _ = send_dap(
                            &mut write_half,
                            &DapMessage::response_ok(seq, req.seq, other, None),
                        )
                        .await;
                        seq += 1;
                    }
                }
            }
        }
    });

    let manager = Arc::new(DebugSessionManager::new());
    let cfg = LaunchConfiguration {
        name: "Crash Test".to_owned(),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        ..LaunchConfiguration::default()
    };

    let snap = manager
        .start_root_session(
            DebugAdapterKind::Node,
            AdapterLaunchSpec::TcpAttach { addr },
            &cfg,
            &[],
            &[],
        )
        .await
        .expect("start session");

    let client = manager.get_client(&snap.session_id).await.expect("client");
    let start = tokio::time::Instant::now();
    let eval_err = client
        .evaluate("boom()", None, DebugEvaluateContext::Repl)
        .await
        .expect_err("evaluate must fail immediately on adapter EOF");
    assert_eq!(eval_err.code, DcErrorCode::IoError);
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "pending request must fail promptly on crash, not hit 15s timeout"
    );

    manager
        .stop_session_tree(&snap.session_id, false)
        .await
        .expect("cleanup crashed session");
}
