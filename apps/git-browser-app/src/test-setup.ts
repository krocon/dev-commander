import { registerSyncLocaleCatalog } from '@dev-commander/ui-kit';
import { EN_CATALOG } from '../../../packages/ui-kit/src/i18n/catalogs/en';

/** Unit tests of the standalone Git-Browser app (Prompt 034): English catalog without lazy load. */
registerSyncLocaleCatalog('en', EN_CATALOG);

// jsdom has no ResizeObserver; the GuiExpert table of the Git-Browser creates one on render.
if (typeof globalThis.ResizeObserver === 'undefined') {
  class ResizeObserverStub implements ResizeObserver {
    observe(): void {
      // jsdom never lays anything out.
    }
    unobserve(): void {
      // jsdom never lays anything out.
    }
    disconnect(): void {
      // jsdom never lays anything out.
    }
  }
  globalThis.ResizeObserver = ResizeObserverStub;
}
