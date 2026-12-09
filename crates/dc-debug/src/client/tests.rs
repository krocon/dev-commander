use super::*;
use crate::mock::MockDapSession;
use crate::protocol::encode_dap_bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn speaks_strict_dap_wire_protocol_and_handles_reverse_requests() {
    let (client_io, mut server_io) = tokio::io::duplex(16 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);

    let server_task = tokio::spawn(async move {
        let mut reader = BufReader::new(&mut server_io);
        let req = read_dap_message(&mut reader)
            .await
            .expect("read initialize")
            .expect("request");
        let req_seq = match req {
            DapMessage::Request(r) => {
                assert_eq!(r.command, "initialize");
                let args = r.arguments.expect("initialize args");
                assert_eq!(
                    args.get("supportsRunInTerminalRequest")
                        .and_then(Value::as_bool),
                    Some(true)
                );
                assert_eq!(
                    args.get("supportsMemoryReferences")
                        .and_then(Value::as_bool),
                    Some(true)
                );
                r.seq
            }
            other => panic!("expected initialize request, got {other:?}"),
        };

        // Send an authentic raw wire JSON response using DAP-spec `"request_seq"` (NOT camelCase).
        let raw_resp = format!(
            r#"{{"seq":1,"type":"response","request_seq":{req_seq},"success":true,"command":"initialize","body":{{"supportsConfigurationDoneRequest":true,"supportsDisassembleRequest":true,"supportsReadMemoryRequest":true}}}}"#
        );
        let framed = encode_dap_bytes(raw_resp.as_bytes());
        reader
            .get_mut()
            .write_all(&framed)
            .await
            .expect("write init resp");
        reader.get_mut().flush().await.expect("flush init resp");

        // Send a reverse `startDebugging` request from adapter -> client and verify `"request_seq"` in reply.
        let rev = r#"{"seq":2,"type":"request","command":"startDebugging","arguments":{"request":"launch","configuration":{"name":"Child Node"}}}"#;
        reader
            .get_mut()
            .write_all(&encode_dap_bytes(rev.as_bytes()))
            .await
            .expect("write reverse req");
        reader.get_mut().flush().await.expect("flush reverse req");

        // Read raw bytes of reverse-request reply to confirm exact wire format `"request_seq":2`.
        let mut header_line = String::new();
        reader
            .read_line(&mut header_line)
            .await
            .expect("read header");
        let content_len: usize = header_line
            .trim()
            .strip_prefix("Content-Length:")
            .expect("content-length")
            .trim()
            .parse()
            .expect("len");
        let mut sep = String::new();
        reader.read_line(&mut sep).await.expect("read sep");
        let mut body_bytes = vec![0u8; content_len];
        reader.read_exact(&mut body_bytes).await.expect("read body");
        let reply_json = String::from_utf8(body_bytes).expect("utf8");
        assert!(
            reply_json.contains("\"request_seq\":2"),
            "reverse reply must use snake_case request_seq: {reply_json}"
        );
        assert!(reply_json.contains("\"success\":true"));
    });

    let client = DapClient::from_io(
        "strict-1",
        "Strict",
        DebugAdapterKind::CodeLldb,
        client_r,
        client_w,
    );
    let caps = client.initialize("codelldb").await.expect("initialize");
    assert!(caps.supports_disassemble_request);
    assert!(caps.supports_read_memory_request);

    server_task
        .await
        .expect("server verified strict wire format");
    client.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn executes_full_advanced_dap_commands_against_mock_adapter() {
    let session = MockDapSession::spawn("adv-1");
    let client = session.client();
    let caps = client.initialize("mock").await.expect("initialize");
    assert!(caps.supports_disassemble_request);
    assert!(caps.supports_read_memory_request);
    assert!(caps.supports_data_breakpoints);
    assert!(caps.supports_loaded_sources_request);

    let insns = client
        .disassemble("0x100003f40", 0, 0, 4, true)
        .await
        .expect("disassemble");
    assert!(!insns.is_empty());

    let (mem, raw) = client
        .read_memory("0x00007ff600104000", 0, 16, None)
        .await
        .expect("read_memory");
    assert_eq!(mem.total_bytes, raw.len());
    assert!(!mem.rows.is_empty());

    let written = client
        .write_memory("0x00007ff600104000", 0, b"TEST", false)
        .await
        .expect("write_memory");
    assert!(written >= 3);

    let fbps = client
        .set_function_breakpoints(&[FunctionBreakpoint {
            id: "f1".into(),
            name: "calculateTotal".into(),
            condition: None,
            hit_condition: None,
            enabled: true,
            verified: false,
        }])
        .await
        .expect("set_function_breakpoints");
    assert_eq!(fbps.len(), 1);
    assert!(fbps[0].verified);

    let info = client
        .data_breakpoint_info(Some(101), "total", Some(1))
        .await
        .expect("data_breakpoint_info");
    assert_eq!(info.data_id.as_deref(), Some("mem:total"));

    let dbps = client
        .set_data_breakpoints(&[DataBreakpoint {
            id: "d1".into(),
            data_id: "mem:total".into(),
            label: "total".into(),
            access_type: DataBreakpointAccess::Write,
            condition: None,
            hit_condition: None,
            enabled: true,
            verified: false,
        }])
        .await
        .expect("set_data_breakpoints");
    assert!(dbps[0].verified);

    let step_targets = client.step_in_targets(1).await.expect("step_in_targets");
    assert!(!step_targets.is_empty());

    let goto_targets = client
        .goto_targets("/workspace/src/checkout.ts", 8, None)
        .await
        .expect("goto_targets");
    assert!(!goto_targets.is_empty());
    client.goto(1, goto_targets[0].id).await.expect("goto");

    let sources = client.loaded_sources().await.expect("loaded_sources");
    assert!(!sources.is_empty());

    client.restart(None).await.expect("restart");
    client.shutdown().await.expect("shutdown");
}

#[cfg(unix)]
#[tokio::test]
async fn streams_adapter_stderr_into_output_events() {
    let client = DapClient::spawn_stdio(
        "stderr-1",
        "Stderr Test",
        DebugAdapterKind::LldbDap,
        Path::new("/bin/sh"),
        &[
            "-c".to_owned(),
            "echo 'adapter diag error' >&2; sleep 0.05".to_owned(),
        ],
        None,
        &BTreeMap::new(),
    )
    .expect("spawn sh");

    let mut rx = client.subscribe();
    let mut saw_stderr = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            && let DebugEvent::Output {
                category: OutputCategory::Stderr,
                output,
                ..
            } = ev
            && output.contains("adapter diag error")
        {
            saw_stderr = true;
            break;
        }
    }
    assert!(
        saw_stderr,
        "expected adapter stderr to be emitted as Output event"
    );
    client.shutdown().await.expect("shutdown");
}
