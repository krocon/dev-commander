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
    let rejected = wait_until(Duration::from_secs(3), || {
        guest
            .last_error()
            .as_deref()
            .is_some_and(|e| e.to_lowercase().contains("read-only"))
    })
    .await;
    assert!(
        rejected,
        "Expected read-only error from host, got {:?}",
        guest.last_error()
    );
    assert_eq!(
        host.document_text("src/lib.rs").expect("host doc"),
        "pub fn answer() -> i32 { 42 }\n"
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

/// Regression tests [H-2], [H-3], [M-1], and [M-2]:
/// - [H-2] `.dc/**`, `.dev-commander/**`, `.dcaiignore`, `.aiignore`, `sub/.dc/tasks.json`,
///   `file://` URIs, and `%2e%2e` are blocked across Open, SubmitOps, Save, and Rename for ReadWrite guests.
/// - [H-3] Non-loopback `ws://` relay URLs and unencrypted non-loopback LAN mode are hard-rejected;
///   `wss://` and loopback `ws://127.0.0.1` remain allowed.
/// - [M-1] Multi-assignment redaction (`env=prod API_KEY=...`, `host=db DB_PASS=...`) and absolute/
///   Windows secret file references in shared Agent transcripts are fully redacted.
/// - [M-2] Terminal write permissions are enforced per `(participant_id, terminal_id)` pair.
#[tokio::test]
async fn audit_regressions_dc_dirs_tls_redaction_and_per_terminal_write_grants() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(dir.path().join(".dc")).expect("mkdir .dc");
    std::fs::create_dir_all(dir.path().join(".dev-commander")).expect("mkdir .dev-commander");
    std::fs::create_dir_all(dir.path().join("sub/.dc")).expect("mkdir sub/.dc");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
    std::fs::write(dir.path().join(".dc/tasks.json"), "{\"cmd\":\"secret\"}").expect("write");
    std::fs::write(dir.path().join(".dc/mcp.json"), "{\"token\":\"secret\"}").expect("write");
    std::fs::write(
        dir.path().join(".dev-commander/settings.json"),
        "{\"apiKey\":\"secret\"}",
    )
    .expect("write");
    std::fs::write(dir.path().join("sub/.dc/tasks.json"), "{\"nested\":true}").expect("write");
    std::fs::write(dir.path().join(".dcaiignore"), "private/**\n").expect("write");
    std::fs::write(dir.path().join(".aiignore"), "keys/**\n").expect("write");
    std::fs::write(dir.path().join(".dccollabignore"), "private/**\n").expect("write");
    std::fs::write(dir.path().join("src/ok.ts"), "export const ok = 1;\n").expect("write");

    let cb = Arc::new(HostTestCallbacks::new());
    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "SecHost".to_string(),
            mode: CollabConnectionMode::Localhost,
            workspace_root: Some(dir.path().to_path_buf()),
            ..Default::default()
        },
        Arc::clone(&cb) as Arc<dyn CollabHostCallbacks>,
    )
    .await
    .expect("start host");
    host.share_file_from_rope("src/ok.ts", "export const ok = 1;\n", false)
        .expect("share ok.ts");

    let (guest, req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "RwGuest",
            "fp-rw-audit",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse invite"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("join guest");
    let participant = host
        .approve_guest(&req, ParticipantRole::ReadWrite, None)
        .expect("approve rw guest");
    assert!(wait_until(Duration::from_secs(3), || guest.participant().is_some()).await);

    // [H-2]: Every protected IDE config / ignore / URI / encoded path MUST be rejected across all ops!
    let blocked_paths = [
        ".dc/tasks.json",
        ".dc/mcp.json",
        ".dev-commander/settings.json",
        ".dcaiignore",
        ".aiignore",
        ".dccollabignore",
        "sub/.dc/tasks.json",
        "SUB/.DC/TASKS.JSON",
        "file:///etc/passwd",
        "%2e%2e/.env",
    ];
    for p in blocked_paths {
        assert!(
            guest.request_open_file(p).await.is_err(),
            "OpenFileRequest must reject '{p}'"
        );
        guest
            .send_raw_ops(
                p,
                vec![CrdtOp::Insert {
                    id: OpId {
                        clock: 1,
                        site: participant.site_id,
                    },
                    after: None,
                    ch: '!',
                }],
            )
            .expect("send raw op");
        assert!(
            guest.request_save_file(p).await.is_err(),
            "RequestSave must reject '{p}'"
        );
        assert!(
            guest.request_rename_file("src/ok.ts", p).await.is_err(),
            "RequestRename target must reject '{p}'"
        );
        assert!(
            guest
                .request_rename_file(p, "src/renamed.ts")
                .await
                .is_err(),
            "RequestRename source must reject '{p}'"
        );
    }
    let listed = guest.request_list_files().await.expect("list files");
    assert!(listed.contains(&"src/ok.ts".to_string()));
    for p in [
        ".dc/tasks.json",
        ".dc/mcp.json",
        ".dev-commander/settings.json",
        ".dcaiignore",
        ".aiignore",
        "sub/.dc/tasks.json",
    ] {
        assert!(!listed.contains(&p.to_string()), "List must hide '{p}'");
    }

    // [H-3]: Non-loopback `ws://` rejected at URL validator, invite link, host start, and guest join!
    assert!(dc_collab::validate_collab_ws_url("ws://relay.example.com:8443").is_err());
    assert!(dc_collab::validate_collab_ws_url("wss://relay.example.com:8443").is_ok());
    assert!(dc_collab::validate_collab_ws_url("ws://127.0.0.1:8787").is_ok());
    assert!(dc_collab::validate_collab_ws_url("ws://localhost:8787").is_ok());
    assert!(dc_collab::validate_collab_ws_url("ws://[::1]:8787").is_ok());

    let bad_invite = format!(
        "dc-collab://join?mode=relay&relay=ws%3A%2F%2Frelay.example.com%3A8443&room=r1#t=tok&k={}",
        dc_collab::RoomKey::generate().expect("key").to_base64url()
    );
    assert!(CollabInviteLink::parse_uri(&bad_invite).is_err());
    assert!(
        CollabGuestJoinConfig::from_invite_link(
            &bad_invite,
            "G",
            "fp",
            ParticipantRole::ReadOnly,
            Some("secret-auth".to_string()),
            None,
        )
        .is_err()
    );
    assert!(
        CollabEncryptedHost::start(
            CollabHostStartConfig {
                host_name: "BadRelay".to_string(),
                mode: CollabConnectionMode::Relay,
                relay_url: Some("ws://relay.example.com:8443".to_string()),
                relay_auth_token: Some("must-not-leak".to_string()),
                ..Default::default()
            },
            Arc::new(DefaultHostCallbacks),
        )
        .await
        .is_err()
    );
    assert!(
        CollabEncryptedHost::start(
            CollabHostStartConfig {
                host_name: "BadLan".to_string(),
                mode: CollabConnectionMode::Lan,
                bind_interface: Some("192.168.1.42".to_string()),
                enable_ephemeral_lan_tls: false,
                ..Default::default()
            },
            Arc::new(DefaultHostCallbacks),
        )
        .await
        .is_err()
    );

    // [M-1]: Multi-assignment redaction & absolute/Windows path filtering in agent transcripts!
    let multi_line = dc_collab::sanitize_collab_stream_output(
        "env=prod API_KEY=super_secret_val\nhost=db DB_PASS=hunter2 user=app\n",
    );
    assert!(multi_line.contains("env=prod"));
    assert!(multi_line.contains("host=db"));
    assert!(multi_line.contains("user=app"));
    assert!(!multi_line.contains("super_secret_val"));
    assert!(!multi_line.contains("hunter2"));

    let guard = dc_collab::CollabPathGuard::from_workspace_root(dir.path().to_path_buf(), &[]);
    let abs_private = format!("{}/private/secret.txt", dir.path().display());
    let sanitized_transcript = dc_collab::sanitize_agent_transcript(
        &guard,
        vec![
            CollabSharedAgentTranscriptItem {
                id: "t1".to_string(),
                kind: "tool".to_string(),
                text: "Read /repo/.env and found secrets".to_string(),
                timestamp_ms: 1,
            },
            CollabSharedAgentTranscriptItem {
                id: "t2".to_string(),
                kind: "tool".to_string(),
                text: format!("Inspecting {abs_private}:12"),
                timestamp_ms: 2,
            },
            CollabSharedAgentTranscriptItem {
                id: "t3".to_string(),
                kind: "tool".to_string(),
                text: "Loaded C:\\repo\\.dc\\mcp.json".to_string(),
                timestamp_ms: 3,
            },
            CollabSharedAgentTranscriptItem {
                id: "t4".to_string(),
                kind: "assistant".to_string(),
                text: "Edited src/ok.ts cleanly".to_string(),
                timestamp_ms: 4,
            },
        ],
    );
    assert!(sanitized_transcript[0].text.contains("[Content redacted"));
    assert!(sanitized_transcript[1].text.contains("[Content redacted"));
    assert!(sanitized_transcript[2].text.contains("[Content redacted"));
    assert_eq!(sanitized_transcript[3].text, "Edited src/ok.ts cleanly");

    // [M-2]: Per-(participant_id, terminal_id) write permission enforcement!
    host.share_terminal("term-A", "Shell A", true)
        .expect("share term A");
    host.share_terminal("term-B", "Shell B", true)
        .expect("share term B");
    // Read-only by default on both A and B.
    assert!(
        guest
            .send_terminal_write("term-A", "echo a\n")
            .await
            .is_err()
    );
    assert!(
        guest
            .send_terminal_write("term-B", "echo b\n")
            .await
            .is_err()
    );

    // Grant write access ONLY on term-A -> term-A succeeds, term-B STILL rejected!
    host.set_terminal_write_access(&participant.id, "term-A", true)
        .expect("grant term A only");
    guest
        .send_terminal_write("term-A", "echo allowed-a\n")
        .await
        .expect("term-A write must succeed");
    assert!(
        guest
            .send_terminal_write("term-B", "echo blocked-b\n")
            .await
            .is_err(),
        "term-B must remain read-only when only term-A was granted"
    );

    // Revoke term-A -> immediately blocked again!
    host.set_terminal_write_access(&participant.id, "term-A", false)
        .expect("revoke term A");
    assert!(
        guest
            .send_terminal_write("term-A", "echo blocked-a\n")
            .await
            .is_err()
    );

    // [NEU-N-2]: Trailing slashes on blocked secret/ignore paths are rejected while dir prefix globs still match.
    assert!(!dc_collab::is_file_allowed_for_collab(".env/", &[]));
    assert!(!dc_collab::is_file_allowed_for_collab(
        ".dccollabignore/",
        &[]
    ));
    assert!(!dc_collab::is_file_allowed_for_collab(".dc/", &[]));
    assert!(!dc_collab::is_file_allowed_for_collab(
        "secrets/token.txt",
        &["secrets/".to_string()]
    ));
    assert!(guard.validate_read_path(".env/").is_err());
    assert!(guard.validate_read_path(".dccollabignore/").is_err());

    guest.disconnect();
    host.shutdown();
}

/// Regression test [NEU-H-1]:
/// A `ReadOnly` peer in the same room (who knows the room key, valid `invite_token`, and a
/// disconnected `ReadWrite` guest's `participant_id`, `name`, and `fingerprint`) MUST NOT be able
/// to hijack the `ReadWrite` guest's identity/role/terminal grants via `ResumeSession` with
/// `resume_token: ""` (or any wrong token). Additionally, once a guest is kicked, resuming fails.
#[tokio::test]
async fn resume_session_rejects_empty_resume_token_hijack_and_kicked_guest() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    std::fs::write(dir.path().join("src/app.ts"), "export const v = 1;\n").expect("write");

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
    host.share_file_from_rope("src/app.ts", "export const v = 1;\n", false)
        .expect("share");
    host.share_terminal("term-1", "zsh", true)
        .expect("share term");

    let invite = CollabInviteLink::parse_uri(host.invite_link()).expect("parse invite");

    // Admit Alice as ReadWrite with terminal write access, and Mallory as ReadOnly.
    let (alice, alice_req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "AliceRW",
            "fp-alice",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("alice cfg"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("alice join");
    let alice_p = host
        .approve_guest(&alice_req, ParticipantRole::ReadWrite, None)
        .expect("approve alice");
    host.set_terminal_write_access(&alice_p.id, "term-1", true)
        .expect("grant alice term");
    assert!(wait_until(Duration::from_secs(3), || alice.participant().is_some()).await);

    let (mallory, mallory_req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "MalloryRO",
            "fp-mallory",
            ParticipantRole::ReadOnly,
            None,
            None,
        )
        .expect("mallory cfg"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("mallory join");
    host.approve_guest(&mallory_req, ParticipantRole::ReadOnly, None)
        .expect("approve mallory");
    assert!(wait_until(Duration::from_secs(3), || mallory.participant().is_some()).await);

    // Alice disconnects -> sits in `disconnected_participants` awaiting legitimate resume.
    alice.drop_transport_for_reconnect();
    assert!(
        wait_until(Duration::from_secs(3), || {
            host.snapshot()
                .map(|s| !s.participants.iter().any(|p| p.id == alice_p.id))
                .unwrap_or(false)
        })
        .await
    );

    // Mallory opens a raw E2EE WS connection and attempts to hijack AliceRW using
    // `resume_token: ""` + valid `invite_token` (and also tries a guessed token).
    for forged_resume_token in ["", "wrong-guessed-token"] {
        let req = invite
            .endpoint_url
            .clone()
            .into_client_request()
            .expect("ws req");
        let (mut ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .expect("connect raw ws");
        let attacker_id = format!("attacker-{forged_resume_token}");
        let mut cipher =
            dc_collab::CollabCipher::new(invite.room_id.clone(), invite.room_key.clone())
                .expect("cipher");
        let env = cipher
            .seal_json(
                &attacker_id,
                Some("host"),
                &dc_collab::CollabWireV2::ResumeSession {
                    invite_token: invite.invite_token.clone(),
                    resume_token: forged_resume_token.to_string(),
                    participant_id: alice_p.id.clone(),
                    guest_name: "AliceRW".to_string(),
                    fingerprint: "fp-alice".to_string(),
                    pending_ops: std::collections::BTreeMap::new(),
                },
            )
            .expect("seal forged resume");
        ws.send(Message::Text(
            serde_json::to_string(&env).expect("json").into(),
        ))
        .await
        .expect("send forged resume");

        let reply_raw = tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .expect("reply timeout")
            .expect("reply frame")
            .expect("ws ok");
        let Message::Text(reply_text) = reply_raw else {
            panic!("expected encrypted text reply");
        };
        let reply_env: EncryptedFrameEnvelope =
            serde_json::from_str(&reply_text).expect("parse reply env");
        let reply_msg: dc_collab::CollabWireV2 = cipher
            .open_json(Some("host"), &reply_env)
            .expect("decrypt reply");
        assert!(
            matches!(reply_msg, dc_collab::CollabWireV2::JoinRejected { .. }),
            "Forged ResumeSession with resume_token='{forged_resume_token}' MUST be rejected, got {reply_msg:?}"
        );
    }

    // Host kicks disconnected Alice -> even Alice's real `reconnect_and_resync` with her real
    // `resume_token` MUST be rejected!
    host.kick_participant(&alice_p.id)
        .expect("kick disconnected alice");
    assert!(
        alice.reconnect_and_resync().await.is_err(),
        "Kicked guest MUST NOT be able to resume even with original resume_token"
    );

    mallory.disconnect();
    alice.disconnect();
    host.shutdown();
}

/// Regression test [NEU-M-2]:
/// When the Host revokes the last shared Agent session and stops the last shared Terminal while a
/// guest is disconnected, `reconnect_and_resync` MUST replace `shared_agents` and
/// `shared_terminals` authoritatively with empty vectors `[]` instead of retaining stale entries.
#[tokio::test]
async fn reconnect_clears_revoked_agent_sessions_and_stopped_terminals() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("write");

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

    host.share_terminal("term-only", "zsh", true)
        .expect("share terminal");
    let agent_snapshot = CollabSharedAgentSession {
        session_id: "agent-only".to_string(),
        title: "Build Agent".to_string(),
        engine: "builtIn".to_string(),
        status: "running".to_string(),
        pending_approvals_count: 1,
        host_approval_only: true,
        transcript: vec![CollabSharedAgentTranscriptItem {
            id: "m1".to_string(),
            kind: "assistant".to_string(),
            text: "Checking src/main.rs".to_string(),
            timestamp_ms: 1,
        }],
        diffs: vec![],
        updated_at_ms: 1,
    };
    host.upsert_shared_agent_session(agent_snapshot.clone(), true)
        .expect("share agent");

    let (guest, req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "GuestReconnect",
            "fp-reconn",
            ParticipantRole::ReadOnly,
            None,
            None,
        )
        .expect("cfg"),
        Arc::new(DefaultGuestCallbacks),
    )
    .await
    .expect("join");
    let guest_p = host
        .approve_guest(&req, ParticipantRole::ReadOnly, None)
        .expect("approve");
    assert!(
        wait_until(Duration::from_secs(3), || {
            guest.participant().is_some()
                && guest.shared_terminals().len() == 1
                && guest.shared_agents().len() == 1
        })
        .await,
        "Guest should initially see 1 shared terminal and 1 shared agent"
    );

    // Disconnect guest, then revoke the ONLY shared terminal & ONLY shared agent on the Host.
    guest.drop_transport_for_reconnect();
    assert!(
        wait_until(Duration::from_secs(3), || {
            host.snapshot()
                .map(|s| !s.participants.iter().any(|p| p.id == guest_p.id))
                .unwrap_or(false)
        })
        .await
    );
    host.share_terminal("term-only", "zsh", false)
        .expect("stop terminal");
    host.upsert_shared_agent_session(agent_snapshot, false)
        .expect("revoke agent");

    // Guest reconnects -> BOTH shared_terminals and shared_agents MUST now be empty!
    guest.reconnect_and_resync().await.expect("reconnect guest");
    assert!(
        guest.shared_terminals().is_empty(),
        "Stopped terminal MUST be cleared on reconnect, got {:?}",
        guest.shared_terminals()
    );
    assert!(
        guest.shared_agents().is_empty(),
        "Revoked agent session MUST be cleared on reconnect, got {:?}",
        guest.shared_agents()
    );

    guest.disconnect();
    host.shutdown();
}
