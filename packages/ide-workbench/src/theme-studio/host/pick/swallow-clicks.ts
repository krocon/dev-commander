const TYPES = [
  'pointerdown',
  'mousedown',
  'pointerup',
  'mouseup',
  'click',
  'dblclick',
  'auxclick',
  'contextmenu',
] as const;

/** Within this time every press belongs to the click that has just been used. */
const SAME_CLICK_MS = 500;

/**
 * The rest of a click that was used up: the second half of a double click must not open
 * the file (or press the button) that comes to light when the overlay goes away.
 * `swallowed` runs after each click that was held back.
 */
export function swallowClicks(view: Window, swallowed: () => void): () => void {
  const start = performance.now();
  const stop = () => TYPES.forEach((t) => view.removeEventListener(t, block, true));
  const block = (e: Event) => {
    const fresh = performance.now() - start > SAME_CLICK_MS;
    if (fresh && e.type.startsWith('pointer')) {
      return; // says nothing about the number of clicks
    }
    if (fresh && (e as MouseEvent).detail <= 1) {
      stop();
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'click') {
      swallowed();
    }
  };
  TYPES.forEach((t) => view.addEventListener(t, block, true));
  return stop;
}
