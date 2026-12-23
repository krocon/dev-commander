use super::lifecycle::open_session_with_editorconfig;
use super::{
    EditorDerivedHub, EditorEditRequest, EditorSelectionRequest, FrameWindowArgs, frame_for_window,
};
use dc_editor_core::{
    EditorDerivedEvent, EditorPosition, EditorSession, LanguageId, MoveDirection, MoveGranularity,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[test]
fn deserializes_camel_case_edit_and_selection_requests() {
    let paste: EditorEditRequest =
        serde_json::from_str(r#"{"kind":"pasteText","text":"hello","wholeLine":true}"#)
            .expect("deserialize pasteText");
    assert!(matches!(
        paste,
        EditorEditRequest::PasteText {
            ref text,
            whole_line: true
        } if text == "hello"
    ));

    let mv: EditorEditRequest = serde_json::from_str(
        r#"{"kind":"moveSelectedText","target":{"line":2,"column":3},"copyOnly":true}"#,
    )
    .expect("deserialize moveSelectedText");
    assert!(matches!(
        mv,
        EditorEditRequest::MoveSelectedText {
            copy_only: true,
            ..
        }
    ));

    let nav: EditorSelectionRequest = serde_json::from_str(
        r#"{"kind":"moveCarets","direction":"right","granularity":"word","extend":true}"#,
    )
    .expect("deserialize moveCarets");
    assert!(matches!(
        nav,
        EditorSelectionRequest::MoveCarets {
            direction: MoveDirection::Right,
            granularity: MoveGranularity::Word,
            extend: true
        }
    ));
}

#[test]
fn frame_for_window_respects_primary_and_secondary_views_and_folds() {
    let text = "fn main() {\n    let a = 1;\n    let b = 2;\n}\nfn tail() {}\n";
    let mut session = EditorSession::from_text(text);
    session.set_language(LanguageId::Rust);

    let sec_window = FrameWindowArgs {
        first_line: Some(1),
        visible_rows: Some(4),
        first_col: Some(0),
        visible_cols: Some(120),
        view_id: Some("secondary".to_string()),
    };
    session.with_view(Some("secondary"), |v| {
        v.set_caret(EditorPosition::new(5, 4));
    });
    let primary_frame = frame_for_window(&mut session, None);
    let secondary_frame = frame_for_window(&mut session, Some(&sec_window));
    assert_eq!(primary_frame.caret, EditorPosition::new(1, 1));
    assert_eq!(secondary_frame.caret, EditorPosition::new(5, 4));

    assert!(session.toggle_fold(1));
    let folded_frame = frame_for_window(
        &mut session,
        Some(&FrameWindowArgs {
            first_line: Some(1),
            visible_rows: Some(3),
            first_col: Some(0),
            visible_cols: Some(120),
            view_id: None,
        }),
    );
    assert_eq!(folded_frame.folded_line_starts, vec![1]);
    assert!(folded_frame.lines.iter().any(|l| l.line_number == 5));
}

#[tokio::test]
async fn derived_hub_20x_resubscribe_and_unsubscribe_leaves_zero_leaked_tasks() {
    let hub = EditorDerivedHub::default();
    let mut last_sub = 0_u64;
    for i in 0..20_usize {
        let buf_id = format!("buf-{i}");
        last_sub = hub.spawn_relay("primary", &buf_id, |_| true);
        tokio::task::yield_now().await;
    }
    // Only the latest subscription on "primary" may remain alive after 20 rapid tab switches.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        hub.active_relay_count(),
        1,
        "replacing subscription on same pane must immediately cancel all 19 prior relay tasks"
    );

    assert!(hub.unsubscribe_pane("primary", Some(last_sub)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        hub.active_relay_count(),
        0,
        "explicit unsubscribe must leave exactly 0 active relay tasks"
    );
}

#[tokio::test]
async fn derived_hub_stale_unsubscribe_from_tab_a_does_not_cancel_tab_b() {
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

    // Delayed unsubscribe from Tab A must NOT cancel Tab B's live relay!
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

    // Matching unsubscribe for Tab B cleanly tears down the relay.
    assert!(hub.unsubscribe_pane("primary", Some(sub_b)));
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(hub.active_relay_count(), 0);
}

#[test]
fn ide_editor_open_file_respects_detect_editor_config_flag() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(".editorconfig"),
        "root = true\n\n[*.txt]\nindent_style = tab\ntab_width = 8\n",
    )
    .expect("write .editorconfig");
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "\thello\n").expect("write notes.txt");

    let enabled = open_session_with_editorconfig(&file, None, Some(dir.path()), true)
        .expect("open with editorconfig");
    assert_eq!(enabled.tab_size(), 8);
    assert!(enabled.indent_style().use_tabs);

    let disabled = open_session_with_editorconfig(&file, None, Some(dir.path()), false)
        .expect("open without editorconfig");
    assert_ne!(disabled.tab_size(), 8);
    assert!(!disabled.indent_style().use_tabs);
}
