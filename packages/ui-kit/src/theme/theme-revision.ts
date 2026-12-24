import { DOCUMENT, DestroyRef, Signal, inject, signal } from '@angular/core';

/** What `ThemeService` sets on `<html>` when colors change; `data-dc-look` for the user's own. */
const COLOR_ATTRIBUTES = ['data-dc-theme', 'data-ed-scheme', 'data-dc-cvd', 'data-dc-look'];

/**
 * Counts the changes of the colors, for areas a script paints (canvas): read it in the effect
 * that draws. To be called where `inject()` may be.
 */
export function injectThemeRevision(): Signal<number> {
  const root = inject(DOCUMENT).documentElement;
  const revision = signal(0);
  const observer = new MutationObserver(() => revision.update((n) => n + 1));
  observer.observe(root, { attributes: true, attributeFilter: COLOR_ATTRIBUTES });
  inject(DestroyRef).onDestroy(() => observer.disconnect());
  return revision.asReadonly();
}
