import { DOCUMENT } from '@angular/common';
import {
  Component,
  ElementRef,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import { EncodingKind, LanguageId, SearchOptions } from './editor-backend.api';
import { StickyLine } from './ide-features';
import {
  EDITOR_ENCODING_OPTIONS,
  EDITOR_LANGUAGE_OPTIONS,
  EditorEncodingOption,
  EditorLanguageOption,
} from './editor-intelligence.models';

export interface EncodingSelectionEvent {
  readonly encoding: EncodingKind;
  readonly mode: 'reopen' | 'save';
}

@Component({
  selector: 'dc-editor-file-type-picker',
  imports: [DcIconComponent, DcFileIconComponent],
  host: {
    '(window:keydown.escape)': 'closed.emit()',
  },
  template: `
    <div class="pk-card" role="dialog" aria-label="Override File Type">
      <header class="pk-head">
        <span class="pk-title">
          <dc-icon name="file-code" [size]="13" tone="accent" />
          <span>Override File Type - {{ targetTitle() }}</span>
        </span>
        <button
          type="button"
          class="pk-close"
          aria-label="Close file type picker"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>
      <div class="pk-search-row">
        <dc-icon name="search" [size]="12" tone="muted" />
        <input
          #searchInput
          type="search"
          class="pk-search-input"
          autofocus
          placeholder="Filter language or file type..."
          aria-label="Filter file types"
          [value]="filter()"
          (input)="onFilter($event)"
          (keydown.escape)="onEscape($event)"
        />
      </div>
      @if (hasOverride()) {
        <div class="pk-override-bar">
          <span class="pk-override-note">Override active</span>
          <button type="button" class="pk-revert-btn" (click)="reverted.emit()">
            <dc-icon name="undo" [size]="12" tone="warning" />
            <span>Revert File Type Override</span>
          </button>
        </div>
      }
      <div class="pk-list" role="listbox" aria-label="Available file types">
        @for (opt of filteredLanguages(); track opt.id) {
          <button
            type="button"
            role="option"
            class="pk-row"
            [class.active]="opt.id === currentLanguage()"
            [attr.aria-selected]="opt.id === currentLanguage()"
            (click)="languageSelected.emit(opt.id)"
          >
            <dc-file-icon [path]="opt.sampleFile" [size]="14" />
            <span class="pk-row-label">{{ opt.label }}</span>
            <span class="pk-row-meta">{{ opt.id }}</span>
            @if (opt.id === currentLanguage()) {
              <dc-icon name="check" [size]="12" tone="accent" />
            }
          </button>
        } @empty {
          <div class="pk-empty">No matching file types.</div>
        }
      </div>
    </div>
  `,
  styles: `
    .pk-card {
      position: absolute;
      right: 16px;
      top: 40px;
      z-index: 60;
      width: 310px;
      max-height: calc(100% - 48px);
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .pk-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .pk-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .pk-close {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      display: inline-flex;
      align-items: center;
    }

    .pk-search-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      background: var(--ed-bg);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .pk-search-input {
      flex: 1;
      border: none;
      outline: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
    }

    .pk-override-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
    }

    .pk-override-note {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .pk-revert-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      padding: 2px 7px;
      cursor: pointer;
    }

    .pk-revert-btn:hover {
      background: var(--dc-bg-hover);
    }

    .pk-list {
      flex: 1 1 auto;
      min-height: 0;
      max-height: 240px;
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .pk-row {
      display: flex;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
      text-align: left;
    }

    .pk-row:hover,
    .pk-row.active {
      background: var(--dc-bg-selected);
    }

    .pk-row-label {
      flex: 1;
    }

    .pk-row-meta {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .pk-empty {
      padding: 12px;
      text-align: center;
      font-size: 12px;
      color: var(--dc-text-muted);
    }
  `,
})
export class EditorFileTypePickerComponent {
  readonly targetTitle = input<string>('Active File');
  readonly currentLanguage = input<LanguageId>('plainText');
  readonly hasOverride = input<boolean>(false);

  readonly languageSelected = output<LanguageId>();
  readonly reverted = output<void>();
  readonly closed = output<void>();

  readonly filter = signal<string>('');
  private readonly searchInputRef = viewChild<ElementRef<HTMLInputElement>>('searchInput');

  constructor() {
    queueMicrotask(() => this.searchInputRef()?.nativeElement.focus());
  }

  readonly filteredLanguages = computed<readonly EditorLanguageOption[]>(() => {
    const q = this.filter().trim().toLowerCase();
    if (!q) {
      return EDITOR_LANGUAGE_OPTIONS;
    }
    return EDITOR_LANGUAGE_OPTIONS.filter(
      (opt) => opt.label.toLowerCase().includes(q) || opt.id.toLowerCase().includes(q),
    );
  });

  onFilter(event: Event): void {
    this.filter.set((event.target as HTMLInputElement).value);
  }

  onEscape(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.closed.emit();
  }
}

@Component({
  selector: 'dc-editor-encoding-picker',
  imports: [DcIconComponent],
  host: {
    '(window:keydown.escape)': 'closed.emit()',
  },
  template: `
    <div
      #encCard
      class="enc-card"
      role="dialog"
      tabindex="-1"
      aria-label="File Encoding Conversion"
    >
      <header class="enc-head">
        <span class="enc-title">
          <dc-icon name="code" [size]="13" tone="accent" />
          <span>File Encoding</span>
        </span>
        <button
          type="button"
          class="enc-close"
          aria-label="Close encoding picker"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>
      <div class="enc-mode-tabs" role="tablist" aria-label="Encoding action">
        <button
          type="button"
          role="tab"
          class="enc-tab"
          [class.active]="mode() === 'reopen'"
          [attr.aria-selected]="mode() === 'reopen'"
          (click)="mode.set('reopen')"
        >
          Reopen with Encoding
        </button>
        <button
          type="button"
          role="tab"
          class="enc-tab"
          [class.active]="mode() === 'save'"
          [attr.aria-selected]="mode() === 'save'"
          (click)="mode.set('save')"
        >
          Save with Encoding
        </button>
      </div>
      <div class="enc-list" role="listbox" aria-label="Available character encodings">
        @for (opt of encodings; track opt.id) {
          <button
            type="button"
            role="option"
            class="enc-row"
            [class.active]="opt.id === currentEncoding()"
            [attr.aria-selected]="opt.id === currentEncoding()"
            (click)="selectEncoding(opt)"
          >
            <span class="enc-row-main">
              <span class="enc-row-label">{{ opt.label }}</span>
              <span class="enc-row-desc">{{ opt.description }}</span>
            </span>
            @if (opt.id === currentEncoding()) {
              <dc-icon name="check" [size]="12" tone="accent" />
            }
          </button>
        }
      </div>
    </div>
  `,
  styles: `
    .enc-card {
      position: absolute;
      right: 16px;
      bottom: 34px;
      z-index: 60;
      width: 320px;
      max-height: calc(100% - 48px);
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .enc-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .enc-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .enc-close {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      display: inline-flex;
      align-items: center;
    }

    .enc-mode-tabs {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 4px;
      padding: 6px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .enc-tab {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 4px 6px;
      cursor: pointer;
    }

    .enc-tab.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .enc-list {
      flex: 1 1 auto;
      min-height: 0;
      max-height: 240px;
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .enc-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      text-align: left;
    }

    .enc-row:hover,
    .enc-row.active {
      background: var(--dc-bg-selected);
    }

    .enc-row-main {
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .enc-row-label {
      font-size: 12px;
      font-weight: 600;
    }

    .enc-row-desc {
      font-size: 10px;
      color: var(--dc-text-muted);
    }
  `,
})
export class EditorEncodingPickerComponent {
  readonly currentEncoding = input<EncodingKind>('utf8');
  readonly encodingSelected = output<EncodingSelectionEvent>();
  readonly closed = output<void>();

  readonly mode = signal<'reopen' | 'save'>('reopen');
  readonly encodings = EDITOR_ENCODING_OPTIONS;
  private readonly encCardRef = viewChild<ElementRef<HTMLElement>>('encCard');

  constructor() {
    queueMicrotask(() => this.encCardRef()?.nativeElement.focus());
  }

  selectEncoding(opt: EditorEncodingOption): void {
    this.encodingSelected.emit({ encoding: opt.id, mode: this.mode() });
  }
}

@Component({
  selector: 'dc-editor-banners',
  imports: [DcIconComponent],
  template: `
    @if (largeFileMode()) {
      <div
        class="bn-bar bn-warning"
        role="status"
        aria-label="Large file guardrail active"
        [attr.data-large-file-tier]="largeFileTier() ?? 'elevated'"
      >
        <span class="bn-copy">
          <dc-icon name="warning" [size]="13" tone="warning" />
          <span>
            @if (largeFileMessage(); as msg) {
              {{ msg }}
            } @else {
              Large-file guardrail active ({{ lineCount() }} lines) - heavy overlays paused for
              60-FPS performance.
            }
          </span>
        </span>
        <button type="button" class="bn-btn" (click)="reenableFeatures.emit()">
          Re-enable Features
        </button>
      </div>
    }

    @if (readOnlyHint(); as hint) {
      <div class="bn-bar bn-info" role="status" aria-live="polite">
        <span class="bn-copy">
          <dc-icon name="lock" [size]="13" tone="warning" />
          <span>{{ hint }}</span>
        </span>
        <button type="button" class="bn-btn" (click)="unlockRequested.emit()">
          <dc-icon name="unlock" [size]="11" />
          <span>Unlock Buffer</span>
        </button>
      </div>
    }

    @if (followingUser(); as userName) {
      <div class="bn-bar bn-collab" role="status" aria-label="Collaboration follow mode">
        <span class="bn-copy">
          <dc-icon name="users" [size]="13" tone="accent" />
          @if (followPaused()) {
            <span>Follow paused for {{ userName }}</span>
          } @else {
            <span>Following {{ userName }}</span>
          }
        </span>
        @if (followPaused()) {
          <button type="button" class="bn-btn bn-accent" (click)="resumeFollow.emit()">
            Resume Follow
          </button>
        }
      </div>
    }
  `,
  styles: `
    .bn-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      margin: 2px 14px 6px;
      padding: 5px 10px;
      border-radius: var(--dc-radius-sm);
      font-size: 11px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
    }

    .bn-warning {
      border-left: 3px solid var(--dc-warning);
    }

    .bn-info {
      border-left: 3px solid var(--dc-accent);
    }

    .bn-collab {
      border-left: 3px solid var(--dc-collab-1);
    }

    .bn-copy {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .bn-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .bn-btn:hover {
      background: var(--dc-bg-hover);
    }

    .bn-accent {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }
  `,
})
export class EditorBannersComponent {
  readonly largeFileMode = input<boolean>(false);
  readonly largeFileTier = input<string | null>(null);
  readonly largeFileMessage = input<string | null>(null);
  readonly lineCount = input<number>(0);
  readonly readOnlyHint = input<string | null>(null);
  readonly followingUser = input<string | null>(null);
  readonly followPaused = input<boolean>(false);

  readonly reenableFeatures = output<void>();
  readonly unlockRequested = output<void>();
  readonly resumeFollow = output<void>();
}

@Component({
  selector: 'dc-editor-find-bar',
  imports: [DcIconComponent],
  template: `
    <div class="se-findbar" role="search" aria-label="Find and replace in file">
      <div class="se-find-row">
        <input
          #findInput
          type="text"
          class="se-find-input"
          placeholder="Find..."
          aria-label="Find query"
          [value]="query()"
          (input)="queryChange.emit(inputVal($event))"
          (keydown.enter)="navigateMatch.emit(1)"
          (keydown.shift.enter)="navigateMatch.emit(-1)"
          (keydown.escape)="closed.emit()"
        />
        <span class="se-find-count" aria-live="polite">{{ matchSummary() }}</span>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().caseSensitive"
          [attr.aria-pressed]="options().caseSensitive"
          aria-label="Match Case"
          title="Match Case"
          (click)="optionToggled.emit('caseSensitive')"
        >
          <dc-icon name="case-sensitive" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().wholeWord"
          [attr.aria-pressed]="options().wholeWord"
          aria-label="Whole Word"
          title="Whole Word"
          (click)="optionToggled.emit('wholeWord')"
        >
          <dc-icon name="whole-word" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().regex"
          [attr.aria-pressed]="options().regex"
          aria-label="Regular Expression"
          title="Regular Expression"
          (click)="optionToggled.emit('regex')"
        >
          <dc-icon name="regex" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().inSelection"
          [attr.aria-pressed]="options().inSelection"
          aria-label="Find in Selection"
          title="Find in Selection"
          (click)="optionToggled.emit('inSelection')"
        >
          Sel
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Previous match"
          title="Previous Match (Shift+Enter)"
          (click)="navigateMatch.emit(-1)"
        >
          <dc-icon name="arrow-up" [size]="13" />
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Next match"
          title="Next Match (Enter)"
          (click)="navigateMatch.emit(1)"
        >
          <dc-icon name="arrow-down" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="replaceOpen()"
          [attr.aria-pressed]="replaceOpen()"
          title="Toggle Replace"
          (click)="replaceToggled.emit()"
        >
          <dc-icon name="replace" [size]="13" />
          <span>Replace</span>
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Close find bar"
          title="Close (Esc)"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="13" />
        </button>
      </div>

      @if (replaceOpen()) {
        <div class="se-find-row">
          <input
            type="text"
            class="se-find-input"
            placeholder="Replace with..."
            aria-label="Replacement text"
            [value]="replaceText()"
            (input)="replaceTextChange.emit(inputVal($event))"
            (keydown.enter)="replaceCurrent.emit()"
            (keydown.escape)="closed.emit()"
          />
          <button
            type="button"
            class="se-toggle-btn"
            [class.active]="options().preserveCase"
            [attr.aria-pressed]="options().preserveCase"
            aria-label="Preserve Case"
            title="Preserve Case (AB)"
            (click)="optionToggled.emit('preserveCase')"
          >
            AB
          </button>
          <button type="button" class="se-action-btn" (click)="replaceCurrent.emit()">
            Replace
          </button>
          <button type="button" class="se-action-btn" (click)="replaceAll.emit()">
            Replace All
          </button>
        </div>
      }
    </div>
  `,
  styles: `
    .se-findbar {
      display: flex;
      flex-direction: column;
      gap: 5px;
      margin: 2px 14px 6px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .se-find-row {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-wrap: wrap;
    }

    .se-find-input {
      flex: 1 1 180px;
      min-width: 140px;
      max-width: 320px;
      padding: 4px 9px;
      font-size: 12px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text);
      background: var(--ed-bg);
      border: none;
      border-radius: 6px;
      box-shadow: inset 0 0 0 1px var(--dc-border-subtle);
    }

    .se-find-input:focus {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .se-find-count {
      font-size: 11px;
      color: var(--dc-text-muted);
      min-width: 64px;
    }

    .se-icon-btn,
    .se-action-btn,
    .se-toggle-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 4px 7px;
      border-radius: 6px;
      cursor: pointer;
    }

    .se-icon-btn:hover,
    .se-action-btn:hover,
    .se-toggle-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .se-action-btn.active,
    .se-toggle-btn.active,
    .se-icon-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }
  `,
})
export class EditorFindBarComponent {
  readonly query = input<string>('');
  readonly replaceText = input<string>('');
  readonly replaceOpen = input<boolean>(false);
  readonly options = input.required<SearchOptions>();
  readonly matchSummary = input<string>('');

  readonly queryChange = output<string>();
  readonly replaceTextChange = output<string>();
  readonly replaceToggled = output<void>();
  readonly optionToggled = output<keyof SearchOptions>();
  readonly navigateMatch = output<number>();
  readonly replaceCurrent = output<void>();
  readonly replaceAll = output<void>();
  readonly closed = output<void>();

  private readonly hostRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly document = inject(DOCUMENT);
  private readonly findInput = viewChild<ElementRef<HTMLInputElement>>('findInput');

  focusInput(expectedValue?: string): void {
    const el = this.findInput()?.nativeElement;
    if (!el) return;
    if (expectedValue !== undefined && el.value !== expectedValue) {
      el.value = expectedValue;
    }
    el.focus();
    el.select();
  }

  hasFocus(): boolean {
    const active = this.document.activeElement;
    return Boolean(active && this.hostRef.nativeElement.contains(active));
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }
}

@Component({
  selector: 'dc-editor-sticky-bar',
  template: `
    <div class="se-sticky-bar" role="region" aria-label="Sticky scroll scope headers">
      @for (sticky of lines(); track sticky.lineNumber) {
        <button
          type="button"
          class="se-sticky-row"
          [style.padding-left.px]="sticky.depth * 12 + 76"
          [title]="'Jump to line ' + sticky.lineNumber"
          (click)="lineSelected.emit(sticky.lineNumber)"
        >
          <span class="se-sticky-ln">{{ sticky.lineNumber }}</span>
          <span class="se-sticky-txt">{{ sticky.text }}</span>
        </button>
      }
    </div>
  `,
  styles: `
    .se-sticky-bar {
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface-alt);
      z-index: 5;
    }

    .se-sticky-row {
      display: flex;
      align-items: center;
      gap: 10px;
      border: none;
      background: transparent;
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: calc(var(--ed-font-size, 13px) * 0.92);
      padding: 2px 10px;
      text-align: left;
      cursor: pointer;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .se-sticky-row:hover {
      background: var(--dc-bg-hover);
    }

    .se-sticky-ln {
      color: var(--ed-gutter-fg);
      min-width: 28px;
      text-align: right;
    }
  `,
})
export class EditorStickyBarComponent {
  readonly lines = input.required<readonly StickyLine[]>();
  readonly lineSelected = output<number>();
}
