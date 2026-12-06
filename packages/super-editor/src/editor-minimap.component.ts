import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { ScrollbarStripe } from './ide-features';

@Component({
  selector: 'dc-editor-minimap',
  host: {
    class: 'dc-editor-minimap-host',
  },
  template: `
    <div
      #containerEl
      class="mm-container"
      role="slider"
      tabindex="0"
      aria-label="Code minimap navigation"
      aria-orientation="vertical"
      [attr.aria-valuemin]="1"
      [attr.aria-valuemax]="totalLines()"
      [attr.aria-valuenow]="firstLine()"
      (pointerdown)="onPointerDown($event)"
      (pointermove)="onPointerMove($event)"
      (pointerup)="onPointerUp($event)"
      (keydown)="onKeydown($event)"
    >
      <canvas #canvasEl class="mm-canvas" aria-hidden="true"></canvas>

      <div
        class="mm-slider"
        [style.top.%]="sliderTopPct()"
        [style.height.%]="sliderHeightPct()"
        aria-hidden="true"
      ></div>

      @for (stripe of stripes(); track $index) {
        <span
          class="mm-stripe"
          [attr.data-kind]="stripe.kind"
          [style.top.%]="stripe.positionRatio * 100"
          [title]="stripe.tooltip ?? stripe.kind + ' at line ' + stripe.lineNumber"
          aria-hidden="true"
        ></span>
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
      width: 82px;
      flex: 0 0 82px;
      height: 100%;
      background: var(--ed-bg);
      user-select: none;
    }

    .mm-container {
      position: relative;
      width: 100%;
      height: 100%;
      overflow: hidden;
      cursor: pointer;
    }

    .mm-container:focus-visible {
      outline: none;
      box-shadow: inset var(--dc-focus-ring);
    }

    .mm-canvas {
      display: block;
      width: 100%;
      height: 100%;
      pointer-events: none;
    }

    .mm-slider {
      position: absolute;
      left: 2px;
      right: 2px;
      border-radius: 4px;
      background: var(--ed-minimap-slider);
      border: 1px solid var(--dc-border-subtle);
      pointer-events: none;
      min-height: 16px;
      transition: background-color 140ms ease;
    }

    .mm-container:hover .mm-slider {
      background: var(--dc-bg-hover);
      opacity: 0.55;
    }

    .mm-stripe {
      position: absolute;
      right: 1px;
      width: 6px;
      height: 3px;
      border-radius: 1px;
      pointer-events: none;
    }

    .mm-stripe[data-kind='error'] {
      background: var(--dc-danger);
    }

    .mm-stripe[data-kind='warning'],
    .mm-stripe[data-kind='searchHit'] {
      background: var(--dc-warning);
    }

    .mm-stripe[data-kind='info'],
    .mm-stripe[data-kind='bookmark'],
    .mm-stripe[data-kind='vcsModified'] {
      background: var(--dc-accent);
    }

    .mm-stripe[data-kind='vcsAdded'] {
      background: var(--dc-success);
    }

    .mm-stripe[data-kind='vcsDeleted'] {
      background: var(--dc-danger);
    }
  `,
})
export class EditorMinimapComponent {
  private readonly destroyRef = inject(DestroyRef);

  readonly lines = input<readonly string[]>([]);
  readonly totalLines = input<number>(1);
  readonly firstLine = input<number>(1);
  readonly visibleRows = input<number>(40);
  readonly stripes = input<readonly ScrollbarStripe[]>([]);
  readonly scrollToLine = output<number>();

  private readonly containerRef = viewChild<ElementRef<HTMLElement>>('containerEl');
  private readonly canvasRef = viewChild<ElementRef<HTMLCanvasElement>>('canvasEl');
  private dragging = false;

  readonly canvasWidth = signal<number>(76);
  readonly canvasHeight = signal<number>(400);
  private readonly themeRevision = signal<number>(0);

  readonly sliderTopPct = computed(() => {
    const total = Math.max(1, this.totalLines());
    const heightPct = this.sliderHeightPct();
    const rawTop = ((this.firstLine() - 1) / total) * 100;
    return Math.min(Math.max(0, 100 - heightPct), Math.max(0, rawTop));
  });

  readonly sliderHeightPct = computed(() => {
    const total = Math.max(1, this.totalLines());
    return Math.min(100, Math.max(4, (this.visibleRows() / total) * 100));
  });

  constructor() {
    effect((onCleanup) => {
      const container = this.containerRef()?.nativeElement;
      if (!container || typeof ResizeObserver === 'undefined') {
        return;
      }
      const syncSize = (): void => {
        const rect = container.getBoundingClientRect();
        const nextW = Math.max(56, Math.round(rect.width || 76));
        const nextH = Math.max(160, Math.round(rect.height || 400));
        if (nextW !== this.canvasWidth()) {
          this.canvasWidth.set(nextW);
        }
        if (nextH !== this.canvasHeight()) {
          this.canvasHeight.set(nextH);
        }
      };
      syncSize();
      const observer = new ResizeObserver(() => syncSize());
      observer.observe(container);
      onCleanup(() => observer.disconnect());
    });

    if (typeof document !== 'undefined' && typeof MutationObserver !== 'undefined') {
      const root = document.documentElement;
      const themeObserver = new MutationObserver(() => {
        this.themeRevision.update((v) => v + 1);
      });
      themeObserver.observe(root, {
        attributes: true,
        attributeFilter: [
          'data-dc-theme',
          'data-theme',
          'data-ed-scheme',
          'data-ed-scheme-mode',
          'style',
          'class',
        ],
      });
      this.destroyRef.onDestroy(() => themeObserver.disconnect());
    }

    effect(() => {
      void this.themeRevision();
      const sampleLines = this.lines();
      const width = this.canvasWidth();
      const height = this.canvasHeight();
      const canvas = this.canvasRef()?.nativeElement;
      const isJsdom = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
      if (!canvas || isJsdom) {
        return;
      }
      if (canvas.width !== width) {
        canvas.width = width;
      }
      if (canvas.height !== height) {
        canvas.height = height;
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        return;
      }
      ctx.clearRect(0, 0, width, height);

      const count = sampleLines.length;
      if (count === 0) {
        return;
      }

      const style = typeof getComputedStyle === 'function' ? getComputedStyle(canvas) : null;
      const textColor =
        style?.getPropertyValue('--ed-gutter-fg').trim() || style?.color || 'GrayText';
      const accentColor = style?.getPropertyValue('--dc-accent').trim() || 'Highlight';
      const commentColor = style?.getPropertyValue('--syn-comment').trim() || textColor;

      // Scale proportionally over the ENTIRE file so 5,000+ lines map across the full canvas height.
      const usableHeight = Math.max(16, height - 4);
      const maxSlots = Math.max(1, Math.floor(usableHeight / 2));
      const renderSlots = Math.min(count, maxSlots);
      const naturalStep = Math.min(3, usableHeight / Math.max(1, count));
      const useProportional = count > Math.floor(usableHeight / 3);

      for (let slot = 0; slot < renderSlots; slot += 1) {
        const lineIdx = useProportional
          ? Math.min(count - 1, Math.floor((slot / renderSlots) * count))
          : slot;
        const line = sampleLines[lineIdx] ?? '';
        const trimmed = line.trim();
        if (!trimmed) {
          continue;
        }
        const indent = line.length - line.trimStart().length;
        const y = useProportional
          ? 2 + (slot / Math.max(1, renderSlots)) * usableHeight
          : 2 + slot * naturalStep;
        const x = Math.min(width - 8, 4 + indent * 0.75);
        const len = Math.min(width - x - 4, trimmed.length * 0.68);
        const barH = useProportional
          ? Math.max(1.2, Math.min(2.2, usableHeight / renderSlots))
          : 1.6;
        if (
          trimmed.startsWith('// MARK:') ||
          trimmed.startsWith('#region') ||
          trimmed.startsWith('// ---')
        ) {
          ctx.fillStyle = accentColor;
          ctx.fillRect(x, y, Math.max(14, len), Math.max(2, barH));
        } else if (
          trimmed.startsWith('//') ||
          trimmed.startsWith('#') ||
          trimmed.startsWith('/*')
        ) {
          ctx.fillStyle = commentColor;
          ctx.fillRect(x, y, Math.max(4, len), Math.max(1.1, barH * 0.9));
        } else {
          ctx.fillStyle = textColor;
          ctx.fillRect(x, y, Math.max(4, len), barH);
        }
      }
    });
  }

  onPointerDown(event: PointerEvent): void {
    const target = event.currentTarget as HTMLElement;
    if (typeof target.setPointerCapture === 'function') {
      target.setPointerCapture(event.pointerId);
    }
    this.dragging = true;
    this.emitLineForPointer(event);
  }

  onPointerMove(event: PointerEvent): void {
    if (!this.dragging) {
      return;
    }
    this.emitLineForPointer(event);
  }

  onPointerUp(event: PointerEvent): void {
    if (!this.dragging) {
      return;
    }
    this.dragging = false;
    const target = event.currentTarget as HTMLElement;
    if (typeof target.releasePointerCapture === 'function') {
      try {
        target.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore if capture already released.
      }
    }
  }

  onKeydown(event: KeyboardEvent): void {
    const step = Math.max(1, Math.floor(this.visibleRows() / 2));
    if (event.key === 'ArrowDown' || event.key === 'PageDown') {
      event.preventDefault();
      this.scrollToLine.emit(Math.min(this.totalLines(), this.firstLine() + step));
    } else if (event.key === 'ArrowUp' || event.key === 'PageUp') {
      event.preventDefault();
      this.scrollToLine.emit(Math.max(1, this.firstLine() - step));
    } else if (event.key === 'Home') {
      event.preventDefault();
      this.scrollToLine.emit(1);
    } else if (event.key === 'End') {
      event.preventDefault();
      this.scrollToLine.emit(this.totalLines());
    }
  }

  private emitLineForPointer(event: PointerEvent): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.height <= 0) {
      return;
    }
    const ratio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
    const targetLine = Math.max(
      1,
      Math.min(this.totalLines(), Math.round(ratio * (this.totalLines() - 1)) + 1),
    );
    this.scrollToLine.emit(targetLine);
  }
}
