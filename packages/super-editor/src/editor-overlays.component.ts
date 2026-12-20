import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  viewChildren,
} from '@angular/core';
import { DcIconComponent, DcSymbolIconComponent } from '@dev-commander/ui-kit';
import { LabelHighlightSegment, splitLabelForHighlight } from './completion-ranking.helper';
import { EditorCompletionItem, EditorPeekLocation } from './editor-intelligence.models';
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

export {
  EditorFloatingOverlaysComponent,
  EditorSnippetChoicesPopupComponent,
} from './editor-floating-overlays.component';
export type {
  EditorOverlayCodeActions,
  EditorOverlayGitHunk,
  EditorOverlayHover,
  EditorOverlaySignature,
} from './editor-floating-overlays.component';
