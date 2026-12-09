import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import type { ClipboardHistoryEntry } from './editor-clipboard.service';
import type { EditorGitHunk } from './editor-intelligence.models';
import { clampOverlayPosition } from './editor-wrap-layout';

@Component({
  selector: 'dc-editor-clipboard-popup',
  imports: [DcIconComponent],
  template: `
    <div
      class="ov-clip"
      role="dialog"
      aria-label="Paste from Clipboard History"
      [style.left.px]="position().leftPx"
      [style.top.px]="position().topPx"
      (keydown)="onKeydown($event)"
    >
      <header class="ov-clip-head">
        <span class="ov-clip-title">
          <dc-icon name="paste" [size]="13" tone="accent" />
          <span>Clipboard History (Cmd+Shift+V)</span>
        </span>
        <button
          type="button"
          class="ov-close-btn"
          aria-label="Close clipboard history"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>
      <input
        #clipFilterInput
        type="search"
        class="ov-clip-filter"
        placeholder="Filter copied entries..."
        aria-label="Filter clipboard history"
        [value]="filter()"
        (input)="onFilter($event)"
      />
      <div class="ov-clip-list" role="listbox" aria-label="Copied entries">
        @for (entry of filtered(); track entry.id; let idx = $index) {
          <button
            type="button"
            role="option"
            class="ov-clip-row"
            [class.active]="idx === clampedActiveIndex()"
            [attr.aria-selected]="idx === clampedActiveIndex()"
            (mouseenter)="activeIndex.set(idx)"
            (click)="selected.emit(entry)"
          >
            <span class="ov-clip-idx">{{ idx + 1 }}</span>
            <span class="ov-clip-preview">{{ entry.preview }}</span>
            <span class="ov-clip-meta">{{ entry.lineCount }}L</span>
          </button>
        } @empty {
          <div class="ov-clip-empty">No clipboard entries yet.</div>
        }
      </div>
    </div>
  `,
  styles: `
    .ov-clip {
      position: absolute;
      z-index: 55;
      width: 360px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .ov-clip-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .ov-clip-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .ov-close-btn {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .ov-clip-filter {
      width: 100%;
      box-sizing: border-box;
      border: none;
      border-bottom: 1px solid var(--dc-border-subtle);
      padding: 6px 10px;
      background: var(--ed-bg);
      color: var(--dc-text);
      font-size: 12px;
    }

    .ov-clip-list {
      max-height: 220px;
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .ov-clip-row {
      display: flex;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      text-align: left;
    }

    .ov-clip-row:hover,
    .ov-clip-row.active {
      background: var(--dc-bg-selected);
    }

    .ov-clip-idx {
      color: var(--dc-accent);
      font-weight: 700;
      min-width: 14px;
    }

    .ov-clip-preview {
      flex: 1;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ov-clip-meta {
      color: var(--dc-text-muted);
    }

    .ov-clip-empty {
      padding: 12px;
      font-size: 12px;
      color: var(--dc-text-muted);
      text-align: center;
    }
  `,
})
export class EditorClipboardPopupComponent {
  readonly entries = input.required<readonly ClipboardHistoryEntry[]>();
  readonly anchorLeft = input<number>(120);
  readonly anchorTop = input<number>(36);
  readonly lineHeightPx = input<number>(20);
  readonly containerWidth = input<number>(800);
  readonly containerHeight = input<number>(500);
  readonly selected = output<ClipboardHistoryEntry>();
  readonly closed = output<void>();

  readonly filter = signal<string>('');
  readonly activeIndex = signal<number>(0);
  private readonly filterInputRef = viewChild<ElementRef<HTMLInputElement>>('clipFilterInput');

  constructor() {
    effect(() => {
      const inputEl = this.filterInputRef()?.nativeElement;
      if (inputEl) {
        queueMicrotask(() => inputEl.focus());
      }
    });
  }
  readonly filtered = computed(() => {
    const q = this.filter().trim().toLowerCase();
    if (!q) return this.entries();
    return this.entries().filter((e) => e.text.toLowerCase().includes(q));
  });
  readonly clampedActiveIndex = computed(() => {
    const len = this.filtered().length;
    if (len === 0) return 0;
    return Math.max(0, Math.min(this.activeIndex(), len - 1));
  });
  readonly position = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      364,
      280,
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  onFilter(event: Event): void {
    this.filter.set((event.target as HTMLInputElement).value);
    this.activeIndex.set(0);
  }

  onKeydown(event: KeyboardEvent): void {
    const list = this.filtered();
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.closed.emit();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (list.length > 0) {
        this.activeIndex.set((this.clampedActiveIndex() + 1) % list.length);
      }
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (list.length > 0) {
        this.activeIndex.set((this.clampedActiveIndex() - 1 + list.length) % list.length);
      }
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      const chosen = list[this.clampedActiveIndex()];
      if (chosen) {
        this.selected.emit(chosen);
      }
    }
  }
}

@Component({
  selector: 'dc-editor-hunk-peek',
  imports: [DcIconComponent],
  host: {
    '(keydown.escape)': 'onEscape($event)',
  },
  template: `
    <div class="se-hunk-peek" role="region" aria-label="Inline Git diff hunk">
      <div class="se-hunk-header">
        <span>Git {{ hunk().kind }} hunk (L{{ hunk().startLine }}-{{ hunk().endLine }})</span>
        <div class="se-hunk-actions">
          <button type="button" class="ov-btn" (click)="stageHunk.emit(hunk())">Stage Hunk</button>
          <button type="button" class="ov-btn" (click)="revertHunk.emit(hunk())">
            Revert Hunk
          </button>
          <button
            type="button"
            class="ov-icon-btn"
            aria-label="Close hunk diff"
            (click)="closed.emit()"
          >
            <dc-icon name="close" [size]="12" />
          </button>
        </div>
      </div>
      <pre class="se-hunk-orig">{{ originalText() }}</pre>
    </div>
  `,
  styles: `
    .se-hunk-peek {
      margin: 3px 14px 4px 74px;
      border: 1px solid var(--dc-border);
      border-left: 3px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      overflow: hidden;
    }

    .se-hunk-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      font-size: 11px;
      font-weight: 600;
    }

    .se-hunk-actions {
      display: inline-flex;
      gap: 4px;
    }

    .se-hunk-orig {
      margin: 0;
      padding: 6px 10px;
      background: var(--ed-diff-removed);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow-x: auto;
    }

    .ov-btn,
    .ov-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .ov-btn:hover,
    .ov-icon-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }
  `,
})
export class EditorHunkPeekComponent {
  readonly hunk = input.required<EditorGitHunk>();
  readonly stageHunk = output<EditorGitHunk>();
  readonly revertHunk = output<EditorGitHunk>();
  readonly closed = output<void>();

  readonly originalText = computed(
    () => this.hunk().originalLines.join('\n') || '(empty original)',
  );

  onEscape(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.closed.emit();
  }
}
