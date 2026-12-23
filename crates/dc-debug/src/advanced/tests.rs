use super::{
    CompoundSessionCoordinator, CompoundSessionEntry, DataBreakpointAccess, SourcePathMapping,
    WatchpointRegistry, build_hex_memory_rows, filter_attachable_processes, map_local_to_remote,
    map_remote_to_local, mock_attachable_processes, mock_disassembly_listing, mock_goto_targets,
    mock_memory_snapshot, mock_step_in_targets, parse_unix_ps_output, parse_windows_process_output,
};
use crate::models::{DebugAdapterKind, DebugSessionState};

#[test]
fn parses_unix_and_windows_processes_and_detects_debug_ports() {
    let unix_sample = "\
  101 /usr/local/bin/node node --inspect-brk=0.0.0.0:9229 server.js
  202 /usr/bin/deno deno run --inspect=9230 main.ts
  303 /opt/chrome/chromium chromium --remote-debugging-port=9222
  404 ./target/debug/dev-commander ./target/debug/dev-commander
";
    let unix_procs = parse_unix_ps_output(unix_sample);
    assert_eq!(unix_procs.len(), 4);
    // Processes with debug ports should be sorted first.
    assert!(unix_procs[0].debug_port.is_some());
    let node = unix_procs.iter().find(|p| p.pid == 101).expect("node proc");
    assert_eq!(node.debug_port, Some(9229));
    assert_eq!(node.runtime, "node");

    let chrome = unix_procs
        .iter()
        .find(|p| p.pid == 303)
        .expect("chrome proc");
    assert_eq!(chrome.debug_port, Some(9222));
    assert_eq!(chrome.runtime, "chromium");

    let rust_bin = unix_procs.iter().find(|p| p.pid == 404).expect("rust proc");
    assert_eq!(rust_bin.debug_port, None);
    assert_eq!(rust_bin.runtime, "rust");

    let win_sample = "5512|node.exe|node.exe --inspect=9231 C:\\app\\index.js\r\n6000|app.exe|C:\\repo\\target\\debug\\app.exe\r\n";
    let win_procs = parse_windows_process_output(win_sample);
    assert_eq!(win_procs.len(), 2);
    assert_eq!(win_procs[0].pid, 5512);
    assert_eq!(win_procs[0].debug_port, Some(9231));
    assert_eq!(win_procs[1].runtime, "rust");

    let mock = mock_attachable_processes();
    assert_eq!(filter_attachable_processes(&mock, "9229").len(), 1);
    assert_eq!(filter_attachable_processes(&mock, "deno").len(), 1);
}

#[test]
fn bidirectional_remote_path_mapping_uses_longest_prefix_and_boundary_safety() {
    let mappings = vec![
        SourcePathMapping {
            local_root: "/Users/dev/project".to_string(),
            remote_root: "/app".to_string(),
        },
        SourcePathMapping {
            local_root: "/Users/dev/project/packages/api".to_string(),
            remote_root: "/srv/api".to_string(),
        },
    ];

    assert_eq!(
        map_local_to_remote("/Users/dev/project/src/main.ts", &mappings),
        "/app/src/main.ts"
    );
    // Most specific mapping must win over parent root.
    assert_eq!(
        map_local_to_remote("/Users/dev/project/packages/api/handler.ts", &mappings),
        "/srv/api/handler.ts"
    );
    assert_eq!(
        map_remote_to_local("/srv/api/handler.ts", &mappings),
        "/Users/dev/project/packages/api/handler.ts"
    );
    // Segment boundary safety: `/app-v2` must NOT match `/app`!
    assert_eq!(
        map_remote_to_local("/app-v2/index.ts", &mappings),
        "/app-v2/index.ts"
    );

    // Windows local <-> Linux container mapping
    let win_mappings = vec![SourcePathMapping {
        local_root: r"C:\Work\DevCommander".to_string(),
        remote_root: "/workspace".to_string(),
    }];
    assert_eq!(
        map_local_to_remote(r"c:\work\devcommander\src\lib.rs", &win_mappings),
        "/workspace/src/lib.rs"
    );
    assert_eq!(
        map_remote_to_local("/workspace/src/lib.rs", &win_mappings),
        r"C:\Work\DevCommander\src\lib.rs"
    );
}

#[test]
fn watchpoint_registry_manages_function_and_data_breakpoints_for_dap() {
    let mut reg = WatchpointRegistry::new();
    let fbp1 = reg
        .add_function_breakpoint("calculateTotal", Some("items.length > 0".to_string()), None)
        .expect("add fbp1");
    let fbp2 = reg
        .add_function_breakpoint("applyDiscount", None, Some(">=3".to_string()))
        .expect("add fbp2");
    assert!(reg.set_function_breakpoint_enabled(&fbp2.id, false));
    assert!(reg.mark_function_verified(&fbp1.id, true));

    let fn_args = reg.to_dap_function_breakpoints_args();
    let fn_arr = fn_args["breakpoints"]
        .as_array()
        .expect("fn breakpoints array");
    assert_eq!(fn_arr.len(), 1);
    assert_eq!(fn_arr[0]["name"], "calculateTotal");

    let dbp = reg
        .add_data_breakpoint(
            "var:subtotal",
            "subtotal",
            DataBreakpointAccess::ReadWrite,
            Some("subtotal > 50".to_string()),
            None,
        )
        .expect("add dbp");
    assert!(reg.mark_data_verified(&dbp.id, true));

    let data_args = reg.to_dap_data_breakpoints_args();
    let data_arr = data_args["breakpoints"]
        .as_array()
        .expect("data breakpoints array");
    assert_eq!(data_arr.len(), 1);
    assert_eq!(data_arr[0]["dataId"], "var:subtotal");
    assert_eq!(data_arr[0]["accessType"], "readWrite");

    assert!(reg.add_function_breakpoint("   ", None, None).is_err());
    assert!(
        reg.add_data_breakpoint("", "x", DataBreakpointAccess::Write, None, None)
            .is_err()
    );
}

#[test]
fn hex_memory_builder_formats_rows_ascii_and_highlights_changed_bytes() {
    let prev = [0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x00, 0x01, 0x02, 0x41, 0x42];
    let curr = [0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x00, 0x09, 0x02, 0x41, 0x5a];

    let rows = build_hex_memory_rows(0x1000, &curr, Some(&prev), 8);
    assert_eq!(rows.len(), 2);

    assert_eq!(rows[0].address, "0x0000000000001000");
    assert_eq!(rows[0].hex_bytes[0], "48");
    assert_eq!(rows[0].ascii, "Hello...");
    assert_eq!(rows[0].changed_indices, vec![6]);

    assert_eq!(rows[1].address, "0x0000000000001008");
    assert_eq!(rows[1].ascii, "AZ");
    assert_eq!(rows[1].changed_indices, vec![1]);

    let snap = mock_memory_snapshot();
    assert_eq!(snap.rows.len(), 2);
    assert!(!snap.rows[0].changed_indices.is_empty());
    assert!(!snap.rows[1].changed_indices.is_empty());
    assert!(!mock_disassembly_listing().is_empty());
}

#[test]
fn compound_coordinator_switches_sessions_and_cascades_stop_all() {
    let mut coord = CompoundSessionCoordinator::new();
    let ids = coord
        .start_compound(
            "Fullstack",
            vec![
                CompoundSessionEntry {
                    session_id: "sess-rust".to_string(),
                    name: "Rust Backend".to_string(),
                    adapter: DebugAdapterKind::CodeLldb,
                    state: DebugSessionState::Running,
                    active_thread_id: Some(1),
                    compound_name: None,
                    stop_all: false,
                },
                CompoundSessionEntry {
                    session_id: "sess-ng".to_string(),
                    name: "Angular UI".to_string(),
                    adapter: DebugAdapterKind::Browser,
                    state: DebugSessionState::Running,
                    active_thread_id: Some(2),
                    compound_name: None,
                    stop_all: false,
                },
            ],
            true,
        )
        .expect("start compound");
    assert_eq!(ids.len(), 2);
    assert_eq!(
        coord.active_session().map(|s| s.session_id.as_str()),
        Some("sess-rust")
    );

    coord
        .set_active_session("sess-ng")
        .expect("switch to angular");
    assert_eq!(
        coord.active_session().map(|s| s.session_id.as_str()),
        Some("sess-ng")
    );

    let cascaded = coord
        .update_session_state("sess-rust", DebugSessionState::Terminated)
        .expect("terminate backend");
    assert_eq!(cascaded, vec!["sess-ng".to_string()]);
    assert!(
        coord
            .sessions()
            .iter()
            .all(|s| s.state == DebugSessionState::Terminated)
    );

    assert_eq!(mock_step_in_targets().len(), 2);
    assert_eq!(mock_goto_targets().len(), 2);
}

#[test]
fn advanced_debug_dtos_serialize_with_camel_case_keys() {
    let proc_json = serde_json::to_string(&mock_attachable_processes()[0]).expect("proc json");
    assert!(proc_json.contains("\"commandLine\""));
    assert!(proc_json.contains("\"debugPort\""));

    let snap_json = serde_json::to_string(&mock_memory_snapshot()).expect("snap json");
    assert!(snap_json.contains("\"memoryReference\""));
    assert!(snap_json.contains("\"bytesPerRow\""));
    assert!(snap_json.contains("\"changedIndices\""));
}
