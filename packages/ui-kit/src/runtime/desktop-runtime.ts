import { Injectable, InjectionToken, Signal, computed, inject, signal } from '@angular/core';

/**
 * Single authoritative runtime check for whether the frontend is executing inside a Tauri 2
 * desktop webview (`__TAURI_INTERNALS__` injected by the native shell) versus browser dev/fake mode.
 */
export function detectDesktopRuntime(): boolean {
  const g = globalThis as { readonly __TAURI_INTERNALS__?: unknown };
  if (g.__TAURI_INTERNALS__ !== undefined && g.__TAURI_INTERNALS__ !== null) {
    return true;
  }
  if (typeof window !== 'undefined') {
    const w = window as unknown as { readonly __TAURI_INTERNALS__?: unknown };
    return w.__TAURI_INTERNALS__ !== undefined && w.__TAURI_INTERNALS__ !== null;
  }
  return false;
}

/**
 * Reactive runtime signal indicating whether Dev Commander is running as a native Tauri desktop
 * app (`true`) or in browser preview / fake mode (`false`).
 *
 * UI simulation controls, demo badges, and synthetic preview actions must be gated exclusively
 * through this signal (via `DesktopRuntimeService` or `DESKTOP_RUNTIME`).
 */
export const DESKTOP_RUNTIME = new InjectionToken<Signal<boolean>>('DC_DESKTOP_RUNTIME', {
  providedIn: 'root',
  factory: () => signal<boolean>(detectDesktopRuntime()).asReadonly(),
});

/**
 * Central injectable runtime service exposing `isDesktopRuntime` and `isBrowserFakeMode` signals
 * across all packages and standalone apps.
 */
@Injectable({ providedIn: 'root' })
export class DesktopRuntimeService {
  readonly isDesktopRuntime: Signal<boolean> = inject(DESKTOP_RUNTIME);
  readonly isBrowserFakeMode: Signal<boolean> = computed(() => !this.isDesktopRuntime());
}
