use super::*;
use crate::session::CollabSecurityPolicy;
use std::time::Duration;

async fn wait_until<F>(mut check: F) -> bool
where
    F: FnMut() -> bool,
{
    for _ in 0..80 {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

#[tokio::test]
async fn real_websocket_host_and_two_guests_converge_with_rbac_and_approval() {
    let server =
        CollabWsServer::start("127.0.0.1:0", "Host Alice", CollabSecurityPolicy::default())
            .await
            .expect("start ws server");

    server
        .share_file("src/main.rs", "fn main() {}\n")
        .expect("share allowed file");
    assert!(
        server.share_file(".env", "SECRET=1").is_err(),
        ".env must remain blocked"
    );

    let token = server.snapshot().expect("snap").invite_token;
    let ws_url = server.ws_url();

    // 1. Bad invite token MUST be rejected immediately
    let bad_join = CollabWsClient::connect_and_request_join(
        &ws_url,
        "dc-live-invalid-token",
        "Mallory",
        "fp-bad",
        ParticipantRole::ReadWrite,
    )
    .await;
    assert!(bad_join.is_err());

    // 2. Guest 1 (ReadWrite) & Guest 2 (ReadOnly) connect over real loopback WebSockets
    let (guest_rw, req_rw) = CollabWsClient::connect_and_request_join(
        &ws_url,
        &token,
        "Bob",
        "fp-bob",
        ParticipantRole::ReadWrite,
    )
    .await
    .expect("guest_rw pending");

    let (guest_ro, req_ro) = CollabWsClient::connect_and_request_join(
        &ws_url,
        &token,
        "Carol",
        "fp-carol",
        ParticipantRole::ReadOnly,
    )
    .await
    .expect("guest_ro pending");

    // Host approves both guests
    server
        .approve_guest(&req_rw, ParticipantRole::ReadWrite, None)
        .expect("approve bob");
    server
        .approve_guest(&req_ro, ParticipantRole::ReadOnly, None)
        .expect("approve carol");

    assert!(
        wait_until(|| guest_rw.document_text("src/main.rs").as_deref() == Some("fn main() {}\n"))
            .await,
        "guest_rw receives initial document snapshot"
    );
    assert!(
        wait_until(|| guest_ro.document_text("src/main.rs").as_deref() == Some("fn main() {}\n"))
            .await,
        "guest_ro receives initial document snapshot"
    );

    // 3. Concurrent edits from Host and Guest RW over real WebSockets MUST converge on all 3 peers!
    server
        .host_insert("src/main.rs", 0, "// live\n")
        .expect("host insert");
    guest_rw
        .local_insert("src/main.rs", 11, "println!(\"ws\");")
        .expect("guest_rw insert");

    let expected = "// live\nfn main() {println!(\"ws\");}\n";
    assert!(
        wait_until(|| server.read_shared_file("src/main.rs").ok().as_deref() == Some(expected))
            .await,
        "server converged"
    );
    assert!(
        wait_until(|| guest_rw.document_text("src/main.rs").as_deref() == Some(expected)).await,
        "guest_rw converged"
    );
    assert!(
        wait_until(|| guest_ro.document_text("src/main.rs").as_deref() == Some(expected)).await,
        "guest_ro converged"
    );

    // 4. ReadOnly guest attempting to edit MUST be rejected server-side!
    let _ = guest_ro.local_insert("src/main.rs", 0, "ILLEGAL");
    assert!(
        wait_until(|| guest_ro.last_error().is_some()).await,
        "readonly edit must receive server RBAC error"
    );
    assert_eq!(
        server.read_shared_file("src/main.rs").expect("host text"),
        expected
    );

    // 5. Real WebSocket chat broadcast
    guest_rw
        .send_chat(
            "Check src/main.rs:1".to_string(),
            Some("src/main.rs:1".to_string()),
        )
        .expect("send chat");
    assert!(
        wait_until(|| !server.snapshot().unwrap().chat.is_empty()).await,
        "host received guest chat"
    );

    server.shutdown();
}
