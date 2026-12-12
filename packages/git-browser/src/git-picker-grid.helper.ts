import { Signal, effect, signal, untracked } from '@angular/core';
import {
  AreaIdent,
  AreaModelIf,
  CellRange,
  CellRendererIf,
  GeMouseEvent,
  RendererCleanupFnType,
  SelectionModel,
  TableApi,
  TableOptions,
} from '@guiexpert/table';

const PAGE_STEP = 10;

/**
 * Compact row heights of the picker grids. GuiExpert measures rows with the heights of the
 * table model (since 1.1.107), so they go into `TableFactory.createTableModel` as well as into
 * the table options.
 */
export const GIT_PICKER_ROW_HEIGHTS = { header: 26, body: 25, footer: 0 } as const;

/** `2026-12-04T16:10:00+01:00` -> `2026-12-04 16:10` (stable, independent of the UI locale). */
export function formatGitTimestamp(iso: string): string {
  return iso ? iso.replace('T', ' ').slice(0, 16) : '';
}

/** Last path segment of a repository-relative path. */
export function gitFileName(path: string): string {
  const clean = path.replace(/\\/g, '/').replace(/\/+$/, '');
  return clean.slice(clean.lastIndexOf('/') + 1);
}

export function gitErrorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export type GitBadgeTone = 'accent' | 'added' | 'removed' | 'modified';

const BADGE_COLORS: Readonly<Record<GitBadgeTone, readonly [background: string, color: string]>> = {
  accent: ['var(--dc-accent)', 'var(--dc-accent-fg)'],
  added: ['var(--ed-diff-added)', 'var(--dc-success)'],
  removed: ['var(--ed-diff-removed)', 'var(--dc-danger)'],
  modified: ['var(--ed-diff-modified)', 'var(--dc-accent)'],
};

/** Renders a cell value as a small badge (`HEAD`, `M`, `A`, ...); empty values stay empty. */
export class GitBadgeCellRenderer implements CellRendererIf {
  constructor(private readonly toneOf: (value: string) => GitBadgeTone) {}

  render(
    cellDiv: HTMLDivElement,
    _rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    _areaModel: AreaModelIf,
    cellValue: unknown,
  ): RendererCleanupFnType | undefined {
    const text = typeof cellValue === 'string' ? cellValue : '';
    if (!text) {
      cellDiv.replaceChildren();
      return undefined;
    }
    const [background, color] = BADGE_COLORS[this.toneOf(text)];
    const wrap = document.createElement('div');
    wrap.style.display = 'flex';
    wrap.style.alignItems = 'center';
    wrap.style.height = '100%';
    wrap.style.paddingLeft = '6px';
    const badge = document.createElement('span');
    badge.textContent = text;
    badge.className = 'dc-gpk-badge';
    badge.style.display = 'inline-flex';
    badge.style.alignItems = 'center';
    badge.style.justifyContent = 'center';
    badge.style.minWidth = '18px';
    badge.style.height = '17px';
    badge.style.padding = '0 5px';
    badge.style.boxSizing = 'border-box';
    badge.style.borderRadius = '4px';
    badge.style.fontSize = '11px';
    badge.style.fontWeight = '700';
    badge.style.background = background;
    badge.style.color = color;
    wrap.appendChild(badge);
    cellDiv.replaceChildren(wrap);
    return undefined;
  }
}

/**
 * Single-row selection for a `<dc-data-grid>` inside a picker dialog.
 *
 * GuiExpert rebuilds the table for every new model, and every filter input creates one, so the
 * selection lives here and is written back into the table after each rebuild. The dialog body
 * handles the keys for both the search field and the grid; the table's own key actions are
 * switched off (`shortcutActionsDisabled`), otherwise one key press would be handled twice.
 *
 * Must be created in an injection context (it registers effects).
 */
export class GitPickerGrid<T> {
  readonly api = signal<TableApi | undefined>(undefined);
  readonly selectedIndex = signal<number>(0);
  private readonly selection = new SelectionModel('row', 'single');

  /** Stable object: a new options object would rebuild the table (GuiExpert `llms.txt`, R2). */
  readonly options: Partial<TableOptions> = {
    defaultRowHeights: GIT_PICKER_ROW_HEIGHTS,
    horizontalBorderVisible: false,
    verticalBorderVisible: false,
    shortcutActionsDisabled: true,
    focusFrame: 'never',
    getSelectionModel: () => this.selection,
  };

  /**
   * @param activate called for Enter, the confirm button and a double click
   * @param activateOnClick a single click activates the row as well (lists that open a preview)
   */
  constructor(
    private readonly rows: Signal<readonly T[]>,
    private readonly activate: (row: T) => void,
    private readonly activateOnClick = false,
  ) {
    effect(() => {
      const last = Math.max(this.rows().length - 1, 0);
      untracked(() => this.selectedIndex.update((index) => Math.min(Math.max(index, 0), last)));
    });
    effect((onCleanup) => {
      const api = this.api();
      if (!api) {
        return;
      }
      onCleanup(api.subscribe({ onMouseClicked: (evt) => this.onMouseClicked(evt) }));
    });
    effect(() => {
      const api = this.api();
      const index = this.selectedIndex();
      // Reading the rows themselves (not only their count) re-applies the selection whenever
      // the list was replaced, even by one of the same length.
      if (!api || this.rows().length === 0) {
        return;
      }
      this.selection.clear();
      this.selection.addSelection(CellRange.singleRow(index));
      api.repaint();
      api.ensureRowIsVisible(index);
    });
  }

  selected(): T | undefined {
    return this.rows()[this.selectedIndex()];
  }

  select(index: number): void {
    const last = this.rows().length - 1;
    if (last >= 0) {
      this.selectedIndex.set(Math.min(Math.max(index, 0), last));
    }
  }

  /** Activates the selected row (Enter, the confirm button). */
  confirm(): void {
    const row = this.selected();
    if (row !== undefined) {
      this.activate(row);
    }
  }

  /**
   * Arrow/Page keys move the selection, Enter confirms it. Home/End stay with a text field and
   * Enter stays with a focused button.
   */
  onKeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    const tag = event.target instanceof HTMLElement ? event.target.tagName : '';
    const index = this.selectedIndex();
    let next: number;
    switch (event.key) {
      case 'ArrowDown':
        next = index + 1;
        break;
      case 'ArrowUp':
        next = index - 1;
        break;
      case 'PageDown':
        next = index + PAGE_STEP;
        break;
      case 'PageUp':
        next = index - PAGE_STEP;
        break;
      case 'Home':
      case 'End':
        if (tag === 'INPUT') {
          return;
        }
        next = event.key === 'Home' ? 0 : this.rows().length - 1;
        break;
      case 'Enter':
        if (tag === 'BUTTON' || this.rows().length === 0) {
          return;
        }
        event.preventDefault();
        this.confirm();
        return;
      default:
        return;
    }
    if (this.rows().length === 0) {
      return;
    }
    event.preventDefault();
    this.select(next);
  }

  /** Handles a click reported by the table: selects the row, a double click confirms it. */
  onMouseClicked(evt: Pick<GeMouseEvent, 'areaIdent' | 'rowIndex' | 'clickCount'>): void {
    if (evt.areaIdent !== 'body' || evt.rowIndex < 0 || evt.rowIndex >= this.rows().length) {
      return;
    }
    this.select(evt.rowIndex);
    // With `activateOnClick` the first click of a double click already activated the row.
    if (this.activateOnClick ? evt.clickCount === 1 : evt.clickCount === 2) {
      this.confirm();
    }
  }
}

/** Styles shared by the Git picker dialogs (revision, branch/tag, directory diff). */
export const GIT_PICKER_STYLES = `
  .dc-gpk-body {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    font-size: 13px;
    color: var(--dc-text);
  }

  .dc-gpk-target {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .dc-gpk-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .dc-gpk-search {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 220px;
    min-width: 0;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--dc-border);
    border-radius: var(--dc-radius-sm);
    background: var(--dc-bg-control);
  }

  .dc-gpk-search:focus-within {
    box-shadow: var(--dc-focus-ring);
  }

  .dc-gpk-input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--dc-text);
    font: inherit;
  }

  .dc-gpk-grid {
    height: 300px;
    min-height: 0;
    overflow: hidden;
    border: 1px solid var(--dc-border-subtle);
    border-radius: var(--dc-radius-sm);
    background: var(--dc-bg-surface);
  }

  .dc-gpk-grid:focus-within,
  .dc-gpk-body:focus-visible > .dc-gpk-grid {
    box-shadow: var(--dc-focus-ring);
  }

  .dc-gpk-body:focus {
    outline: none;
  }

  .dc-gpk-state {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    margin: 0;
    padding: 16px;
    box-sizing: border-box;
    color: var(--dc-text-muted);
    text-align: center;
    overflow-wrap: anywhere;
  }

  .dc-gpk-state-error {
    color: var(--dc-danger);
  }

  .dc-gpk-hint {
    margin: 0;
    font-size: 11px;
    color: var(--dc-text-muted);
  }

  .dc-gpk-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .dc-gpk-btn {
    padding: 5px 14px;
    border: 1px solid var(--dc-border);
    border-radius: var(--dc-radius-sm);
    background: var(--dc-bg-control);
    color: var(--dc-text);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }

  .dc-gpk-btn:hover:not(:disabled) {
    background: var(--dc-bg-control-hover);
  }

  .dc-gpk-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .dc-gpk-btn-primary {
    border-color: var(--dc-accent);
    background: var(--dc-accent);
    color: var(--dc-accent-fg);
    font-weight: 600;
  }

  .dc-gpk-btn-primary:hover:not(:disabled) {
    background: var(--dc-accent);
    opacity: 0.9;
  }

  .dc-gpk-btn:focus-visible {
    outline: none;
    box-shadow: var(--dc-focus-ring);
  }
`;
