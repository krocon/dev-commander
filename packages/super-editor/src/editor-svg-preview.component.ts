import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';

export type SvgPreviewMode = 'source' | 'split' | 'preview';
export type SvgBackdropMode = 'checkerboard' | 'light' | 'dark' | 'theme';

export interface SvgInspectionMetrics {
  readonly valid: boolean;
  readonly viewBox: string;
  readonly width: string;
  readonly height: string;
  readonly elementCount: number;
  readonly byteSize: number;
}

const MIN_ZOOM_PCT = 25;
const MAX_ZOOM_PCT = 1600;
const ZOOM_STEPS = [25, 50, 75, 100, 150, 200, 300, 400, 600, 800, 1200, 1600];

const UNSAFE_TAG_BLOCKS = [
  /<script\b[^>]*>[\s\S]*?<\/script\s*>/gi,
  /<script\b[^>]*\/\s*>/gi,
  /<foreignObject\b[^>]*>[\s\S]*?<\/foreignObject\s*>/gi,
  /<foreignObject\b[^>]*\/\s*>/gi,
  /<iframe\b[^>]*>[\s\S]*?<\/iframe\s*>/gi,
  /<iframe\b[^>]*\/\s*>/gi,
  /<object\b[^>]*>[\s\S]*?<\/object\s*>/gi,
  /<embed\b[^>]*\/?>/gi,
];

const SVG_SHAPE_TAG_RE = /<(?:path|circle|rect|line|polyline|polygon|ellipse|text|use|image|g)\b/gi;

/**
 * Strictly sanitizes raw SVG markup before encoding into a safe `<img [src]>` URI.
 * Never mounts raw SVG markup directly into the DOM.
 */
export function sanitizeSvgSource(raw: string): string {
  let clean = raw.trim();
  if (!clean) {
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"></svg>';
  }

  for (const pattern of UNSAFE_TAG_BLOCKS) {
    clean = clean.replace(pattern, '');
  }

  // Strip inline event handlers (onload, onclick, onmouseover, etc.)
  clean = clean.replace(/\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '');

  // Neutralize javascript:, vbscript:, and data:text/html links in href / xlink:href
  clean = clean.replace(
    /\s+(?:xlink:)?href\s*=\s*(?:"\s*(?:javascript|vbscript|data:text\/html)[^"]*"|'\s*(?:javascript|vbscript|data:text\/html)[^']*')/gi,
    '',
  );

  // Ensure root <svg> has the standard SVG XML namespace so <img> renders reliably
  if (/<svg\b/i.test(clean) && !/<svg\b[^>]*\bxmlns\s*=/i.test(clean)) {
    clean = clean.replace(/<svg\b/i, '<svg xmlns="http://www.w3.org/2000/svg"');
  }

  if (!/<svg\b/i.test(clean)) {
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"></svg>';
  }

  return clean;
}

export function buildSvgDataUri(raw: string): string {
  const sanitized = sanitizeSvgSource(raw);
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(sanitized)}`;
}

export function inspectSvgSource(raw: string): SvgInspectionMetrics {
  const trimmed = raw.trim();
  const valid = /<svg\b[\s\S]*<\/svg\s*>/i.test(trimmed) || /<svg\b[^>]*\/\s*>/i.test(trimmed);
  const openTagMatch = /<svg\b([^>]*)>/i.exec(trimmed);
  const attrs = openTagMatch?.[1] ?? '';
  const viewBox = /\bviewBox\s*=\s*["']([^"']+)["']/i.exec(attrs)?.[1]?.trim() ?? 'auto';
  const width = /\bwidth\s*=\s*["']([^"']+)["']/i.exec(attrs)?.[1]?.trim() ?? 'auto';
  const height = /\bheight\s*=\s*["']([^"']+)["']/i.exec(attrs)?.[1]?.trim() ?? 'auto';
  const matches = trimmed.match(SVG_SHAPE_TAG_RE);
  const byteSize =
    typeof TextEncoder !== 'undefined' ? new TextEncoder().encode(raw).length : raw.length;
  return {
    valid,
    viewBox,
    width,
    height,
    elementCount: matches ? matches.length : 0,
    byteSize,
  };
}

export function formatSvgSource(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    return '';
  }
  const normalized = trimmed.replace(/>\s+</g, '>\n<');
  const lines = normalized.split('\n');
  let depth = 0;
  const formatted: string[] = [];

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) {
      continue;
    }
    const isClosing = /^<\//.test(line);
    const isSelfClosing = /\/>$/.test(line) || /^<[?!]/.test(line);
    const opensAndCloses = /^<([A-Za-z_][\w:.-]*)\b[^>]*>.*<\/\1\s*>$/.test(line);

    if (isClosing) {
      depth = Math.max(0, depth - 1);
    }
    formatted.push(`${'  '.repeat(depth)}${line}`);
    if (!isClosing && !isSelfClosing && !opensAndCloses && /^<[A-Za-z_]/.test(line)) {
      depth += 1;
    }
  }
  return `${formatted.join('\n')}\n`;
}

export function optimizeSvgSource(raw: string): {
  readonly optimized: string;
  readonly savedBytes: number;
} {
  const originalBytes =
    typeof TextEncoder !== 'undefined' ? new TextEncoder().encode(raw).length : raw.length;

  let out = raw
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/<metadata\b[^>]*>[\s\S]*?<\/metadata\s*>/gi, '')
    .replace(/>\s+</g, '><')
    .replace(/\s{2,}/g, ' ')
    .replace(/\s+\/>/g, '/>')
    .replace(/\s+>/g, '>')
    .trim();

  if (out.length === 0) {
    out = raw.trim();
  }

  const nextBytes =
    typeof TextEncoder !== 'undefined' ? new TextEncoder().encode(out).length : out.length;
  return {
    optimized: out,
    savedBytes: Math.max(0, originalBytes - nextBytes),
  };
}

@Component({
  selector: 'dc-editor-svg-preview',
  imports: [DcIconComponent],
  template: `
    <section class="svg-studio" aria-label="SVG Visual Preview and Inspector">
      <header class="svg-toolbar">
        <div class="svg-toolbar-group">
          <span class="svg-title">
            <dc-icon name="file-image" [size]="13" tone="accent" />
            <span>{{ fileName() }}</span>
          </span>

          @if (!embedded()) {
            <div class="svg-seg" role="tablist" aria-label="SVG editor view mode">
              @for (m of viewModes; track m.id) {
                <button
                  type="button"
                  role="tab"
                  class="svg-btn"
                  [class.active]="mode() === m.id"
                  [attr.aria-selected]="mode() === m.id"
                  (click)="mode.set(m.id)"
                >
                  {{ m.label }}
                </button>
              }
            </div>
          }
        </div>

        <div class="svg-toolbar-group" role="toolbar" aria-label="SVG zoom and backdrop controls">
          <button
            type="button"
            class="svg-icon-btn"
            aria-label="Zoom out SVG"
            title="Zoom Out"
            [disabled]="zoomPct() <= minZoom"
            (click)="zoomOut()"
          >
            <dc-icon name="zoom-out" [size]="13" />
          </button>
          <span class="svg-zoom-readout" aria-live="polite">{{ zoomPct() }}%</span>
          <button
            type="button"
            class="svg-icon-btn"
            aria-label="Zoom in SVG"
            title="Zoom In"
            [disabled]="zoomPct() >= maxZoom"
            (click)="zoomIn()"
          >
            <dc-icon name="zoom-in" [size]="13" />
          </button>
          <button
            type="button"
            class="svg-btn"
            aria-label="Fit SVG to view"
            title="Reset Zoom & Pan (Fit)"
            (click)="fitToView()"
          >
            <dc-icon name="maximize" [size]="12" />
            <span>Fit</span>
          </button>

          <div class="svg-seg" role="group" aria-label="Preview backdrop">
            @for (bg of backdrops; track bg.id) {
              <button
                type="button"
                class="svg-btn"
                [class.active]="backdrop() === bg.id"
                [attr.aria-pressed]="backdrop() === bg.id"
                (click)="backdrop.set(bg.id)"
              >
                {{ bg.label }}
              </button>
            }
          </div>

          <button
            type="button"
            class="svg-btn"
            [class.active]="showPixelGrid()"
            [attr.aria-pressed]="showPixelGrid()"
            title="Toggle pixel grid overlay"
            (click)="showPixelGrid.set(!showPixelGrid())"
          >
            <dc-icon name="layers" [size]="12" />
            <span>Grid</span>
          </button>
        </div>

        <div class="svg-toolbar-group" role="toolbar" aria-label="SVG formatting and export">
          <button
            type="button"
            class="svg-btn"
            title="Pretty-print SVG XML"
            (click)="onFormatSvg()"
          >
            <dc-icon name="wand" [size]="12" tone="accent" />
            <span>Format SVG</span>
          </button>
          <button
            type="button"
            class="svg-btn"
            title="Strip comments and redundant whitespace"
            (click)="onOptimizeSvg()"
          >
            <dc-icon name="sparkles" [size]="12" tone="accent" />
            <span>Optimize SVG</span>
          </button>
          <button
            type="button"
            class="svg-btn"
            title="Copy sanitized data:image/svg+xml URI"
            (click)="onCopyDataUri()"
          >
            <dc-icon [name]="actionNotice() === 'Copied Data URI' ? 'check' : 'copy'" [size]="12" />
            <span>Copy Data URI</span>
          </button>
        </div>
      </header>

      <div class="svg-body" [class.split]="!embedded() && mode() === 'split'">
        @if (!embedded() && (mode() === 'source' || mode() === 'split')) {
          <textarea
            class="svg-source-editor"
            spellcheck="false"
            aria-label="SVG source markup"
            [value]="source()"
            (input)="onSourceEdit($event)"
          ></textarea>
        }

        @if (embedded() || mode() === 'split' || mode() === 'preview') {
          <div
            class="svg-stage"
            [attr.data-backdrop]="backdrop()"
            [class.with-grid]="showPixelGrid()"
            [class.panning]="isPanning()"
            (wheel)="onStageWheel($event)"
            (pointerdown)="onStagePointerDown($event)"
            (pointermove)="onStagePointerMove($event)"
            (pointerup)="onStagePointerUp($event)"
          >
            @if (metrics().valid) {
              <div class="svg-canvas-frame" [style.transform]="canvasTransform()">
                <img
                  class="svg-preview-img"
                  [src]="safeDataUri()"
                  [alt]="fileName() + ' SVG preview'"
                  draggable="false"
                />
              </div>
            } @else {
              <div class="svg-invalid" role="status">
                <dc-icon name="warning" [size]="18" tone="warning" />
                <span>Invalid or incomplete &lt;svg&gt; document.</span>
              </div>
            }

            <div class="svg-hud" role="status" aria-label="SVG metrics">
              <span>viewBox: {{ metrics().viewBox }}</span>
              <span>Size: {{ metrics().width }} x {{ metrics().height }}</span>
              <span>Elements: {{ metrics().elementCount }}</span>
              <span>{{ metrics().byteSize }} B</span>
              @if (actionNotice(); as notice) {
                <span class="svg-hud-notice">{{ notice }}</span>
              }
            </div>
          </div>
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      background: var(--ed-bg);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
    }

    .svg-studio {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .svg-toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .svg-toolbar-group,
    .svg-seg {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      flex-wrap: wrap;
    }

    .svg-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-size: 12px;
      font-weight: 600;
      margin-right: 4px;
    }

    .svg-btn,
    .svg-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      height: 22px;
      padding: 0 7px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-family: var(--dc-font-ui);
      cursor: pointer;
    }

    .svg-icon-btn {
      width: 24px;
      padding: 0;
    }

    .svg-btn:hover:not(:disabled),
    .svg-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .svg-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .svg-btn:disabled,
    .svg-icon-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .svg-btn:focus-visible,
    .svg-icon-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .svg-zoom-readout {
      min-width: 42px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .svg-body {
      flex: 1 1 auto;
      display: flex;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .svg-body.split .svg-source-editor,
    .svg-body.split .svg-stage {
      flex: 1 1 50%;
    }

    .svg-source-editor {
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      border: 0;
      border-right: 1px solid var(--dc-border-subtle);
      padding: 10px 12px;
      resize: none;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      line-height: 1.5;
    }

    .svg-stage {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      align-items: center;
      justify-content: center;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
      cursor: grab;
      user-select: none;
    }

    .svg-stage.panning {
      cursor: grabbing;
    }

    .svg-stage[data-backdrop='checkerboard'] {
      background: repeating-conic-gradient(
          var(--dc-bg-surface-alt) 0% 25%,
          var(--dc-border-subtle) 0% 50%
        )
        50% / 16px 16px;
    }

    .svg-stage[data-backdrop='light'] {
      color-scheme: light;
      background: Canvas;
    }

    .svg-stage[data-backdrop='dark'] {
      color-scheme: dark;
      background: Canvas;
    }

    .svg-stage[data-backdrop='theme'] {
      background: var(--ed-bg);
    }

    .svg-stage.with-grid::after {
      content: '';
      position: absolute;
      inset: 0;
      pointer-events: none;
      background-image:
        linear-gradient(to right, var(--dc-border-subtle) 1px, transparent 1px),
        linear-gradient(to bottom, var(--dc-border-subtle) 1px, transparent 1px);
      background-size: 16px 16px;
      opacity: 0.65;
    }

    .svg-canvas-frame {
      display: flex;
      align-items: center;
      justify-content: center;
      transform-origin: center center;
      will-change: transform;
    }

    .svg-preview-img {
      display: block;
      max-width: 75%;
      max-height: 75%;
      min-width: 64px;
      min-height: 64px;
      object-fit: contain;
      pointer-events: none;
    }

    .svg-invalid {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      padding: 10px 14px;
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-warning);
      color: var(--dc-text);
      font-size: 12px;
    }

    .svg-hud {
      position: absolute;
      left: 10px;
      bottom: 10px;
      display: inline-flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 10px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      box-shadow: var(--dc-shadow);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      pointer-events: none;
    }

    .svg-hud-notice {
      color: var(--dc-success);
      font-weight: 600;
    }
  `,
})
export class EditorSvgPreviewComponent {
  private readonly destroyRef = inject(DestroyRef);

  readonly source = input.required<string>();
  readonly fileName = input<string>('graphic.svg');
  readonly mode = model<SvgPreviewMode>('split');
  readonly embedded = input<boolean>(false);
  readonly sourceChange = output<string>();

  readonly minZoom = MIN_ZOOM_PCT;
  readonly maxZoom = MAX_ZOOM_PCT;
  readonly zoomPct = signal<number>(100);
  readonly panX = signal<number>(0);
  readonly panY = signal<number>(0);
  readonly backdrop = signal<SvgBackdropMode>('checkerboard');
  readonly showPixelGrid = signal<boolean>(false);
  readonly isPanning = signal<boolean>(false);
  readonly actionNotice = signal<string | null>(null);

  readonly viewModes: readonly { readonly id: SvgPreviewMode; readonly label: string }[] = [
    { id: 'source', label: 'Source' },
    { id: 'split', label: 'Split' },
    { id: 'preview', label: 'Preview' },
  ];

  readonly backdrops: readonly { readonly id: SvgBackdropMode; readonly label: string }[] = [
    { id: 'checkerboard', label: 'Checkerboard' },
    { id: 'light', label: 'Light' },
    { id: 'dark', label: 'Dark' },
    { id: 'theme', label: 'Theme' },
  ];

  readonly metrics = computed<SvgInspectionMetrics>(() => inspectSvgSource(this.source()));
  readonly sanitizedMarkup = computed<string>(() => sanitizeSvgSource(this.source()));
  readonly rawDataUri = computed<string>(() => buildSvgDataUri(this.source()));
  readonly safeDataUri = signal<string>('');
  readonly canvasTransform = computed(
    () => `translate(${this.panX()}px, ${this.panY()}px) scale(${this.zoomPct() / 100})`,
  );

  private dragStartX = 0;
  private dragStartY = 0;
  private originPanX = 0;
  private originPanY = 0;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    effect((onCleanup) => {
      const sanitized = this.sanitizedMarkup();
      if (
        typeof URL !== 'undefined' &&
        typeof URL.createObjectURL === 'function' &&
        typeof Blob !== 'undefined'
      ) {
        const blobUrl = URL.createObjectURL(
          new Blob([sanitized], { type: 'image/svg+xml;charset=utf-8' }),
        );
        this.safeDataUri.set(blobUrl);
        onCleanup(() => {
          if (typeof URL.revokeObjectURL === 'function') {
            URL.revokeObjectURL(blobUrl);
          }
        });
      } else {
        this.safeDataUri.set(this.rawDataUri());
      }
    });

    this.destroyRef.onDestroy(() => {
      if (this.noticeTimer !== null) {
        clearTimeout(this.noticeTimer);
      }
    });
  }

  zoomIn(): void {
    const cur = this.zoomPct();
    const next = ZOOM_STEPS.find((step) => step > cur) ?? MAX_ZOOM_PCT;
    this.zoomPct.set(Math.min(MAX_ZOOM_PCT, next));
  }

  zoomOut(): void {
    const cur = this.zoomPct();
    let prev = MIN_ZOOM_PCT;
    for (const step of ZOOM_STEPS) {
      if (step < cur) {
        prev = step;
      }
    }
    this.zoomPct.set(Math.max(MIN_ZOOM_PCT, prev));
  }

  fitToView(): void {
    this.zoomPct.set(100);
    this.panX.set(0);
    this.panY.set(0);
  }

  onStageWheel(event: WheelEvent): void {
    event.preventDefault();
    if (event.deltaY < 0) {
      this.zoomIn();
    } else if (event.deltaY > 0) {
      this.zoomOut();
    }
  }

  onStagePointerDown(event: PointerEvent): void {
    if (event.button !== 0) {
      return;
    }
    this.isPanning.set(true);
    this.dragStartX = event.clientX;
    this.dragStartY = event.clientY;
    this.originPanX = this.panX();
    this.originPanY = this.panY();
    const el = event.currentTarget as HTMLElement | null;
    if (el && typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in synthetic test environments.
      }
    }
  }

  onStagePointerMove(event: PointerEvent): void {
    if (!this.isPanning()) {
      return;
    }
    this.panX.set(Math.round(this.originPanX + (event.clientX - this.dragStartX)));
    this.panY.set(Math.round(this.originPanY + (event.clientY - this.dragStartY)));
  }

  onStagePointerUp(event: PointerEvent): void {
    if (!this.isPanning()) {
      return;
    }
    this.isPanning.set(false);
    const el = event.currentTarget as HTMLElement | null;
    if (el && typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore in synthetic test environments.
      }
    }
  }

  onSourceEdit(event: Event): void {
    this.sourceChange.emit((event.target as HTMLTextAreaElement).value);
  }

  onFormatSvg(): void {
    const formatted = formatSvgSource(this.source());
    if (formatted && formatted !== this.source()) {
      this.sourceChange.emit(formatted);
    }
    this.flashNotice('Formatted SVG');
  }

  onOptimizeSvg(): void {
    const { optimized, savedBytes } = optimizeSvgSource(this.source());
    if (optimized && optimized !== this.source()) {
      this.sourceChange.emit(optimized);
    }
    this.flashNotice(savedBytes > 0 ? `Saved ${savedBytes} B` : 'Already compact');
  }

  async onCopyDataUri(): Promise<void> {
    const uri = this.rawDataUri();
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(uri);
      } catch {
        // Ignore permission failures in headless browsers.
      }
    }
    this.flashNotice('Copied Data URI');
  }

  private flashNotice(message: string): void {
    this.actionNotice.set(message);
    if (this.noticeTimer !== null) {
      clearTimeout(this.noticeTimer);
    }
    this.noticeTimer = setTimeout(() => {
      this.noticeTimer = null;
      this.actionNotice.set(null);
    }, 2400);
  }
}
