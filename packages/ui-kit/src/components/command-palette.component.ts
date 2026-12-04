import { Component, computed, inject, input, output, signal } from '@angular/core';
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

interface PaletteRow {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly shortcut?: string;
  readonly disabled?: boolean;
  readonly score: number;
  readonly run: () => void;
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
      <div class="dc-palette">
        <div class="dc-palette-header">
          <input
            type="search"
            class="dc-palette-input"
            placeholder="Search actions, files, themes, or settings..."
            aria-label="Search Everywhere"
            [value]="query()"
            (input)="onInput($event)"
            (keydown)="onKeydown($event)"
          />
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
        </div>

        <ul class="dc-palette-list" role="listbox" aria-label="Search results">
          @for (item of results(); track item.id; let idx = $index) {
            <li
              role="option"
              class="dc-palette-item"
              [class.selected]="selectedIndex() === idx"
              [class.disabled]="item.disabled"
              [attr.aria-selected]="selectedIndex() === idx"
              (mouseenter)="selectedIndex.set(idx)"
              (click)="executeRow(item)"
            >
              <div class="dc-palette-copy">
                <dc-icon [name]="kindIcon(item.kind)" [size]="14" tone="accent" />
                <span class="dc-palette-kind">{{ item.kind }}</span>
                <span class="dc-palette-title">{{ item.title }}</span>
                <span class="dc-palette-detail">{{ item.detail }}</span>
              </div>
              @if (item.shortcut) {
                <kbd class="dc-palette-shortcut">{{ item.shortcut }}</kbd>
              }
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

    .dc-palette-tabs {
      display: flex;
      gap: 4px;
    }

    .dc-palette-tab {
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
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

    .dc-palette-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      padding: 7px 10px;
      border-radius: var(--dc-radius-sm);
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

  private readonly catalog = inject(ActionCatalogService);
  private readonly dispatcher = inject(KeyboardDispatcherService);
  private readonly themeService = inject(ThemeService);

  readonly query = signal<string>('');
  readonly scope = signal<'all' | PaletteItemKind>('all');
  readonly selectedIndex = signal<number>(0);

  readonly tabs: readonly { readonly id: 'all' | PaletteItemKind; readonly label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'action', label: 'Actions' },
    { id: 'file', label: 'Files' },
    { id: 'theme', label: 'Themes' },
    { id: 'setting', label: 'Settings' },
  ];

  readonly results = computed<readonly PaletteRow[]>(() => {
    const q = this.query();
    const activeScope = this.scope();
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
          rows.push({
            id: `action:${action.id}`,
            title: action.title,
            detail: enabled ? action.category : `${action.category} (unavailable)`,
            kind: 'action',
            shortcut: this.dispatcher.getShortcutForAction(action.id) || undefined,
            disabled: !enabled,
            score: enabled ? score + 20 : score,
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
          rows.push({
            id: `theme:${theme.id}`,
            title: `Theme: ${theme.name}`,
            detail: `${theme.mode} - ${theme.description}`,
            kind: 'theme',
            score,
            run: () => this.themeService.setIdeTheme(theme.id),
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
        rows.push({
          id: `${extra.kind}:${extra.id}`,
          title: extra.title,
          detail: extra.detail,
          kind: extra.kind,
          score: score + 10,
          run: extra.run,
        });
      }
    }

    return rows.sort((a, b) => b.score - a.score).slice(0, 40);
  });

  onInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
    this.selectedIndex.set(0);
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
    const list = this.results();
    if (event.key === 'ArrowDown' && list.length > 0) {
      event.preventDefault();
      this.selectedIndex.set((this.selectedIndex() + 1) % list.length);
    } else if (event.key === 'ArrowUp' && list.length > 0) {
      event.preventDefault();
      this.selectedIndex.set((this.selectedIndex() - 1 + list.length) % list.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const target = list[this.selectedIndex()];
      if (target) {
        this.executeRow(target);
      }
    }
  }

  executeRow(row: PaletteRow): void {
    if (row.disabled) {
      return;
    }
    this.close();
    row.run();
  }

  close(): void {
    this.query.set('');
    this.selectedIndex.set(0);
    this.closed.emit();
  }
}
