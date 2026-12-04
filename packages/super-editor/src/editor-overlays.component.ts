import { Component, computed, input, output, signal } from '@angular/core';
import { DcIconComponent, DcSymbolIconComponent } from '@dev-commander/ui-kit';
import { ClipboardHistoryEntry } from './editor-clipboard.service';
import {
  EditorCodeActionItem,
  EditorCompletionItem,
  EditorGitHunk,
  EditorHoverCard,
  EditorPeekLocation,
  EditorSignatureHelp,
} from './editor-intelligence.models';

@Component({
  selector: 'dc-editor-completion-popup',
  imports: [DcSymbolIconComponent, DcIconComponent],
  template: `
    <div class="ov-completion" role="listbox" aria-label="Code completion suggestions">
      <div class="ov-comp-list">
        @for (item of items(); track item.label + item.kind; let idx = $index) {
          <button
            type="button"
            role="option"
            class="ov-comp-row"
            [class.active]="idx === activeIndex()"
            [attr.aria-selected]="idx === activeIndex()"
            (mouseenter)="activeIndexChange.emit(idx)"
            (click)="accepted.emit(item)"
          >
            <dc-symbol-icon [kind]="item.kind" [size]="14" />
            <span class="ov-comp-label">{{ item.label }}</span>
            @if (item.detail) {
              <span class="ov-comp-detail">{{ item.detail }}</span>
            }
          </button>
        }
      </div>
      @if (activeItem()?.documentation; as docs) {
        <aside class="ov-comp-docs" aria-label="Suggestion documentation">
          <div class="ov-comp-docs-head">
            <dc-icon name="info" [size]="12" tone="accent" />
            <span>{{ activeItem()?.label }}</span>
          </div>
          <pre class="ov-comp-docs-body">{{ docs }}</pre>
        </aside>
      }
    </div>
  `,
  styles: `
    .ov-completion {
      position: absolute;
      left: 72px;
      top: 48px;
      z-index: 50;
      display: flex;
      max-width: 560px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .ov-comp-list {
      width: 280px;
      max-height: 220px;
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .ov-comp-row {
      display: flex;
      align-items: center;
      gap: 7px;
      width: 100%;
      padding: 4px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .ov-comp-row.active,
    .ov-comp-row:hover {
      background: var(--dc-bg-selected);
    }

    .ov-comp-label {
      font-family: var(--dc-font-mono);
      font-weight: 600;
    }

    .ov-comp-detail {
      margin-left: auto;
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ov-comp-docs {
      width: 240px;
      border-left: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      padding: 8px;
      font-size: 11px;
    }

    .ov-comp-docs-head {
      display: flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      margin-bottom: 6px;
    }

    .ov-comp-docs-body {
      margin: 0;
      white-space: pre-wrap;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }
  `,
})
export class EditorCompletionPopupComponent {
  readonly items = input.required<readonly EditorCompletionItem[]>();
  readonly activeIndex = input<number>(0);
  readonly activeIndexChange = output<number>();
  readonly accepted = output<EditorCompletionItem>();

  readonly activeItem = computed(() => this.items()[this.activeIndex()] ?? this.items()[0] ?? null);
}

@Component({
  selector: 'dc-editor-peek-zone',
  imports: [DcIconComponent],
  template: `
    <section class="ov-peek" role="region" aria-label="Inline Peek View">
      <header class="ov-peek-header">
        <span class="ov-peek-title">
          <dc-icon name="eye" [size]="13" tone="accent" />
          <span>{{ title() }} ({{ locations().length }})</span>
        </span>
        <button
          type="button"
          class="ov-close-btn"
          aria-label="Close peek view"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>
      <div class="ov-peek-grid">
        <div class="ov-peek-code">
          @if (selectedLocation(); as loc) {
            <div class="ov-peek-path">{{ loc.filePath }}:{{ loc.line }}</div>
            @for (line of loc.snippetLines; track line.lineNumber) {
              <div class="ov-peek-line" [class.target]="line.lineNumber === loc.line">
                <span class="ov-peek-ln">{{ line.lineNumber }}</span>
                <span class="ov-peek-txt">{{ line.text || ' ' }}</span>
              </div>
            }
          }
        </div>
        <div class="ov-peek-refs" role="listbox" aria-label="Peek references">
          @for (
            loc of locations();
            track loc.filePath + ':' + loc.line + ':' + loc.column;
            let idx = $index
          ) {
            <button
              type="button"
              role="option"
              class="ov-peek-ref"
              [class.active]="idx === selectedIdx()"
              [attr.aria-selected]="idx === selectedIdx()"
              (click)="selectedIdx.set(idx)"
              (dblclick)="openLocation.emit(loc)"
            >
              <span class="ov-peek-ref-file">{{ loc.filePath }}</span>
              <span class="ov-peek-ref-pos">:{{ loc.line }}</span>
            </button>
          }
        </div>
      </div>
    </section>
  `,
  styles: `
    .ov-peek {
      margin: 4px 12px 6px 64px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .ov-peek-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 4px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .ov-peek-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .ov-close-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .ov-peek-grid {
      display: grid;
      grid-template-columns: minmax(0, 1fr) 200px;
      max-height: 170px;
    }

    .ov-peek-code {
      overflow: auto;
      padding: 6px 8px;
      background: var(--ed-bg);
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .ov-peek-path {
      font-size: 11px;
      color: var(--dc-text-muted);
      margin-bottom: 4px;
    }

    .ov-peek-line {
      display: flex;
      gap: 10px;
      white-space: pre;
    }

    .ov-peek-line.target {
      background: var(--ed-selection);
      border-radius: 2px;
    }

    .ov-peek-ln {
      color: var(--ed-gutter-fg);
      min-width: 28px;
      text-align: right;
    }

    .ov-peek-refs {
      border-left: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .ov-peek-ref {
      display: flex;
      align-items: center;
      justify-content: space-between;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 11px;
      padding: 4px 6px;
      cursor: pointer;
      text-align: left;
    }

    .ov-peek-ref.active,
    .ov-peek-ref:hover {
      background: var(--dc-bg-selected);
    }

    .ov-peek-ref-pos {
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }
  `,
})
export class EditorPeekZoneComponent {
  readonly title = input<string>('Peek Definition');
  readonly locations = input.required<readonly EditorPeekLocation[]>();
  readonly openLocation = output<EditorPeekLocation>();
  readonly closed = output<void>();

  readonly selectedIdx = signal<number>(0);
  readonly selectedLocation = computed(
    () => this.locations()[this.selectedIdx()] ?? this.locations()[0] ?? null,
  );
}

@Component({
  selector: 'dc-editor-clipboard-popup',
  imports: [DcIconComponent],
  template: `
    <div class="ov-clip" role="dialog" aria-label="Paste from Clipboard History">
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
        type="search"
        class="ov-clip-filter"
        placeholder="Filter copied entries..."
        aria-label="Filter clipboard history"
        [value]="filter()"
        (input)="onFilter($event)"
        (keydown.escape)="closed.emit()"
      />
      <div class="ov-clip-list" role="listbox" aria-label="Copied entries">
        @for (entry of filtered(); track entry.id; let idx = $index) {
          <button
            type="button"
            role="option"
            class="ov-clip-row"
            [class.active]="idx === 0"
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
      right: 20px;
      top: 44px;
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
  readonly selected = output<ClipboardHistoryEntry>();
  readonly closed = output<void>();

  readonly filter = signal<string>('');
  readonly filtered = computed(() => {
    const q = this.filter().trim().toLowerCase();
    if (!q) return this.entries();
    return this.entries().filter((e) => e.text.toLowerCase().includes(q));
  });

  onFilter(event: Event): void {
    this.filter.set((event.target as HTMLInputElement).value);
  }
}

export type EditorOverlayCodeActions = readonly EditorCodeActionItem[];
export type EditorOverlayHover = EditorHoverCard;
export type EditorOverlaySignature = EditorSignatureHelp;
export type EditorOverlayGitHunk = EditorGitHunk;
