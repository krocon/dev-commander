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
import { ModalDialogComponent } from '@dev-commander/ui-kit';
import { LspService, fileUriToPath, formatDiagnosticRelativePath } from '../lsp/lsp.service';
import {
  SearchReplaceService,
  WorkspaceFileEntry,
  WorkspaceSymbolEntry,
} from './search-replace.service';

function mapLspSymbolKind(kind: number): WorkspaceSymbolEntry['kind'] {
  switch (kind) {
    case 5:
      return 'class';
    case 6:
    case 9:
      return 'method';
    case 10:
      return 'enum';
    case 11:
      return 'interface';
    case 12:
      return 'function';
    case 13:
    case 14:
      return 'const';
    case 23:
      return 'struct';
    default:
      return 'function';
  }
}

export type QuickNavMode = 'file' | 'symbol' | 'line' | 'recent';

export interface QuickNavTarget {
  readonly mode: QuickNavMode;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
}

interface QuickNavRow {
  readonly id: string;
  readonly badge: string;
  readonly title: string;
  readonly detail: string;
  readonly target: QuickNavTarget;
}

export function parseLineColumnInput(
  raw: string,
): { readonly line: number; readonly column: number } | null {
  const cleaned = raw.trim().replace(/^:/, '');
  if (!cleaned) {
    return null;
  }
  const match = /^(\d+)(?::(\d+))?$/.exec(cleaned);
  if (!match) {
    return null;
  }
  const line = Number.parseInt(match[1], 10);
  const column = match[2] ? Number.parseInt(match[2], 10) : 1;
  if (!Number.isFinite(line) || line < 1 || !Number.isFinite(column) || column < 1) {
    return null;
  }
  return { line, column };
}

@Component({
  selector: 'dc-quick-nav',
  imports: [ModalDialogComponent],
  template: `
    <dc-modal-dialog [open]="open()" [title]="dialogTitle()" width="600px" (closed)="close()">
      <div class="dc-quick-nav" (keydown)="onKeydown($event)">
        <div class="dc-quick-nav-tabs" role="tablist" aria-label="Navigation mode">
          @for (tab of tabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-nav-tab"
              [class.active]="mode() === tab.id"
              [attr.aria-selected]="mode() === tab.id"
              (click)="setMode(tab.id)"
            >
              <span>{{ tab.label }}</span>
              <kbd class="dc-nav-kbd">{{ tab.shortcut }}</kbd>
            </button>
          }
        </div>

        <div class="dc-quick-nav-input-row">
          <input
            #navInput
            type="search"
            class="dc-quick-nav-input"
            autofocus
            data-autofocus="true"
            [placeholder]="inputPlaceholder()"
            [attr.aria-label]="dialogTitle()"
            [value]="query()"
            (input)="onQueryInput($event)"
          />
          @if (mode() === 'recent') {
            <div class="dc-history-controls">
              <button
                type="button"
                class="dc-nav-action-btn"
                [disabled]="!searchService.canGoBack()"
                (click)="goHistory('back')"
              >
                Back
              </button>
              <button
                type="button"
                class="dc-nav-action-btn"
                [disabled]="!searchService.canGoForward()"
                (click)="goHistory('forward')"
              >
                Forward
              </button>
            </div>
          }
        </div>

        <div #resultList class="dc-quick-nav-list" role="listbox" [attr.aria-label]="dialogTitle()">
          @for (row of rows(); track row.id; let idx = $index) {
            <button
              type="button"
              role="option"
              class="dc-quick-nav-item"
              [attr.data-nav-index]="idx"
              [class.selected]="selectedIndex() === idx"
              [attr.aria-selected]="selectedIndex() === idx"
              (mouseenter)="selectedIndex.set(idx)"
              (click)="selectRow(row)"
            >
              <span class="dc-quick-nav-badge">{{ row.badge }}</span>
              <span class="dc-quick-nav-title">{{ row.title }}</span>
              <span class="dc-quick-nav-detail">{{ row.detail }}</span>
            </button>
          } @empty {
            <div class="dc-quick-nav-empty">{{ emptyMessage() }}</div>
          }
        </div>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-quick-nav {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: var(--dc-font-ui);
    }

    .dc-quick-nav-tabs {
      display: flex;
      gap: 4px;
      flex-wrap: wrap;
    }

    .dc-nav-tab {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-nav-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-nav-kbd {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-quick-nav-input-row {
      display: flex;
      gap: 6px;
      align-items: center;
    }

    .dc-quick-nav-input {
      flex: 1;
      padding: 7px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 13px;
    }

    .dc-quick-nav-input:focus-visible,
    .dc-nav-tab:focus-visible,
    .dc-nav-action-btn:focus-visible,
    .dc-quick-nav-item:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-history-controls {
      display: flex;
      gap: 4px;
    }

    .dc-nav-action-btn {
      height: 30px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-nav-action-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-quick-nav-list {
      display: flex;
      flex-direction: column;
      gap: 2px;
      max-height: 320px;
      overflow-y: auto;
    }

    .dc-quick-nav-item {
      display: flex;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 7px 9px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-quick-nav-item:hover {
      background: var(--dc-bg-hover);
    }

    .dc-quick-nav-item.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-quick-nav-badge {
      min-width: 44px;
      padding: 1px 5px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 700;
      text-align: center;
      text-transform: uppercase;
      flex-shrink: 0;
    }

    .dc-quick-nav-title {
      font-weight: 600;
      font-size: 12px;
      white-space: nowrap;
    }

    .dc-quick-nav-detail {
      flex: 1;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      text-align: right;
    }

    .dc-quick-nav-empty {
      padding: 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class QuickNavComponent {
  readonly searchService = inject(SearchReplaceService);
  private readonly lspService = inject(LspService, { optional: true });

  readonly open = input<boolean>(false);
  readonly mode = model<QuickNavMode>('file');
  readonly activeFilePath = input<string>('/workspace/dev-commander/apps/ide/src/app/app.ts');
  readonly activeRelPath = input<string>('apps/ide/src/app/app.ts');

  readonly navigate = output<QuickNavTarget>();
  readonly closed = output<void>();

  readonly query = signal<string>('');
  readonly selectedIndex = signal<number>(0);

  private readonly navInputRef = viewChild<ElementRef<HTMLInputElement>>('navInput');
  private readonly resultListRef = viewChild<ElementRef<HTMLElement>>('resultList');
  private readonly fileEntries = signal<readonly WorkspaceFileEntry[]>([]);
  private readonly symbolEntries = signal<readonly WorkspaceSymbolEntry[]>([]);

  readonly tabs: readonly {
    readonly id: QuickNavMode;
    readonly label: string;
    readonly shortcut: string;
  }[] = [
    { id: 'file', label: 'Go to File', shortcut: 'Shift+Cmd+O' },
    { id: 'symbol', label: 'Go to Symbol', shortcut: 'Opt+Cmd+O' },
    { id: 'line', label: 'Go to Line:Col', shortcut: 'Cmd+L' },
    { id: 'recent', label: 'Recent Files', shortcut: 'Cmd+E' },
  ];

  readonly dialogTitle = computed<string>(() => {
    switch (this.mode()) {
      case 'file':
        return 'Go to File';
      case 'symbol':
        return 'Go to Symbol';
      case 'line':
        return 'Go to Line:Col';
      case 'recent':
        return 'Recent Files';
    }
  });

  readonly inputPlaceholder = computed<string>(() => {
    switch (this.mode()) {
      case 'file':
        return 'Type file name or path fragment...';
      case 'symbol':
        return 'Type class, function, struct, or method name...';
      case 'line':
        return 'Enter line or line:column (e.g. 42 or 42:8)...';
      case 'recent':
        return 'Filter recently opened files...';
    }
  });

  readonly rows = computed<readonly QuickNavRow[]>(() => {
    const activeMode = this.mode();
    const q = this.query().trim().toLowerCase();

    if (activeMode === 'file') {
      return this.fileEntries().map((entry) => ({
        id: `file-${entry.filePath}`,
        badge: 'FILE',
        title: entry.fileName,
        detail: entry.relPath,
        target: {
          mode: 'file',
          filePath: entry.filePath,
          relPath: entry.relPath,
          line: 1,
          column: 1,
        },
      }));
    }

    if (activeMode === 'symbol') {
      return this.symbolEntries().map((sym) => ({
        id: `sym-${sym.id}`,
        badge: sym.kind.slice(0, 4),
        title: sym.containerName ? `${sym.containerName}.${sym.name}` : sym.name,
        detail: `${sym.relPath}:${sym.line}`,
        target: {
          mode: 'symbol',
          filePath: sym.filePath,
          relPath: sym.relPath,
          line: sym.line,
          column: sym.column,
        },
      }));
    }

    if (activeMode === 'line') {
      const parsed = parseLineColumnInput(this.query());
      if (!parsed) {
        return [];
      }
      return [
        {
          id: `line-${parsed.line}-${parsed.column}`,
          badge: 'LINE',
          title: `Jump to line ${parsed.line}, column ${parsed.column}`,
          detail: this.activeRelPath(),
          target: {
            mode: 'line',
            filePath: this.activeFilePath(),
            relPath: this.activeRelPath(),
            line: parsed.line,
            column: parsed.column,
          },
        },
      ];
    }

    return this.searchService
      .recentFiles()
      .filter(
        (item) =>
          !q || item.fileName.toLowerCase().includes(q) || item.relPath.toLowerCase().includes(q),
      )
      .map((item) => ({
        id: `recent-${item.filePath}`,
        badge: 'RECENT',
        title: item.fileName,
        detail: item.relPath,
        target: {
          mode: 'recent',
          filePath: item.filePath,
          relPath: item.relPath,
          line: 1,
          column: 1,
        },
      }));
  });

  readonly emptyMessage = computed<string>(() => {
    if (this.mode() === 'line') {
      return 'Enter a positive line number such as 24 or 24:10.';
    }
    return `No matches for "${this.query()}"`;
  });

  private filesRequestSeq = 0;
  private symbolsRequestSeq = 0;

  constructor() {
    effect(() => {
      const isOpen = this.open();
      if (isOpen) {
        queueMicrotask(() => {
          const el = this.navInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      const isOpen = this.open();
      const currentMode = this.mode();
      const q = this.query();
      // Re-query whenever the active workspace root changes.
      this.searchService.workspaceRoot();
      if (!isOpen) {
        return;
      }
      if (currentMode === 'file') {
        void this.refreshFiles(q);
      } else if (currentMode === 'symbol') {
        void this.refreshSymbols(q);
      }
    });
  }

  setMode(nextMode: QuickNavMode): void {
    this.mode.set(nextMode);
    this.selectedIndex.set(0);
  }

  onQueryInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.query.set(inputEl.value);
    this.selectedIndex.set(0);
  }

  onKeydown(event: KeyboardEvent): void {
    const list = this.rows();
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      if (list.length > 0) {
        const next = (this.selectedIndex() + 1) % list.length;
        this.selectedIndex.set(next);
        this.scrollSelectedIntoView(next);
      }
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      event.stopPropagation();
      if (list.length > 0) {
        const prev = (this.selectedIndex() - 1 + list.length) % list.length;
        this.selectedIndex.set(prev);
        this.scrollSelectedIntoView(prev);
      }
      return;
    }
    if (event.key === 'Enter') {
      const target = event.target as HTMLElement | null;
      if (target instanceof HTMLButtonElement) {
        // Allow native Enter activation on mode tabs and back/forward buttons.
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      const selected = list[this.selectedIndex()] ?? list[0];
      if (selected) {
        this.selectRow(selected);
      }
    }
  }

  private scrollSelectedIntoView(index: number): void {
    queueMicrotask(() => {
      const el = this.resultListRef()?.nativeElement.querySelector<HTMLElement>(
        `[data-nav-index="${index}"]`,
      );
      if (el && typeof el.scrollIntoView === 'function') {
        el.scrollIntoView({ block: 'nearest' });
      }
    });
  }

  selectRow(row: QuickNavRow): void {
    this.searchService.recordLocation({
      filePath: row.target.filePath,
      relPath: row.target.relPath,
      line: row.target.line,
      column: row.target.column,
      label: row.title,
    });
    this.navigate.emit(row.target);
    this.close();
  }

  goHistory(direction: 'back' | 'forward'): void {
    const loc = direction === 'back' ? this.searchService.back() : this.searchService.forward();
    if (!loc) {
      return;
    }
    this.navigate.emit({
      mode: 'recent',
      filePath: loc.filePath,
      relPath: loc.relPath,
      line: loc.line,
      column: loc.column,
    });
    this.close();
  }

  close(): void {
    this.query.set('');
    this.selectedIndex.set(0);
    this.closed.emit();
  }

  private async refreshFiles(query: string): Promise<void> {
    const seq = ++this.filesRequestSeq;
    const items = await this.searchService.listFiles(query, 80);
    if (seq !== this.filesRequestSeq) {
      return;
    }
    this.fileEntries.set(items);
  }

  private async refreshSymbols(query: string): Promise<void> {
    const seq = ++this.symbolsRequestSeq;
    const wsRoot = this.searchService.workspaceRoot();
    const [lspItems, indexedItems] = await Promise.all([
      this.lspService?.isDesktopLive()
        ? this.lspService.requestWorkspaceSymbols(query).catch(() => [])
        : Promise.resolve([]),
      this.searchService.listSymbols(query, 80),
    ]);
    if (seq !== this.symbolsRequestSeq) {
      return;
    }
    const merged: WorkspaceSymbolEntry[] = [];
    const seen = new Set<string>();
    for (const sym of lspItems) {
      const filePath = fileUriToPath(sym.location.uri);
      const line = sym.location.range.start.line;
      const column = sym.location.range.start.column;
      const key = `${filePath}:${line}:${sym.name}`;
      if (seen.has(key)) continue;
      seen.add(key);
      merged.push({
        id: `lsp:${key}`,
        name: sym.name,
        kind: mapLspSymbolKind(sym.kind),
        filePath,
        relPath: formatDiagnosticRelativePath(sym.location.uri, wsRoot),
        line,
        column,
        containerName: sym.containerName ?? undefined,
      });
    }
    for (const item of indexedItems) {
      const key = `${item.filePath}:${item.line}:${item.name}`;
      if (seen.has(key)) continue;
      seen.add(key);
      merged.push(item);
    }
    this.symbolEntries.set(merged.slice(0, 120));
  }
}
