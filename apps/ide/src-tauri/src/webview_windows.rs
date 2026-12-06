//! Webview window creation for the IDE.
//!
//! Every IDE window is built through [`build_ide_window`] so that platform
//! specific webview configuration is applied in one place.
//!
//! On macOS the webview is created with Writing Tools switched off. Without
//! this, the system shows its floating "Write with Siri" / Writing Tools
//! affordance above the caret of the code editor and the terminal, because
//! both capture input through a hidden `<textarea>`. WebKit offers no
//! per-element opt-out for that affordance, so it is disabled for the whole
//! webview (`WKWebViewConfiguration.writingToolsBehavior = .none`).

use tauri::{AppHandle, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

/// Label of the main IDE window declared in `tauri.conf.json`.
pub const MAIN_WINDOW_LABEL: &str = "main";

/// Creates the main window from its `tauri.conf.json` entry.
///
/// The entry is declared with `"create": false` so that the window is built
/// here, with the IDE webview configuration, instead of by Tauri itself.
/// Must be called on the main thread (for example from the `setup` hook).
pub fn create_main_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .cloned()
        .ok_or(tauri::Error::WindowNotFound)?;
    build_ide_window(WebviewWindowBuilder::from_config(app, &config)?)
}

/// Builds a webview window with the IDE webview configuration applied.
///
/// Must be called on the main thread; on macOS the configuration is skipped
/// (and the window still created) when it is not.
pub fn build_ide_window<R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'_, R, M>,
) -> tauri::Result<WebviewWindow<R>> {
    #[cfg(target_os = "macos")]
    let builder = match macos::configuration_without_writing_tools() {
        Some(configuration) => builder.with_webview_configuration(configuration),
        None => builder,
    };
    builder.build()
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2::rc::Retained;
    use objc2::runtime::NSObjectProtocol;
    use objc2::{MainThreadMarker, msg_send, sel};
    use objc2_web_kit::WKWebViewConfiguration;

    /// `NSWritingToolsBehaviorNone`.
    const WRITING_TOOLS_BEHAVIOR_NONE: isize = -1;

    /// Returns a fresh webview configuration with Writing Tools disabled, or
    /// `None` when not called on the main thread.
    ///
    /// `writingToolsBehavior` exists since macOS 15; on older systems (which
    /// have no Writing Tools) the configuration is returned unchanged.
    pub fn configuration_without_writing_tools() -> Option<Retained<WKWebViewConfiguration>> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: `mtm` proves we are on the main thread, which is the only
        // requirement for creating a `WKWebViewConfiguration`.
        let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
        if configuration.respondsToSelector(sel!(setWritingToolsBehavior:)) {
            // SAFETY: the selector is implemented (checked above) and takes a
            // single `NSWritingToolsBehavior`, an `NSInteger` backed enum.
            let _: () = unsafe {
                msg_send![&*configuration, setWritingToolsBehavior: WRITING_TOOLS_BEHAVIOR_NONE]
            };
        }
        Some(configuration)
    }
}
