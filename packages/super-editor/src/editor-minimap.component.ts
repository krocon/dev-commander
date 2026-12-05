import { Component, ElementRef, computed, effect, input, output, viewChild } from '@angular/core';
import { ScrollbarStripe } from './ide-features';

@Component({
  selector: 'dc-editor-minimap',
  host: {
    class: 'dc-editor-minimap-host',
  },
  template: `
    <div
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
      <canvas #canvasEl class="mm-canvas" width="76" height="400" aria-hidden="true"></canvas>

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
  readonly lines = input<readonly string[]>([]);
  readonly totalLines = input<number>(1);
  readonly firstLine = input<number>(1);
  readonly visibleRows = input<number>(40);
  readonly stripes = input<readonly ScrollbarStripe[]>([]);
  readonly scrollToLine = output<number>();

  private readonly canvasRef = viewChild<ElementRef<HTMLCanvasElement>>('canvasEl');
  private dragging = false;

  readonly sliderTopPct = computed(() => {
    const total = Math.max(1, this.totalLines());
    return Math.min(92, Math.max(0, ((this.firstLine() - 1) / total) * 100));
  });

  readonly sliderHeightPct = computed(() => {
    const total = Math.max(1, this.totalLines());
    return Math.min(100, Math.max(6, (this.visibleRows() / total) * 100));
  });

  constructor() {
    effect(() => {
      const sampleLines = this.lines();
      const canvas = this.canvasRef()?.nativeElement;
      const isJsdom = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
      if (!canvas || isJsdom) {
        return;
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        return;
      }
      const width = canvas.width;
      const height = canvas.height;
      ctx.clearRect(0, 0, width, height);

      const style = typeof getComputedStyle === 'function' ? getComputedStyle(canvas) : null;
      const textColor =
        style?.getPropertyValue('--ed-gutter-fg').trim() || style?.color || 'GrayText';
      const accentColor = style?.getPropertyValue('--dc-accent').trim() || 'Highlight';
      const commentColor = style?.getPropertyValue('--syn-comment').trim() || textColor;

      const maxRender = Math.min(sampleLines.length, Math.floor(height / 3));
      for (let i = 0; i < maxRender; i += 1) {
        const line = sampleLines[i] ?? '';
        const trimmed = line.trim();
        if (!trimmed) {
          continue;
        }
        const indent = line.length - line.trimStart().length;
        const y = i * 3 + 2;
        const x = Math.min(width - 8, 4 + indent * 0.9);
        const len = Math.min(width - x - 4, trimmed.length * 0.72);
        if (
          trimmed.startsWith('// MARK:') ||
          trimmed.startsWith('#region') ||
          trimmed.startsWith('// ---')
        ) {
          ctx.fillStyle = accentColor;
          ctx.fillRect(x, y, Math.max(14, len), 2.5);
        } else if (
          trimmed.startsWith('//') ||
          trimmed.startsWith('#') ||
          trimmed.startsWith('/*')
        ) {
          ctx.fillStyle = commentColor;
          ctx.fillRect(x, y, Math.max(4, len), 1.5);
        } else {
          ctx.fillStyle = textColor;
          ctx.fillRect(x, y, Math.max(4, len), 1.6);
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
      Math.min(this.totalLines(), Math.round(ratio * this.totalLines()) + 1),
    );
    this.scrollToLine.emit(targetLine);
  }
}
