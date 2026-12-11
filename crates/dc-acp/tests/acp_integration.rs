//! End-to-end Rust integration tests for `crates/dc-acp` speaking genuine ACP v1
//! JSON-RPC 2.0 over stdio against the repo-local `dc-fake-acp-agent` binary.

use dc_acp::{
    AcpAgentDescriptor, AcpAgentSource, AcpDefaultMcpSettings, AcpEvent, AcpHost,
    AcpPermissionDecision, AcpPermissionRequestDto, AcpPromptAttachment, AcpPromptAttachmentKind,
    AcpSessionLaunchConfig, AcpSessionManager, AcpSessionStatus, HostFuture, IdeMcpServerEndpoint,
};
use dc_ai::{McpServerConfig, McpTransportKind};
use dc_core::DcErrorCode;
use dc_shell::PtyManager;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::sync::broadcast;

struct TestAcpHost {
    trusted: AtomicBool,
    open_buffers: Mutex<HashMap<PathBuf, String>>,
    pty: Arc<PtyManager>,
    auto_permission: Mutex<Option<AcpPermissionDecision>>,
}

impl TestAcpHost {
    fn new(trusted: bool) -> Self {
        Self {
            trusted: AtomicBool::new(trusted),
            open_buffers: Mutex::new(HashMap::new()),
            pty: Arc::new(PtyManager::new()),
            auto_permission: Mutex::new(None),
        }
    }

    fn set_open_buffer(&self, path: &Path, text: impl Into<String>) {
        let canon = dc_core::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.open_buffers
            .lock()
            .expect("lock buffers")
            .insert(canon, text.into());
    }
}

impl AcpHost for TestAcpHost {
    fn is_workspace_trusted(&self, _workspace_root: &Path) -> bool {
        self.trusted.load(Ordering::SeqCst)
    }

    fn read_open_buffer(&self, canonical_path: &Path) -> Option<String> {
        let canon =
            dc_core::canonicalize(canonical_path).unwrap_or_else(|_| canonical_path.to_path_buf());
        self.open_buffers
            .lock()
            .expect("lock buffers")
            .get(&canon)
            .cloned()
    }

    fn pty_manager(&self) -> Arc<PtyManager> {
        Arc::clone(&self.pty)
    }

    fn request_permission<'a>(
        &'a self,
        _request: AcpPermissionRequestDto,
    ) -> HostFuture<'a, AcpPermissionDecision> {
        let auto = self.auto_permission.lock().expect("lock perm").clone();
        Box::pin(async move {
            if let Some(dec) = auto {
                dec
            } else {
                // Wait indefinitely so `respond_permission` (the real UI IPC path) resolves it.
                std::future::pending::<AcpPermissionDecision>().await
            }
        })
    }
}

fn fake_agent_descriptor() -> AcpAgentDescriptor {
    let bin = env!("CARGO_BIN_EXE_dc-fake-acp-agent");
    AcpAgentDescriptor {
        id: "test-fake-acp".to_string(),
        name: "Test Fake ACP Agent".to_string(),
        description: "Deterministic ACP v1 agent".to_string(),
        version: Some("1.0.0".to_string()),
        source: AcpAgentSource::ProjectConfig,
        command: bin.to_string(),
        args: Vec::new(),
        env: BTreeMap::new(),
        installed: true,
        available: true,
        resolved_binary: Some(bin.to_string()),
        install_hint: String::new(),
        homepage: None,
        requires_runtime: None,
        runtime_available: true,
        requires_workspace_trust: true,
    }
}

fn collect_events_until_idle(
    mut rx: broadcast::Receiver<AcpEvent>,
) -> tokio::task::JoinHandle<Vec<AcpEvent>> {
    tokio::spawn(async move {
        let mut out = Vec::new();
        loop {
            match rx.recv().await {
                Ok(ev) => out.push(ev),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
        out
    })
}

#[tokio::test]
async fn full_acp_lifecycle_handshake_streaming_modes_mcp_attachments_and_unsaved_buffer() {
    let ws = TempDir::new().expect("ws");
    let src_dir = ws.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir src");
    let math_path = src_dir.join("math.ts");
    std::fs::write(&math_path, "DISK_LINE_1\nDISK_LINE_2\nDISK_LINE_3\n").expect("write math.ts");

    let host = Arc::new(TestAcpHost::new(true));
    // Put UNSAVED edits into the open buffer that differ from disk!
    host.set_open_buffer(
        &math_path,
        "UNSAVED_LINE_1\nUNSAVED_LINE_2\nUNSAVED_LINE_3\nUNSAVED_LINE_4",
    );

    let manager = Arc::new(AcpSessionManager::new());
    let launch = AcpSessionLaunchConfig {
        session_id: "sess-lifecycle".to_string(),
        agent: fake_agent_descriptor(),
        workspace_root: ws.path().to_path_buf(),
        resume_acp_session_id: None,
        extra_env: BTreeMap::new(),
        mcp_servers: vec![McpServerConfig {
            id: "mcp-1".to_string(),
            name: "CustomMcp".to_string(),
            transport: McpTransportKind::Stdio,
            command: "/bin/true".to_string(),
            enabled: true,
            ..McpServerConfig::default()
        }],
        ide_mcp_endpoint: Some(IdeMcpServerEndpoint::Http {
            name: "IdeMcp014".to_string(),
            url: "http://127.0.0.1:41999/mcp".to_string(),
            headers: BTreeMap::new(),
        }),
        mcp_policy: AcpDefaultMcpSettings::default(),
    };

    let (info, mut rx) = manager
        .start_session(launch, host.clone())
        .await
        .expect("start_session");

    assert_eq!(info.status, AcpSessionStatus::Ready);
    assert_eq!(info.agent_name, "Dev Commander Fake ACP Agent");
    assert_eq!(info.agent_version.as_deref(), Some("1.0.0"));
    assert!(info.supports_load_session);
    assert!(info.supports_embedded_context);
    assert_eq!(info.modes.len(), 3);
    assert_eq!(info.current_mode_id.as_deref(), Some("code"));
    assert_eq!(info.config_options.len(), 1);
    assert_eq!(info.config_options[0].id, "model");
    assert_eq!(info.config_options[0].current_value, "fake-model-fast");
    assert_eq!(info.forwarded_mcp_servers, vec!["CustomMcp", "IdeMcp014"]);

    // Switch mode and model config option
    let updated_mode = manager
        .set_mode("sess-lifecycle", "architect".to_string())
        .await
        .expect("set_mode");
    assert_eq!(updated_mode.current_mode_id.as_deref(), Some("architect"));

    let updated_opts = manager
        .set_config_option(
            "sess-lifecycle",
            "model".to_string(),
            "fake-model-pro".to_string(),
            Some(false),
        )
        .await
        .expect("set_config_option");
    assert_eq!(updated_opts[0].current_value, "fake-model-pro");

    // Send prompt that reads UNSAVED buffer lines 2..3 AND passes an attachment!
    let turn = manager
        .send_prompt(
            "sess-lifecycle",
            "Please inspect [read:src/math.ts:2:2] @src/math.ts",
            &[AcpPromptAttachment {
                kind: AcpPromptAttachmentKind::ResourceLink,
                path: None,
                uri: Some("https://docs.example.com/spec".to_string()),
                name: Some("spec".to_string()),
                mime_type: None,
                text: None,
                data_base64: None,
            }],
        )
        .await
        .expect("send_prompt");
    assert_eq!(turn.stop_reason, "end_turn");

    let mut received_text = String::new();
    let mut saw_thinking = false;
    let mut saw_plan = false;
    let mut saw_usage = false;
    while let Ok(ev) = rx.try_recv() {
        match ev {
            AcpEvent::MessageDelta { text, .. } => received_text.push_str(&text),
            AcpEvent::ThoughtDelta { .. } => saw_thinking = true,
            AcpEvent::PlanUpdated { steps, .. } if !steps.is_empty() => saw_plan = true,
            AcpEvent::UsageUpdated { usage, .. } => {
                assert_eq!(usage.used_tokens, 1_250);
                assert_eq!(usage.cost_currency.as_deref(), Some("USD"));
                saw_usage = true;
            }
            _ => {}
        }
    }

    assert!(saw_thinking, "expected agent_thought_chunk");
    assert!(saw_plan, "expected plan update");
    assert!(saw_usage, "expected usage_update with cost");
    assert!(
        received_text.contains("READ_OK:UNSAVED_LINE_2\nUNSAVED_LINE_3"),
        "expected unsaved buffer slice, got: {received_text}"
    );
    assert!(
        received_text.contains("mode=architect model=fake-model-pro"),
        "expected updated mode/model in summary: {received_text}"
    );
    assert!(
        received_text.contains("mcp=[CustomMcp,IdeMcp014]"),
        "expected MCP servers delivered in session/new: {received_text}"
    );
    assert!(
        received_text.contains("link:https://docs.example.com/spec")
            && received_text.contains("embedded:file://"),
        "expected attachment ContentBlocks delivered: {received_text}"
    );

    assert!(manager.stop_session("sess-lifecycle").await);
}

#[tokio::test]
async fn write_with_interactive_permission_dialog_and_diff_reporting() {
    let ws = TempDir::new().expect("ws");
    let src_dir = ws.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir");
    let file_path = src_dir.join("calc.ts");
    std::fs::write(&file_path, "export const x = 1;\n").expect("write");

    let host = Arc::new(TestAcpHost::new(true));
    let manager = Arc::new(AcpSessionManager::new());

    let (_info, mut rx) = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-perm".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: None,
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            host,
        )
        .await
        .expect("start_session");

    // Spawn a UI-simulator task that approves the PermissionRequested event with `allow_once`.
    let mgr_for_ui = Arc::clone(&manager);
    let ui_task = tokio::spawn(async move {
        let mut diff_count = 0usize;
        let mut saw_hunks = false;
        let mut saw_location = false;
        let mut saw_permission = false;
        while let Ok(ev) = rx.recv().await {
            match ev {
                AcpEvent::PermissionRequested {
                    session_id,
                    request,
                } => {
                    saw_permission = true;
                    assert!(request.options.iter().any(|o| o.option_id == "allow_once"));
                    let ok = mgr_for_ui
                        .respond_permission(
                            &session_id,
                            &request.request_id,
                            AcpPermissionDecision::Selected {
                                option_id: "allow_once".to_string(),
                            },
                        )
                        .await;
                    assert!(ok, "permission response must match pending request");
                }
                AcpEvent::DiffReported { diff, .. } => {
                    if diff.rel_path.ends_with("src/calc.ts")
                        && diff.new_text.contains("acpMultiply")
                    {
                        diff_count += 1;
                        if !diff.hunks.is_empty() && diff.applied_to_disk && diff.existed_before {
                            saw_hunks = true;
                        }
                    }
                }
                AcpEvent::FileLocationTouched { rel_path, .. } => {
                    if rel_path.ends_with("src/calc.ts") {
                        saw_location = true;
                    }
                }
                AcpEvent::TurnCompleted { .. } => break,
                _ => {}
            }
        }
        (saw_permission, diff_count, saw_hunks, saw_location)
    });

    let turn = manager
        .send_prompt("sess-perm", "Add multiply [edit:src/calc.ts]", &[])
        .await
        .expect("send_prompt");
    assert_eq!(turn.stop_reason, "end_turn");

    let (saw_permission, diff_count, saw_hunks, saw_location) = ui_task.await.expect("ui task");
    assert!(saw_permission, "must have received PermissionRequested");
    assert_eq!(
        diff_count, 1,
        "fs/write_text_file + identical ToolCallUpdate diff must be deduplicated to 1 DiffReported"
    );
    assert!(
        saw_hunks,
        "DiffReported must include real hunks, applied_to_disk=true, existed_before=true"
    );
    assert!(saw_location, "must have received FileLocationTouched");

    let written = std::fs::read_to_string(&file_path).expect("read written");
    assert!(written.contains("export function acpMultiply"));

    manager.stop_session("sess-perm").await;
}

// Multi-threaded runtime plus an explicit deadline: the terminal handlers block on real PTY
// teardown, and on Windows this test used to hang until the CI job limit without saying where.
// With a deadline it fails with the events received so far and the remaining crates still run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminal_create_wait_output_kill_and_release() {
    let ws = TempDir::new().expect("ws");
    let host = Arc::new(TestAcpHost::new(true));
    let manager = Arc::new(AcpSessionManager::new());

    let (_info, mut rx) = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-term".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: None,
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            host,
        )
        .await
        .expect("start_session");

    let prompt = manager.send_prompt("sess-term", "Run [terminal] and [terminal-kill]", &[]);
    let turn = match tokio::time::timeout(std::time::Duration::from_secs(90), prompt).await {
        Ok(result) => result.expect("send_prompt"),
        Err(_) => {
            let mut seen = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                seen.push(format!("{ev:?}"));
            }
            panic!(
                "terminal prompt turn did not finish within 90 s; {} event(s) so far:\n{}",
                seen.len(),
                seen.join("\n")
            );
        }
    };
    assert_eq!(turn.stop_reason, "end_turn");

    let mut text = String::new();
    let mut saw_term_event = false;
    while let Ok(ev) = rx.try_recv() {
        match ev {
            AcpEvent::MessageDelta { text: t, .. } => text.push_str(&t),
            AcpEvent::TerminalOutput { .. } => saw_term_event = true,
            _ => {}
        }
    }
    assert!(saw_term_event, "expected TerminalOutput event");
    #[cfg(unix)]
    assert!(
        text.contains("TERM_DONE:code=0:out=ACP_TERM_OK"),
        "expected terminal output & exit code 0, got: {text}"
    );
    // ConPTY frames the command output with VT control sequences (cursor visibility, window
    // title), so on Windows the marker is part of the captured text, not all of it.
    #[cfg(windows)]
    assert!(
        text.contains("TERM_DONE:code=0:out=") && text.contains("ACP_TERM_OK"),
        "expected terminal output & exit code 0, got: {text}"
    );
    assert!(
        text.contains("TERM_KILLED"),
        "expected terminal kill: {text}"
    );

    manager.stop_session("sess-term").await;
}

#[tokio::test]
async fn cancel_prompt_and_crash_restart_recovery() {
    let ws = TempDir::new().expect("ws");
    let host = Arc::new(TestAcpHost::new(true));
    let manager = Arc::new(AcpSessionManager::new());

    let (_info, _rx) = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-cancel".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: None,
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            host.clone(),
        )
        .await
        .expect("start_session");

    // 1. Cancellation during active prompt
    let mgr_cancel = Arc::clone(&manager);
    let prompt_task = tokio::spawn(async move {
        mgr_cancel
            .send_prompt("sess-cancel", "Wait forever [cancel-me]", &[])
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(180)).await;
    assert!(
        manager
            .cancel_prompt("sess-cancel")
            .await
            .expect("cancel_prompt")
    );
    let turn = prompt_task
        .await
        .expect("prompt task join")
        .expect("prompt cancelled cleanly");
    assert_eq!(turn.stop_reason, "cancelled");

    // 2. Agent crash -> Crashed status + stderr captured -> restart succeeds
    let crash_res = manager.send_prompt("sess-cancel", "[crash]", &[]).await;
    assert!(crash_res.is_err(), "crash must surface error");
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;

    let crashed_info = manager
        .get("sess-cancel")
        .await
        .expect("session exists")
        .info();
    assert!(
        crashed_info
            .stderr_tail
            .iter()
            .any(|l| l.contains("simulated crash requested")),
        "stderr tail should capture crash message: {:?}",
        crashed_info.stderr_tail
    );

    let (restarted_info, _new_rx) = manager
        .restart_session("sess-cancel", host)
        .await
        .expect("restart_session");
    assert_eq!(restarted_info.status, AcpSessionStatus::Ready);
    let after_restart = manager
        .send_prompt("sess-cancel", "Hello after restart", &[])
        .await
        .expect("prompt after restart");
    assert_eq!(after_restart.stop_reason, "end_turn");

    manager.stop_session("sess-cancel").await;
}

#[tokio::test]
async fn trust_confinement_and_dcaiignore_enforcement() {
    let ws = TempDir::new().expect("ws");
    let outside = TempDir::new().expect("outside");
    let outside_secret = outside.path().join("outside-secret.txt");
    std::fs::write(&outside_secret, "TOP_SECRET_OUTSIDE").expect("write outside");

    // Create `.dcaiignore` blocking `secrets.env`
    std::fs::write(ws.path().join(".dcaiignore"), "secrets.env\n").expect("write dcaiignore");
    std::fs::write(ws.path().join("secrets.env"), "API_KEY=super-secret").expect("write secret");

    // 1. Restricted Mode: starting any ACP agent MUST fail with PermissionDenied!
    let untrusted_host = Arc::new(TestAcpHost::new(false));
    let manager = Arc::new(AcpSessionManager::new());
    let err = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-untrusted".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: None,
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            untrusted_host,
        )
        .await
        .expect_err("start_session must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 2. Trusted workspace: reading outside workspace AND `.dcaiignore` file MUST be rejected!
    let trusted_host = Arc::new(TestAcpHost::new(true));
    let (_info, rx) = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-confined".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: None,
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            trusted_host,
        )
        .await
        .expect("start_session");

    let collector = collect_events_until_idle(rx);

    let outside_str = outside_secret.to_string_lossy();
    let _ = manager
        .send_prompt("sess-confined", &format!("Try [read:{outside_str}]"), &[])
        .await
        .expect("prompt outside");
    let _ = manager
        .send_prompt("sess-confined", "Try [read:../outside-secret.txt]", &[])
        .await
        .expect("prompt traversal");
    let _ = manager
        .send_prompt("sess-confined", "Try [read:secrets.env]", &[])
        .await
        .expect("prompt dcaiignore");

    manager.stop_session("sess-confined").await;
    let events = collector.await.expect("collector");
    let all_text: String = events
        .into_iter()
        .filter_map(|e| match e {
            AcpEvent::MessageDelta { text, .. } => Some(text),
            _ => None,
        })
        .collect();

    assert!(
        !all_text.contains("TOP_SECRET_OUTSIDE"),
        "outside file leaked: {all_text}"
    );
    assert!(
        !all_text.contains("API_KEY=super-secret"),
        ".dcaiignore file leaked: {all_text}"
    );
    let err_count = all_text.matches("READ_ERR:").count();
    assert_eq!(
        err_count, 3,
        "all 3 blocked reads must return READ_ERR, got {err_count} in: {all_text}"
    );
}

#[tokio::test]
async fn session_load_and_permission_rejection_leaves_file_untouched() {
    let ws = TempDir::new().expect("ws");
    let src_dir = ws.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir");
    let file_path = src_dir.join("keep.ts");
    let original = "export const intact = true;\n";
    std::fs::write(&file_path, original).expect("write");

    let host = Arc::new(TestAcpHost::new(true));
    let manager = Arc::new(AcpSessionManager::new());

    // Start with explicit `resume_acp_session_id` to exercise `session/load`!
    let (info, mut rx) = manager
        .start_session(
            AcpSessionLaunchConfig {
                session_id: "sess-load".to_string(),
                agent: fake_agent_descriptor(),
                workspace_root: ws.path().to_path_buf(),
                resume_acp_session_id: Some("resumed-acp-42".to_string()),
                extra_env: BTreeMap::new(),
                mcp_servers: Vec::new(),
                ide_mcp_endpoint: None,
                mcp_policy: AcpDefaultMcpSettings::default(),
            },
            host,
        )
        .await
        .expect("start_session with session/load");
    assert_eq!(info.acp_session_id, "resumed-acp-42");

    // Reject permission request with `reject_once` -> file on disk must stay untouched.
    let mgr_ui = Arc::clone(&manager);
    let ui_task = tokio::spawn(async move {
        let mut saw_perm = false;
        while let Ok(ev) = rx.recv().await {
            match ev {
                AcpEvent::PermissionRequested {
                    session_id,
                    request,
                } => {
                    saw_perm = true;
                    let ok = mgr_ui
                        .respond_permission(
                            &session_id,
                            &request.request_id,
                            AcpPermissionDecision::Selected {
                                option_id: "reject_once".to_string(),
                            },
                        )
                        .await;
                    assert!(ok);
                }
                AcpEvent::TurnCompleted { .. } => break,
                _ => {}
            }
        }
        saw_perm
    });

    let turn = manager
        .send_prompt("sess-load", "Try edit [edit:src/keep.ts]", &[])
        .await
        .expect("send_prompt");
    assert_eq!(turn.stop_reason, "end_turn");
    assert!(ui_task.await.expect("ui_task"), "expected permission gate");
    assert_eq!(
        std::fs::read_to_string(&file_path).expect("read"),
        original,
        "rejected edit must NOT modify disk"
    );

    manager.stop_session("sess-load").await;
}
