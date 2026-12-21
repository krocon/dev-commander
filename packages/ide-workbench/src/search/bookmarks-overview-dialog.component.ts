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
import {
  DcFileIconComponent,
  DcIconComponent,
  I18nService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  BookmarkEntry,
  FileContextSnippet,
  SearchReplaceService,
  searchBaseNameOf,
} from './search-replace.service';

export type BookmarksOverviewTab = 'all' | 'mnemonic' | 'anonymous';

@Component({
  selector: 'dc-bookmarks-overview-dialog',
  imports: [DcFileIconComponent, DcIconComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('bookmarks.overview.title')"
      width="640px"
      (closed)="closed.emit()"
    >
      <div class="dc-bmo" data-testid="dc-bookmarks-overview" (keydown)="onKeydown($event)">
        <div class="dc-bmo-controls">
          <input
            #filterInput
            type="search"
            class="dc-bmo-filter"
            data-testid="dc-bookmarks-overview-filter"
            autofocus
            data-autofocus="true"
            [placeholder]="i18n.t('bookmarks.overview.filterPlaceholder')"
            [attr.aria-label]="i18n.t('bookmarks.overview.filterAria')"
            [value]="filterQuery()"
            (input)="onFilterInput($event)"
          />

          <div
            class="dc-bmo-tabs"
            role="tablist"
            [attr.aria-label]="i18n.t('bookmarks.overview.tabsAria')"
          >
            <button
              type="button"
              role="tab"
              class="dc-bmo-tab"
              [class.active]="activeTab() === 'all'"
              [attr.aria-selected]="activeTab() === 'all'"
              (click)="setTab('all')"
            >
              {{
                i18n.t('bookmarks.overview.tabAll', {
                  count: searchService.bookmarks().length,
                })
              }}
            </button>
            <button
              type="button"
              role="tab"
              class="dc-bmo-tab"
              [class.active]="activeTab() === 'mnemonic'"
              [attr.aria-selected]="activeTab() === 'mnemonic'"
              (click)="setTab('mnemonic')"
            >
              {{
                i18n.t('bookmarks.overview.tabMnemonic', {
                  count: searchService.mnemonicBookmarks().length,
                })
              }}
            </button>
            <button
              type="button"
              role="tab"
              class="dc-bmo-tab"
              [class.active]="activeTab() === 'anonymous'"
              [attr.aria-selected]="activeTab() === 'anonymous'"
              (click)="setTab('anonymous')"
            >
              {{
                i18n.t('bookmarks.overview.tabAnonymous', {
                  count: searchService.anonymousBookmarks().length,
                })
              }}
            </button>
          </div>
        </div>

        <ul
          class="dc-bmo-list"
          role="list"
          data-testid="dc-bookmarks-overview-list"
          [attr.aria-label]="i18n.t('bookmarks.overview.listAria')"
        >
          @for (entry of visibleBookmarks(); track entry.id; let idx = $index) {
            <li
              class="dc-bmo-row"
              [class.selected]="selectedIndex() === idx"
              [attr.data-testid]="'dc-bookmarks-overview-row-' + idx"
              (mouseenter)="selectedIndex.set(idx)"
            >
              @if (editingId() === entry.id) {
                <div class="dc-bmo-edit-form">
                  <span class="dc-bmo-badge" [class.mnemonic]="!!entry.mnemonic">
                    @if (entry.mnemonic) {
                      {{ entry.mnemonic }}
                    } @else {
                      <dc-icon name="bookmark" [size]="12" tone="accent" />
                    }
                  </span>
                  <input
                    #descInput
                    type="text"
                    class="dc-bmo-desc-input"
                    data-testid="dc-bookmarks-overview-desc-input"
                    [placeholder]="i18n.t('bookmarks.overview.editDescriptionPlaceholder')"
                    [attr.aria-label]="i18n.t('bookmarks.overview.editDescription')"
                    [value]="editingDraft()"
                    (input)="onDescriptionInput($event)"
                    (keydown)="onDescriptionKeydown($event, entry)"
                  />
                  <button
                    type="button"
                    class="dc-bmo-save-btn"
                    data-testid="dc-bookmarks-overview-desc-save"
                    (click)="commitEdit(entry)"
                  >
                    {{ i18n.t('bookmarks.overview.saveDescription') }}
                  </button>
                </div>
              } @else {
                <button
                  type="button"
                  class="dc-bmo-jump"
                  [attr.aria-current]="selectedIndex() === idx ? 'true' : null"
                  (focus)="selectedIndex.set(idx)"
                  (click)="jumpTo(entry)"
                >
                  <span class="dc-bmo-badge" [class.mnemonic]="!!entry.mnemonic">
                    @if (entry.mnemonic) {
                      {{ entry.mnemonic }}
                    } @else {
                      <dc-icon name="bookmark" [size]="12" tone="accent" />
                    }
                  </span>
                  <dc-file-icon [path]="entry.filePath" [size]="14" />
                  <span class="dc-bmo-copy">
                    <span class="dc-bmo-primary">
                      <span class="dc-bmo-file"
                        >{{ fileName(entry.filePath) }}:{{ entry.line }}</span
                      >
                      @if (entry.description) {
                        <span class="dc-bmo-desc">{{ entry.description }}</span>
                      }
                    </span>
                    <span class="dc-bmo-path">{{ relativePath(entry.filePath) }}</span>
                  </span>
                </button>

                <div class="dc-bmo-actions">
                  <button
                    type="button"
                    class="dc-bmo-icon-btn"
                    [attr.aria-label]="i18n.t('bookmarks.overview.changeMnemonic')"
                    [title]="i18n.t('bookmarks.overview.changeMnemonic')"
                    (click)="assignMnemonicRequested.emit(entry)"
                  >
                    <dc-icon name="tag" [size]="13" />
                  </button>
                  <button
                    type="button"
                    class="dc-bmo-icon-btn"
                    [attr.aria-label]="i18n.t('bookmarks.overview.editDescription')"
                    [title]="i18n.t('bookmarks.overview.editDescription')"
                    (click)="startEdit(entry)"
                  >
                    <dc-icon name="edit" [size]="13" />
                  </button>
                  <button
                    type="button"
                    class="dc-bmo-icon-btn dc-bmo-icon-btn-danger"
                    [attr.aria-label]="
                      i18n.t('bookmarks.overview.removeItem', {
                        target: fileName(entry.filePath) + ':' + entry.line,
                      })
                    "
                    [title]="
                      i18n.t('bookmarks.overview.removeItem', {
                        target: fileName(entry.filePath) + ':' + entry.line,
                      })
                    "
                    (click)="removeEntry(entry)"
                  >
                    <dc-icon name="trash" [size]="13" />
                  </button>
                </div>
              }
            </li>
          } @empty {
            <li class="dc-bmo-empty">
              {{
                searchService.bookmarks().length === 0
                  ? i18n.t('bookmarks.overview.empty')
                  : i18n.t('bookmarks.overview.emptyFiltered')
              }}
            </li>
          }
        </ul>

        @if (previewSnippet(); as snippet) {
          <div
            class="dc-bmo-preview"
            role="region"
            [attr.aria-label]="i18n.t('bookmarks.overview.previewAria')"
          >
            @for (line of snippet.lines; track line.lineNumber) {
              <div
                class="dc-bmo-preview-line"
                [class.highlighted]="line.lineNumber === selectedBookmark()?.line"
              >
                <span class="dc-bmo-preview-ln">{{ line.lineNumber }}</span>
                <span class="dc-bmo-preview-code">{{ line.text }}</span>
              </div>
            }
          </div>
        }
      </div>

      <div dcModalFooter class="dc-bmo-footer">
        <span class="dc-bmo-hint">{{ i18n.t('bookmarks.overview.shortcutHint') }}</span>
        <div class="dc-bmo-footer-actions">
          <button
            type="button"
            class="dc-bmo-btn"
            data-testid="dc-bookmarks-overview-open-tool"
            (click)="openToolWindowRequested.emit()"
          >
            {{ i18n.t('bookmarks.overview.openToolWindow') }}
          </button>
          <button type="button" class="dc-bmo-btn" (click)="closed.emit()">
            {{ i18n.t('common.close') }}
          </button>
        </div>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-bmo {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: var(--dc-font-ui);
    }

    .dc-bmo-controls {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-bmo-filter {
      width: 100%;
      box-sizing: border-box;
      padding: 7px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 13px;
    }

    .dc-bmo-tabs {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-bmo-tab {
      min-height: 26px;
      padding: 3px 9px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-bmo-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-bmo-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
      max-height: 280px;
      overflow-y: auto;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-bmo-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-bmo-row:last-child {
      border-bottom: none;
    }

    .dc-bmo-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-bmo-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-bmo-jump {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 4px 2px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-bmo-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 22px;
      height: 22px;
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .dc-bmo-badge.mnemonic {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-bmo-copy {
      display: flex;
      flex-direction: column;
      min-width: 0;
      gap: 1px;
    }

    .dc-bmo-primary {
      display: flex;
      align-items: baseline;
      gap: 8px;
      min-width: 0;
    }

    .dc-bmo-file {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .dc-bmo-desc {
      font-size: 12px;
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-bmo-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-bmo-actions {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-bmo-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 26px;
      min-height: 26px;
      padding: 0;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      cursor: pointer;
    }

    .dc-bmo-icon-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-bmo-icon-btn-danger:hover {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-bmo-edit-form {
      display: flex;
      align-items: center;
      gap: 8px;
      flex: 1;
      padding: 2px 0;
    }

    .dc-bmo-desc-input {
      flex: 1;
      min-width: 0;
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-bmo-save-btn,
    .dc-bmo-btn {
      min-height: 28px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-bmo-save-btn {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-bmo-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-bmo-empty {
      padding: 20px 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-bmo-preview {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
      padding: 4px 0;
    }

    .dc-bmo-preview-line {
      display: flex;
      gap: 10px;
      padding: 1px 10px;
      white-space: pre;
    }

    .dc-bmo-preview-line.highlighted {
      background: var(--ed-line-highlight);
      font-weight: 600;
    }

    .dc-bmo-preview-ln {
      min-width: 32px;
      text-align: right;
      color: var(--ed-gutter-fg);
      user-select: none;
    }

    .dc-bmo-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      width: 100%;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-bmo-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-bmo-footer-actions {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-bmo-filter:focus-visible,
    .dc-bmo-tab:focus-visible,
    .dc-bmo-jump:focus-visible,
    .dc-bmo-icon-btn:focus-visible,
    .dc-bmo-desc-input:focus-visible,
    .dc-bmo-save-btn:focus-visible,
    .dc-bmo-btn:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class BookmarksOverviewDialogComponent {
  readonly i18n = inject(I18nService);
  readonly searchService = inject(SearchReplaceService);

  readonly open = input<boolean>(false);

  readonly bookmarkSelected = output<BookmarkEntry>();
  readonly openToolWindowRequested = output<void>();
  readonly assignMnemonicRequested = output<BookmarkEntry>();
  readonly closed = output<void>();

  private readonly filterInputRef = viewChild<ElementRef<HTMLInputElement>>('filterInput');
  private readonly descInputRef = viewChild<ElementRef<HTMLInputElement>>('descInput');

  readonly filterQuery = signal<string>('');
  readonly activeTab = signal<BookmarksOverviewTab>('all');
  readonly selectedIndex = signal<number>(0);
  readonly editingId = signal<string | null>(null);
  readonly editingDraft = signal<string>('');
  readonly previewSnippet = signal<FileContextSnippet | null>(null);

  private previewSeq = 0;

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
        (entry.mnemonic?.toLowerCase() ?? '').includes(q) ||
        String(entry.line).includes(q),
    );
  });

  readonly selectedBookmark = computed<BookmarkEntry | null>(() => {
    const list = this.visibleBookmarks();
    if (list.length === 0) {
      return null;
    }
    const idx = Math.max(0, Math.min(this.selectedIndex(), list.length - 1));
    return list[idx] ?? null;
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.editingId.set(null);
        this.selectedIndex.set(0);
        void this.searchService.loadBookmarks();
      }
    });

    effect(() => {
      const len = this.visibleBookmarks().length;
      if (len === 0) {
        this.selectedIndex.set(0);
      } else if (this.selectedIndex() >= len) {
        this.selectedIndex.set(len - 1);
      }
    });

    effect(() => {
      if (!this.open()) {
        this.previewSnippet.set(null);
        return;
      }
      const entry = this.selectedBookmark();
      const seq = ++this.previewSeq;
      if (!entry) {
        this.previewSnippet.set(null);
        return;
      }
      void this.searchService.readFileContext(entry.filePath, entry.line, 2).then((snippet) => {
        if (seq === this.previewSeq) {
          this.previewSnippet.set(snippet);
        }
      });
    });
  }

  setTab(tab: BookmarksOverviewTab): void {
    this.activeTab.set(tab);
    this.selectedIndex.set(0);
  }

  onFilterInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.filterQuery.set(inputEl.value);
    this.selectedIndex.set(0);
  }

  fileName(filePath: string): string {
    return searchBaseNameOf(filePath);
  }

  relativePath(filePath: string): string {
    const rootPrefix = `${this.searchService.workspaceRoot().replace(/\/+$/, '')}/`;
    const clean = filePath.replace(/\\/g, '/');
    return clean.startsWith(rootPrefix) ? clean.slice(rootPrefix.length) : clean;
  }

  jumpTo(entry: BookmarkEntry): void {
    this.searchService.recordLocation({
      filePath: entry.filePath,
      relPath: this.relativePath(entry.filePath),
      line: entry.line,
      column: 1,
      label: entry.description || entry.mnemonic || 'Bookmark',
    });
    this.bookmarkSelected.emit(entry);
  }

  startEdit(entry: BookmarkEntry): void {
    this.editingId.set(entry.id);
    this.editingDraft.set(entry.description);
    queueMicrotask(() => {
      const el = this.descInputRef()?.nativeElement;
      el?.focus();
      el?.select();
    });
  }

  onDescriptionInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.editingDraft.set(inputEl.value);
  }

  onDescriptionKeydown(event: KeyboardEvent, entry: BookmarkEntry): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      void this.commitEdit(entry);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.editingId.set(null);
      queueMicrotask(() => this.filterInputRef()?.nativeElement.focus());
    }
  }

  async commitEdit(entry: BookmarkEntry): Promise<void> {
    await this.searchService.updateBookmarkDescription(entry.id, this.editingDraft());
    this.editingId.set(null);
    queueMicrotask(() => this.filterInputRef()?.nativeElement.focus());
  }

  async removeEntry(entry: BookmarkEntry): Promise<void> {
    await this.searchService.removeBookmark(entry.id);
  }

  onKeydown(event: KeyboardEvent): void {
    if (this.editingId() !== null) {
      return;
    }
    const list = this.visibleBookmarks();
    if (event.key === 'ArrowDown') {
      if (list.length > 0) {
        event.preventDefault();
        this.selectedIndex.set((this.selectedIndex() + 1) % list.length);
      }
      return;
    }
    if (event.key === 'ArrowUp') {
      if (list.length > 0) {
        event.preventDefault();
        this.selectedIndex.set((this.selectedIndex() - 1 + list.length) % list.length);
      }
      return;
    }
    if (event.key === 'Home' && event.target !== this.filterInputRef()?.nativeElement) {
      if (list.length > 0) {
        event.preventDefault();
        this.selectedIndex.set(0);
      }
      return;
    }
    if (event.key === 'End' && event.target !== this.filterInputRef()?.nativeElement) {
      if (list.length > 0) {
        event.preventDefault();
        this.selectedIndex.set(list.length - 1);
      }
      return;
    }
    if (event.key === 'Enter') {
      const target = event.target as HTMLElement | null;
      if (target?.tagName === 'BUTTON' && !target.classList.contains('dc-bmo-jump')) {
        return;
      }
      const selected = this.selectedBookmark();
      if (selected) {
        event.preventDefault();
        this.jumpTo(selected);
      }
      return;
    }
    if (event.key === 'F2') {
      const selected = this.selectedBookmark();
      if (selected) {
        event.preventDefault();
        this.startEdit(selected);
      }
      return;
    }
    if (event.key === 'Delete') {
      const target = event.target as HTMLElement | null;
      const isFilter = target === this.filterInputRef()?.nativeElement;
      if (isFilter && this.filterQuery().length > 0) {
        return;
      }
      const selected = this.selectedBookmark();
      if (selected) {
        event.preventDefault();
        void this.removeEntry(selected);
      }
    }
  }
}
