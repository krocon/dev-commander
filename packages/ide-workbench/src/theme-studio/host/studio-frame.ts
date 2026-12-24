import { InjectionToken } from '@angular/core';

/** What is due in a window nobody sees; not at once, so that a loop stays cheap. */
const HIDDEN_MS = 50;

/**
 * Runs something with the next frame (tests replace it). A window that is covered, on another
 * desktop, or behind a locked screen has no frames, but its colors shall be right as well.
 */
export const STUDIO_FRAME = new InjectionToken<(run: () => void) => unknown>('DC_STUDIO_FRAME', {
  providedIn: 'root',
  factory: () => (run) =>
    document.hidden ? setTimeout(run, HIDDEN_MS) : requestAnimationFrame(run),
});
