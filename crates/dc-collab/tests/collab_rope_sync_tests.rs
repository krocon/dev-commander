//! Rust-to-Rust CRDT <-> `dc-editor-core` Rope convergence, reconnect catch-up,
//! and per-site local Undo/Redo integration & property tests (Prompt 028).

use dc_collab::{
    CoalescedTextPatch, CollabConnectionMode, CollabEncryptedClient, CollabEncryptedHost,
    CollabGuestCallbacks, CollabGuestJoinConfig, CollabHostCallbacks, CollabHostStartConfig,
    CrdtOp, DefaultHostCallbacks, LocalCharEdit, ParticipantPermissions, ParticipantRole,
    RgaDocument, coalesce_deltas,
};
use dc_core::DcResult;
use dc_editor_core::{CollabRopePatch, DocumentMutationEvent, EditorPosition, EditorSession};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;

fn to_rope_patches(patches: Vec<CoalescedTextPatch>) -> Vec<CollabRopePatch> {
    patches
        .into_iter()
        .map(|p| CollabRopePatch {
            start_char: p.start_char,
            delete_len: p.delete_len,
            insert_text: p.insert_text,
        })
        .collect()
}

fn drain_session_local_edits(session: &mut EditorSession) -> Vec<LocalCharEdit> {
    let mut out = Vec::new();
    for ev in session.drain_pending_changes() {
        if let DocumentMutationEvent::Incremental { changes } = ev {
            for c in changes {
                out.push(LocalCharEdit {
                    start_char: c.start_char,
                    delete_len: c.end_char.saturating_sub(c.start_char),
                    insert_text: c.new_text,
                });
            }
        }
    }
    out
}

struct CoupledRopeCallbacks {
    sessions: Arc<Mutex<HashMap<String, EditorSession>>>,
}

impl CoupledRopeCallbacks {
    fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn open_buffer(&self, rel_path: &str, text: &str, read_only: bool) {
        let mut session = EditorSession::from_text(text);
        session.set_read_only(read_only);
        let _ = session.drain_pending_changes();
        self.sessions
            .lock()
            .expect("sessions lock")
            .insert(rel_path.to_string(), session);
    }

    fn apply_patches(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>, preserve: bool) {
        if let Ok(mut map) = self.sessions.lock()
            && let Some(session) = map.get_mut(rel_path)
        {
            session.apply_collab_patches(&to_rope_patches(patches), preserve);
            let _ = session.drain_pending_changes();
        }
    }

    fn text_of(&self, rel_path: &str) -> String {
        self.sessions
            .lock()
            .expect("sessions lock")
            .get(rel_path)
            .map(EditorSession::text)
            .unwrap_or_default()
    }
}

impl CollabHostCallbacks for CoupledRopeCallbacks {
    fn on_remote_deltas(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>) {
        self.apply_patches(rel_path, patches, true);
    }

    fn on_file_saved(&self, rel_path: &str, _saved_by: &str) {
        if let Ok(mut map) = self.sessions.lock()
            && let Some(session) = map.get_mut(rel_path)
        {
            session.mark_collab_saved();
        }
    }

    fn read_live_or_disk_file(
        &self,
        rel_path: &str,
        confined_abs: Option<&Path>,
    ) -> DcResult<(String, bool)> {
        if let Ok(map) = self.sessions.lock()
            && let Some(session) = map.get(rel_path)
        {
            return Ok((session.text(), session.is_dirty()));
        }
        DefaultHostCallbacks.read_live_or_disk_file(rel_path, confined_abs)
    }
}

impl CollabGuestCallbacks for CoupledRopeCallbacks {
    fn on_remote_deltas(&self, rel_path: &str, patches: Vec<CoalescedTextPatch>) {
        self.apply_patches(rel_path, patches, true);
    }

    fn on_file_saved(&self, rel_path: &str, _saved_by: &str) {
        if let Ok(mut map) = self.sessions.lock()
            && let Some(session) = map.get_mut(rel_path)
        {
            session.mark_collab_saved();
        }
    }

    fn on_role_changed(&self, role: ParticipantRole, permissions: ParticipantPermissions) {
        let ro = role == ParticipantRole::ReadOnly || !permissions.can_edit;
        if let Ok(mut map) = self.sessions.lock() {
            for session in map.values_mut() {
                session.set_read_only(ro);
            }
        }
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

fn next_u64(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state
}

fn run_n_engine_rope_fuzz(engine_count: usize, rounds: usize, seed: u64) {
    let initial = "const greeting = \"Hallo Welt\";\nlet counter = 0;\n";
    let mut sessions: Vec<EditorSession> = (0..engine_count)
        .map(|_| {
            let mut s = EditorSession::from_text(initial);
            let _ = s.drain_pending_changes();
            s
        })
        .collect();
    let mut docs: Vec<RgaDocument> = (0..engine_count)
        .map(|idx| RgaDocument::from_initial_text((idx + 1) as u64, initial))
        .collect();

    let alphabet = ["a", "Z", "42", "\n", " ", "ä", "€", "🚀", "// ok\n", "fn()"];
    let mut rng = seed;
    let mut in_flight: Vec<(usize, Vec<CrdtOp>)> = Vec::new();

    for step in 0..rounds {
        let actor = (next_u64(&mut rng) as usize) % engine_count;
        let len_chars = sessions[actor].document().len_chars();
        let op_kind = next_u64(&mut rng) % 3;

        match op_kind {
            0 => {
                let pos_idx = (next_u64(&mut rng) as usize) % (len_chars + 1);
                let pos = sessions[actor].document().char_to_pos(pos_idx);
                let token = alphabet[(next_u64(&mut rng) as usize) % alphabet.len()];
                sessions[actor].set_caret(pos);
                sessions[actor].insert_text(token);
            }
            1 if len_chars > 0 => {
                let pos_idx = 1 + ((next_u64(&mut rng) as usize) % len_chars);
                let pos = sessions[actor].document().char_to_pos(pos_idx);
                sessions[actor].set_caret(pos);
                sessions[actor].backspace();
            }
            _ if len_chars >= 2 => {
                let a = (next_u64(&mut rng) as usize) % (len_chars - 1);
                let span = 1 + ((next_u64(&mut rng) as usize) % 4.min(len_chars - a));
                let start = sessions[actor].document().char_to_pos(a);
                let end = sessions[actor].document().char_to_pos(a + span);
                let token = alphabet[(next_u64(&mut rng) as usize) % alphabet.len()];
                sessions[actor].set_selection(start, end);
                sessions[actor].insert_text(token);
            }
            _ => continue,
        }

        let local_edits = drain_session_local_edits(&mut sessions[actor]);
        let ops = docs[actor].local_apply_char_edits(&local_edits);
        assert_eq!(
            sessions[actor].text(),
            docs[actor].text(),
            "Actor {actor} Rope diverged from own CRDT at step {step}"
        );
        if !ops.is_empty() {
            in_flight.push((actor, ops));
        }

        if step % 4 == 3 {
            let n = in_flight.len();
            for i in (1..n).rev() {
                let j = (next_u64(&mut rng) as usize) % (i + 1);
                in_flight.swap(i, j);
            }
            for (origin, ops) in in_flight.drain(..) {
                for peer in 0..engine_count {
                    if peer == origin {
                        continue;
                    }
                    let deltas = docs[peer].apply_remote_batch_with_deltas(&ops);
                    let patches = coalesce_deltas(&deltas);
                    sessions[peer].apply_collab_patches(&to_rope_patches(patches), true);
                    let _ = sessions[peer].drain_pending_changes();
                    assert_eq!(
                        sessions[peer].text(),
                        docs[peer].text(),
                        "Peer {peer} Rope diverged from CRDT after remote patch at step {step}"
                    );
                }
            }
        }
    }

    in_flight.reverse();
    for (origin, ops) in in_flight {
        for peer in 0..engine_count {
            if peer == origin {
                continue;
            }
            let deltas = docs[peer].apply_remote_batch_with_deltas(&ops);
            let patches = coalesce_deltas(&deltas);
            sessions[peer].apply_collab_patches(&to_rope_patches(patches), true);
            let _ = sessions[peer].drain_pending_changes();
        }
    }

    let expected = sessions[0].text();
    for i in 0..engine_count {
        assert_eq!(
            sessions[i].text(),
            expected,
            "Engine {i}/{engine_count} Rope did not converge"
        );
        assert_eq!(
            docs[i].text(),
            expected,
            "Engine {i}/{engine_count} CRDT did not converge"
        );
    }
}

#[test]
fn two_and_three_editor_sessions_converge_under_random_concurrent_rope_edits() {
    run_n_engine_rope_fuzz(2, 160, 0x2026_0282);
    run_n_engine_rope_fuzz(3, 180, 0x2026_0283);
}

#[tokio::test]
async fn real_host_and_two_guests_converge_across_disconnect_offline_edits_and_reconnect() {
    let host_cb = Arc::new(CoupledRopeCallbacks::new());
    let initial = "line1\nline2\n";
    host_cb.open_buffer("src/app.ts", initial, false);

    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            ..Default::default()
        },
        host_cb.clone(),
    )
    .await
    .expect("start host");
    host.share_file_from_rope("src/app.ts", initial, false)
        .expect("share file");

    let g1_cb = Arc::new(CoupledRopeCallbacks::new());
    let g2_cb = Arc::new(CoupledRopeCallbacks::new());

    let (g1, req1) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Guest1",
            "fp-g1",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse g1"),
        g1_cb.clone(),
    )
    .await
    .expect("join g1");
    let (g2, req2) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Guest2",
            "fp-g2",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse g2"),
        g2_cb.clone(),
    )
    .await
    .expect("join g2");

    host.approve_guest(&req1, ParticipantRole::ReadWrite, None)
        .expect("approve g1");
    host.approve_guest(&req2, ParticipantRole::ReadWrite, None)
        .expect("approve g2");

    assert!(
        wait_until(Duration::from_secs(4), || {
            g1.participant().is_some() && g2.participant().is_some()
        })
        .await
    );

    let (t1, _) = g1.request_open_file("src/app.ts").await.expect("open g1");
    let (t2, _) = g2.request_open_file("src/app.ts").await.expect("open g2");
    g1_cb.open_buffer("src/app.ts", &t1, false);
    g2_cb.open_buffer("src/app.ts", &t2, false);

    // Concurrent online edits from Host and Guest1.
    {
        let mut m = host_cb.sessions.lock().expect("host lock");
        let s = m.get_mut("src/app.ts").expect("host buf");
        s.set_caret(EditorPosition::new(1, 1));
        s.insert_text("[H]");
        let edits = drain_session_local_edits(s);
        host.host_apply_local_edits("src/app.ts", &edits)
            .expect("host edit");
    }
    {
        let mut m = g1_cb.sessions.lock().expect("g1 lock");
        let s = m.get_mut("src/app.ts").expect("g1 buf");
        s.set_caret(EditorPosition::new(2, 1));
        s.insert_text("[G1]");
        let edits = drain_session_local_edits(s);
        g1.guest_apply_local_edits("src/app.ts", &edits)
            .expect("g1 edit");
    }

    assert!(
        wait_until(Duration::from_secs(4), || {
            let ht = host_cb.text_of("src/app.ts");
            ht.contains("[H]")
                && ht.contains("[G1]")
                && g1_cb.text_of("src/app.ts") == ht
                && g2_cb.text_of("src/app.ts") == ht
        })
        .await
    );

    // Guest2 disconnects, edits offline while Host & Guest1 keep editing, then reconnects.
    g2.drop_transport_for_reconnect();
    sleep(Duration::from_millis(60)).await;

    {
        let mut m = g2_cb.sessions.lock().expect("g2 lock");
        let s = m.get_mut("src/app.ts").expect("g2 buf");
        s.set_caret(EditorPosition::new(3, 1));
        s.insert_text("[G2_OFFLINE]");
        let edits = drain_session_local_edits(s);
        g2.guest_apply_local_edits("src/app.ts", &edits)
            .expect("g2 offline edit");
    }
    {
        let mut m = host_cb.sessions.lock().expect("host lock");
        let s = m.get_mut("src/app.ts").expect("host buf");
        s.set_caret(EditorPosition::new(1, 4));
        s.insert_text("[H_OFF]");
        let edits = drain_session_local_edits(s);
        host.host_apply_local_edits("src/app.ts", &edits)
            .expect("host online edit");
    }
    {
        let mut m = g1_cb.sessions.lock().expect("g1 lock");
        let s = m.get_mut("src/app.ts").expect("g1 buf");
        s.set_caret(EditorPosition::new(2, 5));
        s.insert_text("[G1_OFF]");
        let edits = drain_session_local_edits(s);
        g1.guest_apply_local_edits("src/app.ts", &edits)
            .expect("g1 online edit");
    }

    g2.reconnect_and_resync().await.expect("g2 reconnect");

    assert!(
        wait_until(Duration::from_secs(5), || {
            let ht = host_cb.text_of("src/app.ts");
            ht.contains("[G2_OFFLINE]")
                && ht.contains("[H_OFF]")
                && ht.contains("[G1_OFF]")
                && g1_cb.text_of("src/app.ts") == ht
                && g2_cb.text_of("src/app.ts") == ht
        })
        .await,
        "Ropes diverged after reconnect: host={:?}, g1={:?}, g2={:?}",
        host_cb.text_of("src/app.ts"),
        g1_cb.text_of("src/app.ts"),
        g2_cb.text_of("src/app.ts"),
    );

    g1.disconnect();
    g2.disconnect();
    host.shutdown();
}

#[tokio::test]
async fn local_undo_redo_reverts_only_own_edits_across_coupled_editor_sessions() {
    let host_cb = Arc::new(CoupledRopeCallbacks::new());
    let seed = "let x = 1;\n";
    host_cb.open_buffer("src/undo.ts", seed, false);

    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            ..Default::default()
        },
        host_cb.clone(),
    )
    .await
    .expect("start host");
    host.share_file_from_rope("src/undo.ts", seed, false)
        .expect("share");

    let guest_cb = Arc::new(CoupledRopeCallbacks::new());
    let (guest, req) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Guest",
            "fp-undo",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse"),
        guest_cb.clone(),
    )
    .await
    .expect("join");
    host.approve_guest(&req, ParticipantRole::ReadWrite, None)
        .expect("approve");
    assert!(wait_until(Duration::from_secs(4), || guest.participant().is_some()).await);
    let (txt, _) = guest.request_open_file("src/undo.ts").await.expect("open");
    guest_cb.open_buffer("src/undo.ts", &txt, false);

    // 1) Host inserts "// host\n" at start
    {
        let mut m = host_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/undo.ts").expect("buf");
        s.set_caret(EditorPosition::new(1, 1));
        s.insert_text("// host\n");
        let edits = drain_session_local_edits(s);
        host.host_apply_local_edits("src/undo.ts", &edits)
            .expect("host edit 1");
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            guest_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\n"
        })
        .await
    );

    // 2) Guest inserts "const y = 2;" at end
    {
        let mut m = guest_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/undo.ts").expect("buf");
        s.set_caret(EditorPosition::new(3, 1));
        s.insert_text("const y = 2;");
        let edits = drain_session_local_edits(s);
        guest
            .guest_apply_local_edits("src/undo.ts", &edits)
            .expect("guest edit 1");
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\nconst y = 2;"
        })
        .await
    );

    // 3) Host inserts " // tail" on line 2
    {
        let mut m = host_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/undo.ts").expect("buf");
        s.set_caret(EditorPosition::new(2, 11));
        s.insert_text(" // tail");
        let edits = drain_session_local_edits(s);
        host.host_apply_local_edits("src/undo.ts", &edits)
            .expect("host edit 2");
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            guest_cb.text_of("src/undo.ts") == "// host\nlet x = 1; // tail\nconst y = 2;"
        })
        .await
    );

    // 4) Host presses local UNDO -> ONLY " // tail" reverts; Guest's edit stays intact!
    let host_undo1 = host.host_local_undo("src/undo.ts").expect("host undo 1");
    host_cb.apply_patches("src/undo.ts", host_undo1, false);
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\nconst y = 2;"
                && guest_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\nconst y = 2;"
        })
        .await
    );

    // 5) Guest presses local UNDO -> ONLY "const y = 2;" reverts; Host's first edit stays intact!
    let guest_undo1 = guest.guest_local_undo("src/undo.ts").expect("guest undo 1");
    guest_cb.apply_patches("src/undo.ts", guest_undo1, false);
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\n"
                && guest_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\n"
        })
        .await
    );

    // 6) Host presses UNDO twice -> reverts "// host\n", then MUST NOT delete initial seed!
    let host_undo2 = host.host_local_undo("src/undo.ts").expect("host undo 2");
    host_cb.apply_patches("src/undo.ts", host_undo2, false);
    let host_undo3 = host.host_local_undo("src/undo.ts").expect("host undo 3");
    assert!(host_undo3.is_empty(), "Initial seed must never be undoable");
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/undo.ts") == seed && guest_cb.text_of("src/undo.ts") == seed
        })
        .await
    );

    // 7) Both press REDO -> exact own edits return and converge.
    let host_redo = host.host_local_redo("src/undo.ts").expect("host redo");
    host_cb.apply_patches("src/undo.ts", host_redo, false);
    let guest_redo = guest.guest_local_redo("src/undo.ts").expect("guest redo");
    guest_cb.apply_patches("src/undo.ts", guest_redo, false);
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\nconst y = 2;"
                && guest_cb.text_of("src/undo.ts") == "// host\nlet x = 1;\nconst y = 2;"
        })
        .await
    );

    guest.disconnect();
    host.shutdown();
}

/// Regression test [H-4]:
/// Guest edits -> Disconnect -> Invite TTL expires (past 15 min) -> `reconnect_and_resync` ->
/// Guest retains exact `site_id`, types NEW edits AFTER reconnect AND executes local Undo/Redo ->
/// Host accepts everything and both replicas converge identically!
#[tokio::test]
async fn reconnect_after_expired_invite_ttl_preserves_site_id_for_post_reconnect_edits_and_undo() {
    let seed = "export const version = 1;\n";
    let host_cb = Arc::new(CoupledRopeCallbacks::new());
    host_cb.open_buffer("src/reconnect.ts", seed, false);
    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            ..Default::default()
        },
        Arc::clone(&host_cb) as Arc<dyn CollabHostCallbacks>,
    )
    .await
    .expect("start host");
    host.share_file_from_rope("src/reconnect.ts", seed, false)
        .expect("share");

    let guest_cb = Arc::new(CoupledRopeCallbacks::new());
    guest_cb.open_buffer("src/reconnect.ts", seed, false);
    let (guest, req_id) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Alice",
            "fp-alice-h4",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse invite"),
        Arc::clone(&guest_cb) as Arc<dyn CollabGuestCallbacks>,
    )
    .await
    .expect("connect guest");
    host.approve_guest(&req_id, ParticipantRole::ReadWrite, None)
        .expect("approve");
    assert!(wait_until(Duration::from_secs(4), || guest.participant().is_some()).await);
    let initial_site_id = guest.participant().expect("participant").site_id;

    // 1) Guest makes an edit before disconnect.
    {
        let mut m = guest_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/reconnect.ts").expect("buf");
        s.set_caret(EditorPosition::new(1, 1));
        s.insert_text("BEFORE_");
        let edits = drain_session_local_edits(s);
        guest
            .guest_apply_local_edits("src/reconnect.ts", &edits)
            .expect("before edit");
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/reconnect.ts").starts_with("BEFORE_")
        })
        .await
    );

    // 2) Simulate disconnect AND expire the 15-minute invite TTL on the host!
    guest.drop_transport_for_reconnect();
    host.expire_invite_for_test().expect("expire invite ttl");
    assert!(
        wait_until(Duration::from_secs(3), || {
            host.snapshot().expect("snap").participants.len() == 1
        })
        .await
    );

    // 3) Offline edit on guest while disconnected.
    {
        let mut m = guest_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/reconnect.ts").expect("buf");
        s.set_caret(EditorPosition::new(1, 8));
        s.insert_text("OFFLINE_");
        let edits = drain_session_local_edits(s);
        guest
            .guest_apply_local_edits("src/reconnect.ts", &edits)
            .expect("offline edit");
    }

    // 4) Reconnect MUST succeed despite expired invite TTL and preserve exact `site_id`!
    guest
        .reconnect_and_resync()
        .await
        .expect("reconnect must succeed after expired invite TTL");
    let resumed_site_id = guest.participant().expect("resumed participant").site_id;
    assert_eq!(
        resumed_site_id, initial_site_id,
        "Guest site_id must remain stable across reconnect"
    );

    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/reconnect.ts").contains("OFFLINE_")
        })
        .await
    );

    // 5) Guest types FURTHER edits AFTER reconnect -> host MUST accept (no site_id mismatch)!
    {
        let mut m = guest_cb.sessions.lock().expect("lock");
        let s = m.get_mut("src/reconnect.ts").expect("buf");
        s.set_caret(EditorPosition::new(1, 1));
        s.insert_text("AFTER_");
        let edits = drain_session_local_edits(s);
        guest
            .guest_apply_local_edits("src/reconnect.ts", &edits)
            .expect("post-reconnect edit");
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            host_cb.text_of("src/reconnect.ts").contains("AFTER_")
                && host_cb.text_of("src/reconnect.ts") == guest_cb.text_of("src/reconnect.ts")
        })
        .await,
        "Host text was: {:?}",
        host_cb.text_of("src/reconnect.ts")
    );

    // 6) Guest performs local UNDO + REDO AFTER reconnect -> ONLY "AFTER_" toggles & converges!
    let undo_patches = guest
        .guest_local_undo("src/reconnect.ts")
        .expect("post-reconnect undo");
    guest_cb.apply_patches("src/reconnect.ts", undo_patches, false);
    assert!(
        wait_until(Duration::from_secs(3), || {
            let h = host_cb.text_of("src/reconnect.ts");
            let g = guest_cb.text_of("src/reconnect.ts");
            !h.contains("AFTER_") && h.contains("BEFORE_") && h.contains("OFFLINE_") && h == g
        })
        .await
    );

    let redo_patches = guest
        .guest_local_redo("src/reconnect.ts")
        .expect("post-reconnect redo");
    guest_cb.apply_patches("src/reconnect.ts", redo_patches, false);
    assert!(
        wait_until(Duration::from_secs(3), || {
            let h = host_cb.text_of("src/reconnect.ts");
            let g = guest_cb.text_of("src/reconnect.ts");
            h.contains("AFTER_") && h == g
        })
        .await
    );

    guest.disconnect();
    host.shutdown();
}

/// Regression test [H-5]:
/// (a) Guest opens a file not open on Host and makes unsaved edits -> Host reopens the file from
///     disk via `share_or_get_existing_text` -> CRDT history & unsaved guest edits are 100% preserved!
/// (b) `host_replace_full_text` (`FullReset` / `replace_all_text` / reload) emits genuine CRDT
///     delete+insert ops under `host.site_id` so Host and Guest converge without `site=0` collisions.
#[tokio::test]
async fn host_reopen_preserves_unsaved_guest_edits_and_full_reset_converges_cleanly() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    let disk_seed = "const orig = 1;\n";
    std::fs::write(dir.path().join("src/reopen.ts"), disk_seed).expect("write");

    let host_cb = Arc::new(CoupledRopeCallbacks::new());
    let host = CollabEncryptedHost::start(
        CollabHostStartConfig {
            host_name: "Host".to_string(),
            mode: CollabConnectionMode::Localhost,
            workspace_root: Some(dir.path().to_path_buf()),
            ..Default::default()
        },
        Arc::clone(&host_cb) as Arc<dyn CollabHostCallbacks>,
    )
    .await
    .expect("start host");

    let guest_cb = Arc::new(CoupledRopeCallbacks::new());
    guest_cb.open_buffer("src/reopen.ts", disk_seed, false);
    let (guest, req_id) = CollabEncryptedClient::connect_and_request_join(
        CollabGuestJoinConfig::from_invite_link(
            host.invite_link(),
            "Bob",
            "fp-bob-h5",
            ParticipantRole::ReadWrite,
            None,
            None,
        )
        .expect("parse invite"),
        Arc::clone(&guest_cb) as Arc<dyn CollabGuestCallbacks>,
    )
    .await
    .expect("connect guest");
    host.approve_guest(&req_id, ParticipantRole::ReadWrite, None)
        .expect("approve");
    assert!(wait_until(Duration::from_secs(4), || guest.participant().is_some()).await);

    // (a) Guest opens closed file from Host disk & makes unsaved edit.
    let (opened_text, _) = guest
        .request_open_file("src/reopen.ts")
        .await
        .expect("guest open");
    assert_eq!(opened_text, disk_seed);
    guest
        .guest_apply_local_edits(
            "src/reopen.ts",
            &[LocalCharEdit {
                start_char: 0,
                delete_len: 0,
                insert_text: "// UNSAVED_GUEST_EDIT\n".to_string(),
            }],
        )
        .expect("guest edit");
    assert!(
        wait_until(Duration::from_secs(3), || {
            host.document_text("src/reopen.ts")
                .is_ok_and(|t| t.contains("UNSAVED_GUEST_EDIT"))
        })
        .await
    );

    // Host now opens `src/reopen.ts` passing stale disk content -> MUST NOT clobber guest edit!
    let (norm, existing_live) = host
        .share_or_get_existing_text("src/reopen.ts", disk_seed, false)
        .expect("share_or_get_existing_text");
    assert_eq!(norm, "src/reopen.ts");
    let (live_text, live_dirty) = existing_live.expect("must return live CRDT state");
    assert!(live_dirty);
    assert!(live_text.contains("// UNSAVED_GUEST_EDIT\n"));
    assert_eq!(
        host.document_text("src/reopen.ts").expect("host doc"),
        "// UNSAVED_GUEST_EDIT\nconst orig = 1;\n"
    );
    assert_eq!(
        guest.document_text("src/reopen.ts").as_deref(),
        Some("// UNSAVED_GUEST_EDIT\nconst orig = 1;\n")
    );

    // (b) Host runs `FullReset` / `host_replace_full_text` -> converges cleanly on both sides!
    let reloaded = "export const reloadedFromDisk = true;\n";
    let reset_ops = host
        .host_replace_full_text("src/reopen.ts", reloaded, false)
        .expect("host replace full text");
    assert!(!reset_ops.is_empty());
    assert!(
        wait_until(Duration::from_secs(3), || {
            guest.document_text("src/reopen.ts").as_deref() == Some(reloaded)
        })
        .await,
        "Guest text after FullReset was: {:?}",
        guest.document_text("src/reopen.ts")
    );

    // Subsequent edit by Guest AFTER FullReset still converges cleanly!
    guest
        .guest_apply_local_edits(
            "src/reopen.ts",
            &[LocalCharEdit {
                start_char: 0,
                delete_len: 0,
                insert_text: "// POST_RESET\n".to_string(),
            }],
        )
        .expect("post reset guest edit");
    assert!(
        wait_until(Duration::from_secs(3), || {
            host.document_text("src/reopen.ts").as_deref()
                == Ok("// POST_RESET\nexport const reloadedFromDisk = true;\n")
        })
        .await
    );

    guest.disconnect();
    host.shutdown();
}
