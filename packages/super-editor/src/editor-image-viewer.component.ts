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
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  ImageAssetData,
  ImageAssetLoader,
  PreviewImageLoader,
  formatImageByteSize,
  imageFormatLabel,
} from './preview-images';

export type ImageBackdropMode = 'checkerboard' | 'light' | 'dark' | 'theme';

export interface EditorImageMetrics {
  readonly path: string | null;
  readonly formatLabel: string;
  readonly mime: string | null;
  readonly naturalWidth: number | null;
  readonly naturalHeight: number | null;
  readonly byteLen: number | null;
  readonly zoomPct: number;
  readonly fitMode: boolean;
}

const MIN_ZOOM_PCT = 10;
const MAX_ZOOM_PCT = 3200;
const ZOOM_STEPS = [10, 25, 50, 75, 100, 125, 150, 200, 300, 400, 600, 800, 1200, 1600, 2400, 3200];
const STAGE_PADDING_PX = 48;

let nextViewerInstanceId = 1;

function gcd(a: number, b: number): number {
  let x = Math.abs(Math.trunc(a));
  let y = Math.abs(Math.trunc(b));
  while (y !== 0) {
    const t = x % y;
    x = y;
    y = t;
  }
  return x || 1;
}

function formatAspectRatio(width: number | null, height: number | null): string | null {
  if (!width || !height || width <= 0 || height <= 0) {
    return null;
  }
  const d = gcd(width, height);
  const rw = Math.round(width / d);
  const rh = Math.round(height / d);
  if (rw > 32 || rh > 32) {
    return null;
  }
  return `${rw}:${rh}`;
}

function dataUrlToBlob(dataUrl: string, fallbackMime: string): Blob | null {
  if (typeof Blob === 'undefined' || typeof atob !== 'function') {
    return null;
  }
  const commaIdx = dataUrl.indexOf(',');
  if (commaIdx < 0) {
    return null;
  }
  const header = dataUrl.slice(0, commaIdx);
  const body = dataUrl.slice(commaIdx + 1);
  if (!/;base64$/i.test(header)) {
    return null;
  }
  const mimeMatch = /^data:([^;,]+)/i.exec(header);
  const mime = mimeMatch?.[1] || fallbackMime;
  try {
    const binary = atob(body);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new Blob([bytes], { type: mime });
  } catch {
    return null;
  }
}

function errorMessageOf(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message.trim();
  }
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const msg = (err as { readonly message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Could not load image file.';
}

@Component({
  selector: 'dc-editor-image-viewer',
  imports: [DcIconComponent],
  template: `
    <div class="img-viewer">
      <header class="img-header">
        <div class="img-title-group">
          <dc-icon name="file-image" [size]="14" tone="property" />
          <span class="img-title">{{ fileName() }}</span>
          <span class="img-format-badge">{{ formatLabel() }}</span>
        </div>

        <div
          #toolbarEl
          class="img-toolbar"
          role="toolbar"
          focusgroup="toolbar wrap"
          aria-label="Image viewer controls"
          [attr.aria-controls]="stageElementId"
        >
          <div class="img-group" role="group" aria-label="Zoom">
            <button
              type="button"
              class="img-icon-btn"
              aria-label="Zoom out"
              title="Zoom Out (-)"
              [attr.aria-disabled]="canZoomOut() ? null : 'true'"
              (click)="zoomOut()"
            >
              <dc-icon name="zoom-out" [size]="13" />
            </button>
            <span class="img-zoom-readout">{{ zoomReadout() }}</span>
            <button
              type="button"
              class="img-icon-btn"
              aria-label="Zoom in"
              title="Zoom In (+)"
              [attr.aria-disabled]="canZoomIn() ? null : 'true'"
              (click)="zoomIn()"
            >
              <dc-icon name="zoom-in" [size]="13" />
            </button>
            <button
              type="button"
              class="img-btn"
              aria-label="Fit image to view"
              title="Fit to View (0)"
              [attr.aria-pressed]="fitMode()"
              (click)="fitToView()"
            >
              <dc-icon name="maximize" [size]="12" />
              <span>Fit</span>
            </button>
            <button
              type="button"
              class="img-btn"
              aria-label="Actual size 100 percent"
              title="Actual Size 1:1 (1)"
              (click)="actualSize()"
            >
              <span>1:1</span>
            </button>
          </div>

          <span class="img-sep" role="separator" aria-orientation="vertical"></span>

          <div class="img-group" role="group" aria-label="Backdrop">
            @for (bg of backdrops; track bg.id) {
              <button
                type="button"
                class="img-btn"
                [attr.aria-pressed]="backdrop() === bg.id"
                (click)="backdrop.set(bg.id)"
              >
                {{ bg.label }}
              </button>
            }
          </div>

          <span class="img-sep" role="separator" aria-orientation="vertical"></span>

          <div class="img-group" role="group" aria-label="Display options">
            <button
              type="button"
              class="img-btn"
              title="Toggle crisp pixel rendering"
              [attr.aria-pressed]="pixelated()"
              (click)="pixelated.set(!pixelated())"
            >
              <span>Pixels</span>
            </button>
            <button
              type="button"
              class="img-btn"
              title="Toggle alignment grid overlay"
              [attr.aria-pressed]="showPixelGrid()"
              (click)="showPixelGrid.set(!showPixelGrid())"
            >
              <dc-icon name="layers" [size]="12" />
              <span>Grid</span>
            </button>
            <button
              type="button"
              class="img-btn"
              aria-label="Rotate 90 degrees clockwise"
              title="Rotate 90 deg (R)"
              (click)="rotateRight()"
            >
              <dc-icon name="refresh" [size]="12" />
              <span>90&deg;</span>
            </button>
          </div>

          <span class="img-sep" role="separator" aria-orientation="vertical"></span>

          <div class="img-group" role="group" aria-label="Image actions">
            <button
              type="button"
              class="img-btn"
              title="Reload image from disk"
              (click)="reloadImage()"
            >
              <dc-icon name="refresh" [size]="12" />
              <span>Reload</span>
            </button>
            <button
              type="button"
              class="img-btn"
              title="Copy image Data URI to clipboard"
              [attr.aria-disabled]="asset() ? null : 'true'"
              (click)="onCopyDataUri()"
            >
              <dc-icon [name]="copiedRecently() ? 'check' : 'copy'" [size]="12" />
              <span>Copy Data URI</span>
            </button>
          </div>
        </div>
      </header>

      <div
        #stageEl
        [id]="stageElementId"
        class="img-stage"
        tabindex="0"
        role="region"
        [attr.aria-label]="fileName() + ' image canvas'"
        [attr.data-backdrop]="backdrop()"
        [class.with-grid]="showPixelGrid()"
        [class.panning]="isPanning()"
        [class.fit-mode]="fitMode()"
        (wheel)="onStageWheel($event)"
        (dblclick)="fitToView()"
        (keydown)="onStageKeydown($event)"
        (pointerdown)="onStagePointerDown($event)"
        (pointermove)="onStagePointerMove($event)"
        (pointerup)="onStagePointerUp($event)"
        (pointercancel)="onStagePointerUp($event)"
      >
        @if (loading()) {
          <div class="img-state-card">
            <dc-icon name="spinner" [size]="18" [spin]="true" tone="accent" />
            <span>Loading {{ fileName() }}...</span>
          </div>
        } @else if (loadError(); as err) {
          <div class="img-state-card img-state-error" role="alert">
            <dc-icon name="warning" [size]="20" tone="warning" />
            <div class="img-state-copy">
              <strong class="img-state-title">Unable to display {{ fileName() }}</strong>
              <p class="img-state-detail">{{ err }}</p>
            </div>
            <button type="button" class="img-btn" (click)="reloadImage()">
              <dc-icon name="refresh" [size]="12" />
              <span>Retry</span>
            </button>
          </div>
        } @else if (decodeFailed()) {
          <div class="img-state-card img-state-error" role="alert">
            <dc-icon name="warning" [size]="20" tone="warning" />
            <div class="img-state-copy">
              <strong class="img-state-title">
                {{ formatLabel() }} decoding is not supported by this WebView
              </strong>
              <p class="img-state-detail">
                {{ fileName() }}
                @if (formattedSize()) {
                  <span>({{ formattedSize() }})</span>
                }
                could not be decoded inline by the current browser engine.
              </p>
            </div>
          </div>
        } @else if (renderUrl(); as src) {
          <div class="img-canvas-frame" [style.transform]="canvasTransform()">
            <img
              class="img-preview-img"
              [class.fit-contained]="fitMode() && rotationDeg() % 180 === 0"
              [class.pixelated]="pixelated()"
              [src]="src"
              [alt]="fileName()"
              draggable="false"
              (load)="onImageLoad($event)"
              (error)="onImageError()"
            />
          </div>
        }

        <div class="img-hud">
          <span>{{ formatLabel() }}</span>
          @if (dimensionsLabel(); as dims) {
            <span>{{ dims }}</span>
          }
          @if (aspectRatioLabel(); as ratio) {
            <span>{{ ratio }}</span>
          }
          @if (formattedSize(); as size) {
            <span>{{ size }}</span>
          }
          @if (rotationDeg() !== 0) {
            <span>{{ rotationDeg() }}&deg;</span>
          }
          @if (actionNotice(); as notice) {
            <span class="img-hud-notice">{{ notice }}</span>
          }
        </div>
      </div>

      <p class="img-sr-only" role="status" aria-live="polite">{{ statusAnnouncement() }}</p>
    </div>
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

    .img-viewer {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .img-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 6px 10px;
      padding: 5px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .img-title-group {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .img-title {
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      max-width: 240px;
    }

    .img-format-badge {
      display: inline-flex;
      align-items: center;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
      letter-spacing: 0.03em;
    }

    .img-toolbar,
    .img-group {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      flex-wrap: wrap;
    }

    .img-sep {
      display: inline-block;
      inline-size: 0;
      block-size: 16px;
      margin: 0 2px;
      border-inline-start: 1px solid var(--dc-border-subtle);
    }

    .img-btn,
    .img-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      min-block-size: 24px;
      min-inline-size: 24px;
      padding: 0 7px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-family: var(--dc-font-ui);
      cursor: pointer;
    }

    .img-icon-btn {
      padding: 0;
    }

    @media (pointer: coarse) {
      .img-btn,
      .img-icon-btn {
        min-block-size: 32px;
        min-inline-size: 32px;
      }
    }

    @media (hover: hover) {
      .img-btn:hover:not([aria-disabled='true']),
      .img-icon-btn:hover:not([aria-disabled='true']) {
        background: var(--dc-bg-hover);
      }
    }

    .img-btn[aria-pressed='true'],
    .img-icon-btn[aria-pressed='true'] {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      box-shadow: inset 0 0 0 1px var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .img-btn[aria-disabled='true'],
    .img-icon-btn[aria-disabled='true'] {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .img-btn:focus-visible,
    .img-icon-btn:focus-visible,
    .img-stage:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }

    @media (forced-colors: active) {
      .img-btn[aria-pressed='true'],
      .img-icon-btn[aria-pressed='true'] {
        border-color: Highlight;
        color: ButtonText;
      }
    }

    .img-zoom-readout {
      min-inline-size: 46px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .img-stage {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      align-items: center;
      justify-content: center;
      min-width: 0;
      min-height: 0;
      padding: 24px;
      overflow: hidden;
      cursor: grab;
      user-select: none;
    }

    .img-stage.panning {
      cursor: grabbing;
    }

    .img-stage[data-backdrop='checkerboard'] {
      background: repeating-conic-gradient(
          var(--dc-bg-surface-alt) 0% 25%,
          var(--dc-border-subtle) 0% 50%
        )
        50% / 16px 16px;
    }

    .img-stage[data-backdrop='light'] {
      color-scheme: light;
      background: Canvas;
    }

    .img-stage[data-backdrop='dark'] {
      color-scheme: dark;
      background: Canvas;
    }

    .img-stage[data-backdrop='theme'] {
      background: var(--ed-bg);
    }

    .img-stage.with-grid::after {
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

    .img-canvas-frame {
      display: flex;
      align-items: center;
      justify-content: center;
      max-width: 100%;
      max-height: 100%;
      transform-origin: center center;
      will-change: transform;
    }

    .img-preview-img {
      display: block;
      max-width: none;
      max-height: none;
      object-fit: contain;
      pointer-events: none;
      box-shadow: var(--dc-shadow);
    }

    .img-preview-img.fit-contained {
      max-width: 100%;
      max-height: 100%;
      width: auto;
      height: auto;
    }

    .img-preview-img.pixelated {
      image-rendering: pixelated;
    }

    .img-state-card {
      display: inline-flex;
      align-items: center;
      gap: 10px;
      max-width: 460px;
      padding: 12px 16px;
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      box-shadow: var(--dc-shadow);
      color: var(--dc-text);
      font-size: 12px;
      cursor: default;
    }

    .img-state-error {
      border-color: var(--dc-warning);
    }

    .img-state-copy {
      display: flex;
      flex-direction: column;
      gap: 3px;
      min-width: 0;
    }

    .img-state-title {
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .img-state-detail {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
      word-break: break-word;
    }

    .img-hud {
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

    .img-hud-notice {
      color: var(--dc-success);
      font-weight: 600;
    }

    .img-sr-only {
      position: absolute;
      clip-path: inset(50%);
      overflow: hidden;
      width: 1px;
      height: 1px;
      margin: -1px;
      padding: 0;
      border: 0;
      white-space: nowrap;
    }
  `,
})
export class EditorImageViewerComponent {
  private readonly destroyRef = inject(DestroyRef);
  private readonly toolbarRef = viewChild<ElementRef<HTMLElement>>('toolbarEl');
  private readonly stageRef = viewChild<ElementRef<HTMLElement>>('stageEl');

  readonly filePath = input<string | null>(null);
  readonly fileName = input<string>('image.png');
  readonly assetLoader = input<ImageAssetLoader | null>(null);
  readonly previewLoader = input<PreviewImageLoader | null>(null);
  readonly reloadNonce = input<number>(0);

  readonly metricsChange = output<EditorImageMetrics>();

  readonly stageElementId = `dc-image-stage-${nextViewerInstanceId++}`;

  readonly loading = signal<boolean>(false);
  readonly loadError = signal<string | null>(null);
  readonly decodeFailed = signal<boolean>(false);
  readonly asset = signal<ImageAssetData | null>(null);
  readonly renderUrl = signal<string | null>(null);

  readonly naturalWidth = signal<number | null>(null);
  readonly naturalHeight = signal<number | null>(null);
  readonly stageWidth = signal<number>(0);
  readonly stageHeight = signal<number>(0);

  readonly fitMode = signal<boolean>(true);
  readonly zoomPct = signal<number>(100);
  readonly panX = signal<number>(0);
  readonly panY = signal<number>(0);
  readonly rotationDeg = signal<number>(0);
  readonly backdrop = signal<ImageBackdropMode>('checkerboard');
  readonly pixelated = signal<boolean>(false);
  readonly showPixelGrid = signal<boolean>(false);
  readonly isPanning = signal<boolean>(false);
  readonly actionNotice = signal<string | null>(null);
  readonly statusAnnouncement = signal<string>('');
  readonly copiedRecently = signal<boolean>(false);

  private readonly manualReloadCount = signal<number>(0);
  private loadSeq = 0;
  private dragActive = false;
  private dragStartX = 0;
  private dragStartY = 0;
  private originPanX = 0;
  private originPanY = 0;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;

  readonly backdrops: readonly { readonly id: ImageBackdropMode; readonly label: string }[] = [
    { id: 'checkerboard', label: 'Checkerboard' },
    { id: 'light', label: 'Light' },
    { id: 'dark', label: 'Dark' },
    { id: 'theme', label: 'Theme' },
  ];

  readonly formatLabel = computed(() =>
    imageFormatLabel(this.filePath() ?? this.fileName(), this.asset()?.mime ?? null),
  );

  readonly formattedSize = computed(() => {
    const len = this.asset()?.byteLen ?? null;
    return len !== null && len > 0 ? formatImageByteSize(len) : '';
  });

  readonly dimensionsLabel = computed(() => {
    const w = this.naturalWidth();
    const h = this.naturalHeight();
    return w && h ? `${w} x ${h} px` : null;
  });

  readonly aspectRatioLabel = computed(() =>
    formatAspectRatio(this.naturalWidth(), this.naturalHeight()),
  );

  readonly effectiveZoomPct = computed(() => {
    if (!this.fitMode()) {
      return this.zoomPct();
    }
    const nw = this.naturalWidth();
    const nh = this.naturalHeight();
    const sw = this.stageWidth();
    const sh = this.stageHeight();
    if (!nw || !nh || sw <= STAGE_PADDING_PX || sh <= STAGE_PADDING_PX) {
      return 100;
    }
    const swapped = this.rotationDeg() % 180 !== 0;
    const rotW = swapped ? nh : nw;
    const rotH = swapped ? nw : nh;
    const availW = Math.max(1, sw - STAGE_PADDING_PX);
    const availH = Math.max(1, sh - STAGE_PADDING_PX);
    const ratio = Math.min(1, availW / rotW, availH / rotH);
    return Math.max(MIN_ZOOM_PCT, Math.round(ratio * 100));
  });

  readonly zoomReadout = computed(() =>
    this.fitMode() ? `${this.effectiveZoomPct()}%` : `${this.zoomPct()}%`,
  );

  readonly canZoomIn = computed(() => this.effectiveZoomPct() < MAX_ZOOM_PCT);
  readonly canZoomOut = computed(() => this.effectiveZoomPct() > MIN_ZOOM_PCT);

  readonly canvasTransform = computed(() => {
    const rot = this.rotationDeg();
    if (this.fitMode()) {
      if (rot % 180 === 0) {
        return rot === 0 ? 'none' : `rotate(${rot}deg)`;
      }
      const scale = this.effectiveZoomPct() / 100;
      return `scale(${scale}) rotate(${rot}deg)`;
    }
    const scale = this.zoomPct() / 100;
    return `translate(${this.panX()}px, ${this.panY()}px) scale(${scale}) rotate(${rot}deg)`;
  });

  readonly metrics = computed<EditorImageMetrics>(() => ({
    path: this.filePath(),
    formatLabel: this.formatLabel(),
    mime: this.asset()?.mime ?? null,
    naturalWidth: this.naturalWidth(),
    naturalHeight: this.naturalHeight(),
    byteLen: this.asset()?.byteLen ?? null,
    zoomPct: this.effectiveZoomPct(),
    fitMode: this.fitMode(),
  }));

  constructor() {
    // Load the image whenever path, loader, or reload triggers change.
    effect(() => {
      const path = this.filePath();
      const loader = this.assetLoader();
      const preview = this.previewLoader();
      // Track reload triggers.
      this.reloadNonce();
      this.manualReloadCount();
      void this.loadAsset(path, loader, preview);
    });

    // Convert loaded data URLs to revocable Blob URLs when supported, keeping memory clean.
    effect((onCleanup) => {
      const current = this.asset();
      if (!current) {
        this.renderUrl.set(null);
        return;
      }
      if (typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function') {
        const blob = dataUrlToBlob(current.dataUrl, current.mime);
        if (blob) {
          const objectUrl = URL.createObjectURL(blob);
          this.renderUrl.set(objectUrl);
          onCleanup(() => {
            if (typeof URL.revokeObjectURL === 'function') {
              URL.revokeObjectURL(objectUrl);
            }
          });
          return;
        }
      }
      this.renderUrl.set(current.dataUrl);
    });

    // Emit live metrics to host editor & IDE status bar.
    effect(() => {
      this.metricsChange.emit(this.metrics());
    });

    // Track stage dimensions for accurate Fit zoom calculation.
    effect((onCleanup) => {
      const stage = this.stageRef()?.nativeElement;
      if (!stage) {
        return;
      }
      const syncSize = (): void => {
        const rect = stage.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) {
          this.stageWidth.set(Math.round(rect.width));
          this.stageHeight.set(Math.round(rect.height));
        }
      };
      syncSize();
      if (typeof ResizeObserver === 'undefined') {
        return;
      }
      const obs = new ResizeObserver(() => syncSize());
      obs.observe(stage);
      onCleanup(() => obs.disconnect());
    });

    // Roving-tabindex fallback for browsers without native `focusgroup` support.
    effect((onCleanup) => {
      const bar = this.toolbarRef()?.nativeElement;
      if (!bar || typeof HTMLElement === 'undefined' || 'focusGroup' in HTMLElement.prototype) {
        return;
      }
      const getButtons = (): HTMLButtonElement[] =>
        Array.from(bar.querySelectorAll<HTMLButtonElement>('button'));
      const initButtons = getButtons();
      initButtons.forEach((btn, idx) => {
        btn.tabIndex = idx === 0 ? 0 : -1;
      });
      const onFocusIn = (event: FocusEvent): void => {
        const target = event.target as HTMLButtonElement | null;
        const buttons = getButtons();
        if (target && buttons.includes(target)) {
          buttons.forEach((btn) => {
            btn.tabIndex = btn === target ? 0 : -1;
          });
        }
      };
      const onKeyDown = (event: KeyboardEvent): void => {
        const buttons = getButtons();
        const active = document.activeElement as HTMLButtonElement | null;
        const idx = active ? buttons.indexOf(active) : -1;
        if (idx < 0 || buttons.length === 0) {
          return;
        }
        const rtl =
          typeof getComputedStyle === 'function' && getComputedStyle(bar).direction === 'rtl';
        let nextIdx: number | null = null;
        if (event.key === 'ArrowRight') {
          nextIdx = (idx + (rtl ? -1 : 1) + buttons.length) % buttons.length;
        } else if (event.key === 'ArrowLeft') {
          nextIdx = (idx + (rtl ? 1 : -1) + buttons.length) % buttons.length;
        } else if (event.key === 'Home') {
          nextIdx = 0;
        } else if (event.key === 'End') {
          nextIdx = buttons.length - 1;
        }
        if (nextIdx !== null) {
          event.preventDefault();
          buttons[nextIdx]?.focus();
        }
      };
      bar.addEventListener('focusin', onFocusIn);
      bar.addEventListener('keydown', onKeyDown);
      onCleanup(() => {
        bar.removeEventListener('focusin', onFocusIn);
        bar.removeEventListener('keydown', onKeyDown);
      });
    });

    this.destroyRef.onDestroy(() => {
      this.loadSeq += 1;
      if (this.noticeTimer !== null) {
        clearTimeout(this.noticeTimer);
        this.noticeTimer = null;
      }
    });
  }

  reloadImage(): void {
    this.manualReloadCount.update((n) => n + 1);
    this.flashNotice('Reloaded', 'Image reloaded');
  }

  zoomIn(): void {
    if (!this.canZoomIn()) {
      return;
    }
    const base = this.effectiveZoomPct();
    const next = ZOOM_STEPS.find((step) => step > base) ?? MAX_ZOOM_PCT;
    this.fitMode.set(false);
    this.zoomPct.set(Math.min(MAX_ZOOM_PCT, next));
  }

  zoomOut(): void {
    if (!this.canZoomOut()) {
      return;
    }
    const base = this.effectiveZoomPct();
    let prev = MIN_ZOOM_PCT;
    for (const step of ZOOM_STEPS) {
      if (step < base) {
        prev = step;
      }
    }
    this.fitMode.set(false);
    this.zoomPct.set(Math.max(MIN_ZOOM_PCT, prev));
  }

  fitToView(): void {
    this.fitMode.set(true);
    this.zoomPct.set(100);
    this.panX.set(0);
    this.panY.set(0);
  }

  actualSize(): void {
    this.fitMode.set(false);
    this.zoomPct.set(100);
    this.panX.set(0);
    this.panY.set(0);
  }

  rotateRight(): void {
    this.rotationDeg.update((deg) => (deg + 90) % 360);
  }

  onImageLoad(event: Event): void {
    const img = event.target as HTMLImageElement | null;
    if (!img) {
      return;
    }
    this.decodeFailed.set(false);
    if (img.naturalWidth > 0 && img.naturalHeight > 0) {
      this.naturalWidth.set(img.naturalWidth);
      this.naturalHeight.set(img.naturalHeight);
    }
  }

  onImageError(): void {
    if (this.renderUrl()) {
      this.decodeFailed.set(true);
    }
  }

  onStageWheel(event: WheelEvent): void {
    event.preventDefault();
    if (event.deltaY < 0) {
      this.zoomIn();
    } else if (event.deltaY > 0) {
      this.zoomOut();
    }
  }

  onStageKeydown(event: KeyboardEvent): void {
    if (event.key === '+' || event.key === '=') {
      event.preventDefault();
      this.zoomIn();
    } else if (event.key === '-' || event.key === '_') {
      event.preventDefault();
      this.zoomOut();
    } else if (event.key === '0') {
      event.preventDefault();
      this.fitToView();
    } else if (event.key === '1') {
      event.preventDefault();
      this.actualSize();
    } else if (event.key === 'r' || event.key === 'R') {
      event.preventDefault();
      this.rotateRight();
    } else if (!this.fitMode() && event.key === 'ArrowLeft') {
      event.preventDefault();
      this.panX.update((x) => x + 40);
    } else if (!this.fitMode() && event.key === 'ArrowRight') {
      event.preventDefault();
      this.panX.update((x) => x - 40);
    } else if (!this.fitMode() && event.key === 'ArrowUp') {
      event.preventDefault();
      this.panY.update((y) => y + 40);
    } else if (!this.fitMode() && event.key === 'ArrowDown') {
      event.preventDefault();
      this.panY.update((y) => y - 40);
    }
  }

  onStagePointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !this.renderUrl()) {
      return;
    }
    this.dragActive = true;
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
    if (!this.dragActive) {
      return;
    }
    const dx = event.clientX - this.dragStartX;
    const dy = event.clientY - this.dragStartY;
    if (!this.isPanning()) {
      if (Math.abs(dx) < 3 && Math.abs(dy) < 3) {
        return;
      }
      if (this.fitMode()) {
        this.zoomPct.set(this.effectiveZoomPct());
        this.fitMode.set(false);
      }
      this.isPanning.set(true);
    }
    this.panX.set(Math.round(this.originPanX + dx));
    this.panY.set(Math.round(this.originPanY + dy));
  }

  onStagePointerUp(event: PointerEvent): void {
    if (!this.dragActive) {
      return;
    }
    this.dragActive = false;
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

  async onCopyDataUri(): Promise<void> {
    const current = this.asset();
    if (!current) {
      return;
    }
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(current.dataUrl);
        this.copiedRecently.set(true);
        this.flashNotice('Copied Data URI', 'Copied Data URI to clipboard');
        return;
      } catch {
        this.copiedRecently.set(false);
        this.flashNotice('Copy failed', 'Failed to copy Data URI');
        return;
      }
    }
    this.copiedRecently.set(false);
    this.flashNotice('Clipboard unavailable', 'Clipboard is unavailable');
  }

  private async loadAsset(
    path: string | null,
    assetLoader: ImageAssetLoader | null,
    previewLoader: PreviewImageLoader | null,
  ): Promise<void> {
    const seq = ++this.loadSeq;
    this.fitMode.set(true);
    this.zoomPct.set(100);
    this.panX.set(0);
    this.panY.set(0);
    this.rotationDeg.set(0);
    this.naturalWidth.set(null);
    this.naturalHeight.set(null);
    this.decodeFailed.set(false);
    this.loadError.set(null);

    if (!path) {
      this.asset.set(null);
      this.loading.set(false);
      this.loadError.set('Image buffer has no associated file path.');
      return;
    }

    this.loading.set(true);
    try {
      let loaded: ImageAssetData | null = null;
      if (assetLoader) {
        loaded = await assetLoader(path);
      } else if (previewLoader) {
        const dataUrl = await previewLoader(path);
        if (dataUrl) {
          const mimeMatch = /^data:(image\/[a-z0-9.+-]+);/i.exec(dataUrl);
          loaded = {
            dataUrl,
            mime: mimeMatch?.[1] ?? 'image/png',
            byteLen: 0,
          };
        }
      } else {
        throw new Error('No image loader is available in this runtime.');
      }

      if (seq !== this.loadSeq) {
        return;
      }
      if (!loaded || !/^data:image\//i.test(loaded.dataUrl)) {
        this.asset.set(null);
        this.loadError.set('File is not a supported image format.');
      } else {
        this.asset.set(loaded);
        this.loadError.set(null);
      }
    } catch (err) {
      if (seq !== this.loadSeq) {
        return;
      }
      this.asset.set(null);
      this.loadError.set(errorMessageOf(err));
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  private flashNotice(message: string, announcement = message): void {
    this.actionNotice.set(message);
    this.statusAnnouncement.set(announcement);
    if (this.noticeTimer !== null) {
      clearTimeout(this.noticeTimer);
    }
    this.noticeTimer = setTimeout(() => {
      this.noticeTimer = null;
      this.actionNotice.set(null);
      this.copiedRecently.set(false);
    }, 2400);
  }
}
