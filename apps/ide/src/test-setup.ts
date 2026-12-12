import { afterAll, vi } from 'vitest';
import { registerSyncLocaleCatalog } from '@dev-commander/ui-kit';
import { EN_CATALOG } from '@dev-commander/ui-kit/i18n-en';

registerSyncLocaleCatalog('en', EN_CATALOG);

/**
 * Global Vitest setup for the IDE unit tests.
 *
 * jsdom has no ResizeObserver, but the GuiExpert table (Project tree), the editor and the
 * terminal viewport create one as soon as they render. Specs that mount the whole App used to
 * stub it one by one; a spec that forgot to do so only failed when a render happened to land
 * inside its run (an "Uncaught Exception" that turned a fully green run red). Installing the
 * stub once for every spec file removes that race.
 */
if (typeof globalThis.ResizeObserver === 'undefined') {
  class ResizeObserverStub implements ResizeObserver {
    observe(): void {
      // jsdom never lays anything out, so there is nothing to observe.
    }
    unobserve(): void {
      // jsdom never lays anything out, so there is nothing to observe.
    }
    disconnect(): void {
      // jsdom never lays anything out, so there is nothing to observe.
    }
  }
  globalThis.ResizeObserver = ResizeObserverStub;
}

/**
 * jsdom implements `window.scrollTo` only. The GuiExpert table scrolls its viewport element with
 * `Element.scrollTo` (`ensureRowIsVisible`, `scrollToIndex`), which every real browser has.
 */
if (typeof Element !== 'undefined' && typeof Element.prototype.scrollTo !== 'function') {
  Element.prototype.scrollTo = function scrollTo(
    this: Element,
    optionsOrX?: ScrollToOptions | number,
    y?: number,
  ): void {
    const left = typeof optionsOrX === 'number' ? optionsOrX : optionsOrX?.left;
    const top = typeof optionsOrX === 'number' ? y : optionsOrX?.top;
    if (typeof left === 'number') {
      this.scrollLeft = left;
    }
    if (typeof top === 'number') {
      this.scrollTop = top;
    }
  };
}

/**
 * Wait for dynamic imports that are still loading when a spec file ends.
 *
 * The Angular test builder runs Vitest without isolation, so all spec files of a worker share one
 * module cache. When a file ends, Vitest rejects the module loads it still has pending
 * (`EnvironmentTeardownError`), and the rejected import stays cached: every later spec file of that
 * worker that needs the same chunk then fails too. Components with `@defer` start such imports as
 * soon as they render, so any spec can end in the middle of one.
 */
afterAll(() => vi.dynamicImportSettled());
