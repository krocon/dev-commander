//! Closing windows and quitting the app without losing anything (design 042 E13).
//!
//! `Cmd+Q` is an own menu entry (`app.quit`) because the predefined one ends the process
//! without asking. First the live color editor asks about its colors, then every window about
//! its files - each window for itself: only its own frontend knows whether it holds changes.

use crate::commands::BackendState;
use crate::theme_studio_commands::{self, STUDIO_WINDOW_LABEL, ThemeStudioState};
use crate::webview_windows::MAIN_WINDOW_LABEL;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, CloseRequestApi, Emitter, Manager, Runtime};

pub const QUIT_ACTION: &str = "app.quit";
const CLOSE_REQUESTED_EVENT: &str = "dc://close-requested";

#[derive(Default)]
struct Quit {
    /// The user wants to end the app, not to close one window.
    whole_app: bool,
    /// Windows that agreed to be closed by this quit.
    confirmed: BTreeSet<String>,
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
    AskStudio,
    AskFiles(String),
    Exit,
}

/// `windows`: every window but the color editor, and whether it may hold unsaved files.
fn next_step(
    studio_must_ask: bool,
    windows: &[(String, bool)],
    confirmed: &BTreeSet<String>,
) -> QuitStep {
    if studio_must_ask {
        return QuitStep::AskStudio;
    }
    windows
        .iter()
        .find(|(label, unsaved)| *unsaved && !confirmed.contains(label))
        .map_or(QuitStep::Exit, |(label, _)| {
            QuitStep::AskFiles(label.clone())
        })
}

/// The menu entry: asks everybody who holds changes, then ends the app.
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    *app.state::<QuitState>().lock() = Quit {
        whole_app: true,
        confirmed: BTreeSet::new(),
    };
    go_on(app);
}

fn go_on<R: Runtime>(app: &AppHandle<R>) {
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
    let studio_must_ask = app.state::<ThemeStudioState>().hub.must_ask();
    let step = next_step(
        studio_must_ask,
        &windows,
        &app.state::<QuitState>().lock().confirmed,
    );
    match step {
        // it cannot be asked: do not hold anything back
        QuitStep::AskStudio if !theme_studio_commands::ask_before_quit(app) => app.exit(0),
        QuitStep::AskStudio => {}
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
    let _ = app.emit_to(label, CLOSE_REQUESTED_EVENT, ());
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
    fn asks_the_color_editor_then_each_window_then_ends() {
        let windows = |editor: bool, main: bool| {
            vec![
                ("editor-tab-1".to_string(), editor),
                (MAIN_WINDOW_LABEL.to_string(), main),
            ]
        };
        let confirmed = |labels: &[&str]| labels.iter().map(|l| l.to_string()).collect();
        let files = |label: &str| QuitStep::AskFiles(label.to_string());
        for (studio, windows, answered, expected) in [
            (
                true,
                windows(true, true),
                confirmed(&[]),
                QuitStep::AskStudio,
            ),
            (
                false,
                windows(true, true),
                confirmed(&[]),
                files("editor-tab-1"),
            ),
            (
                false,
                windows(true, true),
                confirmed(&["editor-tab-1"]),
                files("main"),
            ),
            (
                false,
                windows(true, true),
                confirmed(&["editor-tab-1", "main"]),
                QuitStep::Exit,
            ),
            (false, windows(false, true), confirmed(&[]), files("main")),
            // the answer of one window says nothing about another
            (
                false,
                windows(true, false),
                confirmed(&["main"]),
                files("editor-tab-1"),
            ),
            (false, windows(false, false), confirmed(&[]), QuitStep::Exit),
            (false, vec![], confirmed(&[]), QuitStep::Exit),
        ] {
            assert_eq!(next_step(studio, &windows, &answered), expected);
        }
    }
}
