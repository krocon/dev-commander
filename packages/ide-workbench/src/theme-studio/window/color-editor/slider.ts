/** What the sliders of the color editor share (APG slider): dragging and keys. */

/** Keeps the pointer until it is released: `live` for each move, one `commit` at the end. */
export function drag(
  start: PointerEvent,
  el: HTMLElement,
  at: (x: number, y: number, step: 'live' | 'commit') => void,
): void {
  if (start.button !== 0) {
    return;
  }
  start.preventDefault(); // no text selection ...
  el.focus(); // ... but the keys go on from here
  el.setPointerCapture?.(start.pointerId);
  const box = el.getBoundingClientRect();
  const unit = (v: number) => Math.min(1, Math.max(0, v || 0));
  const report = (e: PointerEvent, step: 'live' | 'commit') =>
    at(unit((e.clientX - box.left) / box.width), unit((e.clientY - box.top) / box.height), step);
  let last = start;
  const move = (e: PointerEvent) => {
    last = e;
    report(e, 'live');
  };
  const end = (e: PointerEvent) => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', end);
    el.removeEventListener('pointercancel', end);
    report(e.type === 'pointercancel' ? last : e, 'commit');
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', end);
  el.addEventListener('pointercancel', end);
  report(start, 'live');
}

/** Steps of a key: +-1, with Shift +-10; Home/End = -+Infinity. `null`: not a slider key. */
export function keyStep(e: KeyboardEvent): { x: number; y: number } | null {
  if (e.metaKey || e.ctrlKey || e.altKey) {
    return null;
  }
  const n = e.shiftKey ? 10 : 1;
  switch (e.key) {
    case 'ArrowLeft':
      return { x: -n, y: 0 };
    case 'ArrowRight':
      return { x: n, y: 0 };
    case 'ArrowDown':
      return { x: 0, y: -n };
    case 'ArrowUp':
      return { x: 0, y: n };
    case 'PageDown':
      return { x: 0, y: -10 };
    case 'PageUp':
      return { x: 0, y: 10 };
    case 'Home':
      return { x: -Infinity, y: 0 };
    case 'End':
      return { x: Infinity, y: 0 };
    default:
      return null;
  }
}

/**
 * A held key is one step for undo: `live` while it is down, `commit` when it goes up or
 * the focus goes away.
 */
export class KeyHold<T> {
  private last: { readonly value: T } | null = null;
  constructor(private readonly report: (move: Move<T>) => void) {}

  press(value: T): void {
    this.last = { value };
    this.report({ value, step: 'live' });
  }

  release(): void {
    const last = this.last;
    this.last = null;
    if (last) {
      this.report({ value: last.value, step: 'commit' });
    }
  }
}

export interface Move<T> {
  readonly value: T;
  readonly step: 'live' | 'commit';
}
