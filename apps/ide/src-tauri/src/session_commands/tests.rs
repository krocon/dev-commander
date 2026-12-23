use super::SessionHubRuntime;
use dc_ai::{AgentSessionGlobalSettings, MultiSessionStore};
use std::sync::Arc;
use tempfile::TempDir;

#[tokio::test]
async fn atomic_slot_reservation_blocks_concurrent_overflow_and_releases_on_drop() {
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");
    let store = MultiSessionStore::new(cfg.path());
    store
        .save_settings(&AgentSessionGlobalSettings {
            max_concurrent_sessions: 1,
            ..AgentSessionGlobalSettings::default()
        })
        .expect("save settings");

    let hub = Arc::new(SessionHubRuntime::new());
    // Fire two concurrent slot reservations against max_concurrent_sessions = 1.
    let (r1, r2) = tokio::join!(
        hub.reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1),
        hub.reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1),
    );
    let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
    assert_eq!(
        ok_count, 1,
        "exactly one caller may acquire the single slot"
    );
    assert_eq!(hub.active_ids().len(), 1);

    // Drop the acquired guard -> slot is immediately released for the next caller.
    drop(r1);
    drop(r2);
    assert!(hub.active_ids().is_empty());

    let r3 = hub
        .reserve_run_slots(store.clone(), ws.path().to_path_buf(), None, 1)
        .await
        .expect("slot must be reusable after RAII drop");
    assert_eq!(r3.len(), 1);
}
