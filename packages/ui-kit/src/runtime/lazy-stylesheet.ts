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
  private readonly promises = new Map<string, Promise<void>>();

  ensure(key: string): Promise<void> {
    const cached = this.promises.get(key);
    if (cached) {
      return cached;
    }
    const href = this.manifest[key];
    if (!href) {
      return Promise.resolve();
    }
    if (typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent)) {
      const resolved = Promise.resolve();
      this.promises.set(key, resolved);
      return resolved;
    }
    const head = this.doc.head;
    if (!head) {
      return Promise.resolve();
    }
    const existing = head.querySelector<HTMLLinkElement>(`link[data-dc-lazy-style="${key}"]`);
    if (existing) {
      if (existing.sheet) {
        const resolved = Promise.resolve();
        this.promises.set(key, resolved);
        return resolved;
      }
      return this.trackLoad(key, existing);
    }

    const link = this.doc.createElement('link');
    link.rel = 'stylesheet';
    link.href = href;
    link.setAttribute('data-dc-lazy-style', key);
    const pending = this.trackLoad(key, link);
    head.appendChild(link);
    return pending;
  }

  private trackLoad(key: string, link: HTMLLinkElement): Promise<void> {
    const promise = new Promise<void>((resolve) => {
      const cleanup = (): void => {
        link.removeEventListener('load', onLoad);
        link.removeEventListener('error', onError);
      };
      const onLoad = (): void => {
        cleanup();
        resolve();
      };
      const onError = (): void => {
        cleanup();
        link.remove();
        this.promises.delete(key);
        resolve();
      };
      link.addEventListener('load', onLoad, { once: true });
      link.addEventListener('error', onError, { once: true });
    });
    this.promises.set(key, promise);
    return promise;
  }
}
