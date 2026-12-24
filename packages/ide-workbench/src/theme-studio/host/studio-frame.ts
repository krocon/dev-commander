import { InjectionToken } from '@angular/core';

/** Runs something with the next frame (tests replace it). */
export const STUDIO_FRAME = new InjectionToken<(run: () => void) => unknown>('DC_STUDIO_FRAME', {
  providedIn: 'root',
  factory: () => (run) => requestAnimationFrame(run),
});
