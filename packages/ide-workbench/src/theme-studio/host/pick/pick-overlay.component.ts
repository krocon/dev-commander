import {
  Component,
  computed,
  DestroyRef,
  DOCUMENT,
  effect,
  ElementRef,
  inject,
  InjectionToken,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import {
  DcIconComponent,
  I18nService,
  THEME_TOKENS,
  eventToStroke,
  normalizeChord,
} from '@dev-commander/ui-kit';
import { StudioLabels } from '../../shared/studio-labels';
import { DcSwatchComponent } from '../../shared/swatch.component';
import { PickItem, PickMode } from '../../theme-studio.models';
import { STUDIO_FRAME } from '../studio-frame';
import { realProbeDom, removeProbe } from './probe-dom';
import { PickResult, probeAt, ProbeCache, ProbeDom } from './token-probe';

/** The browser behind the pointer (tests replace it). */
export const PICK_DOM = new InjectionToken<(doc: Document, tokens: readonly string[]) => ProbeDom>(
  'PICK_DOM',
  { providedIn: 'root', factory: () => realProbeDom },
);

interface Size {
  readonly width: number;
  readonly height: number;
}
interface Spot {
  readonly result: PickResult;
  readonly x: number;
  readonly y: number;
}

/** Where a look takes longer than this, some times, it waits until the mouse rests. */
const SLOW_MS = 8;
const SLOW_LOOKS = 3;
const REST_MS = 40;

/** So much turning of the wheel chooses the next row (a trackpad sends many small steps). */
const WHEEL_STEP = 100;

const WIDTH = 320;
const ROW = 38;

/** Below right of the pointer; on the other side where there is no room. */
export function placeCallout(
  x: number,
  y: number,
  size: Size,
  view: Size,
): { x: number; y: number } {
  const right = x + 14;
  const below = y + 18;
  return {
    x: Math.max(4, right + size.width <= view.width ? right : x - 14 - size.width),
    y: Math.max(4, below + size.height <= view.height ? below : y - 18 - size.height),
  };
}

function sameColors(a: readonly PickItem[], b: readonly PickItem[]): boolean {
  return a.length === b.length && a.every((x, i) => x.token === b[i].token && x.role === b[i].role);
}

/** Still the same element with the same colors: the chosen row stays chosen. */
function sameSpot(a: Spot | null, b: Spot | null): boolean {
  return (
    a !== null &&
    b !== null &&
    a.result.target === b.result.target &&
    sameColors(a.result.items, b.result.items)
  );
}

/** Mouse events the app must not see while the pointer is on. */
const BLOCKED = [
  'pointerdown',
  'pointerup',
  'mousedown',
  'mouseup',
  'click',
  'auxclick',
  'dblclick',
  'contextmenu',
  'dragstart',
  'wheel',
  'touchstart',
] as const;

/**
 * The color pointer over the app: a callout names the colors under
 * the mouse; a click keeps the spot and makes its rows buttons. It lies above everything,
 * takes all clicks and keys, and reads computed styles only. Its own look is fixed, so
 * it is readable over any draft.
 */
@Component({
  selector: 'dc-pick-overlay',
  imports: [DcIconComponent, DcSwatchComponent],
  template: `
    @if (inside() && seconds() === 0) {
      @if (hoverBox(); as b) {
        <div class="frame" [style]="b"></div>
      }
      @if (heldBox(); as b) {
        <div class="frame held" [style]="b"></div>
      }
      @if (callout(); as c) {
        <div class="callout" [style.transform]="c.transform">
          @for (r of c.rows; track $index) {
            @if (c.held) {
              <button
                type="button"
                tabindex="-1"
                [attr.data-index]="$index"
                [attr.data-token]="r.token"
                [disabled]="r.disabled"
                [attr.aria-pressed]="$index === selected()"
              >
                <dc-swatch [color]="r.value" />
                <span class="text">
                  <span class="name">{{ r.label }}</span>
                  <span class="detail">{{ r.detail }}</span>
                </span>
                <span class="value">{{ r.value }}</span>
              </button>
            } @else {
              <div
                class="row"
                [attr.data-index]="$index"
                [attr.data-token]="r.token"
                [class.off]="r.disabled"
                [class.aim]="mode() === 'color' && $index === aim()"
              >
                <dc-swatch [color]="r.value" />
                <span class="text">
                  <span class="name">{{ r.label }}</span>
                  <span class="detail">{{ r.detail }}</span>
                </span>
                <span class="value">{{ r.value }}</span>
              </div>
            }
          }
        </div>
      }
    }
    <div class="hint" role="status" [class.low]="hintLow()">
      <dc-icon [name]="mode() === 'color' ? 'eyedropper' : 'locate'" [size]="16" />
      {{ hint() }}
    </div>
  `,
  styles: `
    :host {
      position: fixed;
      z-index: 2147483000;
      inset: 0;
      display: block;
      width: 100%;
      height: 100%;
      margin: 0;
      padding: 0;
      background: none;
      border: 0;
      overflow: hidden;
      color: #f2f2f2;
      font: 12px/1.35 var(--dc-font-ui);
      cursor: crosshair;

      &.through {
        pointer-events: none;
      }
    }

    .frame {
      position: absolute;
      top: 0;
      left: 0;
      border: 1px dashed #fff;
      outline: 1px dashed #000;
      pointer-events: none;

      &.held {
        border-style: solid;
        outline-style: solid;
      }
    }

    .callout {
      position: absolute;
      top: 0;
      left: 0;
      width: 320px;
      padding: 5px;
      background: #262626;
      border: 1px solid #6b6b6b;
      border-radius: 7px;
      box-shadow: 0 6px 20px rgb(0 0 0 / 35%);
      pointer-events: auto;
    }

    .row,
    button {
      display: grid;
      grid-template-columns: 24px minmax(0, 1fr) auto;
      gap: 8px;
      align-items: center;
      width: 100%;
      height: 38px;
      padding: 0 5px;
      color: inherit;
      font: inherit;
      text-align: left;
      background: none;
      border: 0;
      border-radius: 4px;
    }

    button {
      cursor: pointer;

      &:hover:not(:disabled, [aria-pressed='true']) {
        background: #3d3d3d;
      }

      &[aria-pressed='true'] {
        background: #2f5fb8;

        .detail,
        .value {
          color: inherit;
        }
      }

      &:disabled {
        cursor: default;
      }
    }

    .aim {
      background: #2f5fb8;

      .detail,
      .value {
        color: inherit;
      }
    }

    .off,
    button:disabled {
      .name {
        color: #a8a8a8;
        font-style: italic;
      }
    }

    .text {
      display: grid;
    }

    .name,
    .detail {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .detail {
      color: #b4b4b4;
      font-size: 11px;
    }

    dc-swatch {
      width: 24px;
      height: 24px;
    }

    .value {
      max-width: 12ch;
      overflow: hidden;
      color: #b4b4b4;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .hint {
      position: absolute;
      top: 12px;
      left: 50%;
      max-width: calc(100% - 24px);
      padding: 6px 14px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      background: #262626;
      border: 1px solid #6b6b6b;
      border-radius: 999px;
      transform: translateX(-50%);
      pointer-events: none;

      &.low {
        top: auto;
        bottom: 12px;
      }

      dc-icon {
        margin-right: 6px;
        vertical-align: -3px;
      }
    }
  `,
  host: { popover: 'manual', '[class.through]': 'through()' },
})
export class PickOverlayComponent {
  readonly mode = input.required<PickMode>();
  /** Countdown: until 0 the app works as always. */
  readonly seconds = input(0);
  /** The token in the studio's editor. */
  readonly editing = input<string | null>(null);
  /** The shortcut that switches the pointer. */
  readonly shortcut = input<string | null>(null);
  /** Name of the Alt key. */
  readonly alt = input('Alt');
  /** Counts up when the app shows other colors. */
  readonly shown = input(0);
  readonly picked = output<{ readonly items: readonly PickItem[]; readonly selected: number }>();
  readonly stopped = output<void>();

  private readonly doc = inject(DOCUMENT);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly frame = inject(STUDIO_FRAME);
  private readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);
  private readonly tokens = THEME_TOKENS.map(({ name }) => name);
  private readonly dom = inject(PICK_DOM)(this.doc, this.tokens);
  private readonly cache: ProbeCache = new WeakMap();

  private readonly altHeld = signal(false);
  protected readonly through = computed(() => this.seconds() > 0 || this.altHeld());
  protected readonly inside = signal(true);
  private readonly point = signal<{ x: number; y: number } | null>(null);
  private readonly hover = signal<Spot | null>(null);
  private readonly held = signal<Spot | null>(null);
  private readonly chosen = signal(0);
  /** Eyedropper: the row a click takes. */
  protected readonly aim = signal(0);
  private wheel = 0;
  private framePending = false;
  private onCallout = false;
  /** A button went down while the pointer was on. */
  private pressed = false;
  private slowLooks = 0;
  private rest: ReturnType<typeof setTimeout> | undefined;
  private destroyed = false;

  protected readonly selected = computed(() => {
    const items = this.held()?.result.items ?? [];
    const editing = this.editing();
    const i = editing === null ? -1 : items.findIndex((it) => it.token === editing);
    return i >= 0 && items[this.chosen()]?.token !== editing ? i : this.chosen();
  });

  protected readonly callout = computed(() => {
    const held = this.held();
    const spot = held ?? this.hover();
    if (!spot || spot.result.items.length === 0) {
      return null;
    }
    const items = spot.result.items;
    const size = { width: WIDTH, height: items.length * ROW + 10 };
    const at = placeCallout(spot.x, spot.y, size, this.view());
    return {
      held: held !== null,
      transform: `translate(${at.x}px, ${at.y}px)`,
      rows: items.map((i) => ({
        ...this.labels.item(i),
        token: i.token,
        value: i.value,
        // the eyedropper takes any color, the pointer only those of the scheme
        disabled: i.token === null && this.mode() !== 'color',
      })),
    };
  });

  protected readonly hoverBox = computed(() => {
    const target = this.hover()?.result.target;
    return target && target !== this.held()?.result.target ? this.box(target) : null;
  });
  protected readonly heldBox = computed(() => {
    const target = this.held()?.result.target;
    return target ? this.box(target) : null;
  });

  protected readonly hintLow = computed(() => {
    const p = this.point();
    return p !== null && p.y < 80 && Math.abs(p.x - this.view().width / 2) < 320;
  });
  protected readonly hint = computed(() => {
    if (this.seconds() > 0) {
      return this.i18n.t('themeStudio.hostCountdown', { seconds: this.seconds() });
    }
    return this.mode() === 'color'
      ? this.i18n.t('themeStudio.hostEyedropper')
      : this.i18n.t('themeStudio.hostPointer', { alt: this.alt() });
  });

  constructor() {
    const view = this.doc.defaultView!;
    const move = (e: Event) => this.onMove(e as PointerEvent);
    const block = (e: Event) => this.onMouse(e as MouseEvent);
    const down = (e: KeyboardEvent) => this.onKey(e);
    const up = (e: KeyboardEvent) => e.key === 'Alt' && this.altHeld.set(false);
    const blur = () => this.altHeld.set(false);
    const leave = () => this.inside.set(false);
    // window, capture: before every handler of the app
    view.addEventListener('pointermove', move, true);
    BLOCKED.forEach((t) => view.addEventListener(t, block, { capture: true, passive: false }));
    view.addEventListener('keydown', down, true);
    view.addEventListener('keyup', up, true);
    view.addEventListener('blur', blur);
    this.doc.documentElement.addEventListener('mouseleave', leave);
    inject(DestroyRef).onDestroy(() => {
      this.destroyed = true;
      clearTimeout(this.rest);
      view.removeEventListener('pointermove', move, true);
      BLOCKED.forEach((t) => view.removeEventListener(t, block, true));
      view.removeEventListener('keydown', down, true);
      view.removeEventListener('keyup', up, true);
      view.removeEventListener('blur', blur);
      this.doc.documentElement.removeEventListener('mouseleave', leave);
      removeProbe(this.doc);
    });
    // the draft changed: the values in the callout follow it
    effect(() => {
      this.shown();
      untracked(() => this.look());
    });
    effect(() => {
      if (this.seconds() === 0) {
        untracked(() => this.raise());
      }
    });
    // the countdown is over, or Alt changed what is under the mouse
    effect(() => {
      this.through();
      untracked(() => this.look());
    });
  }

  /**
   * Above everything, also above an open dialog: outside of the topmost modal dialog nothing gets
   * the mouse, so the overlay moves into it.
   */
  private raise(): void {
    const host = this.host.nativeElement as HTMLElement & { showPopover?: () => void };
    const { width, height } = this.view();
    const hit = this.doc.elementFromPoint?.(width / 2, height / 2);
    const dialog = hit?.closest('dialog[open]') ?? this.doc.querySelector('dialog[open]');
    const parent = dialog ?? this.doc.body;
    parent.append(host);
    // the app is zoomed as a whole, and its dialogs with it
    host.style.zoom = dialog ? 'calc(1 / var(--dc-ui-zoom, 1))' : '';
    if (typeof host.showPopover === 'function') {
      host.showPopover();
    }
  }

  private view(): Size {
    const { innerWidth: width, innerHeight: height } = this.doc.defaultView!;
    return { width, height };
  }

  private box(target: Element): Record<string, string> {
    const r = this.dom.rect(target);
    return {
      transform: `translate(${r.left}px, ${r.top}px)`,
      width: `${r.right - r.left}px`,
      height: `${r.bottom - r.top}px`,
    };
  }

  private onMove(e: PointerEvent): void {
    this.point.set({ x: e.clientX, y: e.clientY });
    this.inside.set(true);
    this.onCallout = (e.target as Element).closest?.('.callout') != null;
    this.look();
  }

  /** Looks at the spot under the mouse (and the kept one) with the next frame. */
  private look(): void {
    if (this.framePending) {
      return;
    }
    if (this.slowLooks >= SLOW_LOOKS) {
      clearTimeout(this.rest);
      this.rest = setTimeout(() => this.lookNow(), REST_MS);
    } else {
      this.lookNow();
    }
  }

  private lookNow(): void {
    this.framePending = true;
    this.frame(() => {
      this.framePending = false;
      const p = this.point();
      if (this.destroyed || this.seconds() > 0 || !p) {
        return;
      }
      if (!this.host.nativeElement.isConnected) {
        this.raise(); // the dialog it was in is gone
      }
      const next = this.onCallout ? null : this.probe(p.x, p.y);
      if (!sameSpot(next, this.hover())) {
        this.aim.set(0);
        this.wheel = 0;
      }
      this.hover.set(next);
      const held = this.held();
      if (held) {
        const again = this.probe(held.x, held.y);
        // the area is still there, or the list drew it anew: only its values may be new
        const old = held.result;
        if (
          again &&
          (again.result.target === old.target ||
            (!old.target.isConnected && sameColors(again.result.items, old.items)))
        ) {
          this.held.set(again);
        }
      }
    });
  }

  private probe(x: number, y: number): Spot | null {
    const start = performance.now();
    const own = this.host.nativeElement;
    const result = probeAt(
      this.dom,
      x,
      y,
      this.tokens,
      (el) => own.contains(el),
      this.cache,
      this.mode() === 'color',
    );
    const took = performance.now() - start;
    own.dataset['probeMs'] = took.toFixed(2);
    this.slowLooks = Math.max(
      0,
      Math.min(2 * SLOW_LOOKS, this.slowLooks + (took > SLOW_MS ? 1 : -1)),
    );
    return result && { result, x, y };
  }

  private onMouse(e: MouseEvent): void {
    if (this.seconds() > 0) {
      return;
    }
    if (e.type === 'pointerdown') {
      this.pressed = true;
    } else if (!this.pressed && (e.type === 'pointerup' || e.type === 'mouseup')) {
      return; // the end of a drag that began before the pointer was on
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'wheel') {
      this.onWheel((e as WheelEvent).deltaY);
    }
    if (e.type !== 'click') {
      return;
    }
    this.pressed = false;
    const row = (e.target as Element).closest?.('[data-index]');
    const held = this.held();
    if (held && row && this.host.nativeElement.contains(row)) {
      this.choose(held, Number((row as HTMLElement).dataset['index']));
      return;
    }
    if ((e.target as Element).closest?.('.callout')) {
      return;
    }
    this.point.set({ x: e.clientX, y: e.clientY });
    const spot = this.probe(e.clientX, e.clientY);
    if (spot && spot.result.items.length > 0) {
      const aim = sameSpot(spot, this.hover()) ? this.aim() : 0;
      this.held.set(spot);
      this.choose(spot, this.mode() === 'color' ? aim : spot.result.selected);
    }
  }

  private onWheel(delta: number): void {
    this.wheel += delta || 0;
    if (Math.abs(this.wheel) >= WHEEL_STEP) {
      this.moveAim(Math.sign(this.wheel));
      this.wheel = 0;
    }
  }

  private moveAim(by: number): void {
    const count = this.hover()?.result.items.length ?? 0;
    this.aim.update((i) => Math.max(0, Math.min(count - 1, i + by)));
  }

  private choose(spot: Spot, index: number): void {
    const item = spot.result.items[index];
    if (!item || (item.token === null && this.mode() !== 'color' && index !== 0)) {
      return;
    }
    this.chosen.set(index);
    this.picked.emit({ items: spot.result.items, selected: index });
  }

  private onKey(e: KeyboardEvent): void {
    if (this.seconds() > 0) {
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.key === 'Alt') {
      this.altHeld.set(true);
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      this.moveAim(e.key === 'ArrowUp' ? -1 : 1);
    } else if (!e.repeat && (e.key === 'Escape' || this.isShortcut(e))) {
      this.stopped.emit();
    }
  }
  private isShortcut(e: KeyboardEvent): boolean {
    const shortcut = this.shortcut();
    return shortcut !== null && normalizeChord(shortcut) === eventToStroke(e);
  }
}
