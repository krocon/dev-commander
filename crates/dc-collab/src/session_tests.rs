use super::*;
use crate::crdt::{CrdtOp, OpId};
use crate::crypto::constant_time_eq;
use dc_core::DcErrorCode;

#[test]
fn security_policy_hard_blocks_secrets_and_dccollabignore_globs() {
    let ignore_file = r#"
# Project-specific private files
secrets/
*.tfvars
config/**/local-creds.json
"#;
    let policy = CollabSecurityPolicy::from_dccollabignore(ignore_file);

    // Built-in hard blocks (must never be shared).
    for blocked in [
        ".env",
        ".env.local",
        ".env.production",
        "apps/api/.env",
        "apps/api/.env.staging",
        "certs/server.pem",
        "tls/private.key",
        ".git/config",
        "subrepo/.git/config",
        ".dc/tasks.json",
        ".dc/mcp.json",
        "sub/.dc/tasks.json",
        ".dev-commander/settings.json",
        "sub/.dev-commander/state.json",
        ".dccollabignore",
        ".dcaiignore",
        ".aiignore",
        "nested/.DC/TASKS.JSON",
        "nested/.AIIGNORE",
        "../outside.rs",
        "secrets/api-token.txt",
        "infra/prod.tfvars",
        "config/eu/local-creds.json",
    ] {
        assert!(
            !policy.is_file_allowed(blocked),
            "expected '{blocked}' to be blocked"
        );
    }

    // Normal source files remain allowed.
    for allowed in [
        "src/main.rs",
        "packages/ui-kit/src/index.ts",
        "docs/env-guide.md",
        "config/default.json",
    ] {
        assert!(
            policy.is_file_allowed(allowed),
            "expected '{allowed}' to be allowed"
        );
    }
}

#[test]
fn host_requires_approval_enforces_readonly_and_supports_kick_follow_spotlight_chat() {
    let now = 1_733_300_000_000;
    let mut host = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
    host.share_file("src/app.ts", "const x = 1;")
        .expect("share app.ts");

    // Blocked secret files cannot be shared or read.
    let secret_err = host
        .share_file(".env.local", "API_KEY=secret")
        .expect_err("must block .env.local");
    assert_eq!(secret_err.code, DcErrorCode::PermissionDenied);

    let token = host.invite_token().to_string();

    // Wrong token or expired token rejected.
    assert_eq!(
        host.request_join(
            "wrong-token",
            "Alice",
            "fp-1",
            ParticipantRole::ReadWrite,
            now
        )
        .expect_err("wrong token")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        host.request_join(
            &token,
            "Alice",
            "fp-1",
            ParticipantRole::ReadWrite,
            host.invite_expires_at_ms() + 1
        )
        .expect_err("expired token")
        .code,
        DcErrorCode::PermissionDenied
    );

    // Request join queues pending approval; guest is NOT admitted yet.
    let req_rw = host
        .request_join(
            &token,
            "Alice",
            "fp-alice",
            ParticipantRole::ReadWrite,
            now + 10,
        )
        .expect("queue alice");
    let req_ro = host
        .request_join(&token, "Bob", "fp-bob", ParticipantRole::ReadOnly, now + 20)
        .expect("queue bob");
    let req_reject = host
        .request_join(&token, "Eve", "fp-eve", ParticipantRole::ReadOnly, now + 30)
        .expect("queue eve");

    assert_eq!(host.snapshot().pending_requests.len(), 3);
    assert_eq!(host.snapshot().participants.len(), 1);

    let alice = host
        .approve_guest(&req_rw.request_id, ParticipantRole::ReadWrite, None)
        .expect("approve alice");
    let bob = host
        .approve_guest(&req_ro.request_id, ParticipantRole::ReadOnly, None)
        .expect("approve bob");
    let rejected = host
        .reject_guest(&req_reject.request_id)
        .expect("reject eve");
    assert_eq!(rejected.guest_name, "Eve");

    // Server-side RBAC: ReadOnly guest MUST receive PermissionDenied on apply_guest_op.
    let illegal_op = CrdtOp::Insert {
        id: OpId {
            clock: 99,
            site: bob.site_id,
        },
        after: None,
        ch: '!',
    };
    let ro_err = host
        .apply_guest_op(&bob.id, "src/app.ts", illegal_op)
        .expect_err("readonly guest write must fail");
    assert_eq!(ro_err.code, DcErrorCode::PermissionDenied);

    // Follow, spotlight, and chat workflows.
    host.set_follow_target(&bob.id, Some(&alice.id))
        .expect("bob follows alice");
    let spot = host
        .spotlight_all("host", "src/app.ts", 42, 8)
        .expect("spotlight");
    assert_eq!(spot.line, 42);
    let msg = host
        .post_chat_message(
            &alice.id,
            "Check line 42",
            Some("src/app.ts:42".to_string()),
            now + 50,
        )
        .expect("chat");
    assert_eq!(msg.code_ref.as_deref(), Some("src/app.ts:42"));

    // Kicking Alice clears Bob's following_id.
    let kicked = host.kick_participant(&alice.id).expect("kick alice");
    assert_eq!(kicked.name, "Alice");
    let snap = host.snapshot();
    assert_eq!(snap.participants.len(), 2);
    let bob_snap = snap
        .participants
        .iter()
        .find(|p| p.id == bob.id)
        .expect("bob still present");
    assert!(bob_snap.following_id.is_none());
}

#[test]
fn loopback_network_converges_across_three_clients_and_blocks_readonly_guest() {
    let mut net = LoopbackCollabNetwork::new(
        "Host",
        "src/lib.rs",
        "fn run() {}\n",
        CollabSecurityPolicy::default(),
    )
    .expect("init loopback");

    let alice = net
        .add_approved_guest("Alice", ParticipantRole::ReadWrite)
        .expect("add alice");
    let bob = net
        .add_approved_guest("Bob", ParticipantRole::ReadWrite)
        .expect("add bob");
    let viewer = net
        .add_approved_guest("Viewer", ParticipantRole::ReadOnly)
        .expect("add viewer");

    // Concurrent edits across host + 2 ReadWrite guests.
    net.client_insert("host", 0, "// doc\n")
        .expect("host insert");
    net.client_insert(&alice.id, 10, "let a = 1; ")
        .expect("alice insert");
    net.client_insert(&bob.id, 10, "let b = 2; ")
        .expect("bob insert");

    // ReadOnly guest cannot edit.
    let err = net
        .client_insert(&viewer.id, 0, "hack")
        .expect_err("viewer write blocked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // Shuffled out-of-order delivery across all 4 replicas -> identical text!
    net.flush_shuffled(12345);
    let converged = net.assert_converged().expect("all 4 replicas converged");
    assert!(converged.contains("// doc\n"));
    assert!(converged.contains("let a = 1; "));
    assert!(converged.contains("let b = 2; "));

    // Alice undoes ONLY her own edit; host and Bob edits remain intact.
    net.client_undo(&alice.id).expect("alice undo");
    net.flush_shuffled(98765);
    let after_undo = net.assert_converged().expect("converged after undo");
    assert!(!after_undo.contains("let a = 1; "));
    assert!(after_undo.contains("let b = 2; "));
    assert!(after_undo.contains("// doc\n"));
}

#[test]
fn presence_spotlight_and_end_session_enforce_security_boundaries() {
    let now = 1_733_300_000_000;
    let mut host = CollabSessionHost::new_at("Host", CollabSecurityPolicy::default(), now);
    host.share_file("src/main.rs", "fn main() {}")
        .expect("share");
    let token = host.invite_token().to_string();
    let req = host
        .request_join(&token, "Guest", "fp-g", ParticipantRole::ReadWrite, now + 1)
        .expect("join req");
    let guest = host
        .approve_guest(&req.request_id, ParticipantRole::ReadWrite, None)
        .expect("approve");

    // Presence and spotlight must reject secret file paths.
    let bad_presence = RemotePresence {
        participant_id: guest.id.clone(),
        name: guest.name.clone(),
        color_token: guest.color_token.clone(),
        file_path: ".env.production".to_string(),
        line: 1,
        column: 1,
        selection_end_line: None,
        selection_end_col: None,
        following_id: None,
    };
    assert_eq!(
        host.update_presence(bad_presence)
            .expect_err("block .env presence")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        host.spotlight_all("host", "certs/server.key", 1, 1)
            .expect_err("block .key spotlight")
            .code,
        DcErrorCode::PermissionDenied
    );

    // Ending the session disconnects guests and rejects further ops.
    host.end_session();
    assert!(!host.is_active());
    assert_eq!(host.snapshot().participants.len(), 1);
    let op = CrdtOp::Insert {
        id: OpId {
            clock: 10,
            site: guest.site_id,
        },
        after: None,
        ch: 'x',
    };
    assert_eq!(
        host.apply_guest_op(&guest.id, "src/main.rs", op)
            .expect_err("ended session rejects ops")
            .code,
        DcErrorCode::PermissionDenied
    );
}

#[test]
fn csprng_tokens_differ_at_same_timestamp_blocks_site_spoofing_and_extended_secrets() {
    let now = 1_733_300_000_000;
    let host_a = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
    let host_b = CollabSessionHost::new_at("Marc", CollabSecurityPolicy::default(), now);
    assert_ne!(host_a.invite_token(), host_b.invite_token());
    assert!(constant_time_eq(b"abc123", b"abc123"));
    assert!(!constant_time_eq(b"abc123", b"abc124"));
    assert!(!constant_time_eq(b"abc", b"abcd"));

    let policy = CollabSecurityPolicy::default();
    for secret in [
        "id_rsa",
        ".ssh/id_ed25519",
        "cert.p12",
        ".npmrc",
        ".netrc",
        "http-client.private.env.json",
        ".git/HEAD",
        "sub/.git/objects/pack",
        ".dc/mcp.json",
        ".dev-commander/settings.json",
        ".dcaiignore",
        ".aiignore",
    ] {
        assert!(
            !policy.is_file_allowed(secret),
            "expected '{secret}' to be hard-blocked"
        );
    }

    let mut host = host_a;
    host.share_file("src/main.rs", "fn main() {}")
        .expect("share");
    let token = host.invite_token().to_string();
    let req = host
        .request_join(&token, "Alice", "fp-a", ParticipantRole::ReadWrite, now + 1)
        .expect("request");
    let alice = host
        .approve_guest(&req.request_id, ParticipantRole::ReadWrite, None)
        .expect("approve");

    // Spoofed op claiming host site_id (1) from Alice (site_id 2) must be rejected.
    let spoofed = CrdtOp::Insert {
        id: OpId { clock: 1, site: 1 },
        after: None,
        ch: 'X',
    };
    let err = host
        .apply_guest_op(&alice.id, "src/main.rs", spoofed)
        .expect_err("must reject site spoofing");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
