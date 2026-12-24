//! Relay between the live color editor and the main window.

use dc_core::DcErrorCode;
use dc_core::theme_studio::hub::{ANSWER_TIME, Hub, Side, Sink};
use dc_core::theme_studio::messages::{StudioHostMsg, StudioMsg, StudioPickMode, StudioRelayEvent};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Heard {
    events: Mutex<Vec<StudioRelayEvent>>,
    dead: bool,
}

impl Heard {
    fn take(&self) -> Vec<StudioRelayEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

impl Sink for Heard {
    fn send(&self, event: &StudioRelayEvent) -> bool {
        self.events.lock().unwrap().push(event.clone());
        !self.dead
    }
}

fn connected() -> (Hub, Arc<Heard>, Arc<Heard>) {
    let (hub, main, studio) = (
        Hub::default(),
        Arc::<Heard>::default(),
        Arc::<Heard>::default(),
    );
    hub.subscribe(Side::Main, main.clone());
    hub.subscribe(Side::Studio, studio.clone());
    main.take();
    studio.take();
    (hub, main, studio)
}

fn patch(dirty: bool) -> StudioMsg {
    StudioMsg::Patch {
        tokens: BTreeMap::from([("--dc-bg".to_string(), "#fff".to_string())]),
        dirty,
    }
}

fn pick(delay_ms: u32) -> StudioMsg {
    StudioMsg::Pick {
        mode: StudioPickMode::Token,
        delay_ms,
    }
}

fn language(l: &str) -> StudioHostMsg {
    StudioHostMsg::Language { language: l.into() }
}

#[test]
fn peer_ready_goes_to_the_other_side() {
    for (first, second) in [(Side::Main, Side::Studio), (Side::Studio, Side::Main)] {
        let (hub, a, b) = (
            Hub::default(),
            Arc::<Heard>::default(),
            Arc::<Heard>::default(),
        );
        assert!(!hub.subscribe(first, a.clone()));
        assert!(a.take().is_empty());
        assert!(hub.subscribe(second, b.clone()));
        assert_eq!(a.take(), [StudioRelayEvent::PeerReady {}]);
        assert!(b.take().is_empty());
    }
}

#[test]
fn forwards_in_order() {
    let (hub, main, studio) = connected();
    hub.from_studio(patch(true)).unwrap();
    hub.from_studio(pick(5)).unwrap();
    hub.from_host(language("de")).unwrap();
    assert_eq!(
        main.take(),
        [
            StudioRelayEvent::Studio { msg: patch(true) },
            StudioRelayEvent::Studio { msg: pick(5) }
        ]
    );
    assert_eq!(
        studio.take(),
        [StudioRelayEvent::Host {
            msg: language("de")
        }]
    );
}

#[test]
fn drops_messages_without_a_peer() {
    let hub = Hub::default();
    hub.from_studio(patch(true)).unwrap();
    hub.from_host(language("de")).unwrap();
    // nothing is queued for whoever comes later
    let main = Arc::<Heard>::default();
    hub.subscribe(Side::Main, main.clone());
    assert!(main.take().is_empty());
}

#[test]
fn rejects_invalid_messages() {
    let (hub, main, studio) = connected();
    let e = hub.from_studio(pick(10_001)).unwrap_err();
    assert_eq!(e.code, DcErrorCode::InvalidInput);
    let e = hub.from_host(language("xx")).unwrap_err();
    assert_eq!(e.code, DcErrorCode::InvalidInput);
    assert!(main.take().is_empty() && studio.take().is_empty());
}

#[test]
fn tracks_dirty_from_draft_and_patch() {
    let (hub, ..) = connected();
    assert!(!hub.must_ask(Instant::now()));
    hub.from_studio(patch(true)).unwrap();
    assert!(hub.must_ask(Instant::now()));
    hub.from_studio(StudioMsg::Draft {
        name: "n".into(),
        tokens: BTreeMap::new(),
        dirty: false,
    })
    .unwrap();
    assert!(!hub.must_ask(Instant::now()));
    hub.from_studio(patch(true)).unwrap();
    hub.from_studio(StudioMsg::End {}).unwrap();
    assert!(
        !hub.must_ask(Instant::now()),
        "a finished session has nothing to lose"
    );
}

#[test]
fn every_attempt_is_held_back_until_the_user_has_answered() {
    let (hub, main, studio) = connected();
    hub.from_studio(patch(true)).unwrap();
    main.take();
    let start = Instant::now();
    assert!(hub.must_ask(start));
    assert!(hub.request_close(false, start));
    assert_eq!(
        studio.take(),
        [StudioRelayEvent::CloseRequested { quit: false }]
    );
    // a double click is faster than the page
    assert!(hub.must_ask(start + Duration::from_millis(200)));
    assert!(hub.request_close(false, start + Duration::from_millis(200)));
    hub.from_studio(StudioMsg::Asked {}).unwrap();
    assert!(main.take().is_empty(), "for the hub only");
    // the question may stay open as long as the user likes, also when a save failed
    let later = start + ANSWER_TIME * 100;
    assert!(hub.must_ask(later));
    assert!(hub.request_close(true, later));
    assert!(hub.must_ask(later + Duration::from_secs(1)));
}

#[test]
fn a_page_that_does_not_react_is_passed_over() {
    let (hub, ..) = connected();
    hub.from_studio(patch(true)).unwrap();
    let start = Instant::now();
    assert!(hub.request_close(true, start));
    // further attempts do not start the time again
    assert!(hub.request_close(true, start + ANSWER_TIME / 2));
    assert!(hub.must_ask(start + ANSWER_TIME / 2));
    assert!(!hub.must_ask(start + ANSWER_TIME));
    assert!(hub.has_changes());
}

#[test]
fn keep_open_reopens_the_question() {
    let (hub, main, _) = connected();
    hub.from_studio(patch(true)).unwrap();
    main.take();
    assert!(hub.request_close(true, Instant::now()));
    hub.from_studio(StudioMsg::KeepOpen {}).unwrap();
    assert!(main.take().is_empty(), "for the hub only");
    assert!(hub.must_ask(Instant::now()));
    assert!(!hub.take_quit(), "the quit is off");
}

#[test]
fn a_draft_without_changes_ends_the_question() {
    // undone or saved while the question was open: it is settled, for the quit, too
    let (hub, ..) = connected();
    hub.from_studio(patch(true)).unwrap();
    assert!(hub.request_close(true, Instant::now()));
    hub.from_studio(patch(false)).unwrap();
    hub.from_studio(patch(true)).unwrap();
    assert!(
        hub.must_ask(Instant::now()),
        "the next edits are asked about again"
    );
    assert!(!hub.take_quit());
    // ... but "end" (discard, or saved and closing) goes on with the quit
    assert!(hub.request_close(true, Instant::now()));
    hub.from_studio(StudioMsg::End {}).unwrap();
    assert!(hub.take_quit());
}

#[test]
fn quit_is_remembered_once() {
    let (hub, ..) = connected();
    hub.from_studio(patch(true)).unwrap();
    assert!(!hub.take_quit());
    assert!(hub.request_close(true, Instant::now()));
    assert!(hub.take_quit());
    assert!(!hub.take_quit());
}

#[test]
fn failed_send_does_not_hold_back() {
    let hub = Hub::default();
    assert!(
        !hub.request_close(true, Instant::now()),
        "nobody there to ask"
    );
    hub.subscribe(
        Side::Studio,
        Arc::new(Heard {
            dead: true,
            ..Heard::default()
        }),
    );
    hub.from_studio(patch(true)).unwrap();
    assert!(!hub.request_close(true, Instant::now()));
    assert!(!hub.take_quit());
}

#[test]
fn studio_closed_tells_main() {
    let (hub, main, _) = connected();
    hub.from_studio(patch(true)).unwrap();
    hub.studio_focus(true);
    main.take();
    hub.studio_closed();
    assert_eq!(main.take(), [StudioRelayEvent::PeerClosed {}]);
    assert!(!hub.must_ask(Instant::now()) && !hub.studio_focused());
    let again = Arc::<Heard>::default();
    assert!(!hub.subscribe(Side::Main, again.clone()));
    assert!(again.take().is_empty());
}

#[test]
fn a_quit_survives_the_closing_studio() {
    // the studio closes itself after "discard": its window is gone before the
    // command asks whether a quit was waiting
    let (hub, ..) = connected();
    hub.from_studio(patch(true)).unwrap();
    assert!(hub.request_close(true, Instant::now()));
    hub.studio_closed();
    assert!(hub.take_quit());
}

#[test]
fn resubscribing_main_gets_peer_ready_at_the_studio() {
    let (hub, _, studio) = connected();
    hub.from_studio(patch(true)).unwrap();
    let reloaded = Arc::<Heard>::default();
    assert!(hub.subscribe(Side::Main, reloaded));
    assert_eq!(studio.take(), [StudioRelayEvent::PeerReady {}]);
    assert!(
        hub.must_ask(Instant::now()),
        "the draft in the studio is still unsaved"
    );
}

#[test]
fn a_reloaded_studio_starts_clean() {
    let (hub, ..) = connected();
    hub.from_studio(patch(true)).unwrap();
    hub.request_close(true, Instant::now());
    hub.subscribe(Side::Studio, Arc::<Heard>::default());
    assert!(!hub.must_ask(Instant::now()));
    assert!(!hub.take_quit());
    hub.from_studio(patch(true)).unwrap();
    assert!(hub.must_ask(Instant::now()));
}

#[test]
fn focus_is_remembered_and_forwarded() {
    let (hub, main, studio) = connected();
    hub.studio_focus(true);
    assert!(hub.studio_focused());
    assert_eq!(
        main.take(),
        [StudioRelayEvent::StudioFocus { focused: true }]
    );
    hub.studio_focus(true);
    assert!(main.take().is_empty(), "only changes");
    hub.studio_focus(false);
    assert!(!hub.studio_focused());
    assert_eq!(
        main.take(),
        [StudioRelayEvent::StudioFocus { focused: false }]
    );
    assert!(studio.take().is_empty());
    let lonely = Hub::default();
    lonely.studio_focus(true);
    assert!(lonely.studio_focused());
    // whoever subscribes later must know: the studio got the focus before the host was ready
    let late = Arc::<Heard>::default();
    lonely.subscribe(Side::Main, late.clone());
    assert_eq!(
        late.take(),
        [StudioRelayEvent::StudioFocus { focused: true }]
    );
}
