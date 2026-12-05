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
import { DcFileIconComponent, DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { RecentLocationEntry } from './productivity.models';
import { ProductivityService } from './productivity.service';

export type CodeTokenKind =
  'plain' | 'keyword' | 'string' | 'comment' | 'number' | 'type' | 'function';

export interface CodeSnippetToken {
  readonly kind: CodeTokenKind;
  readonly text: string;
}

const CODE_KEYWORDS = new Set<string>([
  'export',
  'import',
  'from',
  'const',
  'let',
  'var',
  'function',
  'class',
  'interface',
  'type',
  'return',
  'if',
  'else',
  'for',
  'of',
  'async',
  'await',
  'readonly',
  'private',
  'public',
  'void',
  'pub',
  'fn',
  'struct',
  'impl',
  'enum',
  'match',
  'use',
  'mod',
  'true',
  'false',
  'null',
]);

export function tokenizeSnippetLine(line: string): readonly CodeSnippetToken[] {
  if (!line) {
    return [{ kind: 'plain', text: ' ' }];
  }

  const tokens: CodeSnippetToken[] = [];
  const pattern =
    /(\/\/.*$|\/\*.*?\*\/|'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*"|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

  let lastIdx = 0;
  let match = pattern.exec(line);
  while (match !== null) {
    if (match.index > lastIdx) {
      tokens.push({ kind: 'plain', text: line.slice(lastIdx, match.index) });
    }
    const text = match[0];
    let kind: CodeTokenKind = 'plain';
    if (text.startsWith('//') || text.startsWith('/*')) {
      kind = 'comment';
    } else if (text.startsWith("'") || text.startsWith('"') || text.startsWith('`')) {
      kind = 'string';
    } else if (/^\d/.test(text)) {
      kind = 'number';
    } else if (CODE_KEYWORDS.has(text)) {
      kind = 'keyword';
    } else if (/^[A-Z]/.test(text)) {
      kind = 'type';
    } else if (line[match.index + text.length] === '(') {
      kind = 'function';
    }
    tokens.push({ kind, text });
    lastIdx = match.index + text.length;
    match = pattern.exec(line);
  }

  if (lastIdx < line.length) {
    tokens.push({ kind: 'plain', text: line.slice(lastIdx) });
  }
  return tokens;
}

@Component({
  selector: 'dc-recent-locations',
  imports: [ModalDialogComponent, DcIconComponent, DcFileIconComponent],
  host: {
    '(window:keydown)': 'onWindowKeydown($event)',
  },
  template: `
    <dc-modal-dialog [open]="open()" title="Recent Locations" width="760px" (closed)="close()">
      <div class="dc-recent-locs">
        <div class="dc-recent-toolbar">
          <div class="dc-recent-search">
            <dc-icon name="search" [size]="14" tone="muted" />
            <input
              #filterInput
              type="search"
              class="dc-recent-input"
              placeholder="Filter by file path, symbol, or code snippet..."
              aria-label="Filter recent locations"
              [value]="productivity.recentLocationsFilter()"
              (input)="onFilterInput($event)"
              (keydown)="onKeydown($event)"
            />
          </div>

          <label class="dc-recent-checkbox" for="dc-recent-changed-only">
            <input
              id="dc-recent-changed-only"
              type="checkbox"
              [checked]="productivity.recentLocationsChangedOnly()"
              (change)="onChangedOnlyToggle($event)"
            />
            <span>Show changed only</span>
          </label>

          <span class="dc-recent-counter">
            {{ locations().length }} / {{ productivity.recentLocations().length }}
          </span>
        </div>

        <div class="dc-recent-cards" role="listbox" aria-label="Recent code locations">
          @for (entry of locations(); track entry.id; let idx = $index) {
            <div class="dc-loc-card" [class.selected]="selectedIndex() === idx">
              <div class="dc-loc-card-header">
                <button
                  type="button"
                  role="option"
                  class="dc-loc-select-btn"
                  [attr.aria-selected]="selectedIndex() === idx"
                  (mouseenter)="selectedIndex.set(idx)"
                  (keydown)="onKeydown($event)"
                  (click)="openLocation(entry)"
                >
                  <dc-file-icon [path]="entry.filePath" [size]="15" />
                  <span class="dc-loc-file">{{ entry.fileName }}</span>
                  <span class="dc-loc-rel">{{ entry.relPath }}:{{ entry.line }}</span>
                  @if (entry.label) {
                    <span class="dc-loc-symbol">{{ entry.label }}</span>
                  }
                  @if (entry.changed) {
                    <span class="dc-loc-changed-pill">Changed</span>
                  }
                </button>

                <button
                  type="button"
                  class="dc-loc-remove"
                  [attr.aria-label]="'Remove recent location ' + entry.fileName + ':' + entry.line"
                  title="Remove from Recent Locations"
                  (click)="removeLocation(entry.id)"
                >
                  <dc-icon name="close" [size]="12" />
                </button>
              </div>

              <button
                type="button"
                class="dc-loc-code-btn"
                [attr.aria-label]="'Jump to ' + entry.fileName + ' line ' + entry.line"
                (mouseenter)="selectedIndex.set(idx)"
                (keydown)="onKeydown($event)"
                (click)="openLocation(entry)"
              >
                <div class="dc-loc-code">
                  @for (snippetLine of entry.snippetLines; track snippetLine.lineNumber) {
                    <div class="dc-code-line" [class.active]="!!snippetLine.highlighted">
                      <span class="dc-code-gutter">{{ snippetLine.lineNumber }}</span>
                      <code class="dc-code-text">
                        @for (token of tokenize(snippetLine.text); track $index) {
                          <span [attr.data-tok]="token.kind">{{ token.text }}</span>
                        }
                      </code>
                    </div>
                  }
                </div>
              </button>
            </div>
          } @empty {
            <div class="dc-recent-empty">
              <dc-icon name="history" [size]="18" tone="muted" />
              <span>No recent locations match the active filter.</span>
            </div>
          }
        </div>

        <footer class="dc-recent-footer">
          <span><kbd>Cmd+Shift+E</kbd> Toggle Changed Only</span>
          <span><kbd>Enter</kbd> Jump to location</span>
          <span><kbd>Delete</kbd> Remove card</span>
        </footer>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-recent-locs {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-recent-toolbar {
      display: flex;
      align-items: center;
      gap: 10px;
      flex-wrap: wrap;
    }

    .dc-recent-search {
      flex: 1;
      min-width: 220px;
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
    }

    .dc-recent-search:focus-within {
      border-color: var(--dc-accent);
      box-shadow: var(--dc-focus-ring);
    }

    .dc-recent-input {
      flex: 1;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 13px;
      min-width: 0;
    }

    .dc-recent-input:focus-visible {
      outline: none;
    }

    .dc-recent-checkbox {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      color: var(--dc-text);
      cursor: pointer;
      user-select: none;
    }

    .dc-recent-counter {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-recent-cards {
      display: flex;
      flex-direction: column;
      gap: 8px;
      max-height: 410px;
      overflow-y: auto;
      padding-right: 2px;
    }

    .dc-loc-card {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
    }

    .dc-loc-card.selected {
      border-color: var(--dc-accent);
      box-shadow: 0 0 0 1px var(--dc-accent);
    }

    .dc-loc-card-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-loc-select-btn {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 2px 0;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-loc-select-btn:focus-visible,
    .dc-loc-remove:focus-visible,
    .dc-loc-code-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-loc-file {
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-loc-rel {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-loc-symbol {
      padding: 1px 6px;
      border-radius: 3px;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--syn-function);
      white-space: nowrap;
    }

    .dc-loc-changed-pill {
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-size: 10px;
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-loc-remove {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 22px;
      height: 22px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .dc-loc-remove:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-danger);
    }

    .dc-loc-code-btn {
      display: block;
      width: 100%;
      padding: 0;
      border: none;
      background: var(--ed-bg);
      text-align: left;
      cursor: pointer;
    }

    .dc-loc-code {
      display: flex;
      flex-direction: column;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.5;
      color: var(--ed-text);
    }

    .dc-code-line {
      display: flex;
      align-items: baseline;
      padding: 1px 8px 1px 0;
    }

    .dc-code-line.active {
      background: var(--ed-line-highlight);
    }

    .dc-code-gutter {
      width: 44px;
      padding-right: 10px;
      text-align: right;
      color: var(--ed-gutter-fg);
      background: var(--ed-gutter-bg);
      border-right: 1px solid var(--dc-border-subtle);
      margin-right: 10px;
      user-select: none;
      flex-shrink: 0;
    }

    .dc-code-text {
      white-space: pre;
      overflow: hidden;
      text-overflow: ellipsis;
      min-width: 0;
    }

    .dc-code-text [data-tok='keyword'] {
      color: var(--syn-keyword);
      font-weight: 600;
    }

    .dc-code-text [data-tok='string'] {
      color: var(--syn-string);
    }

    .dc-code-text [data-tok='comment'] {
      color: var(--syn-comment);
      font-style: italic;
    }

    .dc-code-text [data-tok='number'] {
      color: var(--syn-number);
    }

    .dc-code-text [data-tok='type'] {
      color: var(--syn-type);
    }

    .dc-code-text [data-tok='function'] {
      color: var(--syn-function);
    }

    .dc-recent-empty {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 8px;
      padding: 28px 16px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-recent-footer {
      display: flex;
      flex-wrap: wrap;
      gap: 14px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-recent-footer kbd {
      padding: 1px 5px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }
  `,
})
export class RecentLocationsComponent {
  readonly productivity = inject(ProductivityService);

  readonly open = input<boolean>(false);
  readonly locationSelected = output<RecentLocationEntry>();
  readonly closed = output<void>();

  readonly selectedIndex = signal<number>(0);
  readonly locations = computed<readonly RecentLocationEntry[]>(() =>
    this.productivity.filteredRecentLocations(),
  );

  private readonly filterInputRef = viewChild<ElementRef<HTMLInputElement>>('filterInput');

  constructor() {
    effect(() => {
      if (this.open()) {
        this.selectedIndex.set(0);
        queueMicrotask(() => {
          this.filterInputRef()?.nativeElement.focus();
        });
      }
    });
  }

  onFilterInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.setRecentLocationsFilter(inputEl.value);
    this.selectedIndex.set(0);
  }

  onChangedOnlyToggle(event: Event): void {
    const checkbox = event.target as HTMLInputElement;
    this.productivity.setRecentLocationsChangedOnly(checkbox.checked);
    this.selectedIndex.set(0);
  }

  onWindowKeydown(event: KeyboardEvent): void {
    if (!this.open()) {
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === 'e') {
      event.preventDefault();
      event.stopPropagation();
      this.productivity.setRecentLocationsChangedOnly(
        !this.productivity.recentLocationsChangedOnly(),
      );
      this.selectedIndex.set(0);
    }
  }

  onKeydown(event: KeyboardEvent): void {
    if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === 'e') {
      event.preventDefault();
      event.stopPropagation();
      this.productivity.setRecentLocationsChangedOnly(
        !this.productivity.recentLocationsChangedOnly(),
      );
      this.selectedIndex.set(0);
      return;
    }
    const list = this.locations();
    const inputEl = this.filterInputRef()?.nativeElement;
    const inFilterInput =
      inputEl !== undefined && (event.target === inputEl || document.activeElement === inputEl);

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (list.length > 0) {
        this.selectedIndex.update((idx) => (idx + 1) % list.length);
      }
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (list.length > 0) {
        this.selectedIndex.update((idx) => (idx - 1 + list.length) % list.length);
      }
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      const target = list[this.selectedIndex()] ?? list[0];
      if (target) {
        this.openLocation(target);
      }
      return;
    }
    if (event.key === 'Delete' && list.length > 0) {
      if (inFilterInput) {
        return;
      }
      const target = list[this.selectedIndex()];
      if (target) {
        event.preventDefault();
        this.removeLocation(target.id);
      }
    }
  }

  openLocation(entry: RecentLocationEntry): void {
    this.locationSelected.emit(entry);
    this.close();
  }

  removeLocation(id: string): void {
    this.productivity.removeRecentLocation(id);
    this.selectedIndex.update((idx) => Math.max(0, Math.min(idx, this.locations().length - 1)));
  }

  tokenize(line: string): readonly CodeSnippetToken[] {
    return tokenizeSnippetLine(line);
  }

  close(): void {
    this.productivity.setRecentLocationsFilter('');
    this.closed.emit();
  }
}
