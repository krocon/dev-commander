//! The second window of the live color editor (design 042): open it, connect both windows
//! with the relay, pass messages on, close it. Which window may call what is decided by the
//! capabilities: the editor window has `theme-studio.json` and nothing else.

use crate::commands::{BackendState, app_config_dir};
use crate::webview_windows::MAIN_WINDOW_LABEL;
use dc_core::theme_studio::hub::{Hub, Side, Sink};
use dc_core::theme_studio::messages::{StudioHostMsg, StudioMsg, StudioRelayEvent};
use dc_core::theme_studio::placement::{
    Placement, Rect, STUDIO_MIN_SIZE, allowed_height, first_placement, load_placement,
    restored_placement, save_placement,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::sync::Arc;
use std::time::Instant;
use tauri::ipc::Channel;
use tauri::{
    AppHandle, CloseRequestApi, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition,
    PhysicalSize, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const STUDIO_WINDOW_LABEL: &str = "theme-studio";
const MAX_TITLE_CHARS: usize = 80;

#[derive(Default)]
pub struct ThemeStudioState {
    pub hub: Arc<Hub>,
}

struct ChannelSink(Channel<StudioRelayEvent>);

impl Sink for ChannelSink {
    fn send(&self, event: &StudioRelayEvent) -> bool {
        self.0.send(event.clone()).is_ok()
    }
}

fn window_error(err: impl std::fmt::Display) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("Color editor window: {err}"))
}

/// A window title: not empty, short, no control characters.
fn title_ok(title: &str) -> bool {
    !title.trim().is_empty()
        && title.chars().count() <= MAX_TITLE_CHARS
        && !title.chars().any(char::is_control)
}

/// Pixels per unit of the saved place. macOS places windows in points: they mean the same on
/// every screen, pixels depend on the scale of the screen a window is on.
fn unit(scale: f64) -> f64 {
    if cfg!(target_os = "macos") {
        scale
    } else {
        1.0
    }
}

/// A screen without menu bar, Dock, and task bar.
fn work_area(monitor: &Monitor, unit: f64) -> Rect {
    let area = monitor.work_area();
    let (x, y) = (f64::from(area.position.x), f64::from(area.position.y));
    Rect {
        left: x / unit,
        top: y / unit,
        right: (x + f64::from(area.size.width)) / unit,
        bottom: (y + f64::from(area.size.height)) / unit,
    }
}

/// Outer edges of a window and what its screen offers, in logical pixels.
fn edges<R: Runtime>(window: &WebviewWindow<R>) -> Option<(Rect, Rect)> {
    let scale = window.scale_factor().ok()?;
    let (pos, size) = (window.outer_position().ok()?, window.outer_size().ok()?);
    let monitor = window.current_monitor().ok()??;
    let (x, y) = (f64::from(pos.x), f64::from(pos.y));
    let outer = Rect {
        left: x / scale,
        top: y / scale,
        right: (x + f64::from(size.width)) / scale,
        bottom: (y + f64::from(size.height)) / scale,
    };
    Some((outer, work_area(&monitor, scale)))
}

/// Puts the window where it was the last time, if that place is still on a screen.
fn restore_place<R: Runtime>(window: &WebviewWindow<R>, saved: Placement) {
    let screens: Vec<Rect> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|monitor| work_area(monitor, unit(monitor.scale_factor())))
        .collect();
    let Some(place) = restored_placement(saved, &screens) else {
        return;
    };
    if cfg!(target_os = "macos") {
        let _ = window.set_size(LogicalSize::new(place.width, place.height));
        let _ = window.set_position(LogicalPosition::new(place.x, place.y));
    } else {
        // the position first: the size may depend on the scale of the screen
        let _ = window.set_position(PhysicalPosition::new(place.x as i32, place.y as i32));
        let _ = window.set_size(PhysicalSize::new(place.width as u32, place.height as u32));
    }
}

/// Saves where the editor window is, before it goes away.
pub fn remember_place<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(STUDIO_WINDOW_LABEL) else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let unit = unit(scale);
    let place = Placement {
        x: f64::from(pos.x) / unit,
        y: f64::from(pos.y) / unit,
        width: f64::from(size.width) / unit,
        height: f64::from(size.height) / unit,
    };
    // not worth a message: the window opens at its first place again
    let _ = save_placement(&app_config_dir(), place);
}

/// Opens the editor window or brings it to the front.
#[tauri::command]
pub async fn theme_studio_open(
    app: AppHandle,
    title: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if !title_ok(&title) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "The title of the color editor window is out of bounds",
        ));
    }
    let last = tokio::task::spawn_blocking(|| load_placement(&app_config_dir()))
        .await
        .map_err(window_error)?;
    let ports = Arc::clone(&state.active_preview_ports);
    let handle = app.clone();
    let (done, result) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(open_window(&handle, &title, last, ports));
    })
    .map_err(window_error)?;
    result.await.map_err(window_error)?.map_err(window_error)
}

fn open_window<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    last: Option<Placement>,
    ports: Arc<std::sync::RwLock<std::collections::BTreeSet<u16>>>,
) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(STUDIO_WINDOW_LABEL) {
        return window.set_focus();
    }
    let main = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;
    let url = WebviewUrl::App("index.html".into());
    let mut builder = WebviewWindowBuilder::new(app, STUDIO_WINDOW_LABEL, url)
        .title(title)
        .min_inner_size(STUDIO_MIN_SIZE.0, STUDIO_MIN_SIZE.1)
        .resizable(true)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .accept_first_mouse(true);
    if let Some((window, screen)) = edges(&main) {
        let place = first_placement(window, screen);
        builder = builder
            .inner_size(place.width, place.height)
            .position(place.x, place.y);
    }
    if last.is_some() {
        builder = builder.visible(false); // no jump from the first place to the last one
    }
    let builder = builder.parent(&main)?;
    // Elsewhere every window gets the menu bar of the app - here all its entries are off. An own,
    // empty one also survives a change of the language.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.menu(tauri::menu::Menu::new(app)?);
    let window = crate::webview_windows::build_ide_window(builder, STUDIO_WINDOW_LABEL, ports)?;
    if let Some(last) = last {
        restore_place(&window, last);
        window.show()?;
        window.set_focus()?;
    }
    Ok(())
}

/// Connects the calling window with the relay; `true` = the other window is there already.
#[tauri::command]
pub async fn theme_studio_subscribe(
    window: WebviewWindow,
    state: State<'_, ThemeStudioState>,
    on_event: Channel<StudioRelayEvent>,
) -> DcResult<bool> {
    let side = match window.label() {
        MAIN_WINDOW_LABEL => Side::Main,
        STUDIO_WINDOW_LABEL => Side::Studio,
        _ => {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "This window has no part in the color editor",
            ));
        }
    };
    Ok(state.hub.subscribe(side, Arc::new(ChannelSink(on_event))))
}

/// Studio -> main window.
#[tauri::command]
pub async fn theme_studio_send(state: State<'_, ThemeStudioState>, msg: StudioMsg) -> DcResult<()> {
    state.hub.from_studio(msg)
}

/// Main window -> studio.
#[tauri::command]
pub async fn theme_studio_host_send(
    state: State<'_, ThemeStudioState>,
    msg: StudioHostMsg,
) -> DcResult<()> {
    state.hub.from_host(msg)
}

/// The pointer works in the main window: give it the keyboard focus.
#[tauri::command]
pub async fn theme_studio_focus_main(app: AppHandle) -> DcResult<()> {
    match app.get_webview_window(MAIN_WINDOW_LABEL) {
        Some(window) => window.set_focus().map_err(window_error),
        None => Ok(()),
    }
}

/// The grip at the lower edge: makes the editor window taller or lower.
#[tauri::command]
pub async fn theme_studio_set_height(app: AppHandle, height: u32) -> DcResult<()> {
    let Some(window) = app.get_webview_window(STUDIO_WINDOW_LABEL) else {
        return Ok(());
    };
    let Some((place, screen)) = edges(&window) else {
        return Ok(()); // on no screen (it sleeps): nothing to see, nothing to change
    };
    let scale = window.scale_factor().map_err(window_error)?;
    let inner = window
        .inner_size()
        .map_err(window_error)?
        .to_logical::<f64>(scale);
    let frame = place.bottom - place.top - inner.height;
    let height = allowed_height(height, place.top, frame, screen);
    window
        .set_size(LogicalSize::new(inner.width, height))
        .map_err(window_error)
}

/// The system's eyedropper for the whole screen; `None` = cancelled or not there. Runs after a
/// click in the editor window and gives back one color, nothing else.
#[tauri::command]
pub async fn theme_studio_pick_screen_color(app: AppHandle) -> DcResult<Option<String>> {
    let (done, mut color) = tokio::sync::mpsc::channel(1);
    app.run_on_main_thread(move || {
        crate::color_sampler::pick(move |color| {
            let _ = done.try_send(color);
        });
    })
    .map_err(window_error)?;
    Ok(color.recv().await.flatten())
}

/// Closes the editor window without a question (it has asked itself) and goes on with a quit
/// that waited for the answer.
#[tauri::command]
pub async fn theme_studio_close(
    app: AppHandle,
    state: State<'_, ThemeStudioState>,
) -> DcResult<()> {
    let quit = state.hub.take_quit();
    destroy_studio(&app);
    state.hub.studio_closed();
    if quit {
        crate::quit::go_on_after_studio(&app);
    }
    Ok(())
}

/// The main window is gone, or the editor has its answer.
pub fn destroy_studio<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(STUDIO_WINDOW_LABEL) {
        remember_place(app);
        let _ = window.destroy();
    }
}

/// The close button of the editor window.
pub fn on_studio_close_requested<R: Runtime>(app: &AppHandle<R>, api: &CloseRequestApi) {
    let hub = &app.state::<ThemeStudioState>().hub;
    let now = Instant::now();
    if hub.must_ask(now) && hub.request_close(false, now) {
        api.prevent_close();
    } else {
        remember_place(app);
    }
}

/// Closing the main window or quitting with unsaved colors: the editor asks. `true` = hold the
/// quit back.
pub fn ask_before_quit<R: Runtime>(app: &AppHandle<R>) -> bool {
    let hub = &app.state::<ThemeStudioState>().hub;
    let now = Instant::now();
    if !(hub.must_ask(now) && hub.request_close(true, now)) {
        return false;
    }
    if let Some(window) = app.get_webview_window(STUDIO_WINDOW_LABEL) {
        let _ = window.set_focus();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_short_and_plain() {
        assert!(title_ok("Live-Farbeditor"));
        assert!(title_ok(&"x".repeat(80)));
        for bad in ["", "   ", "a\nb", &"x".repeat(81)] {
            assert!(!title_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_editor_window_may_call_six_commands_and_nothing_else() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/theme-studio.json")).unwrap();
        assert_eq!(
            capability["windows"],
            serde_json::json!([STUDIO_WINDOW_LABEL])
        );
        assert_eq!(
            capability["permissions"],
            serde_json::json!(["ide-theme-studio"])
        );
        let granted: Vec<&str> = include_str!("../permissions/theme-studio.toml")
            .lines()
            .filter_map(|line| line.trim().strip_prefix("\"allow-"))
            .filter_map(|line| line.strip_suffix("\","))
            .collect();
        assert_eq!(
            granted,
            [
                "theme-studio-subscribe",
                "theme-studio-send",
                "theme-studio-focus-main",
                "theme-studio-set-height",
                "theme-studio-pick-screen-color",
                "theme-studio-close",
            ]
        );
        // opening it and speaking for the main window is not for detached editors either
        let detached = include_str!("../permissions/detached-editor.toml");
        assert!(!detached.contains("theme-studio"));
    }
}
