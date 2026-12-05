import { NgTemplateOutlet } from '@angular/common';
import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  BreadcrumbSegment,
  ContextMenuItem,
  ContextMenuService,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  SplitPaneComponent,
} from '@dev-commander/ui-kit';
import {
  BufferSummary,
  CreateBufferOptions,
  DecorationKind,
  EDITOR_BACKEND_API,
  EditOperation,
  EditorPosition,
  EncodingKind,
  FrameColorSwatch,
  FrameDecoration,
  HighlightSpan,
  LanguageId,
  LineEnding,
  SearchMatch,
  SearchOptions,
  TokenKind,
  ViewportFrame,
  detectLanguageFromPath,
} from './editor-backend.api';
import { ClipboardHistoryEntry, EditorClipboardService } from './editor-clipboard.service';
import {
  ActiveColorPickerRequest,
  EditorColorPickerComponent,
} from './editor-color-picker.component';
import {
  BracketColorInfo,
  SelectionRect,
  charColToVisualCol,
  compareEditorPos,
  computeBracketColorMap,
  computeLineSelectionRects,
  expandPostfixClient,
  findMatchingBracketInLines,
  findWordBoundsAt,
  isPositionInsideSelection,
  measureMonospaceCharWidth,
  pixelOffsetToColumn,
} from './editor-hit-test';
import {
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorBlameAnnotation,
  EditorBreakpoint,
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorCoverageLine,
  EditorGitHunk,
  EditorHoverCard,
  EditorInlayHint,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorPeekLocation,
  EditorRemotePresence,
  EditorSignatureHelp,
  EditorTabActionEvent,
  EditorTabActionKind,
} from './editor-intelligence.models';
import { EditorMinimapComponent } from './editor-minimap.component';
import {
  EditorClipboardPopupComponent,
  EditorCompletionPopupComponent,
  EditorFloatingOverlaysComponent,
  EditorHunkPeekComponent,
  EditorPeekZoneComponent,
} from './editor-overlays.component';
import {
  EditorBannersComponent,
  EditorEncodingPickerComponent,
  EditorFileTypePickerComponent,
  EditorFindBarComponent,
  EditorStickyBarComponent,
  EncodingSelectionEvent,
} from './editor-pickers.component';
import { EditorSvgPreviewComponent, SvgPreviewMode } from './editor-svg-preview.component';
import {
  FoldRange,
  LineNumberMode,
  ScrollbarStripe,
  StickyLine,
  computeFoldRangesClient,
  computeStickyLinesClient,
} from './ide-features';
import { renderMarkdownGfm } from './structured-modes';

export type MarkdownPreviewMode = 'source' | 'split' | 'preview';

export interface RenderedRemotePresence {
  readonly participantId: string;
  readonly name: string;
  readonly colorToken: string;
  readonly caretVisualCol: number;
  readonly selectionStartCol: number | null;
  readonly selectionWidthCols: number;
}

export interface RenderedSegment {
  readonly key: string;
  readonly text: string;
  readonly tokenClass: string;
  readonly decoClass: string;
  readonly bracketClass: string;
  readonly tooltip: string | null;
}

export interface RenderedLine {
  readonly lineNumber: number;
  readonly displayLineNumber: string;
  readonly isActiveLine: boolean;
  readonly isDebugLine: boolean;
  readonly hasWholeLineDeco: boolean;
  readonly wholeLineDecoClass: string;
  readonly gutterKind: DecorationKind | null;
  readonly runnableScript: string | null;
  readonly foldRange: FoldRange | null;
  readonly isFoldedHeader: boolean;
  readonly foldedLineCount: number;
  readonly gitHunk: EditorGitHunk | null;
  readonly breakpoint: EditorBreakpoint | null;
  readonly coverage: EditorCoverageLine | null;
  readonly blame: EditorBlameAnnotation | null;
  readonly inlineDebugValue: EditorInlineDebugValue | null;
  readonly inlineDiagnostic: EditorInlineDiagnostic | null;
  readonly remotePresences: readonly RenderedRemotePresence[];
  readonly codeLenses: readonly EditorCodeLens[];
  readonly inlayHints: readonly EditorInlayHint[];
  readonly colors: readonly FrameColorSwatch[];
  readonly segments: readonly RenderedSegment[];
  readonly selectionRects: readonly SelectionRect[];
  readonly caretCols: readonly number[];
  readonly indentLevel: number;
  readonly rawLength: number;
  readonly rawText: string;
}

interface ClosedTabRecord {
  readonly title: string;
  readonly path: string | null;
  readonly text: string;
  readonly language: ViewportFrame['language'];
}

const TOKEN_CLASS_MAP: Record<TokenKind, string> = {
  keyword: 'syn-keyword',
  string: 'syn-string',
  number: 'syn-number',
  type: 'syn-type',
  function: 'syn-function',
  property: 'syn-property',
  comment: 'syn-comment',
  operator: 'syn-operator',
  plain: 'syn-plain',
};

const DECO_CLASS_MAP: Record<DecorationKind, string> = {
  error: 'deco-error',
  warning: 'deco-warning',
  info: 'deco-info',
  hint: 'deco-hint',
  deprecated: 'deco-deprecated',
  unused: 'deco-unused',
  searchHit: 'deco-search-hit',
};

const ENCODING_LABELS: Record<EncodingKind, string> = {
  utf8: 'UTF-8',
  utf8Bom: 'UTF-8 BOM',
  utf16Le: 'UTF-16 LE',
  utf16Be: 'UTF-16 BE',
  windows1252: 'Windows-1252',
  latin1: 'ISO-8859-1',
  shiftJis: 'Shift-JIS',
  eucKr: 'EUC-KR',
  gb18030: 'GB18030',
};

const READ_ONLY_ALLOWED_OPS: ReadonlySet<EditOperation> = new Set([
  'expandWordSelection',
  'addCursorAbove',
  'addCursorBelow',
  'addCursorsToLineEnds',
  'addNextOccurrence',
  'skipNextOccurrence',
  'selectAllOccurrences',
  'selectAll',
]);

const IGNORE_FILE_TARGETS = [
  '.gitignore',
  '.git/info/exclude',
  '.prettierignore',
  '.dockerignore',
  '.eslintignore',
] as const;

const DIAGNOSTIC_SEVERITY_RANK: Record<EditorInlineDiagnostic['severity'], number> = {
  error: 4,
  warning: 3,
  info: 2,
  hint: 1,
};

const LINE_ENDING_LABELS: Record<LineEnding, string> = {
  lf: 'LF',
  crlf: 'CRLF',
  cr: 'CR',
};

function formatDisplayLineNumber(
  lineNumber: number,
  activeLine: number,
  mode: LineNumberMode,
): string {
  if (mode === 'absolute') return String(lineNumber);
  if (mode === 'relative') return String(Math.abs(lineNumber - activeLine));
  return lineNumber === activeLine ? String(lineNumber) : String(Math.abs(lineNumber - activeLine));
}

function tabScopeColorToken(path: string | null): string | null {
  if (!path) return null;
  const norm = path.replace(/\\/g, '/').toLowerCase();
  if (norm.includes('.spec.') || norm.includes('.test.') || norm.includes('/tests/')) {
    return 'var(--dc-success)';
  }
  if (norm.includes('crates/') || norm.endsWith('.rs') || norm.endsWith('cargo.toml')) {
    return 'var(--dc-warning)';
  }
  if (norm.includes('packages/')) {
    return 'var(--dc-accent)';
  }
  if (norm.endsWith('.sql') || norm.endsWith('.http')) {
    return 'var(--syn-property)';
  }
  return null;
}

interface BuildRenderedOptions {
  readonly lineNumberMode: LineNumberMode;
  readonly bracketColorization: boolean;
  readonly foldRanges: readonly FoldRange[];
  readonly collapsedStarts: ReadonlySet<number>;
  readonly gitHunks: readonly EditorGitHunk[];
  readonly breakpoints: readonly EditorBreakpoint[];
  readonly coverageLines: readonly EditorCoverageLine[];
  readonly blameAnnotations: readonly EditorBlameAnnotation[];
  readonly inlineDebugValues: readonly EditorInlineDebugValue[];
  readonly inlineDiagnostics: readonly EditorInlineDiagnostic[];
  readonly remotePresences: readonly EditorRemotePresence[];
  readonly activeDebugLine: number | null;
  readonly codeLenses: readonly EditorCodeLens[];
  readonly inlayHints: readonly EditorInlayHint[];
  readonly showInlayHints: boolean;
  readonly showCodeLens: boolean;
  readonly showInlineBlame: boolean;
  readonly showWhitespace: boolean;
}

function buildRenderedLines(
  frame: ViewportFrame | null,
  opts: BuildRenderedOptions,
): RenderedLine[] {
  if (!frame) {
    return [];
  }

  const activeLine = frame.caret.line;
  const activeLineNumbers = new Set(frame.carets.map((c) => c.head.line));
  const tabSize = Math.max(1, frame.indentStyle.size);

  const caretsByLine = new Map<number, number[]>();
  for (const caret of frame.carets) {
    const lineObj = frame.lines.find((l) => l.lineNumber === caret.head.line);
    const col0 = Math.max(0, caret.head.column - 1 - frame.firstCol);
    const visualCol = lineObj ? charColToVisualCol(lineObj.text, col0, tabSize) : col0;
    const list = caretsByLine.get(caret.head.line) ?? [];
    list.push(visualCol);
    caretsByLine.set(caret.head.line, list);
  }

  const decosByLine = new Map<number, FrameDecoration[]>();
  for (const deco of frame.decorations) {
    const list = decosByLine.get(deco.lineNumber) ?? [];
    list.push(deco);
    decosByLine.set(deco.lineNumber, list);
  }

  const colorsByLine = new Map<number, FrameColorSwatch[]>();
  for (const swatch of frame.colors) {
    const list = colorsByLine.get(swatch.lineNumber) ?? [];
    list.push(swatch);
    colorsByLine.set(swatch.lineNumber, list);
  }

  const foldByStart = new Map<number, FoldRange>();
  const hiddenLines = new Set<number>();
  for (const fold of opts.foldRanges) {
    foldByStart.set(fold.startLine, fold);
    if (opts.collapsedStarts.has(fold.startLine)) {
      for (let ln = fold.startLine + 1; ln <= fold.endLine; ln += 1) {
        hiddenLines.add(ln);
      }
    }
  }

  const bracketMap = opts.bracketColorization ? computeBracketColorMap(frame.lines) : null;

  const breakpointByLine = new Map<number, EditorBreakpoint>();
  for (const bp of opts.breakpoints) {
    breakpointByLine.set(bp.lineNumber, bp);
  }

  const coverageByLine = new Map<number, EditorCoverageLine>();
  for (const cov of opts.coverageLines) {
    coverageByLine.set(cov.lineNumber, cov);
  }

  const blameByLine = new Map<number, EditorBlameAnnotation>();
  if (opts.showInlineBlame) {
    for (const b of opts.blameAnnotations) {
      blameByLine.set(b.lineNumber, b);
    }
  }

  const debugValByLine = new Map<number, EditorInlineDebugValue>();
  for (const v of opts.inlineDebugValues) {
    debugValByLine.set(v.lineNumber, v);
  }

  const inlineDiagByLine = new Map<number, EditorInlineDiagnostic>();
  for (const d of opts.inlineDiagnostics) {
    const prev = inlineDiagByLine.get(d.lineNumber);
    if (!prev || DIAGNOSTIC_SEVERITY_RANK[d.severity] > DIAGNOSTIC_SEVERITY_RANK[prev.severity]) {
      inlineDiagByLine.set(d.lineNumber, d);
    }
  }

  const remoteByLine = new Map<number, EditorRemotePresence[]>();
  for (const rp of opts.remotePresences) {
    const list = remoteByLine.get(rp.line) ?? [];
    list.push(rp);
    remoteByLine.set(rp.line, list);
  }

  const rendered: RenderedLine[] = [];

  for (let idx = 0; idx < frame.lines.length; idx += 1) {
    const line = frame.lines[idx];
    if (!line || hiddenLines.has(line.lineNumber)) {
      continue;
    }

    const lineSpans: readonly HighlightSpan[] = frame.spans[idx] ?? [];
    const lineDecos = decosByLine.get(line.lineNumber) ?? [];
    const lineColors = colorsByLine.get(line.lineNumber) ?? [];
    const lineBrackets: Map<number, BracketColorInfo> | undefined = bracketMap?.get(
      line.lineNumber,
    );
    const text = line.text;
    const len = text.length;

    const boundaries = new Set<number>([0, len]);
    for (const span of lineSpans) {
      boundaries.add(Math.max(0, Math.min(span.startCol, len)));
      boundaries.add(Math.max(0, Math.min(span.endCol, len)));
    }
    for (const deco of lineDecos) {
      if (!deco.wholeLine) {
        boundaries.add(Math.max(0, Math.min(deco.startCol, len)));
        boundaries.add(Math.max(0, Math.min(deco.endCol, len)));
      }
    }
    if (lineBrackets) {
      for (const col of lineBrackets.keys()) {
        if (col >= 0 && col < len) {
          boundaries.add(col);
          boundaries.add(col + 1);
        }
      }
    }

    const sortedBounds = Array.from(boundaries).sort((a, b) => a - b);
    const segments: RenderedSegment[] = [];

    for (let b = 0; b + 1 < sortedBounds.length; b += 1) {
      const start = sortedBounds[b] ?? 0;
      const end = sortedBounds[b + 1] ?? start;
      if (start >= end) {
        continue;
      }
      const spanMatch = lineSpans.find((s) => s.startCol <= start && s.endCol >= end);
      const decoMatch = lineDecos.find(
        (d) => !d.wholeLine && d.startCol <= start && d.endCol >= end,
      );
      const brInfo = end - start === 1 ? lineBrackets?.get(start) : undefined;
      const rawSeg = text.slice(start, end);
      const displaySeg = opts.showWhitespace
        ? rawSeg.replace(/ /g, '·').replace(/\t/g, '→ ')
        : rawSeg;

      segments.push({
        key: `${line.lineNumber}:${start}-${end}`,
        text: displaySeg,
        tokenClass: spanMatch ? TOKEN_CLASS_MAP[spanMatch.tokenKind] : 'syn-plain',
        decoClass: decoMatch ? DECO_CLASS_MAP[decoMatch.kind] : '',
        bracketClass: brInfo
          ? brInfo.unmatched
            ? 'se-bracket-unmatched'
            : `se-bracket-d${brInfo.depth}`
          : '',
        tooltip: decoMatch?.message ?? null,
      });
    }

    const wholeLineDeco = lineDecos.find((d) => d.wholeLine);
    const gutterDeco =
      lineDecos.find((d) => d.gutter) ??
      lineDecos.find((d) => d.kind === 'error' || d.kind === 'warning');

    const foldRange = foldByStart.get(line.lineNumber) ?? null;
    const isFoldedHeader = Boolean(foldRange && opts.collapsedStarts.has(foldRange.startLine));
    const foldedLineCount = foldRange ? Math.max(0, foldRange.endLine - foldRange.startLine) : 0;

    const gitHunk =
      opts.gitHunks.find((h) => line.lineNumber >= h.startLine && line.lineNumber <= h.endLine) ??
      null;

    const leadingSpaces = /^[\t ]*/.exec(text)?.[0] ?? '';
    const indentLevel = Math.floor(
      leadingSpaces.replace(/\t/g, ' '.repeat(tabSize)).length / tabSize,
    );

    const isActiveLine = activeLineNumbers.has(line.lineNumber);
    const lineRemotePresences: RenderedRemotePresence[] = (
      remoteByLine.get(line.lineNumber) ?? []
    ).map((rp) => {
      const caretCol0 = Math.max(0, rp.column - 1 - frame.firstCol);
      const caretVisualCol = charColToVisualCol(text, caretCol0, tabSize);
      let selectionStartCol: number | null = null;
      let selectionWidthCols = 0;
      if (rp.selectionEndCol !== undefined && rp.selectionEndCol !== rp.column) {
        const startC = Math.max(0, Math.min(rp.column, rp.selectionEndCol) - 1 - frame.firstCol);
        const endC = Math.max(0, Math.max(rp.column, rp.selectionEndCol) - 1 - frame.firstCol);
        const startVis = charColToVisualCol(text, startC, tabSize);
        const endVis = charColToVisualCol(text, endC, tabSize);
        selectionStartCol = startVis;
        selectionWidthCols = Math.max(0, endVis - startVis);
      }
      return {
        participantId: rp.participantId,
        name: rp.name,
        colorToken: rp.colorToken,
        caretVisualCol,
        selectionStartCol,
        selectionWidthCols,
      };
    });

    const explicitDiag = inlineDiagByLine.get(line.lineNumber) ?? null;
    let fallbackDiag: EditorInlineDiagnostic | null = null;
    if (!explicitDiag) {
      const decoWithMsg = lineDecos.find(
        (d) =>
          Boolean(d.message) &&
          (d.kind === 'error' || d.kind === 'warning' || d.kind === 'info' || d.kind === 'hint'),
      );
      if (decoWithMsg?.message) {
        fallbackDiag = {
          lineNumber: line.lineNumber,
          severity: decoWithMsg.kind as EditorInlineDiagnostic['severity'],
          message: decoWithMsg.message,
        };
      }
    }

    rendered.push({
      lineNumber: line.lineNumber,
      displayLineNumber: formatDisplayLineNumber(line.lineNumber, activeLine, opts.lineNumberMode),
      isActiveLine,
      isDebugLine: opts.activeDebugLine === line.lineNumber,
      hasWholeLineDeco: Boolean(wholeLineDeco),
      wholeLineDecoClass: wholeLineDeco ? DECO_CLASS_MAP[wholeLineDeco.kind] : '',
      gutterKind: gutterDeco?.kind ?? null,
      runnableScript: line.runnableScript ?? null,
      foldRange,
      isFoldedHeader,
      foldedLineCount,
      gitHunk,
      breakpoint: breakpointByLine.get(line.lineNumber) ?? null,
      coverage: coverageByLine.get(line.lineNumber) ?? null,
      blame: isActiveLine ? (blameByLine.get(line.lineNumber) ?? null) : null,
      inlineDebugValue: debugValByLine.get(line.lineNumber) ?? null,
      inlineDiagnostic: explicitDiag ?? fallbackDiag,
      remotePresences: lineRemotePresences,
      codeLenses: opts.showCodeLens
        ? opts.codeLenses.filter((cl) => cl.lineNumber === line.lineNumber)
        : [],
      inlayHints: opts.showInlayHints
        ? opts.inlayHints.filter((ih) => ih.lineNumber === line.lineNumber)
        : [],
      colors: lineColors,
      segments,
      selectionRects: computeLineSelectionRects(
        line.lineNumber,
        text,
        frame.firstCol,
        frame.carets,
        tabSize,
      ),
      caretCols: caretsByLine.get(line.lineNumber) ?? [],
      indentLevel,
      rawLength: len,
      rawText: text,
    });
  }

  return rendered;
}

@Component({
  selector: 'dc-super-editor',
  imports: [
    NgTemplateOutlet,
    SplitPaneComponent,
    DcIconComponent,
    DcFileIconComponent,
    EditorMinimapComponent,
    EditorColorPickerComponent,
    EditorCompletionPopupComponent,
    EditorFloatingOverlaysComponent,
    EditorHunkPeekComponent,
    EditorPeekZoneComponent,
    EditorClipboardPopupComponent,
    EditorSvgPreviewComponent,
    EditorFileTypePickerComponent,
    EditorEncodingPickerComponent,
    EditorBannersComponent,
    EditorFindBarComponent,
    EditorStickyBarComponent,
  ],
  host: {
    class: 'dc-super-editor-host',
    '[style.--ed-font-size.px]': 'fontSize()',
    '[style.--ed-caret-blink-ms.ms]': 'caretBlinkMs()',
    '[attr.data-show-line-numbers]': 'showLineNumbers()',
    '[attr.data-caret-blink]': 'caretBlinkEnabled()',
    '[attr.data-caret-full-height]': 'fullLineHeightCaret()',
    '[attr.data-show-color-previews]': 'showColorPreviews()',
    '[class.se-ligatures]': 'fontLigatures()',
    '[class.se-word-wrap]': 'wordWrap()',
    '[class.se-unfocused]': '!editorFocused()',
    '[class.se-dim-inactive]': 'dimInactivePane() && !editorFocused()',
    '[class.se-readonly]': 'readOnly()',
  },
  template: `
    <div class="se-shell">
      <!-- Multi-Tab Bar & Split / View Controls -->
      <div class="se-tabbar">
        <div class="se-tabs" role="region" aria-label="Open editor buffers">
          @for (tab of orderedBuffers(); track tab.id) {
            <div
              class="se-tab"
              draggable="true"
              [class.active]="tab.id === activeBufferId()"
              [class.pinned]="isTabPinned(tab.id)"
              [class.preview]="previewBufferId() === tab.id"
              [style.--se-tab-accent]="colorCodedTabs() ? tabAccent(tab.path) : null"
              (dragstart)="onTabDragStart($event, tab.id)"
              (dragover)="onTabDragOver($event)"
              (drop)="onTabDrop($event, tab.id)"
              (contextmenu)="onTabContextMenu($event, tab)"
            >
              <button
                type="button"
                class="se-tab-select"
                [attr.aria-current]="tab.id === activeBufferId() ? 'page' : null"
                [title]="tab.path ?? tab.title"
                (click)="onTabSelect(tab.id)"
                (dblclick)="promotePreviewTab(tab.id)"
              >
                @if (isTabPinned(tab.id)) {
                  <dc-icon name="pin" [size]="11" tone="accent" />
                }
                <dc-file-icon [path]="tab.path ?? tab.title" [size]="14" />
                <span class="se-tab-title">{{ tab.title }}</span>
                @if (tab.dirty) {
                  <span
                    class="se-dirty-dot"
                    aria-label="Unsaved changes"
                    title="Unsaved changes"
                  ></span>
                }
              </button>
              <button
                type="button"
                class="se-tab-close"
                [attr.aria-label]="'Close ' + tab.title"
                title="Close tab"
                (click)="closeTab(tab.id)"
              >
                <dc-icon name="close" [size]="11" />
              </button>
            </div>
          }
        </div>
        <button
          type="button"
          class="se-icon-btn se-new-tab-btn"
          aria-label="New untitled buffer"
          title="New buffer"
          (click)="createUntitledBuffer()"
        >
          <dc-icon name="plus" [size]="13" />
        </button>

        <div class="se-tab-actions" role="toolbar" aria-label="Editor view controls">
          @if (isSvgActiveBuffer()) {
            <div class="se-svg-mode-group" role="tablist" aria-label="SVG preview mode">
              @for (m of svgModes; track m.id) {
                <button
                  type="button"
                  role="tab"
                  class="se-action-btn"
                  [class.active]="svgViewMode() === m.id"
                  [attr.aria-selected]="svgViewMode() === m.id"
                  (click)="svgViewMode.set(m.id)"
                >
                  {{ m.label }}
                </button>
              }
            </div>
          }
          @if (isMarkdownActiveBuffer()) {
            <div class="se-md-mode-group" role="tablist" aria-label="Markdown preview mode">
              @for (m of markdownModes; track m.id) {
                <button
                  type="button"
                  role="tab"
                  class="se-icon-btn se-md-mode-btn"
                  [class.active]="markdownViewMode() === m.id"
                  [attr.aria-selected]="markdownViewMode() === m.id"
                  [attr.aria-label]="m.title"
                  [title]="m.title"
                  (click)="markdownViewMode.set(m.id)"
                >
                  <dc-icon [name]="m.icon" [size]="16" />
                </button>
              }
            </div>
          }
          @if (codeActionsOpen() || activeCodeActions().length > 0) {
            <button
              type="button"
              class="se-lightbulb-btn"
              aria-label="Show Code Actions and Quick Fixes"
              title="Code Actions / Quick Fix (Cmd+. or Alt+Enter)"
              (click)="toggleCodeActions()"
            >
              <dc-icon name="lightbulb" [size]="15" tone="warning" />
            </button>
          }
          <ng-content select="[dcEditorBreadcrumbs]" />
          <button
            type="button"
            class="se-action-btn"
            [class.active]="findOpen()"
            aria-label="Toggle Find and Replace"
            title="Find / Replace (Cmd+F)"
            (click)="openFind(false)"
          >
            <dc-icon name="search" [size]="16" />
            <span>Find</span>
          </button>
          <button
            type="button"
            class="se-icon-btn"
            [class.active]="wordWrap()"
            [attr.aria-pressed]="wordWrap()"
            aria-label="Toggle word wrap"
            title="Toggle Soft Word Wrap (Alt+Z)"
            (click)="wordWrap.set(!wordWrap())"
          >
            <dc-icon name="word-wrap" [size]="16" />
          </button>
          <button
            type="button"
            class="se-icon-btn"
            [class.active]="minimapEnabled()"
            [attr.aria-pressed]="minimapEnabled()"
            aria-label="Toggle code minimap"
            title="Toggle Minimap"
            (click)="minimapEnabled.set(!minimapEnabled())"
          >
            <dc-icon name="minimap" [size]="16" />
          </button>
          <button
            type="button"
            class="se-action-btn"
            [class.active]="splitEnabled()"
            aria-label="Toggle split editor view"
            [attr.aria-pressed]="splitEnabled()"
            title="Split Editor Right"
            (click)="toggleSplitView()"
          >
            <dc-icon name="split-horizontal" [size]="16" />
            <span>Split</span>
          </button>
        </div>
      </div>

      <!-- Guardrail, Read-Only & Collaboration Banners (Prompts 035 & 044) -->
      <dc-editor-banners
        [largeFileMode]="largeFileMode()"
        [lineCount]="primaryFrame()?.totalLines ?? 0"
        [readOnlyHint]="readOnlyHint()"
        [followingUser]="followingUser()"
        [followPaused]="followPaused()"
        (reenableFeatures)="reenableLargeFileFeatures()"
        (unlockRequested)="toggleReadOnly()"
        (resumeFollow)="onResumeFollow()"
      />

      <!-- Inline Find & Replace Bar -->
      @if (findOpen()) {
        <dc-editor-find-bar
          [query]="searchQuery()"
          [replaceText]="replaceText()"
          [replaceOpen]="replaceOpen()"
          [options]="searchOptions()"
          [matchSummary]="matchSummary()"
          (queryChange)="onSearchQueryValue($event)"
          (replaceTextChange)="replaceText.set($event)"
          (replaceToggled)="replaceOpen.set(!replaceOpen())"
          (optionToggled)="toggleSearchOption($event)"
          (navigateMatch)="navigateMatch($event)"
          (replaceCurrent)="replaceCurrentMatch()"
          (replaceAll)="replaceAllMatches()"
          (closed)="closeFind()"
        />
      }

      <!-- Sticky Scroll Scope Header Bar (Prompt 022) -->
      @if (stickyScrollEnabled() && activeStickyLines().length > 0) {
        <dc-editor-sticky-bar
          [lines]="activeStickyLines()"
          (lineSelected)="goToPosition($event, 1)"
        />
      }

      <!-- Main Editor Area (Single, Split, or SVG Split-Preview) -->
      <div class="se-workspace">
        <ng-template #primaryPaneTpl>
          <div class="se-pane-body">
            <div
              #primaryViewport
              id="se-primary-viewport"
              class="se-viewport"
              role="textbox"
              aria-multiline="true"
              [attr.aria-readonly]="readOnly()"
              aria-label="Code editor"
              (wheel)="onViewportWheel($event, 'primary')"
              (mousedown)="onViewportMouseDown($event)"
              (click)="onViewportClick($event)"
              (pointerdown)="onViewportPointerDown($event)"
              (pointermove)="onViewportPointerMove($event)"
              (pointerup)="onViewportPointerUp($event)"
              (contextmenu)="onEditorContextMenu($event)"
            >
              <textarea
                #imeInput
                class="se-ime-capture"
                aria-label="Code editor input"
                [attr.aria-readonly]="readOnly()"
                [style.top.px]="imeTopPx()"
                [style.left.px]="imeLeftPx()"
                autocomplete="off"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                (focus)="onImeFocus()"
                (blur)="onImeBlur()"
                (compositionstart)="onCompositionStart()"
                (compositionend)="onCompositionEnd($event)"
                (input)="onImeInput($event)"
                (paste)="onImePaste($event)"
                (copy)="onImeCopy($event)"
                (cut)="onImeCut($event)"
                (keydown)="onEditorKeydown($event)"
              ></textarea>

              @if (showVerticalRuler()) {
                <div
                  class="se-vertical-ruler"
                  [style.left.px]="verticalRulerColumn() * charWidthPx() + 86"
                  aria-hidden="true"
                ></div>
              }

              @for (line of primaryLines(); track line.lineNumber) {
                @if (line.codeLenses.length > 0) {
                  <div class="se-codelens-row">
                    @for (lens of line.codeLenses; track lens.label) {
                      <button type="button" class="se-codelens-btn" (click)="onCodeLensClick(lens)">
                        {{ lens.label }}
                      </button>
                    }
                  </div>
                }
                <div
                  class="se-row"
                  [attr.data-line]="line.lineNumber"
                  [class.active-line]="line.isActiveLine"
                  [class.debug-line]="line.isDebugLine"
                  [class.whole-line-deco]="line.hasWholeLineDeco"
                >
                  <div class="se-gutter" (pointerdown)="onGutterPointerDown($event, line)">
                    @if (line.coverage; as cov) {
                      <span
                        class="se-cov-bar"
                        [attr.data-cov]="cov.status"
                        [title]="'Coverage: ' + cov.status + ' (' + cov.hits + ' hits)'"
                      ></span>
                    }
                    @if (line.gitHunk; as hunk) {
                      <button
                        type="button"
                        class="se-git-bar"
                        [attr.data-kind]="hunk.kind"
                        [attr.aria-label]="
                          'Inspect git ' + hunk.kind + ' hunk at line ' + line.lineNumber
                        "
                        title="Click to peek Git diff hunk"
                        (click)="toggleHunkPeek($event, hunk)"
                      ></button>
                    }
                    <span class="se-linenum">{{ line.displayLineNumber }}</span>
                    <span class="se-gutter-actions">
                      @if (line.breakpoint; as bp) {
                        <span
                          class="se-bp-dot"
                          [class.logpoint]="bp.kind === 'logpoint'"
                          [class.disabled]="!bp.enabled"
                          [title]="bp.condition ?? bp.logMessage ?? 'Breakpoint'"
                        >
                          <dc-icon
                            [name]="bp.kind === 'logpoint' ? 'logpoint' : 'breakpoint'"
                            [size]="10"
                            [tone]="bp.kind === 'logpoint' ? 'warning' : 'danger'"
                          />
                        </span>
                      }
                      @if (line.runnableScript; as scriptName) {
                        <button
                          type="button"
                          class="se-run-btn"
                          [attr.aria-label]="'Run script ' + scriptName"
                          [title]="'Run ' + scriptName"
                          (click)="onRunScript($event, scriptName)"
                        >
                          <dc-icon name="play" [size]="15" tone="success" />
                        </button>
                      }
                      @if (line.gutterKind === 'error' || line.gutterKind === 'warning') {
                        <span class="se-gutter-badge" aria-hidden="true">
                          <dc-icon
                            [name]="line.gutterKind === 'error' ? 'error' : 'warning'"
                            [size]="12"
                            [tone]="line.gutterKind === 'error' ? 'danger' : 'warning'"
                          />
                        </span>
                      }
                      @if (line.foldRange) {
                        <button
                          type="button"
                          class="se-fold-btn"
                          [class.folded]="line.isFoldedHeader"
                          [attr.aria-label]="
                            (line.isFoldedHeader ? 'Unfold' : 'Fold') + ' line ' + line.lineNumber
                          "
                          (click)="toggleFold($event, line.lineNumber)"
                        >
                          <dc-icon
                            [name]="line.isFoldedHeader ? 'fold-right' : 'fold-down'"
                            [size]="12"
                            tone="muted"
                          />
                        </button>
                      }
                    </span>
                  </div>

                  <div
                    class="se-code-line"
                    [attr.data-line]="line.lineNumber"
                    (pointerdown)="onCodeLinePointerDown($event, line)"
                    (dblclick)="onCodeLineDoubleClick($event, line)"
                  >
                    @for (rect of line.selectionRects; track $index) {
                      <span
                        class="se-sel-rect"
                        [style.left.px]="rect.startCol * charWidthPx() + 12"
                        [style.width.px]="rect.widthCols * charWidthPx()"
                        aria-hidden="true"
                      ></span>
                    }
                    @for (rp of line.remotePresences; track rp.participantId) {
                      @if (rp.selectionStartCol !== null && rp.selectionWidthCols > 0) {
                        <span
                          class="se-remote-sel"
                          [style.--se-remote-color]="rp.colorToken"
                          [style.left.px]="rp.selectionStartCol * charWidthPx() + 12"
                          [style.width.px]="rp.selectionWidthCols * charWidthPx()"
                          aria-hidden="true"
                        ></span>
                      }
                    }
                    @for (swatch of line.colors; track swatch.startCol) {
                      <button
                        type="button"
                        class="se-color-swatch"
                        [style.background-color]="swatch.hex"
                        [attr.aria-label]="'Edit color ' + swatch.raw"
                        [title]="'Click to edit color ' + swatch.raw"
                        (pointerdown)="$event.stopPropagation()"
                        (click)="openColorPicker($event, swatch)"
                      ></button>
                    }
                    @for (seg of line.segments; track seg.key) {
                      <span
                        [class]="
                          seg.tokenClass +
                          (seg.decoClass ? ' ' + seg.decoClass : '') +
                          (seg.bracketClass ? ' ' + seg.bracketClass : '')
                        "
                        [attr.title]="seg.tooltip"
                        >{{ seg.text }}</span
                      >
                    }
                    @if (line.segments.length === 0) {
                      <span class="se-empty-line">&nbsp;</span>
                    }
                    @if (line.isFoldedHeader) {
                      <button
                        type="button"
                        class="se-fold-chip"
                        (pointerdown)="$event.stopPropagation()"
                        (click)="toggleFold($event, line.lineNumber)"
                      >
                        ... ({{ line.foldedLineCount }} lines)
                      </button>
                    }
                    @for (hint of line.inlayHints; track hint.column + hint.label) {
                      <span class="se-inlay-hint" aria-hidden="true">{{ hint.label }}</span>
                    }
                    @if (line.isActiveLine && activeGhostText(); as ghost) {
                      <span class="se-ghost-text" aria-hidden="true">{{ ghost }}</span>
                    }
                    @if (line.inlineDebugValue; as dbgVal) {
                      <span
                        class="se-debug-inline"
                        [class.changed]="dbgVal.changed"
                        aria-hidden="true"
                      >
                        {{ dbgVal.label }}
                      </span>
                    }
                    @if (line.blame; as blame) {
                      <span class="se-blame-inline" aria-hidden="true">
                        {{ blame.author }}, {{ blame.relativeTime }} - {{ blame.summary }}
                      </span>
                    }
                    @if (showErrorLens() && line.inlineDiagnostic; as diag) {
                      <span
                        class="se-error-lens"
                        [attr.data-severity]="diag.severity"
                        aria-hidden="true"
                      >
                        {{ diag.message }}
                      </span>
                    }
                    @for (rp of line.remotePresences; track rp.participantId) {
                      <span
                        class="se-remote-caret"
                        [style.--se-remote-color]="rp.colorToken"
                        [style.left.px]="rp.caretVisualCol * charWidthPx() + 12"
                        aria-hidden="true"
                      >
                        <span class="se-remote-flag">{{ rp.name }}</span>
                      </span>
                    }
                    @for (col of line.caretCols; track $index) {
                      <span
                        class="se-caret"
                        [class.block]="blockCaret()"
                        [style.left.px]="col * charWidthPx() + 12"
                        aria-hidden="true"
                      ></span>
                    }
                  </div>
                </div>

                @if (
                  activeHunkPeek()?.startLine === line.lineNumber && activeHunkPeek();
                  as peekHunk
                ) {
                  <dc-editor-hunk-peek
                    [hunk]="peekHunk"
                    (stageHunk)="stageGitHunk.emit($event)"
                    (revertHunk)="revertGitHunk.emit($event)"
                    (closed)="activeHunkPeek.set(null)"
                  />
                }
              }

              @if (peekLocations().length > 0) {
                <dc-editor-peek-zone
                  [title]="peekTitle()"
                  [locations]="peekLocations()"
                  (openLocation)="onPeekOpenLocation($event)"
                  (closed)="peekLocations.set([])"
                />
              }
            </div>

            <!-- Virtual Vertical Scrollbar (Prompt 021) -->
            <div
              class="se-vscroll"
              role="scrollbar"
              aria-label="Vertical editor scrollbar"
              aria-controls="se-primary-viewport"
              aria-orientation="vertical"
              [attr.aria-valuemin]="1"
              [attr.aria-valuemax]="primaryFrame()?.totalLines ?? 1"
              [attr.aria-valuenow]="primaryFirstLine()"
              (pointerdown)="onVScrollPointerDown($event)"
              (pointermove)="onVScrollPointerMove($event)"
              (pointerup)="onVScrollPointerUp($event)"
            >
              <div
                class="se-vscroll-thumb"
                [style.top.%]="vScrollTopPct()"
                [style.height.%]="vScrollHeightPct()"
              ></div>
            </div>

            @if (minimapEnabled() && !largeFileMode()) {
              <dc-editor-minimap
                [lines]="minimapSampleLines()"
                [totalLines]="primaryFrame()?.totalLines ?? 1"
                [firstLine]="primaryFirstLine()"
                [visibleRows]="effectiveVisibleRows()"
                [stripes]="overviewStripes()"
                (scrollToLine)="scrollPrimaryToLine($event)"
              />
            }
          </div>
        </ng-template>

        @if (isSvgActiveBuffer() && svgViewMode() === 'preview') {
          <div class="se-pane se-pane-primary">
            <dc-editor-svg-preview
              [source]="activeBufferFullText()"
              [fileName]="activeBuffer()?.title ?? 'graphic.svg'"
              [embedded]="true"
              (sourceChange)="replaceActiveBufferContent($event)"
            />
          </div>
        } @else if (isSvgActiveBuffer() && svgViewMode() === 'split') {
          <dc-split-pane
            direction="horizontal"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
            </div>
            <div dcSplitSecond class="se-pane se-pane-secondary">
              <dc-editor-svg-preview
                [source]="activeBufferFullText()"
                [fileName]="activeBuffer()?.title ?? 'graphic.svg'"
                [embedded]="true"
                (sourceChange)="replaceActiveBufferContent($event)"
              />
            </div>
          </dc-split-pane>
        } @else if (isMarkdownActiveBuffer() && markdownViewMode() === 'preview') {
          <div class="se-pane se-pane-primary">
            <article
              class="se-md-preview-pane"
              aria-label="Markdown live preview"
              [innerHTML]="markdownPreviewHtml()"
            ></article>
          </div>
        } @else if (isMarkdownActiveBuffer() && markdownViewMode() === 'split') {
          <dc-split-pane
            direction="horizontal"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
            </div>
            <div dcSplitSecond class="se-pane se-pane-secondary">
              <article
                class="se-md-preview-pane"
                aria-label="Markdown live preview"
                [innerHTML]="markdownPreviewHtml()"
              ></article>
            </div>
          </dc-split-pane>
        } @else if (splitEnabled()) {
          <dc-split-pane
            [direction]="splitDirection()"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
            </div>

            <div
              dcSplitSecond
              class="se-pane se-pane-secondary"
              [class.se-pane-dimmed]="dimInactivePane() && editorFocused()"
            >
              <div class="se-split-header">
                <span class="se-split-title">{{ secondaryBufferTitle() }}</span>
                <div class="se-split-header-actions">
                  @if (secondaryBufferIsMoved()) {
                    <button
                      type="button"
                      class="se-action-btn"
                      title="Move tab back to primary pane"
                      (click)="restoreMovedSecondaryBuffer()"
                    >
                      Move Back
                    </button>
                  }
                  <button
                    type="button"
                    class="se-icon-btn"
                    aria-label="Close split pane"
                    title="Close Split"
                    (click)="toggleSplitView()"
                  >
                    <dc-icon name="close" [size]="11" />
                  </button>
                </div>
              </div>
              <div
                class="se-viewport"
                role="region"
                aria-label="Secondary split code editor"
                (wheel)="onViewportWheel($event, 'secondary')"
              >
                @for (line of secondaryLines(); track line.lineNumber) {
                  <div class="se-row" [class.active-line]="line.isActiveLine">
                    <div class="se-gutter">
                      <span class="se-linenum">{{ line.displayLineNumber }}</span>
                    </div>
                    <div class="se-code-line se-code-readonly">
                      @for (seg of line.segments; track seg.key) {
                        <span
                          [class]="
                            seg.tokenClass +
                            (seg.decoClass ? ' ' + seg.decoClass : '') +
                            (seg.bracketClass ? ' ' + seg.bracketClass : '')
                          "
                          >{{ seg.text }}</span
                        >
                      }
                      @if (line.segments.length === 0) {
                        <span class="se-empty-line">&nbsp;</span>
                      }
                    </div>
                  </div>
                }
              </div>
            </div>
          </dc-split-pane>
        } @else {
          <div class="se-pane se-pane-primary">
            <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
          </div>
        }

        <!-- Floating Editor Overlays (IntelliSense, Hover, Signature, Code Actions, Rename, Color Picker, Clipboard History) -->
        @if (completionOpen() && completionItems().length > 0) {
          <dc-editor-completion-popup
            [items]="completionItems()"
            [activeIndex]="completionIndex()"
            (activeIndexChange)="completionIndex.set($event)"
            (accepted)="acceptCompletion($event)"
          />
        }

        <dc-editor-floating-overlays
          [signatureHelp]="signatureHelp()"
          [hoverCard]="hoverCard()"
          [codeActionsOpen]="codeActionsOpen()"
          [codeActions]="activeCodeActions()"
          [inlineRenameOpen]="inlineRenameOpen()"
          [inlineRenameDraft]="inlineRenameDraft()"
          (signatureClosed)="signatureHelp.set(null)"
          (hoverClosed)="hoverCard.set(null)"
          (peekRequested)="openPeekDefinition()"
          (renameRequested)="openInlineRename()"
          (codeActionSelected)="applyCodeAction($event)"
          (renameDraftChange)="inlineRenameDraft.set($event)"
          (renameCommitted)="commitInlineRename()"
          (renameCanceled)="inlineRenameOpen.set(false)"
        />

        @if (activeColorPicker(); as colorReq) {
          <dc-editor-color-picker
            [request]="colorReq"
            (applied)="applyColorPicker($event)"
            (closed)="activeColorPicker.set(null)"
          />
        }

        @if (clipboardHistoryOpen()) {
          <dc-editor-clipboard-popup
            [entries]="clipboard.history()"
            (selected)="pasteFromHistory($event)"
            (closed)="clipboardHistoryOpen.set(false)"
          />
        }

        @if (fileTypePickerBuffer(); as targetBuf) {
          <dc-editor-file-type-picker
            [targetTitle]="targetBuf.title"
            [currentLanguage]="targetBuf.language"
            [hasOverride]="hasFileTypeOverride(targetBuf.id)"
            (languageSelected)="applyFileTypeOverride(targetBuf.id, $event)"
            (reverted)="revertFileTypeOverride(targetBuf.id)"
            (closed)="fileTypePickerBufferId.set(null)"
          />
        }

        @if (encodingPickerOpen()) {
          <dc-editor-encoding-picker
            [currentEncoding]="primaryFrame()?.encoding ?? 'utf8'"
            (encodingSelected)="applyEncodingChange($event)"
            (closed)="encodingPickerOpen.set(false)"
          />
        }
      </div>

      <!-- Clickable Status Strip (hidden when host IDE provides a unified status bar) -->
      @if (showStatusBar()) {
        <footer class="se-status" aria-label="Editor status bar">
          <div class="se-status-left">
            <span class="se-status-item">{{ caretLabel() }}</span>
            @if (selectionLabel(); as selInfo) {
              <span class="se-status-item se-status-accent">{{ selInfo }}</span>
            }
          </div>
          <div class="se-status-right">
            <button
              type="button"
              class="se-status-btn se-lock-btn"
              [class.active]="readOnly()"
              [attr.aria-pressed]="readOnly()"
              [attr.aria-label]="readOnly() ? 'Disable read-only mode' : 'Enable read-only mode'"
              [title]="readOnly() ? 'Read-Only (click to unlock)' : 'Writable (click to lock)'"
              (click)="toggleReadOnly()"
            >
              <dc-icon
                [name]="readOnly() ? 'lock' : 'unlock'"
                [size]="11"
                [tone]="readOnly() ? 'warning' : 'muted'"
              />
              <span>{{ readOnly() ? 'Read-Only' : 'RW' }}</span>
            </button>
            <button
              type="button"
              class="se-status-btn"
              aria-label="Cycle line number mode"
              title="Cycle Absolute / Relative / Hybrid line numbers"
              (click)="cycleLineNumberMode()"
            >
              Ln: {{ lineNumberMode() }}
            </button>
            <button
              type="button"
              class="se-status-btn"
              [class.active]="activeBufferHasFileTypeOverride()"
              aria-label="Override file type"
              title="Click to Override File Type"
              (click)="openActiveFileTypePicker()"
            >
              {{ languageLabel() }}
            </button>
            <button
              type="button"
              class="se-status-btn"
              [class.active]="encodingPickerOpen()"
              aria-label="Change file encoding"
              title="Reopen or Save with Encoding"
              (click)="toggleEncodingPicker()"
            >
              {{ encodingLabel() }}
            </button>
            <button
              type="button"
              class="se-status-btn"
              aria-label="Toggle line ending"
              title="Click to cycle LF / CRLF / CR"
              (click)="cycleLineEnding()"
            >
              {{ lineEndingLabel() }}
            </button>
            <button
              type="button"
              class="se-status-btn"
              aria-label="Toggle indentation style"
              title="Click to toggle spaces and tabs"
              (click)="toggleIndentStyle()"
            >
              {{ indentLabel() }}
            </button>
            <button
              type="button"
              class="se-status-btn"
              aria-label="Reset editor font size"
              title="Cmd/Ctrl+Wheel to zoom; click to reset"
              (click)="fontSize.set(13)"
            >
              {{ fontSize() }}px
            </button>
          </div>
        </footer>
      }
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
      color: var(--ed-text);
      background: var(--ed-bg);
      font-family: var(--dc-font-ui);
    }

    :host(.se-ligatures) .se-viewport {
      font-variant-ligatures: contextual common-ligatures;
    }

    :host(.se-word-wrap) .se-code-line {
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }

    :host(.se-dim-inactive) .se-pane-primary,
    .se-pane-dimmed {
      opacity: 0.72;
      transition: opacity 150ms ease;
    }

    .se-shell {
      position: relative;
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      border: none;
      border-radius: inherit;
      overflow: hidden;
      background: var(--ed-bg);
    }

    .se-tabbar {
      display: flex;
      align-items: stretch;
      justify-content: space-between;
      gap: 8px;
      padding: 0 8px 0 0;
      min-height: 36px;
      background: var(--dc-bg-tabwell);
      box-shadow: inset 0 -1px 0 var(--dc-border-subtle);
    }

    .se-tabs {
      display: flex;
      align-items: flex-end;
      flex: 1 1 auto;
      gap: 0;
      height: 36px;
      overflow-x: auto;
      overflow-y: hidden;
      scrollbar-width: none;
      min-width: 0;
      padding: 0;
      margin: 0;
    }

    .se-new-tab-btn {
      align-self: center;
      flex-shrink: 0;
    }

    .se-tabs::-webkit-scrollbar {
      display: none;
    }

    .se-tab {
      position: relative;
      display: inline-flex;
      align-items: center;
      height: 36px;
      box-sizing: border-box;
      border: 1px solid transparent;
      border-bottom: none;
      border-radius: 8px 8px 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      flex-shrink: 0;
      transition:
        background-color 110ms ease,
        color 110ms ease,
        border-color 110ms ease;
    }

    .se-tab:hover:not(.active) {
      height: 35px;
      margin-bottom: 1px;
      background: var(--dc-bg-hover);
      color: var(--dc-text);
      border-radius: 8px 8px 0 0;
    }

    .se-tab.active {
      background: var(--ed-bg);
      color: var(--dc-text);
      font-weight: 600;
      z-index: 2;
      border: 1px solid var(--dc-border-subtle);
      border-bottom: none;
      border-radius: 8px 8px 0 0;
    }

    .se-tab.active:first-child {
      border-left-color: transparent;
      border-top-left-radius: 0;
    }

    .se-tab.preview .se-tab-title {
      font-style: italic;
    }

    .se-tab-select {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      border: none;
      background: transparent;
      color: inherit;
      font-size: 12px;
      font-weight: inherit;
      padding: 4px 6px 4px 11px;
      cursor: pointer;
    }

    .se-tab-close {
      margin-right: 4px;
      opacity: 0;
      transition:
        opacity 110ms ease,
        background-color 110ms ease;
    }

    .se-tab.active .se-tab-close,
    .se-tab:hover .se-tab-close,
    .se-tab-close:focus-visible {
      opacity: 0.75;
    }

    .se-tab-close:hover {
      opacity: 1;
    }

    .se-tab-close,
    .se-icon-btn,
    .se-action-btn,
    .se-status-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 4px 7px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .se-tab-close {
      padding: 3px;
      border-radius: 5px;
    }

    .se-tabs > .se-icon-btn {
      height: 28px;
      align-self: center;
      margin: 0 4px;
    }

    .se-tab-close:hover,
    .se-icon-btn:hover,
    .se-action-btn:hover,
    .se-status-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .se-action-btn.active,
    .se-icon-btn.active,
    .se-status-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }

    .se-dirty-dot {
      width: 6px;
      height: 6px;
      border-radius: 999px;
      background: var(--dc-accent);
      display: inline-block;
    }

    .se-tab-actions,
    .se-svg-mode-group,
    .se-md-mode-group,
    .se-split-header-actions {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      flex-shrink: 0;
    }

    .se-md-mode-group {
      padding: 2px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      gap: 2px;
    }

    .se-md-mode-btn {
      padding: 3px 6px;
      border-radius: 5px;
    }

    .se-md-mode-btn.active {
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-sm);
    }

    .se-md-preview-pane {
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: auto;
      padding: 20px 28px 36px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-ui);
      font-size: 14px;
      line-height: 1.65;
    }

    .se-md-preview-pane :first-child {
      margin-top: 0;
    }

    .se-md-preview-pane h1,
    .se-md-preview-pane h2,
    .se-md-preview-pane h3,
    .se-md-preview-pane h4 {
      color: var(--dc-text);
      font-weight: 700;
      line-height: 1.3;
      margin: 1.25em 0 0.5em;
    }

    .se-md-preview-pane h1 {
      font-size: 1.85em;
      padding-bottom: 0.25em;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-md-preview-pane h2 {
      font-size: 1.4em;
      padding-bottom: 0.2em;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-md-preview-pane h3 {
      font-size: 1.15em;
    }

    .se-md-preview-pane p {
      margin: 0.65em 0;
    }

    .se-md-preview-pane ul,
    .se-md-preview-pane ol {
      margin: 0.6em 0;
      padding-left: 1.6em;
    }

    .se-md-preview-pane li {
      margin: 0.3em 0;
    }

    .se-md-preview-pane code {
      font-family: var(--dc-font-mono);
      font-size: 0.9em;
      padding: 1px 5px;
      border-radius: 4px;
      background: var(--dc-bg-control);
      color: var(--dc-text);
    }

    .se-md-preview-pane pre {
      margin: 0.85em 0;
      padding: 12px 14px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
    }

    .se-md-preview-pane pre code {
      padding: 0;
      background: transparent;
      font-size: 12.5px;
      line-height: 1.55;
    }

    .se-md-preview-pane blockquote {
      margin: 0.8em 0;
      padding: 4px 12px;
      border-left: 3px solid var(--dc-accent);
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface-alt);
      border-radius: 0 var(--dc-radius-sm) var(--dc-radius-sm) 0;
    }

    .se-md-preview-pane table {
      width: 100%;
      border-collapse: collapse;
      margin: 0.85em 0;
      font-size: 13px;
    }

    .se-md-preview-pane th,
    .se-md-preview-pane td {
      border: 1px solid var(--dc-border-subtle);
      padding: 6px 10px;
      text-align: left;
    }

    .se-md-preview-pane th {
      background: var(--dc-bg-surface-alt);
      font-weight: 600;
    }

    .se-md-preview-pane a {
      color: var(--dc-accent);
      text-decoration: none;
    }

    .se-md-preview-pane a:hover {
      text-decoration: underline;
    }

    .se-md-preview-pane .dc-md-task-item {
      list-style: none;
      margin-left: -1.4em;
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .se-tab-actions {
      align-self: center;
      padding-bottom: 0;
    }

    .se-breadcrumbs {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 14px 4px;
      min-height: 26px;
      background: var(--ed-bg);
    }

    .se-breadcrumb-right {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .se-lightbulb-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      cursor: pointer;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
    }

    .se-lightbulb-btn:hover {
      background: var(--dc-bg-hover);
    }

    .se-workspace {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-pane {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      background: var(--ed-bg);
    }

    .se-pane-body {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-split-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 12px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-tabwell);
    }

    .se-viewport {
      position: relative;
      flex: 1 1 auto;
      overflow: hidden;
      font-family: var(--dc-font-mono);
      font-size: var(--ed-font-size, var(--dc-font-size-code));
      font-weight: var(--ed-font-weight, 400);
      line-height: var(--ed-line-height, 1.65);
      letter-spacing: var(--ed-letter-spacing, 0px);
      font-variant-numeric: tabular-nums;
      text-rendering: optimizeLegibility;
      -webkit-font-smoothing: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      padding: 4px 0;
      cursor: text;
    }

    :host-context(:root[data-ed-scheme-mode='dark']) .se-viewport {
      -webkit-font-smoothing: antialiased;
      -moz-osx-font-smoothing: grayscale;
    }

    .se-vertical-ruler {
      position: absolute;
      top: 0;
      bottom: 0;
      width: 1px;
      background: var(--ed-ruler);
      pointer-events: none;
      z-index: 1;
    }

    .se-vscroll {
      position: relative;
      width: 10px;
      flex: 0 0 10px;
      background: transparent;
      cursor: pointer;
      user-select: none;
    }

    .se-vscroll-thumb {
      position: absolute;
      left: 1px;
      right: 1px;
      min-height: 20px;
      border-radius: 999px;
      background: var(--dc-scrollbar-thumb);
    }

    .se-vscroll:hover .se-vscroll-thumb {
      background: var(--dc-scrollbar-thumb-hover);
    }

    .se-ime-capture {
      position: absolute;
      top: 0;
      left: 0;
      width: 2px;
      height: 1.55em;
      min-height: 18px;
      font-family: inherit;
      font-size: inherit;
      line-height: inherit;
      opacity: 0;
      color: transparent;
      background: transparent;
      caret-color: transparent;
      padding: 0;
      margin: 0;
      border: 0;
      outline: none;
      resize: none;
      overflow: hidden;
      pointer-events: none;
      user-select: text;
      -webkit-user-select: text;
    }

    .se-codelens-row {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 1px 12px 0 84px;
      font-family: var(--dc-font-ui);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .se-codelens-btn {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 0 2px;
      cursor: pointer;
    }

    .se-codelens-btn:hover {
      color: var(--dc-accent);
      text-decoration: underline;
    }

    .se-row {
      display: flex;
      align-items: stretch;
      min-height: 1.55em;
      user-select: none;
      -webkit-user-select: none;
    }

    .se-row.active-line {
      background: var(--ed-line-highlight);
    }

    .se-row.debug-line {
      background: var(--ed-diff-modified);
    }

    .se-gutter {
      position: relative;
      flex: 0 0 70px;
      display: inline-flex;
      align-items: center;
      justify-content: flex-start;
      gap: 4px;
      padding: 0 6px 0 8px;
      background: var(--ed-gutter-bg);
      color: var(--ed-gutter-fg);
      border-right: 1px solid var(--dc-border-subtle);
      user-select: none;
      cursor: pointer;
    }

    .se-row.active-line .se-linenum {
      color: var(--dc-text);
      font-weight: 600;
    }

    .se-linenum {
      font-variant-numeric: tabular-nums;
      font-size: 0.9em;
      min-width: 26px;
      text-align: right;
    }

    .se-gutter-actions {
      display: inline-flex;
      align-items: center;
      justify-content: flex-start;
      gap: 2px;
      flex: 1 1 auto;
      min-width: 24px;
    }

    .se-bp-dot {
      display: inline-flex;
      align-items: center;
    }

    .se-bp-dot.disabled {
      opacity: 0.35;
    }

    .se-cov-bar {
      position: absolute;
      left: 0;
      top: 0;
      bottom: 0;
      width: 3px;
    }

    .se-cov-bar[data-cov='covered'] {
      background: var(--dc-success);
    }

    .se-cov-bar[data-cov='partial'] {
      background: var(--dc-warning);
    }

    .se-cov-bar[data-cov='uncovered'] {
      background: var(--dc-danger);
    }

    .se-git-bar {
      position: absolute;
      right: 0;
      top: 1px;
      bottom: 1px;
      width: 3px;
      padding: 0;
      border: none;
      cursor: pointer;
      background: var(--dc-accent);
    }

    .se-git-bar[data-kind='added'] {
      background: var(--dc-success);
    }

    .se-git-bar[data-kind='deleted'] {
      background: var(--dc-danger);
    }

    .se-run-btn,
    .se-fold-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      padding: 1px;
      border-radius: 3px;
      cursor: pointer;
    }

    .se-fold-btn {
      opacity: 0;
      margin-left: auto;
      transition: opacity 120ms ease;
    }

    .se-gutter:hover .se-fold-btn,
    .se-fold-btn:focus-visible,
    .se-fold-btn.folded {
      opacity: 1;
    }

    .se-run-btn:hover,
    .se-fold-btn:hover {
      background: var(--dc-bg-hover);
    }

    .se-gutter-badge {
      display: inline-flex;
      align-items: center;
    }

    .se-code-line {
      position: relative;
      flex: 1 1 auto;
      display: inline-flex;
      align-items: center;
      color: inherit;
      font: inherit;
      text-align: left;
      white-space: pre;
      padding: 0 12px;
      margin: 0;
      cursor: text;
      min-width: 0;
    }

    .se-sel-rect {
      position: absolute;
      top: 0;
      bottom: 0;
      background: var(--ed-selection);
      border-radius: 2px;
      pointer-events: none;
    }

    :host(.se-unfocused) .se-sel-rect {
      background: var(--ed-selection-inactive);
    }

    .se-color-swatch {
      display: inline-block;
      width: 11px;
      height: 11px;
      padding: 0;
      border-radius: 2px;
      border: 1px solid var(--dc-border);
      margin-right: 4px;
      flex-shrink: 0;
      cursor: pointer;
    }

    .se-fold-chip {
      margin-left: 6px;
      padding: 1px 7px;
      border: none;
      border-radius: 999px;
      background: var(--dc-bg-control);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-ui);
      font-size: 10px;
      cursor: pointer;
    }

    .se-inlay-hint,
    .se-ghost-text,
    .se-debug-inline,
    .se-blame-inline,
    .se-error-lens,
    .se-remote-sel,
    .se-remote-caret,
    .se-remote-flag {
      pointer-events: none;
      user-select: none;
    }

    .se-inlay-hint {
      margin-left: 5px;
      padding: 0 4px;
      border-radius: 3px;
      background: var(--ed-inlay-bg);
      color: var(--ed-inlay-fg);
      font-size: 0.85em;
    }

    .se-ghost-text {
      color: var(--ed-ghost-fg);
      font-style: italic;
    }

    .se-debug-inline {
      margin-left: 14px;
      padding: 0 6px;
      border-radius: 3px;
      background: var(--ed-inlay-bg);
      color: var(--dc-accent);
      font-size: 0.85em;
    }

    .se-debug-inline.changed {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .se-blame-inline {
      margin-left: 18px;
      color: var(--ed-ghost-fg);
      font-family: var(--dc-font-ui);
      font-size: 11px;
    }

    .se-error-lens {
      margin-left: 14px;
      padding: 0 7px;
      border-radius: 3px;
      font-family: var(--dc-font-ui);
      font-size: 11px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      max-width: 420px;
      color: var(--dc-accent);
      background: color-mix(in srgb, var(--dc-accent) 12%, transparent);
    }

    .se-error-lens[data-severity='error'] {
      color: var(--dc-danger);
      background: color-mix(in srgb, var(--dc-danger) 14%, transparent);
    }

    .se-error-lens[data-severity='warning'] {
      color: var(--dc-warning);
      background: color-mix(in srgb, var(--dc-warning) 14%, transparent);
    }

    .se-remote-sel {
      position: absolute;
      inset: 0 auto 0 0;
      background: color-mix(in srgb, var(--se-remote-color, var(--dc-collab-1)) 24%, transparent);
      border-radius: 2px;
    }

    .se-remote-caret {
      position: absolute;
      inset: 0 auto 0 0;
      width: 2px;
      background: var(--se-remote-color, var(--dc-collab-1));
      z-index: 4;
    }

    .se-remote-flag {
      position: absolute;
      left: 0;
      top: -13px;
      padding: 0 5px;
      border-radius: 3px 3px 3px 0;
      background: var(--se-remote-color, var(--dc-collab-1));
      color: var(--dc-accent-fg);
      font-family: var(--dc-font-ui);
      font-size: 9px;
      font-weight: 600;
      line-height: 13px;
      white-space: nowrap;
    }

    .se-caret {
      position: absolute;
      top: 1px;
      bottom: 1px;
      width: 2px;
      background: var(--ed-caret);
      pointer-events: none;
      animation: se-caret-blink var(--ed-caret-blink-ms, 1050ms) ease-in-out infinite;
    }

    :host([data-caret-blink='false']) .se-caret {
      animation: none;
    }

    :host([data-caret-full-height='true']) .se-caret {
      top: 0;
      bottom: 0;
    }

    :host([data-show-line-numbers='false']) .se-linenum {
      display: none;
    }

    :host([data-show-color-previews='false']) .se-color-swatch {
      display: none;
    }

    :host(.se-unfocused) .se-caret {
      animation: none;
      opacity: 0.35;
    }

    .se-caret.block {
      width: 1ch;
      opacity: 0.45;
    }

    @keyframes se-caret-blink {
      0%,
      48% {
        opacity: 1;
      }
      55%,
      95% {
        opacity: 0.15;
      }
      100% {
        opacity: 1;
      }
    }

    .se-bracket-d0,
    .se-bracket-d1,
    .se-bracket-d2,
    .se-bracket-d3,
    .se-bracket-d4,
    .se-bracket-d5 {
      font-weight: 600;
    }
    .se-bracket-d0 {
      color: var(--ed-bracket-1);
    }
    .se-bracket-d1 {
      color: var(--ed-bracket-2);
    }
    .se-bracket-d2 {
      color: var(--ed-bracket-3);
    }
    .se-bracket-d3 {
      color: var(--ed-bracket-4);
    }
    .se-bracket-d4 {
      color: var(--ed-bracket-5);
    }
    .se-bracket-d5 {
      color: var(--ed-bracket-6);
    }
    .se-bracket-unmatched {
      color: var(--dc-danger);
      text-decoration: underline wavy var(--dc-danger);
    }

    .syn-keyword {
      color: var(--syn-keyword);
      background: var(--syn-keyword-bg, transparent);
      font-weight: var(--syn-keyword-weight, 500);
      font-style: var(--syn-keyword-style, normal);
      text-decoration: var(--syn-keyword-deco, none);
    }
    .syn-string {
      color: var(--syn-string);
      background: var(--syn-string-bg, transparent);
      font-weight: var(--syn-string-weight, normal);
      font-style: var(--syn-string-style, normal);
      text-decoration: var(--syn-string-deco, none);
    }
    .syn-number {
      color: var(--syn-number);
      background: var(--syn-number-bg, transparent);
      font-weight: var(--syn-number-weight, normal);
      font-style: var(--syn-number-style, normal);
      text-decoration: var(--syn-number-deco, none);
    }
    .syn-type {
      color: var(--syn-type);
      background: var(--syn-type-bg, transparent);
      font-weight: var(--syn-type-weight, normal);
      font-style: var(--syn-type-style, normal);
      text-decoration: var(--syn-type-deco, none);
    }
    .syn-function {
      color: var(--syn-function);
      background: var(--syn-function-bg, transparent);
      font-weight: var(--syn-function-weight, normal);
      font-style: var(--syn-function-style, normal);
      text-decoration: var(--syn-function-deco, none);
    }
    .syn-property {
      color: var(--syn-property);
      background: var(--syn-property-bg, transparent);
      font-weight: var(--syn-property-weight, normal);
      font-style: var(--syn-property-style, normal);
      text-decoration: var(--syn-property-deco, none);
    }
    .syn-comment {
      color: var(--syn-comment);
      background: var(--syn-comment-bg, transparent);
      font-weight: var(--syn-comment-weight, normal);
      font-style: var(--syn-comment-style, italic);
      text-decoration: var(--syn-comment-deco, none);
    }
    .syn-operator {
      color: var(--syn-operator);
      background: var(--syn-operator-bg, transparent);
      font-weight: var(--syn-operator-weight, normal);
      font-style: var(--syn-operator-style, normal);
      text-decoration: var(--syn-operator-deco, none);
    }
    .syn-plain {
      color: var(--ed-text);
    }

    .deco-error {
      text-decoration: underline wavy var(--dc-danger);
    }
    .deco-warning {
      text-decoration: underline wavy var(--dc-warning);
    }
    .deco-info {
      text-decoration: underline dotted var(--dc-accent);
    }
    .deco-hint {
      text-decoration: underline dotted var(--dc-text-muted);
    }
    .deco-deprecated {
      text-decoration: line-through;
    }
    .deco-unused {
      opacity: 0.65;
    }
    .deco-search-hit {
      background: var(--ed-selection);
      border-radius: 2px;
    }

    .se-status {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 2px 12px 3px;
      min-height: var(--dc-statusbar-h);
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--ed-bg);
      white-space: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .se-status-left,
    .se-status-right {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      flex-shrink: 0;
    }

    .se-status-accent {
      color: var(--dc-accent);
      font-weight: 600;
    }

    .se-status-btn {
      padding: 2px 6px;
    }

    .se-status-btn.active {
      font-weight: 600;
    }

    @media (forced-colors: active) {
      .se-shell {
        border: 1px solid CanvasText;
      }

      .se-tab.active {
        border: 1px solid CanvasText;
        border-bottom: 2px solid Highlight;
      }
    }

    @media (prefers-reduced-motion: reduce) {
      .se-tab,
      .se-tab-close {
        transition: none;
      }
    }
  `,
})
export class SuperEditorComponent {
  private readonly backend = inject(EDITOR_BACKEND_API);
  private readonly injector = inject(Injector);
  private readonly intelligence = inject(EDITOR_INTELLIGENCE_PROVIDER);
  readonly clipboard = inject(EditorClipboardService);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly destroyRef = inject(DestroyRef);

  readonly initialBuffers = input<readonly CreateBufferOptions[]>([]);
  readonly visibleRows = input<number>(40);
  readonly visibleCols = input<number>(160);
  readonly fontSize = model<number>(13);

  // External IDE data overlays (Git, Debugger, Test Coverage, Diagnostics, Collaboration)
  readonly gitHunks = input<readonly EditorGitHunk[]>([]);
  readonly blameAnnotations = input<readonly EditorBlameAnnotation[]>([]);
  readonly breakpoints = input<readonly EditorBreakpoint[]>([]);
  readonly inlineDebugValues = input<readonly EditorInlineDebugValue[]>([]);
  readonly activeDebugLine = input<number | null>(null);
  readonly coverageLines = input<readonly EditorCoverageLine[]>([]);
  readonly inlineDiagnostics = input<readonly EditorInlineDiagnostic[]>([]);
  readonly remotePresences = input<readonly EditorRemotePresence[]>([]);
  readonly followingUser = input<string | null>(null);
  readonly ignoredPaths = input<readonly string[]>([]);
  readonly unmodifiedPaths = input<readonly string[] | null>(null);
  readonly largeFileLineThreshold = input<number>(10000);

  // Visual & behavioral editor toggles
  readonly readOnly = model<boolean>(false);
  readonly showErrorLens = model<boolean>(true);
  readonly typewriterScroll = model<boolean>(false);
  readonly dimInactivePane = input<boolean>(false);
  readonly minimapEnabled = model<boolean>(true);
  readonly stickyScrollEnabled = model<boolean>(true);
  readonly wordWrap = model<boolean>(false);
  readonly bracketColorization = model<boolean>(true);
  readonly showInlayHints = model<boolean>(true);
  readonly showCodeLens = model<boolean>(true);
  readonly showInlineBlame = model<boolean>(true);
  readonly showWhitespace = model<boolean>(false);
  readonly showVerticalRuler = model<boolean>(true);
  readonly verticalRulerColumn = input<number>(100);
  readonly fontLigatures = model<boolean>(true);
  readonly blockCaret = model<boolean>(false);
  readonly colorCodedTabs = model<boolean>(true);
  readonly showStatusBar = input<boolean>(true);
  readonly showLineNumbers = input<boolean>(true);
  readonly caretBlinkEnabled = input<boolean>(true);
  readonly caretBlinkMs = input<number>(1050);
  readonly fullLineHeightCaret = input<boolean>(false);
  readonly showColorPreviews = input<boolean>(true);
  readonly mouseWheelZoom = input<boolean>(true);
  readonly dragAndDropCode = input<boolean>(true);
  readonly lineNumberMode = model<LineNumberMode>('absolute');

  readonly activeBufferChange = output<BufferSummary | null>();
  readonly activeFrameChange = output<ViewportFrame | null>();
  readonly bufferSaved = output<BufferSummary>();
  readonly runScript = output<string>();
  readonly breadcrumbSelected = output<BreadcrumbSegment>();
  readonly breakpointToggled = output<number>();
  readonly stageGitHunk = output<EditorGitHunk>();
  readonly revertGitHunk = output<EditorGitHunk>();
  readonly codeLensActivated = output<EditorCodeLens>();
  readonly tabActionRequested = output<EditorTabActionEvent>();
  readonly resumeFollow = output<void>();
  readonly compareWithClipboardRequested = output<{
    readonly title: string;
    readonly left: string;
    readonly right: string;
  }>();

  private readonly imeInput = viewChild<ElementRef<HTMLTextAreaElement>>('imeInput');
  private readonly findBar = viewChild(EditorFindBarComponent);
  private readonly primaryViewport = viewChild<ElementRef<HTMLElement>>('primaryViewport');

  readonly buffers = signal<BufferSummary[]>([]);
  readonly activeBufferId = signal<string | null>(null);
  readonly secondaryBufferId = signal<string | null>(null);
  readonly primaryFrame = signal<ViewportFrame | null>(null);
  readonly secondaryFrame = signal<ViewportFrame | null>(null);
  readonly primaryFirstLine = signal<number>(1);
  readonly primaryFirstCol = signal<number>(0);
  readonly secondaryFirstLine = signal<number>(1);
  readonly splitEnabled = signal<boolean>(false);
  readonly splitDirection = signal<'horizontal' | 'vertical'>('horizontal');
  readonly splitRatio = signal<number>(0.5);
  readonly editorFocused = signal<boolean>(false);
  readonly measuredRows = signal<number | null>(null);

  // Tab management (Pinned, Preview, Reopen Closed, Reorder, Split-and-Move)
  readonly pinnedTabIds = signal<readonly string[]>([]);
  readonly previewBufferId = signal<string | null>(null);
  readonly secondaryOnlyBufferIds = signal<readonly string[]>([]);
  readonly fileTypePickerBufferId = signal<string | null>(null);
  readonly fileTypeOverrides = signal<Readonly<Record<string, LanguageId>>>({});
  readonly encodingPickerOpen = signal<boolean>(false);
  readonly ignoredInFiles = signal<Readonly<Record<string, readonly string[]>>>({});
  readonly largeFileMode = signal<boolean>(false);
  readonly readOnlyHint = signal<string | null>(null);
  readonly followPaused = signal<boolean>(false);
  readonly svgViewMode = signal<SvgPreviewMode>('split');
  readonly svgModes: readonly { readonly id: SvgPreviewMode; readonly label: string }[] = [
    { id: 'source', label: 'Source' },
    { id: 'split', label: 'Split' },
    { id: 'preview', label: 'Preview' },
  ];
  readonly markdownViewMode = signal<MarkdownPreviewMode>('split');
  readonly markdownModes: readonly {
    readonly id: MarkdownPreviewMode;
    readonly icon: DcIconName;
    readonly title: string;
  }[] = [
    { id: 'source', icon: 'file-text', title: 'Editor Only' },
    { id: 'split', icon: 'split-horizontal', title: 'Editor and Preview (Split)' },
    { id: 'preview', icon: 'file-image', title: 'Preview Only' },
  ];
  private readonly closedTabStack: ClosedTabRecord[] = [];
  private readonly largeFileAcknowledged = new Set<string>();
  private savedBeforeLargeFile: {
    readonly minimap: boolean;
    readonly wordWrap: boolean;
    readonly sticky: boolean;
    readonly inlay: boolean;
    readonly codeLens: boolean;
  } | null = null;
  private readOnlyHintTimer: ReturnType<typeof setTimeout> | null = null;
  private draggedTabId: string | null = null;

  // Folding & Full-Text Mirror (for AST/Sticky/Minimap/IntelliSense)
  readonly activeBufferFullText = signal<string>('');
  readonly collapsedFoldStarts = signal<ReadonlySet<number>>(new Set());

  // Find & Replace
  readonly findOpen = signal<boolean>(false);
  readonly replaceOpen = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly replaceText = signal<string>('');
  readonly searchOptions = signal<SearchOptions>({
    caseSensitive: false,
    wholeWord: false,
    regex: false,
    preserveCase: false,
    inSelection: false,
  });
  readonly searchMatches = signal<SearchMatch[]>([]);
  readonly activeMatchIndex = signal<number>(0);
  readonly isComposing = signal<boolean>(false);
  private lastCompositionEndAt: number | null = null;
  private lastHandledEnterAt: number | null = null;
  private lastHandledTabAt: number | null = null;
  private editChain: Promise<void> = Promise.resolve();

  // Overlays
  readonly completionOpen = signal<boolean>(false);
  readonly completionItems = signal<readonly EditorCompletionItem[]>([]);
  readonly completionIndex = signal<number>(0);
  readonly signatureHelp = signal<EditorSignatureHelp | null>(null);
  readonly hoverCard = signal<EditorHoverCard | null>(null);
  readonly codeActionsOpen = signal<boolean>(false);
  readonly activeCodeActions = signal<readonly EditorCodeActionItem[]>([]);
  readonly peekLocations = signal<readonly EditorPeekLocation[]>([]);
  readonly peekTitle = signal<string>('Peek Definition');
  readonly inlineRenameOpen = signal<boolean>(false);
  readonly inlineRenameDraft = signal<string>('');
  private inlineRenameOriginal = '';
  readonly activeColorPicker = signal<ActiveColorPickerRequest | null>(null);
  readonly clipboardHistoryOpen = signal<boolean>(false);
  readonly activeHunkPeek = signal<EditorGitHunk | null>(null);

  // Pointer drag selection state
  private dragMode: 'none' | 'char' | 'word' | 'line' | 'block' | 'moveText' | 'vscroll' = 'none';
  private dragAnchor: EditorPosition | null = null;
  private dragCopyOnly = false;
  private lastClickTimeMs = 0;
  private lastClickLine = -1;
  private clickStreak = 0;

  readonly charWidthPx = computed(() =>
    measureMonospaceCharWidth('JetBrains Mono, Menlo, monospace', this.fontSize()),
  );

  readonly imeTopPx = computed(() => {
    const frame = this.primaryFrame();
    if (!frame) return 4;
    const rowIdx = Math.max(0, frame.caret.line - frame.firstLine);
    return Math.round(4 + rowIdx * this.fontSize() * 1.65);
  });

  readonly imeLeftPx = computed(() => {
    const frame = this.primaryFrame();
    if (!frame) return 86;
    const lineObj = frame.lines.find((l) => l.lineNumber === frame.caret.line);
    const col0 = Math.max(0, frame.caret.column - 1 - frame.firstCol);
    const visualCol = lineObj
      ? charColToVisualCol(lineObj.text, col0, Math.max(1, frame.indentStyle.size))
      : col0;
    return Math.round(74 + 12 + visualCol * this.charWidthPx());
  });

  readonly effectiveVisibleRows = computed(() =>
    Math.max(8, this.measuredRows() ?? this.visibleRows()),
  );

  readonly activeBuffer = computed(
    () => this.buffers().find((b) => b.id === this.activeBufferId()) ?? null,
  );

  readonly isSvgActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    const target = (buf?.path ?? buf?.title ?? '').toLowerCase();
    return target.endsWith('.svg');
  });

  readonly isMarkdownActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    if (!buf) return false;
    if (buf.language === 'markdown') return true;
    const target = (buf.path ?? buf.title ?? '').toLowerCase();
    return target.endsWith('.md') || target.endsWith('.markdown') || target.endsWith('.mdx');
  });

  readonly markdownPreviewHtml = computed(() => {
    if (!this.isMarkdownActiveBuffer()) {
      return '';
    }
    return renderMarkdownGfm(this.activeBufferFullText()).html;
  });

  readonly fileTypePickerBuffer = computed(() => {
    const id = this.fileTypePickerBufferId();
    if (!id) return null;
    return this.buffers().find((b) => b.id === id) ?? null;
  });

  readonly activeBufferHasFileTypeOverride = computed(() => {
    const id = this.activeBufferId();
    return id !== null && this.hasFileTypeOverride(id);
  });

  readonly secondaryBufferIsMoved = computed(() => {
    const secId = this.secondaryBufferId();
    return secId !== null && this.secondaryOnlyBufferIds().includes(secId);
  });

  readonly orderedBuffers = computed(() => {
    const pinned = new Set(this.pinnedTabIds());
    const moved = this.splitEnabled() ? new Set(this.secondaryOnlyBufferIds()) : new Set<string>();
    const visible = this.buffers().filter((b) => !moved.has(b.id));
    const pool = visible.length > 0 ? visible : this.buffers();
    return [...pool.filter((b) => pinned.has(b.id)), ...pool.filter((b) => !pinned.has(b.id))];
  });

  readonly secondaryBufferTitle = computed(() => {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    return this.buffers().find((b) => b.id === id)?.title ?? 'Split View';
  });

  readonly foldRanges = computed<readonly FoldRange[]>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text) return [];
    return computeFoldRangesClient(text, frame.language);
  });

  readonly activeStickyLines = computed<readonly StickyLine[]>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text || this.primaryFirstLine() <= 1 || this.largeFileMode()) return [];
    return computeStickyLinesClient(text, frame.language, this.primaryFirstLine(), 4);
  });

  readonly activeInlayHints = computed<readonly EditorInlayHint[]>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text || !this.showInlayHints() || this.largeFileMode()) return [];
    return this.intelligence.provideInlayHints(text, frame.language);
  });

  readonly activeCodeLenses = computed<readonly EditorCodeLens[]>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text || !this.showCodeLens() || this.largeFileMode()) return [];
    return this.intelligence.provideCodeLenses(text, frame.language);
  });

  readonly activeGhostText = computed<string | null>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text || !this.editorFocused() || this.readOnly()) return null;
    return this.intelligence.provideGhostCompletion(text, frame.language, frame.caret);
  });

  readonly primaryLines = computed(() =>
    buildRenderedLines(this.primaryFrame(), {
      lineNumberMode: this.lineNumberMode(),
      bracketColorization: this.bracketColorization() && !this.largeFileMode(),
      foldRanges: this.largeFileMode() ? [] : this.foldRanges(),
      collapsedStarts: this.collapsedFoldStarts(),
      gitHunks: this.gitHunks(),
      breakpoints: this.breakpoints(),
      coverageLines: this.coverageLines(),
      blameAnnotations: this.blameAnnotations(),
      inlineDebugValues: this.inlineDebugValues(),
      inlineDiagnostics: this.inlineDiagnostics(),
      remotePresences: this.remotePresences(),
      activeDebugLine: this.activeDebugLine(),
      codeLenses: this.activeCodeLenses(),
      inlayHints: this.activeInlayHints(),
      showInlayHints: this.showInlayHints() && !this.largeFileMode(),
      showCodeLens: this.showCodeLens() && !this.largeFileMode(),
      showInlineBlame: this.showInlineBlame(),
      showWhitespace: this.showWhitespace(),
    }),
  );

  readonly secondaryLines = computed(() =>
    buildRenderedLines(this.secondaryFrame(), {
      lineNumberMode: this.lineNumberMode(),
      bracketColorization: this.bracketColorization(),
      foldRanges: [],
      collapsedStarts: new Set(),
      gitHunks: [],
      breakpoints: [],
      coverageLines: [],
      blameAnnotations: [],
      inlineDebugValues: [],
      inlineDiagnostics: [],
      remotePresences: [],
      activeDebugLine: null,
      codeLenses: [],
      inlayHints: [],
      showInlayHints: false,
      showCodeLens: false,
      showInlineBlame: false,
      showWhitespace: this.showWhitespace(),
    }),
  );

  readonly minimapSampleLines = computed(() => {
    const text = this.activeBufferFullText();
    if (text) return text.split('\n').slice(0, 200);
    return (this.primaryFrame()?.lines ?? []).map((l) => l.text);
  });

  readonly overviewStripes = computed<readonly ScrollbarStripe[]>(() => {
    const frame = this.primaryFrame();
    if (!frame) return [];
    const total = Math.max(1, frame.totalLines);
    const stripes: ScrollbarStripe[] = [];
    for (const d of frame.decorations) {
      if (d.kind === 'error' || d.kind === 'warning' || d.kind === 'searchHit') {
        stripes.push({
          lineNumber: d.lineNumber,
          positionRatio: Math.min(1, Math.max(0, (d.lineNumber - 1) / total)),
          kind: d.kind,
          tooltip: d.message ?? null,
        });
      }
    }
    for (const h of this.gitHunks()) {
      stripes.push({
        lineNumber: h.startLine,
        positionRatio: Math.min(1, Math.max(0, (h.startLine - 1) / total)),
        kind: h.kind === 'added' ? 'vcsAdded' : h.kind === 'deleted' ? 'vcsDeleted' : 'vcsModified',
        tooltip: `Git ${h.kind} at line ${h.startLine}`,
      });
    }
    return stripes;
  });

  readonly vScrollTopPct = computed(() => {
    const total = Math.max(1, this.primaryFrame()?.totalLines ?? 1);
    return Math.min(92, Math.max(0, ((this.primaryFirstLine() - 1) / total) * 100));
  });

  readonly vScrollHeightPct = computed(() => {
    const total = Math.max(1, this.primaryFrame()?.totalLines ?? 1);
    return Math.min(100, Math.max(8, (this.effectiveVisibleRows() / total) * 100));
  });

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() => {
    const active = this.activeBuffer();
    if (!active) {
      return [];
    }
    const raw = (active.path ?? active.title).replace(/\\/g, '/');
    const parts = raw.split('/').filter(Boolean);
    return parts.map((label, idx) => ({
      id: parts.slice(0, idx + 1).join('/'),
      label,
      isFile: idx === parts.length - 1,
      isDir: idx < parts.length - 1,
      path: parts.slice(0, idx + 1).join('/'),
    }));
  });

  readonly caretLabel = computed(() => {
    const frame = this.primaryFrame();
    if (!frame) return 'Ln 1, Col 1';
    return `Ln ${frame.caret.line}, Col ${frame.caret.column}`;
  });

  readonly selectionLabel = computed<string | null>(() => {
    const frame = this.primaryFrame();
    if (!frame) return null;
    if (frame.carets.length > 1) return `${frame.carets.length} carets`;
    const first = frame.carets[0];
    if (!first) return null;
    if (first.anchor.line === first.head.line && first.anchor.column === first.head.column) {
      return null;
    }
    const lines = Math.abs(first.head.line - first.anchor.line) + 1;
    if (lines > 1) return `${lines} lines selected`;
    return `${Math.abs(first.head.column - first.anchor.column)} selected`;
  });

  readonly languageLabel = computed(() => this.primaryFrame()?.language ?? 'plainText');
  readonly encodingLabel = computed(() => ENCODING_LABELS[this.primaryFrame()?.encoding ?? 'utf8']);
  readonly lineEndingLabel = computed(
    () => LINE_ENDING_LABELS[this.primaryFrame()?.lineEnding ?? 'lf'],
  );
  readonly indentLabel = computed(() => {
    const indent = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    return indent.useTabs ? `Tabs: ${indent.size}` : `Spaces: ${indent.size}`;
  });

  readonly matchSummary = computed(() => {
    const query = this.searchQuery();
    if (!query) return '';
    const total = this.searchMatches().length;
    if (total === 0) return '0 matches';
    return `${this.activeMatchIndex() + 1} / ${total}`;
  });

  private initialized = false;
  private destroyed = false;

  constructor() {
    effect(() => {
      const seeds = this.initialBuffers();
      if (!this.initialized) {
        this.initialized = true;
        void this.bootstrapBuffers(seeds);
      }
    });
    effect(() => {
      this.activeFrameChange.emit(this.primaryFrame());
    });
    effect(() => {
      // Reset follow-paused banner whenever a new participant is followed
      this.followingUser();
      this.followPaused.set(false);
    });
    effect(() => {
      const id = this.activeBufferId();
      const frame = this.primaryFrame();
      const fullText = this.activeBufferFullText();
      const threshold = this.largeFileLineThreshold();
      if (!id || !frame) {
        this.largeFileMode.set(false);
        return;
      }
      const exceeds = frame.totalLines > threshold || fullText.length > 500_000;
      if (exceeds && !this.largeFileAcknowledged.has(id)) {
        if (!this.largeFileMode()) {
          this.savedBeforeLargeFile = {
            minimap: this.minimapEnabled(),
            wordWrap: this.wordWrap(),
            sticky: this.stickyScrollEnabled(),
            inlay: this.showInlayHints(),
            codeLens: this.showCodeLens(),
          };
          this.largeFileMode.set(true);
        }
      } else if (!exceeds && this.largeFileMode()) {
        this.largeFileMode.set(false);
      }
    });
    effect((onCleanup) => {
      const vp = this.primaryViewport()?.nativeElement;
      if (!vp || typeof ResizeObserver === 'undefined') return;
      const obs = new ResizeObserver((entries) => {
        const height = entries[0]?.contentRect.height ?? 0;
        if (height > 60) {
          const linePx = Math.max(16, this.fontSize() * 1.65);
          this.measuredRows.set(Math.max(12, Math.ceil(height / linePx) + 2));
        }
      });
      obs.observe(vp);
      onCleanup(() => obs.disconnect());
    });
    this.destroyRef.onDestroy(() => {
      this.destroyed = true;
      this.dragMode = 'none';
      if (this.readOnlyHintTimer !== null) {
        clearTimeout(this.readOnlyHintTimer);
        this.readOnlyHintTimer = null;
      }
    });
  }

  tabAccent(path: string | null): string | null {
    return tabScopeColorToken(path);
  }

  isTabPinned(bufferId: string): boolean {
    return this.pinnedTabIds().includes(bufferId);
  }

  pinTab(bufferId: string): void {
    this.pinnedTabIds.update((prev) =>
      prev.includes(bufferId) ? prev.filter((id) => id !== bufferId) : [...prev, bufferId],
    );
    if (this.previewBufferId() === bufferId) {
      this.previewBufferId.set(null);
    }
  }

  promotePreviewTab(bufferId: string): void {
    if (this.previewBufferId() === bufferId) {
      this.previewBufferId.set(null);
    }
  }

  async openPreviewFile(path: string, initialText = ''): Promise<BufferSummary> {
    const prevPreview = this.previewBufferId();
    const existing = this.buffers().find((b) => b.path === path);
    if (existing) {
      await this.selectBuffer(existing.id);
      return existing;
    }
    if (prevPreview && !this.isTabPinned(prevPreview)) {
      const prevBuf = this.buffers().find((b) => b.id === prevPreview);
      if (prevBuf && !prevBuf.dirty) {
        await this.backend.closeBuffer(prevPreview);
      }
    }
    const summary = await this.backend.openBuffer(path, initialText);
    this.previewBufferId.set(summary.id);
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
    return summary;
  }

  async reopenClosedTab(): Promise<void> {
    const rec = this.closedTabStack.pop();
    if (!rec) return;
    const summary = await this.backend.createBuffer({
      title: rec.title,
      path: rec.path,
      text: rec.text,
      language: rec.language,
    });
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  async openBuffer(path: string, initialText = ''): Promise<void> {
    const summary = await this.backend.openBuffer(path, initialText);
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  async openFileAt(
    path: string,
    line = 1,
    column = 1,
    initialText?: string,
  ): Promise<BufferSummary> {
    const norm = path.replace(/\\/g, '/');
    const existing = this.buffers().find(
      (b) => (b.path ?? '').replace(/\\/g, '/') === norm || b.id === path,
    );
    let targetId: string;
    if (existing) {
      targetId = existing.id;
      await this.selectBuffer(targetId);
    } else {
      const summary = await this.backend.openBuffer(path, initialText);
      await this.refreshBufferList();
      targetId = summary.id;
      await this.selectBuffer(targetId);
    }
    if (line > 1 || column > 1) {
      await this.goToPosition(line, column);
    } else {
      queueMicrotask(() => this.focusImeInput());
    }
    return this.buffers().find((b) => b.id === targetId) ?? this.buffers()[0];
  }

  async goToPosition(line: number, column = 1): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    const targetLine = Math.max(1, Math.trunc(line));
    const targetCol = Math.max(1, Math.trunc(column));
    const visible = this.effectiveVisibleRows();
    const offset = this.typewriterScroll() ? Math.floor(visible / 2) : Math.floor(visible / 3);
    const firstLine = Math.max(1, targetLine - offset);
    this.primaryFirstLine.set(firstLine);
    await this.backend.setCaret(id, { line: targetLine, column: targetCol });
    await this.refreshPrimaryFrame();
    queueMicrotask(() => this.focusImeInput());
  }

  async scrollPrimaryToLine(line: number): Promise<void> {
    const total = this.primaryFrame()?.totalLines ?? 1;
    const next = Math.max(1, Math.min(total, Math.trunc(line)));
    if (next === this.primaryFirstLine()) return;
    this.primaryFirstLine.set(next);
    await this.refreshPrimaryFrame();
  }

  async openSplit(direction: 'horizontal' | 'vertical'): Promise<void> {
    this.splitDirection.set(direction);
    if (!this.splitEnabled()) {
      await this.toggleSplitView();
    }
  }

  async saveAllBuffers(): Promise<number> {
    const dirtyBuffers = this.buffers().filter((b) => b.dirty && !b.readOnly && !b.truncated);
    for (const buf of dirtyBuffers) {
      const saved = await this.backend.saveBuffer(buf.id);
      this.bufferSaved.emit(saved);
    }
    await this.refreshBufferList();
    await this.refreshPrimaryFrame();
    return dirtyBuffers.length;
  }

  async getActiveBufferText(): Promise<string> {
    const id = this.activeBufferId();
    if (!id) return '';
    return this.backend.getBufferText(id);
  }

  async createUntitledBuffer(): Promise<void> {
    const count = this.buffers().length + 1;
    const summary = await this.backend.createBuffer({
      title: `untitled-${count}.ts`,
      text: '',
      language: 'typeScript',
    });
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
    queueMicrotask(() => this.focusImeInput());
  }

  async onTabSelect(bufferId: string): Promise<void> {
    await this.selectBuffer(bufferId);
    queueMicrotask(() => this.focusImeInput());
  }

  async selectBuffer(bufferId: string): Promise<void> {
    this.activeBufferId.set(bufferId);
    this.primaryFirstLine.set(1);
    this.primaryFirstCol.set(0);
    this.collapsedFoldStarts.set(new Set());
    this.activeHunkPeek.set(null);
    this.peekLocations.set([]);
    this.completionOpen.set(false);
    this.hoverCard.set(null);
    await this.refreshBufferList();
    const targetBuf = this.buffers().find((b) => b.id === bufferId);
    if (targetBuf?.truncated || targetBuf?.readOnly) {
      this.readOnly.set(true);
      this.readOnlyHint.set(
        targetBuf.largeFileWarning ?? 'Buffer is opened in read-only mode to prevent data loss.',
      );
    }
    await this.refreshPrimaryFrame();
    await this.syncActiveBufferText();
    if (!this.destroyed) {
      this.activeBufferChange.emit(this.activeBuffer());
    }
    if (this.findOpen() && this.searchQuery()) {
      await this.runSearch();
    }
  }

  async closeTab(bufferId: string): Promise<void> {
    const closing = this.buffers().find((b) => b.id === bufferId);
    if (closing) {
      try {
        const text = await this.backend.getBufferText(bufferId);
        this.closedTabStack.push({
          title: closing.title,
          path: closing.path,
          text,
          language: closing.language,
        });
        if (this.closedTabStack.length > 20) this.closedTabStack.shift();
      } catch {
        // Ignore if already removed.
      }
    }
    this.pinnedTabIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.fileTypeOverrides.update((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, bufferId)) return prev;
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    if (this.previewBufferId() === bufferId) this.previewBufferId.set(null);

    await this.backend.closeBuffer(bufferId);
    const remaining = await this.backend.listBuffers();
    this.buffers.set(remaining);
    if (this.activeBufferId() === bufferId) {
      const moved = new Set(this.secondaryOnlyBufferIds());
      const next = remaining.find((b) => !moved.has(b.id)) ?? remaining[0] ?? null;
      this.activeBufferId.set(next?.id ?? null);
      if (next) {
        await this.selectBuffer(next.id);
      } else {
        this.primaryFrame.set(null);
        this.activeBufferFullText.set('');
        this.activeBufferChange.emit(null);
      }
    }
    if (this.secondaryBufferId() === bufferId) {
      this.secondaryBufferId.set(remaining[1]?.id ?? remaining[0]?.id ?? null);
      await this.refreshSecondaryFrame();
    }
  }

  async closeAllBuffers(includePinned = true): Promise<void> {
    const targets = includePinned
      ? [...this.buffers()]
      : this.orderedBuffers().filter((b) => !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
    if (this.buffers().length === 0) {
      this.splitEnabled.set(false);
      this.activeBufferId.set(null);
      this.secondaryBufferId.set(null);
      this.primaryFrame.set(null);
      this.secondaryFrame.set(null);
      this.activeBufferFullText.set('');
      this.activeBufferChange.emit(null);
    }
  }

  async toggleSplitView(): Promise<void> {
    const next = !this.splitEnabled();
    this.splitEnabled.set(next);
    if (next) {
      const list = this.buffers();
      const alt = list.find((b) => b.id !== this.activeBufferId()) ?? list[0] ?? null;
      this.secondaryBufferId.set(alt?.id ?? null);
      await this.refreshSecondaryFrame();
    } else {
      this.secondaryOnlyBufferIds.set([]);
    }
  }

  async splitAndMove(tab: BufferSummary, direction: 'horizontal' | 'vertical'): Promise<void> {
    this.splitDirection.set(direction);
    this.splitEnabled.set(true);
    this.secondaryBufferId.set(tab.id);
    const other = this.buffers().find((b) => b.id !== tab.id) ?? null;
    if (other) {
      this.secondaryOnlyBufferIds.update((prev) =>
        prev.includes(tab.id) ? prev : [...prev, tab.id],
      );
      if (this.activeBufferId() === tab.id) {
        await this.selectBuffer(other.id);
      }
    }
    await this.refreshSecondaryFrame();
  }

  async restoreMovedSecondaryBuffer(): Promise<void> {
    const secId = this.secondaryBufferId();
    if (!secId) return;
    this.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== secId));
    await this.selectBuffer(secId);
  }

  toggleReadOnly(): void {
    const active = this.activeBuffer();
    if (active?.truncated) {
      this.readOnly.set(true);
      this.readOnlyHint.set(
        active.largeFileWarning ??
          'Truncated large-file preview is locked read-only to prevent overwriting the full file on disk.',
      );
      return;
    }
    const next = !this.readOnly();
    this.readOnly.set(next);
    if (!next) {
      this.readOnlyHint.set(null);
    }
    if (active) {
      this.emitTabAction('toggleReadOnly', active, next ? 'readonly' : 'writable');
    }
  }

  reenableLargeFileFeatures(): void {
    const id = this.activeBufferId();
    if (id) {
      this.largeFileAcknowledged.add(id);
    }
    this.largeFileMode.set(false);
    if (this.savedBeforeLargeFile) {
      this.minimapEnabled.set(this.savedBeforeLargeFile.minimap);
      this.wordWrap.set(this.savedBeforeLargeFile.wordWrap);
      this.stickyScrollEnabled.set(this.savedBeforeLargeFile.sticky);
      this.showInlayHints.set(this.savedBeforeLargeFile.inlay);
      this.showCodeLens.set(this.savedBeforeLargeFile.codeLens);
      this.savedBeforeLargeFile = null;
    }
  }

  onResumeFollow(): void {
    this.followPaused.set(false);
    this.resumeFollow.emit();
  }

  hasFileTypeOverride(bufferId: string): boolean {
    return Object.prototype.hasOwnProperty.call(this.fileTypeOverrides(), bufferId);
  }

  openActiveFileTypePicker(): void {
    const id = this.activeBufferId();
    if (!id) return;
    this.encodingPickerOpen.set(false);
    this.fileTypePickerBufferId.set(this.fileTypePickerBufferId() === id ? null : id);
  }

  openFileTypePicker(bufferId: string): void {
    this.encodingPickerOpen.set(false);
    this.fileTypePickerBufferId.set(bufferId);
  }

  async applyFileTypeOverride(bufferId: string, language: LanguageId): Promise<void> {
    this.fileTypePickerBufferId.set(null);
    this.fileTypeOverrides.update((prev) => ({ ...prev, [bufferId]: language }));
    const frame = await this.backend.setLanguage?.(bufferId, language);
    await this.refreshBufferList();
    if (bufferId === this.activeBufferId()) {
      if (frame) {
        this.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    if (bufferId === this.secondaryBufferId() && this.splitEnabled()) {
      await this.refreshSecondaryFrame();
    }
    const target = this.buffers().find((b) => b.id === bufferId);
    if (target) {
      this.emitTabAction('overrideFileType', target, language);
    }
  }

  async revertFileTypeOverride(bufferId: string): Promise<void> {
    this.fileTypePickerBufferId.set(null);
    const target = this.buffers().find((b) => b.id === bufferId);
    if (!target) return;
    const detected = detectLanguageFromPath(target.path ?? target.title);
    this.fileTypeOverrides.update((prev) => {
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    const frame = await this.backend.setLanguage?.(bufferId, detected);
    await this.refreshBufferList();
    if (bufferId === this.activeBufferId()) {
      if (frame) {
        this.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    this.emitTabAction('revertFileTypeOverride', target, detected);
  }

  toggleEncodingPicker(): void {
    this.fileTypePickerBufferId.set(null);
    this.encodingPickerOpen.update((open) => !open);
  }

  async applyEncodingChange(ev: EncodingSelectionEvent): Promise<void> {
    this.encodingPickerOpen.set(false);
    const id = this.activeBufferId();
    const active = this.activeBuffer();
    if (!id || !active) return;
    const frame = await this.backend.setEncoding?.(id, ev.encoding, ev.mode);
    await this.refreshBufferList();
    if (frame) {
      this.primaryFrame.set(frame);
    } else {
      await this.refreshPrimaryFrame();
    }
    this.emitTabAction(
      ev.mode === 'reopen' ? 'reopenWithEncoding' : 'saveWithEncoding',
      active,
      ev.encoding,
    );
  }

  async replaceActiveBufferContent(nextText: string): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    let frame: ViewportFrame | undefined;
    if (this.backend.replaceAllText) {
      frame = await this.backend.replaceAllText(id, nextText);
    } else {
      const lines = this.activeBufferFullText().split('\n');
      const lastLine = Math.max(1, lines.length);
      const lastCol = (lines[lastLine - 1]?.length ?? 0) + 1;
      frame = await this.backend.replaceRange(
        id,
        { line: 1, column: 1 },
        { line: lastLine, column: lastCol },
        nextText,
      );
    }
    if (frame) {
      this.primaryFrame.set(frame);
    }
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async saveActiveBuffer(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    await this.saveBufferById(id);
  }

  async saveBufferById(bufferId: string): Promise<BufferSummary | null> {
    const saved = await this.backend.saveBuffer(bufferId);
    await this.refreshBufferList();
    if (this.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      await this.syncActiveBufferText();
    }
    if (this.secondaryBufferId() === bufferId) {
      await this.refreshSecondaryFrame();
    }
    this.bufferSaved.emit(saved);
    return saved;
  }

  async reloadBufferContent(bufferId: string, diskText: string): Promise<BufferSummary | null> {
    if (!this.backend.reloadBuffer) {
      return null;
    }
    const updated = await this.backend.reloadBuffer(bufferId, diskText);
    await this.refreshBufferList();
    if (this.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      await this.syncActiveBufferText();
    }
    if (this.secondaryBufferId() === bufferId) {
      await this.refreshSecondaryFrame();
    }
    return updated;
  }

  async getOpenBuffersSnapshot(): Promise<readonly BufferSummary[]> {
    return this.backend.listBuffers();
  }

  async getBufferText(bufferId: string): Promise<string> {
    return this.backend.getBufferText(bufferId);
  }

  async executeOperation(op: EditOperation): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    if (!READ_ONLY_ALLOWED_OPS.has(op) && !this.guardWritable()) return;
    const frame = await this.backend.runOperation(id, op);
    this.primaryFrame.set(frame);
    if (!READ_ONLY_ALLOWED_OPS.has(op)) {
      this.promotePreviewTab(id);
      this.pauseFollowIfActive();
    }
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async cycleLineEnding(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.lineEnding ?? 'lf';
    if (!id) return;
    const next: LineEnding = cur === 'lf' ? 'crlf' : cur === 'crlf' ? 'cr' : 'lf';
    const frame = await this.backend.setLineEnding(id, next);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  async toggleIndentStyle(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    if (!id) return;
    const next = cur.useTabs
      ? { useTabs: false, size: cur.size === 2 ? 4 : 2 }
      : { useTabs: true, size: cur.size };
    const frame = await this.backend.setIndentStyle(id, next);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  cycleLineNumberMode(): void {
    const cur = this.lineNumberMode();
    this.lineNumberMode.set(
      cur === 'absolute' ? 'relative' : cur === 'relative' ? 'hybrid' : 'absolute',
    );
  }

  toggleFold(event: Event, startLine: number): void {
    event.stopPropagation();
    this.collapsedFoldStarts.update((prev) => {
      const next = new Set(prev);
      if (next.has(startLine)) next.delete(startLine);
      else next.add(startLine);
      return next;
    });
  }

  foldAll(): void {
    this.collapsedFoldStarts.set(new Set(this.foldRanges().map((f) => f.startLine)));
  }

  unfoldAll(): void {
    this.collapsedFoldStarts.set(new Set());
  }

  collapseFoldAtCaret(): boolean {
    const line = this.primaryFrame()?.caret.line ?? 1;
    const range = this.foldRanges()
      .filter((f) => f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (!range) {
      return false;
    }
    this.collapsedFoldStarts.update((prev) => {
      const next = new Set(prev);
      next.add(range.startLine);
      return next;
    });
    return true;
  }

  expandFoldAtCaret(): boolean {
    const line = this.primaryFrame()?.caret.line ?? 1;
    const collapsed = this.collapsedFoldStarts();
    const match = this.foldRanges()
      .filter((f) => collapsed.has(f.startLine) && f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (match) {
      this.collapsedFoldStarts.update((prev) => {
        const next = new Set(prev);
        next.delete(match.startLine);
        return next;
      });
      return true;
    }
    if (collapsed.size > 0) {
      this.unfoldAll();
      return true;
    }
    return false;
  }

  async undoActive(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const frame = await this.backend.undo(id);
    this.primaryFrame.set(frame);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async redoActive(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const frame = await this.backend.redo(id);
    this.primaryFrame.set(frame);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async insertTextAtCaret(text: string): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !text || !this.guardWritable()) return false;
    const frame = await this.backend.pasteText(id, text, false);
    this.primaryFrame.set(frame);
    this.ensureCaretVisible(frame.caret.line);
    this.promotePreviewTab(id);
    this.pauseFollowIfActive();
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async shrinkSelection(): Promise<boolean> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return false;
    const next = await this.backend.setCaret(id, frame.caret);
    this.primaryFrame.set(next);
    return true;
  }

  async reformatActiveBuffer(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const raw = await this.backend.getBufferText(id);
    const lang = this.primaryFrame()?.language ?? 'plainText';
    let formatted = raw;
    if (lang === 'json') {
      try {
        formatted = `${JSON.stringify(JSON.parse(raw), null, 2)}\n`;
      } catch {
        formatted = raw
          .split('\n')
          .map((l) => l.replace(/[ \t]+$/g, ''))
          .join('\n');
      }
    } else {
      formatted = raw
        .split('\n')
        .map((l) => l.replace(/[ \t]+$/g, ''))
        .join('\n');
      if (formatted.length > 0 && !formatted.endsWith('\n')) {
        formatted += '\n';
      }
    }
    if (formatted === raw) {
      return false;
    }
    const lineCount = Math.max(1, raw.split('\n').length);
    const lastLineLen = (raw.split('\n')[lineCount - 1] ?? '').length;
    const frame = await this.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lineCount, column: lastLineLen + 1 },
      formatted,
    );
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async optimizeImportsActiveBuffer(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const raw = await this.backend.getBufferText(id);
    const lines = raw.split('\n');
    const importLines: string[] = [];
    const seen = new Set<string>();
    let firstImportIdx = -1;
    let lastImportIdx = -1;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (/^(import\s|use\s)/.test(trimmed) && trimmed.endsWith(';')) {
        if (firstImportIdx < 0) firstImportIdx = i;
        lastImportIdx = i;
        if (!seen.has(lines[i])) {
          seen.add(lines[i]);
          importLines.push(lines[i]);
        }
      } else if (firstImportIdx >= 0 && trimmed.length > 0) {
        break;
      }
    }
    if (importLines.length <= 1 || firstImportIdx < 0) {
      return false;
    }
    const sorted = [...importLines].sort((a, b) => a.localeCompare(b));
    const nextLines = [
      ...lines.slice(0, firstImportIdx),
      ...sorted,
      ...lines.slice(lastImportIdx + 1),
    ];
    const nextText = nextLines.join('\n');
    if (nextText === raw) {
      return false;
    }
    const lastLineLen = (lines[lines.length - 1] ?? '').length;
    const frame = await this.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lines.length, column: lastLineLen + 1 },
      nextText,
    );
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async encodeXmlHtmlActiveSelection(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const payload = await this.backend.getSelectedText(id);
    const source = payload.text;
    if (!source) return false;
    const encoded = source
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
    if (encoded === source) return false;
    const frame = await this.backend.pasteText(id, encoded, false);
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async surroundActiveSelection(kind: 'try' | 'if' | 'block'): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const payload = await this.backend.getSelectedText(id);
    const body = payload.text || '// ...';
    const indented = body
      .split('\n')
      .map((l: string) => `  ${l}`)
      .join('\n');
    const wrapped =
      kind === 'try'
        ? `try {\n${indented}\n} catch (error) {\n  throw error;\n}`
        : kind === 'if'
          ? `if (condition) {\n${indented}\n}`
          : `{\n${indented}\n}`;
    return this.insertTextAtCaret(wrapped);
  }

  applyPersistedFileTypeOverrides(overrides: Readonly<Record<string, string>>): void {
    const next: Record<string, LanguageId> = { ...this.fileTypeOverrides() };
    for (const [key, value] of Object.entries(overrides)) {
      if (value) {
        next[key] = value as LanguageId;
      }
    }
    this.fileTypeOverrides.set(next);
  }

  toggleHunkPeek(event: Event, hunk: EditorGitHunk): void {
    event.stopPropagation();
    const cur = this.activeHunkPeek();
    this.activeHunkPeek.set(cur && cur.startLine === hunk.startLine ? null : hunk);
  }

  openColorPicker(event: Event, swatch: FrameColorSwatch): void {
    event.stopPropagation();
    this.activeColorPicker.set({
      lineNumber: swatch.lineNumber,
      startCol: swatch.startCol,
      endCol: swatch.endCol,
      hex: swatch.hex,
      raw: swatch.raw,
    });
  }

  async applyColorPicker(ev: {
    readonly request: ActiveColorPickerRequest;
    readonly value: string;
  }): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    const firstCol = this.primaryFrame()?.firstCol ?? 0;
    const frame = await this.backend.replaceRange(
      id,
      { line: ev.request.lineNumber, column: ev.request.startCol + firstCol + 1 },
      { line: ev.request.lineNumber, column: ev.request.endCol + firstCol + 1 },
      ev.value,
    );
    this.primaryFrame.set(frame);
    this.activeColorPicker.set(null);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async openFind(withReplace: boolean): Promise<void> {
    const keepCurrentQuery = this.findOpen() && Boolean(this.findBar()?.hasFocus());
    this.findOpen.set(true);
    if (withReplace) this.replaceOpen.set(true);

    if (!keepCurrentQuery) {
      const selected = await this.readSingleLineSelection();
      if (selected !== null) {
        this.searchQuery.set(selected);
        await this.runSearch();
      } else if (this.searchQuery()) {
        await this.runSearch();
      }
    }

    this.scheduleFindInputFocus();
  }

  async closeFind(): Promise<void> {
    this.findOpen.set(false);
    this.replaceOpen.set(false);
    this.searchMatches.set([]);
    const id = this.activeBufferId();
    if (id) {
      const frame = await this.backend.setDecorations(id, 'search', []);
      this.primaryFrame.set(frame);
    }
    this.focusImeInput();
  }

  onSearchQueryValue(value: string): void {
    this.searchQuery.set(value);
    void this.runSearch();
  }

  onSearchQueryInput(event: Event): void {
    this.onSearchQueryValue((event.target as HTMLInputElement).value);
  }

  onReplaceInput(event: Event): void {
    this.replaceText.set((event.target as HTMLInputElement).value);
  }

  toggleSearchOption(key: keyof SearchOptions): void {
    this.searchOptions.update((prev) => ({ ...prev, [key]: !prev[key] }));
    void this.runSearch();
  }

  async navigateMatch(delta: number): Promise<void> {
    const matches = this.searchMatches();
    const id = this.activeBufferId();
    if (!id || matches.length === 0) return;
    const nextIdx = (this.activeMatchIndex() + delta + matches.length) % matches.length;
    this.activeMatchIndex.set(nextIdx);
    const target = matches[nextIdx];
    if (!target) return;
    const frame = await this.backend.setSelection(id, target.start, target.end);
    this.primaryFrame.set(frame);
  }

  async replaceCurrentMatch(): Promise<void> {
    const id = this.activeBufferId();
    const match = this.searchMatches()[this.activeMatchIndex()];
    if (!id || !match || !this.guardWritable()) return;
    const frame = await this.backend.replaceSingleMatch(
      id,
      match,
      this.replaceText(),
      this.searchOptions(),
    );
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    await this.runSearch();
  }

  async replaceAllMatches(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id || !query || !this.guardWritable()) return;
    const res = await this.backend.replaceAll(id, query, this.replaceText(), this.searchOptions());
    this.primaryFrame.set(res.frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    await this.runSearch();
  }

  // --- IntelliSense, Hover, Peek, Rename, Code Actions (Prompt 023) ---

  async triggerCompletions(): Promise<void> {
    const frame = this.primaryFrame();
    if (!frame) return;
    const text = this.activeBufferFullText();
    const curLine = text.split('\n')[frame.caret.line - 1] ?? '';
    const before = curLine.slice(0, frame.caret.column - 1);
    const prefixMatch = /([A-Za-z0-9_$.]*)$/.exec(before);
    const prefix = prefixMatch?.[1] ?? '';
    const items = await this.intelligence.provideCompletions(
      text,
      frame.language,
      frame.caret,
      prefix,
    );
    this.completionItems.set(items);
    this.completionIndex.set(0);
    this.completionOpen.set(items.length > 0);
  }

  async acceptCompletion(item: EditorCompletionItem): Promise<void> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || !this.guardWritable()) return;
    this.completionOpen.set(false);
    const curLine = this.activeBufferFullText().split('\n')[frame.caret.line - 1] ?? '';
    const before = curLine.slice(0, frame.caret.column - 1);
    const wordMatch = /([A-Za-z0-9_$]*)$/.exec(before);
    const replaceLen = wordMatch?.[1]?.length ?? 0;
    const startCol = Math.max(1, frame.caret.column - replaceLen);
    const nextFrame = await this.backend.replaceRange(
      id,
      { line: frame.caret.line, column: startCol },
      frame.caret,
      item.insertText,
    );
    this.primaryFrame.set(nextFrame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
  }

  async triggerHoverAtCaret(): Promise<void> {
    const frame = this.primaryFrame();
    if (!frame) return;
    const card = await this.intelligence.provideHover(
      this.activeBufferFullText(),
      frame.language,
      frame.caret,
    );
    this.hoverCard.set(card);
  }

  async toggleCodeActions(): Promise<void> {
    if (this.codeActionsOpen()) {
      this.codeActionsOpen.set(false);
      return;
    }
    const frame = this.primaryFrame();
    if (!frame) return;
    const actions = await this.intelligence.provideCodeActions(
      this.activeBufferFullText(),
      frame.language,
      frame.caret,
    );
    this.activeCodeActions.set(actions);
    this.codeActionsOpen.set(actions.length > 0);
  }

  async applyCodeAction(action: EditorCodeActionItem): Promise<void> {
    this.codeActionsOpen.set(false);
    const id = this.activeBufferId();
    if (!id) return;
    if (action.replacement) {
      if (!this.guardWritable()) return;
      const frame = await this.backend.replaceRange(
        id,
        action.replacement.start,
        action.replacement.end,
        action.replacement.text,
      );
      this.primaryFrame.set(frame);
      await this.refreshBufferList();
      await this.syncActiveBufferText();
      return;
    }
    if (action.id === 'refactor.rename') {
      this.openInlineRename();
    } else if (action.id === 'source.format') {
      await this.executeOperation('trimTrailingWhitespace');
    }
  }

  async openPeekDefinition(): Promise<void> {
    const frame = this.primaryFrame();
    const buf = this.activeBuffer();
    if (!frame || !buf) return;
    const locs = await this.intelligence.providePeekLocations(
      this.activeBufferFullText(),
      buf.path ?? buf.title,
      frame.caret,
    );
    this.peekTitle.set(`Peek Definition / References`);
    this.peekLocations.set(locs);
  }

  onPeekOpenLocation(loc: EditorPeekLocation): void {
    this.peekLocations.set([]);
    void this.goToPosition(loc.line, loc.column);
  }

  onCodeLensClick(lens: EditorCodeLens): void {
    if (lens.commandId === 'editor.peekReferences') {
      void this.goToPosition(lens.lineNumber, 1).then(() => this.openPeekDefinition());
    } else {
      this.codeLensActivated.emit(lens);
    }
  }

  openInlineRename(): void {
    const frame = this.primaryFrame();
    if (!frame) return;
    const line = this.activeBufferFullText().split('\n')[frame.caret.line - 1] ?? '';
    const bounds = findWordBoundsAt(line, frame.caret.column);
    const word = line.slice(bounds.startCol - 1, bounds.endCol - 1).trim();
    if (!word) return;
    this.inlineRenameOriginal = word;
    this.inlineRenameDraft.set(word);
    this.inlineRenameOpen.set(true);
  }

  onInlineRenameInput(event: Event): void {
    this.inlineRenameDraft.set((event.target as HTMLInputElement).value);
  }

  async commitInlineRename(event?: Event): Promise<void> {
    event?.preventDefault();
    const id = this.activeBufferId();
    const nextName = this.inlineRenameDraft().trim();
    this.inlineRenameOpen.set(false);
    if (!id || !nextName || nextName === this.inlineRenameOriginal || !this.guardWritable()) return;
    const res = await this.backend.replaceAll(id, this.inlineRenameOriginal, nextName, {
      caseSensitive: true,
      wholeWord: true,
      regex: false,
    });
    this.primaryFrame.set(res.frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
  }

  // --- Clipboard & Clipboard History (Prompt 021) ---

  async copySelection(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    const payload = await this.backend.getSelectedText(id);
    if (payload.text) {
      await this.clipboard.copyText(payload.text, payload.wholeLine);
    }
  }

  async cutSelection(): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    const res = await this.backend.cutSelection(id);
    if (res.text) {
      await this.clipboard.copyText(res.text, res.wholeLine);
    }
    this.primaryFrame.set(res.frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async pasteFromClipboard(): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    const { text, wholeLine } = await this.clipboard.readText();
    if (!text) return;
    const frame = await this.backend.pasteText(id, text, wholeLine);
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async pasteFromHistory(entry: ClipboardHistoryEntry): Promise<void> {
    this.clipboardHistoryOpen.set(false);
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    const frame = await this.backend.pasteText(id, entry.text, entry.wholeLine);
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
  }

  // --- Pointer / Mouse Selection & Hit-Testing (Prompt 021) ---

  focusImeInput(): void {
    const el = this.imeInput()?.nativeElement;
    if (!el) return;
    if (typeof document === 'undefined' || document.activeElement !== el) {
      try {
        el.focus({ preventScroll: true });
      } catch {
        el.focus();
      }
    }
    if (typeof document !== 'undefined' && document.activeElement === el) {
      this.editorFocused.set(true);
    }
  }

  onImeFocus(): void {
    this.editorFocused.set(true);
  }

  onImeBlur(): void {
    this.editorFocused.set(false);
    this.isComposing.set(false);
    const el = this.imeInput()?.nativeElement;
    if (el && el.value) {
      el.value = '';
    }
  }

  private isInteractiveTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    return Boolean(target.closest('button, input, textarea, select, a, [contenteditable="true"]'));
  }

  onViewportMouseDown(event: MouseEvent): void {
    if (event.button !== 0 && event.button !== 1) return;
    if (this.isInteractiveTarget(event.target)) return;
    // Prevent native mousedown on non-focusable editor divs from blurring the hidden IME textarea
    // (critical on macOS WKWebView / Safari and desktop browsers).
    event.preventDefault();
    this.focusImeInput();
  }

  onViewportClick(event: MouseEvent): void {
    if (event.button !== 0) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusImeInput();
  }

  onViewportPointerDown(event: PointerEvent): void {
    if (event.button !== 0 && event.button !== 1) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusImeInput();
    const target = event.target instanceof Element ? event.target : null;
    if (target && !target.closest('.se-row, .se-codelens-row, .ov-peek, .se-hunk-peek')) {
      const id = this.activeBufferId();
      const lines = this.primaryLines();
      const last = lines[lines.length - 1];
      if (id && last) {
        const endPos: EditorPosition = { line: last.lineNumber, column: last.rawLength + 1 };
        void this.backend.setCaret(id, endPos).then((f) => this.primaryFrame.set(f));
      }
    }
  }

  onGutterPointerDown(event: PointerEvent, line: RenderedLine): void {
    event.stopPropagation();
    const target = event.target as HTMLElement;
    if (target.closest('button')) return;
    if (event.altKey || event.metaKey) {
      this.breakpointToggled.emit(line.lineNumber);
      return;
    }
    this.focusImeInput();
    const id = this.activeBufferId();
    if (!id) return;
    const lineStart: EditorPosition = { line: line.lineNumber, column: 1 };
    const lineEnd: EditorPosition = { line: line.lineNumber, column: line.rawLength + 1 };
    this.dragMode = 'line';
    this.dragAnchor = lineStart;
    void this.backend.setSelection(id, lineStart, lineEnd).then((f) => this.primaryFrame.set(f));
  }

  onCodeLinePointerDown(event: PointerEvent, line: RenderedLine): void {
    if (event.button !== 0 && event.button !== 1) return;
    event.stopPropagation();
    this.focusImeInput();
    this.completionOpen.set(false);
    this.codeActionsOpen.set(false);

    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return;

    const pos = this.hitTestCodeLine(event, line);

    // Cmd/Ctrl+Click -> Go to / Peek definition
    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey) {
      void this.backend.setCaret(id, pos).then((f) => {
        this.primaryFrame.set(f);
        return this.openPeekDefinition();
      });
      return;
    }

    // Track multi-click streak (double=word, triple=line, quad=all)
    const now = Date.now();
    if (now - this.lastClickTimeMs < 420 && this.lastClickLine === line.lineNumber) {
      this.clickStreak += 1;
    } else {
      this.clickStreak = 1;
    }
    this.lastClickTimeMs = now;
    this.lastClickLine = line.lineNumber;

    if (this.clickStreak >= 4) {
      this.dragMode = 'none';
      void this.executeOperation('selectAll');
      return;
    }
    if (this.clickStreak === 3) {
      this.dragMode = 'line';
      this.dragAnchor = { line: line.lineNumber, column: 1 };
      void this.backend
        .setSelection(
          id,
          { line: line.lineNumber, column: 1 },
          { line: line.lineNumber, column: line.rawLength + 1 },
        )
        .then((f) => this.primaryFrame.set(f));
      return;
    }
    if (this.clickStreak === 2) {
      const bounds = findWordBoundsAt(line.rawText, pos.column - frame.firstCol);
      const anchor: EditorPosition = {
        line: line.lineNumber,
        column: bounds.startCol + frame.firstCol,
      };
      const head: EditorPosition = {
        line: line.lineNumber,
        column: bounds.endCol + frame.firstCol,
      };
      this.dragMode = 'word';
      this.dragAnchor = anchor;
      void this.backend.setSelection(id, anchor, head).then((f) => this.primaryFrame.set(f));
      return;
    }

    // Capture pointer on viewport for smooth cross-line dragging
    const vp = this.primaryViewport()?.nativeElement;
    if (vp && typeof vp.setPointerCapture === 'function') {
      try {
        vp.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in synthetic jsdom tests without active pointer id.
      }
    }

    // Alt+Shift+Drag or Middle-Button Drag -> Column / Block Selection
    if ((event.altKey && event.shiftKey) || event.button === 1) {
      this.dragMode = 'block';
      this.dragAnchor = pos;
      void this.backend.setBlockSelection(id, pos, pos).then((f) => this.primaryFrame.set(f));
      return;
    }

    // Alt+Click -> Add / Toggle Multi-Caret at exact clicked column
    if (event.altKey) {
      this.dragMode = 'none';
      void this.backend.toggleCaret(id, pos).then((f) => this.primaryFrame.set(f));
      return;
    }

    // Shift+Click -> Extend selection from existing anchor
    if (event.shiftKey) {
      const anchor = frame.carets[0]?.anchor ?? frame.caret;
      this.dragMode = 'char';
      this.dragAnchor = anchor;
      void this.backend.setSelection(id, anchor, pos).then((f) => this.primaryFrame.set(f));
      return;
    }

    // Clicking inside an existing selection starts Drag-and-Drop of selected text
    if (this.dragAndDropCode() && isPositionInsideSelection(pos, frame.carets)) {
      this.dragMode = 'moveText';
      this.dragAnchor = pos;
      this.dragCopyOnly = event.altKey || event.ctrlKey;
      return;
    }

    // Standard single click + potential drag selection
    this.dragMode = 'char';
    this.dragAnchor = pos;
    void this.backend.setCaret(id, pos).then((f) => this.primaryFrame.set(f));
  }

  onViewportPointerMove(event: PointerEvent): void {
    if (this.dragMode === 'none' || !this.dragAnchor) return;
    if (event.buttons === 0) {
      this.dragMode = 'none';
      return;
    }
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return;

    const pos = this.hitTestViewport(event);
    if (!pos) return;

    if (this.dragMode === 'char') {
      void this.backend
        .setSelection(id, this.dragAnchor, pos)
        .then((f) => this.primaryFrame.set(f));
    } else if (this.dragMode === 'block') {
      void this.backend
        .setBlockSelection(id, this.dragAnchor, pos)
        .then((f) => this.primaryFrame.set(f));
    } else if (this.dragMode === 'line') {
      const lineObj = this.primaryLines().find((l) => l.lineNumber === pos.line);
      const endCol = (lineObj?.rawLength ?? 0) + frame.firstCol + 1;
      const head: EditorPosition =
        pos.line >= this.dragAnchor.line
          ? { line: pos.line, column: endCol }
          : { line: pos.line, column: 1 };
      void this.backend
        .setSelection(id, this.dragAnchor, head)
        .then((f) => this.primaryFrame.set(f));
    } else if (this.dragMode === 'word') {
      const lineObj = this.primaryLines().find((l) => l.lineNumber === pos.line);
      const bounds = findWordBoundsAt(lineObj?.rawText ?? '', pos.column - frame.firstCol);
      const headCol =
        compareEditorPos(pos, this.dragAnchor) >= 0
          ? bounds.endCol + frame.firstCol
          : bounds.startCol + frame.firstCol;
      void this.backend
        .setSelection(id, this.dragAnchor, { line: pos.line, column: headCol })
        .then((f) => this.primaryFrame.set(f));
    }
  }

  onViewportPointerUp(event: PointerEvent): void {
    const prevMode = this.dragMode;
    const prevAnchor = this.dragAnchor;
    this.dragMode = 'none';
    this.dragAnchor = null;

    const vp = this.primaryViewport()?.nativeElement;
    if (vp && typeof vp.releasePointerCapture === 'function') {
      try {
        vp.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore if not captured.
      }
    }

    if (prevMode === 'moveText' && prevAnchor) {
      const id = this.activeBufferId();
      const target = this.hitTestViewport(event);
      if (id && target) {
        if (target.line === prevAnchor.line && target.column === prevAnchor.column) {
          void this.backend.setCaret(id, target).then((f) => this.primaryFrame.set(f));
        } else if (this.guardWritable()) {
          void this.backend
            .moveSelectedText(id, target, this.dragCopyOnly || event.altKey)
            .then((f) => {
              this.primaryFrame.set(f);
              return this.syncActiveBufferText();
            });
        }
      }
    }
  }

  onCodeLineDoubleClick(event: MouseEvent, line: RenderedLine): void {
    event.stopPropagation();
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return;
    const pos = this.hitTestCodeLine(event, line);
    const bounds = findWordBoundsAt(line.rawText, pos.column - frame.firstCol);
    void this.backend
      .setSelection(
        id,
        { line: line.lineNumber, column: bounds.startCol + frame.firstCol },
        { line: line.lineNumber, column: bounds.endCol + frame.firstCol },
      )
      .then((f) => this.primaryFrame.set(f));
  }

  onVScrollPointerDown(event: PointerEvent): void {
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in tests.
      }
    }
    this.dragMode = 'vscroll';
    this.scrollFromVBar(event);
  }

  onVScrollPointerMove(event: PointerEvent): void {
    if (this.dragMode !== 'vscroll') return;
    this.scrollFromVBar(event);
  }

  onVScrollPointerUp(event: PointerEvent): void {
    if (this.dragMode !== 'vscroll') return;
    this.dragMode = 'none';
    const el = event.currentTarget as HTMLElement;
    if (typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore.
      }
    }
  }

  private scrollFromVBar(event: PointerEvent): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.height <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
    const total = this.primaryFrame()?.totalLines ?? 1;
    const maxFirst = Math.max(1, total - this.effectiveVisibleRows() + 1);
    const target = Math.max(1, Math.min(maxFirst, Math.round(ratio * maxFirst) + 1));
    void this.scrollPrimaryToLine(target);
  }

  // --- Tab Drag-and-Drop & Context Menus (Prompt 023 & 024) ---

  onTabDragStart(event: DragEvent, bufferId: string): void {
    this.draggedTabId = bufferId;
    event.dataTransfer?.setData('text/plain', bufferId);
  }

  onTabDragOver(event: DragEvent): void {
    if (this.draggedTabId) event.preventDefault();
  }

  onTabDrop(event: DragEvent, targetId: string): void {
    event.preventDefault();
    const sourceId = this.draggedTabId;
    this.draggedTabId = null;
    if (!sourceId || sourceId === targetId) return;
    this.buffers.update((prev) => {
      const from = prev.findIndex((b) => b.id === sourceId);
      const to = prev.findIndex((b) => b.id === targetId);
      if (from < 0 || to < 0) return prev;
      const copy = [...prev];
      const [moved] = copy.splice(from, 1);
      if (moved) copy.splice(to, 0, moved);
      return copy;
    });
  }

  onTabContextMenu(event: MouseEvent, tab: BufferSummary): void {
    event.preventDefault();
    const items = this.buildTabContextMenuItems(tab);
    this.contextMenu.openAt(event.clientX, event.clientY, items, `Tab ${tab.title}`);
  }

  buildTabContextMenuItems(tab: BufferSummary): ContextMenuItem[] {
    const ordered = this.orderedBuffers();
    const tabIdx = ordered.findIndex((b) => b.id === tab.id);
    const hasLeft = tabIdx > 0 && ordered.slice(0, tabIdx).some((b) => !this.isTabPinned(b.id));
    const hasRight = tabIdx >= 0 && ordered.slice(tabIdx + 1).some((b) => !this.isTabPinned(b.id));
    const hasOthers = ordered.some((b) => b.id !== tab.id && !this.isTabPinned(b.id));
    const normalizedPath = (tab.path ?? tab.title).replace(/\\/g, '/').toLowerCase();
    const isPackageJson =
      tab.title.toLowerCase() === 'package.json' || normalizedPath.endsWith('/package.json');
    const prettierIgnored = this.isTabIgnoredInFile(tab, '.prettierignore');

    const items: ContextMenuItem[] = [
      {
        id: 'tab.close',
        label: 'Close',
        shortcut: 'Cmd+W',
        icon: 'close',
        action: () => void this.closeTab(tab.id),
      },
      {
        id: 'tab.closeOthers',
        label: 'Close Other Tabs',
        disabled: !hasOthers,
        action: () => void this.closeOtherTabs(tab.id),
      },
      {
        id: 'tab.closeAll',
        label: 'Close All Tabs',
        action: () => void this.closeAllTabs(),
      },
      {
        id: 'tab.closeLeft',
        label: 'Close Tabs to the Left',
        icon: 'arrow-left',
        disabled: !hasLeft,
        action: () => void this.closeTabsToLeft(tab.id),
      },
      {
        id: 'tab.closeRight',
        label: 'Close Tabs to the Right',
        icon: 'arrow-right',
        disabled: !hasRight,
        action: () => void this.closeTabsToRight(tab.id),
      },
      {
        id: 'tab.closeSaved',
        label: 'Close Saved Tabs',
        icon: 'save',
        action: () => void this.closeSavedTabs(),
      },
      {
        id: 'tab.closeUnmodified',
        label: 'Close Unmodified Tabs',
        icon: 'check-circle',
        action: () => void this.closeUnmodifiedTabs(tab),
      },
      {
        id: 'tab.closeIgnored',
        label: 'Close Ignored',
        icon: 'eye-off',
        action: () => void this.closeIgnoredTabs(tab),
      },
      {
        id: 'tab.reopen',
        label: 'Reopen Closed Tab',
        shortcut: 'Cmd+Shift+T',
        icon: 'undo',
        disabled: this.closedTabStack.length === 0,
        action: () => void this.reopenClosedTab(),
      },
      {
        id: 'tab.copyPathRef',
        label: 'Copy Path/Reference...',
        shortcut: 'Cmd+Shift+C',
        icon: 'copy',
        separatorBefore: true,
        action: () => this.emitTabAction('copyPathReference', tab),
      },
      {
        id: 'tab.splitRight',
        label: 'Split Right',
        icon: 'split-horizontal',
        separatorBefore: true,
        action: () => void this.openSplitForTab(tab.id, 'horizontal'),
      },
      {
        id: 'tab.splitDown',
        label: 'Split Down',
        icon: 'split-vertical',
        action: () => void this.openSplitForTab(tab.id, 'vertical'),
      },
      {
        id: 'tab.splitMoveRight',
        label: 'Split and Move Right',
        icon: 'split-horizontal',
        action: () => void this.splitAndMove(tab, 'horizontal'),
      },
      {
        id: 'tab.splitMoveDown',
        label: 'Split and Move Down',
        icon: 'split-vertical',
        action: () => void this.splitAndMove(tab, 'vertical'),
      },
      {
        id: 'tab.pin',
        label: this.isTabPinned(tab.id) ? 'Unpin Tab' : 'Pin Tab',
        icon: 'pin',
        separatorBefore: true,
        action: () => this.pinTab(tab.id),
      },
      {
        id: 'tab.readOnly',
        label: this.readOnly() ? 'Disable Read-Only Mode' : 'Make File Read-Only',
        icon: this.readOnly() ? 'unlock' : 'lock',
        checked: this.readOnly(),
        action: () => this.toggleReadOnly(),
      },
      {
        id: 'tab.openNewWindow',
        label: 'Open Tab in New Window',
        shortcut: 'Shift+F4',
        icon: 'external-link',
        action: () => this.emitTabAction('openInNewWindow', tab),
      },
      {
        id: 'tab.configureTabs',
        label: 'Configure Editor Tabs...',
        icon: 'settings',
        action: () => this.emitTabAction('configureEditorTabs', tab),
      },
      {
        id: 'tab.bookmarks',
        label: 'Bookmarks',
        icon: 'bookmark',
        separatorBefore: true,
        children: [
          {
            id: 'tab.bookmarks.toggle',
            label: 'Toggle File Bookmark',
            icon: 'bookmark',
            action: () => this.emitTabAction('toggleFileBookmark', tab),
          },
          {
            id: 'tab.bookmarks.show',
            label: 'Show Bookmarks',
            icon: 'list-tree',
            action: () => this.emitTabAction('showBookmarks', tab),
          },
        ],
      },
      {
        id: 'tab.overrideFileType',
        label: 'Override File Type...',
        icon: 'file-code',
        badge: this.hasFileTypeOverride(tab.id) ? tab.language : undefined,
        action: () => this.openFileTypePicker(tab.id),
      },
    ];

    if (this.hasFileTypeOverride(tab.id)) {
      items.push({
        id: 'tab.revertFileType',
        label: 'Revert File Type Override',
        icon: 'undo',
        action: () => void this.revertFileTypeOverride(tab.id),
      });
    }

    items.push(
      {
        id: 'tab.openExternalTerm',
        label: 'Open in External Terminal',
        icon: 'terminal',
        separatorBefore: true,
        action: () => this.emitTabAction('openInExternalTerminal', tab),
      },
      {
        id: 'tab.setDefaultExternalTermDir',
        label: 'Set as Default Directory for External Terminal',
        icon: 'folder',
        action: () => this.emitTabAction('setDefaultExternalTerminalDir', tab),
      },
      {
        id: 'tab.openIn',
        label: 'Open In',
        icon: 'external-link',
        children: [
          {
            id: 'tab.openIn.fileManager',
            label: 'File Manager',
            icon: 'folder-open',
            action: () => this.emitTabAction('openInFileManager', tab),
          },
          {
            id: 'tab.openIn.builtInTerminal',
            label: 'Built-in Terminal',
            icon: 'terminal',
            action: () => this.emitTabAction('openInBuiltInTerminal', tab),
          },
          {
            id: 'tab.openIn.externalTerminal',
            label: 'External Terminal',
            icon: 'terminal',
            action: () => this.emitTabAction('openInExternalTerminalSub', tab),
          },
          {
            id: 'tab.openIn.projectView',
            label: 'Project View',
            icon: 'folder',
            action: () => this.emitTabAction('openInProjectView', tab),
          },
          {
            id: 'tab.openIn.structureView',
            label: 'Structure View',
            icon: 'structure',
            action: () => this.emitTabAction('openInStructureView', tab),
          },
          {
            id: 'tab.openIn.gitLog',
            label: 'Git Log',
            icon: 'git-branch',
            action: () => this.emitTabAction('openInGitLog', tab),
          },
          {
            id: 'tab.openIn.defaultBrowser',
            label: 'Default Browser',
            icon: 'globe',
            action: () => this.emitTabAction('openInDefaultBrowser', tab),
          },
        ],
      },
      {
        id: 'tab.localHistory',
        label: 'Local History',
        icon: 'history',
        children: [
          {
            id: 'tab.localHistory.show',
            label: 'Show History',
            icon: 'history',
            action: () => this.emitTabAction('localHistoryShow', tab),
          },
          {
            id: 'tab.localHistory.putLabel',
            label: 'Put Label...',
            icon: 'tag',
            action: () => this.emitTabAction('localHistoryPutLabel', tab),
          },
        ],
      },
      {
        id: 'tab.git',
        label: 'Git',
        icon: 'git-branch',
        children: [
          {
            id: 'tab.git.commit',
            label: 'Commit File...',
            icon: 'git-commit',
            action: () => this.emitTabAction('gitCommitFile', tab),
          },
          {
            id: 'tab.git.history',
            label: 'Show History',
            icon: 'history',
            action: () => this.emitTabAction('gitShowHistory', tab),
          },
          {
            id: 'tab.git.blame',
            label: 'Annotate with Git Blame',
            icon: 'user',
            checked: this.showInlineBlame(),
            action: () => {
              this.showInlineBlame.set(!this.showInlineBlame());
              this.emitTabAction('gitAnnotateBlame', tab);
            },
          },
        ],
      },
      {
        id: 'tab.renameFile',
        label: 'Rename File...',
        shortcut: 'Shift+F6',
        icon: 'edit',
        action: () => this.emitTabAction('renameFile', tab),
      },
    );

    if (isPackageJson) {
      items.push(
        {
          id: 'tab.pkg.scripts',
          label: 'Show npm Scripts',
          icon: 'package',
          separatorBefore: true,
          action: () => this.emitTabAction('showNpmScripts', tab),
        },
        {
          id: 'tab.pkg.install',
          label: "Run 'pnpm install'",
          icon: 'play',
          action: () => this.emitTabAction('runPackageInstall', tab, 'pnpm'),
        },
      );
    }

    items.push(
      {
        id: 'tab.ignore.prettier',
        label: prettierIgnored ? 'Remove from .prettierignore file' : 'Add to .prettierignore file',
        icon: 'eye-off',
        separatorBefore: true,
        action: () => this.toggleIgnoreFileForTab(tab, '.prettierignore'),
      },
      {
        id: 'tab.ignore.submenu',
        label: 'Add to ignore file (unignore)',
        icon: 'filter',
        children: IGNORE_FILE_TARGETS.map((ignoreFile) => ({
          id: `tab.ignore.${ignoreFile}`,
          label: ignoreFile,
          checked: this.isTabIgnoredInFile(tab, ignoreFile),
          action: () => this.toggleIgnoreFileForTab(tab, ignoreFile),
        })),
      },
      {
        id: 'tab.createGist',
        label: 'Create Gist...',
        icon: 'share',
        separatorBefore: true,
        action: () => this.emitTabAction('createGist', tab),
      },
    );

    return items;
  }

  private async openSplitForTab(
    tabId: string,
    direction: 'horizontal' | 'vertical',
  ): Promise<void> {
    this.splitDirection.set(direction);
    this.splitEnabled.set(true);
    this.secondaryBufferId.set(tabId);
    await this.refreshSecondaryFrame();
  }

  private async closeOtherTabs(keepId: string): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => b.id !== keepId && !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
  }

  private async closeAllTabs(): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
  }

  private async closeTabsToLeft(tabId: string): Promise<void> {
    const ordered = this.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx <= 0) return;
    const targets = ordered.slice(0, idx).filter((b) => !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
  }

  private async closeTabsToRight(tabId: string): Promise<void> {
    const ordered = this.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx < 0 || idx >= ordered.length - 1) return;
    const targets = ordered.slice(idx + 1).filter((b) => !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
  }

  private async closeSavedTabs(): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => !b.dirty && !this.isTabPinned(b.id));
    for (const target of targets) {
      await this.closeTab(target.id);
    }
  }

  private async closeUnmodifiedTabs(originTab: BufferSummary): Promise<void> {
    const unmodifiedSet = this.unmodifiedPaths()
      ? new Set(this.unmodifiedPaths()?.map((p) => p.replace(/\\/g, '/')) ?? [])
      : null;
    const targets = this.orderedBuffers().filter((b) => {
      if (b.dirty || this.isTabPinned(b.id)) return false;
      if (unmodifiedSet) {
        const norm = (b.path ?? b.title).replace(/\\/g, '/');
        return unmodifiedSet.has(norm);
      }
      return true;
    });
    for (const target of targets) {
      await this.closeTab(target.id);
    }
    this.emitTabAction('closeUnmodifiedTabs', originTab);
  }

  private async closeIgnoredTabs(originTab: BufferSummary): Promise<void> {
    const ignoredSet = new Set(this.ignoredPaths().map((p) => p.replace(/\\/g, '/')));
    const targets = this.orderedBuffers().filter((b) => {
      if (this.isTabPinned(b.id)) return false;
      const norm = (b.path ?? b.title).replace(/\\/g, '/');
      if (ignoredSet.has(norm)) return true;
      const tracked = this.ignoredInFiles()[norm] ?? [];
      if (tracked.length > 0) return true;
      return (
        norm.includes('node_modules/') ||
        norm.includes('/dist/') ||
        norm.includes('/target/') ||
        norm.endsWith('.log')
      );
    });
    for (const target of targets) {
      await this.closeTab(target.id);
    }
    this.emitTabAction('closeIgnoredTabs', originTab);
  }

  private isTabIgnoredInFile(tab: BufferSummary, ignoreFile: string): boolean {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    return (this.ignoredInFiles()[key] ?? []).includes(ignoreFile);
  }

  private toggleIgnoreFileForTab(tab: BufferSummary, ignoreFile: string): void {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    this.ignoredInFiles.update((prev) => {
      const current = prev[key] ?? [];
      const nextList = current.includes(ignoreFile)
        ? current.filter((item) => item !== ignoreFile)
        : [...current, ignoreFile];
      return { ...prev, [key]: nextList };
    });
    this.emitTabAction('addToIgnoreFile', tab, ignoreFile);
  }

  private emitTabAction(action: EditorTabActionKind, tab: BufferSummary, payload?: string): void {
    const caret = this.primaryFrame()?.caret;
    this.tabActionRequested.emit({
      action,
      bufferId: tab.id,
      title: tab.title,
      path: tab.path,
      line: caret?.line,
      column: caret?.column,
      payload,
    });
  }

  private guardWritable(): boolean {
    if (!this.readOnly()) {
      return true;
    }
    this.readOnlyHint.set('Buffer is read-only. Click the lock icon to enable editing.');
    if (this.readOnlyHintTimer !== null) {
      clearTimeout(this.readOnlyHintTimer);
    }
    this.readOnlyHintTimer = setTimeout(() => {
      this.readOnlyHintTimer = null;
      this.readOnlyHint.set(null);
    }, 3000);
    return false;
  }

  private pauseFollowIfActive(): void {
    if (this.followingUser() !== null && !this.followPaused()) {
      this.followPaused.set(true);
    }
  }

  onEditorContextMenu(event: MouseEvent): void {
    event.preventDefault();
    const items: ContextMenuItem[] = [
      {
        id: 'ed.peek',
        label: 'Peek Definition / References',
        shortcut: 'Alt+Shift+F12',
        icon: 'eye',
        action: () => void this.openPeekDefinition(),
      },
      {
        id: 'ed.rename',
        label: 'Rename Symbol...',
        shortcut: 'F2',
        icon: 'edit',
        action: () => this.openInlineRename(),
      },
      {
        id: 'ed.actions',
        label: 'Quick Fix / Code Actions...',
        shortcut: 'Cmd+.',
        icon: 'lightbulb',
        action: () => void this.toggleCodeActions(),
      },
      {
        id: 'ed.cut',
        label: 'Cut',
        shortcut: 'Cmd+X',
        icon: 'cut',
        separatorBefore: true,
        action: () => void this.cutSelection(),
      },
      {
        id: 'ed.copy',
        label: 'Copy',
        shortcut: 'Cmd+C',
        icon: 'copy',
        action: () => void this.copySelection(),
      },
      {
        id: 'ed.paste',
        label: 'Paste',
        shortcut: 'Cmd+V',
        icon: 'paste',
        action: () => void this.pasteFromClipboard(),
      },
      {
        id: 'ed.pasteHistory',
        label: 'Paste from History...',
        shortcut: 'Cmd+Shift+V',
        icon: 'history',
        action: () => this.clipboardHistoryOpen.set(true),
      },
      {
        id: 'ed.compareClip',
        label: 'Compare Active File with Clipboard',
        icon: 'git-diff',
        separatorBefore: true,
        action: () => {
          void this.clipboard.readText().then(({ text }) => {
            this.compareWithClipboardRequested.emit({
              title: this.activeBuffer()?.title ?? 'Active File',
              left: this.activeBufferFullText(),
              right: text,
            });
          });
        },
      },
      {
        id: 'ed.foldAll',
        label: 'Fold All',
        icon: 'collapse-all',
        separatorBefore: true,
        action: () => this.foldAll(),
      },
      {
        id: 'ed.unfoldAll',
        label: 'Unfold All',
        icon: 'expand-all',
        action: () => this.unfoldAll(),
      },
    ];
    this.contextMenu.openAt(event.clientX, event.clientY, items, 'Editor Actions');
  }

  // --- IME, Wheel & Full VS Code Keyboard Handling (Prompts 021, 022, 023) ---

  onCompositionStart(): void {
    this.isComposing.set(true);
  }

  onCompositionEnd(event: CompositionEvent): void {
    this.isComposing.set(false);
    this.lastCompositionEndAt = event.timeStamp;
    const el = this.imeInput()?.nativeElement;
    const text = event.data || el?.value || '';
    if (el) el.value = '';
    if (text) void this.commitTextInput(text);
  }

  onImeInput(event: Event): void {
    const inputEv = event as InputEvent;
    if (this.isComposing() || inputEv.isComposing) return;
    const el = event.target as HTMLTextAreaElement;
    const value = el.value;
    el.value = '';
    if (inputEv.inputType === 'insertFromPaste') return;
    if (
      value === '\t' &&
      this.lastHandledTabAt !== null &&
      performance.now() - this.lastHandledTabAt < 80
    ) {
      return;
    }
    const isLineBreakInput =
      inputEv.inputType === 'insertLineBreak' ||
      inputEv.inputType === 'insertParagraph' ||
      value === '\n' ||
      value === '\r' ||
      value === '\r\n';
    if (isLineBreakInput) {
      if (this.lastHandledEnterAt !== null && performance.now() - this.lastHandledEnterAt < 80) {
        return;
      }
      void this.enqueueEdit(async () => {
        const id = this.activeBufferId();
        if (!id || !this.guardWritable()) return;
        const f = await this.backend.insertNewline(id);
        this.primaryFrame.set(f);
        this.ensureCaretVisible(f.caret.line);
        this.promotePreviewTab(id);
        this.pauseFollowIfActive();
        await this.syncActiveBufferText();
        await this.refreshBufferList();
      });
      return;
    }
    if (value) void this.commitTextInput(value);
  }

  onImePaste(event: ClipboardEvent): void {
    event.preventDefault();
    const clipText = event.clipboardData?.getData('text/plain') ?? '';
    if (clipText) {
      void this.enqueueEdit(async () => {
        const id = this.activeBufferId();
        if (!id || !this.guardWritable()) return;
        const frame = await this.backend.pasteText(id, clipText, false);
        this.primaryFrame.set(frame);
        this.ensureCaretVisible(frame.caret.line);
        this.promotePreviewTab(id);
        this.pauseFollowIfActive();
        await this.refreshBufferList();
        await this.syncActiveBufferText();
      });
    } else {
      void this.pasteFromClipboard();
    }
  }

  onImeCopy(event: ClipboardEvent): void {
    event.preventDefault();
    void this.copySelection();
  }

  onImeCut(event: ClipboardEvent): void {
    event.preventDefault();
    void this.cutSelection();
  }

  increaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.fontSize() + Math.abs(step)));
    this.fontSize.set(next);
    return next;
  }

  decreaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.fontSize() - Math.abs(step)));
    this.fontSize.set(next);
    return next;
  }

  resetFontSize(): number {
    this.fontSize.set(13);
    return 13;
  }

  onViewportWheel(event: WheelEvent, pane: 'primary' | 'secondary'): void {
    if (event.metaKey || event.ctrlKey) {
      if (!this.mouseWheelZoom()) {
        return;
      }
      event.preventDefault();
      if (event.deltaY < 0) {
        this.increaseFontSize();
      } else {
        this.decreaseFontSize();
      }
      return;
    }

    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      const colDelta = (event.deltaX || event.deltaY) > 0 ? 4 : -4;
      if (pane === 'primary') {
        const nextCol = Math.max(0, this.primaryFirstCol() + colDelta);
        if (nextCol !== this.primaryFirstCol()) {
          this.primaryFirstCol.set(nextCol);
          void this.refreshPrimaryFrame();
        }
      }
      return;
    }

    const lineStep = event.deltaY > 0 ? 3 : event.deltaY < 0 ? -3 : 0;
    if (lineStep === 0) return;
    const frame = pane === 'primary' ? this.primaryFrame() : this.secondaryFrame();
    if (!frame) return;
    const maxFirst = Math.max(1, frame.totalLines - this.effectiveVisibleRows() + 1);
    const cur = pane === 'primary' ? this.primaryFirstLine() : this.secondaryFirstLine();
    const nextFirst = Math.max(1, Math.min(maxFirst, cur + lineStep));
    if (nextFirst === cur) return;
    if (pane === 'primary') {
      this.pauseFollowIfActive();
      this.primaryFirstLine.set(nextFirst);
      void this.refreshPrimaryFrame();
    } else {
      this.secondaryFirstLine.set(nextFirst);
      void this.refreshSecondaryFrame();
    }
  }

  onRunScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.runScript.emit(scriptName);
  }

  onEditorKeydown(event: KeyboardEvent): void {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || this.isComposing() || event.isComposing || event.keyCode === 229) return;

    const mod = event.metaKey || event.ctrlKey;
    const key = event.key;
    const lower = key.toLowerCase();

    // Completion popup keyboard navigation
    if (this.completionOpen() && this.completionItems().length > 0) {
      if (key === 'ArrowDown') {
        event.preventDefault();
        this.completionIndex.update((i) => (i + 1) % this.completionItems().length);
        return;
      }
      if (key === 'ArrowUp') {
        event.preventDefault();
        const len = this.completionItems().length;
        this.completionIndex.update((i) => (i - 1 + len) % len);
        return;
      }
      if (key === 'Enter' || key === 'Tab') {
        event.preventDefault();
        const chosen = this.completionItems()[this.completionIndex()];
        if (chosen) void this.acceptCompletion(chosen);
        return;
      }
      if (key === 'Escape') {
        event.preventDefault();
        this.completionOpen.set(false);
        return;
      }
    }

    // IntelliSense, Quick Fix, Peek, Rename
    if (event.ctrlKey && key === ' ') {
      event.preventDefault();
      void this.triggerCompletions();
      return;
    }
    if ((mod && key === '.') || (event.altKey && key === 'Enter')) {
      event.preventDefault();
      void this.toggleCodeActions();
      return;
    }
    if (event.altKey && event.shiftKey && key === 'F12') {
      event.preventDefault();
      void this.openPeekDefinition();
      return;
    }
    if (key === 'F2') {
      event.preventDefault();
      this.openInlineRename();
      return;
    }
    if (mod && event.shiftKey && lower === 't') {
      event.preventDefault();
      void this.reopenClosedTab();
      return;
    }

    // Clipboard & Clipboard History
    if (mod && lower === 'c' && !event.shiftKey) {
      event.preventDefault();
      void this.copySelection();
      return;
    }
    if (mod && lower === 'x') {
      event.preventDefault();
      void this.cutSelection();
      return;
    }
    if (mod && event.shiftKey && lower === 'v') {
      event.preventDefault();
      this.clipboardHistoryOpen.set(!this.clipboardHistoryOpen());
      return;
    }
    if (mod && lower === 'v') {
      event.preventDefault();
      void this.pasteFromClipboard();
      return;
    }
    if (mod && lower === 'a') {
      event.preventDefault();
      void this.executeOperation('selectAll');
      return;
    }

    // Find & Replace & Save & Undo/Redo
    if (mod && !event.shiftKey && lower === 'f') {
      event.preventDefault();
      void this.openFind(false);
      return;
    }
    if (mod && !event.shiftKey && (lower === 'r' || lower === 'h')) {
      event.preventDefault();
      void this.openFind(true);
      return;
    }
    if (mod && lower === 's') {
      event.preventDefault();
      void this.saveActiveBuffer();
      return;
    }
    if (mod && lower === 'z') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      const op = event.shiftKey ? this.backend.redo(id) : this.backend.undo(id);
      void op.then((f) => {
        this.primaryFrame.set(f);
        void this.syncActiveBufferText();
        return this.refreshBufferList();
      });
      return;
    }
    if (mod && lower === 'y') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.backend.redo(id).then((f) => {
        this.primaryFrame.set(f);
        void this.syncActiveBufferText();
        return this.refreshBufferList();
      });
      return;
    }

    // VS Code Multi-Cursor & Line Power Commands (Prompt 022)
    if (mod && event.shiftKey && lower === 'l') {
      event.preventDefault();
      void this.executeOperation('selectAllOccurrences');
      return;
    }
    if (mod && event.shiftKey && lower === 'k') {
      event.preventDefault();
      void this.executeOperation('deleteLines');
      return;
    }
    if (mod && lower === 'u') {
      event.preventDefault();
      void this.backend.undoCursor(id).then((f) => this.primaryFrame.set(f));
      return;
    }
    if (mod && lower === 'd') {
      event.preventDefault();
      void this.executeOperation(event.shiftKey ? 'duplicateLine' : 'addNextOccurrence');
      return;
    }
    if (event.shiftKey && event.altKey && lower === 'i') {
      event.preventDefault();
      void this.executeOperation('addCursorsToLineEnds');
      return;
    }
    if (mod && event.altKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'addCursorAbove' : 'addCursorBelow');
      return;
    }
    if (event.altKey && event.shiftKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'copyLinesUp' : 'copyLinesDown');
      return;
    }
    if (event.altKey && !mod && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'moveLinesUp' : 'moveLinesDown');
      return;
    }
    if (event.altKey && lower === 'z') {
      event.preventDefault();
      this.wordWrap.set(!this.wordWrap());
      return;
    }
    if (mod && key === 'Enter') {
      event.preventDefault();
      void this.executeOperation(event.shiftKey ? 'insertLineAbove' : 'insertLineBelow');
      return;
    }
    if (mod && event.shiftKey && key === '\\') {
      event.preventDefault();
      const match = findMatchingBracketInLines(
        this.activeBufferFullText().split('\n'),
        frame.caret,
      );
      if (match) {
        const atOpen =
          match.open.line === frame.caret.line &&
          Math.abs(match.open.column - frame.caret.column) <= 1;
        const target = atOpen ? match.close : match.open;
        void this.backend.setCaret(id, target).then((f) => this.primaryFrame.set(f));
      }
      return;
    }
    if (mod && key === '/') {
      event.preventDefault();
      void this.executeOperation('toggleLineComment');
      return;
    }
    if (event.altKey && key === 'Backspace') {
      event.preventDefault();
      void this.executeOperation('deleteWordLeft');
      return;
    }
    if (event.altKey && key === 'Delete') {
      event.preventDefault();
      void this.executeOperation('deleteWordRight');
      return;
    }

    if (key === 'Escape' && !event.shiftKey && !mod && !event.altKey) {
      event.preventDefault();
      if (this.fileTypePickerBufferId()) {
        this.fileTypePickerBufferId.set(null);
      } else if (this.encodingPickerOpen()) {
        this.encodingPickerOpen.set(false);
      } else if (this.clipboardHistoryOpen()) {
        this.clipboardHistoryOpen.set(false);
      } else if (this.inlineRenameOpen()) {
        this.inlineRenameOpen.set(false);
      } else if (this.codeActionsOpen()) {
        this.codeActionsOpen.set(false);
      } else if (this.hoverCard()) {
        this.hoverCard.set(null);
      } else if (this.peekLocations().length > 0) {
        this.peekLocations.set([]);
      } else if (this.findOpen()) {
        void this.closeFind();
      } else {
        void this.backend.clearSecondaryCarets(id).then((f) => this.primaryFrame.set(f));
      }
      return;
    }

    if (key === 'Enter') {
      event.preventDefault();
      if (
        this.lastCompositionEndAt !== null &&
        Math.abs(event.timeStamp - this.lastCompositionEndAt) < 50
      ) {
        return;
      }
      if (!this.guardWritable()) return;
      this.lastHandledEnterAt = performance.now();
      void this.enqueueEdit(async () => {
        const f = await this.backend.insertNewline(id);
        this.primaryFrame.set(f);
        this.ensureCaretVisible(f.caret.line);
        this.promotePreviewTab(id);
        this.pauseFollowIfActive();
        await this.syncActiveBufferText();
        await this.refreshBufferList();
      });
      return;
    }
    if (key === 'Backspace') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        const f = await this.backend.deleteBackward(id);
        this.primaryFrame.set(f);
        this.ensureCaretVisible(f.caret.line);
        this.promotePreviewTab(id);
        this.pauseFollowIfActive();
        await this.syncActiveBufferText();
        await this.refreshBufferList();
      });
      return;
    }
    if (key === 'Delete') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        const f = await this.backend.deleteForward(id);
        this.primaryFrame.set(f);
        this.ensureCaretVisible(f.caret.line);
        this.promotePreviewTab(id);
        this.pauseFollowIfActive();
        await this.syncActiveBufferText();
        await this.refreshBufferList();
      });
      return;
    }
    if (key === 'Tab') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      this.lastHandledTabAt = performance.now();
      // 1. Accept Ghost Text if present
      const ghost = this.activeGhostText();
      if (!event.shiftKey && ghost) {
        void this.commitTextInput(ghost);
        return;
      }
      // 2. Try Postfix Completion (e.g. `foo.log` + Tab -> `console.log(foo);`)
      if (!event.shiftKey) {
        const curLine = this.activeBufferFullText().split('\n')[frame.caret.line - 1] ?? '';
        const prefix = curLine.slice(0, frame.caret.column - 1);
        if (expandPostfixClient(prefix, frame.language)) {
          void this.executeOperation('expandPostfix');
          return;
        }
      }
      // 3. Collapsed caret(s) without Shift -> insert indentation at caret so typing continues after it
      const hasSelection = frame.carets.some(
        (c) => c.anchor.line !== c.head.line || c.anchor.column !== c.head.column,
      );
      if (!event.shiftKey && !hasSelection) {
        const unit = frame.indentStyle.useTabs
          ? '\t'
          : ' '.repeat(Math.max(1, frame.indentStyle.size));
        void this.commitTextInput(unit);
        return;
      }
      void this.enqueueEdit(() =>
        this.executeOperation(event.shiftKey ? 'unindentLines' : 'indentLines'),
      );
      return;
    }

    // Cursor Navigation & Shift-Selection
    if (
      key === 'ArrowUp' ||
      key === 'ArrowDown' ||
      key === 'ArrowLeft' ||
      key === 'ArrowRight' ||
      key === 'Home' ||
      key === 'End' ||
      key === 'PageUp' ||
      key === 'PageDown'
    ) {
      event.preventDefault();
      const head = frame.caret;
      const curRow = frame.lines.find((l) => l.lineNumber === head.line);
      let nextPos: EditorPosition = { ...head };
      const pageStep = Math.max(5, this.effectiveVisibleRows() - 2);

      if (key === 'ArrowUp') {
        nextPos = mod
          ? { line: 1, column: 1 }
          : { line: Math.max(1, head.line - 1), column: head.column };
      } else if (key === 'ArrowDown') {
        nextPos = mod
          ? { line: frame.totalLines, column: 1 }
          : { line: Math.min(frame.totalLines, head.line + 1), column: head.column };
      } else if (key === 'PageUp') {
        nextPos = { line: Math.max(1, head.line - pageStep), column: head.column };
      } else if (key === 'PageDown') {
        nextPos = { line: Math.min(frame.totalLines, head.line + pageStep), column: head.column };
      } else if (key === 'ArrowLeft') {
        if (mod) {
          nextPos = { line: head.line, column: 1 };
        } else if (event.altKey && curRow) {
          const textBefore = curRow.text.slice(0, Math.max(0, head.column - 1 - frame.firstCol));
          const m = /([A-Za-z0-9_$]+|\s+|[^\sA-Za-z0-9_$]+)$/.exec(textBefore);
          nextPos = { line: head.line, column: Math.max(1, head.column - (m?.[1]?.length ?? 1)) };
        } else if (head.column <= 1 && head.line > 1) {
          const prevRow = frame.lines.find((l) => l.lineNumber === head.line - 1);
          nextPos = {
            line: head.line - 1,
            column: (prevRow?.text.length ?? 0) + frame.firstCol + 1,
          };
        } else {
          nextPos = { line: head.line, column: Math.max(1, head.column - 1) };
        }
      } else if (key === 'ArrowRight') {
        const lineEndCol = (curRow?.text.length ?? 0) + frame.firstCol + 1;
        if (mod) {
          nextPos = { line: head.line, column: lineEndCol };
        } else if (event.altKey && curRow) {
          const textAfter = curRow.text.slice(Math.max(0, head.column - 1 - frame.firstCol));
          const m = /^([A-Za-z0-9_$]+|\s+|[^\sA-Za-z0-9_$]+)/.exec(textAfter);
          nextPos = { line: head.line, column: head.column + (m?.[1]?.length ?? 1) };
        } else if (head.column >= lineEndCol && head.line < frame.totalLines) {
          nextPos = { line: head.line + 1, column: 1 };
        } else {
          nextPos = { line: head.line, column: head.column + 1 };
        }
      } else if (key === 'Home') {
        nextPos = { line: head.line, column: 1 };
      } else if (key === 'End') {
        nextPos = { line: head.line, column: (curRow?.text.length ?? 0) + frame.firstCol + 1 };
      }

      const primaryCaret = frame.carets[0];
      const navOp =
        event.shiftKey && primaryCaret
          ? this.backend.setSelection(id, primaryCaret.anchor, nextPos)
          : this.backend.setCaret(id, nextPos);
      void navOp.then((f) => {
        this.primaryFrame.set(f);
        this.ensureCaretVisible(f.caret.line);
      });
    }
  }

  private hitTestCodeLine(event: MouseEvent, line: RenderedLine): EditorPosition {
    const frame = this.primaryFrame();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const paddingLeft = 12;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - paddingLeft) : 0;
    const col = pixelOffsetToColumn(
      offsetX,
      line.rawText,
      frame?.firstCol ?? 0,
      this.charWidthPx(),
      frame?.indentStyle.size ?? 2,
    );
    return { line: line.lineNumber, column: col };
  }

  private hitTestViewport(event: PointerEvent): EditorPosition | null {
    const vp = this.primaryViewport()?.nativeElement;
    const frame = this.primaryFrame();
    const lines = this.primaryLines();
    if (!vp || !frame || lines.length === 0) return null;

    const codeEls = vp.querySelectorAll<HTMLElement>('.se-code-line[data-line]');
    let bestLine = lines[0];
    let bestRect: DOMRect | null = null;
    let bestDist = Number.POSITIVE_INFINITY;

    codeEls.forEach((el) => {
      const r = el.getBoundingClientRect();
      const ln = Number(el.dataset['line']);
      const matched = lines.find((l) => l.lineNumber === ln);
      if (!matched) return;
      if (event.clientY >= r.top && event.clientY <= r.bottom) {
        bestLine = matched;
        bestRect = r;
        bestDist = 0;
      } else {
        const dist = Math.min(Math.abs(event.clientY - r.top), Math.abs(event.clientY - r.bottom));
        if (dist < bestDist) {
          bestDist = dist;
          bestLine = matched;
          bestRect = r;
        }
      }
    });

    if (!bestLine) return null;
    const rect = bestRect as DOMRect | null;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - 12) : 0;
    const col = pixelOffsetToColumn(
      offsetX,
      bestLine.rawText,
      frame.firstCol,
      this.charWidthPx(),
      frame.indentStyle.size,
    );
    return { line: bestLine.lineNumber, column: col };
  }

  private ensureCaretVisible(lineNumber: number): void {
    const first = this.primaryFirstLine();
    const visible = this.effectiveVisibleRows();
    if (this.typewriterScroll()) {
      const centered = Math.max(1, lineNumber - Math.floor(visible / 2));
      if (centered !== first) {
        this.primaryFirstLine.set(centered);
        void this.refreshPrimaryFrame();
      }
      return;
    }
    if (lineNumber < first) {
      this.primaryFirstLine.set(lineNumber);
      void this.refreshPrimaryFrame();
    } else if (lineNumber >= first + visible) {
      this.primaryFirstLine.set(Math.max(1, lineNumber - visible + 2));
      void this.refreshPrimaryFrame();
    }
  }

  private async bootstrapBuffers(seeds: readonly CreateBufferOptions[]): Promise<void> {
    const existing = await this.backend.listBuffers();
    if (existing.length === 0 && seeds.length > 0) {
      for (const seed of seeds) {
        await this.backend.createBuffer(seed);
      }
    } else if (existing.length === 0) {
      await this.backend.createBuffer({
        title: 'welcome.ts',
        path: 'src/welcome.ts',
        language: 'typeScript',
        text: '// Dev Commander Super-Editor\nexport const greeting: string = "Hello, Dev Commander!";\n',
      });
    }
    const list = await this.backend.listBuffers();
    this.buffers.set(list);
    const first = list[0];
    if (first) await this.selectBuffer(first.id);
    if (
      !this.destroyed &&
      typeof document !== 'undefined' &&
      (!document.activeElement || document.activeElement === document.body)
    ) {
      queueMicrotask(() => this.focusImeInput());
    }
  }

  private enqueueEdit(task: () => Promise<void>): Promise<void> {
    const next = this.editChain.then(task, task);
    this.editChain = next.catch(() => {
      // Keep the edit queue healthy even if an individual operation fails.
    });
    return next;
  }

  private commitTextInput(text: string): Promise<void> {
    return this.enqueueEdit(async () => {
      const id = this.activeBufferId();
      if (!id || !this.guardWritable()) return;
      const frame =
        text.length === 1
          ? await this.backend.insertWithAutoClose(id, text)
          : await this.backend.insertText(id, text);
      this.primaryFrame.set(frame);
      this.ensureCaretVisible(frame.caret.line);
      this.promotePreviewTab(id);
      this.pauseFollowIfActive();
      await this.refreshBufferList();
      await this.syncActiveBufferText();
      if (text === '.' || text === ':') {
        void this.triggerCompletions();
      } else if (text === '(' || text === ',') {
        const sig = await this.intelligence.provideSignatureHelp(
          this.activeBufferFullText(),
          frame.language,
          frame.caret,
        );
        this.signatureHelp.set(sig);
      }
    });
  }

  private async readSingleLineSelection(): Promise<string | null> {
    const id = this.activeBufferId();
    if (!id) return null;
    const payload = await this.backend.getSelectedText(id);
    if (payload.wholeLine) return null;
    const candidate = payload.segments.find((segment) => segment.length > 0) ?? payload.text;
    if (!candidate || candidate.includes('\n') || candidate.includes('\r')) {
      return null;
    }
    return candidate;
  }

  private scheduleFindInputFocus(): void {
    const focusNow = () => {
      const bar = this.findBar();
      if (!bar) return false;
      bar.focusInput(this.searchQuery());
      return true;
    };
    if (focusNow()) {
      queueMicrotask(() => {
        focusNow();
      });
      return;
    }
    afterNextRender(
      () => {
        focusNow();
      },
      { injector: this.injector },
    );
  }

  private resolveInitialMatchIndex(matches: readonly SearchMatch[]): number {
    if (matches.length === 0) return 0;
    const frame = this.primaryFrame();
    if (!frame) return 0;
    const primary = frame.carets[0];
    if (primary) {
      const [start, end] =
        primary.anchor.line < primary.head.line ||
        (primary.anchor.line === primary.head.line && primary.anchor.column <= primary.head.column)
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      const exactIdx = matches.findIndex(
        (m) =>
          m.start.line === start.line &&
          m.start.column === start.column &&
          m.end.line === end.line &&
          m.end.column === end.column,
      );
      if (exactIdx >= 0) return exactIdx;
    }
    const caret = frame.caret;
    const atOrAfterIdx = matches.findIndex(
      (m) =>
        m.start.line > caret.line ||
        (m.start.line === caret.line && m.start.column >= caret.column),
    );
    return atOrAfterIdx >= 0 ? atOrAfterIdx : 0;
  }

  private async runSearch(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id) return;
    if (!query) {
      this.searchMatches.set([]);
      const frame = await this.backend.setDecorations(id, 'search', []);
      this.primaryFrame.set(frame);
      return;
    }
    try {
      const matches = await this.backend.search(id, query, this.searchOptions());
      this.searchMatches.set(matches);
      this.activeMatchIndex.set(this.resolveInitialMatchIndex(matches));
      const frame = await this.backend.setDecorations(
        id,
        'search',
        matches.map((m) => ({
          owner: 'search',
          kind: 'searchHit',
          startLine: m.start.line,
          startCol: m.start.column,
          endLine: m.end.line,
          endCol: m.end.column,
        })),
      );
      this.primaryFrame.set(frame);
    } catch {
      this.searchMatches.set([]);
    }
  }

  private async refreshBufferList(): Promise<void> {
    this.buffers.set(await this.backend.listBuffers());
  }

  private async syncActiveBufferText(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      this.activeBufferFullText.set('');
      return;
    }
    this.activeBufferFullText.set(await this.backend.getBufferText(id));
  }

  private async refreshPrimaryFrame(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    const frame = await this.backend.getViewportFrame(
      id,
      this.primaryFirstLine(),
      this.effectiveVisibleRows(),
      this.primaryFirstCol(),
      this.visibleCols(),
    );
    this.primaryFrame.set(frame);
  }

  private async refreshSecondaryFrame(): Promise<void> {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    if (!id || !this.splitEnabled()) return;
    const frame = await this.backend.getViewportFrame(
      id,
      this.secondaryFirstLine(),
      this.effectiveVisibleRows(),
      0,
      this.visibleCols(),
    );
    this.secondaryFrame.set(frame);
  }
}
