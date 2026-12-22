import {
  Component,
  ElementRef,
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
import { I18nService } from '../i18n/i18n.service';
import { ThemeService } from '../theme.service';
import { ModalDialogComponent } from './modal-dialog.component';

import {
  CommandHistoryEntry,
  CommandHistoryService,
  PINNED_RECENT_LIMIT,
  PaletteExtraItem,
  PaletteItemKind,
  formatHistoryTimestamp,
  fuzzyScore,
  shortcutMatchScore,
} from './command-history.service';
export {
  CommandHistoryService,
  formatHistoryTimestamp,
  fuzzyScore,
  shortcutMatchScore,
} from './command-history.service';
export type {
  CommandHistoryEntry,
  PaletteExtraItem,
  PaletteItemKind,
} from './command-history.service';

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

@Component({
  selector: 'dc-command-palette',
  imports: [ModalDialogComponent, DcIconComponent],
  template: `
    <dc-modal-dialog [open]="open()" [title]="dialogTitle()" width="620px" (closed)="close()">
      <div class="dc-palette" (keydown)="onKeydown($event)">
        <div class="dc-palette-header">
          <input
            #searchInput
            type="search"
            class="dc-palette-input"
            autofocus
            data-autofocus="true"
            [placeholder]="inputPlaceholder()"
            [attr.aria-label]="
              scope() === 'action'
                ? i18n.t('palette.findActionTitle')
                : i18n.t('palette.searchAria')
            "
            [value]="query()"
            (input)="onInput($event)"
          />
          <div class="dc-palette-toolbar">
            <div
              class="dc-palette-tabs"
              role="tablist"
              [attr.aria-label]="i18n.t('palette.scopeAria')"
            >
              @for (tab of tabs; track tab.id) {
                <button
                  type="button"
                  role="tab"
                  class="dc-palette-tab"
                  [class.active]="scope() === tab.id"
                  [attr.aria-selected]="scope() === tab.id"
                  (click)="setScope(tab.id)"
                >
                  {{ i18n.t('palette.tab.' + tab.id) }}
                </button>
              }
            </div>
            @if (lastCommand(); as last) {
              <button
                type="button"
                class="dc-palette-repeat-btn"
                [title]="i18n.t('palette.repeatLastTitle', { title: last.title })"
                (click)="onRepeatLastClick()"
              >
                <dc-icon name="clock" [size]="12" tone="accent" />
                <span>{{ i18n.t('palette.repeatLast') }}</span>
              </button>
            }
          </div>
        </div>

        <ul
          #resultList
          class="dc-palette-list"
          role="listbox"
          [attr.aria-label]="i18n.t('palette.resultsAria')"
        >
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
                  <span class="dc-palette-kind">{{ i18n.t('palette.kind.' + item.kind) }}</span>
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
            <li class="dc-palette-empty">{{ i18n.t('palette.noMatches', { query: query() }) }}</li>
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
      flex-wrap: wrap;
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
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      min-inline-size: 0;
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
  readonly initialScope = input<'all' | PaletteItemKind>('all');
  readonly extraItems = input<readonly PaletteExtraItem[]>([]);
  readonly closed = output<void>();
  readonly queryChange = output<string>();

  private readonly catalog = inject(ActionCatalogService);
  private readonly dispatcher = inject(KeyboardDispatcherService);
  private readonly themeService = inject(ThemeService);
  readonly i18n = inject(I18nService);
  readonly historyService = inject(CommandHistoryService);

  private readonly searchInputRef = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly resultListRef = viewChild<ElementRef<HTMLElement>>('resultList');
  private readonly modalRef = viewChild(ModalDialogComponent);

  readonly query = signal<string>('');
  readonly scope = signal<'all' | PaletteItemKind>('all');
  readonly selectedIndex = signal<number>(0);
  readonly lastCommand = this.historyService.lastEntry;

  readonly dialogTitle = computed(() =>
    this.scope() === 'action'
      ? this.i18n.t('palette.findActionTitle')
      : this.i18n.t('palette.title'),
  );

  readonly inputPlaceholder = computed(() =>
    this.scope() === 'action'
      ? this.i18n.t('palette.findActionPlaceholder')
      : this.i18n.t('palette.placeholder'),
  );

  constructor() {
    effect(() => {
      if (this.open()) {
        this.scope.set(this.initialScope());
        this.selectedIndex.set(0);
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
        const localizedTitle = this.i18n.actionTitle(action.id, action.title);
        const englishTitle = this.i18n.actionTitleEn(action.id, action.title);
        const localizedCat = this.i18n.categoryLabel(action.category);
        const shortcut = this.dispatcher.getShortcutForAction(action.id) || undefined;
        // Bilingual + shortcut search: match active language, English, action ID, and keybinding.
        const score = Math.max(
          fuzzyScore(q, localizedTitle),
          fuzzyScore(q, `${localizedCat} ${localizedTitle}`),
          fuzzyScore(q, englishTitle),
          fuzzyScore(q, `${action.category} ${englishTitle}`),
          fuzzyScore(q, action.id),
          shortcut ? shortcutMatchScore(q, shortcut) : 0,
        );
        if (score > 0) {
          const enabled = this.catalog.isEnabled(action.id);
          const id = `action:${action.id}`;
          const recencyBoost = trimmedQuery && historyIds.has(id) ? 15 : 0;
          rows.push({
            id,
            title: localizedTitle,
            detail: enabled
              ? localizedCat
              : this.i18n.t('palette.unavailable', { category: localizedCat }),
            kind: 'action',
            shortcut,
            disabled: !enabled,
            score: (enabled ? score + 20 : score) + recencyBoost,
            run: () => this.catalog.execute(action.id),
          });
        }
      }
    }

    if (activeScope === 'all' || activeScope === 'theme') {
      for (const theme of this.themeService.themes()) {
        const localizedThemeTitle = this.i18n.t('palette.themePrefix', { name: theme.name });
        const score = Math.max(
          fuzzyScore(q, theme.name),
          fuzzyScore(q, localizedThemeTitle),
          fuzzyScore(q, `Theme ${theme.name} ${theme.mode}`),
        );
        if (score > 0) {
          const id = `theme:${theme.id}`;
          const recencyBoost = trimmedQuery && historyIds.has(id) ? 15 : 0;
          rows.push({
            id,
            title: localizedThemeTitle,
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
      const aliasScore = (extra.searchAliases ?? []).reduce(
        (best, alias) => Math.max(best, fuzzyScore(q, alias)),
        0,
      );
      const score = Math.max(fuzzyScore(q, extra.title), fuzzyScore(q, extra.detail), aliasScore);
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
