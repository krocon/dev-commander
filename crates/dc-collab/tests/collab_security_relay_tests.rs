//! Host-authoritative RBAC, `.dccollabignore` & secret exclusion across all channels,
//! and real `dc-collab-relay` (`wss://` TLS + ChaCha20-Poly1305 E2EE + tamper/replay rejection)
//! integration tests (Prompt 028).

use dc_collab::{
    CoalescedTextPatch, CollabConnectionMode, CollabEncryptedClient, CollabEncryptedHost,
    CollabGuestJoinConfig, CollabHostCallbacks, CollabHostStartConfig, CollabInviteLink,
    CollabSessionEvent, CollabSharedAgentDiffFile, CollabSharedAgentSession,
    CollabSharedAgentTranscriptItem, CollabTlsClientConfig, CrdtOp, DefaultGuestCallbacks,
    DefaultHostCallbacks, EncryptedFrameEnvelope, LocalCharEdit, OpId, ParticipantRole,
    build_tls_connector, generate_ephemeral_ed25519_cert,
};
use dc_collab_relay::{RelayConfig, RelayServer, RelayWireMessage};
use dc_core::DcResult;
use dc_editor_core::{CollabRopePatch, EditorSession};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

struct HostTestCallbacks {
    sessions: Arc<Mutex<HashMap<String, EditorSession>>>,
    terminal_writes: Arc<Mutex<Vec<(String, String)>>>,
}

impl HostTestCallbacks {
    fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            terminal_writes: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn open(&self, rel_path: &str, text: &str) {
        let mut s = EditorSession::from_text(text);
        let _ = s.drain_pending_changes();
        self.sessions
            .lock()
            .expect("lock")
            .insert(rel_path.to_string(), s);
    }

    fn text_of(&self, rel_path: &str) -> String {
        self.sessions
            .lock()
            .expect("lock")
            .get(rel_path)
            .map(EditorSession::text)
            .unwrap_or_default()
    }
}

impl CollabHostCallbacks for HostTestCallbacks {
    fn on_remote_deltas(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>) {
        let rope_patches: Vec<CollabRopePatch> = patches
            .into_iter()
            .map(|p| CollabRopePatch {
                start_char: p.start_char,
                delete_len: p.delete_len,
                insert_text: p.insert_text,
            })
            .collect();
        if let Ok(mut map) = self.sessions.lock()
            && let Some(s) = map.get_mut(rel_path)
        {
            s.apply_collab_patches(&rope_patches, true);
            let _ = s.drain_pending_changes();
        }
    }

    fn read_live_or_disk_file(
        &self,
        rel_path: &str,
        confined_abs: Option<&Path>,
    ) -> DcResult<(String, bool)> {
        if let Ok(map) = self.sessions.lock()
            && let Some(s) = map.get(rel_path)
        {
            return Ok((s.text(), s.is_dirty()));
        }
        DefaultHostCallbacks.read_live_or_disk_file(rel_path, confined_abs)
    }

    fn write_shared_terminal(&self, terminal_id: &str, data: &str) -> DcResult<()> {
        self.terminal_writes
            .lock()
            .expect("tw lock")
            .push((terminal_id.to_string(), data.to_string()));
        Ok(())
    }
}

async fn wait_until<F: Fn() -> bool>(timeout: Duration, predicate: F) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if predicate() {
            return true;
        }
        sleep(Duration::from_millis(15)).await;
    }
    predicate()
}

#[tokio::test]
async fn host_authoritatively_enforces_roles_terminal_write_and_agent_approval() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    let lib_file = dir.path().join("src/lib.rs");
    std::fs::write(&lib_file, "pub fn answer() -> i32 { 42 }\n").expect("write");

    let host_cb = Arc::new(HostTestCallbacks::new());
    host_cb.open("src/lib.rs", "pub fn answer() -> i32 { 42 }\n");

    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            workspace_root: Some(dir.path().to_path_buf()),
            ..Default::default()
        },
        host_cb.clone(),
    )
    .await
    .expect("start host");
    host.share_file_from_rope("src/lib.rs", "pub fn answer() -> i32 { 42 }\n", false)
        .expect("share");
    host.share_terminal("term-1", "Shared Shell", true)
        .expect("share term");
    host.upsert_shared_agent_session(
        CollabSharedAgentSession {
            session_id: "agent-1".to_string(),
            title: "Refactor Assistant".to_string(),
            engine: "claude-code".to_string(),
            status: "waiting_approval".to_string(),
            pending_approvals_count: 1,
            host_approval_only: true,
            transcript: vec![],
            diffs: vec![],
            updated_at_ms: 1,
        },
        true,
    )
    .expect("share agent");

    let (guest, req_id) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "RogueGuest",
            "fp-rogue",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("join");

    let participant = host
        .approve_guest(&req_id, ParticipantRole::ReadOnly, None)
        .expect("approve ro");
    assert!(wait_until(Duration::from_secs(3), || guest.participant().is_some()).await);

    // 1) Manipulated ReadOnly guest sends raw SubmitOps -> Host rejects!
    guest
        .send_raw_ops(
            "src/lib.rs",
            vec![CrdtOp::Insert {
                id: OpId {
                    clock: 99,
                    site: participant.site_id,
                },
                after: None,
                ch: '!',
            }],
        )
        .expect("raw send");
    sleep(Duration::from_millis(120)).await;
    assert_eq!(
        host.document_text("src/lib.rs").expect("host doc"),
        "pub fn answer() -> i32 { 42 }\n"
    );
    assert!(
        guest
            .last_error()
            .as_deref()
            .is_some_and(|e| e.to_lowercase().contains("read-only")),
        "Expected read-only error from host, got {:?}",
        guest.last_error()
    );

    // 2) ReadOnly guest cannot save, rename, write terminal, or approve agent.
    assert!(guest.request_save_file("src/lib.rs").await.is_err());
    assert!(
        guest
            .request_rename_file("src/lib.rs", "src/pwned.rs")
            .await
            .is_err()
    );
    assert!(
        guest
            .send_terminal_write("term-1", "whoami\n")
            .await
            .is_err()
    );
    assert!(
        guest
            .attempt_agent_approval("agent-1", "apply")
            .await
            .is_err()
    );
    assert!(host_cb.terminal_writes.lock().expect("tw").is_empty());
    assert!(lib_file.exists() && !dir.path().join("src/pwned.rs").exists());

    // 3) Host promotes guest to ReadWrite: edit, save, rename work; terminal STILL read-only!
    host.set_participant_role(&participant.id, ParticipantRole::ReadWrite, None)
        .expect("promote rw");
    assert!(
        wait_until(Duration::from_secs(3), || {
            guest
                .participant()
                .is_some_and(|p| p.role == ParticipantRole::ReadWrite)
        })
        .await
    );

    guest
        .guest_apply_local_edits(
            "src/lib.rs",
            &[LocalCharEdit {
                start_char: 0,
                delete_len: 0,
                insert_text: "// edited by rw guest\n".to_string(),
            }],
        )
        .expect("rw edit");
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb
                .text_of("src/lib.rs")
                .starts_with("// edited by rw guest\n")
        })
        .await
    );

    guest
        .request_save_file("src/lib.rs")
        .await
        .expect("rw guest save via host");
    let on_disk = std::fs::read_to_string(&lib_file).expect("read saved");
    assert_eq!(
        on_disk,
        "// edited by rw guest\npub fn answer() -> i32 { 42 }\n"
    );

    guest
        .request_rename_file("src/lib.rs", "src/renamed.rs")
        .await
        .expect("rw guest rename via host");
    assert!(!lib_file.exists() && dir.path().join("src/renamed.rs").exists());

    assert!(
        guest
            .send_terminal_write("term-1", "echo nope\n")
            .await
            .is_err()
    );

    // Host explicitly grants & immediately revokes terminal write.
    host.set_terminal_write(&participant.id, true)
        .expect("grant term write");
    guest
        .send_terminal_write("term-1", "echo allowed\n")
        .await
        .expect("term write allowed");
    assert_eq!(
        host_cb.terminal_writes.lock().expect("tw").as_slice(),
        &[("term-1".to_string(), "echo allowed\n".to_string())]
    );

    host.set_terminal_write(&participant.id, false)
        .expect("revoke term write");
    assert!(
        guest
            .send_terminal_write("term-1", "echo revoked\n")
            .await
            .is_err()
    );

    // Agent approvals are ALWAYS host-only.
    assert!(
        guest
            .attempt_agent_approval("agent-1", "merge")
            .await
            .is_err()
    );

    guest.disconnect();
    host.shutdown();
}

#[tokio::test]
async fn dccollabignore_and_secret_exclusion_enforced_across_all_channels() {
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("outside");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
    std::fs::create_dir_all(dir.path().join("private")).expect("mkdir private");

    std::fs::write(dir.path().join(".dccollabignore"), "private/**\n*.key\n")
        .expect("write ignore");
    std::fs::write(
        dir.path().join(".env"),
        "DATABASE_URL=postgres://admin:SECRET_DB_PASS@localhost/prod\n",
    )
    .expect("write env");
    std::fs::write(
        dir.path().join("private/internal.txt"),
        "SECRET_INTERNAL_TOKEN=xyz987\n",
    )
    .expect("write private");
    std::fs::write(dir.path().join("prod.key"), "PRIVATE KEY MATERIAL").expect("write key");
    std::fs::write(
        dir.path().join("src/public.ts"),
        "export const PUBLIC_OK = true;\n",
    )
    .expect("write public");
    let outside_secret = outside.path().join("host_secret.txt");
    std::fs::write(&outside_secret, "OUTSIDE_SECRET_DATA").expect("write outside");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join(".env"), dir.path().join("src/link_env.ts"))
            .expect("symlink env");
        std::os::unix::fs::symlink(&outside_secret, dir.path().join("src/escape.ts"))
            .expect("symlink outside");
    }

    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            workspace_root: Some(dir.path().to_path_buf()),
            ..Default::default()
        },
        Arc::new(DefaultHostCallbacks),
    )
    .await
    .expect("start host");

    assert!(host.share_file_from_rope(".env", "SECRET", false).is_err());
    assert!(
        host.share_file_from_rope("private/internal.txt", "SECRET", false)
            .is_err()
    );
    assert!(
        host.share_file_from_rope("prod.key", "SECRET", false)
            .is_err()
    );
    #[cfg(unix)]
    {
        assert!(
            host.share_file_from_rope("src/link_env.ts", "x", false)
                .is_err()
        );
        assert!(
            host.share_file_from_rope("src/escape.ts", "x", false)
                .is_err()
        );
    }
    host.share_file_from_rope("src/public.ts", "export const PUBLIC_OK = true;\n", false)
        .expect("share public");

    let (guest, req_id) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Guest",
            "fp-sec",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("join");
    let mut guest_events = guest.subscribe_events();
    let p = host
        .approve_guest(&req_id, ParticipantRole::ReadWrite, None)
        .expect("approve");
    assert!(wait_until(Duration::from_secs(3), || guest.participant().is_some()).await);

    // 1) List files excludes secrets, ignored globs, .dccollabignore, and secret symlinks.
    let files = guest.request_list_files().await.expect("list files");
    assert!(
        files.iter().any(|f| f == "src/public.ts"),
        "files={files:?}"
    );
    assert!(!files.iter().any(|f| f.contains(".env")));
    assert!(!files.iter().any(|f| f.contains("private/")));
    assert!(!files.iter().any(|f| f.ends_with(".key")));
    assert!(!files.iter().any(|f| f.contains(".dccollabignore")));
    #[cfg(unix)]
    {
        assert!(
            !files
                .iter()
                .any(|f| f == "src/link_env.ts" || f == "src/escape.ts")
        );
    }

    // 2) Open file blocks secrets, ignored globs, absolute paths, and symlinks.
    assert!(guest.request_open_file(".env").await.is_err());
    assert!(
        guest
            .request_open_file("private/internal.txt")
            .await
            .is_err()
    );
    assert!(guest.request_open_file("prod.key").await.is_err());
    assert!(guest.request_open_file("/etc/passwd").await.is_err());
    #[cfg(unix)]
    {
        assert!(guest.request_open_file("src/link_env.ts").await.is_err());
        assert!(guest.request_open_file("src/escape.ts").await.is_err());
    }

    // 3) Search never leaks secret hits, but finds public hits.
    let secret_hits = guest
        .request_search("SECRET", false, false, 50)
        .await
        .expect("search secret");
    assert!(secret_hits.is_empty(), "Search leaked: {secret_hits:?}");
    let public_hits = guest
        .request_search("PUBLIC_OK", false, false, 50)
        .await
        .expect("search public");
    assert_eq!(public_hits.len(), 1);
    assert_eq!(public_hits[0].file_path, "src/public.ts");

    // 4) Even ReadWrite guest cannot overwrite/save/rename `.dccollabignore`.
    guest
        .send_raw_ops(
            ".dccollabignore",
            vec![CrdtOp::Insert {
                id: OpId {
                    clock: 1,
                    site: p.site_id,
                },
                after: None,
                ch: '#',
            }],
        )
        .expect("send ignore op");
    assert!(guest.request_save_file(".dccollabignore").await.is_err());
    assert!(
        guest
            .request_rename_file("src/public.ts", ".dccollabignore")
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".dccollabignore")).expect("read ignore"),
        "private/**\n*.key\n"
    );

    // 5) Shared terminal output redacts secrets before leaving host.
    host.share_terminal("term-sec", "Shell", true)
        .expect("share term");
    host.publish_terminal_output(
        "term-sec",
        "token=ghp_1234567890abcdefghijklmnopqrstuvwxyz API_KEY=super_secret_key_val\n",
    );
    let mut received_term = String::new();
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Ok(CollabSessionEvent::TerminalOutput { chunk, .. })) =
            tokio::time::timeout(Duration::from_millis(200), guest_events.recv()).await
        {
            received_term = chunk;
            break;
        }
    }
    assert!(!received_term.is_empty(), "Expected terminal output event");
    assert!(!received_term.contains("ghp_1234567890"));
    assert!(!received_term.contains("super_secret_key_val"));

    // 6) Shared Agent session filters ignored diffs and redacts secrets in transcript.
    host.upsert_shared_agent_session(
        CollabSharedAgentSession {
            session_id: "agent-sec".to_string(),
            title: "Audit".to_string(),
            engine: "gemini-cli".to_string(),
            status: "running".to_string(),
            pending_approvals_count: 1,
            host_approval_only: false,
            transcript: vec![CollabSharedAgentTranscriptItem {
                id: "m1".to_string(),
                kind: "assistant".to_string(),
                text: "Found sk-ant-api03-verysecretvalue1234567890 in .env".to_string(),
                timestamp_ms: 1,
            }],
            diffs: vec![
                CollabSharedAgentDiffFile {
                    path: "src/public.ts".to_string(),
                    status: "modified".to_string(),
                    unified_diff: "+export const OK = 1;".to_string(),
                },
                CollabSharedAgentDiffFile {
                    path: ".env".to_string(),
                    status: "modified".to_string(),
                    unified_diff: "+SECRET=leak".to_string(),
                },
                CollabSharedAgentDiffFile {
                    path: "private/internal.txt".to_string(),
                    status: "modified".to_string(),
                    unified_diff: "+SECRET=leak2".to_string(),
                },
            ],
            updated_at_ms: 1,
        },
        true,
    )
    .expect("share agent");

    assert!(wait_until(Duration::from_secs(3), || !guest.shared_agents().is_empty()).await);
    let agents = guest.shared_agents();
    assert_eq!(agents.len(), 1);
    assert!(agents[0].host_approval_only);
    assert_eq!(agents[0].diffs.len(), 1);
    assert_eq!(agents[0].diffs[0].path, "src/public.ts");
    assert!(
        !agents[0].transcript[0]
            .text
            .contains("sk-ant-api03-verysecret")
    );

    guest.disconnect();
    host.shutdown();
}

#[tokio::test]
async fn relay_e2ee_over_wss_tls_hides_plaintext_and_rejects_tampered_and_replayed_frames() {
    let cert_dir = tempfile::tempdir().expect("cert dir");
    let identity =
        generate_ephemeral_ed25519_cert(&["127.0.0.1".to_string(), "localhost".to_string()])
            .expect("gen tls cert");
    let cert_path = cert_dir.path().join("relay-cert.pem");
    let key_path = cert_dir.path().join("relay-key.pem");
    std::fs::write(&cert_path, &identity.cert_pem).expect("write cert");
    std::fs::write(&key_path, &identity.key_pem).expect("write key");

    let observed_payloads: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let observer_clone = Arc::clone(&observed_payloads);

    let relay = RelayServer::start(RelayConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        auth_token: Some("self-hosted-relay-token".to_string()),
        tls_cert_path: Some(cert_path),
        tls_key_path: Some(key_path),
        frame_observer: Some(Arc::new(move |_room, _from, payload| {
            if let Ok(mut guard) = observer_clone.lock() {
                guard.push(payload.to_string());
            }
        })),
        ..Default::default()
    })
    .await
    .expect("start wss relay");

    assert!(relay.ws_url().starts_with("wss://"));
    let relay_tls = CollabTlsClientConfig {
        ca_cert_path: None,
        pinned_cert_sha256: Some(identity.sha256_fingerprint_hex.clone()),
    };

    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "RelayHost".to_string(),
            mode: CollabConnectionMode::Relay,
            relay_url: Some(relay.ws_url().to_string()),
            relay_auth_token: Some("self-hosted-relay-token".to_string()),
            relay_tls_config: relay_tls.clone(),
            ..Default::default()
        },
        Arc::new(DefaultHostCallbacks),
    )
    .await
    .expect("start host on wss relay");

    let parsed_invite = CollabInviteLink::parse_uri(host.invite_link()).expect("parse invite");
    let before_hash = host.invite_link().split('#').next().unwrap_or_default();
    assert!(!before_hash.contains(&parsed_invite.invite_token));
    assert!(!before_hash.contains(&parsed_invite.room_key.to_base64url()));

    host.share_file_from_rope("src/e2ee.ts", "const base = 0;\n", false)
        .expect("share");

    let (guest, req_id) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "RelayGuest",
            "fp-relay",
            ParticipantRole::ReadWrite,
            Some("self-hosted-relay-token".to_string()),
            None,
        )
        .expect("guest cfg"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("guest join over wss relay");

    host.approve_guest(&req_id, ParticipantRole::ReadWrite, None)
        .expect("approve");
    assert!(wait_until(Duration::from_secs(4), || guest.participant().is_some()).await);

    let secret_code = "SUPER_SECRET_COLLAB_PAYLOAD_98765";
    let secret_chat = "PRIVATE_E2EE_CHAT_MESSAGE_43210";
    host.host_apply_local_edits(
        "src/e2ee.ts",
        &[LocalCharEdit {
            start_char: 0,
            delete_len: 0,
            insert_text: format!("// {secret_code}\n"),
        }],
    )
    .expect("host edit");
    guest
        .send_chat(secret_chat.to_string(), None)
        .expect("chat");

    assert!(
        wait_until(Duration::from_secs(4), || {
            guest
                .document_text("src/e2ee.ts")
                .is_some_and(|t| t.contains(secret_code))
                && host
                    .snapshot()
                    .map(|s| s.chat.iter().any(|m| m.text == secret_chat))
                    .unwrap_or(false)
        })
        .await
    );

    // Zero-knowledge relay: saw encrypted frames and ZERO plaintext, token, or key!
    let captured = observed_payloads.lock().expect("obs").clone();
    assert!(captured.len() >= 4, "captured={}", captured.len());
    let room_key_b64 = parsed_invite.room_key.to_base64url();
    for frame in &captured {
        assert!(!frame.contains(secret_code), "Relay saw code plaintext!");
        assert!(!frame.contains(secret_chat), "Relay saw chat plaintext!");
        assert!(
            !frame.contains(&parsed_invite.invite_token),
            "Relay saw invite token!"
        );
        assert!(!frame.contains(&room_key_b64), "Relay saw room key!");
    }

    // Inject BOTH a replayed frame AND a tampered ciphertext frame via a rogue relay socket!
    let sample_guest_env = captured
        .iter()
        .filter_map(|p| serde_json::from_str::<EncryptedFrameEnvelope>(p).ok())
        .find(|e| e.sender_id != "host")
        .expect("captured guest envelope");

    let req = relay.ws_url().into_client_request().expect("ws req");
    let connector = build_tls_connector(&relay_tls).expect("tls connector");
    let (mut rogue_ws, _) =
        tokio_tungstenite::connect_async_tls_with_config(req, None, false, Some(connector))
            .await
            .expect("rogue connect");
    let reg = serde_json::to_string(&RelayWireMessage::RegisterGuest {
        room_id: host.room_id().to_string(),
        auth_token: Some("self-hosted-relay-token".to_string()),
    })
    .expect("reg json");
    rogue_ws
        .send(Message::Text(reg.into()))
        .await
        .expect("send reg");
    let _ = rogue_ws.next().await;

    let replay_fwd = serde_json::to_string(&RelayWireMessage::Forward {
        room_id: host.room_id().to_string(),
        target_conn_id: None,
        payload: serde_json::to_string(&sample_guest_env).expect("env"),
    })
    .expect("fwd");
    rogue_ws
        .send(Message::Text(replay_fwd.into()))
        .await
        .expect("send replay");

    let mut tampered = sample_guest_env.clone();
    tampered.ciphertext_b64.push('A');
    let tamper_fwd = serde_json::to_string(&RelayWireMessage::Forward {
        room_id: host.room_id().to_string(),
        target_conn_id: None,
        payload: serde_json::to_string(&tampered).expect("tampered"),
    })
    .expect("fwd tampered");
    rogue_ws
        .send(Message::Text(tamper_fwd.into()))
        .await
        .expect("send tamper");
    sleep(Duration::from_millis(100)).await;

    assert_eq!(
        host.snapshot()
            .expect("snap")
            .chat
            .iter()
            .filter(|m| m.text == secret_chat)
            .count(),
        1,
        "Replayed chat frame MUST NOT be processed twice"
    );
    guest
        .guest_apply_local_edits(
            "src/e2ee.ts",
            &[LocalCharEdit {
                start_char: 0,
                delete_len: 0,
                insert_text: "// post-attack\n".to_string(),
            }],
        )
        .expect("post-attack edit");
    assert!(
        wait_until(Duration::from_secs(4), || {
            host.document_text("src/e2ee.ts")
                .is_ok_and(|t| t.starts_with("// post-attack\n"))
        })
        .await
    );

    // Bonus: Verify LAN mode with ephemeral Ed25519 TLS + SHA-256 cert pinning works end-to-end!
    let lan_host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "LanTlsHost".to_string(),
            mode: CollabConnectionMode::Lan,
            bind_interface: Some("127.0.0.1".to_string()),
            enable_ephemeral_lan_tls: true,
            ..Default::default()
        },
        Arc::new(DefaultHostCallbacks),
    )
    .await
    .expect("start lan tls host");
    assert!(lan_host.endpoint_url().starts_with("wss://"));
    assert!(lan_host.tls_fingerprint().is_some());
    let (lan_guest, lan_req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            lan_host.invite_link(),
            "LanGuest",
            "fp-lan",
            ParticipantRole::ReadOnly,
            None,
            None,
        )
        .expect("parse lan invite"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("join lan tls host");
    lan_host
        .approve_guest(&lan_req, ParticipantRole::ReadOnly, None)
        .expect("approve lan guest");
    assert!(wait_until(Duration::from_secs(3), || lan_guest.participant().is_some()).await);

    lan_guest.disconnect();
    lan_host.shutdown();
    guest.disconnect();
    host.shutdown();
    relay.shutdown();
}
