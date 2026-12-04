import { Component, computed, inject, input, output, signal } from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import { BookmarkEntry, SearchReplaceService } from './search-replace.service';

export type BookmarkFilterTab = 'all' | 'mnemonic' | 'anonymous';

const MNEMONIC_OPTIONS: readonly string[] = [
  '0',
  '1',
  '2',
  '3',
  '4',
  '5',
  '6',
  '7',
  '8',
  '9',
  'A',
  'B',
  'C',
  'D',
  'E',
  'F',
  'G',
  'H',
  'I',
  'J',
  'K',
  'L',
  'M',
  'N',
  'O',
  'P',
  'Q',
  'R',
  'S',
  'T',
  'U',
  'V',
  'W',
  'X',
  'Y',
  'Z',
];

@Component({
  selector: 'dc-bookmarks-panel',
  imports: [DcIconComponent, DcFileIconComponent],
  template: `
    <section class="dc-bookmarks" aria-label="Bookmarks">
      <header class="dc-bookmarks-header">
        <span class="dc-bookmarks-title">
          <dc-icon name="bookmark" [size]="14" tone="accent" />
          <span>Bookmarks</span>
        </span>
        <div class="dc-bookmarks-actions">
          <button
            type="button"
            class="dc-bm-btn"
            title="Toggle bookmark at active file and line"
            (click)="toggleActiveBookmark()"
          >
            <dc-icon name="plus" [size]="12" />
            <span>Toggle Current</span>
          </button>
        </div>
      </header>

      <div class="dc-bookmarks-toolbar">
        <input
          type="search"
          class="dc-bm-filter"
          placeholder="Filter bookmarks..."
          aria-label="Filter bookmarks"
          [value]="filterQuery()"
          (input)="onFilterInput($event)"
        />
        <div class="dc-bm-tabs" role="tablist" aria-label="Bookmark type filter">
          <button
            type="button"
            role="tab"
            class="dc-bm-tab"
            [class.active]="activeTab() === 'all'"
            [attr.aria-selected]="activeTab() === 'all'"
            (click)="activeTab.set('all')"
          >
            All ({{ searchService.bookmarks().length }})
          </button>
          <button
            type="button"
            role="tab"
            class="dc-bm-tab"
            [class.active]="activeTab() === 'mnemonic'"
            [attr.aria-selected]="activeTab() === 'mnemonic'"
            (click)="activeTab.set('mnemonic')"
          >
            Mnemonic ({{ searchService.mnemonicBookmarks().length }})
          </button>
          <button
            type="button"
            role="tab"
            class="dc-bm-tab"
            [class.active]="activeTab() === 'anonymous'"
            [attr.aria-selected]="activeTab() === 'anonymous'"
            (click)="activeTab.set('anonymous')"
          >
            Anonymous ({{ searchService.anonymousBookmarks().length }})
          </button>
        </div>
      </div>

      @if (searchService.mnemonicBookmarks().length > 0) {
        <div class="dc-mnemonic-strip" role="group" aria-label="Jump to mnemonic bookmark">
          <span class="dc-strip-label">Jump:</span>
          @for (entry of searchService.mnemonicBookmarks(); track entry.id) {
            <button
              type="button"
              class="dc-mnemonic-pill"
              [title]="entry.filePath + ':' + entry.line"
              [attr.aria-label]="'Jump to bookmark ' + entry.mnemonic"
              (click)="jumpToBookmark(entry)"
            >
              {{ entry.mnemonic }}
            </button>
          }
        </div>
      }

      <div class="dc-bm-list" role="list" aria-label="Bookmark entries">
        @for (entry of visibleBookmarks(); track entry.id) {
          <div class="dc-bm-row" role="listitem">
            <button type="button" class="dc-bm-jump" (click)="jumpToBookmark(entry)">
              <span class="dc-bm-badge" [class.mnemonic]="!!entry.mnemonic">
                @if (entry.mnemonic) {
                  {{ entry.mnemonic }}
                } @else {
                  <dc-icon name="bookmark" [size]="11" tone="accent" />
                }
              </span>
              <dc-file-icon [path]="entry.filePath" [size]="14" />
              <span class="dc-bm-copy">
                <span class="dc-bm-file">{{ shortPath(entry.filePath) }}:{{ entry.line }}</span>
                @if (entry.description) {
                  <span class="dc-bm-desc">{{ entry.description }}</span>
                }
              </span>
            </button>

            <div class="dc-bm-row-controls">
              <select
                class="dc-bm-select"
                [attr.aria-label]="
                  'Mnemonic for ' + shortPath(entry.filePath) + ' line ' + entry.line
                "
                [value]="entry.mnemonic ?? ''"
                (change)="onMnemonicChange(entry.id, $event)"
              >
                <option value="">None</option>
                @for (key of mnemonicOptions; track key) {
                  <option [value]="key">{{ key }}</option>
                }
              </select>

              <button
                type="button"
                class="dc-bm-remove"
                [attr.aria-label]="
                  'Remove bookmark ' + shortPath(entry.filePath) + ':' + entry.line
                "
                title="Remove bookmark"
                (click)="removeBookmark(entry.id)"
              >
                <dc-icon name="close" [size]="12" />
              </button>
            </div>
          </div>
        } @empty {
          <div class="dc-bm-empty">No bookmarks match the current filter.</div>
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-height: 0;
      min-width: 0;
    }

    .dc-bookmarks {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-bookmarks-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-bookmarks-title {
      font-weight: 600;
    }

    .dc-bm-btn {
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-bm-btn:hover,
    .dc-bm-remove:hover,
    .dc-mnemonic-pill:hover {
      background: var(--dc-bg-hover);
    }

    .dc-bookmarks-toolbar {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-bm-filter {
      width: 100%;
      height: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-bm-tabs {
      display: flex;
      gap: 4px;
      flex-wrap: wrap;
    }

    .dc-bm-tab {
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-bm-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-mnemonic-strip {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-wrap: wrap;
      padding: 5px 10px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-strip-label {
      font-size: 11px;
      color: var(--dc-text-muted);
      font-weight: 600;
    }

    .dc-mnemonic-pill {
      min-width: 22px;
      height: 22px;
      padding: 0 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      cursor: pointer;
    }

    .dc-bm-list {
      flex: 1;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
    }

    .dc-bm-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-bm-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-bm-jump {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 8px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      padding: 2px 0;
      cursor: pointer;
    }

    .dc-bm-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 20px;
      height: 20px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .dc-bm-badge.mnemonic {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-bm-copy {
      display: flex;
      flex-direction: column;
      min-width: 0;
    }

    .dc-bm-file {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-bm-desc {
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-bm-row-controls {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-bm-select {
      height: 22px;
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-bm-remove {
      width: 22px;
      height: 22px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-bm-btn:focus-visible,
    .dc-bm-filter:focus-visible,
    .dc-bm-tab:focus-visible,
    .dc-mnemonic-pill:focus-visible,
    .dc-bm-jump:focus-visible,
    .dc-bm-select:focus-visible,
    .dc-bm-remove:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-bm-empty {
      padding: 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class BookmarksPanelComponent {
  readonly searchService = inject(SearchReplaceService);

  readonly activeFilePath = input<string>('/workspace/dev-commander/apps/ide/src/app/app.ts');
  readonly activeLine = input<number>(1);

  readonly bookmarkSelected = output<BookmarkEntry>();

  readonly filterQuery = signal<string>('');
  readonly activeTab = signal<BookmarkFilterTab>('all');
  readonly mnemonicOptions = MNEMONIC_OPTIONS;

  readonly visibleBookmarks = computed<readonly BookmarkEntry[]>(() => {
    const tab = this.activeTab();
    const base =
      tab === 'mnemonic'
        ? this.searchService.mnemonicBookmarks()
        : tab === 'anonymous'
          ? this.searchService.anonymousBookmarks()
          : this.searchService.bookmarks();

    const q = this.filterQuery().trim().toLowerCase();
    if (!q) {
      return base;
    }
    return base.filter(
      (entry) =>
        entry.filePath.toLowerCase().includes(q) ||
        entry.description.toLowerCase().includes(q) ||
        (entry.mnemonic?.toLowerCase() ?? '').includes(q),
    );
  });

  onFilterInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.filterQuery.set(inputEl.value);
  }

  async toggleActiveBookmark(): Promise<void> {
    await this.searchService.toggleBookmark(this.activeFilePath(), this.activeLine());
  }

  jumpToBookmark(entry: BookmarkEntry): void {
    this.searchService.recordLocation({
      filePath: entry.filePath,
      relPath: this.shortPath(entry.filePath),
      line: entry.line,
      column: 1,
      label: entry.description || entry.mnemonic || 'Bookmark',
    });
    this.bookmarkSelected.emit(entry);
  }

  async onMnemonicChange(bookmarkId: string, event: Event): Promise<void> {
    const selectEl = event.target as HTMLSelectElement;
    const value = selectEl.value.trim();
    await this.searchService.setBookmarkMnemonic(bookmarkId, value ? value : null);
  }

  async removeBookmark(bookmarkId: string): Promise<void> {
    await this.searchService.removeBookmark(bookmarkId);
  }

  shortPath(filePath: string): string {
    const rootPrefix = `${this.searchService.workspaceRoot().replace(/\/+$/, '')}/`;
    const clean = filePath.replace(/\\/g, '/');
    return clean.startsWith(rootPrefix) ? clean.slice(rootPrefix.length) : clean;
  }
}
