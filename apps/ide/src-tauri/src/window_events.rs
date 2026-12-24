//! What happens when a window gets the focus, shall close, or is gone.

use crate::commands::BackendState;
use crate::theme_studio_commands::{self, STUDIO_WINDOW_LABEL, ThemeStudioState};
use crate::webview_windows::MAIN_WINDOW_LABEL;
use crate::{git_clone_commands, quit};
use tauri::{Manager, Runtime, Window, WindowEvent};

pub fn handle<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let app = window.app_handle();
    let label = window.label();
    if label == STUDIO_WINDOW_LABEL {
        let hub = &app.state::<ThemeStudioState>().hub;
        match event {
            WindowEvent::Focused(focused) => hub.studio_focus(*focused),
            WindowEvent::CloseRequested { api, .. } => {
                theme_studio_commands::on_studio_close_requested(app, api);
            }
            WindowEvent::Destroyed => hub.studio_closed(),
            _ => {}
        }
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => quit::on_close_requested(app, label, api),
        WindowEvent::Destroyed => {
            git_clone_commands::on_window_destroyed(label);
            app.state::<BackendState>().forget_window(label);
            quit::close_request_heard(app, label); // nobody is left to wait for
            if label == MAIN_WINDOW_LABEL {
                theme_studio_commands::destroy_studio(app);
            }
        }
        _ => {}
    }
}
