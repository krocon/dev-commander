import { Component, computed, input, output, signal } from '@angular/core';
import { StructureSymbol, SymbolKind, findActiveSymbolPath } from '@dev-commander/super-editor';

export type StructureSortMode = 'source' | 'alpha' | 'kind';

export interface FlatStructureRow {
  readonly key: string;
  readonly symbol: StructureSymbol;
  readonly depth: number;
  readonly hasChildren: boolean;
  readonly isExpanded: boolean;
  readonly isActive: boolean;
  readonly isInActivePath: boolean;
  readonly badge: string;
  readonly kindGroup: 'type' | 'callable' | 'member' | 'heading' | 'markup';
}

const KIND_ORDER: Record<SymbolKind, number> = {
  module: 0,
  class: 1,
  interface: 2,
  struct: 3,
  enum: 4,
  trait: 5,
  impl: 6,
  function: 7,
  method: 8,
  property: 9,
  field: 10,
  constant: 11,
  variable: 12,
  table: 13,
  query: 14,
  selector: 15,
  tag: 16,
  key: 17,
  heading: 18,
};

const KIND_BADGE: Record<SymbolKind, string> = {
  module: 'M',
  class: 'C',
  interface: 'I',
  struct: 'S',
  enum: 'E',
  trait: 'T',
  impl: 'Im',
  function: 'f',
  method: 'm',
  property: 'p',
  field: 'v',
  constant: 'K',
  variable: 'v',
  selector: '#',
  table: 'Tb',
  query: 'Q',
  tag: '<>',
  key: '{}',
  heading: 'H',
};

function kindGroupFor(kind: SymbolKind): FlatStructureRow['kindGroup'] {
  switch (kind) {
    case 'module':
    case 'class':
    case 'interface':
    case 'struct':
    case 'enum':
    case 'trait':
    case 'impl':
      return 'type';
    case 'function':
    case 'method':
    case 'query':
      return 'callable';
    case 'heading':
      return 'heading';
    case 'tag':
    case 'selector':
      return 'markup';
    default:
      return 'member';
  }
}

function symbolKey(symbol: StructureSymbol, parentKey: string, index: number): string {
  return `${parentKey}/${symbol.kind}:${symbol.name}:${symbol.startLine}:${index}`;
}

function sortSymbols(
  items: readonly StructureSymbol[],
  mode: StructureSortMode,
): StructureSymbol[] {
  const copy = [...items];
  if (mode === 'alpha') {
    copy.sort((a, b) => a.name.localeCompare(b.name) || a.startLine - b.startLine);
  } else if (mode === 'kind') {
    copy.sort(
      (a, b) =>
        KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
        a.name.localeCompare(b.name) ||
        a.startLine - b.startLine,
    );
  } else {
    copy.sort((a, b) => a.startLine - b.startLine || a.endLine - b.endLine);
  }
  return copy;
}

function filterSymbolTree(items: readonly StructureSymbol[], query: string): StructureSymbol[] {
  if (!query) {
    return [...items];
  }
  const filtered: StructureSymbol[] = [];
  for (const item of items) {
    const matchingChildren = filterSymbolTree(item.children, query);
    const matchesSelf =
      item.name.toLowerCase().includes(query) ||
      (item.signature?.toLowerCase().includes(query) ?? false) ||
      item.kind.toLowerCase().includes(query);
    if (matchesSelf || matchingChildren.length > 0) {
      filtered.push({
        ...item,
        children: matchingChildren,
      });
    }
  }
  return filtered;
}

function collectExpandableKeys(
  items: readonly StructureSymbol[],
  parentKey: string,
  out: Set<string>,
): void {
  items.forEach((item, index) => {
    const key = symbolKey(item, parentKey, index);
    if (item.children.length > 0) {
      out.add(key);
      collectExpandableKeys(item.children, key, out);
    }
  });
}

@Component({
  selector: 'dc-structure-panel',
  host: {
    class: 'dc-structure-panel-host',
  },
  template: `
    <section class="dc-structure" aria-label="Structure outline">
      <header class="dc-structure-header">
        <div class="dc-structure-title-group">
          <span class="dc-structure-title">Structure</span>
          @if (fileName()) {
            <span class="dc-structure-file" [title]="fileName()">{{ fileName() }}</span>
          }
        </div>
        <div class="dc-structure-actions" role="toolbar" aria-label="Structure view controls">
          <button
            type="button"
            class="dc-tool-btn"
            [class.active]="sortMode() === 'source'"
            [attr.aria-pressed]="sortMode() === 'source'"
            title="Sort by source order"
            aria-label="Sort by source order"
            (click)="setSortMode('source')"
          >
            Src
          </button>
          <button
            type="button"
            class="dc-tool-btn"
            [class.active]="sortMode() === 'alpha'"
            [attr.aria-pressed]="sortMode() === 'alpha'"
            title="Sort alphabetically"
            aria-label="Sort alphabetically"
            (click)="setSortMode('alpha')"
          >
            A-Z
          </button>
          <button
            type="button"
            class="dc-tool-btn"
            [class.active]="sortMode() === 'kind'"
            [attr.aria-pressed]="sortMode() === 'kind'"
            title="Sort by symbol kind"
            aria-label="Sort by symbol kind"
            (click)="setSortMode('kind')"
          >
            Kind
          </button>
          <button
            type="button"
            class="dc-tool-btn"
            title="Expand all nodes"
            aria-label="Expand all nodes"
            (click)="expandAll()"
          >
            +
          </button>
          <button
            type="button"
            class="dc-tool-btn"
            title="Collapse all nodes"
            aria-label="Collapse all nodes"
            (click)="collapseAll()"
          >
            -
          </button>
        </div>
      </header>

      <div class="dc-structure-filter">
        <input
          type="search"
          class="dc-filter-input"
          placeholder="Filter symbols..."
          aria-label="Filter structure symbols"
          [value]="filterQuery()"
          (input)="onFilterInput($event)"
          (keydown.escape)="clearFilter()"
        />
        @if (filterQuery()) {
          <button
            type="button"
            class="dc-filter-clear"
            aria-label="Clear symbol filter"
            (click)="clearFilter()"
          >
            x
          </button>
        }
        <span class="dc-filter-count" aria-live="polite">{{ rows().length }}</span>
      </div>

      <div class="dc-structure-body" role="tree" aria-label="Document symbols">
        @if (rows().length === 0) {
          <div class="dc-structure-empty">
            @if (filterQuery()) {
              No symbols match "{{ filterQuery() }}".
            } @else {
              No structure symbols available for this file.
            }
          </div>
        } @else {
          @for (row of rows(); track row.key) {
            <div
              class="dc-structure-row"
              role="treeitem"
              [class.active]="row.isActive"
              [class.active-ancestor]="row.isInActivePath && !row.isActive"
              [attr.aria-level]="row.depth + 1"
              [attr.aria-selected]="row.isActive"
              [attr.aria-expanded]="row.hasChildren ? row.isExpanded : null"
              [style.padding-left.px]="row.depth * 14 + 6"
            >
              @if (row.hasChildren) {
                <button
                  type="button"
                  class="dc-chevron-btn"
                  [attr.aria-label]="(row.isExpanded ? 'Collapse ' : 'Expand ') + row.symbol.name"
                  (click)="toggleNode(row.key)"
                >
                  {{ row.isExpanded ? 'v' : '>' }}
                </button>
              } @else {
                <span class="dc-chevron-spacer" aria-hidden="true"></span>
              }

              <button
                type="button"
                class="dc-symbol-btn"
                [title]="row.symbol.name + ' (line ' + row.symbol.startLine + ')'"
                (click)="selectSymbol(row.symbol)"
              >
                <span
                  class="dc-kind-badge"
                  [class.kind-type]="row.kindGroup === 'type'"
                  [class.kind-callable]="row.kindGroup === 'callable'"
                  [class.kind-heading]="row.kindGroup === 'heading'"
                  [class.kind-markup]="row.kindGroup === 'markup'"
                  [class.kind-member]="row.kindGroup === 'member'"
                  aria-hidden="true"
                >
                  {{ row.badge }}
                </span>
                <span class="dc-symbol-name">{{ row.symbol.name }}</span>
                @if (row.symbol.signature) {
                  <span class="dc-symbol-sig">{{ row.symbol.signature }}</span>
                }
                <span class="dc-symbol-line">:{{ row.symbol.startLine }}</span>
              </button>
            </div>
          }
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
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
    }

    .dc-structure {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      background: var(--dc-bg-toolwindow);
      border-top: 1px solid var(--dc-border-subtle);
    }

    .dc-structure-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 6px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-structure-title-group {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      overflow: hidden;
    }

    .dc-structure-title {
      font-weight: 600;
      font-size: 12px;
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .dc-structure-file {
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-structure-actions {
      display: inline-flex;
      align-items: center;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-tool-btn {
      height: 22px;
      padding: 0 5px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-tool-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-tool-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }

    .dc-tool-btn:focus-visible,
    .dc-chevron-btn:focus-visible,
    .dc-symbol-btn:focus-visible,
    .dc-filter-clear:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-structure-filter {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 4px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-filter-input {
      flex: 1 1 auto;
      min-width: 0;
      height: 24px;
      padding: 2px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      font-family: var(--dc-font-ui);
    }

    .dc-filter-input:focus {
      outline: none;
      border-color: var(--dc-accent);
      box-shadow: var(--dc-focus-ring);
    }

    .dc-filter-clear {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .dc-filter-clear:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-filter-count {
      font-size: 11px;
      color: var(--dc-text-muted);
      min-width: 20px;
      text-align: right;
      font-family: var(--dc-font-mono);
    }

    .dc-structure-body {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      padding: 4px 0;
    }

    .dc-structure-empty {
      padding: 16px 12px;
      font-size: 12px;
      color: var(--dc-text-muted);
      text-align: center;
    }

    .dc-structure-row {
      display: flex;
      align-items: center;
      gap: 2px;
      min-height: 24px;
      padding-right: 8px;
      border-left: 2px solid transparent;
    }

    .dc-structure-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-structure-row.active {
      background: var(--dc-bg-selected);
      border-left-color: var(--dc-accent);
    }

    .dc-structure-row.active-ancestor {
      border-left-color: var(--dc-border);
    }

    .dc-chevron-btn {
      width: 16px;
      height: 18px;
      padding: 0;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-chevron-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-chevron-spacer {
      width: 16px;
      flex-shrink: 0;
    }

    .dc-symbol-btn {
      flex: 1 1 auto;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 2px 4px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: inherit;
      text-align: left;
      cursor: pointer;
      font-family: var(--dc-font-ui);
      font-size: 12px;
    }

    .dc-kind-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 18px;
      height: 16px;
      padding: 0 3px;
      border-radius: var(--dc-radius-sm);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-kind-badge.kind-type {
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-kind-badge.kind-callable {
      color: var(--dc-success);
      border-color: var(--dc-success);
    }

    .dc-kind-badge.kind-heading {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
    }

    .dc-kind-badge.kind-markup {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-symbol-name {
      font-weight: 500;
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-symbol-sig {
      font-size: 11px;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      flex: 0 1 auto;
    }

    .dc-symbol-line {
      margin-left: auto;
      padding-left: 6px;
      font-size: 11px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }
  `,
})
export class StructurePanelComponent {
  readonly symbols = input<readonly StructureSymbol[]>([]);
  readonly activeLine = input<number>(1);
  readonly fileName = input<string>('');

  readonly symbolSelected = output<StructureSymbol>();

  readonly filterQuery = signal<string>('');
  readonly sortMode = signal<StructureSortMode>('source');
  private readonly collapsedKeys = signal<ReadonlySet<string>>(new Set());

  readonly activePath = computed(() => findActiveSymbolPath(this.symbols(), this.activeLine()));

  readonly activeSymbol = computed<StructureSymbol | null>(() => {
    const path = this.activePath();
    return path.length > 0 ? (path[path.length - 1] ?? null) : null;
  });

  readonly rows = computed<readonly FlatStructureRow[]>(() => {
    const query = this.filterQuery().trim().toLowerCase();
    const mode = this.sortMode();
    const collapsed = this.collapsedKeys();
    const path = this.activePath();
    const activeLeaf = this.activeSymbol();

    const activePathSet = new Set(path);
    const filtered = filterSymbolTree(this.symbols(), query);
    const result: FlatStructureRow[] = [];

    const visit = (items: readonly StructureSymbol[], depth: number, parentKey: string): void => {
      const sorted = sortSymbols(items, mode);
      sorted.forEach((symbol, index) => {
        const key = symbolKey(symbol, parentKey, index);
        const hasChildren = symbol.children.length > 0;
        const isExpanded = Boolean(query) || !collapsed.has(key);
        const isActive =
          activeLeaf !== null &&
          symbol.name === activeLeaf.name &&
          symbol.startLine === activeLeaf.startLine &&
          symbol.kind === activeLeaf.kind;
        const isInActivePath = Array.from(activePathSet).some(
          (item) =>
            item.name === symbol.name &&
            item.startLine === symbol.startLine &&
            item.kind === symbol.kind,
        );

        result.push({
          key,
          symbol,
          depth,
          hasChildren,
          isExpanded,
          isActive,
          isInActivePath,
          badge: KIND_BADGE[symbol.kind],
          kindGroup: kindGroupFor(symbol.kind),
        });

        if (hasChildren && isExpanded) {
          visit(symbol.children, depth + 1, key);
        }
      });
    };

    visit(filtered, 0, 'root');
    return result;
  });

  setSortMode(mode: StructureSortMode): void {
    this.sortMode.set(mode);
  }

  onFilterInput(event: Event): void {
    const target = event.target;
    if (target instanceof HTMLInputElement) {
      this.filterQuery.set(target.value);
    }
  }

  clearFilter(): void {
    this.filterQuery.set('');
  }

  toggleNode(key: string): void {
    this.collapsedKeys.update((prev) => {
      const next = new Set(prev);
      if (next.has(key)) {
        next.delete(key);
      } else {
        next.add(key);
      }
      return next;
    });
  }

  expandAll(): void {
    this.collapsedKeys.set(new Set());
  }

  collapseAll(): void {
    const allExpandable = new Set<string>();
    collectExpandableKeys(this.symbols(), 'root', allExpandable);
    this.collapsedKeys.set(allExpandable);
  }

  selectSymbol(symbol: StructureSymbol): void {
    this.symbolSelected.emit(symbol);
  }
}
