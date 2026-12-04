//! End-to-end DAP 1.60+ lifecycle integration tests against [`MockDapServer`]
//! over `tokio::io::duplex` and loopback TCP transports.

use dc_debug::{
    BreakpointManager, BreakpointSpec, BreakpointUpdate, DapClient, DebugAdapterKind,
    DebugEvaluateContext, DebugEvent, DebugSessionState, LaunchConfiguration, LaunchRequestKind,
    MOCK_DEFAULT_PROGRAM, MOCK_DEFAULT_SOURCE_LINES, MockDapServer, MockDapSession, OutputCategory,
    ThreadState, extract_inline_values,
};
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::broadcast;

async fn recv_matching<F>(rx: &mut broadcast::Receiver<DebugEvent>, mut pred: F) -> DebugEvent
where
    F: FnMut(&DebugEvent) -> bool,
{
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let evt = rx.recv().await.expect("event channel should stay open");
            if pred(&evt) {
                return evt;
            }
        }
    })
    .await
    .expect("timed out waiting for expected DebugEvent")
}

#[tokio::test]
async fn full_dap_lifecycle_over_duplex_streams() {
    let session = MockDapSession::spawn("sess-full-lifecycle");
    let client = session.client();
    let mut events = client.subscribe();

    // 1. Initialize & verify adapter capabilities + initialized event
    let caps = client
        .initialize(DebugAdapterKind::Mock.adapter_id())
        .await
        .expect("initialize");
    assert!(caps.supports_configuration_done_request);
    assert!(caps.supports_conditional_breakpoints);
    assert!(caps.supports_hit_conditional_breakpoints);
    assert!(caps.supports_log_points);
    assert!(caps.supports_set_variable);
    assert!(caps.supports_evaluate_for_hovers);
    assert_eq!(caps.exception_breakpoint_filters.len(), 2);

    let init_evt =
        recv_matching(&mut events, |e| matches!(e, DebugEvent::Initialized { .. })).await;
    assert_eq!(
        init_evt,
        DebugEvent::Initialized {
            session_id: "sess-full-lifecycle".to_owned(),
        }
    );

    // 2. Launch target program
    let config = LaunchConfiguration {
        name: "Checkout Mock".to_owned(),
        r#type: "mock".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(MOCK_DEFAULT_PROGRAM.to_owned()),
        stop_on_entry: Some(false),
        ..LaunchConfiguration::default()
    };
    client.launch(&config).await.expect("launch");

    // 3. Configure logpoint + false conditional + true conditional + regular breakpoint
    let mut logpoint = BreakpointSpec::new("bp-log", MOCK_DEFAULT_PROGRAM, 7);
    logpoint.log_message = Some("Order started for {user.name} (id={user.id})".to_owned());

    let mut false_cond = BreakpointSpec::new("bp-cond-false", MOCK_DEFAULT_PROGRAM, 8);
    false_cond.condition = Some("subtotal === 999".to_owned());

    let mut true_cond = BreakpointSpec::new("bp-cond-true", MOCK_DEFAULT_PROGRAM, 9);
    true_cond.condition = Some("user.id === 42".to_owned());

    let line_bp = BreakpointSpec::new("bp-line-11", MOCK_DEFAULT_PROGRAM, 11);

    let verified = client
        .set_breakpoints(
            MOCK_DEFAULT_PROGRAM,
            &[logpoint, false_cond, true_cond, line_bp],
        )
        .await
        .expect("setBreakpoints");
    assert_eq!(verified.len(), 4);
    assert!(verified.iter().all(|bp| bp.verified));
    let expected_hit_adapter_id = verified[2]
        .adapter_id
        .expect("adapter id for conditional breakpoint");

    // 4. Configure exception breakpoints & signal configurationDone
    client
        .set_exception_breakpoints(&["uncaught".to_owned()])
        .await
        .expect("setExceptionBreakpoints");
    client
        .configuration_done()
        .await
        .expect("configurationDone");

    // 5. Expect logpoint output event first (without stopping) and stopped at line 9
    let log_evt = recv_matching(&mut events, |e| {
        matches!(
            e,
            DebugEvent::Output {
                category: OutputCategory::Logpoint,
                ..
            }
        )
    })
    .await;
    match log_evt {
        DebugEvent::Output {
            output,
            source,
            line,
            ..
        } => {
            assert_eq!(output, "Order started for Ada (id=42)");
            assert_eq!(source.as_deref(), Some(MOCK_DEFAULT_PROGRAM));
            assert_eq!(line, Some(7));
        }
        other => panic!("unexpected event: {other:?}"),
    }

    let stopped_evt = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    match stopped_evt {
        DebugEvent::Stopped {
            reason,
            thread_id,
            hit_breakpoint_ids,
            ..
        } => {
            assert_eq!(reason, "breakpoint");
            assert_eq!(thread_id, Some(1));
            assert_eq!(hit_breakpoint_ids, vec![expected_hit_adapter_id]);
        }
        other => panic!("unexpected event: {other:?}"),
    }
    assert_eq!(client.state(), DebugSessionState::Paused);

    // 6. Inspect threads and call stack (including Just My Code library frame detection)
    let threads = client.threads().await.expect("threads");
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].state, ThreadState::Stopped);

    let frames = client.stack_trace(1, None, None).await.expect("stackTrace");
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].name, "calculateTotal");
    assert_eq!(frames[0].line, 9);
    assert!(!frames[0].is_library);
    assert!(frames[2].is_library);

    // 7. Inspect scopes & variables (including nested Hover DataTip child expansion)
    let scopes = client.scopes(frames[0].id).await.expect("scopes");
    assert_eq!(scopes.len(), 3);
    assert_eq!(scopes[0].name, "Locals");
    assert!(scopes[2].expensive);

    let locals_ref = scopes[0].variables_reference;
    let locals = client.variables(locals_ref).await.expect("locals");
    let subtotal = locals
        .iter()
        .find(|v| v.name == "subtotal")
        .expect("subtotal variable");
    assert_eq!(subtotal.value, "60");

    let user_var = locals
        .iter()
        .find(|v| v.name == "user")
        .expect("user variable");
    assert!(user_var.variables_reference > 0);

    let user_children = client
        .variables(user_var.variables_reference)
        .await
        .expect("expand user children");
    assert_eq!(user_children.len(), 3);
    assert_eq!(user_children[0].name, "id");
    assert_eq!(user_children[0].value, "42");
    assert_eq!(user_children[1].name, "name");
    assert_eq!(user_children[1].value, "Ada");

    // 8. Mutate a variable in place with setVariable & verify via variables + evaluate
    let mutated = client
        .set_variable(locals_ref, "subtotal", "100")
        .await
        .expect("setVariable");
    assert_eq!(mutated.value, "100");
    assert!(mutated.changed);

    let eval_math = client
        .evaluate(
            "subtotal + 8",
            Some(frames[0].id),
            DebugEvaluateContext::Watch,
        )
        .await
        .expect("evaluate math");
    assert!(!eval_math.is_error);
    assert_eq!(eval_math.result, "108");

    let eval_hover = client
        .evaluate("user", Some(frames[0].id), DebugEvaluateContext::Hover)
        .await
        .expect("evaluate hover");
    assert!(!eval_hover.is_error);
    assert_eq!(eval_hover.variables_reference, user_var.variables_reference);

    let eval_err = client
        .evaluate(
            "unknownIdentifier",
            Some(frames[0].id),
            DebugEvaluateContext::Repl,
        )
        .await
        .expect("evaluate error should return structured WatchEvaluationResult");
    assert!(eval_err.is_error);
    assert!(eval_err.error_message.is_some());

    // 9. Step Into -> enters `applyDiscount` at line 2 with `calculateTotal` caller frame
    client.step_in(1).await.expect("stepIn");
    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    let inner_frames = client
        .stack_trace(1, None, None)
        .await
        .expect("inner stack");
    assert_eq!(inner_frames[0].name, "applyDiscount");
    assert_eq!(inner_frames[0].line, 2);
    assert_eq!(inner_frames[1].name, "calculateTotal");
    assert_eq!(inner_frames[1].line, 9);

    // 10. Step Over (next) -> advances inside `applyDiscount` to line 3
    client.next(1).await.expect("next inside applyDiscount");
    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    let stepped_frames = client
        .stack_trace(1, None, None)
        .await
        .expect("stepped stack");
    assert_eq!(stepped_frames[0].name, "applyDiscount");
    assert_eq!(stepped_frames[0].line, 3);

    // 11. Step Out -> returns to `calculateTotal` at line 10
    client.step_out(1).await.expect("stepOut");
    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    let out_frames = client
        .stack_trace(1, None, None)
        .await
        .expect("stepOut stack");
    assert_eq!(out_frames[0].name, "calculateTotal");
    assert_eq!(out_frames[0].line, 10);

    // Extract WebStorm-style inline values for the current frame
    let out_scopes = client.scopes(out_frames[0].id).await.expect("out scopes");
    let out_vars = client
        .variables(out_scopes[0].variables_reference)
        .await
        .expect("out locals");
    let prev_map = BTreeMap::from([("tax".to_owned(), "0".to_owned())]);
    let inline = extract_inline_values(
        MOCK_DEFAULT_PROGRAM,
        MOCK_DEFAULT_SOURCE_LINES,
        out_frames[0].line,
        &out_vars,
        &prev_map,
    );
    let tax_inline = inline.iter().find(|i| i.name == "tax").expect("tax inline");
    assert_eq!(tax_inline.line, 10);
    assert_eq!(tax_inline.value, "10.8");
    assert!(tax_inline.changed);

    // 12. Continue -> hits breakpoint at line 11 (`total = 64.8`)
    let all_cont = client.continue_execution(1).await.expect("continue");
    assert!(all_cont);
    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    let bp11_frames = client.stack_trace(1, None, None).await.expect("bp11 stack");
    assert_eq!(bp11_frames[0].line, 11);

    let snap = client.snapshot();
    assert_eq!(snap.active_line, Some(11));
    assert_eq!(snap.active_file.as_deref(), Some(MOCK_DEFAULT_PROGRAM));
    assert_eq!(snap.state, DebugSessionState::Paused);

    // 13. Terminate & disconnect cleanly
    client.terminate(false).await.expect("terminate");
    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Terminated { .. })).await;
    assert_eq!(client.state(), DebugSessionState::Terminated);

    client.disconnect(true).await.expect("disconnect");
    session.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn step_over_skips_nested_function_and_supports_pause() {
    let session = MockDapSession::spawn("sess-step-over");
    let client = session.client();
    let mut events = client.subscribe();

    client.initialize("mock").await.expect("init");
    let config = LaunchConfiguration {
        name: "Entry Stop".to_owned(),
        r#type: "mock".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(MOCK_DEFAULT_PROGRAM.to_owned()),
        stop_on_entry: Some(true),
        ..LaunchConfiguration::default()
    };
    client.launch(&config).await.expect("launch");
    client.configuration_done().await.expect("configDone");

    // Stops on entry at line 7
    let evt = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    assert!(matches!(evt, DebugEvent::Stopped { reason, .. } if reason == "entry"));

    // Step over: 7 -> 8 -> 9 -> 10 (skipping `applyDiscount` lines 2 and 3!)
    for expected_line in [8_u32, 9, 10] {
        client.next(1).await.expect("next");
        let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
        let frames = client.stack_trace(1, None, None).await.expect("stack");
        assert_eq!(frames[0].name, "calculateTotal");
        assert_eq!(frames[0].line, expected_line);
    }

    // Explicit pause request emits stopped with reason "pause"
    client.pause(1).await.expect("pause");
    let pause_evt = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    assert!(matches!(pause_evt, DebugEvent::Stopped { reason, .. } if reason == "pause"));

    client.disconnect(true).await.expect("disconnect");
    session.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn breakpoint_manager_groups_and_hit_conditions_drive_dap_session() {
    let mut mgr = BreakpointManager::new();
    mgr.create_group("Checkout", None).expect("group");

    let bp_disabled_group = mgr.add(BreakpointSpec::new("", MOCK_DEFAULT_PROGRAM, 7));
    mgr.assign_to_group(&bp_disabled_group.id, Some("Checkout".to_owned()))
        .expect("assign");
    mgr.set_group_enabled("Checkout", false)
        .expect("disable group");

    let bp_hit = mgr.add(BreakpointSpec::new("", MOCK_DEFAULT_PROGRAM, 10));
    mgr.update(
        &bp_hit.id,
        BreakpointUpdate {
            hit_condition: Some(Some(">= 1".to_owned())),
            ..BreakpointUpdate::default()
        },
    )
    .expect("hit condition");

    // Only line 10 is active because the "Checkout" group is disabled
    let active = mgr.active_for_file(MOCK_DEFAULT_PROGRAM);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].line, 10);

    let session = MockDapSession::spawn("sess-bp-mgr");
    let client = session.client();
    let mut events = client.subscribe();

    client.initialize("mock").await.expect("init");
    let config = LaunchConfiguration {
        name: "Groups Test".to_owned(),
        r#type: "mock".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(MOCK_DEFAULT_PROGRAM.to_owned()),
        ..LaunchConfiguration::default()
    };
    client.launch(&config).await.expect("launch");
    client
        .set_breakpoints(MOCK_DEFAULT_PROGRAM, &active)
        .await
        .expect("setBreakpoints");
    client.configuration_done().await.expect("configDone");

    let _ = recv_matching(&mut events, |e| matches!(e, DebugEvent::Stopped { .. })).await;
    let frames = client.stack_trace(1, None, None).await.expect("stack");
    assert_eq!(frames[0].line, 10);

    client.disconnect(true).await.expect("disconnect");
    session.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn dap_client_connects_over_tcp_transport() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback tcp");
    let addr = listener.local_addr().expect("local addr");

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept client");
        let (reader, writer) = stream.into_split();
        MockDapServer::new().run(reader, writer).await
    });

    let client = DapClient::connect_tcp(
        "sess-tcp",
        "TCP Mock DAP",
        DebugAdapterKind::Mock,
        &addr.to_string(),
    )
    .await
    .expect("connect tcp");

    let caps = client
        .initialize("mock")
        .await
        .expect("initialize over tcp");
    assert!(caps.supports_log_points);

    let threads = client.threads().await.expect("threads over tcp");
    assert_eq!(threads.len(), 2);

    client.disconnect(true).await.expect("disconnect tcp");
    client.shutdown().await.expect("shutdown tcp client");
    server_task.await.expect("server join").expect("server ok");
}

#[tokio::test]
async fn attach_mode_and_request_timeout_behave_deterministically() {
    // 1. Attach flow over duplex streams
    let session = MockDapSession::spawn("sess-attach");
    let client = session.client();
    client.initialize("pwa-node").await.expect("init attach");

    let attach_cfg = LaunchConfiguration {
        name: "Attach Node".to_owned(),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Attach,
        host: Some("127.0.0.1".to_owned()),
        port: Some(9229),
        stop_on_entry: Some(true),
        ..LaunchConfiguration::default()
    };
    client.attach(&attach_cfg).await.expect("attach");
    client.configuration_done().await.expect("configDone");
    client.disconnect(false).await.expect("disconnect attach");
    session.shutdown().await.expect("shutdown attach");

    // 2. Request timeout against an unresponsive duplex endpoint
    let (client_to_server_w, _silent_reader) = tokio::io::duplex(1024);
    let (_silent_writer, server_to_client_r) = tokio::io::duplex(1024);
    let timeout_client = DapClient::from_io(
        "sess-timeout",
        "Silent Adapter",
        DebugAdapterKind::Mock,
        server_to_client_r,
        client_to_server_w,
    )
    .with_request_timeout(Duration::from_millis(40));

    let err = timeout_client
        .initialize("mock")
        .await
        .expect_err("should time out against silent server");
    assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
    timeout_client.shutdown().await.expect("shutdown timeout");
}
