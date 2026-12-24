import { desktopWindowLabel } from '../core/backend/ipc';

/** Label of the window in `src-tauri/src/theme_studio_commands.rs`. */
const STUDIO_LABEL = 'theme-studio';
/** `window.name` without the desktop shell, as `BrowserThemeStudioApi` sets it. */
const STUDIO_NAME = 'dc-theme-studio';

/** Whether this page is the window of the live color editor. */
export function isStudioWindow(win: Pick<Window, 'name'>): boolean {
  const label = desktopWindowLabel();
  return label === null ? win.name === STUDIO_NAME : label === STUDIO_LABEL;
}
