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
import type { HighlightSpan, LanguageId, TokenKind } from './editor-backend.models';
import { highlightLineInMemory } from './in-memory/in-memory-syntax.helper';
import { ScrollbarStripe } from './ide-features';

export type MinimapTokenKind = TokenKind | 'todo' | 'accent';

export interface MinimapSegment {
  readonly startCol: number;
  readonly endCol: number;
  readonly kind: MinimapTokenKind;
}

export interface MinimapPalette {
  readonly keyword: string;
  readonly string: string;
  readonly number: string;
  readonly type: string;
  readonly function: string;
  readonly property: string;
  readonly comment: string;
  readonly operator: string;
  readonly plain: string;
  readonly todo: string;
  readonly accent: string;
}

const MINIMAP_TODO_RE = /\b(?:TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?(?:\s*:|\s|$|\*\/|-->)/;

export function resolveMinimapPalette(style: CSSStyleDeclaration | null): MinimapPalette {
  const readVar = (name: string, fallback: string): string => {
    const val = style?.getPropertyValue(name).trim();
    return val || fallback;
  };
  const plain = readVar('--ed-text', readVar('--ed-gutter-fg', style?.color || 'GrayText'));
  const accent = readVar('--dc-accent', 'Highlight');
  return {
    keyword: readVar('--syn-keyword', accent),
    string: readVar('--syn-string', plain),
    number: readVar('--syn-number', plain),
    type: readVar('--syn-type', plain),
    function: readVar('--syn-function', accent),
    property: readVar('--syn-property', plain),
    comment: readVar('--syn-comment', plain),
    operator: readVar('--syn-operator', plain),
    plain,
    todo: readVar('--ed-token-todo', accent),
    accent,
  };
}

function splitNonWhitespaceSegments(
  line: string,
  rangeStart: number,
  rangeEnd: number,
  kind: MinimapTokenKind,
  out: MinimapSegment[],
): void {
  let cursor = rangeStart;
  while (cursor < rangeEnd) {
    while (cursor < rangeEnd && /\s/.test(line[cursor] ?? '')) {
      cursor += 1;
    }
    const segStart = cursor;
    while (cursor < rangeEnd && !/\s/.test(line[cursor] ?? '')) {
      cursor += 1;
    }
    if (cursor > segStart) {
      out.push({ startCol: segStart, endCol: cursor, kind });
    }
  }
}

/**
 * Produces syntax-colored minimap token segments for a single line, tracking multi-line
 * block comments (`/* ... *\/`), section markers, and TODO comments.
 */
export function computeMinimapLineSegments(
  line: string,
  language: LanguageId,
  inBlockComment = false,
): { readonly segments: readonly MinimapSegment[]; readonly nextInBlockComment: boolean } {
  const len = line.length;
  if (len === 0) {
    return { segments: [], nextInBlockComment: inBlockComment };
  }
  const trimmed = line.trim();
  if (!trimmed) {
    return { segments: [], nextInBlockComment: inBlockComment };
  }

  const segments: MinimapSegment[] = [];
  const supportsBlockComment =
    language !== 'markdown' &&
    language !== 'yaml' &&
    language !== 'toml' &&
    language !== 'shell' &&
    language !== 'dockerfile' &&
    language !== 'http' &&
    language !== 'plainText';

  // Prominent explicit section markers (`// MARK:`, `#region`)
  if (trimmed.startsWith('// MARK:') || trimmed.startsWith('#region')) {
    const startCol = line.length - line.trimStart().length;
    segments.push({ startCol, endCol: len, kind: 'accent' });
    return { segments, nextInBlockComment: inBlockComment };
  }

  let codeStart = 0;
  let nextInBlock = inBlockComment;

  if (supportsBlockComment && inBlockComment) {
    const closeIdx = line.indexOf('*/');
    if (closeIdx < 0) {
      const kind: MinimapTokenKind = MINIMAP_TODO_RE.test(line) ? 'todo' : 'comment';
      splitNonWhitespaceSegments(line, 0, len, kind, segments);
      return { segments, nextInBlockComment: true };
    }
    const commentEnd = closeIdx + 2;
    const kind: MinimapTokenKind = MINIMAP_TODO_RE.test(line.slice(0, commentEnd))
      ? 'todo'
      : 'comment';
    splitNonWhitespaceSegments(line, 0, commentEnd, kind, segments);
    codeStart = commentEnd;
    nextInBlock = false;
  }

  const tail = codeStart > 0 ? line.slice(codeStart) : line;
  if (!tail.trim()) {
    return { segments, nextInBlockComment: nextInBlock };
  }

  // Handle block comment openings on this line
  let codeEnd = len;
  let trailingCommentStart: number | null = null;
  if (supportsBlockComment) {
    const openRel = tail.indexOf('/*');
    const lineCommentRel = tail.indexOf('//');
    if (openRel >= 0 && (lineCommentRel < 0 || openRel < lineCommentRel)) {
      const openAbs = codeStart + openRel;
      const closeAbs = line.indexOf('*/', openAbs + 2);
      if (closeAbs < 0) {
        codeEnd = openAbs;
        trailingCommentStart = openAbs;
        nextInBlock = true;
      } else {
        // Inline `/* ... */` block comment on same line: highlight prefix code, comment, and suffix
        const beforeSlice = line.slice(codeStart, openAbs);
        if (beforeSlice.trim()) {
          appendHighlightedCodeSegments(beforeSlice, codeStart, language, segments);
        }
        const commentSlice = line.slice(openAbs, closeAbs + 2);
        const commentKind: MinimapTokenKind = MINIMAP_TODO_RE.test(commentSlice)
          ? 'todo'
          : 'comment';
        splitNonWhitespaceSegments(line, openAbs, closeAbs + 2, commentKind, segments);
        const afterStart = closeAbs + 2;
        if (afterStart < len && line.slice(afterStart).trim()) {
          appendHighlightedCodeSegments(line.slice(afterStart), afterStart, language, segments);
        }
        return { segments, nextInBlockComment: false };
      }
    }
  }

  const codeSlice = line.slice(codeStart, codeEnd);
  if (codeSlice.trim()) {
    appendHighlightedCodeSegments(codeSlice, codeStart, language, segments);
  }

  if (trailingCommentStart !== null) {
    const commentSlice = line.slice(trailingCommentStart, len);
    const kind: MinimapTokenKind = MINIMAP_TODO_RE.test(commentSlice) ? 'todo' : 'comment';
    splitNonWhitespaceSegments(line, trailingCommentStart, len, kind, segments);
  }

  return { segments, nextInBlockComment: nextInBlock };
}

function appendHighlightedCodeSegments(
  slice: string,
  baseOffset: number,
  language: LanguageId,
  out: MinimapSegment[],
): void {
  const spans: readonly HighlightSpan[] =
    language === 'plainText'
      ? []
      : highlightLineInMemory(language, slice, 0, slice.length, 'normal');

  if (spans.length === 0) {
    const tmp: MinimapSegment[] = [];
    splitNonWhitespaceSegments(slice, 0, slice.length, 'plain', tmp);
    for (const s of tmp) {
      out.push({
        startCol: s.startCol + baseOffset,
        endCol: s.endCol + baseOffset,
        kind: s.kind,
      });
    }
    return;
  }

  let cursor = 0;
  for (const span of spans) {
    if (span.startCol > cursor) {
      const tmp: MinimapSegment[] = [];
      splitNonWhitespaceSegments(slice, cursor, span.startCol, 'plain', tmp);
      for (const s of tmp) {
        out.push({
          startCol: s.startCol + baseOffset,
          endCol: s.endCol + baseOffset,
          kind: s.kind,
        });
      }
    }
    const segText = slice.slice(span.startCol, span.endCol);
    const kind: MinimapTokenKind =
      span.tokenKind === 'comment' && MINIMAP_TODO_RE.test(segText) ? 'todo' : span.tokenKind;
    const tmp: MinimapSegment[] = [];
    splitNonWhitespaceSegments(slice, span.startCol, span.endCol, kind, tmp);
    for (const s of tmp) {
      out.push({
        startCol: s.startCol + baseOffset,
        endCol: s.endCol + baseOffset,
        kind: s.kind,
      });
    }
    cursor = Math.max(cursor, span.endCol);
  }

  if (cursor < slice.length) {
    const tmp: MinimapSegment[] = [];
    splitNonWhitespaceSegments(slice, cursor, slice.length, 'plain', tmp);
    for (const s of tmp) {
      out.push({
        startCol: s.startCol + baseOffset,
        endCol: s.endCol + baseOffset,
        kind: s.kind,
      });
    }
  }
}

export interface MinimapLayout {
  readonly topPadPx: number;
  readonly usableHeightPx: number;
  readonly contentHeightPx: number;
  readonly useProportional: boolean;
  readonly lineStepPx: number;
  readonly sliderTopPx: number;
  readonly sliderHeightPx: number;
}

const MINIMAP_TOP_PAD_PX = 2;
const MINIMAP_BOTTOM_PAD_PX = 2;
const MINIMAP_NATURAL_LINE_STEP_PX = 2.4;

/**
 * Computes the single-source-of-truth geometry shared by the minimap canvas lines,
 * viewport slider, overview stripes, and pointer click/drag mapping so short files
 * and huge 5,000+ line files stay pixel-synchronized with the editor viewport.
 */
export function computeMinimapLayout(
  totalLines: number,
  firstLine: number,
  visibleRows: number,
  canvasHeight: number,
): MinimapLayout {
  const total = Math.max(1, totalLines);
  const visible = Math.max(1, visibleRows);
  const usableHeightPx = Math.max(16, canvasHeight - MINIMAP_TOP_PAD_PX - MINIMAP_BOTTOM_PAD_PX);
  const naturalHeightPx = total * MINIMAP_NATURAL_LINE_STEP_PX;
  const useProportional = naturalHeightPx > usableHeightPx;
  const contentHeightPx = useProportional ? usableHeightPx : naturalHeightPx;
  const lineStepPx = contentHeightPx / total;

  const minSliderPx = useProportional ? 16 : Math.min(contentHeightPx, 12);
  const sliderHeightPx = Math.min(contentHeightPx, Math.max(minSliderPx, visible * lineStepPx));
  const maxSliderTravelPx = Math.max(0, contentHeightPx - sliderHeightPx);

  let sliderTopOffsetPx: number;
  if (total <= visible) {
    sliderTopOffsetPx = 0;
  } else if (useProportional) {
    const maxFirstLineIdx = Math.max(1, total - visible);
    const progress = Math.min(1, Math.max(0, (firstLine - 1) / maxFirstLineIdx));
    sliderTopOffsetPx = progress * maxSliderTravelPx;
  } else {
    sliderTopOffsetPx = Math.min(maxSliderTravelPx, Math.max(0, (firstLine - 1) * lineStepPx));
  }

  return {
    topPadPx: MINIMAP_TOP_PAD_PX,
    usableHeightPx,
    contentHeightPx,
    useProportional,
    lineStepPx,
    sliderTopPx: MINIMAP_TOP_PAD_PX + sliderTopOffsetPx,
    sliderHeightPx,
  };
}

@Component({
  selector: 'dc-editor-minimap',
  host: {
    class: 'dc-editor-minimap-host',
  },
  template: `
    <div
      #containerEl
      class="mm-container"
      data-theme-tokens="--ed-text --syn-keyword --syn-string --syn-number --syn-type --syn-function --syn-property --syn-comment --syn-operator --dc-accent"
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
        [style.top.px]="minimapLayout().sliderTopPx"
        [style.height.px]="minimapLayout().sliderHeightPx"
        aria-hidden="true"
      ></div>

      @for (stripe of stripes(); track $index) {
        <span
          class="mm-stripe"
          [attr.data-kind]="stripe.kind"
          [style.top.px]="stripeTopPx(stripe.positionRatio)"
          [title]="stripe.tooltip ?? stripe.kind + ' at line ' + stripe.lineNumber"
          aria-hidden="true"
        ></span>
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
      width: 88px;
      flex: 0 0 88px;
      height: 100%;
      background: var(--ed-bg);
      border-left: 1px solid var(--dc-border-subtle);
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
      left: 0;
      right: 0;
      border-radius: 2px;
      background: var(--ed-minimap-slider);
      border: 1px solid transparent;
      pointer-events: none;
      transition: background-color 140ms ease;
    }

    .mm-container:hover .mm-slider {
      background: var(--ed-minimap-slider);
      filter: brightness(1.3);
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
  readonly language = input<LanguageId>('plainText');
  readonly totalLines = input<number>(1);
  readonly firstLine = input<number>(1);
  readonly visibleRows = input<number>(40);
  readonly stripes = input<readonly ScrollbarStripe[]>([]);
  readonly scrollToLine = output<number>();

  private readonly containerRef = viewChild<ElementRef<HTMLElement>>('containerEl');
  private readonly canvasRef = viewChild<ElementRef<HTMLCanvasElement>>('canvasEl');
  private dragging = false;

  readonly canvasWidth = signal<number>(84);
  readonly canvasHeight = signal<number>(400);
  private readonly themeRevision = signal<number>(0);

  readonly minimapLayout = computed<MinimapLayout>(() =>
    computeMinimapLayout(
      this.totalLines(),
      this.firstLine(),
      this.visibleRows(),
      this.canvasHeight(),
    ),
  );

  readonly sliderTopPct = computed(() => {
    const height = Math.max(1, this.canvasHeight());
    return (this.minimapLayout().sliderTopPx / height) * 100;
  });

  readonly sliderHeightPct = computed(() => {
    const height = Math.max(1, this.canvasHeight());
    return (this.minimapLayout().sliderHeightPx / height) * 100;
  });

  stripeTopPx(positionRatio: number): number {
    const layout = this.minimapLayout();
    const clamped = Math.min(1, Math.max(0, positionRatio));
    return layout.topPadPx + clamped * Math.max(0, layout.contentHeightPx - 3);
  }

  constructor() {
    effect((onCleanup) => {
      const container = this.containerRef()?.nativeElement;
      if (!container || typeof ResizeObserver === 'undefined') {
        return;
      }
      const syncSize = (): void => {
        const rect = container.getBoundingClientRect();
        const nextW = Math.max(60, Math.round(rect.width || 84));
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
          'data-dc-color-scheme',
          'data-dc-look',
          'style',
          'class',
        ],
      });
      this.destroyRef.onDestroy(() => themeObserver.disconnect());
    }

    effect(() => {
      void this.themeRevision();
      const sampleLines = this.lines();
      const lang = this.language();
      const width = this.canvasWidth();
      const height = this.canvasHeight();
      const canvas = this.canvasRef()?.nativeElement;
      const isJsdom = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
      if (!canvas || isJsdom) {
        return;
      }

      const dpr =
        typeof window !== 'undefined' ? Math.max(1, Math.min(2, window.devicePixelRatio || 1)) : 1;
      const backingW = Math.round(width * dpr);
      const backingH = Math.round(height * dpr);
      if (canvas.width !== backingW) {
        canvas.width = backingW;
      }
      if (canvas.height !== backingH) {
        canvas.height = backingH;
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        return;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);

      const count = sampleLines.length;
      if (count === 0) {
        return;
      }

      const style = typeof getComputedStyle === 'function' ? getComputedStyle(canvas) : null;
      const palette = resolveMinimapPalette(style);

      const layout = this.minimapLayout();
      const maxSlots = Math.max(1, Math.floor(layout.contentHeightPx / 1.5));
      const renderSlots = layout.useProportional ? Math.min(count, maxSlots) : count;
      const slotStep = layout.contentHeightPx / Math.max(1, renderSlots);
      const padLeft = 4;
      const padRight = 8;
      const drawWidth = Math.max(16, width - padLeft - padRight);
      const charScale = Math.min(0.58, drawWidth / 125);

      const trackMultilineComments = this.totalLines() <= count;
      let inBlockComment = false;
      for (let slot = 0; slot < renderSlots; slot += 1) {
        const lineIdx = layout.useProportional
          ? Math.min(count - 1, Math.floor((slot / renderSlots) * count))
          : slot;
        const line = sampleLines[lineIdx] ?? '';
        const { segments, nextInBlockComment } = computeMinimapLineSegments(
          line,
          lang,
          trackMultilineComments ? inBlockComment : false,
        );
        inBlockComment = trackMultilineComments ? nextInBlockComment : false;
        if (segments.length === 0) {
          continue;
        }
        const y = layout.topPadPx + slot * slotStep;
        const barH = layout.useProportional
          ? Math.max(0.95, Math.min(1.25, slotStep * 0.62))
          : 1.25;

        for (const seg of segments) {
          const x = padLeft + seg.startCol * charScale;
          if (x >= width - padRight) {
            break;
          }
          const maxW = width - padRight - x;
          const rawW = (seg.endCol - seg.startCol) * charScale;
          const segW = Math.min(maxW, Math.max(1, rawW));
          ctx.fillStyle = palette[seg.kind];
          if (seg.kind === 'plain' || seg.kind === 'operator') {
            ctx.globalAlpha = 0.36;
          } else if (seg.kind === 'comment') {
            ctx.globalAlpha = 0.4;
          } else if (seg.kind === 'accent') {
            ctx.globalAlpha = 0.72;
          } else {
            ctx.globalAlpha = 0.6;
          }
          const h = seg.kind === 'accent' ? Math.max(1.6, barH) : barH;
          ctx.fillRect(x, y, segW, h);
        }
      }
      ctx.globalAlpha = 1;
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
        // Pointer may not have been captured.
      }
    }
  }

  onKeydown(event: KeyboardEvent): void {
    const total = Math.max(1, this.totalLines());
    const current = this.firstLine();
    if (event.key === 'PageDown' || event.key === 'ArrowDown') {
      event.preventDefault();
      const step = event.key === 'PageDown' ? this.visibleRows() : 5;
      this.scrollToLine.emit(Math.min(total, current + step));
    } else if (event.key === 'PageUp' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'PageUp' ? this.visibleRows() : 5;
      this.scrollToLine.emit(Math.max(1, current - step));
    } else if (event.key === 'Home') {
      event.preventDefault();
      this.scrollToLine.emit(1);
    } else if (event.key === 'End') {
      event.preventDefault();
      this.scrollToLine.emit(Math.max(1, total - this.visibleRows() + 1));
    }
  }

  private emitLineForPointer(event: PointerEvent): void {
    const el = this.containerRef()?.nativeElement;
    if (!el) {
      return;
    }
    const rect = el.getBoundingClientRect();
    const layout = this.minimapLayout();
    const localY = event.clientY - rect.top - layout.topPadPx;
    const ratio = Math.min(1, Math.max(0, localY / Math.max(1, layout.contentHeightPx)));
    const total = Math.max(1, this.totalLines());
    const visible = Math.max(1, this.visibleRows());
    const maxFirstLine = Math.max(1, total - visible + 1);
    const targetLine = Math.max(
      1,
      Math.min(maxFirstLine, Math.round(ratio * total - visible / 2) + 1),
    );
    this.scrollToLine.emit(targetLine);
  }
}
