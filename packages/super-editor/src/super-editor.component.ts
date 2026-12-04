import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { BreadcrumbSegment, BreadcrumbsComponent, SplitPaneComponent } from '@dev-commander/ui-kit';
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
  LineEnding,
  SearchMatch,
  SearchOptions,
  TokenKind,
  ViewportFrame,
} from './editor-backend.api';

export interface RenderedSegment {
  readonly key: string;
  readonly text: string;
  readonly tokenClass: string;
  readonly decoClass: string;
  readonly tooltip: string | null;
}

export interface RenderedLine {
  readonly lineNumber: number;
  readonly isActiveLine: boolean;
  readonly hasWholeLineDeco: boolean;
  readonly wholeLineDecoClass: string;
  readonly gutterIcon: string | null;
  readonly gutterKind: DecorationKind | null;
  readonly runnableScript: string | null;
  readonly colors: readonly FrameColorSwatch[];
  readonly segments: readonly RenderedSegment[];
  readonly caretCols: readonly number[];
  readonly rawLength: number;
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
};

const LINE_ENDING_LABELS: Record<LineEnding, string> = {
  lf: 'LF',
  crlf: 'CRLF',
  cr: 'CR',
};

function buildRenderedLines(frame: ViewportFrame | null): RenderedLine[] {
  if (!frame) {
    return [];
  }

  const activeLineNumbers = new Set(frame.carets.map((c) => c.head.line));
  const caretsByLine = new Map<number, number[]>();
  for (const caret of frame.carets) {
    const col = Math.max(0, caret.head.column - 1 - frame.firstCol);
    const list = caretsByLine.get(caret.head.line) ?? [];
    list.push(col);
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

  return frame.lines.map((line, idx) => {
    const lineSpans: readonly HighlightSpan[] = frame.spans[idx] ?? [];
    const lineDecos = decosByLine.get(line.lineNumber) ?? [];
    const lineColors = colorsByLine.get(line.lineNumber) ?? [];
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
      segments.push({
        key: `${line.lineNumber}:${start}-${end}`,
        text: text.slice(start, end),
        tokenClass: spanMatch ? TOKEN_CLASS_MAP[spanMatch.tokenKind] : 'syn-plain',
        decoClass: decoMatch ? DECO_CLASS_MAP[decoMatch.kind] : '',
        tooltip: decoMatch?.message ?? null,
      });
    }

    const wholeLineDeco = lineDecos.find((d) => d.wholeLine);
    const gutterDeco =
      lineDecos.find((d) => d.gutter) ??
      lineDecos.find((d) => d.kind === 'error' || d.kind === 'warning');

    return {
      lineNumber: line.lineNumber,
      isActiveLine: activeLineNumbers.has(line.lineNumber),
      hasWholeLineDeco: Boolean(wholeLineDeco),
      wholeLineDecoClass: wholeLineDeco ? DECO_CLASS_MAP[wholeLineDeco.kind] : '',
      gutterIcon:
        gutterDeco?.gutter ??
        (gutterDeco?.kind === 'error' ? '!' : gutterDeco?.kind === 'warning' ? '^' : null),
      gutterKind: gutterDeco?.kind ?? null,
      runnableScript: line.runnableScript ?? null,
      colors: lineColors,
      segments,
      caretCols: caretsByLine.get(line.lineNumber) ?? [],
      rawLength: len,
    };
  });
}

@Component({
  selector: 'dc-super-editor',
  imports: [BreadcrumbsComponent, SplitPaneComponent],
  host: {
    class: 'dc-super-editor-host',
    '[style.--ed-font-size.px]': 'fontSize()',
  },
  template: `
    <div class="se-shell">
      <!-- Multi-Tab Bar & Split View Controls -->
      <div class="se-tabbar">
        <div class="se-tabs" role="tablist" aria-label="Open editor buffers">
          @for (tab of buffers(); track tab.id) {
            <div class="se-tab" role="presentation" [class.active]="tab.id === activeBufferId()">
              <button
                type="button"
                role="tab"
                class="se-tab-select"
                [attr.aria-selected]="tab.id === activeBufferId()"
                (click)="selectBuffer(tab.id)"
              >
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
                (click)="closeTab(tab.id)"
              >
                x
              </button>
            </div>
          }
          <button
            type="button"
            class="se-icon-btn"
            aria-label="New untitled buffer"
            title="New buffer"
            (click)="createUntitledBuffer()"
          >
            +
          </button>
        </div>

        <div class="se-tab-actions">
          <button
            type="button"
            class="se-action-btn"
            [class.active]="findOpen()"
            aria-label="Toggle Find and Replace"
            (click)="openFind(false)"
          >
            Find
          </button>
          <button
            type="button"
            class="se-action-btn"
            [class.active]="splitEnabled()"
            aria-label="Toggle split editor view"
            [attr.aria-pressed]="splitEnabled()"
            (click)="toggleSplitView()"
          >
            Split
          </button>
        </div>
      </div>

      <!-- Breadcrumbs Bar -->
      <div class="se-breadcrumbs">
        <dc-breadcrumbs
          [segments]="breadcrumbSegments()"
          (segmentSelected)="breadcrumbSelected.emit($event)"
        />
        <ng-content select="[dcEditorBreadcrumbs]" />
      </div>

      <!-- Inline Find & Replace Bar -->
      @if (findOpen()) {
        <div class="se-findbar" role="search" aria-label="Find and replace in file">
          <div class="se-find-row">
            <input
              #findInput
              type="text"
              class="se-find-input"
              placeholder="Find..."
              aria-label="Find query"
              [value]="searchQuery()"
              (input)="onSearchQueryInput($event)"
              (keydown.enter)="navigateMatch(1)"
              (keydown.escape)="closeFind()"
            />
            <span class="se-find-count" aria-live="polite">{{ matchSummary() }}</span>
            <button
              type="button"
              class="se-toggle-btn"
              [class.active]="searchOptions().caseSensitive"
              [attr.aria-pressed]="searchOptions().caseSensitive"
              title="Match Case"
              (click)="toggleSearchOption('caseSensitive')"
            >
              Aa
            </button>
            <button
              type="button"
              class="se-toggle-btn"
              [class.active]="searchOptions().wholeWord"
              [attr.aria-pressed]="searchOptions().wholeWord"
              title="Whole Word"
              (click)="toggleSearchOption('wholeWord')"
            >
              W
            </button>
            <button
              type="button"
              class="se-toggle-btn"
              [class.active]="searchOptions().regex"
              [attr.aria-pressed]="searchOptions().regex"
              title="Regular Expression"
              (click)="toggleSearchOption('regex')"
            >
              .*
            </button>
            <button
              type="button"
              class="se-icon-btn"
              aria-label="Previous match"
              (click)="navigateMatch(-1)"
            >
              Prev
            </button>
            <button
              type="button"
              class="se-icon-btn"
              aria-label="Next match"
              (click)="navigateMatch(1)"
            >
              Next
            </button>
            <button
              type="button"
              class="se-toggle-btn"
              [class.active]="replaceOpen()"
              [attr.aria-pressed]="replaceOpen()"
              (click)="replaceOpen.set(!replaceOpen())"
            >
              Replace
            </button>
            <button
              type="button"
              class="se-icon-btn"
              aria-label="Close find bar"
              (click)="closeFind()"
            >
              x
            </button>
          </div>

          @if (replaceOpen()) {
            <div class="se-find-row">
              <input
                type="text"
                class="se-find-input"
                placeholder="Replace with..."
                aria-label="Replacement text"
                [value]="replaceText()"
                (input)="onReplaceInput($event)"
                (keydown.escape)="closeFind()"
              />
              <button type="button" class="se-action-btn" (click)="replaceAllMatches()">
                Replace All
              </button>
            </div>
          }
        </div>
      }

      <!-- Main Editor Area (Single or Side-by-Side Split) -->
      <div class="se-workspace">
        @if (splitEnabled()) {
          <dc-split-pane
            [direction]="splitDirection()"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <div
                class="se-viewport"
                role="region"
                aria-label="Primary code editor"
                (wheel)="onViewportWheel($event, 'primary')"
                (mousedown)="focusImeInput()"
              >
                <textarea
                  #imeInput
                  class="se-ime-capture"
                  aria-label="Code editor input"
                  autocomplete="off"
                  autocorrect="off"
                  autocapitalize="off"
                  spellcheck="false"
                  (compositionstart)="isComposing.set(true)"
                  (compositionend)="onCompositionEnd($event)"
                  (input)="onImeInput($event)"
                  (keydown)="onEditorKeydown($event)"
                ></textarea>

                @for (line of primaryLines(); track line.lineNumber) {
                  <div
                    class="se-row"
                    [class.active-line]="line.isActiveLine"
                    [class.whole-line-deco]="line.hasWholeLineDeco"
                  >
                    <div class="se-gutter">
                      @if (line.runnableScript; as scriptName) {
                        <button
                          type="button"
                          class="se-run-btn"
                          [attr.aria-label]="'Run script ' + scriptName"
                          [title]="'Run ' + scriptName"
                          (click)="onRunScript($event, scriptName)"
                        >
                          &gt;
                        </button>
                      }
                      @if (line.gutterIcon) {
                        <span
                          class="se-gutter-badge"
                          [class.badge-error]="line.gutterKind === 'error'"
                          [class.badge-warning]="line.gutterKind === 'warning'"
                        >
                          {{ line.gutterIcon }}
                        </span>
                      }
                      <span class="se-linenum">{{ line.lineNumber }}</span>
                    </div>

                    <button
                      type="button"
                      class="se-code-line"
                      [attr.aria-label]="'Line ' + line.lineNumber"
                      (click)="onLineClick($event, line)"
                      (dblclick)="onLineDoubleClick($event, line)"
                    >
                      @for (swatch of line.colors; track swatch.startCol) {
                        <span
                          class="se-color-swatch"
                          [style.background-color]="swatch.hex"
                          [title]="swatch.raw"
                          aria-hidden="true"
                        ></span>
                      }
                      @for (seg of line.segments; track seg.key) {
                        <span
                          [class]="seg.tokenClass + (seg.decoClass ? ' ' + seg.decoClass : '')"
                          [attr.title]="seg.tooltip"
                          >{{ seg.text }}</span
                        >
                      }
                      @if (line.segments.length === 0) {
                        <span class="se-empty-line">&nbsp;</span>
                      }
                      @for (col of line.caretCols; track $index) {
                        <span class="se-caret" [style.left.ch]="col" aria-hidden="true"></span>
                      }
                    </button>
                  </div>
                }
              </div>
            </div>

            <div dcSplitSecond class="se-pane se-pane-secondary">
              <div class="se-split-header">
                <span class="se-split-title">{{ secondaryBufferTitle() }}</span>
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
                      <span class="se-linenum">{{ line.lineNumber }}</span>
                    </div>
                    <div class="se-code-line se-code-readonly">
                      @for (seg of line.segments; track seg.key) {
                        <span
                          [class]="seg.tokenClass + (seg.decoClass ? ' ' + seg.decoClass : '')"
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
            <div
              class="se-viewport"
              role="region"
              aria-label="Code editor"
              (wheel)="onViewportWheel($event, 'primary')"
              (mousedown)="focusImeInput()"
            >
              <textarea
                #imeInput
                class="se-ime-capture"
                aria-label="Code editor input"
                autocomplete="off"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                (compositionstart)="isComposing.set(true)"
                (compositionend)="onCompositionEnd($event)"
                (input)="onImeInput($event)"
                (keydown)="onEditorKeydown($event)"
              ></textarea>

              @for (line of primaryLines(); track line.lineNumber) {
                <div
                  class="se-row"
                  [class.active-line]="line.isActiveLine"
                  [class.whole-line-deco]="line.hasWholeLineDeco"
                >
                  <div class="se-gutter">
                    @if (line.runnableScript; as scriptName) {
                      <button
                        type="button"
                        class="se-run-btn"
                        [attr.aria-label]="'Run script ' + scriptName"
                        [title]="'Run ' + scriptName"
                        (click)="onRunScript($event, scriptName)"
                      >
                        &gt;
                      </button>
                    }
                    @if (line.gutterIcon) {
                      <span
                        class="se-gutter-badge"
                        [class.badge-error]="line.gutterKind === 'error'"
                        [class.badge-warning]="line.gutterKind === 'warning'"
                      >
                        {{ line.gutterIcon }}
                      </span>
                    }
                    <span class="se-linenum">{{ line.lineNumber }}</span>
                  </div>

                  <button
                    type="button"
                    class="se-code-line"
                    [attr.aria-label]="'Line ' + line.lineNumber"
                    (click)="onLineClick($event, line)"
                    (dblclick)="onLineDoubleClick($event, line)"
                  >
                    @for (swatch of line.colors; track swatch.startCol) {
                      <span
                        class="se-color-swatch"
                        [style.background-color]="swatch.hex"
                        [title]="swatch.raw"
                        aria-hidden="true"
                      ></span>
                    }
                    @for (seg of line.segments; track seg.key) {
                      <span
                        [class]="seg.tokenClass + (seg.decoClass ? ' ' + seg.decoClass : '')"
                        [attr.title]="seg.tooltip"
                        >{{ seg.text }}</span
                      >
                    }
                    @if (line.segments.length === 0) {
                      <span class="se-empty-line">&nbsp;</span>
                    }
                    @for (col of line.caretCols; track $index) {
                      <span class="se-caret" [style.left.ch]="col" aria-hidden="true"></span>
                    }
                  </button>
                </div>
              }
            </div>
          </div>
        }
      </div>

      <!-- Clickable Status Strip -->
      <footer class="se-status" aria-label="Editor status bar">
        <div class="se-status-left">
          <span class="se-status-item">{{ caretLabel() }}</span>
          @if (selectionLabel(); as selInfo) {
            <span class="se-status-item se-status-accent">{{ selInfo }}</span>
          }
        </div>
        <div class="se-status-right">
          <span class="se-status-item">{{ languageLabel() }}</span>
          <span class="se-status-item">{{ encodingLabel() }}</span>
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

    .se-shell {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      overflow: hidden;
      background: var(--ed-bg);
    }

    .se-tabbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 0 8px;
      min-height: 32px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      overflow-x: auto;
      min-width: 0;
    }

    .se-tab {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
    }

    .se-tab.active {
      background: var(--ed-bg);
      color: var(--dc-text);
      box-shadow: inset 0 -2px 0 var(--dc-accent);
    }

    .se-tab-select {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      border: none;
      background: transparent;
      color: inherit;
      font-size: 12px;
      padding: 5px 8px;
      cursor: pointer;
    }

    .se-tab-close,
    .se-icon-btn,
    .se-action-btn,
    .se-toggle-btn {
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .se-tab-close:hover,
    .se-icon-btn:hover,
    .se-action-btn:hover,
    .se-toggle-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .se-action-btn.active,
    .se-toggle-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }

    .se-dirty-dot {
      width: 6px;
      height: 6px;
      border-radius: 999px;
      background: var(--dc-accent);
      display: inline-block;
    }

    .se-tab-actions {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .se-breadcrumbs {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 2px 10px;
      min-height: 24px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-findbar {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px 10px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border);
    }

    .se-find-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .se-find-input {
      flex: 1 1 180px;
      min-width: 140px;
      max-width: 320px;
      padding: 4px 8px;
      font-size: 12px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text);
      background: var(--ed-bg);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
    }

    .se-find-input:focus {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .se-find-count {
      font-size: 11px;
      color: var(--dc-text-muted);
      min-width: 64px;
    }

    .se-workspace {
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

    .se-split-header {
      padding: 3px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-viewport {
      position: relative;
      flex: 1 1 auto;
      overflow: auto;
      font-family: var(--dc-font-mono);
      font-size: var(--ed-font-size, var(--dc-font-size-code));
      line-height: 1.55;
      background: var(--ed-bg);
      color: var(--ed-text);
      padding: 6px 0;
    }

    .se-ime-capture {
      position: absolute;
      top: 0;
      left: 0;
      width: 1px;
      height: 1px;
      opacity: 0;
      padding: 0;
      border: 0;
      pointer-events: none;
    }

    .se-row {
      display: flex;
      align-items: stretch;
      min-height: 1.55em;
    }

    .se-row.active-line {
      background: var(--ed-line-highlight);
    }

    .se-gutter {
      flex: 0 0 64px;
      display: inline-flex;
      align-items: center;
      justify-content: flex-end;
      gap: 4px;
      padding: 0 10px 0 6px;
      background: var(--ed-gutter-bg);
      color: var(--ed-gutter-fg);
      border-right: 1px solid var(--dc-border-subtle);
      user-select: none;
    }

    .se-linenum {
      font-variant-numeric: tabular-nums;
      font-size: 0.9em;
    }

    .se-run-btn {
      border: none;
      background: transparent;
      color: var(--dc-success);
      font-weight: 700;
      font-size: 11px;
      padding: 0 3px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .se-run-btn:hover {
      background: var(--dc-bg-hover);
    }

    .se-gutter-badge {
      font-size: 10px;
      font-weight: 700;
      padding: 0 3px;
      border-radius: 3px;
    }

    .se-gutter-badge.badge-error {
      color: var(--dc-danger);
    }

    .se-gutter-badge.badge-warning {
      color: var(--dc-warning);
    }

    .se-code-line {
      position: relative;
      flex: 1 1 auto;
      display: inline-flex;
      align-items: center;
      border: none;
      background: transparent;
      color: inherit;
      font: inherit;
      text-align: left;
      white-space: pre;
      padding: 0 12px;
      margin: 0;
      cursor: text;
    }

    .se-code-line:focus-visible {
      outline: none;
      box-shadow: inset var(--dc-focus-ring);
    }

    .se-color-swatch {
      display: inline-block;
      width: 10px;
      height: 10px;
      border-radius: 2px;
      border: 1px solid var(--dc-border);
      margin-right: 4px;
      flex-shrink: 0;
    }

    .se-caret {
      position: absolute;
      top: 1px;
      bottom: 1px;
      width: 2px;
      margin-left: 12px;
      background: var(--ed-caret);
      pointer-events: none;
    }

    .syn-keyword {
      color: var(--syn-keyword);
      font-weight: 600;
    }

    .syn-string {
      color: var(--syn-string);
    }

    .syn-number {
      color: var(--syn-number);
    }

    .syn-type {
      color: var(--syn-type);
    }

    .syn-function {
      color: var(--syn-function);
    }

    .syn-property {
      color: var(--syn-property);
    }

    .syn-comment {
      color: var(--syn-comment);
      font-style: italic;
    }

    .syn-operator {
      color: var(--syn-operator);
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
      gap: 12px;
      padding: 0 10px;
      min-height: var(--dc-statusbar-h);
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
    }

    .se-status-left,
    .se-status-right {
      display: inline-flex;
      align-items: center;
      gap: 10px;
    }

    .se-status-accent {
      color: var(--dc-accent);
      font-weight: 600;
    }

    .se-status-btn {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 5px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .se-status-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }
  `,
})
export class SuperEditorComponent {
  private readonly backend = inject(EDITOR_BACKEND_API);

  /** Optional initial buffers loaded when the editor mounts. */
  readonly initialBuffers = input<readonly CreateBufferOptions[]>([]);
  /** Number of visible rows requested per viewport frame slice. */
  readonly visibleRows = input<number>(40);
  /** Number of visible columns requested per viewport frame slice. */
  readonly visibleCols = input<number>(160);
  /** Zoomable monospace font size in pixels (Cmd/Ctrl+Wheel). */
  readonly fontSize = model<number>(13);

  readonly activeBufferChange = output<BufferSummary | null>();
  readonly activeFrameChange = output<ViewportFrame | null>();
  readonly bufferSaved = output<BufferSummary>();
  readonly runScript = output<string>();
  readonly breadcrumbSelected = output<BreadcrumbSegment>();

  private readonly imeInput = viewChild<ElementRef<HTMLTextAreaElement>>('imeInput');
  private readonly findInput = viewChild<ElementRef<HTMLInputElement>>('findInput');

  readonly buffers = signal<BufferSummary[]>([]);
  readonly activeBufferId = signal<string | null>(null);
  readonly secondaryBufferId = signal<string | null>(null);
  readonly primaryFrame = signal<ViewportFrame | null>(null);
  readonly secondaryFrame = signal<ViewportFrame | null>(null);
  readonly primaryFirstLine = signal<number>(1);
  readonly secondaryFirstLine = signal<number>(1);
  readonly splitEnabled = signal<boolean>(false);
  readonly splitDirection = signal<'horizontal' | 'vertical'>('horizontal');
  readonly splitRatio = signal<number>(0.5);

  readonly findOpen = signal<boolean>(false);
  readonly replaceOpen = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly replaceText = signal<string>('');
  readonly searchOptions = signal<SearchOptions>({
    caseSensitive: false,
    wholeWord: false,
    regex: false,
  });
  readonly searchMatches = signal<SearchMatch[]>([]);
  readonly activeMatchIndex = signal<number>(0);
  readonly isComposing = signal<boolean>(false);

  readonly activeBuffer = computed(
    () => this.buffers().find((b) => b.id === this.activeBufferId()) ?? null,
  );

  readonly secondaryBufferTitle = computed(() => {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    return this.buffers().find((b) => b.id === id)?.title ?? 'Split View';
  });

  readonly primaryLines = computed(() => buildRenderedLines(this.primaryFrame()));
  readonly secondaryLines = computed(() => buildRenderedLines(this.secondaryFrame()));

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
    }));
  });

  readonly caretLabel = computed(() => {
    const frame = this.primaryFrame();
    if (!frame) {
      return 'Ln 1, Col 1';
    }
    return `Ln ${frame.caret.line}, Col ${frame.caret.column}`;
  });

  readonly selectionLabel = computed<string | null>(() => {
    const frame = this.primaryFrame();
    if (!frame) {
      return null;
    }
    if (frame.carets.length > 1) {
      return `${frame.carets.length} carets`;
    }
    const first = frame.carets[0];
    if (!first) {
      return null;
    }
    if (first.anchor.line === first.head.line && first.anchor.column === first.head.column) {
      return null;
    }
    const lines = Math.abs(first.head.line - first.anchor.line) + 1;
    if (lines > 1) {
      return `${lines} lines selected`;
    }
    const cols = Math.abs(first.head.column - first.anchor.column);
    return `${cols} selected`;
  });

  readonly languageLabel = computed(() => this.primaryFrame()?.language ?? 'plainText');

  readonly encodingLabel = computed(() => {
    const enc = this.primaryFrame()?.encoding ?? 'utf8';
    return ENCODING_LABELS[enc];
  });

  readonly lineEndingLabel = computed(() => {
    const eol = this.primaryFrame()?.lineEnding ?? 'lf';
    return LINE_ENDING_LABELS[eol];
  });

  readonly indentLabel = computed(() => {
    const indent = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    return indent.useTabs ? `Tabs: ${indent.size}` : `Spaces: ${indent.size}`;
  });

  readonly matchSummary = computed(() => {
    const query = this.searchQuery();
    if (!query) {
      return '';
    }
    const total = this.searchMatches().length;
    if (total === 0) {
      return '0 matches';
    }
    return `${this.activeMatchIndex() + 1} / ${total}`;
  });

  private initialized = false;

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
    }
    return this.buffers().find((b) => b.id === targetId) ?? this.buffers()[0];
  }

  async goToPosition(line: number, column = 1): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const targetLine = Math.max(1, Math.trunc(line));
    const targetCol = Math.max(1, Math.trunc(column));
    const firstLine = Math.max(1, targetLine - Math.floor(this.visibleRows() / 3));
    this.primaryFirstLine.set(firstLine);
    await this.backend.setCaret(id, { line: targetLine, column: targetCol });
    const frame = await this.backend.getViewportFrame(
      id,
      firstLine,
      this.visibleRows(),
      0,
      this.visibleCols(),
    );
    this.primaryFrame.set(frame);
  }

  async openSplit(direction: 'horizontal' | 'vertical'): Promise<void> {
    this.splitDirection.set(direction);
    if (!this.splitEnabled()) {
      await this.toggleSplitView();
    }
  }

  async saveAllBuffers(): Promise<number> {
    const dirtyBuffers = this.buffers().filter((b) => b.dirty);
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
    if (!id) {
      return '';
    }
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
  }

  async selectBuffer(bufferId: string): Promise<void> {
    this.activeBufferId.set(bufferId);
    this.primaryFirstLine.set(1);
    const frame = await this.backend.getViewportFrame(
      bufferId,
      1,
      this.visibleRows(),
      0,
      this.visibleCols(),
    );
    this.primaryFrame.set(frame);
    this.activeBufferChange.emit(this.activeBuffer());
    if (this.findOpen() && this.searchQuery()) {
      await this.runSearch();
    }
  }

  async closeTab(bufferId: string): Promise<void> {
    await this.backend.closeBuffer(bufferId);
    const remaining = await this.backend.listBuffers();
    this.buffers.set(remaining);
    if (this.activeBufferId() === bufferId) {
      const next = remaining[0] ?? null;
      this.activeBufferId.set(next?.id ?? null);
      if (next) {
        await this.selectBuffer(next.id);
      } else {
        this.primaryFrame.set(null);
        this.activeBufferChange.emit(null);
      }
    }
    if (this.secondaryBufferId() === bufferId) {
      this.secondaryBufferId.set(remaining[1]?.id ?? remaining[0]?.id ?? null);
      await this.refreshSecondaryFrame();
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
    }
  }

  async saveActiveBuffer(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const saved = await this.backend.saveBuffer(id);
    await this.refreshBufferList();
    await this.refreshPrimaryFrame();
    this.bufferSaved.emit(saved);
  }

  async executeOperation(op: EditOperation): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const frame = await this.backend.runOperation(id, op);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  async cycleLineEnding(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.lineEnding ?? 'lf';
    if (!id) {
      return;
    }
    const next: LineEnding = cur === 'lf' ? 'crlf' : cur === 'crlf' ? 'cr' : 'lf';
    const frame = await this.backend.setLineEnding(id, next);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  async toggleIndentStyle(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    if (!id) {
      return;
    }
    const next = cur.useTabs
      ? { useTabs: false, size: cur.size === 2 ? 4 : 2 }
      : { useTabs: true, size: cur.size };
    const frame = await this.backend.setIndentStyle(id, next);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  openFind(withReplace: boolean): void {
    this.findOpen.set(true);
    if (withReplace) {
      this.replaceOpen.set(true);
    }
    queueMicrotask(() => this.findInput()?.nativeElement.focus());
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

  onSearchQueryInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.searchQuery.set(target.value);
    void this.runSearch();
  }

  onReplaceInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.replaceText.set(target.value);
  }

  toggleSearchOption(key: keyof SearchOptions): void {
    this.searchOptions.update((prev) => ({ ...prev, [key]: !prev[key] }));
    void this.runSearch();
  }

  async navigateMatch(delta: number): Promise<void> {
    const matches = this.searchMatches();
    const id = this.activeBufferId();
    if (!id || matches.length === 0) {
      return;
    }
    const nextIdx = (this.activeMatchIndex() + delta + matches.length) % matches.length;
    this.activeMatchIndex.set(nextIdx);
    const target = matches[nextIdx];
    if (!target) {
      return;
    }
    const frame = await this.backend.setSelection(id, target.start, target.end);
    this.primaryFrame.set(frame);
  }

  async replaceAllMatches(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id || !query) {
      return;
    }
    const res = await this.backend.replaceAll(id, query, this.replaceText(), this.searchOptions());
    this.primaryFrame.set(res.frame);
    await this.refreshBufferList();
    await this.runSearch();
  }

  focusImeInput(): void {
    this.imeInput()?.nativeElement.focus();
  }

  onCompositionEnd(event: CompositionEvent): void {
    this.isComposing.set(false);
    const text = event.data ?? '';
    const el = this.imeInput()?.nativeElement;
    if (el) {
      el.value = '';
    }
    if (text) {
      void this.commitTextInput(text);
    }
  }

  onImeInput(event: Event): void {
    if (this.isComposing()) {
      return;
    }
    const el = event.target as HTMLTextAreaElement;
    const value = el.value;
    el.value = '';
    if (value) {
      void this.commitTextInput(value);
    }
  }

  onViewportWheel(event: WheelEvent, pane: 'primary' | 'secondary'): void {
    if (event.metaKey || event.ctrlKey) {
      event.preventDefault();
      const delta = event.deltaY < 0 ? 1 : -1;
      const nextSize = Math.max(9, Math.min(28, this.fontSize() + delta));
      this.fontSize.set(nextSize);
      return;
    }

    const lineStep = event.deltaY > 0 ? 3 : event.deltaY < 0 ? -3 : 0;
    if (lineStep === 0) {
      return;
    }
    const frame = pane === 'primary' ? this.primaryFrame() : this.secondaryFrame();
    if (!frame) {
      return;
    }
    const maxFirst = Math.max(1, frame.totalLines - this.visibleRows() + 1);
    const cur = pane === 'primary' ? this.primaryFirstLine() : this.secondaryFirstLine();
    const nextFirst = Math.max(1, Math.min(maxFirst, cur + lineStep));
    if (nextFirst === cur) {
      return;
    }
    if (pane === 'primary') {
      this.primaryFirstLine.set(nextFirst);
      void this.refreshPrimaryFrame();
    } else {
      this.secondaryFirstLine.set(nextFirst);
      void this.refreshSecondaryFrame();
    }
  }

  onLineClick(event: MouseEvent, line: RenderedLine): void {
    event.stopPropagation();
    this.focusImeInput();
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const pos: EditorPosition = { line: line.lineNumber, column: line.rawLength + 1 };
    const call = event.altKey ? this.backend.addCaret(id, pos) : this.backend.setCaret(id, pos);
    void call.then((frame) => this.primaryFrame.set(frame));
  }

  onLineDoubleClick(event: MouseEvent, line: RenderedLine): void {
    event.stopPropagation();
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const pos: EditorPosition = {
      line: line.lineNumber,
      column: Math.max(1, Math.floor(line.rawLength / 2)),
    };
    void this.backend
      .setCaret(id, pos)
      .then(() => this.backend.runOperation(id, 'expandWordSelection'))
      .then((frame) => this.primaryFrame.set(frame));
  }

  onRunScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.runScript.emit(scriptName);
  }

  onEditorKeydown(event: KeyboardEvent): void {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || this.isComposing()) {
      return;
    }

    const mod = event.metaKey || event.ctrlKey;
    const key = event.key;

    if (mod && key.toLowerCase() === 'f') {
      event.preventDefault();
      this.openFind(false);
      return;
    }
    if (mod && (key.toLowerCase() === 'r' || key.toLowerCase() === 'h')) {
      event.preventDefault();
      this.openFind(true);
      return;
    }
    if (mod && key.toLowerCase() === 's') {
      event.preventDefault();
      void this.saveActiveBuffer();
      return;
    }
    if (mod && key.toLowerCase() === 'z') {
      event.preventDefault();
      const op = event.shiftKey ? this.backend.redo(id) : this.backend.undo(id);
      void op.then((f) => {
        this.primaryFrame.set(f);
        return this.refreshBufferList();
      });
      return;
    }
    if (mod && key.toLowerCase() === 'y') {
      event.preventDefault();
      void this.backend.redo(id).then((f) => {
        this.primaryFrame.set(f);
        return this.refreshBufferList();
      });
      return;
    }
    if (mod && key.toLowerCase() === 'd') {
      event.preventDefault();
      void this.executeOperation('duplicateLine');
      return;
    }
    if (mod && key === '/') {
      event.preventDefault();
      void this.executeOperation('toggleLineComment');
      return;
    }

    if (key === 'Escape') {
      event.preventDefault();
      if (this.findOpen()) {
        void this.closeFind();
      } else {
        void this.backend.clearSecondaryCarets(id).then((f) => this.primaryFrame.set(f));
      }
      return;
    }
    if (key === 'Enter') {
      event.preventDefault();
      void this.backend.insertNewline(id).then((f) => {
        this.primaryFrame.set(f);
        return this.refreshBufferList();
      });
      return;
    }
    if (key === 'Backspace') {
      event.preventDefault();
      void this.backend.deleteBackward(id).then((f) => {
        this.primaryFrame.set(f);
        return this.refreshBufferList();
      });
      return;
    }
    if (key === 'Delete') {
      event.preventDefault();
      void this.backend.deleteForward(id).then((f) => {
        this.primaryFrame.set(f);
        return this.refreshBufferList();
      });
      return;
    }
    if (key === 'Tab') {
      event.preventDefault();
      void this.executeOperation(event.shiftKey ? 'unindentLines' : 'indentLines');
      return;
    }

    if (
      key === 'ArrowUp' ||
      key === 'ArrowDown' ||
      key === 'ArrowLeft' ||
      key === 'ArrowRight' ||
      key === 'Home' ||
      key === 'End'
    ) {
      event.preventDefault();
      const head = frame.caret;
      let nextPos: EditorPosition = { ...head };
      if (key === 'ArrowUp') {
        nextPos = { line: Math.max(1, head.line - 1), column: head.column };
      } else if (key === 'ArrowDown') {
        nextPos = { line: Math.min(frame.totalLines, head.line + 1), column: head.column };
      } else if (key === 'ArrowLeft') {
        nextPos = { line: head.line, column: Math.max(1, head.column - 1) };
      } else if (key === 'ArrowRight') {
        nextPos = { line: head.line, column: head.column + 1 };
      } else if (key === 'Home') {
        nextPos = { line: head.line, column: 1 };
      } else if (key === 'End') {
        const curRow = frame.lines.find((l) => l.lineNumber === head.line);
        nextPos = { line: head.line, column: (curRow?.text.length ?? 0) + frame.firstCol + 1 };
      }
      const primaryCaret = frame.carets[0];
      const navOp =
        event.shiftKey && primaryCaret
          ? this.backend.setSelection(id, primaryCaret.anchor, nextPos)
          : this.backend.setCaret(id, nextPos);
      void navOp.then((f) => this.primaryFrame.set(f));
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
    if (first) {
      await this.selectBuffer(first.id);
    }
  }

  private async commitTextInput(text: string): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const frame = await this.backend.insertText(id, text);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  private async runSearch(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id) {
      return;
    }
    if (!query) {
      this.searchMatches.set([]);
      const frame = await this.backend.setDecorations(id, 'search', []);
      this.primaryFrame.set(frame);
      return;
    }
    try {
      const matches = await this.backend.search(id, query, this.searchOptions());
      this.searchMatches.set(matches);
      this.activeMatchIndex.set(0);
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

  private async refreshPrimaryFrame(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) {
      return;
    }
    const frame = await this.backend.getViewportFrame(
      id,
      this.primaryFirstLine(),
      this.visibleRows(),
      0,
      this.visibleCols(),
    );
    this.primaryFrame.set(frame);
  }

  private async refreshSecondaryFrame(): Promise<void> {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    if (!id || !this.splitEnabled()) {
      return;
    }
    const frame = await this.backend.getViewportFrame(
      id,
      this.secondaryFirstLine(),
      this.visibleRows(),
      0,
      this.visibleCols(),
    );
    this.secondaryFrame.set(frame);
  }
}
