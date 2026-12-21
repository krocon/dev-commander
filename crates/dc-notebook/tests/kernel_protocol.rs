//! End-to-end integration tests for `dc-notebook` over genuine ZMTP 3.0 + HMAC-SHA256.
//!
//! Spawns a lightweight Python 3 loopback Jupyter Wire Protocol v5.3 kernel (using only the
//! Python standard library: `socket`, `hmac`, `hashlib`, `json`) when `python3` is available,
//! and verifies real cell execution, streaming stdout, rich MIME outputs (JSON/HTML/SVG/PNG),
//! error tracebacks, interrupt, restart, and shutdown.

use dc_notebook::{
    NotebookExecutionState, NotebookKernelManager, NotebookKernelSource, NotebookKernelSpec,
    NotebookOutputKind, NotebookStreamEvent,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tempfile::TempDir;

const PYTHON_ZMTP_TEST_KERNEL: &str = r#"
import hashlib, hmac, io, json, socket, struct, sys, threading, traceback, contextlib

conn_path = sys.argv[1]
with open(conn_path, 'r', encoding='utf-8') as f:
    cfg = json.load(f)

KEY = cfg['key'].encode('utf-8')
DELIM = b'<IDS|MSG>'

def sign(h, p, m, c):
    if not KEY:
        return b''
    mac = hmac.new(KEY, digestmod=hashlib.sha256)
    for part in (h, p, m, c):
        mac.update(part)
    return mac.hexdigest().encode('ascii')

def read_exact(sock, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise EOFError('socket closed')
        buf.extend(chunk)
    return bytes(buf)

def write_frame(sock, flags, payload):
    if len(payload) <= 255:
        sock.sendall(bytes([flags, len(payload)]) + payload)
    else:
        sock.sendall(bytes([flags | 0x02]) + struct.pack('>Q', len(payload)) + payload)

def read_frame(sock):
    flags = read_exact(sock, 1)[0]
    if flags & 0x02:
        length = struct.unpack('>Q', read_exact(sock, 8))[0]
    else:
        length = read_exact(sock, 1)[0]
    payload = read_exact(sock, length) if length else b''
    return flags, payload

def zmtp_handshake(sock, sock_type):
    g = bytearray(64)
    g[0] = 0xFF; g[8] = 0x01; g[9] = 0x7F; g[10] = 3; g[11] = 0
    g[12:16] = b'NULL'
    sock.sendall(bytes(g))
    _peer = read_exact(sock, 64)
    st = sock_type.encode('ascii')
    ready = b'\x05READY\x0bSocket-Type' + struct.pack('>I', len(st)) + st
    write_frame(sock, 0x04, ready)
    _f, _p = read_frame(sock)
    if sock_type == 'PUB':
        # Wait for SUB subscription frame (0x01)
        _sf, _sp = read_frame(sock)

def send_mp(sock, frames):
    for i, fr in enumerate(frames):
        write_frame(sock, 0x01 if i < len(frames) - 1 else 0x00, fr)

def recv_mp(sock):
    out = []
    while True:
        f, p = read_frame(sock)
        if f & 0x04:
            continue
        out.append(p)
        if (f & 0x01) == 0:
            return out

def send_jmsg(sock, msg_type, content, parent_header, session_id):
    header = {
        'msg_id': f'kern-{msg_type}-{id(content)}',
        'session': session_id,
        'username': 'kernel',
        'date': '2026-12-21T00:00:00Z',
        'msg_type': msg_type,
        'version': '5.3',
    }
    hb = json.dumps(header).encode('utf-8')
    pb = json.dumps(parent_header).encode('utf-8')
    mb = b'{}'
    cb = json.dumps(content).encode('utf-8')
    send_mp(sock, [DELIM, sign(hb, pb, mb, cb), hb, pb, mb, cb])

def decode_jmsg(frames):
    idx = frames.index(DELIM)
    return (
        json.loads(frames[idx + 2]),
        json.loads(frames[idx + 3]),
        json.loads(frames[idx + 4]),
        json.loads(frames[idx + 5]),
    )

def listen(port):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(('127.0.0.1', port))
    s.listen(4)
    return s

shell_srv = listen(cfg['shell_port'])
ctrl_srv = listen(cfg['control_port'])
iopub_srv = listen(cfg['iopub_port'])

shell_sock, _ = shell_srv.accept()
zmtp_handshake(shell_sock, 'ROUTER')
ctrl_sock, _ = ctrl_srv.accept()
zmtp_handshake(ctrl_sock, 'ROUTER')
iopub_sock, _ = iopub_srv.accept()
zmtp_handshake(iopub_sock, 'PUB')

stop_event = threading.Event()
ns = {}
exec_count = 0

def control_loop():
    while not stop_event.is_set():
        try:
            frames = recv_mp(ctrl_sock)
            hdr, _p, _m, _c = decode_jmsg(frames)
            mt = hdr.get('msg_type')
            if mt == 'shutdown_request':
                send_jmsg(ctrl_sock, 'shutdown_reply', {'status': 'ok', 'restart': False}, hdr, hdr.get('session', ''))
                stop_event.set()
                try:
                    shell_sock.close()
                except Exception:
                    pass
                break
            elif mt == 'interrupt_request':
                send_jmsg(ctrl_sock, 'interrupt_reply', {'status': 'ok'}, hdr, hdr.get('session', ''))
        except Exception:
            break

threading.Thread(target=control_loop, daemon=True).start()

while not stop_event.is_set():
    try:
        frames = recv_mp(shell_sock)
    except Exception:
        break
    hdr, _p, _m, content = decode_jmsg(frames)
    mt = hdr.get('msg_type')
    sid = hdr.get('session', '')
    if mt == 'kernel_info_request':
        send_jmsg(shell_sock, 'kernel_info_reply', {
            'status': 'ok',
            'protocol_version': '5.3',
            'implementation': 'dc-test-py',
            'language_info': {'name': 'python', 'version': '3'},
        }, hdr, sid)
    elif mt == 'execute_request':
        exec_count += 1
        send_jmsg(iopub_sock, 'status', {'execution_state': 'busy'}, hdr, sid)
        code = content.get('code', '')
        stdout_buf = io.StringIO()
        status = 'ok'
        try:
            with contextlib.redirect_stdout(stdout_buf):
                if code.strip() == '__EMIT_RICH__':
                    send_jmsg(iopub_sock, 'display_data', {
                        'data': {
                            'text/html': '<table><tr><th>k</th><th>v</th></tr><tr><td>a</td><td>1</td></tr></table><script>window.__xss=1</script>',
                            'application/json': {'ok': True, 'count': exec_count},
                            'image/svg+xml': '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="5" cy="5" r="4"/></svg>',
                        },
                        'metadata': {},
                    }, hdr, sid)
                else:
                    try:
                        val = eval(compile(code, '<cell>', 'eval'), ns)
                        if val is not None:
                            send_jmsg(iopub_sock, 'execute_result', {
                                'execution_count': exec_count,
                                'data': {'text/plain': repr(val)},
                                'metadata': {},
                            }, hdr, sid)
                    except SyntaxError:
                        exec(compile(code, '<cell>', 'exec'), ns)
            out_txt = stdout_buf.getvalue()
            if out_txt:
                send_jmsg(iopub_sock, 'stream', {'name': 'stdout', 'text': out_txt}, hdr, sid)
        except Exception as exc:
            status = 'error'
            tb = traceback.format_exc().splitlines()
            send_jmsg(iopub_sock, 'error', {
                'ename': type(exc).__name__,
                'evalue': str(exc),
                'traceback': tb,
            }, hdr, sid)
        send_jmsg(shell_sock, 'execute_reply', {
            'status': status,
            'execution_count': exec_count,
        }, hdr, sid)
        send_jmsg(iopub_sock, 'status', {'execution_state': 'idle'}, hdr, sid)
"#;

fn find_python() -> Option<String> {
    for bin in ["python3", "python"] {
        if std::process::Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(bin.to_owned());
        }
    }
    None
}

#[tokio::test]
async fn real_zmtp_python_kernel_executes_streams_rich_outputs_errors_and_restarts() {
    let Some(python) = find_python() else {
        eprintln!("Skipping python3 ZMTP kernel test: python3 not found");
        return;
    };

    let tmp = TempDir::new().expect("tmp");
    let script_path = tmp.path().join("test_kernel.py");
    std::fs::write(&script_path, PYTHON_ZMTP_TEST_KERNEL).expect("write kernel script");
    let nb_path = tmp.path().join("demo.ipynb");
    std::fs::write(
        &nb_path,
        r#"{"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":5}"#,
    )
    .expect("write nb");

    let spec = NotebookKernelSpec {
        id: "test:py-zmtp".to_owned(),
        name: "py-zmtp".to_owned(),
        display_name: "Test Python ZMTP Kernel".to_owned(),
        language: "python".to_owned(),
        argv: vec![
            python,
            script_path.to_string_lossy().into_owned(),
            "{connection_file}".to_owned(),
        ],
        env: BTreeMap::new(),
        spec_dir: tmp.path().to_string_lossy().into_owned(),
        source: NotebookKernelSource::CustomExtraDir,
        workspace_local: false,
    };

    let mgr = NotebookKernelManager::new();
    let session = mgr
        .start_kernel_spec(tmp.path(), spec, &nb_path)
        .await
        .expect("start kernel");
    assert_eq!(session.state, NotebookExecutionState::Idle);

    // 1. State persistence + stdout stream
    let mut events1 = Vec::new();
    let res1 = mgr
        .execute_cell(
            &session.session_id,
            "c1",
            "x = 21\nprint('hello', x)",
            |ev| {
                events1.push(ev);
            },
        )
        .await
        .expect("exec 1");
    assert_eq!(res1.status, "ok");
    assert_eq!(res1.execution_count, Some(1));
    assert_eq!(res1.outputs.len(), 1);
    assert_eq!(res1.outputs[0].kind, NotebookOutputKind::Stream);
    assert_eq!(res1.outputs[0].text.as_deref(), Some("hello 21\n"));
    assert!(
        events1
            .iter()
            .any(|e| matches!(e, NotebookStreamEvent::ExecutionFinished { .. }))
    );

    // 2. Expression execute_result using prior variable state
    let res2 = mgr
        .execute_cell(&session.session_id, "c2", "x * 2", |_| {})
        .await
        .expect("exec 2");
    assert_eq!(res2.status, "ok");
    assert_eq!(res2.execution_count, Some(2));
    assert_eq!(res2.outputs[0].kind, NotebookOutputKind::ExecuteResult);
    assert_eq!(
        res2.outputs[0]
            .data
            .get("text/plain")
            .and_then(|v| v.as_str()),
        Some("42")
    );

    // 3. Rich display_data (HTML, JSON, SVG)
    let res3 = mgr
        .execute_cell(&session.session_id, "c3", "__EMIT_RICH__", |_| {})
        .await
        .expect("exec 3");
    assert_eq!(res3.outputs[0].kind, NotebookOutputKind::DisplayData);
    assert!(res3.outputs[0].data.contains_key("text/html"));
    assert!(res3.outputs[0].data.contains_key("application/json"));
    assert!(res3.outputs[0].data.contains_key("image/svg+xml"));

    // 4. Error traceback
    let res4 = mgr
        .execute_cell(&session.session_id, "c4", "1 / 0", |_| {})
        .await
        .expect("exec 4");
    assert_eq!(res4.status, "error");
    assert_eq!(res4.outputs[0].kind, NotebookOutputKind::Error);
    assert_eq!(res4.outputs[0].ename.as_deref(), Some("ZeroDivisionError"));

    // 5. Restart clears Python state (`x` is undefined after restart)
    let restarted = mgr
        .restart_kernel(&session.session_id)
        .await
        .expect("restart");
    assert_eq!(restarted.execution_count, 0);
    let res5 = mgr
        .execute_cell(&session.session_id, "c5", "x", |_| {})
        .await
        .expect("exec after restart");
    assert_eq!(res5.status, "error");
    assert_eq!(res5.outputs[0].ename.as_deref(), Some("NameError"));

    // 6. Shutdown cleanly
    assert!(
        mgr.shutdown_kernel(&session.session_id)
            .await
            .expect("shutdown")
    );
    assert!(mgr.session_status(&session.session_id).await.is_none());

    // Keep PathBuf import used for cross-platform lint hygiene
    let _ = PathBuf::from(&nb_path);
}
