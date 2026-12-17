import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent, onGlobalPointerDown } from '@dev-commander/ui-kit';
import { clampOverlayPosition } from './editor-wrap-layout';

export interface ActiveColorPickerRequest {
  readonly lineNumber: number;
  readonly startCol: number;
  readonly endCol: number;
  readonly hex: string;
  readonly raw: string;
  readonly anchorLeftPx?: number;
  readonly anchorTopPx?: number;
}

type ColorOutputFormat = 'hex' | 'rgb' | 'hsl';

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  const full =
    clean.length === 3
      ? clean
          .split('')
          .map((c) => c + c)
          .join('')
      : clean.slice(0, 6);
  const r = Number.parseInt(full.slice(0, 2), 16) || 0;
  const g = Number.parseInt(full.slice(2, 4), 16) || 0;
  const b = Number.parseInt(full.slice(4, 6), 16) || 0;
  return [r, g, b];
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case rn:
        h = (gn - bn) / d + (gn < bn ? 6 : 0);
        break;
      case gn:
        h = (bn - rn) / d + 2;
        break;
      default:
        h = (rn - gn) / d + 4;
        break;
    }
    h /= 6;
  }
  return [Math.round(h * 360), Math.round(s * 100), Math.round(l * 100)];
}

@Component({
  selector: 'dc-editor-color-picker',
  imports: [DcIconComponent],
  host: {
    '(document:keydown.escape)': 'onGlobalEscape($event)',
  },
  template: `
    <div
      #popoverEl
      class="cp-popover"
      role="dialog"
      aria-label="Inline CSS color picker"
      [style.left.px]="position().leftPx"
      [style.top.px]="position().topPx"
      (keydown.escape)="onGlobalEscape($event)"
    >
      <header class="cp-header">
        <span class="cp-title">
          <dc-icon name="palette" [size]="13" tone="accent" />
          <span>Color Picker</span>
        </span>
        <button
          type="button"
          class="cp-close"
          aria-label="Close color picker"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>

      <div class="cp-body">
        <label class="cp-picker-row">
          <input
            #colorInput
            type="color"
            class="cp-color-input"
            aria-label="Choose color"
            [value]="draftHex()"
            (input)="onColorInput($event)"
          />
          <code class="cp-preview-code">{{ formattedValue() }}</code>
        </label>

        <div class="cp-formats" role="group" aria-label="Color output format">
          <button
            type="button"
            class="cp-fmt-btn"
            [class.active]="format() === 'hex'"
            (click)="format.set('hex')"
          >
            HEX
          </button>
          <button
            type="button"
            class="cp-fmt-btn"
            [class.active]="format() === 'rgb'"
            (click)="format.set('rgb')"
          >
            RGB
          </button>
          <button
            type="button"
            class="cp-fmt-btn"
            [class.active]="format() === 'hsl'"
            (click)="format.set('hsl')"
          >
            HSL
          </button>
        </div>

        <div class="cp-actions">
          <button type="button" class="cp-btn" (click)="closed.emit()">Cancel</button>
          <button type="button" class="cp-btn cp-btn-primary" (click)="apply()">Apply</button>
        </div>
      </div>
    </div>
  `,
  styles: `
    .cp-popover {
      position: absolute;
      z-index: 48;
      width: 224px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .cp-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .cp-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
    }

    .cp-close {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      padding: 2px;
    }

    .cp-body {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px;
    }

    .cp-picker-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .cp-color-input {
      width: 36px;
      height: 28px;
      padding: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: transparent;
      cursor: pointer;
    }

    .cp-preview-code {
      flex: 1;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .cp-formats {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
      gap: 4px;
    }

    .cp-fmt-btn,
    .cp-btn {
      padding: 3px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .cp-fmt-btn.active,
    .cp-btn-primary {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .cp-actions {
      display: flex;
      justify-content: flex-end;
      gap: 6px;
    }
  `,
})
export class EditorColorPickerComponent {
  readonly request = input.required<ActiveColorPickerRequest>();
  readonly anchorLeft = input<number>(84);
  readonly anchorTop = input<number>(28);
  readonly lineHeightPx = input<number>(20);
  readonly containerWidth = input<number>(800);
  readonly containerHeight = input<number>(500);
  readonly applied = output<{
    readonly request: ActiveColorPickerRequest;
    readonly value: string;
  }>();
  readonly closed = output<void>();

  readonly customHex = signal<string | null>(null);
  readonly format = signal<ColorOutputFormat>('hex');
  private readonly popoverRef = viewChild<ElementRef<HTMLElement>>('popoverEl');
  private readonly colorInputRef = viewChild<ElementRef<HTMLInputElement>>('colorInput');

  readonly draftHex = computed(() => this.customHex() ?? this.request().hex);

  readonly position = computed(() => {
    const req = this.request();
    return clampOverlayPosition(
      req.anchorLeftPx ?? this.anchorLeft(),
      req.anchorTopPx ?? this.anchorTop(),
      this.lineHeightPx(),
      228,
      152,
      this.containerWidth(),
      this.containerHeight(),
    );
  });

  readonly formattedValue = computed(() => {
    const hex = this.draftHex();
    if (this.format() === 'hex') {
      return hex;
    }
    const [r, g, b] = hexToRgb(hex);
    if (this.format() === 'rgb') {
      return `rgb(${r}, ${g}, ${b})`;
    }
    const [h, s, l] = rgbToHsl(r, g, b);
    return `hsl(${h}, ${s}%, ${l}%)`;
  });

  constructor() {
    onGlobalPointerDown((event) => this.onDocumentPointerDown(event));
    effect(() => {
      // Reset custom selection whenever a different swatch is opened.
      const req = this.request();
      void req.lineNumber;
      void req.startCol;
      void req.hex;
      this.customHex.set(null);
      const rawLower = req.raw.toLowerCase();
      if (rawLower.startsWith('rgb(')) {
        this.format.set('rgb');
      } else if (rawLower.startsWith('hsl(')) {
        this.format.set('hsl');
      } else {
        this.format.set('hex');
      }
      queueMicrotask(() => this.colorInputRef()?.nativeElement.focus());
    });
  }

  onGlobalEscape(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.closed.emit();
  }

  onDocumentPointerDown(event: Event): void {
    const target = event.target;
    const popover = this.popoverRef()?.nativeElement;
    if (target instanceof Node && popover?.contains(target)) {
      return;
    }
    if (target instanceof Element && target.closest('.se-color-swatch')) {
      return;
    }
    this.closed.emit();
  }

  onColorInput(event: Event): void {
    this.customHex.set((event.target as HTMLInputElement).value.toLowerCase());
  }

  apply(): void {
    this.applied.emit({ request: this.request(), value: this.formattedValue() });
  }
}
