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
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconTone,
  ICON_REGISTRY,
  SvgPrimitive,
  resolveFileIcon,
} from '@dev-commander/ui-kit';
import {
  AreaIdent,
  AreaModelIf,
  CellRendererIf,
  ColumnDef,
  GeMouseEvent,
  RendererCleanupFnType,
  TableApi,
  TableFactory,
  TableModelIf,
  px120,
  px160,
  px80,
} from '@guiexpert/table';
import {
  ConflictResolution,
  DEFAULT_DIFF_OPTIONS,
  DIFF_BACKEND_API,
  DiffAlgorithm,
  DiffHunk,
  DiffLine,
  DiffLineKind,
  DiffOptions,
  DirDiffEntry,
  DirDiffFilter,
  FileComparePair,
  MergeChunk,
  FullDiffResult,
  MergeResult,
  SideBySideRow,
  WhitespaceMode,
} from './diff-backend.api';
import {
  DiffSyntaxToken,
  patchMergeOutputForChunk,
  tokenizeDiffSyntaxLine,
} from './diff-syntax.helper';

export interface FileCompareSaveEvent {
  readonly side: 'left' | 'right' | 'merged';
  readonly path: string;
  readonly content: string;
}

export interface DiffInlineReviewComment {
  readonly id: string;
  readonly filePath: string;
  readonly line: number;
  readonly severity: 'critical' | 'high' | 'medium' | 'low';
  readonly category: string;
  readonly title: string;
  readonly message: string;
  readonly suggestedFix?: string | null;
}

interface CompareUndoSnapshot {
  readonly leftContent: string;
  readonly rightContent: string;
  readonly leftPath: string;
  readonly rightPath: string;
  readonly leftDirty: boolean;
  readonly rightDirty: boolean;
  readonly mergeResult: MergeResult;
  readonly mergeOutputText: string;
  readonly conflictSideState: Readonly<
    Record<number, { readonly left: boolean; readonly right: boolean }>
  >;
  readonly manualMergeEdited: boolean;
}

type DisplaySideBySideItem =
  | { readonly kind: 'row'; readonly rawIndex: number; readonly row: SideBySideRow }
  | { readonly kind: 'skip'; readonly rawStartIndex: number; readonly skippedCount: number };

type DisplayUnifiedItem =
  | { readonly kind: 'line'; readonly rawIndex: number; readonly line: DiffLine }
  | { readonly kind: 'skip'; readonly rawStartIndex: number; readonly skippedCount: number };

interface IndexedSideBySideRow {
  readonly index: number;
  readonly skipCount: number | null;
  readonly rawStartIndex: number;
  readonly row: SideBySideRow | null;
  readonly leftSyntax: readonly DiffSyntaxToken[];
  readonly rightSyntax: readonly DiffSyntaxToken[];
}

interface IndexedUnifiedLine {
  readonly index: number;
  readonly skipCount: number | null;
  readonly rawStartIndex: number;
  readonly line: DiffLine | null;
  readonly syntax: readonly DiffSyntaxToken[];
}

const COLLAPSE_CONTEXT_LINES = 3;
const COLLAPSE_MIN_GAP = 7;

function formatBinaryHexPreview(text: string, maxBytes = 128): string {
  const bytes = new TextEncoder().encode(text.slice(0, maxBytes));
  const lines: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += 16) {
    const slice = bytes.subarray(offset, Math.min(offset + 16, bytes.length));
    const addr = offset.toString(16).padStart(8, '0');
    const hex = Array.from(slice, (b) => b.toString(16).padStart(2, '0')).join(' ');
    const ascii = Array.from(slice, (b) =>
      b >= 32 && b < 127 ? String.fromCharCode(b) : '.',
    ).join('');
    lines.push(`${addr}  ${hex.padEnd(47, ' ')}  |${ascii}|`);
  }
  return lines.join('\n') || '(empty)';
}

export type CompareViewMode = 'sideBySide' | 'unified' | 'merge' | 'folder';

interface InlineEditState {
  readonly side: 'left' | 'right';
  readonly lineNumber: number;
  readonly draft: string;
}

interface HunkConnectorGeometry {
  readonly hunk: DiffHunk;
  readonly pathData: string;
  readonly buttonTopPx: number;
  readonly startRowIndex: number;
  readonly kind: DiffLineKind;
}

interface FolderGridRow {
  readonly relPath: string;
  readonly statusLabel: string;
  readonly leftSizeLabel: string;
  readonly rightSizeLabel: string;
  readonly hashStatus: string;
  readonly entry: DirDiffEntry;
}

const ROW_HEIGHT_PX = 22;
const GUTTER_WIDTH_PX = 56;
const SVG_NS = 'http://www.w3.org/2000/svg';

function iconToneToCssVar(tone: DcIconTone): string {
  switch (tone) {
    case 'muted':
      return 'var(--dc-text-muted)';
    case 'accent':
      return 'var(--dc-accent)';
    case 'success':
      return 'var(--dc-success)';
    case 'warning':
      return 'var(--dc-warning)';
    case 'danger':
      return 'var(--dc-danger)';
    case 'type':
      return 'var(--syn-type)';
    case 'property':
      return 'var(--syn-property)';
    case 'function':
      return 'var(--syn-function)';
    case 'keyword':
      return 'var(--syn-keyword)';
    case 'default':
      return 'currentColor';
  }
}

function createRegistrySvg(
  primitives: readonly SvgPrimitive[],
  color: string,
  size = 14,
): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  svg.style.display = 'block';
  svg.style.flexShrink = '0';
  svg.style.color = color;
  svg.style.strokeWidth = 'var(--dc-icon-stroke-width, 1.45)';

  for (const prim of primitives) {
    if (prim.kind === 'path') {
      const el = document.createElementNS(SVG_NS, 'path');
      el.setAttribute('d', prim.d);
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      if (prim.opacity !== undefined) {
        el.setAttribute('opacity', String(prim.opacity));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'circle') {
      const el = document.createElementNS(SVG_NS, 'circle');
      el.setAttribute('cx', String(prim.cx));
      el.setAttribute('cy', String(prim.cy));
      el.setAttribute('r', String(prim.r));
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'rect') {
      const el = document.createElementNS(SVG_NS, 'rect');
      el.setAttribute('x', String(prim.x));
      el.setAttribute('y', String(prim.y));
      el.setAttribute('width', String(prim.width));
      el.setAttribute('height', String(prim.height));
      if (prim.rx !== undefined) {
        el.setAttribute('rx', String(prim.rx));
      }
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'line') {
      const el = document.createElementNS(SVG_NS, 'line');
      el.setAttribute('x1', String(prim.x1));
      el.setAttribute('y1', String(prim.y1));
      el.setAttribute('x2', String(prim.x2));
      el.setAttribute('y2', String(prim.y2));
      el.setAttribute('stroke', 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'polyline') {
      const el = document.createElementNS(SVG_NS, 'polyline');
      el.setAttribute('points', prim.points);
      el.setAttribute('fill', 'none');
      el.setAttribute('stroke', 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'polygon') {
      const el = document.createElementNS(SVG_NS, 'polygon');
      el.setAttribute('points', prim.points);
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    }
  }
  return svg;
}

function isFolderGridRow(value: unknown): value is FolderGridRow {
  return (
    typeof value === 'object' &&
    value !== null &&
    'entry' in value &&
    typeof (value as { entry?: unknown }).entry === 'object'
  );
}

/**
 * GuiExpert Table body cell renderer pairing crisp registry file/folder SVG icons with entry paths.
 */
class FolderPathCellRenderer implements CellRendererIf {
  render(
    cellDiv: HTMLDivElement,
    rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    areaModel: AreaModelIf,
    cellValue: unknown,
  ): RendererCleanupFnType | undefined {
    const rawRow: unknown = areaModel.getRowByIndex(rowIndex);
    const wrap = document.createElement('div');
    wrap.style.display = 'flex';
    wrap.style.alignItems = 'center';
    wrap.style.gap = '6px';
    wrap.style.height = '100%';
    wrap.style.overflow = 'hidden';
    wrap.style.whiteSpace = 'nowrap';

    const path = isFolderGridRow(rawRow)
      ? rawRow.entry.relPath
      : typeof cellValue === 'string'
        ? cellValue
        : String(cellValue ?? '');
    const isDir = isFolderGridRow(rawRow) ? rawRow.entry.isDir : false;
    const resolved = resolveFileIcon(path, isDir);
    const def = ICON_REGISTRY[resolved.icon] ?? ICON_REGISTRY.file;
    wrap.appendChild(createRegistrySvg(def.primitives, iconToneToCssVar(resolved.tone), 14));

    const label = document.createElement('span');
    label.textContent = path;
    label.style.overflow = 'hidden';
    label.style.textOverflow = 'ellipsis';
    label.style.color = 'var(--dc-text)';
    wrap.appendChild(label);

    cellDiv.replaceChildren(wrap);
    return undefined;
  }
}

const DEFAULT_LEFT_SAMPLE = [
  'export interface DiffConfig {',
  '  algorithm: "myers" | "patience";',
  '  ignoreWhitespace: boolean;',
  '  contextLines: number;',
  '}',
  '',
  'export function createDefaultConfig(): DiffConfig {',
  '  return {',
  '    algorithm: "myers",',
  '    ignoreWhitespace: false,',
  '    contextLines: 3,',
  '  };',
  '}',
  '',
].join('\n');

const DEFAULT_RIGHT_SAMPLE = [
  'export interface DiffConfig {',
  '  algorithm: "myers" | "patience" | "histogram";',
  '  ignoreWhitespace: boolean;',
  '  ignoreCase: boolean;',
  '  contextLines: number;',
  '}',
  '',
  'export function createDefaultConfig(): DiffConfig {',
  '  return {',
  '    algorithm: "histogram",',
  '    ignoreWhitespace: true,',
  '    ignoreCase: false,',
  '    contextLines: 4,',
  '  };',
  '}',
  '',
].join('\n');

const DEFAULT_BASE_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "myers";',
  'export const MAX_LINES = 50000;',
  'export const ENABLE_MERGE = false;',
  '',
].join('\n');

const DEFAULT_MERGE_LEFT_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "patience";',
  'export const MAX_LINES = 100000;',
  'export const ENABLE_MERGE = false;',
  '',
].join('\n');

const DEFAULT_MERGE_RIGHT_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "histogram";',
  'export const MAX_LINES = 50000;',
  'export const ENABLE_MERGE = true;',
  '',
].join('\n');

function formatSize(size: number | null, isDir: boolean): string {
  if (isDir) {
    return '<DIR>';
  }
  if (size === null) {
    return '-';
  }
  if (size < 1024) {
    return `${size} B`;
  }
  return `${(size / 1024).toFixed(1)} KiB`;
}

function formatStatusLabel(status: DirDiffEntry['status']): string {
  switch (status) {
    case 'identical':
      return 'Identical';
    case 'modified':
      return 'Modified';
    case 'leftOnly':
      return 'Left Only';
    case 'rightOnly':
      return 'Right Only';
  }
}

@Component({
  selector: 'dc-file-compare',
  imports: [DataGridComponent, DcFileIconComponent, DcIconComponent],
  host: {
    '(keydown)': 'onHostKeydown($event)',
  },
  template: `
    <section class="dc-fc-root" aria-label="File Compare and Merge">
      <!-- Primary Toolbar -->
      <header class="dc-fc-toolbar" [class.embedded]="embedded()">
        @if (!embedded()) {
          <div class="dc-fc-tabs" role="tablist" aria-label="Compare mode">
            <button
              type="button"
              role="tab"
              class="dc-fc-tab"
              [class.active]="mode() === 'sideBySide'"
              [attr.aria-selected]="mode() === 'sideBySide'"
              (click)="setMode('sideBySide')"
            >
              <dc-icon name="split-horizontal" [size]="14" />
              <span>Side-by-Side</span>
            </button>
            <button
              type="button"
              role="tab"
              class="dc-fc-tab"
              [class.active]="mode() === 'unified'"
              [attr.aria-selected]="mode() === 'unified'"
              (click)="setMode('unified')"
            >
              <dc-icon name="list-tree" [size]="14" />
              <span>Unified</span>
            </button>
            <button
              type="button"
              role="tab"
              class="dc-fc-tab"
              [class.active]="mode() === 'merge'"
              [attr.aria-selected]="mode() === 'merge'"
              (click)="setMode('merge')"
            >
              <dc-icon name="git-merge" [size]="14" />
              <span>3-Way</span>
            </button>
            <button
              type="button"
              role="tab"
              class="dc-fc-tab"
              [class.active]="mode() === 'folder'"
              [attr.aria-selected]="mode() === 'folder'"
              (click)="setMode('folder')"
            >
              <dc-icon name="folder" [size]="14" />
              <span>Folder</span>
            </button>
          </div>
        }

        @if (mode() === 'sideBySide' || mode() === 'unified') {
          <div class="dc-fc-controls" [class.embedded-controls]="embedded()">
            <div class="dc-fc-nav" role="group" aria-label="Difference navigation">
              <button
                type="button"
                class="dc-fc-btn"
                [disabled]="hunkCount() === 0"
                title="Previous Difference (Shift+F7 / Shift+Alt+F5)"
                aria-label="Previous Difference"
                (click)="prevDifference()"
              >
                <dc-icon name="arrow-up" [size]="13" />
              </button>
              <span class="dc-fc-counter" aria-live="polite">
                {{ hunkCount() === 0 ? '0/0' : activeHunkIndex() + 1 + '/' + hunkCount() }}
              </span>
              <button
                type="button"
                class="dc-fc-btn"
                [disabled]="hunkCount() === 0"
                title="Next Difference (F7 / Alt+F5)"
                aria-label="Next Difference"
                (click)="nextDifference()"
              >
                <dc-icon name="arrow-down" [size]="13" />
              </button>
              <button
                type="button"
                class="dc-fc-btn"
                data-testid="fc-read-change-btn"
                [disabled]="hunkCount() === 0"
                title="Read Current Change Aloud (Accessible Diff Navigator)"
                aria-label="Read current diff change"
                (click)="announceCurrentDifference()"
              >
                <span>Read Change</span>
              </button>
            </div>
            <div
              id="dc-fc-a11y-live"
              class="dc-fc-sr-only"
              role="status"
              aria-live="polite"
              aria-atomic="true"
            >
              {{ accessibleDiffAnnouncement() }}
            </div>

            <button
              type="button"
              class="dc-fc-btn"
              [class.active]="collapseUnchanged()"
              [attr.aria-pressed]="collapseUnchanged()"
              title="Collapse unchanged fragments"
              aria-label="Collapse unchanged fragments"
              (click)="toggleCollapseUnchanged()"
            >
              <dc-icon [name]="collapseUnchanged() ? 'expand-all' : 'collapse-all'" [size]="13" />
              <span>{{ collapseUnchanged() ? 'Whole File' : 'Collapse Equal' }}</span>
            </button>

            @if (!embedded()) {
              <label class="dc-fc-field">
                <span class="dc-fc-sr">Algorithm</span>
                <select
                  class="dc-fc-select"
                  aria-label="Diff algorithm"
                  [value]="options().algorithm"
                  (change)="onAlgorithmChange($event)"
                >
                  <option value="histogram">Histogram</option>
                  <option value="patience">Patience</option>
                  <option value="myers">Myers</option>
                </select>
              </label>
            }

            <label class="dc-fc-field">
              <span class="dc-fc-sr">Whitespace</span>
              <select
                class="dc-fc-select"
                aria-label="Whitespace handling"
                [value]="options().whitespace"
                (change)="onWhitespaceChange($event)"
              >
                <option value="exact">WS: Exact</option>
                <option value="ignoreTrim">WS: Trim</option>
                <option value="ignoreAll">WS: Ignore</option>
              </select>
            </label>

            <label class="dc-fc-check" title="Ignore Case">
              <input
                type="checkbox"
                [checked]="options().ignoreCase"
                (change)="toggleOption('ignoreCase')"
              />
              <span>Case</span>
            </label>

            @if (!embedded()) {
              <label class="dc-fc-check" title="Ignore EOL">
                <input
                  type="checkbox"
                  [checked]="options().ignoreEol"
                  (change)="toggleOption('ignoreEol')"
                />
                <span>EOL</span>
              </label>
            }

            @if (!embedded() && mode() === 'sideBySide' && (!leftReadOnly() || !rightReadOnly())) {
              <button
                type="button"
                class="dc-fc-btn"
                [class.active]="rawEditMode()"
                (click)="toggleRawEditMode()"
              >
                <dc-icon [name]="rawEditMode() ? 'git-diff' : 'edit'" [size]="13" />
                <span>{{ rawEditMode() ? 'Diff View' : 'Edit Raw' }}</span>
              </button>
            }

            @if (!leftReadOnly() || !rightReadOnly()) {
              <button
                type="button"
                class="dc-fc-btn"
                aria-label="Undo last compare change"
                title="Undo (Cmd/Ctrl+Z)"
                [disabled]="undoStack().length === 0"
                (click)="undoChange()"
              >
                <dc-icon name="undo" [size]="13" />
                @if (!embedded()) {
                  <span>Undo</span>
                }
              </button>

              <button
                type="button"
                class="dc-fc-btn"
                aria-label="Redo compare change"
                title="Redo (Cmd/Ctrl+Shift+Z)"
                [disabled]="redoStack().length === 0"
                (click)="redoChange()"
              >
                <dc-icon name="redo" [size]="13" />
                @if (!embedded()) {
                  <span>Redo</span>
                }
              </button>
            }

            @if (!embedded()) {
              <button
                type="button"
                class="dc-fc-btn"
                aria-label="Swap left and right sides"
                title="Swap left and right sides"
                (click)="swapSides()"
              >
                <dc-icon name="arrow-swap" [size]="13" />
                <span>Swap</span>
              </button>
            }

            @if (embedded()) {
              <span class="dc-fc-diff-summary" aria-live="polite">
                {{ differenceCountLabel() }}
              </span>
              <div class="dc-fc-view-switch" role="tablist" aria-label="Diff viewer layout">
                <button
                  type="button"
                  role="tab"
                  class="dc-fc-view-btn"
                  [class.active]="mode() === 'sideBySide'"
                  [attr.aria-selected]="mode() === 'sideBySide'"
                  title="Side-by-Side Viewer"
                  aria-label="Side-by-Side Viewer"
                  (click)="setMode('sideBySide')"
                >
                  <dc-icon name="split-horizontal" [size]="13" />
                </button>
                <button
                  type="button"
                  role="tab"
                  class="dc-fc-view-btn"
                  [class.active]="mode() === 'unified'"
                  [attr.aria-selected]="mode() === 'unified'"
                  title="Unified Viewer"
                  aria-label="Unified Viewer"
                  (click)="setMode('unified')"
                >
                  <dc-icon name="list-tree" [size]="13" />
                </button>
              </div>
            }

            @if (openedPairLabels()) {
              <button
                type="button"
                class="dc-fc-btn"
                aria-label="Close opened file comparison and return to Folder Compare"
                title="Close and return to Folder Compare"
                (click)="closeOpenedFolderPair()"
              >
                <dc-icon name="close" [size]="13" />
                <span>Folder</span>
              </button>
            }
          </div>
        }
      </header>

      <!-- Stats & Status Sub-Bar for 2-Way Diff -->
      @if (!embedded() && (mode() === 'sideBySide' || mode() === 'unified')) {
        <div class="dc-fc-stats" aria-live="polite">
          <span class="dc-fc-badge added">+{{ diffResult().added }} added</span>
          <span class="dc-fc-badge removed">-{{ diffResult().removed }} removed</span>
          <span class="dc-fc-badge modified">~{{ diffResult().modified }} modified</span>
          <span class="dc-fc-badge neutral">{{ diffResult().unchanged }} equal</span>
          @if (statusBanner()) {
            <span class="dc-fc-badge modified">{{ statusBanner() }}</span>
          }
          <span class="dc-fc-hint">
            Click any line in Side-by-Side to edit inline; F7 / Shift+F7 jumps differences.
          </span>
        </div>
      }

      @if ((mode() === 'sideBySide' || mode() === 'unified') && isBinaryDiff()) {
        <div class="dc-fc-binary-view" role="status" aria-live="polite">
          <div class="dc-fc-binary-head">
            <dc-icon name="file" [size]="14" tone="warning" />
            <span>{{ binarySummaryLabel() }}</span>
          </div>
          <div class="dc-fc-binary-grid">
            <div class="dc-fc-binary-pane">
              <div class="dc-fc-pane-header">
                <span class="dc-fc-pane-title">{{ activeLeftLabel() }}</span>
              </div>
              <pre class="dc-fc-hex">{{ leftHexPreview() }}</pre>
            </div>
            <div class="dc-fc-binary-pane">
              <div class="dc-fc-pane-header">
                <span class="dc-fc-pane-title">{{ activeRightLabel() }}</span>
              </div>
              <pre class="dc-fc-hex">{{ rightHexPreview() }}</pre>
            </div>
          </div>
        </div>
      }

      <!-- SIDE-BY-SIDE VIEW -->
      @if (mode() === 'sideBySide' && !isBinaryDiff()) {
        @if (rawEditMode()) {
          <div class="dc-fc-raw-split">
            <div class="dc-fc-raw-pane">
              <div class="dc-fc-pane-header">
                <dc-file-icon [path]="activeLeftLabel()" [size]="14" />
                <span class="dc-fc-pane-title">{{ activeLeftLabel() }}</span>
              </div>
              <textarea
                class="dc-fc-textarea"
                aria-label="Left file content"
                [readOnly]="leftReadOnly()"
                [value]="leftContent()"
                (input)="onRawContentChange('left', $event)"
              ></textarea>
            </div>
            <div class="dc-fc-raw-pane">
              <div class="dc-fc-pane-header">
                <dc-file-icon [path]="activeRightLabel()" [size]="14" />
                <span class="dc-fc-pane-title">{{ activeRightLabel() }}</span>
              </div>
              <textarea
                class="dc-fc-textarea"
                aria-label="Right file content"
                [readOnly]="rightReadOnly()"
                [value]="rightContent()"
                (input)="onRawContentChange('right', $event)"
              ></textarea>
            </div>
          </div>
        } @else {
          <div class="dc-fc-sbs-headers">
            <div class="dc-fc-pane-header">
              @if (leftReadOnly()) {
                <dc-icon name="lock" [size]="12" tone="muted" />
              }
              <dc-file-icon [path]="activeLeftLabel()" [size]="14" />
              @if (embedded()) {
                <span class="dc-fc-pane-title" [title]="activeLeftLabel()">{{
                  activeLeftLabel()
                }}</span>
              } @else {
                <input
                  type="text"
                  class="dc-fc-path-input"
                  aria-label="Left file path"
                  [placeholder]="activeLeftLabel()"
                  [value]="leftPath()"
                  (input)="onSidePathInput('left', $event)"
                  (keydown.enter)="loadSideFromDisk('left')"
                />
                <button
                  type="button"
                  class="dc-fc-mini-btn"
                  title="Load left file from disk"
                  [disabled]="!leftPath().trim()"
                  (click)="loadSideFromDisk('left')"
                >
                  Open
                </button>
                <button
                  type="button"
                  class="dc-fc-mini-btn"
                  title="Save left file to disk"
                  [disabled]="!effectivePathForSide('left')"
                  (click)="saveSideToDisk('left')"
                >
                  Save{{ leftDirty() ? '*' : '' }}
                </button>
              }
            </div>
            <div class="dc-fc-gutter-header" aria-hidden="true">
              {{ embedded() ? '' : 'Hunks' }}
            </div>
            <div class="dc-fc-pane-header">
              @if (rightReadOnly()) {
                <dc-icon name="lock" [size]="12" tone="muted" />
              }
              <dc-file-icon [path]="activeRightLabel()" [size]="14" />
              @if (embedded()) {
                <span class="dc-fc-pane-title" [title]="activeRightLabel()">{{
                  activeRightLabel()
                }}</span>
                @if (showApplyButton() && rightDirty() && !rightReadOnly()) {
                  <button
                    type="button"
                    class="dc-fc-mini-btn dc-fc-apply-btn"
                    title="Apply modified right content to file"
                    (click)="emitRightApply()"
                  >
                    <dc-icon name="check" [size]="11" />
                    <span>Apply Changes</span>
                  </button>
                }
              } @else {
                <input
                  type="text"
                  class="dc-fc-path-input"
                  aria-label="Right file path"
                  [placeholder]="activeRightLabel()"
                  [value]="rightPath()"
                  (input)="onSidePathInput('right', $event)"
                  (keydown.enter)="loadSideFromDisk('right')"
                />
                <button
                  type="button"
                  class="dc-fc-mini-btn"
                  title="Load right file from disk"
                  [disabled]="!rightPath().trim()"
                  (click)="loadSideFromDisk('right')"
                >
                  Open
                </button>
                <button
                  type="button"
                  class="dc-fc-mini-btn"
                  title="Save right file to disk"
                  [disabled]="!effectivePathForSide('right')"
                  (click)="saveSideToDisk('right')"
                >
                  Save{{ rightDirty() ? '*' : '' }}
                </button>
              }
            </div>
          </div>

          <div class="dc-fc-sbs-body">
            <!-- Left Pane (Virtualized Viewport Windowing for 50k+ Lines) -->
            <div
              #leftPane
              class="dc-fc-pane"
              aria-label="Left diff pane"
              (scroll)="onPaneScroll('left', $event)"
            >
              <div
                class="dc-fc-rows"
                [style.height.px]="totalContentHeightPx()"
                [style.min-width.ch]="maxSideLineWidthCh()"
              >
                <div
                  class="dc-fc-vslice"
                  [style.transform]="'translateY(' + virtualOffsetTopPx() + 'px)'"
                >
                  @for (item of visibleSideBySideRows(); track item.index) {
                    @if (item.skipCount !== null) {
                      <div class="dc-fc-row dc-fc-skip-row" [style.height.px]="rowHeightPx">
                        <span class="dc-fc-lnum">...</span>
                        <button
                          type="button"
                          class="dc-fc-skip-btn"
                          (click)="expandSkippedGap(item.rawStartIndex)"
                        >
                          ... {{ item.skipCount }} equal lines (click to expand) ...
                        </button>
                      </div>
                    } @else if (item.row; as row) {
                      <div
                        class="dc-fc-row"
                        [class.kind-added]="row.kind === 'added'"
                        [class.kind-removed]="row.kind === 'removed'"
                        [class.kind-modified]="row.kind === 'modified'"
                        [class.active-hunk]="row.hunkId !== null && row.hunkId === activeHunkId()"
                        [style.height.px]="rowHeightPx"
                      >
                        <span class="dc-fc-lnum">{{ row.leftLine ?? '' }}</span>
                        <div class="dc-fc-code">
                          @if (row.leftLine !== null) {
                            @if (!leftReadOnly() && isEditing('left', row.leftLine)) {
                              <input
                                #inlineEditInput
                                type="text"
                                class="dc-fc-inline-input"
                                aria-label="Edit left line"
                                [value]="editingCell()?.draft ?? ''"
                                (input)="updateInlineDraft($event)"
                                (keydown.enter)="commitInlineEdit()"
                                (keydown.escape)="cancelInlineEdit()"
                                (blur)="commitInlineEdit()"
                              />
                            } @else if (leftReadOnly()) {
                              <span class="dc-fc-readonly-line">
                                @if (row.leftSegments.length > 0) {
                                  @for (seg of row.leftSegments; track $index) {
                                    <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                      seg.text
                                    }}</span>
                                  }
                                } @else {
                                  @for (tok of item.leftSyntax; track $index) {
                                    <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                  }
                                }
                              </span>
                            } @else {
                              <button
                                type="button"
                                class="dc-fc-line-btn"
                                [attr.aria-label]="'Edit left line ' + row.leftLine"
                                (click)="beginInlineEdit('left', row.leftLine, row.leftText ?? '')"
                              >
                                @if (row.leftSegments.length > 0) {
                                  @for (seg of row.leftSegments; track $index) {
                                    <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                      seg.text
                                    }}</span>
                                  }
                                } @else {
                                  @for (tok of item.leftSyntax; track $index) {
                                    <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                  }
                                }
                              </button>
                            }
                          } @else {
                            <span class="dc-fc-filler" aria-hidden="true"></span>
                          }
                        </div>
                      </div>
                      @if (row.rightLine !== null) {
                        @for (
                          comment of inlineReviewCommentsForLine(row.rightLine);
                          track comment.id
                        ) {
                          <div
                            class="dc-fc-inline-review-comment"
                            data-testid="git-diff-inline-review-comment"
                            [attr.data-line]="comment.line"
                            [attr.data-severity]="comment.severity"
                            role="note"
                          >
                            <div class="dc-fc-irc-head">
                              <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                                comment.severity
                              }}</span>
                              <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                              <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                              <button
                                type="button"
                                class="dc-fc-mini-btn ai"
                                data-testid="git-diff-inline-fix-agent-btn"
                                (click)="fixReviewCommentRequested.emit(comment)"
                              >
                                <dc-icon name="sparkles" [size]="11" tone="accent" />
                                <span>Fix with Agent</span>
                              </button>
                            </div>
                            <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                            @if (comment.suggestedFix) {
                              <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                            }
                          </div>
                        }
                      }
                    }
                  }
                </div>
              </div>
            </div>

            <!-- Center SVG Bezier Connector Gutter & One-Click Hunk Apply (Windowed) -->
            <div #gutterPane class="dc-fc-center-gutter" aria-label="Diff hunk connectors">
              <div class="dc-fc-gutter-canvas" [style.height.px]="totalContentHeightPx()">
                <svg
                  class="dc-fc-bezier-svg"
                  [attr.width]="gutterWidthPx"
                  [attr.height]="totalContentHeightPx()"
                  aria-hidden="true"
                >
                  @for (conn of visibleHunkConnectors(); track conn.hunk.id) {
                    <path
                      [attr.d]="conn.pathData"
                      class="dc-fc-connector"
                      [class.kind-added]="conn.kind === 'added'"
                      [class.kind-removed]="conn.kind === 'removed'"
                      [class.kind-modified]="conn.kind === 'modified'"
                      [class.active]="conn.hunk.id === activeHunkId()"
                    />
                  }
                </svg>

                @if (!leftReadOnly() || !rightReadOnly()) {
                  @for (conn of visibleHunkConnectors(); track conn.hunk.id) {
                    <div
                      class="dc-fc-hunk-actions"
                      [class.single-action]="leftReadOnly() || rightReadOnly()"
                      [style.top.px]="conn.buttonTopPx"
                    >
                      @if (!rightReadOnly()) {
                        <button
                          type="button"
                          class="dc-fc-hunk-btn"
                          [title]="
                            leftReadOnly()
                              ? 'Revert hunk (apply left to right)'
                              : 'Apply left hunk to right'
                          "
                          [attr.aria-label]="'Apply left hunk ' + (conn.hunk.id + 1) + ' to right'"
                          (click)="applyHunkToRight(conn.hunk)"
                        >
                          <dc-icon name="arrow-right" [size]="11" />
                        </button>
                      }
                      @if (!leftReadOnly()) {
                        <button
                          type="button"
                          class="dc-fc-hunk-btn"
                          title="Apply right hunk to left"
                          [attr.aria-label]="'Apply right hunk ' + (conn.hunk.id + 1) + ' to left'"
                          (click)="applyHunkToLeft(conn.hunk)"
                        >
                          <dc-icon name="arrow-left" [size]="11" />
                        </button>
                      }
                    </div>
                  }
                }
              </div>
            </div>

            <!-- Right Pane (Virtualized Viewport Windowing for 50k+ Lines) -->
            <div
              #rightPane
              class="dc-fc-pane"
              aria-label="Right diff pane"
              (scroll)="onPaneScroll('right', $event)"
            >
              <div
                class="dc-fc-rows"
                [style.height.px]="totalContentHeightPx()"
                [style.min-width.ch]="maxSideLineWidthCh()"
              >
                <div
                  class="dc-fc-vslice"
                  [style.transform]="'translateY(' + virtualOffsetTopPx() + 'px)'"
                >
                  @for (item of visibleSideBySideRows(); track item.index) {
                    @if (item.skipCount !== null) {
                      <div class="dc-fc-row dc-fc-skip-row" [style.height.px]="rowHeightPx">
                        <span class="dc-fc-lnum">...</span>
                        <button
                          type="button"
                          class="dc-fc-skip-btn"
                          (click)="expandSkippedGap(item.rawStartIndex)"
                        >
                          ... {{ item.skipCount }} equal lines (click to expand) ...
                        </button>
                      </div>
                    } @else if (item.row; as row) {
                      <div
                        class="dc-fc-row"
                        [class.kind-added]="row.kind === 'added'"
                        [class.kind-removed]="row.kind === 'removed'"
                        [class.kind-modified]="row.kind === 'modified'"
                        [class.active-hunk]="row.hunkId !== null && row.hunkId === activeHunkId()"
                        [style.height.px]="rowHeightPx"
                      >
                        <span class="dc-fc-lnum">{{ row.rightLine ?? '' }}</span>
                        <div class="dc-fc-code">
                          @if (row.rightLine !== null) {
                            @if (!rightReadOnly() && isEditing('right', row.rightLine)) {
                              <input
                                #inlineEditInput
                                type="text"
                                class="dc-fc-inline-input"
                                aria-label="Edit right line"
                                [value]="editingCell()?.draft ?? ''"
                                (input)="updateInlineDraft($event)"
                                (keydown.enter)="commitInlineEdit()"
                                (keydown.escape)="cancelInlineEdit()"
                                (blur)="commitInlineEdit()"
                              />
                            } @else if (rightReadOnly()) {
                              <span class="dc-fc-readonly-line">
                                @if (row.rightSegments.length > 0) {
                                  @for (seg of row.rightSegments; track $index) {
                                    <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                      seg.text
                                    }}</span>
                                  }
                                } @else {
                                  @for (tok of item.rightSyntax; track $index) {
                                    <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                  }
                                }
                              </span>
                            } @else {
                              <button
                                type="button"
                                class="dc-fc-line-btn"
                                [attr.aria-label]="'Edit right line ' + row.rightLine"
                                (click)="
                                  beginInlineEdit('right', row.rightLine, row.rightText ?? '')
                                "
                              >
                                @if (row.rightSegments.length > 0) {
                                  @for (seg of row.rightSegments; track $index) {
                                    <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                      seg.text
                                    }}</span>
                                  }
                                } @else {
                                  @for (tok of item.rightSyntax; track $index) {
                                    <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                  }
                                }
                              </button>
                            }
                          } @else {
                            <span class="dc-fc-filler" aria-hidden="true"></span>
                          }
                        </div>
                      </div>
                      @if (row.rightLine !== null) {
                        @for (
                          comment of inlineReviewCommentsForLine(row.rightLine);
                          track comment.id
                        ) {
                          <div
                            class="dc-fc-inline-review-comment"
                            data-testid="git-diff-inline-review-comment"
                            [attr.data-line]="comment.line"
                            [attr.data-severity]="comment.severity"
                            role="note"
                          >
                            <div class="dc-fc-irc-head">
                              <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                                comment.severity
                              }}</span>
                              <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                              <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                              <button
                                type="button"
                                class="dc-fc-mini-btn ai"
                                data-testid="git-diff-inline-fix-agent-btn"
                                (click)="fixReviewCommentRequested.emit(comment)"
                              >
                                <dc-icon name="sparkles" [size]="11" tone="accent" />
                                <span>Fix with Agent</span>
                              </button>
                            </div>
                            <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                            @if (comment.suggestedFix) {
                              <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                            }
                          </div>
                        }
                      }
                    }
                  }
                </div>
              </div>
            </div>
          </div>
        }
      }

      <!-- UNIFIED DIFF VIEW (Virtualized) -->
      @if (mode() === 'unified' && !isBinaryDiff()) {
        @if (embedded()) {
          <div class="dc-fc-unified-revs">
            <div class="dc-fc-rev-line">
              <dc-icon name="lock" [size]="11" tone="muted" />
              <span class="dc-fc-rev-label">{{ activeLeftLabel() }}</span>
            </div>
            <div class="dc-fc-rev-line">
              <dc-icon [name]="rightReadOnly() ? 'lock' : 'edit'" [size]="11" tone="muted" />
              <span class="dc-fc-rev-label">{{ activeRightLabel() }}</span>
            </div>
          </div>
        }
        <div
          #unifiedPane
          class="dc-fc-unified"
          aria-label="Unified diff view"
          (scroll)="onUnifiedScroll($event)"
        >
          <div
            class="dc-fc-rows"
            [style.height.px]="totalUnifiedHeightPx()"
            [style.min-width.ch]="maxUnifiedLineWidthCh()"
          >
            <div
              class="dc-fc-vslice"
              [style.transform]="'translateY(' + unifiedVirtualOffsetTopPx() + 'px)'"
            >
              @for (item of visibleUnifiedLines(); track item.index) {
                @if (item.skipCount !== null) {
                  <div class="dc-fc-row unified dc-fc-skip-row" [style.height.px]="rowHeightPx">
                    <span class="dc-fc-lnum">...</span>
                    <span class="dc-fc-lnum">...</span>
                    <button
                      type="button"
                      class="dc-fc-skip-btn"
                      (click)="expandSkippedGap(item.rawStartIndex)"
                    >
                      ... {{ item.skipCount }} equal lines (click to expand) ...
                    </button>
                  </div>
                } @else if (item.line; as line) {
                  <div
                    class="dc-fc-row unified"
                    [class.kind-added]="line.kind === 'added'"
                    [class.kind-removed]="line.kind === 'removed'"
                    [style.height.px]="rowHeightPx"
                  >
                    <span class="dc-fc-lnum">{{ line.leftLine ?? '' }}</span>
                    <span class="dc-fc-lnum">{{ line.rightLine ?? '' }}</span>
                    <span class="dc-fc-prefix">
                      {{ line.kind === 'added' ? '+' : line.kind === 'removed' ? '-' : ' ' }}
                    </span>
                    <span class="dc-fc-unified-text">
                      @for (tok of item.syntax; track $index) {
                        <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                      }
                    </span>
                  </div>
                  @if (line.rightLine !== null) {
                    @for (
                      comment of inlineReviewCommentsForLine(line.rightLine);
                      track comment.id
                    ) {
                      <div
                        class="dc-fc-inline-review-comment"
                        data-testid="git-diff-inline-review-comment"
                        [attr.data-line]="comment.line"
                        [attr.data-severity]="comment.severity"
                        role="note"
                      >
                        <div class="dc-fc-irc-head">
                          <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                            comment.severity
                          }}</span>
                          <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                          <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                          <button
                            type="button"
                            class="dc-fc-mini-btn ai"
                            data-testid="git-diff-inline-fix-agent-btn"
                            (click)="fixReviewCommentRequested.emit(comment)"
                          >
                            <dc-icon name="sparkles" [size]="11" tone="accent" />
                            <span>Fix with Agent</span>
                          </button>
                        </div>
                        <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                        @if (comment.suggestedFix) {
                          <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                        }
                      </div>
                    }
                  }
                }
              }
            </div>
          </div>
        </div>
      }

      <!-- 3-WAY MERGE EDITOR -->
      @if (mode() === 'merge') {
        <div class="dc-fc-merge-bar">
          <div class="dc-fc-merge-badges">
            <span
              class="dc-fc-badge"
              [class.removed]="mergeResult().hasConflicts"
              [class.added]="!mergeResult().hasConflicts"
            >
              <dc-icon
                [name]="mergeResult().hasConflicts ? 'warning' : 'check-circle'"
                [size]="12"
                [tone]="mergeResult().hasConflicts ? 'danger' : 'success'"
              />
              <span>{{ mergeResult().conflictCount }} unresolved conflict(s)</span>
            </span>
            <span class="dc-fc-badge modified">
              {{ mergeResult().autoMergedCount }} auto-merged
            </span>
          </div>
          <div class="dc-fc-merge-actions">
            <button
              type="button"
              class="dc-fc-btn"
              [class.active]="showBasePane()"
              (click)="toggleBasePane()"
            >
              <span>{{ showBasePane() ? 'Hide Base' : 'Show Base' }}</span>
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              [disabled]="undoStack().length === 0"
              (click)="undoChange()"
            >
              <dc-icon name="undo" [size]="12" />
              <span>Undo</span>
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              [disabled]="redoStack().length === 0"
              (click)="redoChange()"
            >
              <dc-icon name="redo" [size]="12" />
              <span>Redo</span>
            </button>
            <button type="button" class="dc-fc-btn" (click)="resolveAllConflicts('acceptLeft')">
              <dc-icon name="arrow-right" [size]="12" />
              <span>Accept All Left</span>
            </button>
            <button type="button" class="dc-fc-btn" (click)="resolveAllConflicts('acceptRight')">
              <dc-icon name="arrow-left" [size]="12" />
              <span>Accept All Right</span>
            </button>
            <button type="button" class="dc-fc-btn" (click)="applyAllNonConflicting()">
              <dc-icon name="check" [size]="13" />
              <span>Apply Non-Conflicting</span>
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              title="Recompute 3-way merge"
              (click)="recomputeMerge()"
            >
              <dc-icon name="refresh" [size]="13" />
              <span>Recompute</span>
            </button>
            <button
              type="button"
              class="dc-fc-btn primary"
              [disabled]="mergeResult().hasConflicts"
              (click)="emitMergedOutput()"
            >
              <dc-icon name="git-merge" [size]="13" />
              <span>Save &amp; Finish Merge</span>
            </button>
          </div>
        </div>

        @if (mergeOverwriteWarning(); as warn) {
          <div class="dc-fc-merge-warning" role="alert">
            <span>
              Manual edits in Merged Output overlap Conflict #{{ warn.chunkId + 1 }}. Replace merged
              output with this resolution?
            </span>
            <div class="dc-fc-merge-actions">
              <button type="button" class="dc-fc-mini-btn" (click)="confirmOverwriteMergeWarning()">
                Replace Output
              </button>
              <button
                type="button"
                class="dc-fc-mini-btn"
                (click)="mergeOverwriteWarning.set(null)"
              >
                Keep My Edits
              </button>
            </div>
          </div>
        }

        <div class="dc-fc-merge-grid" [class.with-base]="showBasePane()">
          @if (showBasePane()) {
            <div class="dc-fc-merge-col">
              <div class="dc-fc-pane-header">
                <dc-icon name="history" [size]="12" tone="muted" />
                <span class="dc-fc-pane-title">Base ({{ baseLabel() }})</span>
              </div>
              <div class="dc-fc-merge-chunks">
                @for (chunk of mergeResult().chunks; track chunk.id) {
                  <div
                    class="dc-fc-chunk"
                    [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                  >
                    @for (line of chunk.baseLines; track $index) {
                      <div class="dc-fc-chunk-line">{{ line }}</div>
                    }
                    @if (chunk.baseLines.length === 0) {
                      <div class="dc-fc-chunk-line empty">(empty in base)</div>
                    }
                  </div>
                }
              </div>
            </div>
          }
          <!-- Left Input -->
          <div class="dc-fc-merge-col">
            <div class="dc-fc-pane-header">
              <dc-icon name="arrow-right" [size]="12" tone="muted" />
              <span class="dc-fc-pane-title">Left (Local)</span>
            </div>
            <div class="dc-fc-merge-chunks">
              @for (chunk of mergeResult().chunks; track chunk.id) {
                <div
                  class="dc-fc-chunk"
                  [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                  [class.auto-left]="chunk.kind === 'autoMergedLeft'"
                >
                  @for (line of chunk.leftLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  @if (chunk.leftLines.length === 0) {
                    <div class="dc-fc-chunk-line empty">(deleted)</div>
                  }
                </div>
              }
            </div>
          </div>

          <!-- Center Result + Conflict Resolver -->
          <div class="dc-fc-merge-col center">
            <div class="dc-fc-pane-header">
              <dc-file-icon [path]="baseLabel()" [size]="14" />
              <span class="dc-fc-pane-title">Result ({{ baseLabel() }})</span>
            </div>
            <div class="dc-fc-merge-chunks">
              @for (chunk of mergeResult().chunks; track chunk.id) {
                <div
                  class="dc-fc-chunk"
                  [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                  [class.resolved]="chunk.kind === 'conflict' && chunk.resolvedLines !== null"
                  [class.auto-left]="chunk.kind === 'autoMergedLeft'"
                  [class.auto-right]="chunk.kind === 'autoMergedRight'"
                >
                  @if (chunk.kind === 'conflict') {
                    <div class="dc-fc-conflict-bar">
                      <span class="dc-fc-conflict-label">
                        {{ chunk.resolvedLines === null ? 'Conflict' : 'Resolved' }} #{{
                          chunk.id + 1
                        }}
                      </span>
                      <div class="dc-fc-conflict-btns">
                        <label class="dc-fc-check-chip">
                          <input
                            type="checkbox"
                            [checked]="isConflictSideChecked(chunk.id, 'left')"
                            (change)="toggleConflictSide(chunk.id, 'left')"
                          />
                          <span>Current</span>
                        </label>
                        <label class="dc-fc-check-chip">
                          <input
                            type="checkbox"
                            [checked]="isConflictSideChecked(chunk.id, 'right')"
                            (change)="toggleConflictSide(chunk.id, 'right')"
                          />
                          <span>Incoming</span>
                        </label>
                        <button
                          type="button"
                          class="dc-fc-mini-btn"
                          (click)="resolveMergeChunk(chunk.id, { kind: 'acceptLeft' })"
                        >
                          <dc-icon name="arrow-right" [size]="11" />
                          <span>Accept Left</span>
                        </button>
                        <button
                          type="button"
                          class="dc-fc-mini-btn"
                          (click)="resolveMergeChunk(chunk.id, { kind: 'acceptRight' })"
                        >
                          <dc-icon name="arrow-left" [size]="11" />
                          <span>Accept Right</span>
                        </button>
                        <button
                          type="button"
                          class="dc-fc-mini-btn"
                          (click)="resolveMergeChunk(chunk.id, { kind: 'acceptBoth' })"
                        >
                          <dc-icon name="git-merge" [size]="11" />
                          <span>Accept Both</span>
                        </button>
                        <button
                          type="button"
                          class="dc-fc-mini-btn"
                          (click)="resolveMergeChunk(chunk.id, { kind: 'acceptBase' })"
                        >
                          <dc-icon name="undo" [size]="11" />
                          <span>Accept Base</span>
                        </button>
                        <button
                          type="button"
                          class="dc-fc-mini-btn ai"
                          data-testid="merge-ai-suggest-btn"
                          [disabled]="!aiAvailable() || mergeAiBusyChunkId() === chunk.id"
                          [title]="
                            aiAvailable()
                              ? 'Suggest merge resolution with AI (reviewable proposal, never auto-applied)'
                              : aiDisabledHint()
                          "
                          (click)="requestMergeAiSuggestion(chunk)"
                        >
                          <dc-icon name="sparkles" [size]="11" tone="accent" />
                          <span>{{
                            mergeAiBusyChunkId() === chunk.id ? 'Suggesting...' : 'AI Suggest'
                          }}</span>
                        </button>
                      </div>
                    </div>
                    @if (mergeAiSuggestions()[chunk.id]; as aiSug) {
                      <div class="dc-fc-ai-suggestion" data-testid="merge-ai-suggestion-box">
                        <div class="dc-fc-ai-suggestion-hdr">
                          <strong
                            >AI Suggestion ({{ aiSug.model }}) - Review before applying</strong
                          >
                          <div class="dc-fc-conflict-btns">
                            <button
                              type="button"
                              class="dc-fc-mini-btn"
                              data-testid="merge-ai-apply-btn"
                              (click)="applyMergeAiSuggestion(chunk.id)"
                            >
                              Apply Suggestion
                            </button>
                            <button
                              type="button"
                              class="dc-fc-mini-btn"
                              data-testid="merge-ai-dismiss-btn"
                              (click)="dismissMergeAiSuggestion(chunk.id)"
                            >
                              Dismiss
                            </button>
                          </div>
                        </div>
                        <p class="dc-fc-ai-suggestion-explain">{{ aiSug.explanation }}</p>
                        <pre class="dc-fc-ai-suggestion-code">{{ aiSug.resolvedContent }}</pre>
                      </div>
                    }
                    @if (mergeAiError() && mergeAiErrorChunkId() === chunk.id) {
                      <div class="dc-fc-ai-error" role="alert">{{ mergeAiError() }}</div>
                    }
                  }

                  @if (chunk.resolvedLines !== null) {
                    @for (line of chunk.resolvedLines; track $index) {
                      <div class="dc-fc-chunk-line">{{ line }}</div>
                    }
                    @if (chunk.resolvedLines.length === 0) {
                      <div class="dc-fc-chunk-line empty">(empty)</div>
                    }
                  } @else {
                    <div class="dc-fc-chunk-line marker">&lt;&lt;&lt;&lt;&lt;&lt;&lt; LEFT</div>
                    @for (line of chunk.leftLines; track $index) {
                      <div class="dc-fc-chunk-line">{{ line }}</div>
                    }
                    <div class="dc-fc-chunk-line marker">=======</div>
                    @for (line of chunk.rightLines; track $index) {
                      <div class="dc-fc-chunk-line">{{ line }}</div>
                    }
                    <div class="dc-fc-chunk-line marker">&gt;&gt;&gt;&gt;&gt;&gt;&gt; RIGHT</div>
                  }
                </div>
              }
            </div>

            <div class="dc-fc-merge-editor-box">
              <label class="dc-fc-pane-header" for="dc-fc-merge-output">
                Editable Merged Output
              </label>
              <textarea
                id="dc-fc-merge-output"
                class="dc-fc-textarea compact"
                [value]="mergeOutputText()"
                (input)="onMergeOutputInput($event)"
              ></textarea>
            </div>
          </div>

          <!-- Right Input -->
          <div class="dc-fc-merge-col">
            <div class="dc-fc-pane-header">
              <dc-icon name="arrow-left" [size]="12" tone="muted" />
              <span class="dc-fc-pane-title">Right (Incoming)</span>
            </div>
            <div class="dc-fc-merge-chunks">
              @for (chunk of mergeResult().chunks; track chunk.id) {
                <div
                  class="dc-fc-chunk"
                  [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                  [class.auto-right]="chunk.kind === 'autoMergedRight'"
                >
                  @for (line of chunk.rightLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  @if (chunk.rightLines.length === 0) {
                    <div class="dc-fc-chunk-line empty">(deleted)</div>
                  }
                </div>
              }
            </div>
          </div>
        </div>
      }

      <!-- FOLDER COMPARE VIEW (GuiExpert Table) -->
      @if (mode() === 'folder') {
        <div class="dc-fc-folder-bar">
          <label class="dc-fc-dir-input">
            <dc-icon name="folder" [size]="13" tone="muted" />
            <span>Left Dir</span>
            <input
              type="text"
              class="dc-fc-input"
              [value]="leftDir()"
              (input)="onDirInput('left', $event)"
            />
          </label>
          <label class="dc-fc-dir-input">
            <dc-icon name="folder" [size]="13" tone="muted" />
            <span>Right Dir</span>
            <input
              type="text"
              class="dc-fc-input"
              [value]="rightDir()"
              (input)="onDirInput('right', $event)"
            />
          </label>
          <label class="dc-fc-check">
            <input type="checkbox" [checked]="folderUseSha256()" (change)="toggleFolderSha256()" />
            <span>SHA-256</span>
          </label>
          <button
            type="button"
            class="dc-fc-btn primary"
            title="Refresh directory comparison"
            (click)="refreshFolderCompare()"
          >
            <dc-icon name="refresh" [size]="13" />
            <span>Compare</span>
          </button>
        </div>

        <div class="dc-fc-filter-bar">
          <div class="dc-fc-chips" role="group" aria-label="Directory diff filter">
            @for (chip of filterChips; track chip.value) {
              <button
                type="button"
                class="dc-fc-chip"
                [class.active]="folderFilter() === chip.value"
                (click)="setFolderFilter(chip.value)"
              >
                {{ chip.label }}
              </button>
            }
          </div>

          <div class="dc-fc-folder-actions">
            @if (selectedFolderEntry(); as entry) {
              <span class="dc-fc-selected-entry" [title]="entry.relPath">
                <dc-file-icon [path]="entry.relPath" [isDir]="entry.isDir" [size]="14" />
                <span class="dc-fc-selected-entry-path">{{ entry.relPath }}</span>
              </span>
            }
            <button
              type="button"
              class="dc-fc-btn"
              [disabled]="!selectedFolderEntry() || selectedFolderEntry()?.isDir"
              (click)="openSelectedFolderEntry()"
            >
              <dc-icon name="split-horizontal" [size]="13" />
              <span>Open Side-by-Side</span>
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Sync selected entry left to right"
              title="Sync left to right"
              [disabled]="!selectedFolderEntry()"
              (click)="syncSelectedEntry('leftToRight')"
            >
              <span>Sync</span>
              <dc-icon name="arrow-right" [size]="12" />
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Sync selected entry right to left"
              title="Sync right to left"
              [disabled]="!selectedFolderEntry()"
              (click)="syncSelectedEntry('rightToLeft')"
            >
              <dc-icon name="arrow-left" [size]="12" />
              <span>Sync</span>
            </button>
          </div>
        </div>

        <div class="dc-fc-grid-wrap">
          <dc-data-grid
            [tableModel]="folderTableModel()"
            [(tableApi)]="folderTableApi"
            ariaLabel="Folder comparison entries"
          />
        </div>
      }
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
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
    }

    .dc-fc-root {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-fc-toolbar {
      display: flex;
      flex-wrap: nowrap;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 2px 8px;
      min-height: 26px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-fc-toolbar::-webkit-scrollbar,
    .dc-fc-stats::-webkit-scrollbar {
      display: none;
    }

    .dc-fc-sr {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip: rect(0 0 0 0);
      white-space: nowrap;
    }

    .dc-fc-tabs {
      display: inline-flex;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-fc-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      padding: 3px 7px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      font: inherit;
      font-size: 12px;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-fc-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-fc-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-fc-controls {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 8px;
    }

    .dc-fc-nav {
      display: inline-flex;
      align-items: center;
      gap: 4px;
    }

    .dc-fc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
      border: 0;
    }

    .dc-fc-counter {
      min-width: 44px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-fc-btn,
    .dc-fc-mini-btn,
    .dc-fc-chip {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      font: inherit;
      font-size: 12px;
    }

    .dc-fc-tab:focus-visible,
    .dc-fc-btn:focus-visible,
    .dc-fc-mini-btn:focus-visible,
    .dc-fc-chip:focus-visible,
    .dc-fc-hunk-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-fc-btn:hover:not(:disabled),
    .dc-fc-mini-btn:hover:not(:disabled),
    .dc-fc-chip:hover {
      background: var(--dc-bg-hover);
    }

    .dc-fc-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-fc-btn.active,
    .dc-fc-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-fc-btn.primary {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-fc-field,
    .dc-fc-check,
    .dc-fc-dir-input {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-fc-select,
    .dc-fc-input {
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border-radius: var(--dc-radius-sm);
      padding: 2px 6px;
      font: inherit;
      font-size: 12px;
    }

    .dc-fc-stats {
      display: flex;
      flex-wrap: nowrap;
      align-items: center;
      gap: 6px;
      padding: 2px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-fc-badge {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      border: 1px solid var(--dc-border-subtle);
    }

    .dc-fc-badge.added {
      background: var(--ed-diff-added);
      color: var(--dc-text);
    }

    .dc-fc-badge.removed {
      background: var(--ed-diff-removed);
      color: var(--dc-text);
    }

    .dc-fc-badge.modified {
      background: var(--ed-diff-modified);
      color: var(--dc-text);
    }

    .dc-fc-badge.neutral {
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
    }

    .dc-fc-hint {
      margin-left: auto;
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .dc-fc-sbs-headers {
      display: grid;
      grid-template-columns: 1fr 56px 1fr;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-header);
    }

    .dc-fc-pane-header,
    .dc-fc-gutter-header {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 2px 8px;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      overflow: hidden;
      min-width: 0;
    }

    .dc-fc-pane-title {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      min-width: 0;
    }

    .dc-fc-gutter-header {
      justify-content: center;
      text-align: center;
      border-left: 1px solid var(--dc-border-subtle);
      border-right: 1px solid var(--dc-border-subtle);
    }

    .dc-fc-sbs-body {
      display: grid;
      grid-template-columns: minmax(0, 1fr) 56px minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
      background: var(--ed-bg);
      color: var(--ed-text);
    }

    .dc-fc-pane {
      overflow: auto;
      min-width: 0;
      min-height: 0;
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
    }

    .dc-fc-rows {
      width: max-content;
      min-width: 100%;
    }

    .dc-fc-row {
      display: flex;
      align-items: center;
      box-sizing: border-box;
      border-bottom: 1px solid transparent;
    }

    .dc-fc-row.kind-added {
      background: var(--ed-diff-added);
    }

    .dc-fc-row.kind-removed {
      background: var(--ed-diff-removed);
    }

    .dc-fc-row.kind-modified {
      background: var(--ed-diff-modified);
    }

    .dc-fc-row.active-hunk {
      box-shadow: inset 3px 0 0 var(--dc-accent);
    }

    .dc-fc-lnum {
      flex: 0 0 44px;
      padding: 0 6px;
      text-align: right;
      color: var(--ed-gutter-fg);
      background: var(--ed-gutter-bg);
      border-right: 1px solid var(--dc-border-subtle);
      user-select: none;
      line-height: 22px;
      font-size: 11px;
    }

    .dc-fc-code {
      flex: 1 1 auto;
      min-width: 0;
      padding: 0 8px;
      white-space: pre;
      line-height: 22px;
    }

    .dc-fc-line-btn {
      all: unset;
      display: block;
      width: 100%;
      min-height: 22px;
      cursor: text;
      white-space: pre;
      font: inherit;
      color: inherit;
    }

    .dc-fc-line-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-fc-inline-input {
      width: 100%;
      height: 20px;
      border: 1px solid var(--dc-accent);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      padding: 0 4px;
      box-sizing: border-box;
    }

    .dc-fc-seg-emph {
      background: var(--ed-selection);
      border-radius: 2px;
      font-weight: 600;
    }

    .dc-fc-filler {
      display: block;
      height: 22px;
      background: var(--dc-bg-surface-alt);
      opacity: 0.45;
    }

    .dc-fc-center-gutter {
      position: relative;
      overflow: hidden;
      background: var(--ed-gutter-bg);
      border-left: 1px solid var(--dc-border-subtle);
      border-right: 1px solid var(--dc-border-subtle);
    }

    .dc-fc-gutter-canvas {
      position: relative;
      width: 56px;
    }

    .dc-fc-bezier-svg {
      display: block;
      pointer-events: none;
    }

    .dc-fc-connector {
      stroke: var(--dc-border);
      stroke-width: 1;
    }

    .dc-fc-connector.kind-added {
      fill: var(--ed-diff-added);
    }

    .dc-fc-connector.kind-removed {
      fill: var(--ed-diff-removed);
    }

    .dc-fc-connector.kind-modified {
      fill: var(--ed-diff-modified);
    }

    .dc-fc-connector.active {
      stroke: var(--dc-accent);
      stroke-width: 1.5;
    }

    .dc-fc-hunk-actions {
      position: absolute;
      left: 2px;
      right: 2px;
      display: flex;
      justify-content: space-between;
      gap: 2px;
      z-index: 2;
    }

    .dc-fc-hunk-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 22px;
      height: 18px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 0;
      border-radius: 3px;
      cursor: pointer;
    }

    .dc-fc-hunk-btn:hover {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-fc-raw-split {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      gap: 8px;
      flex: 1 1 auto;
      min-height: 0;
      padding: 8px;
    }

    .dc-fc-raw-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
    }

    .dc-fc-textarea {
      flex: 1 1 auto;
      min-height: 0;
      border: 0;
      resize: none;
      padding: 8px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      line-height: 1.45;
    }

    .dc-fc-textarea.compact {
      min-height: 110px;
      max-height: 180px;
      border-top: 1px solid var(--dc-border-subtle);
    }

    .dc-fc-unified {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
    }

    .dc-fc-prefix {
      flex: 0 0 22px;
      text-align: center;
      font-weight: 700;
      user-select: none;
    }

    .dc-fc-unified-text {
      white-space: pre;
      padding-right: 12px;
    }

    .dc-fc-merge-bar,
    .dc-fc-folder-bar,
    .dc-fc-filter-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-fc-merge-badges,
    .dc-fc-merge-actions,
    .dc-fc-chips,
    .dc-fc-folder-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-fc-selected-entry {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      max-width: 240px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-fc-selected-entry-path {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-fc-merge-grid {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.35fr) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-fc-merge-col {
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      border-right: 1px solid var(--dc-border);
      background: var(--ed-bg);
    }

    .dc-fc-merge-col:last-child {
      border-right: 0;
    }

    .dc-fc-merge-chunks {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      padding: 6px;
      display: flex;
      flex-direction: column;
      gap: 6px;
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
    }

    .dc-fc-chunk {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      padding: 4px 6px;
      background: var(--dc-bg-surface);
    }

    .dc-fc-chunk.auto-left,
    .dc-fc-chunk.auto-right {
      background: var(--ed-diff-added);
    }

    .dc-fc-chunk.conflict {
      background: var(--ed-diff-removed);
      border-color: var(--dc-danger);
    }

    .dc-fc-chunk.resolved {
      background: var(--ed-diff-modified);
      border-color: var(--dc-accent);
    }

    .dc-fc-conflict-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 4px;
      padding-bottom: 4px;
      margin-bottom: 4px;
      border-bottom: 1px solid var(--dc-border-subtle);
      font-family: var(--dc-font-ui);
    }

    .dc-fc-conflict-label {
      font-size: 11px;
      font-weight: 600;
    }

    .dc-fc-conflict-btns {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }

    .dc-fc-chunk-line {
      white-space: pre-wrap;
      line-height: 1.4;
    }

    .dc-fc-chunk-line.empty,
    .dc-fc-chunk-line.marker {
      color: var(--dc-text-muted);
      font-style: italic;
    }

    .dc-fc-merge-editor-box {
      display: flex;
      flex-direction: column;
      border-top: 1px solid var(--dc-border);
      background: var(--dc-bg-header);
    }

    .dc-fc-rows {
      position: relative;
      min-width: 100%;
    }

    .dc-fc-vslice {
      position: absolute;
      top: 0;
      left: 0;
      min-width: 100%;
      width: max-content;
      will-change: transform;
    }

    .dc-fc-path-input {
      flex: 1 1 auto;
      min-width: 80px;
      height: 22px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .fc-syn-keyword {
      color: var(--syn-keyword);
      font-weight: 500;
    }

    .fc-syn-string {
      color: var(--syn-string);
    }

    .fc-syn-comment {
      color: var(--syn-comment);
      font-style: italic;
    }

    .fc-syn-number {
      color: var(--syn-number);
    }

    .fc-syn-type {
      color: var(--syn-type);
    }

    .fc-syn-plain {
      color: inherit;
    }

    .dc-fc-merge-grid.with-base {
      grid-template-columns: 1fr 1fr 1.3fr 1fr;
    }

    .dc-fc-merge-warning {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 6px 12px;
      background: var(--ed-diff-modified);
      border-bottom: 1px solid var(--dc-warning);
      font-size: 12px;
    }

    .dc-fc-grid-wrap {
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-fc-toolbar.embedded {
      padding: 4px 8px;
      gap: 6px;
      justify-content: space-between;
    }

    .dc-fc-controls.embedded-controls {
      flex: 1 1 auto;
      min-width: 0;
    }

    .dc-fc-diff-summary {
      margin-left: auto;
      font-size: 11px;
      font-weight: 500;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-fc-view-switch {
      display: inline-flex;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-fc-view-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 26px;
      height: 22px;
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .dc-fc-view-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-fc-view-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-fc-view-btn:focus-visible,
    .dc-fc-skip-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-fc-readonly-line {
      display: block;
      width: 100%;
      min-height: 22px;
      white-space: pre;
      user-select: text;
    }

    .dc-fc-hunk-actions.single-action {
      justify-content: center;
    }

    .dc-fc-apply-btn {
      margin-left: auto;
      display: inline-flex;
      align-items: center;
      gap: 4px;
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-fc-skip-row {
      background: var(--dc-bg-surface-alt);
      border-top: 1px dashed var(--dc-border-subtle);
      border-bottom: 1px dashed var(--dc-border-subtle);
    }

    .dc-fc-skip-btn {
      flex: 1 1 auto;
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-style: italic;
      text-align: left;
      padding: 0 10px;
      height: 100%;
      cursor: pointer;
    }

    .dc-fc-skip-btn:hover {
      color: var(--dc-accent);
      background: var(--dc-bg-hover);
    }

    .dc-fc-unified-revs {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 4px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
    }

    .dc-fc-rev-line {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-fc-rev-label {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-fc-binary-view {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
      background: var(--ed-bg);
    }

    .dc-fc-binary-head {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 8px 12px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-fc-binary-grid {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      gap: 8px;
      padding: 8px;
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
    }

    .dc-fc-binary-pane {
      display: flex;
      flex-direction: column;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-fc-hex {
      margin: 0;
      padding: 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
      color: var(--ed-text);
      overflow: auto;
      flex: 1 1 auto;
    }

    .dc-fc-ai-suggestion {
      margin: 6px;
      padding: 8px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-fc-ai-suggestion-hdr {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      font-size: 11px;
      color: var(--dc-text);
    }

    .dc-fc-ai-suggestion-explain {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-fc-ai-suggestion-code {
      margin: 0;
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
    }

    .dc-fc-ai-error {
      margin: 4px 6px;
      padding: 5px 8px;
      border: 1px solid var(--dc-danger);
      border-radius: var(--dc-radius-sm);
      color: var(--dc-danger);
      font-size: 11px;
    }

    .dc-fc-inline-review-comment {
      margin: 4px 10px 6px 46px;
      padding: 6px 10px;
      border-left: 3px solid var(--dc-accent);
      border-top: 1px solid var(--dc-border-subtle);
      border-right: 1px solid var(--dc-border-subtle);
      border-bottom: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-elevated, var(--dc-bg-surface));
      color: var(--dc-text);
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-family: var(--dc-font-ui);
      font-size: 12px;
      white-space: normal;
    }

    .dc-fc-inline-review-comment[data-severity='critical'],
    .dc-fc-inline-review-comment[data-severity='high'] {
      border-left-color: var(--dc-danger);
    }

    .dc-fc-irc-head {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-fc-irc-sev {
      font-size: 10px;
      font-weight: 700;
      text-transform: uppercase;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-fc-irc-sev[data-severity='critical'],
    .dc-fc-irc-sev[data-severity='high'] {
      color: var(--dc-danger);
    }

    .dc-fc-irc-cat {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-fc-irc-title {
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-fc-irc-msg {
      margin: 0;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .dc-fc-irc-fix {
      margin: 0;
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
    }
  `,
})
export class FileCompareComponent {
  private readonly backend = inject(DIFF_BACKEND_API);
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);

  readonly mode = model<CompareViewMode>('sideBySide');
  readonly embedded = input<boolean>(false);
  readonly leftReadOnly = input<boolean>(false);
  readonly rightReadOnly = input<boolean>(false);
  readonly showApplyButton = input<boolean>(false);
  readonly collapseUnchanged = model<boolean>(false);
  readonly leftLabel = input<string>('Left (Original)');
  readonly rightLabel = input<string>('Right (Modified)');
  readonly baseLabel = input<string>('Base (Ancestor)');
  readonly leftPath = model<string>('');
  readonly rightPath = model<string>('');
  readonly mergeTargetPath = model<string>('');
  readonly aiAvailable = input<boolean>(false);
  readonly aiDisabledHint = input<string>('Configure an AI provider in Settings');
  readonly inlineReviewComments = input<readonly DiffInlineReviewComment[]>([]);
  readonly mergeAiSuggester = input<
    | ((req: {
        readonly filePath: string;
        readonly baseContent: string;
        readonly leftContent: string;
        readonly rightContent: string;
      }) => Promise<{
        readonly resolvedContent: string;
        readonly explanation: string;
        readonly model: string;
      }>)
    | null
  >(null);

  readonly mergeAiBusyChunkId = signal<number | null>(null);
  readonly mergeAiError = signal<string | null>(null);
  readonly mergeAiErrorChunkId = signal<number | null>(null);
  readonly mergeAiSuggestions = signal<
    Readonly<
      Record<
        number,
        { readonly resolvedContent: string; readonly explanation: string; readonly model: string }
      >
    >
  >({});

  readonly leftContent = model<string>(DEFAULT_LEFT_SAMPLE);
  readonly rightContent = model<string>(DEFAULT_RIGHT_SAMPLE);
  readonly baseContent = model<string>(DEFAULT_BASE_SAMPLE);
  readonly mergeLeftContent = model<string>(DEFAULT_MERGE_LEFT_SAMPLE);
  readonly mergeRightContent = model<string>(DEFAULT_MERGE_RIGHT_SAMPLE);

  readonly leftDir = model<string>('/workspace/main');
  readonly rightDir = model<string>('/workspace/feature-diff');

  readonly mergedOutput = output<string>();
  readonly fileOpened = output<FileComparePair>();
  readonly saveFileRequested = output<FileCompareSaveEvent>();
  readonly rightApplyRequested = output<string>();
  readonly fixReviewCommentRequested = output<DiffInlineReviewComment>();

  readonly inlineReviewCommentsByLine = computed<
    ReadonlyMap<number, readonly DiffInlineReviewComment[]>
  >(() => {
    const map = new Map<number, DiffInlineReviewComment[]>();
    for (const c of this.inlineReviewComments()) {
      const line = Math.max(1, Math.floor(c.line));
      const existing = map.get(line);
      if (existing) {
        existing.push(c);
      } else {
        map.set(line, [c]);
      }
    }
    return map;
  });

  inlineReviewCommentsForLine(line: number): readonly DiffInlineReviewComment[] {
    return this.inlineReviewCommentsByLine().get(line) ?? [];
  }

  private readonly expandedSkipStarts = signal<ReadonlySet<number>>(new Set());

  readonly rowHeightPx = ROW_HEIGHT_PX;
  readonly gutterWidthPx = GUTTER_WIDTH_PX;

  readonly filterChips: readonly { readonly value: DirDiffFilter; readonly label: string }[] = [
    { value: 'all', label: 'All' },
    { value: 'differencesOnly', label: 'Differences' },
    { value: 'leftOnly', label: 'Left Only' },
    { value: 'rightOnly', label: 'Right Only' },
    { value: 'identical', label: 'Identical' },
  ];

  readonly options = signal<DiffOptions>({ ...DEFAULT_DIFF_OPTIONS });
  readonly rawEditMode = signal<boolean>(false);
  readonly activeHunkIndex = signal<number>(0);
  readonly editingCell = signal<InlineEditState | null>(null);
  readonly openedPairLabels = signal<{ readonly left: string; readonly right: string } | null>(
    null,
  );

  readonly diffResult = signal<FullDiffResult>({
    added: 0,
    removed: 0,
    modified: 0,
    unchanged: 0,
    hunks: [],
    rows: [],
    unifiedLines: [],
  });

  readonly mergeResult = signal<MergeResult>({
    chunks: [],
    conflictCount: 0,
    autoMergedCount: 0,
    hasConflicts: false,
  });
  readonly mergeOutputText = signal<string>('');
  readonly showBasePane = signal<boolean>(false);
  readonly manualMergeEdited = signal<boolean>(false);
  readonly mergeOverwriteWarning = signal<{
    readonly chunkId: number;
    readonly resolution: ConflictResolution;
  } | null>(null);
  readonly leftDirty = signal<boolean>(false);
  readonly rightDirty = signal<boolean>(false);
  readonly statusBanner = signal<string | null>(null);
  readonly undoStack = signal<readonly CompareUndoSnapshot[]>([]);
  readonly redoStack = signal<readonly CompareUndoSnapshot[]>([]);

  readonly scrollTopPx = signal<number>(0);
  readonly unifiedScrollTopPx = signal<number>(0);
  readonly viewportHeightPx = signal<number>(640);

  readonly folderUseSha256 = signal<boolean>(true);
  readonly folderFilter = signal<DirDiffFilter>('all');
  readonly folderEntries = signal<readonly DirDiffEntry[]>([]);
  readonly selectedFolderEntry = signal<DirDiffEntry | null>(null);
  readonly folderTableApi = signal<TableApi | undefined>(undefined);

  private readonly leftPaneRef = viewChild<ElementRef<HTMLDivElement>>('leftPane');
  private readonly rightPaneRef = viewChild<ElementRef<HTMLDivElement>>('rightPane');
  private readonly gutterPaneRef = viewChild<ElementRef<HTMLDivElement>>('gutterPane');
  private readonly unifiedPaneRef = viewChild<ElementRef<HTMLDivElement>>('unifiedPane');
  private readonly inlineEditInputRef = viewChild<ElementRef<HTMLInputElement>>('inlineEditInput');

  private syncingScroll = false;
  private scrollUnlockFrame: number | null = null;
  private diffRequestSeq = 0;
  private readonly folderPathRenderer = new FolderPathCellRenderer();

  readonly activeLeftLabel = computed(() => this.openedPairLabels()?.left ?? this.leftLabel());
  readonly activeRightLabel = computed(() => this.openedPairLabels()?.right ?? this.rightLabel());
  readonly hunkCount = computed(() => this.diffResult().hunks.length);
  readonly differenceCountLabel = computed(() => {
    const count = this.hunkCount();
    if (count === 0) {
      return 'No differences';
    }
    return count === 1 ? '1 difference' : `${count} differences`;
  });
  readonly isBinaryDiff = computed(
    () => this.leftContent().includes('\0') || this.rightContent().includes('\0'),
  );
  readonly binarySummaryLabel = computed(() => {
    const left = this.leftContent();
    const right = this.rightContent();
    if (left === right) {
      return `Binary files are identical (${left.length} B).`;
    }
    return `Binary files differ (left: ${left.length} B, right: ${right.length} B). Showing first 128 bytes.`;
  });
  readonly leftHexPreview = computed(() => formatBinaryHexPreview(this.leftContent()));
  readonly rightHexPreview = computed(() => formatBinaryHexPreview(this.rightContent()));

  readonly activeHunkId = computed<number | null>(() => {
    const hunks = this.diffResult().hunks;
    if (hunks.length === 0) {
      return null;
    }
    const idx = Math.min(Math.max(0, this.activeHunkIndex()), hunks.length - 1);
    return hunks[idx].id;
  });

  readonly displayedSideBySideRows = computed<readonly DisplaySideBySideItem[]>(() => {
    const rows = this.diffResult().rows;
    if (!this.collapseUnchanged() || this.diffResult().hunks.length === 0) {
      return rows.map((row, rawIndex) => ({ kind: 'row' as const, rawIndex, row }));
    }
    const expanded = this.expandedSkipStarts();
    const out: DisplaySideBySideItem[] = [];
    let i = 0;
    while (i < rows.length) {
      if (rows[i].kind !== 'equal') {
        out.push({ kind: 'row', rawIndex: i, row: rows[i] });
        i += 1;
        continue;
      }
      const runStart = i;
      while (i < rows.length && rows[i].kind === 'equal') {
        i += 1;
      }
      const runLen = i - runStart;
      const keepHead = runStart === 0 ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen);
      const keepTail = i === rows.length ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen - keepHead);
      const skipped = runLen - keepHead - keepTail;
      if (skipped < COLLAPSE_MIN_GAP || expanded.has(runStart)) {
        for (let k = runStart; k < i; k += 1) {
          out.push({ kind: 'row', rawIndex: k, row: rows[k] });
        }
      } else {
        for (let k = runStart; k < runStart + keepHead; k += 1) {
          out.push({ kind: 'row', rawIndex: k, row: rows[k] });
        }
        out.push({ kind: 'skip', rawStartIndex: runStart, skippedCount: skipped });
        for (let k = i - keepTail; k < i; k += 1) {
          out.push({ kind: 'row', rawIndex: k, row: rows[k] });
        }
      }
    }
    return out;
  });

  readonly displayedUnifiedLines = computed<readonly DisplayUnifiedItem[]>(() => {
    const lines = this.diffResult().unifiedLines;
    if (!this.collapseUnchanged() || this.diffResult().hunks.length === 0) {
      return lines.map((line, rawIndex) => ({ kind: 'line' as const, rawIndex, line }));
    }
    const expanded = this.expandedSkipStarts();
    const out: DisplayUnifiedItem[] = [];
    let i = 0;
    while (i < lines.length) {
      if (lines[i].kind !== 'equal') {
        out.push({ kind: 'line', rawIndex: i, line: lines[i] });
        i += 1;
        continue;
      }
      const runStart = i;
      while (i < lines.length && lines[i].kind === 'equal') {
        i += 1;
      }
      const runLen = i - runStart;
      const keepHead = runStart === 0 ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen);
      const keepTail = i === lines.length ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen - keepHead);
      const skipped = runLen - keepHead - keepTail;
      if (skipped < COLLAPSE_MIN_GAP || expanded.has(runStart)) {
        for (let k = runStart; k < i; k += 1) {
          out.push({ kind: 'line', rawIndex: k, line: lines[k] });
        }
      } else {
        for (let k = runStart; k < runStart + keepHead; k += 1) {
          out.push({ kind: 'line', rawIndex: k, line: lines[k] });
        }
        out.push({ kind: 'skip', rawStartIndex: runStart, skippedCount: skipped });
        for (let k = i - keepTail; k < i; k += 1) {
          out.push({ kind: 'line', rawIndex: k, line: lines[k] });
        }
      }
    }
    return out;
  });

  readonly totalContentHeightPx = computed(() =>
    Math.max(ROW_HEIGHT_PX, this.displayedSideBySideRows().length * ROW_HEIGHT_PX),
  );

  readonly totalUnifiedHeightPx = computed(() =>
    Math.max(ROW_HEIGHT_PX, this.displayedUnifiedLines().length * ROW_HEIGHT_PX),
  );

  readonly virtualWindow = computed(() => {
    const total = this.displayedSideBySideRows().length;
    const overscan = 24;
    const start = Math.max(0, Math.floor(this.scrollTopPx() / ROW_HEIGHT_PX) - overscan);
    const visibleCount = Math.ceil(this.viewportHeightPx() / ROW_HEIGHT_PX) + overscan * 2;
    const end = Math.min(total, start + visibleCount);
    return { start, end };
  });

  readonly virtualOffsetTopPx = computed(() => this.virtualWindow().start * ROW_HEIGHT_PX);

  readonly visibleSideBySideRows = computed<readonly IndexedSideBySideRow[]>(() => {
    const { start, end } = this.virtualWindow();
    const items = this.displayedSideBySideRows();
    const out: IndexedSideBySideRow[] = [];
    for (let i = start; i < end; i += 1) {
      const entry = items[i];
      if (!entry) continue;
      if (entry.kind === 'skip') {
        out.push({
          index: i,
          skipCount: entry.skippedCount,
          rawStartIndex: entry.rawStartIndex,
          row: null,
          leftSyntax: [],
          rightSyntax: [],
        });
      } else {
        const row = entry.row;
        out.push({
          index: i,
          skipCount: null,
          rawStartIndex: entry.rawIndex,
          row,
          leftSyntax:
            row.leftSegments.length === 0 && row.leftText
              ? tokenizeDiffSyntaxLine(row.leftText)
              : [],
          rightSyntax:
            row.rightSegments.length === 0 && row.rightText
              ? tokenizeDiffSyntaxLine(row.rightText)
              : [],
        });
      }
    }
    return out;
  });

  readonly unifiedVirtualWindow = computed(() => {
    const total = this.displayedUnifiedLines().length;
    const overscan = 24;
    const start = Math.max(0, Math.floor(this.unifiedScrollTopPx() / ROW_HEIGHT_PX) - overscan);
    const visibleCount = Math.ceil(this.viewportHeightPx() / ROW_HEIGHT_PX) + overscan * 2;
    const end = Math.min(total, start + visibleCount);
    return { start, end };
  });

  readonly unifiedVirtualOffsetTopPx = computed(
    () => this.unifiedVirtualWindow().start * ROW_HEIGHT_PX,
  );

  readonly maxSideLineWidthCh = computed(() => {
    let maxLen = 0;
    for (const row of this.diffResult().rows) {
      const leftLen = row.leftText?.length ?? 0;
      const rightLen = row.rightText?.length ?? 0;
      if (leftLen > maxLen) maxLen = leftLen;
      if (rightLen > maxLen) maxLen = rightLen;
    }
    return maxLen > 0 ? maxLen + 14 : 0;
  });

  readonly maxUnifiedLineWidthCh = computed(() => {
    let maxLen = 0;
    for (const line of this.diffResult().unifiedLines) {
      if (line.text.length > maxLen) maxLen = line.text.length;
    }
    return maxLen > 0 ? maxLen + 18 : 0;
  });

  readonly visibleUnifiedLines = computed<readonly IndexedUnifiedLine[]>(() => {
    const { start, end } = this.unifiedVirtualWindow();
    const items = this.displayedUnifiedLines();
    const out: IndexedUnifiedLine[] = [];
    for (let i = start; i < end; i += 1) {
      const entry = items[i];
      if (!entry) continue;
      if (entry.kind === 'skip') {
        out.push({
          index: i,
          skipCount: entry.skippedCount,
          rawStartIndex: entry.rawStartIndex,
          line: null,
          syntax: [],
        });
      } else {
        out.push({
          index: i,
          skipCount: null,
          rawStartIndex: entry.rawIndex,
          line: entry.line,
          syntax: tokenizeDiffSyntaxLine(entry.line.text),
        });
      }
    }
    return out;
  });

  // Single-pass O(N) connector builder aligned to displayed rows (works with both whole-file & collapsed views).
  readonly hunkConnectors = computed<readonly HunkConnectorGeometry[]>(() => {
    const result = this.diffResult();
    if (result.hunks.length === 0) return [];
    const displayed = this.displayedSideBySideRows();
    const bounds = new Map<
      number,
      {
        firstRow: number;
        leftFirst: number;
        leftLast: number;
        rightFirst: number;
        rightLast: number;
      }
    >();

    for (let i = 0; i < displayed.length; i += 1) {
      const entry = displayed[i];
      if (entry.kind !== 'row') continue;
      const row = entry.row;
      const hunkId = row.hunkId;
      if (hunkId === null) continue;
      let b = bounds.get(hunkId);
      if (!b) {
        b = { firstRow: i, leftFirst: -1, leftLast: -1, rightFirst: -1, rightLast: -1 };
        bounds.set(hunkId, b);
      }
      if (row.leftLine !== null) {
        if (b.leftFirst === -1) b.leftFirst = i;
        b.leftLast = i;
      }
      if (row.rightLine !== null) {
        if (b.rightFirst === -1) b.rightFirst = i;
        b.rightLast = i;
      }
    }

    const half = GUTTER_WIDTH_PX / 2;
    const connectors: HunkConnectorGeometry[] = [];
    for (const hunk of result.hunks) {
      const b = bounds.get(hunk.id);
      if (!b) continue;
      const ly1 = (b.leftFirst === -1 ? b.firstRow : b.leftFirst) * ROW_HEIGHT_PX;
      const ly2 = b.leftLast === -1 ? ly1 + 3 : (b.leftLast + 1) * ROW_HEIGHT_PX;
      const ry1 = (b.rightFirst === -1 ? b.firstRow : b.rightFirst) * ROW_HEIGHT_PX;
      const ry2 = b.rightLast === -1 ? ry1 + 3 : (b.rightLast + 1) * ROW_HEIGHT_PX;

      const pathData =
        `M 0 ${ly1} ` +
        `C ${half} ${ly1}, ${half} ${ry1}, ${GUTTER_WIDTH_PX} ${ry1} ` +
        `L ${GUTTER_WIDTH_PX} ${ry2} ` +
        `C ${half} ${ry2}, ${half} ${ly2}, 0 ${ly2} Z`;

      connectors.push({
        hunk,
        pathData,
        buttonTopPx: Math.min(ly1, ry1) + 2,
        startRowIndex: b.firstRow,
        kind: hunk.kind,
      });
    }
    return connectors;
  });

  readonly visibleHunkConnectors = computed<readonly HunkConnectorGeometry[]>(() => {
    const { start, end } = this.virtualWindow();
    const minPx = Math.max(0, (start - 10) * ROW_HEIGHT_PX);
    const maxPx = (end + 10) * ROW_HEIGHT_PX;
    return this.hunkConnectors().filter((c) => c.buttonTopPx >= minPx && c.buttonTopPx <= maxPx);
  });

  readonly folderRows = computed<readonly FolderGridRow[]>(() =>
    this.folderEntries().map((entry) => ({
      relPath: entry.relPath,
      statusLabel: formatStatusLabel(entry.status),
      leftSizeLabel: formatSize(entry.leftSize, entry.isDir),
      rightSizeLabel: formatSize(entry.rightSize, entry.isDir),
      hashStatus:
        entry.leftSha256 && entry.rightSha256
          ? entry.leftSha256 === entry.rightSha256
            ? 'SHA-256 Match'
            : 'SHA-256 Diff'
          : entry.leftSha256 || entry.rightSha256
            ? 'Single Side'
            : 'Metadata',
      entry,
    })),
  );

  readonly folderTableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.folderRows()],
      columnDefs: [
        ColumnDef.create({
          property: 'relPath',
          headerLabel: 'Relative Path',
          width: px160,
          bodyRenderer: this.folderPathRenderer,
        }),
        ColumnDef.create({ property: 'statusLabel', headerLabel: 'Status', width: px120 }),
        ColumnDef.create({ property: 'leftSizeLabel', headerLabel: 'Left Size', width: px80 }),
        ColumnDef.create({ property: 'rightSizeLabel', headerLabel: 'Right Size', width: px80 }),
        ColumnDef.create({ property: 'hashStatus', headerLabel: 'Compare Mode', width: px120 }),
      ],
    }),
  );

  constructor() {
    this.destroyRef.onDestroy(() => {
      if (this.scrollUnlockFrame !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.scrollUnlockFrame);
        this.scrollUnlockFrame = null;
      }
    });

    effect(() => {
      const left = this.leftContent();
      const right = this.rightContent();
      const opts = this.options();
      void this.recomputeDiff(left, right, opts);
    });

    effect(() => {
      const base = this.baseContent();
      const left = this.mergeLeftContent();
      const right = this.mergeRightContent();
      void this.computeMerge(base, left, right);
    });

    effect(() => {
      const lDir = this.leftDir();
      const rDir = this.rightDir();
      const sha = this.folderUseSha256();
      const filter = this.folderFilter();
      void this.loadFolderEntries(lDir, rDir, sha, filter);
    });

    effect((onCleanup) => {
      const api = this.folderTableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const rows = this.folderRows();
          const row = rows[evt.rowIndex];
          if (!row) {
            return;
          }
          this.selectedFolderEntry.set(row.entry);
          if (evt.clickCount === 2 && !row.entry.isDir) {
            void this.openFolderEntryInSideBySide(row.entry);
          }
        },
      });
      onCleanup(() => unsubscribe());
    });
  }

  setMode(next: CompareViewMode): void {
    this.mode.set(next);
  }

  onHostKeydown(event: KeyboardEvent): void {
    const mod = event.metaKey || event.ctrlKey;
    if (mod && event.key.toLowerCase() === 'z' && !this.isTargetEditable(event.target)) {
      event.preventDefault();
      if (event.shiftKey) {
        this.redoChange();
      } else {
        this.undoChange();
      }
      return;
    }
    if (event.key === 'F7' || (event.altKey && event.key === 'F5')) {
      event.preventDefault();
      if (event.shiftKey) {
        this.prevDifference();
      } else {
        this.nextDifference();
      }
    }
  }

  private isTargetEditable(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target.isContentEditable
    );
  }

  onSidePathInput(side: 'left' | 'right', event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    if (side === 'left') this.leftPath.set(val);
    else this.rightPath.set(val);
  }

  effectivePathForSide(side: 'left' | 'right'): string {
    const explicit = (side === 'left' ? this.leftPath() : this.rightPath()).trim();
    if (explicit) return explicit;
    const opened = this.openedPairLabels();
    if (opened) return side === 'left' ? opened.left : opened.right;
    return '';
  }

  async loadSideFromDisk(side: 'left' | 'right'): Promise<void> {
    const targetPath = (side === 'left' ? this.leftPath() : this.rightPath()).trim();
    if (!targetPath || !this.backend.readTextFile) return;
    try {
      const text = await this.backend.readTextFile(targetPath);
      if (side === 'left') {
        this.leftContent.set(text);
        this.leftDirty.set(false);
      } else {
        this.rightContent.set(text);
        this.rightDirty.set(false);
      }
      this.statusBanner.set(`Loaded ${targetPath}`);
    } catch (err) {
      this.statusBanner.set(err instanceof Error ? err.message : `Failed to open ${targetPath}`);
    }
  }

  async saveSideToDisk(side: 'left' | 'right'): Promise<void> {
    const path = this.effectivePathForSide(side);
    if (!path) return;
    const content = side === 'left' ? this.leftContent() : this.rightContent();
    try {
      if (this.backend.saveTextFile) {
        await this.backend.saveTextFile(path, content);
      }
      this.saveFileRequested.emit({ side, path, content });
      if (side === 'left') this.leftDirty.set(false);
      else this.rightDirty.set(false);
      this.statusBanner.set(`Saved ${path}`);
    } catch (err) {
      this.statusBanner.set(err instanceof Error ? err.message : `Failed to save ${path}`);
    }
  }

  private pushUndoSnapshot(): void {
    const snap: CompareUndoSnapshot = {
      leftContent: this.leftContent(),
      rightContent: this.rightContent(),
      leftPath: this.leftPath(),
      rightPath: this.rightPath(),
      leftDirty: this.leftDirty(),
      rightDirty: this.rightDirty(),
      mergeResult: this.mergeResult(),
      mergeOutputText: this.mergeOutputText(),
      conflictSideState: this.conflictSideState(),
      manualMergeEdited: this.manualMergeEdited(),
    };
    this.undoStack.update((prev) => [...prev.slice(-49), snap]);
    this.redoStack.set([]);
  }

  undoChange(): void {
    const stack = this.undoStack();
    if (stack.length === 0) return;
    const prev = stack[stack.length - 1];
    const current: CompareUndoSnapshot = {
      leftContent: this.leftContent(),
      rightContent: this.rightContent(),
      leftPath: this.leftPath(),
      rightPath: this.rightPath(),
      leftDirty: this.leftDirty(),
      rightDirty: this.rightDirty(),
      mergeResult: this.mergeResult(),
      mergeOutputText: this.mergeOutputText(),
      conflictSideState: this.conflictSideState(),
      manualMergeEdited: this.manualMergeEdited(),
    };
    this.undoStack.set(stack.slice(0, -1));
    this.redoStack.update((r) => [...r, current]);
    this.leftContent.set(prev.leftContent);
    this.rightContent.set(prev.rightContent);
    this.leftPath.set(prev.leftPath);
    this.rightPath.set(prev.rightPath);
    this.leftDirty.set(prev.leftDirty);
    this.rightDirty.set(prev.rightDirty);
    this.mergeResult.set(prev.mergeResult);
    this.mergeOutputText.set(prev.mergeOutputText);
    this.conflictSideState.set(prev.conflictSideState);
    this.manualMergeEdited.set(prev.manualMergeEdited);
    this.mergeOverwriteWarning.set(null);
  }

  redoChange(): void {
    const stack = this.redoStack();
    if (stack.length === 0) return;
    const next = stack[stack.length - 1];
    const current: CompareUndoSnapshot = {
      leftContent: this.leftContent(),
      rightContent: this.rightContent(),
      leftPath: this.leftPath(),
      rightPath: this.rightPath(),
      leftDirty: this.leftDirty(),
      rightDirty: this.rightDirty(),
      mergeResult: this.mergeResult(),
      mergeOutputText: this.mergeOutputText(),
      conflictSideState: this.conflictSideState(),
      manualMergeEdited: this.manualMergeEdited(),
    };
    this.redoStack.set(stack.slice(0, -1));
    this.undoStack.update((u) => [...u, current]);
    this.leftContent.set(next.leftContent);
    this.rightContent.set(next.rightContent);
    this.leftPath.set(next.leftPath);
    this.rightPath.set(next.rightPath);
    this.leftDirty.set(next.leftDirty);
    this.rightDirty.set(next.rightDirty);
    this.mergeResult.set(next.mergeResult);
    this.mergeOutputText.set(next.mergeOutputText);
    this.conflictSideState.set(next.conflictSideState);
    this.manualMergeEdited.set(next.manualMergeEdited);
    this.mergeOverwriteWarning.set(null);
  }

  toggleBasePane(): void {
    this.showBasePane.update((v) => !v);
  }

  readonly accessibleDiffAnnouncement = signal<string>('');

  nextDifference(): void {
    const count = this.hunkCount();
    if (count === 0) {
      this.accessibleDiffAnnouncement.set('No differences in current comparison.');
      return;
    }
    const next = (this.activeHunkIndex() + 1) % count;
    this.activeHunkIndex.set(next);
    this.scrollToHunk(next);
    this.announceCurrentDifference();
  }

  prevDifference(): void {
    const count = this.hunkCount();
    if (count === 0) {
      this.accessibleDiffAnnouncement.set('No differences in current comparison.');
      return;
    }
    const prev = (this.activeHunkIndex() - 1 + count) % count;
    this.activeHunkIndex.set(prev);
    this.scrollToHunk(prev);
    this.announceCurrentDifference();
  }

  announceCurrentDifference(): void {
    const result = this.diffResult();
    const count = this.hunkCount();
    if (!result || count === 0) {
      this.accessibleDiffAnnouncement.set('No differences in current comparison.');
      return;
    }
    const idx = Math.max(0, Math.min(this.activeHunkIndex(), count - 1));
    const hunk = result.hunks[idx];
    if (!hunk) return;
    const rows = result.rows.filter(
      (r) =>
        (r.leftLine !== null &&
          r.leftLine >= hunk.leftStart &&
          r.leftLine < hunk.leftStart + Math.max(1, hunk.leftCount)) ||
        (r.rightLine !== null &&
          r.rightLine >= hunk.rightStart &&
          r.rightLine < hunk.rightStart + Math.max(1, hunk.rightCount)),
    );
    const kind = hunk.leftCount === 0 ? 'added' : hunk.rightCount === 0 ? 'removed' : 'modified';
    const leftText = rows
      .filter((r) => r.leftText !== null && r.kind !== 'equal')
      .map((r) => r.leftText ?? '')
      .slice(0, 3)
      .join(' / ');
    const rightText = rows
      .filter((r) => r.rightText !== null && r.kind !== 'equal')
      .map((r) => r.rightText ?? '')
      .slice(0, 3)
      .join(' / ');
    const msg = `Change ${idx + 1} of ${count}: ${kind} at left line ${hunk.leftStart}, right line ${hunk.rightStart}. Original: ${leftText || 'empty'}. Modified: ${rightText || 'empty'}.`;
    this.accessibleDiffAnnouncement.set(msg);
  }

  onAlgorithmChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as DiffAlgorithm;
    this.options.update((prev) => ({ ...prev, algorithm: value }));
  }

  onWhitespaceChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as WhitespaceMode;
    this.options.update((prev) => ({ ...prev, whitespace: value }));
  }

  toggleCollapseUnchanged(): void {
    this.expandedSkipStarts.set(new Set());
    this.collapseUnchanged.update((v) => !v);
  }

  expandSkippedGap(rawStartIndex: number): void {
    this.expandedSkipStarts.update((prev) => {
      const next = new Set(prev);
      next.add(rawStartIndex);
      return next;
    });
  }

  emitRightApply(): void {
    const content = this.rightContent();
    this.rightDirty.set(false);
    this.rightApplyRequested.emit(content);
    const path = this.effectivePathForSide('right');
    if (path) {
      this.saveFileRequested.emit({ side: 'right', path, content });
    }
  }

  toggleOption(field: 'ignoreCase' | 'ignoreEol'): void {
    this.options.update((prev) => ({ ...prev, [field]: !prev[field] }));
  }

  toggleRawEditMode(): void {
    this.editingCell.set(null);
    this.rawEditMode.update((prev) => !prev);
  }

  swapSides(): void {
    this.pushUndoSnapshot();
    const currentLeft = this.leftContent();
    const currentRight = this.rightContent();
    const currentLeftPath = this.leftPath();
    const currentRightPath = this.rightPath();
    const currentLeftDirty = this.leftDirty();
    const currentRightDirty = this.rightDirty();
    this.leftContent.set(currentRight);
    this.rightContent.set(currentLeft);
    this.leftPath.set(currentRightPath);
    this.rightPath.set(currentLeftPath);
    this.leftDirty.set(currentRightDirty);
    this.rightDirty.set(currentLeftDirty);
    const labels = this.openedPairLabels();
    if (labels) {
      this.openedPairLabels.set({ left: labels.right, right: labels.left });
    } else {
      this.openedPairLabels.set({ left: this.rightLabel(), right: this.leftLabel() });
    }
  }

  closeOpenedFolderPair(): void {
    this.openedPairLabels.set(null);
    this.mode.set('folder');
  }

  onRawContentChange(side: 'left' | 'right', event: Event): void {
    const value = (event.target as HTMLTextAreaElement).value;
    const current = side === 'left' ? this.leftContent() : this.rightContent();
    if (value === current) {
      return;
    }
    this.pushUndoSnapshot();
    if (side === 'left') {
      this.leftContent.set(value);
      this.leftDirty.set(true);
    } else {
      this.rightContent.set(value);
      this.rightDirty.set(true);
    }
  }

  onPaneScroll(source: 'left' | 'right', event: Event): void {
    const el = event.target as HTMLDivElement;
    if (el.clientHeight > 0 && el.clientHeight !== this.viewportHeightPx()) {
      this.viewportHeightPx.set(el.clientHeight);
    }
    this.scrollTopPx.set(el.scrollTop);
    if (this.syncingScroll) {
      return;
    }
    this.syncingScroll = true;
    const other =
      source === 'left' ? this.rightPaneRef()?.nativeElement : this.leftPaneRef()?.nativeElement;
    if (other) {
      other.scrollTop = el.scrollTop;
      other.scrollLeft = el.scrollLeft;
    }
    const gutter = this.gutterPaneRef()?.nativeElement;
    if (gutter) {
      gutter.scrollTop = el.scrollTop;
    }
    const release = () => {
      this.syncingScroll = false;
      this.scrollUnlockFrame = null;
    };
    if (typeof requestAnimationFrame === 'function') {
      if (this.scrollUnlockFrame !== null) {
        cancelAnimationFrame(this.scrollUnlockFrame);
      }
      this.scrollUnlockFrame = requestAnimationFrame(release);
    } else {
      setTimeout(release, 0);
    }
  }

  onUnifiedScroll(event: Event): void {
    const el = event.target as HTMLDivElement;
    if (el.clientHeight > 0 && el.clientHeight !== this.viewportHeightPx()) {
      this.viewportHeightPx.set(el.clientHeight);
    }
    this.unifiedScrollTopPx.set(el.scrollTop);
  }

  isEditing(side: 'left' | 'right', lineNumber: number): boolean {
    const active = this.editingCell();
    return active !== null && active.side === side && active.lineNumber === lineNumber;
  }

  beginInlineEdit(side: 'left' | 'right', lineNumber: number, text: string): void {
    if ((side === 'left' && this.leftReadOnly()) || (side === 'right' && this.rightReadOnly())) {
      return;
    }
    this.editingCell.set({ side, lineNumber, draft: text });
    afterNextRender(
      () => {
        const inputEl = this.inlineEditInputRef()?.nativeElement;
        if (inputEl) {
          inputEl.focus();
          inputEl.select();
        }
      },
      { injector: this.injector },
    );
  }

  updateInlineDraft(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.editingCell.update((prev) => (prev ? { ...prev, draft: value } : null));
  }

  cancelInlineEdit(): void {
    this.editingCell.set(null);
  }

  commitInlineEdit(): void {
    const active = this.editingCell();
    if (!active) {
      return;
    }
    this.editingCell.set(null);
    const current = active.side === 'left' ? this.leftContent() : this.rightContent();
    const hasTrailingNewline = current.endsWith('\n');
    const eol = current.includes('\r\n') ? '\r\n' : '\n';
    const rawLines = current.length === 0 ? [] : current.replace(/\r\n/g, '\n').split('\n');
    if (hasTrailingNewline && rawLines.length > 0 && rawLines[rawLines.length - 1] === '') {
      rawLines.pop();
    }
    const idx = active.lineNumber - 1;
    if (idx < 0 || idx >= rawLines.length) {
      return;
    }
    if (rawLines[idx] === active.draft) {
      return;
    }
    this.pushUndoSnapshot();
    rawLines[idx] = active.draft;
    const next = `${rawLines.join(eol)}${hasTrailingNewline ? eol : ''}`;
    if (active.side === 'left') {
      this.leftContent.set(next);
      this.leftDirty.set(true);
    } else {
      this.rightContent.set(next);
      this.rightDirty.set(true);
    }
  }

  async applyHunkToRight(hunk: DiffHunk): Promise<void> {
    if (this.rightReadOnly()) {
      return;
    }
    this.pushUndoSnapshot();
    const updated = await this.backend.applyHunkToRight(
      this.leftContent(),
      this.rightContent(),
      hunk,
    );
    this.rightContent.set(updated);
    this.rightDirty.set(true);
  }

  async applyHunkToLeft(hunk: DiffHunk): Promise<void> {
    if (this.leftReadOnly()) {
      return;
    }
    this.pushUndoSnapshot();
    const updated = await this.backend.applyHunkToLeft(
      this.leftContent(),
      this.rightContent(),
      hunk,
    );
    this.leftContent.set(updated);
    this.leftDirty.set(true);
  }

  async requestMergeAiSuggestion(chunk: MergeChunk): Promise<void> {
    if (!this.aiAvailable()) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.aiDisabledHint());
      return;
    }
    const suggester = this.mergeAiSuggester();
    if (!suggester) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.aiDisabledHint());
      return;
    }
    this.mergeAiBusyChunkId.set(chunk.id);
    this.mergeAiError.set(null);
    this.mergeAiErrorChunkId.set(null);
    try {
      const suggestion = await suggester({
        filePath: this.mergeTargetPath() || this.leftPath() || 'merge-conflict',
        baseContent: chunk.baseLines.join('\n'),
        leftContent: chunk.leftLines.join('\n'),
        rightContent: chunk.rightLines.join('\n'),
      });
      // Strictly store as reviewable proposal — NEVER auto-apply to mergeResult!
      this.mergeAiSuggestions.update((map) => ({ ...map, [chunk.id]: suggestion }));
    } catch (err) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(
        err instanceof Error ? err.message : 'Failed to generate AI merge suggestion.',
      );
    } finally {
      this.mergeAiBusyChunkId.set(null);
    }
  }

  async applyMergeAiSuggestion(chunkId: number): Promise<void> {
    const sug = this.mergeAiSuggestions()[chunkId];
    if (!sug) {
      return;
    }
    const lines = sug.resolvedContent.length > 0 ? sug.resolvedContent.split('\n') : [];
    await this.resolveMergeChunk(chunkId, { kind: 'custom', lines });
    this.dismissMergeAiSuggestion(chunkId);
  }

  dismissMergeAiSuggestion(chunkId: number): void {
    this.mergeAiSuggestions.update((map) => {
      const next = { ...map };
      delete next[chunkId];
      return next;
    });
  }

  async resolveMergeChunk(
    chunkId: number,
    resolution: ConflictResolution,
    forceReplaceManual = false,
  ): Promise<void> {
    const prevResult = this.mergeResult();
    const prevChunk = prevResult.chunks.find((c) => c.id === chunkId);
    const updated = await this.backend.resolveConflict(prevResult, chunkId, resolution);
    const nextChunk = updated.chunks.find((c) => c.id === chunkId);

    const nextCheckboxState =
      resolution.kind === 'acceptLeft'
        ? { left: true, right: false }
        : resolution.kind === 'acceptRight'
          ? { left: false, right: true }
          : resolution.kind === 'acceptBoth'
            ? { left: true, right: true }
            : { left: false, right: false };

    if (this.manualMergeEdited() && !forceReplaceManual && prevChunk && nextChunk) {
      const patched = patchMergeOutputForChunk(
        this.mergeOutputText(),
        prevChunk,
        nextChunk,
        updated,
      );
      if (patched === null) {
        this.mergeOverwriteWarning.set({ chunkId, resolution });
        return;
      }
      this.pushUndoSnapshot();
      this.mergeResult.set(updated);
      this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
      this.mergeOutputText.set(patched);
      this.mergeOverwriteWarning.set(null);
      return;
    }

    this.pushUndoSnapshot();
    this.mergeResult.set(updated);
    this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
    const rendered = await this.backend.applyNonConflicting(updated);
    this.mergeOutputText.set(rendered);
    if (forceReplaceManual) {
      this.manualMergeEdited.set(false);
    }
    this.mergeOverwriteWarning.set(null);
  }

  async confirmOverwriteMergeWarning(): Promise<void> {
    const warn = this.mergeOverwriteWarning();
    if (!warn) return;
    await this.resolveMergeChunk(warn.chunkId, warn.resolution, true);
  }

  async applyAllNonConflicting(): Promise<void> {
    this.pushUndoSnapshot();
    const rendered = await this.backend.applyNonConflicting(this.mergeResult());
    this.mergeOutputText.set(rendered);
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
  }

  private readonly conflictSideState = signal<
    Readonly<Record<number, { readonly left: boolean; readonly right: boolean }>>
  >({});

  isConflictSideChecked(chunkId: number, side: 'left' | 'right'): boolean {
    const state = this.conflictSideState()[chunkId];
    return side === 'left' ? !!state?.left : !!state?.right;
  }

  toggleConflictSide(chunkId: number, side: 'left' | 'right'): void {
    const prev = this.conflictSideState()[chunkId] ?? { left: false, right: false };
    const next = {
      left: side === 'left' ? !prev.left : prev.left,
      right: side === 'right' ? !prev.right : prev.right,
    };
    const resolution: ConflictResolution =
      next.left && next.right
        ? { kind: 'acceptBoth' }
        : next.left
          ? { kind: 'acceptLeft' }
          : next.right
            ? { kind: 'acceptRight' }
            : { kind: 'acceptBase' };
    void this.resolveMergeChunk(chunkId, resolution);
  }

  async resolveAllConflicts(kind: 'acceptLeft' | 'acceptRight'): Promise<void> {
    const current = this.mergeResult();
    for (const chunk of current.chunks) {
      if (chunk.kind === 'conflict' && chunk.resolvedLines === null) {
        await this.resolveMergeChunk(chunk.id, { kind });
      }
    }
  }

  recomputeMerge(): void {
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    void this.computeMerge(this.baseContent(), this.mergeLeftContent(), this.mergeRightContent());
  }

  onMergeOutputInput(event: Event): void {
    this.manualMergeEdited.set(true);
    this.mergeOutputText.set((event.target as HTMLTextAreaElement).value);
  }

  async emitMergedOutput(): Promise<void> {
    const text = this.mergeOutputText();
    const targetPath = this.mergeTargetPath().trim();
    if (targetPath) {
      if (this.backend.saveTextFile) {
        await this.backend.saveTextFile(targetPath, text);
      }
      this.saveFileRequested.emit({ side: 'merged', path: targetPath, content: text });
      this.statusBanner.set(`Saved merged output to ${targetPath}`);
    }
    this.mergedOutput.emit(text);
  }

  onDirInput(side: 'left' | 'right', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    if (side === 'left') {
      this.leftDir.set(value);
    } else {
      this.rightDir.set(value);
    }
  }

  toggleFolderSha256(): void {
    this.folderUseSha256.update((prev) => !prev);
  }

  setFolderFilter(filter: DirDiffFilter): void {
    this.folderFilter.set(filter);
  }

  refreshFolderCompare(): void {
    void this.loadFolderEntries(
      this.leftDir(),
      this.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  async openSelectedFolderEntry(): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry || entry.isDir) {
      return;
    }
    await this.openFolderEntryInSideBySide(entry);
  }

  async openFolderEntryInSideBySide(entry: DirDiffEntry): Promise<void> {
    const pair = await this.backend.readFilePair(this.leftDir(), this.rightDir(), entry.relPath);
    this.openedPairLabels.set({ left: pair.leftLabel, right: pair.rightLabel });
    this.leftPath.set(pair.leftLabel);
    this.rightPath.set(pair.rightLabel);
    this.leftContent.set(pair.leftContent);
    this.rightContent.set(pair.rightContent);
    this.leftDirty.set(false);
    this.rightDirty.set(false);
    this.activeHunkIndex.set(0);
    this.mode.set('sideBySide');
    this.fileOpened.emit(pair);
  }

  async syncSelectedEntry(direction: 'leftToRight' | 'rightToLeft'): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry) {
      return;
    }
    if (direction === 'leftToRight') {
      await this.backend.syncEntryLeftToRight(this.leftDir(), this.rightDir(), entry.relPath);
    } else {
      await this.backend.syncEntryRightToLeft(this.leftDir(), this.rightDir(), entry.relPath);
    }
    await this.loadFolderEntries(
      this.leftDir(),
      this.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  private async recomputeDiff(left: string, right: string, opts: DiffOptions): Promise<void> {
    const seq = ++this.diffRequestSeq;
    const result = await this.backend.computeDiff(left, right, opts);
    if (seq !== this.diffRequestSeq) {
      return;
    }
    this.diffResult.set(result);
    if (result.hunks.length === 0) {
      this.activeHunkIndex.set(0);
    } else if (this.activeHunkIndex() >= result.hunks.length) {
      this.activeHunkIndex.set(result.hunks.length - 1);
    }
  }

  private async computeMerge(base: string, left: string, right: string): Promise<void> {
    const merged = await this.backend.mergeThreeWay(base, left, right);
    this.mergeResult.set(merged);
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    const rendered = await this.backend.applyNonConflicting(merged);
    this.mergeOutputText.set(rendered);
  }

  private async loadFolderEntries(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
  ): Promise<void> {
    if (!leftDir.trim() || !rightDir.trim()) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      return;
    }
    try {
      const entries = await this.backend.compareDirectories(leftDir, rightDir, useSha256, filter);
      this.folderEntries.set(entries);
      const current = this.selectedFolderEntry();
      if (current && !entries.some((e) => e.relPath === current.relPath)) {
        this.selectedFolderEntry.set(entries[0] ?? null);
      } else if (!current && entries.length > 0) {
        this.selectedFolderEntry.set(entries[0]);
      }
    } catch (err) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      this.statusBanner.set(err instanceof Error ? err.message : 'Failed to compare directories.');
    }
  }

  private findUnifiedRowIndexForHunk(hunkIndex: number): number {
    const items = this.displayedUnifiedLines();
    let blockIdx = -1;
    let inChangedBlock = false;
    for (let i = 0; i < items.length; i += 1) {
      const entry = items[i];
      const changed = entry.kind === 'line' && entry.line.kind !== 'equal';
      if (changed && !inChangedBlock) {
        blockIdx += 1;
        if (blockIdx === hunkIndex) {
          return i;
        }
        inChangedBlock = true;
      } else if (!changed) {
        inChangedBlock = false;
      }
    }
    return Math.max(0, this.hunkConnectors()[hunkIndex]?.startRowIndex ?? 0);
  }

  private scrollToHunk(hunkIndex: number): void {
    const connectors = this.hunkConnectors();
    const target = connectors[hunkIndex];
    if (!target) {
      return;
    }
    const sideTop = Math.max(0, (target.startRowIndex - 2) * ROW_HEIGHT_PX);
    const unifiedRowIndex = this.findUnifiedRowIndexForHunk(hunkIndex);
    const unifiedTop = Math.max(0, (unifiedRowIndex - 2) * ROW_HEIGHT_PX);

    this.scrollTopPx.set(sideTop);
    this.unifiedScrollTopPx.set(unifiedTop);
    const left = this.leftPaneRef()?.nativeElement;
    const right = this.rightPaneRef()?.nativeElement;
    const gutter = this.gutterPaneRef()?.nativeElement;
    if (left) {
      left.scrollTop = sideTop;
    }
    if (right) {
      right.scrollTop = sideTop;
    }
    if (gutter) {
      gutter.scrollTop = sideTop;
    }
    const unified = this.unifiedPaneRef()?.nativeElement;
    if (unified) {
      unified.scrollTop = unifiedTop;
    }
  }
}
