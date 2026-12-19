import { DOCUMENT, Injectable, InjectionToken, inject } from '@angular/core';

/**
 * Optional manifest mapping logical stylesheet keys (e.g. `'guiexpert-table'`, `'xterm'`)
 * to emitted non-injected stylesheet URLs configured in the host app's `angular.json`.
 * Defaults to an empty map so standalone apps and unit tests never request missing files.
 */
export const LAZY_STYLESHEETS = new InjectionToken<Readonly<Record<string, string>>>(
  'DC_LAZY_STYLESHEETS',
  {
    providedIn: 'root',
    factory: () => ({}),
  },
);

/**
 * Injects deferred global stylesheets on first mount of components that require them
 * (e.g. `@guiexpert/table` CSS for `DataGridComponent`, `@xterm/xterm` CSS for terminals).
 */
@Injectable({ providedIn: 'root' })
export class LazyStylesheetLoader {
  private readonly doc = inject(DOCUMENT);
  private readonly manifest = inject(LAZY_STYLESHEETS);
  private readonly loaded = new Set<string>();

  ensure(key: string): void {
    if (this.loaded.has(key)) {
      return;
    }
    const href = this.manifest[key];
    if (!href) {
      return;
    }
    this.loaded.add(key);
    if (typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent)) {
      return;
    }
    const head = this.doc.head;
    if (!head || head.querySelector(`link[data-dc-lazy-style="${key}"]`)) {
      return;
    }
    const link = this.doc.createElement('link');
    link.rel = 'stylesheet';
    link.href = href;
    link.setAttribute('data-dc-lazy-style', key);
    head.appendChild(link);
  }
}
