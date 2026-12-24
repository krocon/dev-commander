//! Closing windows and quitting the app without losing anything (design 042 E13).
//!
//! `Cmd+Q` is an own menu entry (`app.quit`) because the predefined one ends the process
//! without asking. First the live color editor asks about its colors, then every window about
//! its files - each window for itself: only its own frontend knows whether it holds changes.

use crate::commands::BackendState;
use crate::theme_studio_commands::{self, STUDIO_WINDOW_LABEL};
use crate::webview_windows::MAIN_WINDOW_LABEL;
use dc_core::theme_studio::hub::ANSWER_TIME;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use tauri::{AppHandle, CloseRequestApi, Emitter, Manager, Runtime};

pub const QUIT_ACTION: &str = "app.quit";
const CLOSE_REQUESTED_EVENT: &str = "dc://close-requested";

#[derive(Default)]
struct Quit {
    /// The user wants to end the app, not to close one window.
    whole_app: bool,
    /// Windows that agreed to be closed by this quit.
    confirmed: BTreeSet<String>,
    /// Windows whose page has not said yet that it heard the question, and since when.
    unheard: BTreeMap<String, Instant>,
}

impl Quit {
    fn start(&mut self) {
        self.whole_app = true;
        self.confirmed.clear();
    }

    /// A page that is gone or never came up cannot hold back a quit for good: after
    /// [`ANSWER_TIME`] without a sign of it, it counts as answered.
    fn settled(&self, now: Instant) -> BTreeSet<String> {
        let silent = self
            .unheard
            .iter()
            .filter(|(_, since)| now.saturating_duration_since(**since) >= ANSWER_TIME)
            .map(|(label, _)| label);
        self.confirmed.iter().chain(silent).cloned().collect()
    }
}

#[derive(Default)]
pub struct QuitState(Mutex<Quit>);

impl QuitState {
    fn lock(&self) -> MutexGuard<'_, Quit> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum QuitStep {
    AskFiles(String),
    Exit,
}

/// `windows`: every window but the color editor, and whether it may hold unsaved files.
fn next_step(windows: &[(String, bool)], confirmed: &BTreeSet<String>) -> QuitStep {
    windows
        .iter()
        .find(|(label, unsaved)| *unsaved && !confirmed.contains(label))
        .map_or(QuitStep::Exit, |(label, _)| {
            QuitStep::AskFiles(label.clone())
        })
}

/// The menu entry: asks everybody who holds changes, then ends the app.
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    app.state::<QuitState>().lock().start();
    go_on(app);
}

fn go_on<R: Runtime>(app: &AppHandle<R>) {
    if theme_studio_commands::ask_before_quit(app) {
        return;
    }
    let backend = app.state::<BackendState>();
    let mut windows: Vec<(String, bool)> = app
        .webview_windows()
        .into_keys()
        .filter(|label| label != STUDIO_WINDOW_LABEL)
        .map(|label| {
            let unsaved = backend.window_may_have_unsaved_changes(&label);
            (label, unsaved)
        })
        .collect();
    windows.sort();
    let settled = app.state::<QuitState>().lock().settled(Instant::now());
    match next_step(&windows, &settled) {
        QuitStep::AskFiles(label) => ask_window(app, &label),
        QuitStep::Exit => {
            theme_studio_commands::remember_place(app);
            app.exit(0);
        }
    }
}

fn ask_window<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    app.state::<QuitState>()
        .lock()
        .unheard
        .entry(label.to_string())
        .or_insert_with(Instant::now);
    let _ = app.emit_to(label, CLOSE_REQUESTED_EVENT, ());
}

/// The page of this window lives and takes care of the question.
pub fn close_request_heard<R: Runtime>(app: &AppHandle<R>, label: &str) {
    app.state::<QuitState>().lock().unheard.remove(label);
}

/// The color editor has its answer and is gone: go on with what it held back.
pub fn go_on_after_studio<R: Runtime>(app: &AppHandle<R>) {
    let whole_app = app.state::<QuitState>().lock().whole_app;
    if whole_app {
        go_on(app);
    } else if let Some(main) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = main.close();
    }
}

/// A window (not the color editor) shall close: may it, or does somebody ask first?
pub fn on_close_requested<R: Runtime>(app: &AppHandle<R>, label: &str, api: &CloseRequestApi) {
    app.state::<QuitState>().lock().whole_app = false;
    let backend = app.state::<BackendState>();
    if backend.allow_close.load(Ordering::SeqCst) {
        return;
    }
    if label == MAIN_WINDOW_LABEL && theme_studio_commands::ask_before_quit(app) {
        api.prevent_close();
    } else if backend.window_may_have_unsaved_changes(label) {
        api.prevent_close();
        let _ = app.emit_to(label, CLOSE_REQUESTED_EVENT, ());
    }
}

/// The user has decided about the files of this window: it closes, or the quit goes on.
pub fn confirm_close<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let whole_app = {
        let state = app.state::<QuitState>();
        let mut quit = state.lock();
        if quit.whole_app {
            quit.confirmed.insert(label.to_string());
        }
        quit.whole_app
    };
    if whole_app {
        go_on(app);
    } else if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_each_window_then_ends() {
        let windows = |editor: bool, main: bool| {
            vec![
                ("editor-tab-1".to_string(), editor),
                (MAIN_WINDOW_LABEL.to_string(), main),
            ]
        };
        let confirmed = |labels: &[&str]| labels.iter().map(|l| l.to_string()).collect();
        let files = |label: &str| QuitStep::AskFiles(label.to_string());
        for (windows, answered, expected) in [
            (windows(true, true), confirmed(&[]), files("editor-tab-1")),
            (
                windows(true, true),
                confirmed(&["editor-tab-1"]),
                files("main"),
            ),
            (
                windows(true, true),
                confirmed(&["editor-tab-1", "main"]),
                QuitStep::Exit,
            ),
            (windows(false, true), confirmed(&[]), files("main")),
            // the answer of one window says nothing about another
            (
                windows(true, false),
                confirmed(&["main"]),
                files("editor-tab-1"),
            ),
            (windows(false, false), confirmed(&[]), QuitStep::Exit),
            (vec![], confirmed(&[]), QuitStep::Exit),
        ] {
            assert_eq!(next_step(&windows, &answered), expected);
        }
    }

    #[test]
    fn a_window_that_never_reacts_does_not_hold_back_the_quit_for_good() {
        let asked = Instant::now();
        let mut quit = Quit::default();
        quit.start();
        quit.unheard.insert("editor-tab-1".to_string(), asked);
        assert!(quit.settled(asked + ANSWER_TIME / 2).is_empty());
        quit.start(); // the next attempt does not start the time again
        let late = asked + ANSWER_TIME;
        assert!(quit.settled(late).contains("editor-tab-1"));
        // it heard the question after all: it is asked, however long the user thinks
        quit.unheard.remove("editor-tab-1");
        assert!(quit.settled(late).is_empty());
        // an answer counts for one quit only
        quit.confirmed.insert("main".to_string());
        assert!(quit.settled(late).contains("main"));
        quit.start();
        assert!(quit.settled(late).is_empty());
    }
}
