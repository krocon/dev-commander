import { ChangeDetectorRef, DestroyRef, DOCUMENT, inject } from '@angular/core';

/**
 * Calls `handler` for every `pointerdown` in the window, for menus and popups that close on a
 * click next to them. Call it from a constructor.
 *
 * The listener runs in the capture phase. A `(document:pointerdown)` host listener runs in the
 * bubble phase and never sees a `pointerdown` whose propagation the clicked element stopped -
 * the Super-Editor does that on every code line - so a menu stayed open when the click landed
 * there. Because the handler now runs before the clicked element's own listeners, it has to
 * tell clicks inside its own menu apart by looking at `event.target`; a `stopPropagation()` on
 * the menu element does not keep the event away any more.
 */
export function onGlobalPointerDown(handler: (event: PointerEvent) => void): void {
  const view = inject(DOCUMENT).defaultView;
  if (!view) {
    return;
  }
  const changeDetector = inject(ChangeDetectorRef);
  const listener = (event: PointerEvent): void => {
    handler(event);
    // Same as an Angular template or host listener: the view is checked after the handler.
    changeDetector.markForCheck();
  };
  view.addEventListener('pointerdown', listener, true);
  inject(DestroyRef).onDestroy(() => {
    view.removeEventListener('pointerdown', listener, true);
  });
}

/** Calls `handler` for every `pointerdown` that did not start inside an element matching `selector`. */
export function onGlobalPointerDownOutside(selector: string, handler: () => void): void {
  onGlobalPointerDown((event) => {
    if (!isPointerEventInside(event, null, selector)) {
      handler();
    }
  });
}

/** True when the event started inside `container`, or inside an element matching `selector`. */
export function isPointerEventInside(
  event: Event,
  container: Element | null | undefined,
  selector?: string,
): boolean {
  const target = event.target;
  if (!(target instanceof Node)) {
    return false;
  }
  if (container?.contains(target)) {
    return true;
  }
  if (selector === undefined) {
    return false;
  }
  const element = target instanceof Element ? target : target.parentElement;
  return element?.closest(selector) != null;
}
