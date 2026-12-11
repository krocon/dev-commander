//! Webview window creation and security policy hooks for the IDE.
//!
//! Every IDE window is built through [`build_ide_window`] so that platform-specific
//! webview configuration, navigation allowlisting, and per-window CSP `frame-src`
//! scoping are applied consistently in one place.
//!
//! On macOS the webview is created with Writing Tools switched off. Without
//! this, the system shows its floating "Write with Siri" / Writing Tools
//! affordance above the caret of the code editor and the terminal, because
//! both capture input through a hidden `<textarea>`. WebKit offers no
//! per-element opt-out for that affordance, so it is disabled for the whole
//! webview (`WKWebViewConfiguration.writingToolsBehavior = .none`).

use crate::commands::{BackendState, PREVIEW_PORT_MAX, PREVIEW_PORT_MIN};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, RwLock};
use tauri::http::header::HeaderValue;
use tauri::utils::config::{Csp, CspDirectiveSources};
use tauri::{AppHandle, Manager, Runtime, Url, WebviewWindow, WebviewWindowBuilder};

/// Label of the main IDE window declared in `tauri.conf.json`.
pub const MAIN_WINDOW_LABEL: &str = "main";

/// Determines whether a navigation URL is permitted inside the given IDE window.
///
/// - The IDE's own Tauri origin (`tauri://`, `http(s)://tauri.localhost`, and in dev
///   builds `http://localhost:1460` / `http://127.0.0.1:1460`) is always permitted.
/// - `about:blank` and `about:srcdoc` are permitted for sandboxed Markdown/HTML preview iframes.
/// - On the `main` window only, loopback HTTP URLs (`http://127.0.0.1:<port>` or
///   `http://localhost:<port>`) are permitted **only if `<port>` is currently active in
///   `active_preview_ports`** (started by Dev Commander itself).
/// - Detached editor windows (`editor-tab-*`) cannot load loopback HTTP preview frames at all.
/// - All external origins, arbitrary loopback ports, `file://`, and `javascript:` are blocked.
pub(crate) fn is_allowed_navigation_url(
    url: &Url,
    window_label: &str,
    active_preview_ports: &[u16],
    is_dev: bool,
) -> bool {
    let scheme = url.scheme();
    if scheme == "tauri" {
        return true;
    }
    if scheme == "about" && matches!(url.path(), "blank" | "srcdoc") {
        return true;
    }
    let host = url.host_str().unwrap_or("");
    if matches!(scheme, "http" | "https") && host.eq_ignore_ascii_case("tauri.localhost") {
        return true;
    }
    if is_dev
        && scheme == "http"
        && matches!(host, "localhost" | "127.0.0.1")
        && url.port() == Some(1460)
    {
        return true;
    }
    if window_label == MAIN_WINDOW_LABEL
        && scheme == "http"
        && matches!(host, "127.0.0.1" | "localhost")
        && let Some(port) = url.port()
        && (PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX).contains(&port)
        && active_preview_ports.contains(&port)
    {
        return true;
    }
    false
}

/// Computes the exact CSP `frame-src` sources for the given IDE window.
///
/// - Detached editor windows (`editor-tab-*`) receive `'none'` (zero iframe / preview access).
/// - The `main` window receives `'self'` plus the managed loopback preview pool
///   (`127.0.0.1:41730..=41737`), while `on_navigation` additionally enforces live
///   membership in `active_preview_ports` so unstarted pool ports cannot be loaded.
pub(crate) fn build_window_frame_src_sources(
    window_label: &str,
    _active_preview_ports: &[u16],
) -> Vec<String> {
    if window_label != MAIN_WINDOW_LABEL {
        return vec!["'none'".to_string()];
    }
    let mut sources = vec!["'self'".to_string()];
    for port in PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX {
        sources.push(format!("http://127.0.0.1:{port}"));
    }
    sources
}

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
    let state = app.state::<BackendState>();
    let active_ports = Arc::clone(&state.active_preview_ports);
    build_ide_window(
        WebviewWindowBuilder::from_config(app, &config)?,
        MAIN_WINDOW_LABEL,
        active_ports,
    )
}

/// Builds a webview window with the IDE webview configuration, navigation allowlist,
/// and per-window CSP `frame-src` scoping applied.
///
/// Must be called on the main thread; on macOS the Writing Tools configuration is
/// skipped (and the window still created) when not called on the main thread.
pub fn build_ide_window<R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'_, R, M>,
    window_label: &str,
    active_preview_ports: Arc<RwLock<BTreeSet<u16>>>,
) -> tauri::Result<WebviewWindow<R>> {
    let label_for_nav = window_label.to_string();
    let ports_for_nav = Arc::clone(&active_preview_ports);
    let label_for_csp = window_label.to_string();
    let ports_for_csp = active_preview_ports;

    let builder = builder
        .on_navigation(move |url| {
            let ports: Vec<u16> = ports_for_nav
                .read()
                .map(|g| g.iter().copied().collect())
                .unwrap_or_default();
            is_allowed_navigation_url(url, &label_for_nav, &ports, cfg!(dev))
        })
        .on_web_resource_request(move |request, response| {
            let uri = request.uri();
            let is_app_origin = uri.scheme_str() == Some("tauri")
                || uri
                    .host()
                    .is_some_and(|h| h.eq_ignore_ascii_case("tauri.localhost"))
                || (cfg!(dev)
                    && uri.scheme_str() == Some("http")
                    && uri
                        .host()
                        .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1"))
                    && uri.port_u16() == Some(1460));
            if !is_app_origin {
                return;
            }
            let Some(csp_header) = response.headers_mut().get_mut("Content-Security-Policy") else {
                return;
            };
            let Ok(csp_raw) = csp_header.to_str() else {
                return;
            };
            let mut csp_map: HashMap<String, CspDirectiveSources> =
                Csp::Policy(csp_raw.to_string()).into();
            let ports: Vec<u16> = ports_for_csp
                .read()
                .map(|g| g.iter().copied().collect())
                .unwrap_or_default();
            let frame_sources = build_window_frame_src_sources(&label_for_csp, &ports);
            csp_map.insert(
                "frame-src".to_string(),
                CspDirectiveSources::List(frame_sources),
            );
            #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
            {
                if label_for_csp == MAIN_WINDOW_LABEL
                    && crate::e2e_harness::is_bridge_enabled()
                    && let Some(connect_src) = csp_map.get_mut("connect-src")
                {
                    let extra = ["dc-e2e:", "http://dc-e2e.localhost"];
                    match connect_src {
                        CspDirectiveSources::Inline(raw) => {
                            for src in extra {
                                if !raw.contains(src) {
                                    raw.push(' ');
                                    raw.push_str(src);
                                }
                            }
                        }
                        CspDirectiveSources::List(list) => {
                            for src in extra {
                                if !list.iter().any(|item| item == src) {
                                    list.push(src.to_string());
                                }
                            }
                        }
                    }
                }
            }
            let updated = Csp::from(csp_map).to_string();
            if let Ok(value) = HeaderValue::from_str(&updated) {
                *csp_header = value;
            }
        });

    #[cfg(target_os = "macos")]
    let builder = match macos::configuration_without_writing_tools() {
        Some(configuration) => builder.with_webview_configuration(configuration),
        None => builder,
    };
    #[cfg(all(windows, debug_assertions, feature = "desktop-e2e"))]
    let builder = apply_webdriver_session_env(builder);
    builder.build()
}

/// Hands the WebDriver session parameters of `msedgedriver` on to the WebView2 of an IDE window
/// (debug-only `desktop-e2e` build on Windows; see [`webdriver_session`]).
#[cfg(all(windows, debug_assertions, feature = "desktop-e2e"))]
fn apply_webdriver_session_env<'a, R: Runtime, M: Manager<R>>(
    mut builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    let driver_args = std::env::var(webdriver_session::ENV_BROWSER_ARGS).ok();
    if let Some(args) = webdriver_session::merged_browser_args(driver_args.as_deref()) {
        builder = builder.additional_browser_args(&args);
    }
    if let Some(dir) =
        std::env::var_os(webdriver_session::ENV_USER_DATA_FOLDER).filter(|dir| !dir.is_empty())
    {
        builder = builder.data_directory(std::path::PathBuf::from(dir));
    }
    builder
}

/// WebDriver session hand-off for the debug-only `desktop-e2e` build on Windows.
///
/// `msedgedriver` (driven by `tauri-driver`) passes the DevTools port and the profile folder to
/// the WebView2 of the app it launches through the `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` and
/// `WEBVIEW2_USER_DATA_FOLDER` environment variables. wry always creates the WebView2
/// environment with explicit browser arguments and a data directory of its own. On current
/// WebView2 runtimes (133 and later, as shipped on the `windows-2025` hosted runners) the
/// explicit values win, the DevTools port never opens and session creation ends after 60 s with
/// `session not created: DevToolsActivePort file doesn't exist` (actions/runner-images#14738).
///
/// Forwarding the driver's values into the window builder restores the hand-off. Outside a
/// WebDriver session neither variable is set and every window is built exactly as before; the
/// code is compiled out of standard and release builds together with the rest of the harness.
#[cfg(any(all(windows, debug_assertions, feature = "desktop-e2e"), test))]
mod webdriver_session {
    #[cfg(all(windows, debug_assertions, feature = "desktop-e2e"))]
    pub(super) const ENV_BROWSER_ARGS: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    #[cfg(all(windows, debug_assertions, feature = "desktop-e2e"))]
    pub(super) const ENV_USER_DATA_FOLDER: &str = "WEBVIEW2_USER_DATA_FOLDER";

    /// wry's default WebView2 browser arguments (`wry::webview2`, `create_environment`).
    /// Explicit arguments replace them wholesale, so they are repeated in front of the
    /// driver's arguments.
    pub(super) const WRY_DEFAULT_BROWSER_ARGS: &str =
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

    /// Browser arguments for a window inside a WebDriver session: wry's defaults followed by
    /// the driver's arguments. `None` when the driver passed nothing, which keeps wry's own
    /// default handling untouched.
    pub(super) fn merged_browser_args(driver_args: Option<&str>) -> Option<String> {
        let driver_args = driver_args.map(str::trim).filter(|args| !args.is_empty())?;
        Some(format!("{WRY_DEFAULT_BROWSER_ARGS} {driver_args}"))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_policy_blocks_external_and_unstarted_loopback_ports() {
        let tauri_url = Url::parse("tauri://localhost/index.html").expect("tauri url");
        assert!(is_allowed_navigation_url(
            &tauri_url,
            MAIN_WINDOW_LABEL,
            &[],
            false
        ));
        assert!(is_allowed_navigation_url(
            &tauri_url,
            "editor-tab-1",
            &[],
            false
        ));

        let srcdoc = Url::parse("about:srcdoc").expect("about:srcdoc");
        assert!(is_allowed_navigation_url(
            &srcdoc,
            MAIN_WINDOW_LABEL,
            &[],
            false
        ));

        let external = Url::parse("https://evil.example/phish").expect("external url");
        assert!(!is_allowed_navigation_url(
            &external,
            MAIN_WINDOW_LABEL,
            &[41730],
            false
        ));

        let unstarted_local = Url::parse("http://127.0.0.1:9222/json").expect("unstarted local");
        assert!(!is_allowed_navigation_url(
            &unstarted_local,
            MAIN_WINDOW_LABEL,
            &[41730],
            false
        ));

        let started_local = Url::parse("http://127.0.0.1:41730/index.html").expect("started local");
        assert!(is_allowed_navigation_url(
            &started_local,
            MAIN_WINDOW_LABEL,
            &[41730],
            false
        ));
        // Detached editor windows must NEVER navigate to loopback preview ports (even in dev mode).
        assert!(!is_allowed_navigation_url(
            &started_local,
            "editor-tab-1",
            &[41730],
            false
        ));
        assert!(!is_allowed_navigation_url(
            &started_local,
            "editor-tab-1",
            &[41730],
            true
        ));
        // Unstarted port inside the managed pool must ALSO be blocked on main.
        let unstarted_pool = Url::parse("http://127.0.0.1:41731/").expect("unstarted pool");
        assert!(!is_allowed_navigation_url(
            &unstarted_pool,
            MAIN_WINDOW_LABEL,
            &[41730],
            false
        ));
        // Even if a port outside the managed pool were passed, navigation must block it.
        let outside_pool = Url::parse("http://127.0.0.1:51234/").expect("outside pool");
        assert!(!is_allowed_navigation_url(
            &outside_pool,
            MAIN_WINDOW_LABEL,
            &[51234],
            false
        ));

        let dev_url = Url::parse("http://localhost:1460/").expect("dev url");
        assert!(is_allowed_navigation_url(
            &dev_url,
            MAIN_WINDOW_LABEL,
            &[],
            true
        ));
        assert!(!is_allowed_navigation_url(
            &dev_url,
            MAIN_WINDOW_LABEL,
            &[],
            false
        ));
    }

    #[test]
    fn frame_src_scopes_detached_windows_to_none_and_main_to_managed_pool() {
        let detached = build_window_frame_src_sources("editor-tab-42", &[41730, 51234]);
        assert_eq!(detached, vec!["'none'"]);

        let main = build_window_frame_src_sources(MAIN_WINDOW_LABEL, &[51234]);
        assert!(main.contains(&"'self'".to_string()));
        assert!(main.contains(&"http://127.0.0.1:41730".to_string()));
        assert!(main.contains(&"http://127.0.0.1:41737".to_string()));
        assert!(!main.contains(&"http://127.0.0.1:51234".to_string()));
        assert!(!main.iter().any(|s| s.contains('*')));
    }

    #[test]
    fn webdriver_browser_args_keep_the_wry_defaults_in_front_of_the_driver_arguments() {
        use webdriver_session::{WRY_DEFAULT_BROWSER_ARGS, merged_browser_args};

        // Outside a WebDriver session nothing is overridden, so wry applies its own defaults.
        assert_eq!(merged_browser_args(None), None);
        assert_eq!(merged_browser_args(Some("   ")), None);

        let merged = merged_browser_args(Some("  --remote-debugging-port=0 --enable-automation "))
            .expect("driver arguments present");
        assert_eq!(
            merged,
            format!("{WRY_DEFAULT_BROWSER_ARGS} --remote-debugging-port=0 --enable-automation")
        );
        assert!(
            merged.starts_with("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection ")
        );
    }
}
