use super::derived::EditorDerivedHub;
use super::lifecycle::open_standalone_session_with_editorconfig;
use dc_editor_core::EditorDerivedEvent;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[tokio::test]
async fn standalone_derived_hub_20x_resubscribe_and_unsubscribe_leaves_zero_leaked_tasks() {
    let hub = EditorDerivedHub::default();
    let mut last_sub = 0_u64;
    for i in 0..20_usize {
        let buf_id = format!("buf-{i}");
        last_sub = hub.spawn_relay("primary", &buf_id, |_| true);
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(hub.active_relay_count(), 1);

    assert!(hub.unsubscribe_pane("primary", Some(last_sub)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(hub.active_relay_count(), 0);
}

#[tokio::test]
async fn standalone_derived_hub_stale_unsubscribe_from_tab_a_does_not_cancel_tab_b() {
    let hub = EditorDerivedHub::default();
    let received_b = Arc::new(AtomicUsize::new(0));
    let recv_b_clone = Arc::clone(&received_b);

    let sub_a = hub.spawn_relay("primary", "buf-a", |_| true);
    let sub_b = hub.spawn_relay("primary", "buf-b", move |_| {
        recv_b_clone.fetch_add(1, Ordering::AcqRel);
        true
    });
    assert_ne!(sub_a, sub_b);
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(hub.active_relay_count(), 1);

    assert!(!hub.unsubscribe_pane("primary", Some(sub_a)));
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(hub.active_relay_count(), 1);

    hub.send(
        "buf-b",
        EditorDerivedEvent::MinimapUpdated {
            buffer_id: "buf-b".to_owned(),
            document_revision: 1,
            lines: vec!["line 1".to_owned()],
        },
    );
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(received_b.load(Ordering::Acquire), 1);

    assert!(hub.unsubscribe_pane("primary", Some(sub_b)));
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(hub.active_relay_count(), 0);
}

#[test]
fn standalone_editor_open_file_respects_detect_editor_config_flag() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(".editorconfig"),
        "root = true\n\n[*.txt]\nindent_style = tab\ntab_width = 8\n",
    )
    .expect("write .editorconfig");
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "\thello\n").expect("write notes.txt");

    let enabled = open_standalone_session_with_editorconfig(&file, None, true).expect("open");
    assert_eq!(enabled.tab_size(), 8);
    assert!(enabled.indent_style().use_tabs);

    let disabled =
        open_standalone_session_with_editorconfig(&file, None, false).expect("open disabled");
    assert_ne!(disabled.tab_size(), 8);
    assert!(!disabled.indent_style().use_tabs);
}
