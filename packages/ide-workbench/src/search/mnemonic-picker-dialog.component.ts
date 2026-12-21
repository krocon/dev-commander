import { Component, computed, inject, input, output } from '@angular/core';
import { I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import {
  BookmarkEntry,
  SearchReplaceService,
  searchBaseNameOf,
  searchNormalizePath,
} from './search-replace.service';

const DIGIT_KEYS: readonly string[] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];
const LETTER_KEYS: readonly string[] = [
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
  selector: 'dc-mnemonic-picker-dialog',
  imports: [ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('bookmarks.picker.title')"
      width="480px"
      (closed)="closed.emit()"
    >
      <div class="dc-mp" data-testid="dc-mnemonic-picker" (keydown)="onKeydown($event)">
        <div class="dc-mp-meta">
          <span class="dc-mp-target">
            {{ i18n.t('bookmarks.picker.target', { file: displayFileName(), line: line() }) }}
          </span>
          @if (currentBookmark()?.mnemonic; as currentKey) {
            <span class="dc-mp-current-pill">
              {{ i18n.t('bookmarks.picker.currentAssigned', { mnemonic: currentKey }) }}
            </span>
          }
        </div>

        <p class="dc-mp-hint">{{ i18n.t('bookmarks.picker.hint') }}</p>

        <div class="dc-mp-section">
          <div class="dc-mp-group-label">{{ i18n.t('bookmarks.picker.digitsGroup') }}</div>
          <div
            class="dc-mp-grid dc-mp-grid-digits"
            role="group"
            [attr.aria-label]="i18n.t('bookmarks.picker.digitsGroup')"
          >
            @for (key of digitKeys; track key) {
              <button
                type="button"
                class="dc-mp-key"
                [attr.data-testid]="'dc-mnemonic-key-' + key"
                [class.occupied]="isOccupiedByOther(key)"
                [class.current]="isCurrentMnemonic(key)"
                [attr.aria-pressed]="isCurrentMnemonic(key)"
                [attr.aria-label]="keyAriaLabel(key)"
                [title]="keyTooltip(key)"
                [attr.data-autofocus]="isAutofocusKey(key) ? 'true' : null"
                (click)="assignMnemonic(key)"
              >
                <span class="dc-mp-key-char">{{ key }}</span>
                @if (isOccupiedByOther(key)) {
                  <span class="dc-mp-dot" aria-hidden="true"></span>
                }
              </button>
            }
          </div>
        </div>

        <div class="dc-mp-section">
          <div class="dc-mp-group-label">{{ i18n.t('bookmarks.picker.lettersGroup') }}</div>
          <div
            class="dc-mp-grid dc-mp-grid-letters"
            role="group"
            [attr.aria-label]="i18n.t('bookmarks.picker.lettersGroup')"
          >
            @for (key of letterKeys; track key) {
              <button
                type="button"
                class="dc-mp-key"
                [attr.data-testid]="'dc-mnemonic-key-' + key"
                [class.occupied]="isOccupiedByOther(key)"
                [class.current]="isCurrentMnemonic(key)"
                [attr.aria-pressed]="isCurrentMnemonic(key)"
                [attr.aria-label]="keyAriaLabel(key)"
                [title]="keyTooltip(key)"
                [attr.data-autofocus]="isAutofocusKey(key) ? 'true' : null"
                (click)="assignMnemonic(key)"
              >
                <span class="dc-mp-key-char">{{ key }}</span>
                @if (isOccupiedByOther(key)) {
                  <span class="dc-mp-dot" aria-hidden="true"></span>
                }
              </button>
            }
          </div>
        </div>
      </div>

      <div dcModalFooter class="dc-mp-footer">
        <div class="dc-mp-footer-left">
          @if (currentBookmark()?.mnemonic) {
            <button
              type="button"
              class="dc-mp-btn"
              data-testid="dc-mnemonic-clear-btn"
              (click)="clearCurrentMnemonic()"
            >
              {{ i18n.t('bookmarks.picker.clearMnemonic') }}
            </button>
          }
          @if (currentBookmark()) {
            <button
              type="button"
              class="dc-mp-btn dc-mp-btn-danger"
              data-testid="dc-mnemonic-remove-btn"
              (click)="removeCurrentBookmark()"
            >
              {{ i18n.t('bookmarks.picker.removeBookmark') }}
            </button>
          }
        </div>
        <button
          type="button"
          class="dc-mp-btn"
          data-testid="dc-mnemonic-cancel-btn"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-mp {
      display: flex;
      flex-direction: column;
      gap: 12px;
      font-family: var(--dc-font-ui);
    }

    .dc-mp-meta {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-mp-target {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-mp-current-pill {
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-mp-hint {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-mp-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-mp-group-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .dc-mp-grid {
      display: grid;
      gap: 6px;
    }

    .dc-mp-grid-digits {
      grid-template-columns: repeat(10, minmax(0, 1fr));
    }

    .dc-mp-grid-letters {
      grid-template-columns: repeat(9, minmax(0, 1fr));
    }

    .dc-mp-key {
      position: relative;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 34px;
      min-height: 32px;
      padding: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 13px;
      font-weight: 700;
      cursor: pointer;
    }

    .dc-mp-key:hover {
      background: var(--dc-bg-hover);
      border-color: var(--dc-accent);
    }

    .dc-mp-key.occupied {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
    }

    .dc-mp-key.current {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-mp-dot {
      position: absolute;
      top: 3px;
      right: 3px;
      width: 5px;
      height: 5px;
      border-radius: 50%;
      background: var(--dc-accent);
    }

    .dc-mp-key:focus-visible,
    .dc-mp-btn:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-mp-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      width: 100%;
      gap: 8px;
    }

    .dc-mp-footer-left {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-mp-btn {
      min-height: 28px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-mp-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-mp-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }
  `,
})
export class MnemonicPickerDialogComponent {
  readonly i18n = inject(I18nService);
  readonly searchService = inject(SearchReplaceService);

  readonly open = input<boolean>(false);
  readonly filePath = input<string>('');
  readonly line = input<number>(1);
  readonly description = input<string>('');

  readonly assigned = output<BookmarkEntry>();
  readonly removed = output<void>();
  readonly mnemonicCleared = output<BookmarkEntry>();
  readonly closed = output<void>();

  readonly digitKeys = DIGIT_KEYS;
  readonly letterKeys = LETTER_KEYS;

  readonly displayFileName = computed<string>(() => {
    const p = this.filePath();
    return p ? searchBaseNameOf(p) : '';
  });

  readonly currentBookmark = computed<BookmarkEntry | null>(() => {
    const path = this.filePath();
    if (!path) {
      return null;
    }
    return this.searchService.findBookmarkAt(path, this.line());
  });

  readonly occupiedByKey = computed<ReadonlyMap<string, BookmarkEntry>>(() => {
    const map = new Map<string, BookmarkEntry>();
    for (const entry of this.searchService.bookmarks()) {
      if (entry.mnemonic) {
        map.set(entry.mnemonic.toUpperCase(), entry);
      }
    }
    return map;
  });

  isCurrentMnemonic(key: string): boolean {
    return this.currentBookmark()?.mnemonic?.toUpperCase() === key;
  }

  isOccupiedByOther(key: string): boolean {
    const holder = this.occupiedByKey().get(key);
    if (!holder) {
      return false;
    }
    const cleanTarget = searchNormalizePath(this.filePath());
    return !(searchNormalizePath(holder.filePath) === cleanTarget && holder.line === this.line());
  }

  isAutofocusKey(key: string): boolean {
    const current = this.currentBookmark()?.mnemonic?.toUpperCase();
    return current ? current === key : key === '1';
  }

  keyAriaLabel(key: string): string {
    if (this.isCurrentMnemonic(key)) {
      return this.i18n.t('bookmarks.picker.keyCurrentAria', { key });
    }
    const holder = this.occupiedByKey().get(key);
    if (holder) {
      const target = `${searchBaseNameOf(holder.filePath)}:${holder.line}`;
      return this.i18n.t('bookmarks.picker.keyOccupiedAria', { key, target });
    }
    return this.i18n.t('bookmarks.picker.keyFreeAria', { key });
  }

  keyTooltip(key: string): string {
    const holder = this.occupiedByKey().get(key);
    if (!holder) {
      return this.i18n.t('bookmarks.picker.keyFreeAria', { key });
    }
    const target = `${searchBaseNameOf(holder.filePath)}:${holder.line}`;
    if (this.isCurrentMnemonic(key)) {
      return this.i18n.t('bookmarks.picker.keyCurrentAria', { key });
    }
    return this.i18n.t('bookmarks.picker.keyOccupiedAria', { key, target });
  }

  onKeydown(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }
    if (event.key === 'Backspace' || event.key === 'Delete') {
      event.preventDefault();
      event.stopPropagation();
      void this.removeCurrentBookmark();
      return;
    }
    if (/^[0-9a-zA-Z]$/.test(event.key)) {
      event.preventDefault();
      event.stopPropagation();
      void this.assignMnemonic(event.key.toUpperCase());
    }
  }

  async assignMnemonic(key: string): Promise<void> {
    const path = this.filePath();
    if (!path) {
      this.closed.emit();
      return;
    }
    const fallbackDesc = this.description() || `${searchBaseNameOf(path)}:${this.line()}`;
    const entry = await this.searchService.setLineBookmarkMnemonic(
      path,
      this.line(),
      key,
      fallbackDesc,
    );
    this.assigned.emit(entry);
  }

  async clearCurrentMnemonic(): Promise<void> {
    const current = this.currentBookmark();
    if (!current || !current.mnemonic) {
      this.closed.emit();
      return;
    }
    const updated = await this.searchService.setBookmarkMnemonic(current.id, null);
    this.mnemonicCleared.emit(updated);
  }

  async removeCurrentBookmark(): Promise<void> {
    const current = this.currentBookmark();
    if (current) {
      await this.searchService.removeBookmark(current.id);
      this.removed.emit();
      return;
    }
    this.closed.emit();
  }
}
