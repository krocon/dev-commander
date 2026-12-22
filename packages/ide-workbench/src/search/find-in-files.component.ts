import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DataGridComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  GeMouseEvent,
  SelectionModel,
  TableApi,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px200,
  px300,
  px80,
} from '@guiexpert/table';
import {
  ReplaceSummary,
  SearchReplaceService,
  SearchScopeKind,
  WorkspaceSearchHit,
} from './search-replace.service';

interface SearchGridRow {
  readonly index: number;
  readonly selected: string;
  readonly relPath: string;
  readonly location: string;
  readonly snippet: string;
}

interface HighlightSegment {
  readonly before: string;
  readonly match: string;
  readonly after: string;
}

@Component({
  selector: 'dc-find-in-files',
  imports: [DataGridComponent],
  template: `
    <section class="dc-find" aria-label="Find and Replace in Files">
      <header class="dc-find-header">
        <div class="dc-find-tabs" role="tablist" aria-label="Search mode">
          <button
            type="button"
            role="tab"
            class="dc-mode-tab"
            [class.active]="!replaceMode()"
            [attr.aria-selected]="!replaceMode()"
            (click)="replaceMode.set(false)"
          >
            Find in Files
          </button>
          <button
            type="button"
            role="tab"
            class="dc-mode-tab"
            [class.active]="replaceMode()"
            [attr.aria-selected]="replaceMode()"
            (click)="replaceMode.set(true)"
          >
            Replace in Files
          </button>
        </div>

        <div class="dc-find-header-actions">
          <button
            type="button"
            class="dc-tool-btn"
            [class.active]="searchService.pinnedToFindWindow()"
            [attr.aria-pressed]="searchService.pinnedToFindWindow()"
            (click)="toggleOpenInFindWindow()"
          >
            {{
              searchService.pinnedToFindWindow()
                ? 'Pinned in Find Window'
                : 'Open in Find Tool Window'
            }}
          </button>
        </div>
      </header>

      <form class="dc-find-controls" (submit)="onSubmit($event)">
        <div class="dc-input-row">
          <input
            #findQueryInput
            type="search"
            class="dc-text-input"
            placeholder="Search in project..."
            aria-label="Search query"
            [value]="searchService.query()"
            (input)="onQueryInput($event)"
          />

          <div class="dc-option-group" role="group" aria-label="Match options">
            <button
              type="button"
              class="dc-toggle-btn"
              title="Match Case (Cc)"
              aria-label="Match Case"
              [class.active]="searchService.caseSensitive()"
              [attr.aria-pressed]="searchService.caseSensitive()"
              (click)="toggleOption('caseSensitive')"
            >
              Cc
            </button>
            <button
              type="button"
              class="dc-toggle-btn"
              title="Whole Words (W)"
              aria-label="Whole Words"
              [class.active]="searchService.wholeWord()"
              [attr.aria-pressed]="searchService.wholeWord()"
              (click)="toggleOption('wholeWord')"
            >
              W
            </button>
            <button
              type="button"
              class="dc-toggle-btn"
              title="Regular Expression (.*)"
              aria-label="Regular Expression"
              [class.active]="searchService.regex()"
              [attr.aria-pressed]="searchService.regex()"
              (click)="toggleOption('regex')"
            >
              .*
            </button>
          </div>

          <button type="submit" class="dc-primary-btn" [disabled]="!searchService.query().trim()">
            Search
          </button>

          @if (searchService.searching()) {
            <button type="button" class="dc-tool-btn" (click)="searchService.cancelSearch()">
              Cancel
            </button>
          }
        </div>

        @if (replaceMode()) {
          <div class="dc-input-row">
            <input
              type="text"
              class="dc-text-input"
              placeholder="Replace with..."
              aria-label="Replacement text"
              [value]="searchService.replacement()"
              (input)="onReplacementInput($event)"
            />
            <button
              type="button"
              class="dc-danger-btn"
              [disabled]="searchService.selectedFilePathsForReplace().length === 0"
              (click)="runReplaceSelected()"
            >
              Replace in {{ searchService.selectedFilePathsForReplace().length }} file(s)
            </button>
          </div>
        }

        <div class="dc-filter-row">
          <label class="dc-inline-field">
            <span class="dc-field-label">Scope</span>
            <select
              class="dc-select"
              aria-label="Search scope"
              [value]="searchService.scopeKind()"
              (change)="onScopeKindChange($event)"
            >
              <option value="project">Project</option>
              <option value="directory">Directory</option>
              <option value="openFiles">Open Files</option>
            </select>
          </label>

          @if (searchService.scopeKind() === 'directory') {
            <input
              type="text"
              class="dc-text-input dc-mask-input"
              placeholder="e.g. packages/ide-workbench"
              aria-label="Scope directory"
              [value]="searchService.scopeDirectory()"
              (input)="onScopeDirectoryInput($event)"
            />
          }

          <label class="dc-inline-field dc-mask-field">
            <span class="dc-field-label">File mask</span>
            <input
              type="text"
              class="dc-text-input dc-mask-input"
              placeholder="*.ts, !*.spec.ts"
              aria-label="File mask"
              [value]="searchService.fileMaskInput()"
              (input)="onFileMaskInput($event)"
            />
          </label>
        </div>
      </form>

      @if (searchService.errorMessage(); as err) {
        <div class="dc-banner dc-banner-error" role="alert">{{ err }}</div>
      }

      @if (searchService.lastReplaceSummary(); as summary) {
        <div class="dc-banner dc-banner-info" role="status">
          Replaced {{ summary.totalReplacements }} occurrence(s) across
          {{ summary.filesModified }} file(s) ({{ summary.historySnapshotIds.length }} Local History
          backup snapshot(s) saved).
        </div>
      }

      <div class="dc-status-strip" aria-live="polite">
        <span>
          {{ searchService.hits().length }} match(es) in
          {{ searchService.matchedFilePaths().length }} file(s)
        </span>
        @if (searchService.lastStats(); as stats) {
          <span>
            Scanned {{ stats.filesSearched }} files
            @if (stats.truncated) {
              (truncated at limit)
            }
            @if (stats.cancelled) {
              (cancelled)
            }
          </span>
        }
      </div>

      <div class="dc-find-split">
        <div class="dc-results-pane">
          <div
            class="dc-grid-wrapper"
            (dblclick)="openSelectedHit()"
            (keydown.enter)="openSelectedHit()"
          >
            <dc-data-grid
              ariaLabel="Search results"
              [tableModel]="tableModel()"
              [tableOptions]="tableOptions"
              [(tableApi)]="tableApi"
            />
          </div>

          @if (replaceMode() && searchService.matchedFilePaths().length > 0) {
            <div class="dc-file-selection-bar" role="group" aria-label="Select files for replace">
              <span class="dc-field-label">Include files:</span>
              @for (filePath of searchService.matchedFilePaths(); track filePath) {
                <label class="dc-file-chip">
                  <input
                    type="checkbox"
                    [checked]="searchService.isFileSelectedForReplace(filePath)"
                    (change)="searchService.toggleFileSelectionForReplace(filePath)"
                  />
                  <span>{{ shortFileName(filePath) }}</span>
                </label>
              }
            </div>
          }
        </div>

        <section class="dc-preview-pane" aria-label="Match preview">
          @if (searchService.selectedHit(); as hit) {
            <header class="dc-preview-header">
              <span class="dc-preview-path" [title]="hit.filePath">
                {{ hit.relPath }}:{{ hit.lineNumber }}:{{ hit.column }}
              </span>
              <div class="dc-preview-actions">
                <button
                  type="button"
                  class="dc-tool-btn"
                  [disabled]="searchService.selectedHitIndex() <= 0"
                  (click)="stepSelection(-1)"
                >
                  Prev
                </button>
                <button
                  type="button"
                  class="dc-tool-btn"
                  [disabled]="searchService.selectedHitIndex() >= searchService.hits().length - 1"
                  (click)="stepSelection(1)"
                >
                  Next
                </button>
                <button type="button" class="dc-primary-btn" (click)="openHit(hit)">
                  Open Match
                </button>
              </div>
            </header>

            <div class="dc-preview-code" role="region" aria-label="Code preview">
              @for (line of previewLines(); track line.lineNumber) {
                <div class="dc-preview-line" [class.active]="line.lineNumber === hit.lineNumber">
                  <span class="dc-preview-gutter">{{ line.lineNumber }}</span>
                  <span class="dc-preview-text">
                    @if (line.lineNumber === hit.lineNumber) {
                      <span>{{ highlightedSegment().before }}</span>
                      <mark class="dc-preview-mark">{{ highlightedSegment().match }}</mark>
                      <span>{{ highlightedSegment().after }}</span>
                    } @else {
                      {{ line.text }}
                    }
                  </span>
                </div>
              }
            </div>
          } @else {
            <div class="dc-preview-empty">
              Run a search to inspect matching lines and live context preview.
            </div>
          }
        </section>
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

    .dc-find {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-find-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 3px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-find-tabs {
      display: flex;
      gap: 4px;
    }

    .dc-mode-tab {
      padding: 4px 10px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-mode-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-find-controls {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 4px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-input-row,
    .dc-filter-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-text-input,
    .dc-select {
      height: 26px;
      padding: 2px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-text-input {
      flex: 1;
      min-width: 140px;
    }

    .dc-text-input:focus-visible,
    .dc-select:focus-visible,
    .dc-toggle-btn:focus-visible,
    .dc-tool-btn:focus-visible,
    .dc-primary-btn:focus-visible,
    .dc-danger-btn:focus-visible,
    .dc-mode-tab:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-option-group {
      display: flex;
      gap: 3px;
    }

    .dc-toggle-btn {
      min-width: 28px;
      height: 26px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
    }

    .dc-toggle-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-tool-btn,
    .dc-primary-btn,
    .dc-danger-btn {
      height: 26px;
      padding: 0 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-tool-btn {
      background: var(--dc-bg-surface);
      color: var(--dc-text);
    }

    .dc-tool-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-primary-btn {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-danger-btn {
      background: var(--dc-danger);
      border-color: var(--dc-danger);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-tool-btn:disabled,
    .dc-primary-btn:disabled,
    .dc-danger-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-inline-field {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .dc-mask-field {
      flex: 1;
      min-width: 180px;
    }

    .dc-mask-input {
      font-family: var(--dc-font-mono);
    }

    .dc-field-label {
      font-size: 11px;
      color: var(--dc-text-muted);
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-banner {
      padding: 5px 10px;
      font-size: 12px;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-banner-error {
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-banner-info {
      color: var(--dc-success);
      background: var(--ed-diff-added);
    }

    .dc-status-strip {
      display: flex;
      justify-content: space-between;
      gap: 8px;
      padding: 2px 8px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-find-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1.15fr) minmax(0, 0.85fr);
      overflow: hidden;
    }

    @container (min-width: 720px) {
      .dc-find-split {
        grid-template-columns: minmax(0, 1.15fr) minmax(240px, 1fr);
        grid-template-rows: minmax(0, 1fr);
      }

      .dc-results-pane {
        border-bottom: none;
        border-right: 1px solid var(--dc-border);
      }
    }

    .dc-results-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border-bottom: 1px solid var(--dc-border);
      overflow: hidden;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 0;
      width: 100%;
      overflow: hidden;
    }

    .dc-file-selection-bar {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
      padding: 5px 10px;
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-file-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-preview-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      background: var(--ed-bg);
      color: var(--ed-text);
      overflow: hidden;
    }

    .dc-preview-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 3px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-preview-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-preview-actions {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-preview-code {
      flex: 1;
      overflow: auto;
      padding: 6px 0;
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      line-height: 1.5;
    }

    .dc-preview-line {
      display: flex;
      gap: 10px;
      padding: 0 10px;
      white-space: pre;
    }

    .dc-preview-line.active {
      background: var(--ed-line-highlight);
    }

    .dc-preview-gutter {
      min-width: 36px;
      text-align: right;
      color: var(--ed-gutter-fg);
      user-select: none;
    }

    .dc-preview-mark {
      background: var(--ed-selection);
      color: var(--ed-text);
      border-radius: 2px;
      padding: 0 1px;
      font-weight: 600;
    }

    .dc-preview-empty {
      padding: 16px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class FindInFilesComponent {
  readonly searchService = inject(SearchReplaceService);

  readonly rootPath = input<string | null>(null);
  readonly replaceMode = model<boolean>(false);

  readonly hitOpened = output<WorkspaceSearchHit>();
  readonly replaceCompleted = output<ReplaceSummary>();
  readonly openInToolWindow = output<boolean>();

  readonly tableApi = signal<TableApi | undefined>(undefined);
  private readonly findQueryInputRef = viewChild<ElementRef<HTMLInputElement>>('findQueryInput');
  private lastHandledFocusSeq = 0;

  private readonly selectionModel = new SelectionModel('row', 'single');

  readonly tableOptions: Partial<TableOptions> = {
    hoverRowVisible: true,
    hoverColumnVisible: false,
    getSelectionModel: () => this.selectionModel,
  };

  readonly gridRows = computed<readonly SearchGridRow[]>(() =>
    this.searchService.hits().map((hit, index) => ({
      index,
      selected: this.searchService.isFileSelectedForReplace(hit.filePath) ? '[x]' : '[ ]',
      relPath: hit.relPath,
      location: `${hit.lineNumber}:${hit.column}`,
      snippet: hit.lineText.trim(),
    })),
  );

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.gridRows()],
      columnDefs: [
        ColumnDef.create({ property: 'selected', headerLabel: 'Inc', width: px80 }),
        ColumnDef.create({ property: 'relPath', headerLabel: 'File', width: px200 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Line:Col', width: px100 }),
        ColumnDef.create({ property: 'snippet', headerLabel: 'Match Preview', width: px300 }),
      ],
    }),
  );

  readonly previewLines = computed(() => {
    const snippet = this.searchService.previewSnippet();
    if (snippet && snippet.lines.length > 0) {
      return snippet.lines;
    }
    const hit = this.searchService.selectedHit();
    return hit ? [{ lineNumber: hit.lineNumber, text: hit.lineText }] : [];
  });

  readonly highlightedSegment = computed<HighlightSegment>(() => {
    const hit = this.searchService.selectedHit();
    if (!hit) {
      return { before: '', match: '', after: '' };
    }
    const startIdx = Math.max(0, hit.column - 1);
    const endIdx = Math.max(startIdx, hit.endColumn - 1);
    return {
      before: hit.lineText.slice(0, startIdx),
      match: hit.lineText.slice(startIdx, endIdx) || hit.matchedText,
      after: hit.lineText.slice(endIdx),
    };
  });

  constructor() {
    effect(() => {
      const seq = this.searchService.focusQueryRequestSeq();
      const inputRef = this.findQueryInputRef();
      if (seq > 0 && seq !== this.lastHandledFocusSeq && inputRef) {
        this.lastHandledFocusSeq = seq;
        queueMicrotask(() => {
          const el = this.findQueryInputRef()?.nativeElement;
          if (!el) {
            return;
          }
          const currentQuery = this.searchService.query();
          if (el.value !== currentQuery) {
            el.value = currentQuery;
          }
          el.focus();
          el.select();
        });
      }
    });

    effect((onCleanup) => {
      const api = this.tableApi();
      if (!api) {
        return;
      }
      let lastRowClickIdx = -1;
      let lastRowClickTs = 0;
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const hit = this.searchService.hits()[evt.rowIndex];
          if (!hit) {
            return;
          }
          void this.searchService.selectHitIndex(evt.rowIndex);
          if (evt.columnIndex === 0) {
            this.searchService.toggleFileSelectionForReplace(hit.filePath);
            return;
          }
          const now = Date.now();
          if (evt.rowIndex === lastRowClickIdx && now - lastRowClickTs < 400) {
            lastRowClickIdx = -1;
            lastRowClickTs = 0;
            this.openHit(hit);
          } else {
            lastRowClickIdx = evt.rowIndex;
            lastRowClickTs = now;
          }
        },
      });
      onCleanup(() => unsubscribe());
    });

    this.selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: (model) => {
        const selectedRows = model.getMergedRowIndices(this.searchService.hits().length);
        const firstRow = selectedRows[0];
        if (firstRow !== undefined) {
          void this.searchService.selectHitIndex(firstRow);
        }
      },
    });
  }

  onSubmit(event: Event): void {
    event.preventDefault();
    void this.runSearch();
  }

  async runSearch(): Promise<void> {
    const root = this.rootPath() ?? this.searchService.workspaceRoot();
    await this.searchService.search(root);
  }

  async runReplaceSelected(): Promise<void> {
    const root = this.rootPath() ?? this.searchService.workspaceRoot();
    const summary = await this.searchService.replaceSelected(root);
    if (summary) {
      this.replaceCompleted.emit(summary);
    }
  }

  onQueryInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.searchService.setQueryFromUserInput(inputEl.value);
  }

  onReplacementInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.searchService.replacement.set(inputEl.value);
  }

  onFileMaskInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.searchService.fileMaskInput.set(inputEl.value);
  }

  onScopeKindChange(event: Event): void {
    const selectEl = event.target as HTMLSelectElement;
    this.searchService.scopeKind.set(selectEl.value as SearchScopeKind);
  }

  onScopeDirectoryInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.searchService.scopeDirectory.set(inputEl.value);
  }

  toggleOption(option: 'caseSensitive' | 'wholeWord' | 'regex'): void {
    this.searchService[option].update((current) => !current);
    if (this.searchService.query().trim()) {
      void this.runSearch();
    }
  }

  stepSelection(delta: number): void {
    void this.searchService.selectHitIndex(this.searchService.selectedHitIndex() + delta);
  }

  openSelectedHit(): void {
    const hit = this.searchService.selectedHit();
    if (hit) {
      this.openHit(hit);
    }
  }

  openHit(hit: WorkspaceSearchHit): void {
    this.searchService.recordLocation({
      filePath: hit.filePath,
      relPath: hit.relPath,
      line: hit.lineNumber,
      column: hit.column,
      label: hit.matchedText,
    });
    this.hitOpened.emit(hit);
  }

  toggleOpenInFindWindow(): void {
    const next = !this.searchService.pinnedToFindWindow();
    this.searchService.setPinnedToFindWindow(next);
    this.openInToolWindow.emit(next);
  }

  shortFileName(filePath: string): string {
    const clean = filePath.replace(/\\/g, '/');
    const idx = clean.lastIndexOf('/');
    return idx >= 0 ? clean.slice(idx + 1) : clean;
  }
}
