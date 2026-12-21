//! Real local debug adapter integration tests (`crates/dc-debug`).
//!
//! Marked `#[ignore]` so `cargo test --workspace` stays fast and NEVER reports fake-green
//! on machines where a specific debugger runtime/adapter is absent. Run locally installed
//! adapters explicitly via:
//!
//! ```sh
//! cargo test -p dc-debug --test real_adapters -- --ignored --nocapture
//! ```
//!
//! Each test ASSERTS its real adapter is present and exercises real Breakpoint -> Stop ->
//! Variables -> Step Over -> Evaluate -> Continue against a real target process.

use dc_debug::{
    AdapterLaunchSpec, BreakpointSpec, DebugAdapterInstaller, DebugAdapterKind,
    DebugEvaluateContext, DebugEvent, DebugSessionManager, DebugSessionState, LaunchConfiguration,
    LaunchRequestKind, detect_debug_adapters_with_adapters_dir, extract_inline_values,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

async fn wait_for_stopped_session(
    events: &mut tokio::sync::broadcast::Receiver<DebugEvent>,
    timeout: Duration,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(DebugEvent::Stopped { session_id, .. })) =
            tokio::time::timeout(Duration::from_millis(120), events.recv()).await
        {
            return Some(session_id);
        }
    }
    None
}

async fn wait_for_output_containing(
    events: &mut tokio::sync::broadcast::Receiver<DebugEvent>,
    needle: &str,
    timeout: Duration,
) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(DebugEvent::Output { output, .. })) =
            tokio::time::timeout(Duration::from_millis(120), events.recv()).await
            && output.contains(needle)
        {
            return true;
        }
    }
    false
}

#[tokio::test]
#[ignore = "requires local Python 3 + debugpy adapter (run with --ignored --nocapture)"]
async fn real_python_debugpy_breakpoint_step_variables_evaluate() {
    let temp = tempfile::Builder::new()
        .prefix("dc-debug-py-")
        .tempdir()
        .expect("temp dir");
    let script_path = temp.path().join("calc.py");
    std::fs::write(
        &script_path,
        "def compute(a, b):\n    total = a + b\n    doubled = total * 2\n    return doubled\n\nresult = compute(19, 23)\nprint(f'PY_RESULT={result}')\n",
    )
    .expect("write calc.py");

    let adapters_dir = dc_core::app_trust_config_dir().join("debug-adapters");
    let detected = detect_debug_adapters_with_adapters_dir(temp.path(), Some(&adapters_dir));
    let py_adapter = detected
        .into_iter()
        .find(|a| a.kind == DebugAdapterKind::Python && a.available)
        .expect("debugpy adapter must be locally installed to run this test");

    let manager = Arc::new(DebugSessionManager::new());
    let mut events = manager.subscribe();

    let cfg = LaunchConfiguration {
        name: "Real Python debugpy".to_owned(),
        r#type: "debugpy".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(script_path.to_string_lossy().into_owned()),
        cwd: Some(temp.path().to_string_lossy().into_owned()),
        console: Some("internalConsole".to_owned()),
        extra: BTreeMap::from([("justMyCode".to_owned(), json!(true))]),
        ..LaunchConfiguration::default()
    };

    let bp = BreakpointSpec::new("bp-py-1", script_path.to_string_lossy().into_owned(), 3);
    let spec = AdapterLaunchSpec::from_transport(
        py_adapter.transport,
        py_adapter.command,
        py_adapter.args,
        Some(temp.path().to_path_buf()),
        py_adapter.env,
    );

    let root_snap = manager
        .start_root_session(DebugAdapterKind::Python, spec, &cfg, &[bp], &[])
        .await
        .expect("start debugpy session");

    let stopped_sid = if root_snap.state == DebugSessionState::Paused {
        root_snap.session_id.clone()
    } else {
        wait_for_stopped_session(&mut events, Duration::from_secs(10))
            .await
            .expect("debugpy must pause at line 3 breakpoint")
    };

    let snap = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("refresh snapshot");
    assert_eq!(snap.state, DebugSessionState::Paused);
    assert_eq!(snap.active_line, Some(3));

    let client = manager.get_client(&stopped_sid).await.expect("client");
    let locals_ref = snap
        .scopes
        .first()
        .expect("locals scope")
        .variables_reference;
    let vars = client.variables(locals_ref).await.expect("variables");
    let total_var = vars
        .iter()
        .find(|v| v.name == "total")
        .expect("total variable in locals");
    assert_eq!(total_var.value, "42");

    // Step Over from line 3 (`doubled = total * 2`) to line 4 (`return doubled`).
    let tid = snap.active_thread_id.expect("thread id");
    client.next(tid).await.expect("step over");
    wait_for_stopped_session(&mut events, Duration::from_secs(5))
        .await
        .expect("pause after step over");

    let after_step = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("snapshot after step");
    assert_eq!(after_step.active_line, Some(4));

    let eval = client
        .evaluate(
            "doubled + 1",
            after_step.active_frame_id,
            DebugEvaluateContext::Repl,
        )
        .await
        .expect("evaluate doubled + 1");
    assert!(!eval.is_error);
    assert_eq!(eval.result, "85");

    let _ = client.continue_execution(tid).await;
    let _ = manager
        .stop_session_tree(&root_snap.session_id, false)
        .await;
}

#[tokio::test]
#[ignore = "requires local lldb-dap binary (run with --ignored --nocapture)"]
async fn real_rust_lldb_dap_initialize_capabilities() {
    let temp = tempfile::Builder::new()
        .prefix("dc-debug-rs-init-")
        .tempdir()
        .expect("temp dir");
    let adapters_dir = dc_core::app_trust_config_dir().join("debug-adapters");
    let detected = detect_debug_adapters_with_adapters_dir(temp.path(), Some(&adapters_dir));
    let lldb = detected
        .into_iter()
        .find(|a| a.kind == DebugAdapterKind::LldbDap && a.available)
        .expect("lldb-dap must be locally installed to run this test");

    let client = dc_debug::DapClient::spawn_stdio(
        "lldb-init-check",
        "LLDB-DAP Capabilities Check",
        DebugAdapterKind::LldbDap,
        &lldb.command,
        &lldb.args,
        Some(temp.path()),
        &lldb.env,
    )
    .expect("spawn lldb-dap");
    let caps = client
        .initialize("lldb-dap")
        .await
        .expect("initialize lldb-dap");
    assert!(
        caps.supports_disassemble_request,
        "lldb-dap should advertise supportsDisassembleRequest"
    );
    assert!(
        caps.supports_read_memory_request,
        "lldb-dap should advertise supportsReadMemoryRequest"
    );
    let _ = client.disconnect(false).await;
}

#[tokio::test]
#[ignore = "requires local rustc + lldb-dap/codelldb (on macOS requires DevToolsSecurity Developer Mode enabled)"]
async fn real_rust_lldb_dap_breakpoint_step_variables_evaluate() {
    let temp = tempfile::Builder::new()
        .prefix("dc-debug-rs-")
        .tempdir()
        .expect("temp dir");
    let src_path = temp.path().join("sample.rs");
    let bin_path = temp.path().join("sample_bin");
    std::fs::write(
        &src_path,
        "#[inline(never)]\nfn compute(a: i32, b: i32) -> i32 {\n    let sum = a + b;\n    let doubled = sum * 2;\n    let final_val = doubled + 1;\n    final_val\n}\nfn main() {\n    let res = compute(19, 23);\n    println!(\"RUST_RESULT={res}\");\n}\n",
    )
    .expect("write sample.rs");

    let compile = std::process::Command::new("rustc")
        .args([
            "-g",
            "-C",
            "opt-level=0",
            src_path.to_str().expect("utf8 path"),
            "-o",
            bin_path.to_str().expect("utf8 bin"),
        ])
        .output()
        .expect("run rustc");
    assert!(
        compile.status.success(),
        "rustc failed: {}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let adapters_dir = dc_core::app_trust_config_dir().join("debug-adapters");
    let detected = detect_debug_adapters_with_adapters_dir(temp.path(), Some(&adapters_dir));
    let native_adapter = detected
        .into_iter()
        .find(|a| {
            matches!(
                a.kind,
                DebugAdapterKind::LldbDap | DebugAdapterKind::CodeLldb
            ) && a.available
        })
        .expect("lldb-dap or codelldb must be locally installed to run this test");

    let manager = Arc::new(DebugSessionManager::new());
    let mut events = manager.subscribe();

    let cfg = LaunchConfiguration {
        name: "Real Rust lldb-dap".to_owned(),
        r#type: "lldb-dap".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(bin_path.to_string_lossy().into_owned()),
        cwd: Some(temp.path().to_string_lossy().into_owned()),
        ..LaunchConfiguration::default()
    };

    let canonical_src = dc_core::canonicalize(&src_path).unwrap_or(src_path);
    let bp = BreakpointSpec::new("bp-rs-1", canonical_src.to_string_lossy().into_owned(), 4);
    let spec = AdapterLaunchSpec::from_transport(
        native_adapter.transport,
        native_adapter.command,
        native_adapter.args,
        Some(temp.path().to_path_buf()),
        native_adapter.env,
    );

    let root_snap = manager
        .start_root_session(native_adapter.kind, spec, &cfg, &[bp], &[])
        .await
        .expect("start lldb-dap session");

    let stopped_sid = if root_snap.state == DebugSessionState::Paused {
        root_snap.session_id.clone()
    } else {
        wait_for_stopped_session(&mut events, Duration::from_secs(10))
            .await
            .expect("lldb-dap must pause at line 4 breakpoint")
    };

    let snap = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("refresh snapshot");
    assert_eq!(snap.state, DebugSessionState::Paused);
    assert_eq!(snap.active_line, Some(4));
    assert!(
        snap.capabilities.supports_disassemble_request
            || snap.capabilities.supports_read_memory_request,
        "native LLDB adapter should advertise disassemble or readMemory capability"
    );

    let client = manager.get_client(&stopped_sid).await.expect("client");
    let locals_ref = snap
        .scopes
        .first()
        .expect("locals scope")
        .variables_reference;
    let vars = client.variables(locals_ref).await.expect("variables");
    let sum_var = vars
        .iter()
        .find(|v| v.name == "sum")
        .expect("sum variable in Rust locals");
    assert_eq!(sum_var.value, "42");

    // Step Over to line 5 (`doubled`) and evaluate `doubled`.
    let tid = snap.active_thread_id.expect("thread id");
    client.next(tid).await.expect("step over");
    wait_for_stopped_session(&mut events, Duration::from_secs(5))
        .await
        .expect("pause after step over");

    let after_step = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("snapshot after step");
    assert_eq!(after_step.active_line, Some(5));

    let eval = client
        .evaluate(
            "doubled",
            after_step.active_frame_id,
            DebugEvaluateContext::Repl,
        )
        .await
        .expect("evaluate doubled");
    assert!(!eval.is_error);
    assert!(
        eval.result.contains("84"),
        "unexpected eval: {}",
        eval.result
    );

    let _ = client.continue_execution(tid).await;
    let _ = manager
        .stop_session_tree(&root_snap.session_id, false)
        .await;
}

#[tokio::test]
#[ignore = "requires local node + vscode-js-debug (set DC_TEST_ADAPTERS_DIR or DC_ALLOW_ADAPTER_DOWNLOAD=1)"]
async fn real_vscode_js_debug_node_and_ts_sourcemap() {
    let temp = tempfile::Builder::new()
        .prefix("dc-debug-ts-")
        .tempdir()
        .expect("temp dir");
    let adapters_dir = std::env::var_os("DC_TEST_ADAPTERS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dc_core::app_trust_config_dir().join("debug-adapters"));

    let mut detected = detect_debug_adapters_with_adapters_dir(temp.path(), Some(&adapters_dir));
    if !detected
        .iter()
        .any(|a| a.kind == DebugAdapterKind::Node && a.available)
        && std::env::var("DC_ALLOW_ADAPTER_DOWNLOAD").as_deref() == Ok("1")
    {
        let temp_adapters = temp.path().join("adapters");
        let installer = DebugAdapterInstaller::new(&temp_adapters);
        installer
            .install_from_manifest("vscode-js-debug", temp.path(), |_| {})
            .await
            .expect("download and verify vscode-js-debug");
        detected = detect_debug_adapters_with_adapters_dir(temp.path(), Some(&temp_adapters));
    }

    let js_adapter = detected
        .into_iter()
        .find(|a| a.kind == DebugAdapterKind::Node && a.available)
        .expect("vscode-js-debug must be installed (or run with DC_ALLOW_ADAPTER_DOWNLOAD=1)");

    // Write a real TypeScript file + compile with sourceMap using workspace tsc!
    // Canonicalize root so macOS `/var` -> `/private/var` symlinks match `outFiles` and breakpoint paths.
    let root = dc_core::canonicalize(temp.path()).unwrap_or_else(|_| temp.path().to_path_buf());
    let src_dir = root.join("src");
    let dist_dir = root.join("dist");
    std::fs::create_dir_all(&src_dir).expect("src dir");
    let ts_path = src_dir.join("target.ts");
    let ts_source = concat!(
        "export function compute(a: number, b: number): number {\n",
        "  const sum = a + b;\n",
        "  const doubled = sum * 2;\n",
        "  return doubled;\n",
        "}\n",
        "const skipped = compute(1, 2);\n",
        "const answer = compute(19, 23);\n",
        "console.log('TS_RESULT=' + (skipped + answer));\n",
    );
    std::fs::write(&ts_path, ts_source).expect("write target.ts");

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .to_path_buf();
    let tsc_bin = repo_root.join("node_modules").join(".bin").join("tsc");
    let compile = std::process::Command::new(&tsc_bin)
        .args([
            ts_path.to_str().expect("ts path"),
            "--outDir",
            dist_dir.to_str().expect("dist dir"),
            "--sourceMap",
            "--target",
            "ES2022",
            "--module",
            "CommonJS",
        ])
        .output()
        .expect("run tsc");
    assert!(
        compile.status.success(),
        "tsc failed: {}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let js_path = dist_dir.join("target.js");
    let canonical_ts = dc_core::canonicalize(&ts_path).unwrap_or(ts_path);
    let canonical_ts_str = canonical_ts.to_string_lossy().into_owned();

    let manager = Arc::new(DebugSessionManager::new());
    let mut events = manager.subscribe();

    // Intentionally use VS Code legacy `"type": "node"` to verify automatic normalization to
    // `"pwa-node"` and `__workspaceFolder` / `rootPath` injection for `dapDebugServer.js`.
    let cfg = LaunchConfiguration {
        name: "Real TS SourceMap Node".to_owned(),
        r#type: "node".to_owned(),
        request: LaunchRequestKind::Launch,
        program: Some(js_path.to_string_lossy().into_owned()),
        cwd: Some(root.to_string_lossy().into_owned()),
        source_maps: Some(true),
        console: Some("internalConsole".to_owned()),
        extra: BTreeMap::from([
            (
                "outFiles".to_owned(),
                json!([format!("{}/**/*.js", dist_dir.display())]),
            ),
            ("skipFiles".to_owned(), json!(["<node_internals>/**"])),
        ]),
        ..LaunchConfiguration::default()
    };

    // Conditional breakpoint on TS line 3 (`const doubled = sum * 2;`): skips compute(1, 2) and
    // pauses only on compute(19, 23) where sum === 42.
    let mut cond_bp = BreakpointSpec::new("bp-ts-cond", canonical_ts_str.clone(), 3);
    cond_bp.condition = Some("sum === 42".to_owned());

    // Logpoint on TS line 8 (`console.log(...)`): emits output after continue without pausing.
    let mut log_bp = BreakpointSpec::new("bp-ts-log", canonical_ts_str.clone(), 8);
    log_bp.log_message = Some("LOGPOINT_ANSWER={answer}".to_owned());

    let spec = AdapterLaunchSpec::from_transport(
        js_adapter.transport,
        js_adapter.command,
        js_adapter.args,
        Some(root.clone()),
        js_adapter.env,
    );

    let root_snap = manager
        .start_root_session(
            DebugAdapterKind::Node,
            spec,
            &cfg,
            &[cond_bp, log_bp],
            &["uncaught".to_owned()],
        )
        .await
        .expect("start vscode-js-debug TCP root session");

    // Wait for vscode-js-debug's `startDebugging` child session to hit the conditional TS breakpoint.
    let stopped_sid = wait_for_stopped_session(&mut events, Duration::from_secs(12))
        .await
        .expect("vscode-js-debug child session must pause at TS line 3 when sum === 42");
    assert_ne!(
        stopped_sid, root_snap.session_id,
        "vscode-js-debug should pause inside the spawned child session"
    );

    let snap = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("refresh child snapshot");
    assert_eq!(
        snap.parent_session_id.as_deref(),
        Some(root_snap.session_id.as_str())
    );
    assert_eq!(snap.state, DebugSessionState::Paused);
    assert!(
        snap.active_file
            .as_deref()
            .is_some_and(|f| f.ends_with("target.ts")),
        "source map must resolve frame to target.ts, got {:?}",
        snap.active_file
    );
    assert_eq!(snap.active_line, Some(3));
    assert!(
        !snap.capabilities.supports_disassemble_request,
        "vscode-js-debug does not advertise disassemble capability"
    );

    let client = manager
        .get_client(&stopped_sid)
        .await
        .expect("child client");
    let locals_ref = snap
        .scopes
        .first()
        .expect("local scope")
        .variables_reference;
    let vars = client.variables(locals_ref).await.expect("variables");
    let sum_var = vars
        .iter()
        .find(|v| v.name == "sum")
        .expect("sum variable in TS scope");
    assert_eq!(
        sum_var.value, "42",
        "conditional breakpoint sum === 42 must skip compute(1, 2)"
    );

    // Step Over to TS line 4 (`return doubled;`) and verify variables, inline values, DataTip & REPL.
    let tid = snap.active_thread_id.expect("thread id");
    client.next(tid).await.expect("step over");
    wait_for_stopped_session(&mut events, Duration::from_secs(6))
        .await
        .expect("pause after step over");

    let after_step = manager
        .refresh_session_snapshot(&stopped_sid)
        .await
        .expect("snapshot after step");
    assert_eq!(after_step.active_line, Some(4));

    let after_locals_ref = after_step
        .scopes
        .first()
        .expect("local scope after step")
        .variables_reference;
    let after_vars = client
        .variables(after_locals_ref)
        .await
        .expect("variables after step");
    let source_lines: Vec<&str> = ts_source.lines().collect();
    let inline = extract_inline_values(
        &canonical_ts_str,
        &source_lines,
        4,
        &after_vars,
        &BTreeMap::new(),
    );
    assert!(
        inline
            .iter()
            .any(|v| v.line == 3 && v.name == "sum" && v.value == "42")
            && inline
                .iter()
                .any(|v| v.line == 4 && v.name == "doubled" && v.value == "84"),
        "inline values should annotate sum = 42 (line 3) and doubled = 84 (line 4), got {inline:?}"
    );

    let hover_eval = client
        .evaluate(
            "doubled",
            after_step.active_frame_id,
            DebugEvaluateContext::Hover,
        )
        .await
        .expect("hover DataTip evaluate");
    assert!(!hover_eval.is_error);
    assert_eq!(hover_eval.result, "84");

    let repl_eval = client
        .evaluate(
            "doubled + 1",
            after_step.active_frame_id,
            DebugEvaluateContext::Repl,
        )
        .await
        .expect("evaluate doubled + 1");
    assert!(!repl_eval.is_error);
    assert_eq!(repl_eval.result, "85");

    // Verify exception filter update works cleanly on active child session.
    client
        .set_exception_breakpoints(&["uncaught".to_owned()])
        .await
        .expect("set exception breakpoints");

    // Continue and verify the logpoint on line 8 emitted LOGPOINT_ANSWER=84.
    client
        .continue_execution(tid)
        .await
        .expect("continue execution");
    assert!(
        wait_for_output_containing(&mut events, "LOGPOINT_ANSWER=84", Duration::from_secs(5)).await,
        "logpoint on TS line 8 should emit LOGPOINT_ANSWER=84"
    );

    manager
        .stop_session_tree(&root_snap.session_id, true)
        .await
        .expect("stop root session tree");
    assert!(manager.list_sessions().await.is_empty());
}
