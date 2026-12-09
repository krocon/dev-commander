import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  viewChild,
  viewChildren,
} from '@angular/core';
import { DcIconComponent, DcSymbolIconComponent } from '@dev-commander/ui-kit';
import { LabelHighlightSegment, splitLabelForHighlight } from './completion-ranking.helper';
import { ClipboardHistoryEntry } from './editor-clipboard.service';
import {
  EditorCodeActionItem,
  EditorCompletionItem,
  EditorGitHunk,
  EditorHoverCard,
  EditorPeekLocation,
  EditorSignatureHelp,
} from './editor-intelligence.models';
import { clampOverlayPosition } from './editor-wrap-layout';
import { DcSafeHtmlDirective } from './safe-html.directive';
import { renderMarkdownGfm } from './structured-modes';

@Component({
  selector: 'dc-editor-completion-popup',
  imports: [DcSymbolIconComponent, DcIconComponent, DcSafeHtmlDirective],
  template: `
    <div
      class="ov-completion"
      [style.left.px]="position().leftPx"
      [style.top.px]="position().topPx"
    >
      <div class="ov-comp-main">
        @if (smartMode()) {
          <div class="ov-comp-smart-bar" role="status" aria-live="polite">
            <span class="ov-comp-smart-badge">Smart</span>
            @if (expectedTypeLabel(); as expectedType) {
              <span class="ov-comp-smart-type">Expected: {{ expectedType }}</span>
            }
          </div>
        }
        @if (smartFallbackMessage(); as fallbackMsg) {
          <div class="ov-comp-smart-fallback">{{ fallbackMsg }}</div>
        }
        <div
          id="dc-comp-listbox"
          class="ov-comp-list"
          role="listbox"
          aria-label="Code completion suggestions"
          [attr.aria-activedescendant]="activeOptionId()"
        >
          @for (
            item of items();
            track item.label +
              ':' +
              item.kind +
              ':' +
              (item.labelDetails?.description ?? '') +
              ':' +
              $index;
            let idx = $index
          ) {
            <button
              #compRow
              type="button"
              role="option"
              class="ov-comp-row"
              [id]="'dc-comp-opt-' + idx"
              [class.active]="idx === activeIndex()"
              [class.deprecated]="item.deprecated"
              [class.smart-match]="smartMode() && item.matchesExpectedType"
              [attr.aria-selected]="idx === activeIndex()"
              (mouseenter)="activeIndexChange.emit(idx)"
              (click)="accepted.emit(item)"
            >
              <dc-symbol-icon [kind]="item.kind" [size]="14" />
              <span class="ov-comp-label-wrap">
                <span class="ov-comp-label">
                  @for (seg of labelSegments(item); track $index) {
                    @if (seg.matched) {
                      <mark class="ov-comp-match">{{ seg.text }}</mark>
                    } @else {
                      <span>{{ seg.text }}</span>
                    }
                  }
                </span>
                @if (item.labelDetails?.detail; as sigDetail) {
                  <span class="ov-comp-sig">{{ sigDetail }}</span>
                }
              </span>
              @if (secondaryLabel(item); as desc) {
                <span class="ov-comp-detail">{{ desc }}</span>
              }
              @if (item.sourceLabel; as src) {
                <span class="ov-comp-source" [title]="'Source: ' + src">{{ src }}</span>
              }
            </button>
          }
        </div>
        <footer class="ov-comp-footer">
          <span class="ov-comp-hint">Enter: Insert · Tab: Replace</span>
          <button
            type="button"
            class="ov-comp-docs-toggle"
            [attr.aria-pressed]="showDocs()"
            aria-label="Toggle documentation panel (Ctrl+Q)"
            (click)="toggleDocs.emit()"
          >
            <dc-icon name="info" [size]="11" />
            <span>Docs</span>
          </button>
        </footer>
      </div>
      @if (showDocs() && activeDocsHtml(); as docsHtml) {
        <aside class="ov-comp-docs" aria-label="Suggestion documentation">
          <div class="ov-comp-docs-head">
            <dc-icon name="info" [size]="12" tone="accent" />
            <span class="ov-comp-docs-title">{{ activeItem()?.label }}</span>
          </div>
          @if (activeItem()?.detail; as activeDetail) {
            <div class="ov-comp-docs-sig">{{ activeDetail }}</div>
          }
          <div class="ov-comp-docs-body" [dcSafeHtml]="docsHtml"></div>
        </aside>
      }
    </div>
  `,
  styles: `
    .ov-completion {
      position: absolute;
      z-index: 50;
      display: flex;
      max-width: 620px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .ov-comp-main {
      display: flex;
      flex-direction: column;
      width: 320px;
      min-width: 0;
    }

    .ov-comp-list {
      max-height: 224px;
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

    .ov-comp-row.deprecated .ov-comp-label {
      text-decoration: line-through;
      opacity: 0.72;
    }

    .ov-comp-row.smart-match {
      border-left: 2px solid var(--dc-accent);
      padding-left: 6px;
    }

    .ov-comp-smart-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 10px;
    }

    .ov-comp-smart-badge {
      display: inline-flex;
      align-items: center;
      padding: 0 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      color: var(--dc-accent);
      font-weight: 600;
      letter-spacing: 0.02em;
    }

    .ov-comp-smart-type {
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ov-comp-smart-fallback {
      padding: 3px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 10px;
    }

    .ov-comp-label-wrap {
      display: inline-flex;
      align-items: baseline;
      gap: 3px;
      min-width: 0;
      overflow: hidden;
    }

    .ov-comp-label {
      font-family: var(--dc-font-mono);
      font-weight: 600;
      white-space: nowrap;
    }

    .ov-comp-match {
      background: var(--ed-match-bg);
      color: var(--ed-match-fg);
      font-weight: 700;
      border-radius: 2px;
      padding: 0;
    }

    .ov-comp-sig {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ov-comp-detail {
      margin-left: auto;
      padding-left: 8px;
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      flex-shrink: 1;
      max-width: 130px;
    }

    .ov-comp-source {
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 9.5px;
      font-weight: 600;
      flex-shrink: 0;
    }

    .ov-comp-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 3px 8px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .ov-comp-docs-toggle {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text-muted);
      border-radius: var(--dc-radius-sm);
      padding: 1px 5px;
      font-size: 10px;
      cursor: pointer;
    }

    .ov-comp-docs-toggle:hover,
    .ov-comp-docs-toggle[aria-pressed='true'] {
      color: var(--dc-text);
      border-color: var(--dc-accent);
    }

    .ov-comp-docs {
      width: 268px;
      max-height: 252px;
      overflow-y: auto;
      border-left: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      padding: 8px 10px;
      font-size: 11px;
    }

    .ov-comp-docs-head {
      display: flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      margin-bottom: 4px;
    }

    .ov-comp-docs-title {
      font-family: var(--dc-font-mono);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ov-comp-docs-sig {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      padding: 3px 6px;
      margin-bottom: 6px;
      word-break: break-word;
    }

    .ov-comp-docs-body {
      margin: 0;
      font-size: 11px;
      line-height: 1.45;
      color: var(--dc-text-muted);
      word-break: break-word;
    }

    .ov-comp-docs-body :is(p, ul, ol, pre) {
      margin: 0 0 6px;
    }

    .ov-comp-docs-body code {
      font-family: var(--dc-font-mono);
      font-size: 10.5px;
      background: var(--dc-bg-surface);
      padding: 0 3px;
      border-radius: 3px;
    }

    .ov-comp-docs-body pre {
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      padding: 5px 6px;
      overflow-x: auto;
    }
  `,
})
export class EditorCompletionPopupComponent {
  readonly items = input.required<readonly EditorCompletionItem[]>();
  readonly activeIndex = input<number>(0);
  readonly showDocs = input<boolean>(true);
  readonly smartMode = input<boolean>(false);
  readonly expectedTypeLabel = input<string | null>(null);
  readonly smartFallbackMessage = input<string | null>(null);
  readonly anchorLeft = input<number>(72);
  readonly anchorTop = input<number>(28);
  readonly lineHeightPx = input<number>(20);
  readonly containerWidth = input<number>(800);
  readonly containerHeight = input<number>(500);
  readonly activeIndexChange = output<number>();
  readonly accepted = output<EditorCompletionItem>();
  readonly toggleDocs = output<void>();

  private readonly rowRefs = viewChildren<ElementRef<HTMLButtonElement>>('compRow');

  readonly activeItem = computed(() => this.items()[this.activeIndex()] ?? this.items()[0] ?? null);
  readonly activeOptionId = computed(() =>
    this.items().length > 0 ? `dc-comp-opt-${Math.max(0, this.activeIndex())}` : null,
  );
  readonly activeDocsHtml = computed(() => {
    const item = this.activeItem();
    const docs = item?.documentation?.trim();
    if (!docs) {
      return '';
    }
    return renderMarkdownGfm(docs).html;
  });

  readonly position = computed(() => {
    const hasDocs = this.showDocs() && Boolean(this.activeDocsHtml());
    return clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      hasDocs ? 592 : 324,
      256,
      this.containerWidth(),
      this.containerHeight(),
    );
  });

  constructor() {
    effect(() => {
      const idx = this.activeIndex();
      const rows = this.rowRefs();
      const target = rows[idx]?.nativeElement;
      if (target && typeof target.scrollIntoView === 'function') {
        target.scrollIntoView({ block: 'nearest' });
      }
    });
  }

  labelSegments(item: EditorCompletionItem): readonly LabelHighlightSegment[] {
    return splitLabelForHighlight(item.label, item.matchIndices);
  }

  secondaryLabel(item: EditorCompletionItem): string | null {
    if (item.labelDetails?.description) {
      return item.labelDetails.description;
    }
    if (item.autoImport) {
      const fromMatch = /from\s+['"]([^'"]+)['"]/.exec(item.autoImport);
      if (fromMatch?.[1]) {
        return fromMatch[1];
      }
    }
    if (!item.labelDetails?.detail && item.detail) {
      return item.detail;
    }
    return null;
  }
}

@Component({
  selector: 'dc-editor-peek-zone',
  imports: [DcIconComponent],
  template: `
    <section
      class="ov-peek"
      role="dialog"
      aria-labelledby="dc-peek-title"
      (keydown)="onPeekKeydown($event)"
    >
      <header class="ov-peek-header">
        <span id="dc-peek-title" class="ov-peek-title">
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
        <div
          class="ov-peek-refs"
          role="listbox"
          aria-label="Peek references"
          [attr.aria-activedescendant]="activeRefId()"
        >
          @for (
            loc of locations();
            track loc.filePath + ':' + loc.line + ':' + loc.column;
            let idx = $index
          ) {
            <button
              type="button"
              role="option"
              class="ov-peek-ref"
              [id]="'dc-peek-ref-' + idx"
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
  readonly activeRefId = computed(() =>
    this.locations().length > 0 ? `dc-peek-ref-${this.selectedIdx()}` : null,
  );

  constructor() {
    effect(() => {
      void this.locations();
      this.selectedIdx.set(0);
    });
  }

  onPeekKeydown(event: KeyboardEvent): void {
    const locs = this.locations();
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.closed.emit();
      return;
    }
    if (locs.length === 0) return;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.selectedIdx.update((i) => (i + 1) % locs.length);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.selectedIdx.update((i) => (i - 1 + locs.length) % locs.length);
    } else if (event.key === 'Enter') {
      const target = this.selectedLocation();
      if (target) {
        event.preventDefault();
        this.openLocation.emit(target);
      }
    }
  }
}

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

export type EditorOverlayCodeActions = readonly EditorCodeActionItem[];
export type EditorOverlayHover = EditorHoverCard;
export type EditorOverlaySignature = EditorSignatureHelp;
export type EditorOverlayGitHunk = EditorGitHunk;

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

@Component({
  selector: 'dc-editor-floating-overlays',
  imports: [DcIconComponent],
  template: `
    @if (signatureHelp(); as sig) {
      <div
        id="dc-sig-help-tooltip"
        class="se-sig-popup"
        role="tooltip"
        aria-live="polite"
        aria-label="Parameter hints"
        [style.left.px]="signaturePos().leftPx"
        [style.top.px]="signaturePos().topPx"
      >
        <span class="se-sig-text">{{ sig.signatures[sig.activeSignature]?.label }}</span>
        <button
          type="button"
          class="ov-icon-btn"
          aria-label="Close parameter hints"
          (click)="signatureClosed.emit()"
        >
          <dc-icon name="close" [size]="11" />
        </button>
      </div>
    }

    @if (hoverCard(); as hover) {
      <div
        id="dc-hover-tooltip"
        class="se-hover-card"
        role="tooltip"
        aria-label="Symbol documentation"
        [style.left.px]="hoverPos().leftPx"
        [style.top.px]="hoverPos().topPx"
      >
        <div class="se-hover-head">
          <code>{{ hover.signature }}</code>
          <button
            type="button"
            class="ov-icon-btn"
            aria-label="Close hover card"
            (click)="hoverClosed.emit()"
          >
            <dc-icon name="close" [size]="11" />
          </button>
        </div>
        <p class="se-hover-doc">{{ hover.documentation }}</p>
        <div class="se-hover-links">
          <button type="button" class="ov-btn" (click)="peekRequested.emit()">
            Peek Definition
          </button>
          <button type="button" class="ov-btn" (click)="renameRequested.emit()">Rename (F2)</button>
        </div>
      </div>
    }

    @if (codeActionsOpen() && codeActions().length > 0) {
      <div
        #codeActionsMenu
        class="se-code-actions"
        role="menu"
        tabindex="-1"
        aria-label="Code Actions and Quick Fixes"
        [style.left.px]="codeActionsPos().leftPx"
        [style.top.px]="codeActionsPos().topPx"
        (keydown)="onCodeActionKeydown($event)"
      >
        @for (action of codeActions(); track action.id; let idx = $index) {
          <button
            #codeActionBtn
            type="button"
            role="menuitem"
            class="se-ca-item"
            [class.active]="idx === activeCodeActionIdx()"
            (mouseenter)="activeCodeActionIdx.set(idx)"
            (click)="codeActionSelected.emit(action)"
          >
            <dc-icon
              [name]="
                action.category === 'ai'
                  ? 'sparkles'
                  : action.category === 'quickfix'
                    ? 'lightbulb'
                    : 'wand'
              "
              [size]="13"
              tone="accent"
            />
            <span>{{ action.title }}</span>
          </button>
        }
      </div>
    }

    @if (inlineRenameOpen()) {
      <form
        class="se-rename-box"
        role="dialog"
        aria-label="Rename symbol"
        [style.left.px]="renamePos().leftPx"
        [style.top.px]="renamePos().topPx"
        (submit)="onRenameSubmit($event)"
      >
        <dc-icon name="edit" [size]="13" tone="accent" />
        <input
          #renameInput
          type="text"
          class="se-rename-input"
          aria-label="New symbol name"
          [value]="inlineRenameDraft()"
          (input)="onRenameInput($event)"
          (keydown.escape)="onRenameEscape($event)"
        />
        <button type="submit" class="ov-btn active">Rename</button>
        <button
          type="button"
          class="ov-icon-btn"
          aria-label="Cancel rename"
          (click)="renameCanceled.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </form>
    }
  `,
  styles: `
    .se-sig-popup,
    .se-hover-card,
    .se-code-actions,
    .se-rename-box {
      position: absolute;
      z-index: 48;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
    }

    .se-sig-popup {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      padding: 4px 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .se-hover-card {
      max-width: 420px;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .se-hover-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .se-hover-doc {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .se-hover-links {
      display: flex;
      gap: 6px;
    }

    .se-code-actions {
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
      min-width: 240px;
    }

    .se-ca-item {
      display: flex;
      align-items: center;
      gap: 7px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      padding: 5px 8px;
      text-align: left;
      cursor: pointer;
    }

    .se-ca-item.active,
    .se-ca-item:hover {
      background: var(--dc-bg-selected);
    }

    .se-rename-box {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
    }

    .se-rename-input {
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      padding: 3px 6px;
      width: 180px;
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
      padding: 3px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .ov-btn:hover,
    .ov-icon-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .ov-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }
  `,
})
export class EditorFloatingOverlaysComponent {
  readonly signatureHelp = input<EditorSignatureHelp | null>(null);
  readonly hoverCard = input<EditorHoverCard | null>(null);
  readonly codeActionsOpen = input<boolean>(false);
  readonly codeActions = input<readonly EditorCodeActionItem[]>([]);
  readonly inlineRenameOpen = input<boolean>(false);
  readonly inlineRenameDraft = input<string>('');
  readonly anchorLeft = input<number>(84);
  readonly anchorTop = input<number>(28);
  readonly hoverAnchorLeft = input<number | null>(null);
  readonly hoverAnchorTop = input<number | null>(null);
  readonly lineHeightPx = input<number>(20);
  readonly containerWidth = input<number>(800);
  readonly containerHeight = input<number>(500);

  readonly signatureClosed = output<void>();
  readonly hoverClosed = output<void>();
  readonly peekRequested = output<void>();
  readonly renameRequested = output<void>();
  readonly codeActionSelected = output<EditorCodeActionItem>();
  readonly codeActionsClosed = output<void>();
  readonly renameDraftChange = output<string>();
  readonly renameCommitted = output<void>();
  readonly renameCanceled = output<void>();

  readonly activeCodeActionIdx = signal<number>(0);
  private readonly renameInputRef = viewChild<ElementRef<HTMLInputElement>>('renameInput');
  private readonly codeActionsMenuRef = viewChild<ElementRef<HTMLElement>>('codeActionsMenu');
  private readonly codeActionBtnRefs = viewChildren<ElementRef<HTMLButtonElement>>('codeActionBtn');

  constructor() {
    effect(() => {
      if (this.inlineRenameOpen()) {
        queueMicrotask(() => {
          const el = this.renameInputRef()?.nativeElement;
          if (el) {
            el.focus();
            el.select();
          }
        });
      }
    });

    effect(() => {
      if (this.codeActionsOpen() && this.codeActions().length > 0) {
        this.activeCodeActionIdx.set(0);
        queueMicrotask(() => {
          const firstBtn = this.codeActionBtnRefs()[0]?.nativeElement;
          if (firstBtn) {
            firstBtn.focus();
          } else {
            this.codeActionsMenuRef()?.nativeElement.focus();
          }
        });
      }
    });
  }

  readonly signaturePos = computed(() => {
    // Prefer placing signature help directly ABOVE the caret line when room exists.
    const aboveTop = this.anchorTop() - 36;
    if (aboveTop >= 8) {
      return {
        leftPx: Math.max(8, Math.min(this.anchorLeft(), Math.max(8, this.containerWidth() - 320))),
        topPx: aboveTop,
      };
    }
    return clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      320,
      34,
      this.containerWidth(),
      this.containerHeight(),
    );
  });

  readonly hoverPos = computed(() =>
    clampOverlayPosition(
      this.hoverAnchorLeft() ?? this.anchorLeft(),
      this.hoverAnchorTop() ?? this.anchorTop(),
      this.lineHeightPx(),
      420,
      140,
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  readonly codeActionsPos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      260,
      Math.min(240, Math.max(56, this.codeActions().length * 30 + 16)),
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  readonly renamePos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      290,
      44,
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  onCodeActionKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.codeActionsClosed.emit();
      return;
    }
    const items = this.codeActions();
    if (items.length === 0) return;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const nextIdx = (this.activeCodeActionIdx() + 1) % items.length;
      this.activeCodeActionIdx.set(nextIdx);
      this.codeActionBtnRefs()[nextIdx]?.nativeElement.focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const nextIdx = (this.activeCodeActionIdx() - 1 + items.length) % items.length;
      this.activeCodeActionIdx.set(nextIdx);
      this.codeActionBtnRefs()[nextIdx]?.nativeElement.focus();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const item = items[this.activeCodeActionIdx()];
      if (item) this.codeActionSelected.emit(item);
    }
  }

  onRenameEscape(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.renameCanceled.emit();
  }

  onRenameInput(event: Event): void {
    this.renameDraftChange.emit((event.target as HTMLInputElement).value);
  }

  onRenameSubmit(event: Event): void {
    event.preventDefault();
    this.renameCommitted.emit();
  }
}

@Component({
  selector: 'dc-editor-snippet-choices-popup',
  template: `
    @if (open() && choices().length > 0) {
      <div
        class="ov-snippet-choices"
        role="listbox"
        aria-label="Snippet choice values"
        [style.left.px]="popupPos().leftPx"
        [style.top.px]="popupPos().topPx"
      >
        @for (choice of choices(); track choice; let idx = $index) {
          <button
            type="button"
            class="ov-choice-row"
            role="option"
            [class.active]="idx === selectedIndex()"
            [attr.aria-selected]="idx === selectedIndex()"
            (mousedown)="$event.preventDefault(); choiceSelected.emit(choice)"
          >
            {{ choice }}
          </button>
        }
      </div>
    }
  `,
  styles: [
    `
      .ov-snippet-choices {
        position: absolute;
        z-index: 44;
        min-width: 120px;
        max-width: 240px;
        max-height: 180px;
        overflow-y: auto;
        padding: 3px;
        background: var(--dc-bg-elevated);
        border: 1px solid var(--dc-border);
        border-radius: 5px;
        box-shadow: var(--dc-shadow-md);
        display: flex;
        flex-direction: column;
        gap: 1px;
      }
      .ov-choice-row {
        display: flex;
        align-items: center;
        width: 100%;
        padding: 3px 8px;
        border: 0;
        border-radius: 3px;
        background: transparent;
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
        text-align: left;
        cursor: pointer;
      }
      .ov-choice-row:hover {
        background: var(--dc-bg-hover);
      }
      .ov-choice-row.active {
        background: var(--dc-accent-subtle);
        color: var(--dc-text);
        font-weight: 600;
      }
    `,
  ],
})
export class EditorSnippetChoicesPopupComponent {
  readonly open = input(false);
  readonly choices = input<readonly string[]>([]);
  readonly selectedIndex = input(0);
  readonly anchorLeft = input(0);
  readonly anchorTop = input(0);
  readonly lineHeightPx = input(20);
  readonly containerWidth = input(800);
  readonly containerHeight = input(600);

  readonly choiceSelected = output<string>();

  readonly popupPos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      180,
      Math.min(180, this.choices().length * 24 + 12),
      this.containerWidth(),
      this.containerHeight(),
    ),
  );
}
