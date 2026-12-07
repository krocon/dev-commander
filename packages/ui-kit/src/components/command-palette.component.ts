import {
  Component,
  ElementRef,
  Injectable,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { ActionCatalogService } from '../actions/action-catalog.service';
import { KeyboardDispatcherService } from '../actions/keyboard-dispatcher.service';
import { DcIconComponent } from '../icons/icon.component';
import { DcIconName } from '../icons/icon-registry';
import { ThemeService } from '../theme.service';
import { ModalDialogComponent } from './modal-dialog.component';

export type PaletteItemKind = 'action' | 'file' | 'theme' | 'setting';

export interface PaletteExtraItem {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly run: () => void;
}

export interface CommandHistoryEntry {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly shortcut?: string;
  readonly timestamp: number;
  readonly count: number;
}

interface PaletteRow {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly shortcut?: string;
  readonly disabled?: boolean;
  readonly isRecent?: boolean;
  readonly recentBadge?: string;
  readonly score: number;
  readonly run: () => void;
}

const HISTORY_STORAGE_KEY = 'dc.commandPalette.history.v1';
const MAX_HISTORY_ENTRIES = 30;
const PINNED_RECENT_LIMIT = 5;

export function formatHistoryTimestamp(timestamp: number, now = Date.now()): string {
  const diffMs = Math.max(0, now - timestamp);
  if (diffMs < 60_000) {
    return 'just now';
  }
  if (diffMs < 3_600_000) {
    return `${Math.floor(diffMs / 60_000)}m ago`;
  }
  if (diffMs < 86_400_000) {
    return `${Math.floor(diffMs / 3_600_000)}h ago`;
  }
  return `${Math.floor(diffMs / 86_400_000)}d ago`;
}

function isPaletteItemKind(value: unknown): value is PaletteItemKind {
  return value === 'action' || value === 'file' || value === 'theme' || value === 'setting';
}

function readStoredHistory(): CommandHistoryEntry[] {
  if (typeof localStorage === 'undefined') {
    return [];
  }
  try {
    const raw = localStorage.getItem(HISTORY_STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [];
    }
    const valid: CommandHistoryEntry[] = [];
    for (const item of parsed) {
      if (typeof item !== 'object' || item === null) {
        continue;
      }
      const rec = item as Record<string, unknown>;
      if (
        typeof rec['id'] === 'string' &&
        typeof rec['title'] === 'string' &&
        typeof rec['detail'] === 'string' &&
        isPaletteItemKind(rec['kind']) &&
        typeof rec['timestamp'] === 'number'
      ) {
        valid.push({
          id: rec['id'],
          title: rec['title'],
          detail: rec['detail'],
          kind: rec['kind'],
          shortcut: typeof rec['shortcut'] === 'string' ? rec['shortcut'] : undefined,
          timestamp: rec['timestamp'],
          count: typeof rec['count'] === 'number' && rec['count'] > 0 ? rec['count'] : 1,
        });
      }
    }
    return valid.sort((a, b) => b.timestamp - a.timestamp).slice(0, MAX_HISTORY_ENTRIES);
  } catch {
    return [];
  }
}

function writeStoredHistory(entries: readonly CommandHistoryEntry[]): void {
  if (typeof localStorage === 'undefined') {
    return;
  }
  try {
    localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(entries));
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

@Injectable({ providedIn: 'root' })
export class CommandHistoryService {
  private readonly catalog = inject(ActionCatalogService);
  private readonly themeService = inject(ThemeService);

  private readonly history = signal<readonly CommandHistoryEntry[]>(readStoredHistory());
  private readonly runners = new Map<string, () => void>();

  readonly entries = computed(() => this.history());
  readonly lastEntry = computed(() => this.history()[0] ?? null);

  recentTop(limit = PINNED_RECENT_LIMIT): readonly CommandHistoryEntry[] {
    return this.history().slice(0, Math.max(0, limit));
  }

  record(
    entry: {
      readonly id: string;
      readonly title: string;
      readonly detail: string;
      readonly kind: PaletteItemKind;
      readonly shortcut?: string;
    },
    run?: () => void,
    now = Date.now(),
  ): void {
    if (run) {
      this.runners.set(entry.id, run);
    }
    this.history.update((prev) => {
      const existing = prev.find((item) => item.id === entry.id);
      const nextEntry: CommandHistoryEntry = {
        id: entry.id,
        title: entry.title,
        detail: entry.detail,
        kind: entry.kind,
        shortcut: entry.shortcut,
        timestamp: now,
        count: (existing?.count ?? 0) + 1,
      };
      const merged = [nextEntry, ...prev.filter((item) => item.id !== entry.id)].slice(
        0,
        MAX_HISTORY_ENTRIES,
      );
      writeStoredHistory(merged);
      return merged;
    });
  }

  resolveRunner(id: string): (() => void) | null {
    const cached = this.runners.get(id);
    if (cached) {
      return cached;
    }
    if (id.startsWith('action:')) {
      const actionId = id.slice('action:'.length);
      if (this.catalog.actions().some((a) => a.id === actionId)) {
        return () => {
          if (this.catalog.isEnabled(actionId)) {
            this.catalog.execute(actionId);
          }
        };
      }
    }
    if (id.startsWith('theme:')) {
      const themeId = id.slice('theme:'.length);
      if (this.themeService.themes().some((t) => t.id === themeId)) {
        return () => this.themeService.setIdeTheme(themeId, { linkEditor: true });
      }
    }
    return null;
  }

  repeatLastCommand(): boolean {
    const last = this.lastEntry();
    if (!last) {
      return false;
    }
    const runner = this.resolveRunner(last.id);
    if (!runner) {
      return false;
    }
    this.record(last, runner);
    runner();
    return true;
  }

  clear(): void {
    this.history.set([]);
    this.runners.clear();
    writeStoredHistory([]);
  }
}

export function fuzzyScore(query: string, target: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const t = target.toLowerCase();
  if (t === q) return 1000;
  if (t.startsWith(q)) return 600 - t.length;
  const idx = t.indexOf(q);
  if (idx >= 0) return 300 - idx;

  let qi = 0;
  let consecutive = 0;
  let score = 0;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      qi++;
      consecutive++;
      score += 10 + consecutive * 4;
    } else {
      consecutive = 0;
    }
  }
  return qi === q.length ? score : 0;
}

@Component({
  selector: 'dc-command-palette',
  imports: [ModalDialogComponent, DcIconComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Search Everywhere / Command Palette"
      width="620px"
      (closed)="close()"
    >
      <div class="dc-palette" (keydown)="onKeydown($event)">
        <div class="dc-palette-header">
          <input
            #searchInput
            type="search"
            class="dc-palette-input"
            autofocus
            data-autofocus="true"
            placeholder="Search actions, files, themes, or settings..."
            aria-label="Search Everywhere"
            [value]="query()"
            (input)="onInput($event)"
          />
          <div class="dc-palette-toolbar">
            <div class="dc-palette-tabs" role="tablist" aria-label="Search scope">
              @for (tab of tabs; track tab.id) {
                <button
                  type="button"
                  role="tab"
                  class="dc-palette-tab"
                  [class.active]="scope() === tab.id"
                  [attr.aria-selected]="scope() === tab.id"
                  (click)="setScope(tab.id)"
                >
                  {{ tab.label }}
                </button>
              }
            </div>
            @if (lastCommand(); as last) {
              <button
                type="button"
                class="dc-palette-repeat-btn"
                [title]="'Repeat last command: ' + last.title"
                (click)="onRepeatLastClick()"
              >
                <dc-icon name="clock" [size]="12" tone="accent" />
                <span>Repeat Last</span>
              </button>
            }
          </div>
        </div>

        <ul #resultList class="dc-palette-list" role="listbox" aria-label="Search results">
          @for (item of results(); track item.id; let idx = $index) {
            <li role="none" class="dc-palette-row">
              <button
                type="button"
                role="option"
                class="dc-palette-item"
                [attr.data-palette-index]="idx"
                [class.selected]="selectedIndex() === idx"
                [class.recent]="item.isRecent"
                [class.disabled]="item.disabled"
                [disabled]="item.disabled"
                [attr.aria-selected]="selectedIndex() === idx"
                (mouseenter)="selectedIndex.set(idx)"
                (click)="executeRow(item)"
              >
                <span class="dc-palette-copy">
                  @if (item.isRecent) {
                    <dc-icon name="clock" [size]="14" tone="accent" />
                  } @else {
                    <dc-icon [name]="kindIcon(item.kind)" [size]="14" tone="accent" />
                  }
                  <span class="dc-palette-kind">{{ item.kind }}</span>
                  <span class="dc-palette-title">{{ item.title }}</span>
                  <span class="dc-palette-detail">{{ item.detail }}</span>
                </span>
                <span class="dc-palette-meta">
                  @if (item.recentBadge) {
                    <span class="dc-palette-recent-badge">{{ item.recentBadge }}</span>
                  }
                  @if (item.shortcut) {
                    <kbd class="dc-palette-shortcut">{{ item.shortcut }}</kbd>
                  }
                </span>
              </button>
            </li>
          } @empty {
            <li class="dc-palette-empty">No matches for "{{ query() }}"</li>
          }
        </ul>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-palette {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-palette-header {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-palette-input {
      width: 100%;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 13px;
    }

    .dc-palette-input:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-palette-toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-palette-tabs {
      display: flex;
      gap: 4px;
    }

    .dc-palette-tab,
    .dc-palette-repeat-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-palette-repeat-btn:hover,
    .dc-palette-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-palette-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-palette-list {
      list-style: none;
      margin: 0;
      padding: 0;
      max-height: 360px;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-palette-row {
      display: flex;
    }

    .dc-palette-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      width: 100%;
      padding: 7px 10px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      text-align: left;
      cursor: pointer;
    }

    .dc-palette-item.selected {
      background: var(--dc-bg-selected);
    }

    .dc-palette-item.disabled {
      opacity: 0.5;
    }

    .dc-palette-copy {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }

    .dc-palette-meta {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
    }

    .dc-palette-recent-badge {
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-accent);
      font-size: 10px;
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-palette-kind {
      padding: 1px 6px;
      border-radius: 4px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      font-size: 10px;
      text-transform: uppercase;
      color: var(--dc-text-muted);
    }

    .dc-palette-title {
      font-weight: 500;
      color: var(--dc-text);
      white-space: nowrap;
    }

    .dc-palette-detail {
      color: var(--dc-text-muted);
      font-size: 11px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-palette-shortcut {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-palette-empty {
      padding: 16px;
      text-align: center;
      color: var(--dc-text-muted);
    }
  `,
})
export class CommandPaletteComponent {
  readonly open = input<boolean>(false);
  readonly extraItems = input<readonly PaletteExtraItem[]>([]);
  readonly closed = output<void>();
  readonly queryChange = output<string>();

  private readonly catalog = inject(ActionCatalogService);
  private readonly dispatcher = inject(KeyboardDispatcherService);
  private readonly themeService = inject(ThemeService);
  readonly historyService = inject(CommandHistoryService);

  private readonly searchInputRef = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly resultListRef = viewChild<ElementRef<HTMLElement>>('resultList');
  private readonly modalRef = viewChild(ModalDialogComponent);

  readonly query = signal<string>('');
  readonly scope = signal<'all' | PaletteItemKind>('all');
  readonly selectedIndex = signal<number>(0);
  readonly lastCommand = this.historyService.lastEntry;

  constructor() {
    effect(() => {
      if (this.open()) {
        queueMicrotask(() => {
          const inputEl = this.searchInputRef()?.nativeElement;
          inputEl?.focus();
          inputEl?.select();
        });
      }
    });
  }

  readonly tabs: readonly { readonly id: 'all' | PaletteItemKind; readonly label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'action', label: 'Actions' },
    { id: 'file', label: 'Files' },
    { id: 'theme', label: 'Themes' },
    { id: 'setting', label: 'Settings' },
  ];

  readonly results = computed<readonly PaletteRow[]>(() => {
    const q = this.query();
    const trimmedQuery = q.trim();
    const activeScope = this.scope();
    const historyEntries = this.historyService.entries();
    const historyIds = new Set(historyEntries.map((entry) => entry.id));
    const rows: PaletteRow[] = [];

    if (activeScope === 'all' || activeScope === 'action') {
      for (const action of this.catalog.actions()) {
        const score = Math.max(
          fuzzyScore(q, action.title),
          fuzzyScore(q, `${action.category} ${action.title}`),
          fuzzyScore(q, action.id),
        );
        if (score > 0) {
          const enabled = this.catalog.isEnabled(action.id);
          const id = `action:${action.id}`;
          const recencyBoost = trimmedQuery && historyIds.has(id) ? 15 : 0;
          rows.push({
            id,
            title: action.title,
            detail: enabled ? action.category : `${action.category} (unavailable)`,
            kind: 'action',
            shortcut: this.dispatcher.getShortcutForAction(action.id) || undefined,
            disabled: !enabled,
            score: (enabled ? score + 20 : score) + recencyBoost,
            run: () => this.catalog.execute(action.id),
          });
        }
      }
    }

    if (activeScope === 'all' || activeScope === 'theme') {
      for (const theme of this.themeService.themes()) {
        const score = Math.max(
          fuzzyScore(q, theme.name),
          fuzzyScore(q, `Theme ${theme.name} ${theme.mode}`),
        );
        if (score > 0) {
          const id = `theme:${theme.id}`;
          const recencyBoost = trimmedQuery && historyIds.has(id) ? 15 : 0;
          rows.push({
            id,
            title: `Theme: ${theme.name}`,
            detail: `${theme.mode} - ${theme.description}`,
            kind: 'theme',
            score: score + recencyBoost,
            run: () => this.themeService.setIdeTheme(theme.id, { linkEditor: true }),
          });
        }
      }
    }

    for (const extra of this.extraItems()) {
      if (activeScope !== 'all' && activeScope !== extra.kind) {
        continue;
      }
      const score = Math.max(fuzzyScore(q, extra.title), fuzzyScore(q, extra.detail));
      if (score > 0) {
        const id = `${extra.kind}:${extra.id}`;
        const recencyBoost = trimmedQuery && historyIds.has(id) ? 15 : 0;
        rows.push({
          id,
          title: extra.title,
          detail: extra.detail,
          kind: extra.kind,
          score: score + 10 + recencyBoost,
          run: extra.run,
        });
      }
    }

    if (!trimmedQuery && historyEntries.length > 0) {
      const rowById = new Map<string, PaletteRow>();
      for (const row of rows) {
        rowById.set(row.id, row);
      }

      const pinned: PaletteRow[] = [];
      const pinnedIds = new Set<string>();
      for (const entry of historyEntries) {
        if (pinned.length >= PINNED_RECENT_LIMIT) {
          break;
        }
        if (activeScope !== 'all' && entry.kind !== activeScope) {
          continue;
        }
        const matched = rowById.get(entry.id);
        if (matched && !matched.disabled) {
          pinnedIds.add(matched.id);
          pinned.push({
            ...matched,
            isRecent: true,
            recentBadge: formatHistoryTimestamp(entry.timestamp),
            score: 10000 - pinned.length,
          });
        } else {
          const runner = this.historyService.resolveRunner(entry.id);
          if (runner) {
            pinnedIds.add(entry.id);
            pinned.push({
              id: entry.id,
              title: entry.title,
              detail: entry.detail,
              kind: entry.kind,
              shortcut: entry.shortcut,
              isRecent: true,
              recentBadge: formatHistoryTimestamp(entry.timestamp),
              score: 10000 - pinned.length,
              run: runner,
            });
          }
        }
      }

      const rest = rows.filter((row) => !pinnedIds.has(row.id)).sort((a, b) => b.score - a.score);
      return [...pinned, ...rest].slice(0, 40);
    }

    return rows.sort((a, b) => b.score - a.score).slice(0, 40);
  });

  repeatLastCommand(): boolean {
    return this.historyService.repeatLastCommand();
  }

  onRepeatLastClick(): void {
    this.close();
    this.repeatLastCommand();
  }

  onInput(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.query.set(value);
    this.selectedIndex.set(0);
    this.queryChange.emit(value);
  }

  setScope(scope: 'all' | PaletteItemKind): void {
    this.scope.set(scope);
    this.selectedIndex.set(0);
  }

  kindIcon(kind: PaletteItemKind): DcIconName {
    switch (kind) {
      case 'file':
        return 'file-code';
      case 'theme':
        return 'palette';
      case 'setting':
        return 'settings';
      default:
        return 'command';
    }
  }

  onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      // Handle Escape explicitly so type="search" inputs do not swallow the first Escape press.
      event.preventDefault();
      event.stopPropagation();
      this.modalRef()?.requestClose();
      this.close();
      return;
    }
    const list = this.results();
    if (event.key === 'ArrowDown' && list.length > 0) {
      event.preventDefault();
      event.stopPropagation();
      const next = (this.selectedIndex() + 1) % list.length;
      this.selectedIndex.set(next);
      this.scrollSelectedIntoView(next);
    } else if (event.key === 'ArrowUp' && list.length > 0) {
      event.preventDefault();
      event.stopPropagation();
      const prev = (this.selectedIndex() - 1 + list.length) % list.length;
      this.selectedIndex.set(prev);
      this.scrollSelectedIntoView(prev);
    } else if (event.key === 'Home' && list.length > 0) {
      event.preventDefault();
      this.selectedIndex.set(0);
      this.scrollSelectedIntoView(0);
    } else if (event.key === 'End' && list.length > 0) {
      event.preventDefault();
      const last = list.length - 1;
      this.selectedIndex.set(last);
      this.scrollSelectedIntoView(last);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      const target = list[this.selectedIndex()] ?? list.find((r) => !r.disabled);
      if (target && !target.disabled) {
        this.executeRow(target);
      }
    }
  }

  private scrollSelectedIntoView(index: number): void {
    queueMicrotask(() => {
      const container = this.resultListRef()?.nativeElement;
      const el = container?.querySelector<HTMLElement>(`[data-palette-index="${index}"]`);
      if (el && typeof el.scrollIntoView === 'function') {
        el.scrollIntoView({ block: 'nearest' });
      }
    });
  }

  executeRow(row: PaletteRow): void {
    if (row.disabled) {
      return;
    }
    this.historyService.record(
      {
        id: row.id,
        title: row.title,
        detail: row.detail,
        kind: row.kind,
        shortcut: row.shortcut,
      },
      row.run,
    );
    this.modalRef()?.suppressFocusRestore();
    this.modalRef()?.requestClose();
    this.close();
    row.run();
  }

  close(): void {
    this.query.set('');
    this.selectedIndex.set(0);
    this.queryChange.emit('');
    this.closed.emit();
  }
}
