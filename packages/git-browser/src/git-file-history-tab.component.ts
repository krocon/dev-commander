import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { CompareViewMode, FileCompareComponent } from '@dev-commander/file-compare';
import { DataGridComponent, DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  GeMouseEvent,
  TableApi,
  TableFactory,
  TableModelIf,
  px120,
  px130,
  px400,
  px80,
} from '@guiexpert/table';
import { CommitGraphRow, GIT_BACKEND_API, GitFileDiffPair } from './git-backend.api';

export interface GitHistoryRestoreEvent {
  readonly path: string;
  readonly content: string;
  readonly commitShortHash: string;
}

interface FileHistoryGridRow {
  readonly author: string;
  readonly date: string;
  readonly subject: string;
  readonly shortHash: string;
  readonly commitHash: string;
  readonly row: CommitGraphRow;
}

function isFileHistoryGridRow(value: unknown): value is FileHistoryGridRow {
  return (
    typeof value === 'object' &&
    value !== null &&
    'commitHash' in value &&
    typeof (value as { commitHash?: unknown }).commitHash === 'string'
  );
}

function formatHistoryDate(iso: string): string {
  if (!iso) {
    return '';
  }
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) {
    return iso.replace('T', ' ').slice(0, 16);
  }
  const now = new Date();
  const sameDay =
    parsed.getFullYear() === now.getFullYear() &&
    parsed.getMonth() === now.getMonth() &&
    parsed.getDate() === now.getDate();
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const isYesterday =
    parsed.getFullYear() === yesterday.getFullYear() &&
    parsed.getMonth() === yesterday.getMonth() &&
    parsed.getDate() === yesterday.getDate();

  const timePart = parsed.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  if (sameDay) {
    return `Today ${timePart}`;
  }
  if (isYesterday) {
    return `Yesterday ${timePart}`;
  }
  const datePart = parsed.toLocaleDateString([], {
    month: 'numeric',
    day: 'numeric',
    year: '2-digit',
  });
  return `${datePart}, ${timePart}`;
}

@Component({
  selector: 'dc-git-file-history-tab',
  imports: [DataGridComponent, DcFileIconComponent, DcIconComponent, FileCompareComponent],
  template: `
    <section
      class="dc-gh-shell"
      [class.diff-hidden]="!showDiffPane()"
      [attr.aria-label]="'Git History for ' + filePath()"
    >
      <!-- Left Column: Toolbar + GuiExpert Commit History Table -->
      <div class="dc-gh-left">
        <div class="dc-gh-toolbar">
          <button
            type="button"
            class="dc-gh-pill"
            [class.active]="branchScope() === 'HEAD'"
            title="Toggle between current branch (HEAD) and all branches"
            (click)="toggleBranchScope()"
          >
            <span>Branch: {{ branchScope() === 'HEAD' ? 'HEAD' : 'All' }}</span>
            @if (branchScope() === 'HEAD') {
              <dc-icon name="close" [size]="11" />
            }
          </button>

          @if (activeLineRange(); as range) {
            <button
              type="button"
              class="dc-gh-pill active"
              title="Clear line range filter and show full file history"
              (click)="clearLineRangeFilter()"
            >
              <span>Lines {{ range.start }}-{{ range.end }}</span>
              <dc-icon name="close" [size]="11" />
            </button>
          }

          <div class="dc-gh-search">
            <dc-icon name="search" [size]="12" tone="muted" />
            <input
              type="search"
              class="dc-gh-input"
              aria-label="Filter file history commits"
              placeholder="Filter commits..."
              [value]="query()"
              (input)="onQueryInput($event)"
            />
          </div>

          <button
            type="button"
            class="dc-gh-icon-btn"
            aria-label="Refresh file history"
            title="Refresh History"
            (click)="reloadHistory()"
          >
            <dc-icon name="refresh" [size]="13" />
          </button>

          <button
            type="button"
            class="dc-gh-icon-btn"
            [class.active]="compareWithLocal()"
            [attr.aria-pressed]="compareWithLocal()"
            aria-label="Compare selected revision with local working copy"
            title="Compare with Local"
            (click)="toggleCompareWithLocal()"
          >
            <dc-icon name="arrow-swap" [size]="13" />
          </button>

          <button
            type="button"
            class="dc-gh-icon-btn"
            [disabled]="!selectedCommit() || !activeDiff()"
            aria-label="Restore file to selected revision"
            title="Get / Restore this revision"
            (click)="restoreSelectedRevision()"
          >
            <dc-icon name="undo" [size]="13" />
          </button>

          <button
            type="button"
            class="dc-gh-icon-btn"
            [class.active]="showDiffPane()"
            [attr.aria-pressed]="showDiffPane()"
            aria-label="Toggle diff preview pane"
            title="Show / Hide Diff Preview"
            (click)="toggleDiffPane()"
          >
            <dc-icon [name]="showDiffPane() ? 'eye' : 'eye-off'" [size]="13" />
          </button>
        </div>

        @if (compareBaseCommit(); as base) {
          <div class="dc-gh-compare-bar" role="status" aria-live="polite">
            <span class="dc-gh-compare-text">
              Comparing <code>{{ base.commit.shortHash }}</code> ..
              <code>{{ selectedCommit()?.commit?.shortHash ?? '' }}</code>
            </span>
            <button
              type="button"
              class="dc-gh-clear-btn"
              title="Exit two-commit compare"
              (click)="clearCompareBase()"
            >
              <dc-icon name="close" [size]="11" />
              <span>Clear</span>
            </button>
          </div>
        }

        <div class="dc-gh-grid-wrap">
          @if (loading()) {
            <div class="dc-gh-empty">Loading Git history for {{ fileName() }}...</div>
          } @else if (errorMessage(); as err) {
            <div class="dc-gh-empty error" role="alert">{{ err }}</div>
          } @else if (filteredRows().length === 0) {
            <div class="dc-gh-empty">No Git commits found for {{ filePath() }}.</div>
          } @else {
            <dc-data-grid
              [tableModel]="tableModel()"
              [tableOptions]="historyTableOptions"
              [ariaLabel]="'Commit history for ' + fileName()"
              [(tableApi)]="historyTableApi"
            />
          }
        </div>

        <footer class="dc-gh-foot">
          <span class="dc-gh-foot-file" [title]="filePath()">
            <dc-file-icon [path]="filePath()" [size]="13" />
            <span>{{ filePath() }}</span>
          </span>
          <span class="dc-gh-foot-hint">
            {{ filteredRows().length }} revision(s) - Shift+Click another commit to compare
          </span>
          <button
            type="button"
            class="dc-gh-open-btn"
            title="Open file in Super-Editor"
            (click)="openFileRequested.emit(filePath())"
          >
            <dc-icon name="file" [size]="12" />
            <span>Open</span>
          </button>
        </footer>
      </div>

      <!-- Right Column: Inline WebStorm Diff Viewer -->
      @if (showDiffPane()) {
        <div class="dc-gh-right">
          @if (diffLoading()) {
            <div class="dc-gh-empty">Loading revision diff...</div>
          } @else if (activeDiff(); as diff) {
            <dc-file-compare
              [embedded]="true"
              [(mode)]="diffViewMode"
              [leftReadOnly]="true"
              [rightReadOnly]="!compareWithLocal()"
              [showApplyButton]="compareWithLocal()"
              [leftLabel]="diff.leftLabel"
              [rightLabel]="diff.rightLabel"
              [leftContent]="diff.leftContent"
              [rightContent]="diff.rightContent"
              (rightApplyRequested)="onApplyModifiedLocal($event)"
            />
          } @else if (diffError(); as message) {
            <div class="dc-gh-empty error" role="alert" data-testid="git-history-diff-error">
              {{ message }}
            </div>
          } @else {
            <div class="dc-gh-empty">Select a commit on the left to inspect its diff.</div>
          }
        </div>
      }
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex: 1 1 auto;
      min-height: 0;
      min-width: 0;
      overflow: hidden;
    }

    .dc-gh-shell {
      display: grid;
      grid-template-columns: minmax(300px, 44%) minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      min-width: 0;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-gh-shell.diff-hidden {
      grid-template-columns: minmax(0, 1fr);
    }

    .dc-gh-left {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      border-right: 1px solid var(--dc-border);
      overflow: hidden;
    }

    .dc-gh-shell.diff-hidden .dc-gh-left {
      border-right: 0;
    }

    .dc-gh-right {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      overflow: hidden;
      background: var(--ed-bg);
    }

    .dc-gh-toolbar {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 5px;
      padding: 5px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-gh-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 22px;
      padding: 0 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-gh-pill.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
      color: var(--dc-text);
    }

    .dc-gh-search {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      flex: 1 1 120px;
      min-width: 90px;
      height: 22px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-gh-input {
      border: 0;
      outline: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 11px;
      width: 100%;
      min-width: 0;
    }

    .dc-gh-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 22px;
      padding: 0;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      cursor: pointer;
    }

    .dc-gh-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border);
    }

    .dc-gh-icon-btn.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-gh-icon-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-gh-icon-btn:focus-visible,
    .dc-gh-pill:focus-visible,
    .dc-gh-clear-btn:focus-visible,
    .dc-gh-open-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-gh-compare-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 8px;
      background: var(--ed-diff-modified);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text);
    }

    .dc-gh-compare-text code {
      font-family: var(--dc-font-mono);
      font-weight: 600;
    }

    .dc-gh-clear-btn,
    .dc-gh-open-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 20px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-gh-grid-wrap {
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-gh-foot {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 4px 8px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-gh-foot-file {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-family: var(--dc-font-mono);
      color: var(--dc-text);
    }

    .dc-gh-foot-hint {
      margin-left: auto;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-gh-empty {
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 24px 16px;
      font-size: 12px;
      color: var(--dc-text-muted);
      text-align: center;
    }

    .dc-gh-empty.error {
      color: var(--dc-danger);
    }
  `,
})
export class GitFileHistoryTabComponent {
  private readonly backend = inject(GIT_BACKEND_API);

  readonly repoPath = input.required<string>();
  readonly filePath = input.required<string>();
  readonly startLine = input<number | null>(null);
  readonly endLine = input<number | null>(null);

  readonly openFileRequested = output<string>();
  readonly restoreContentRequested = output<GitHistoryRestoreEvent>();

  readonly branchScope = signal<'HEAD' | 'ALL'>('HEAD');
  readonly lineRangeCleared = signal<boolean>(false);
  readonly query = signal<string>('');
  readonly loading = signal<boolean>(false);
  readonly diffLoading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly commits = signal<readonly CommitGraphRow[]>([]);
  readonly selectedCommit = signal<CommitGraphRow | null>(null);
  readonly compareBaseCommit = signal<CommitGraphRow | null>(null);
  readonly compareWithLocal = signal<boolean>(false);
  readonly showDiffPane = signal<boolean>(true);
  readonly diffViewMode = signal<CompareViewMode>('unified');
  readonly activeDiff = signal<GitFileDiffPair | null>(null);
  /** Why the diff of the selected revision could not be shown (binary file, too large, ...). */
  readonly diffError = signal<string | null>(null);
  readonly historyTableApi = signal<TableApi | undefined>(undefined);
  readonly historyTableOptions = {
    defaultRowHeights: {
      header: 26,
      body: 25,
      footer: 0,
    },
    horizontalBorderVisible: false,
    verticalBorderVisible: false,
  };

  private loadSeq = 0;
  private diffSeq = 0;

  readonly fileName = computed(() => {
    const clean = this.filePath().replace(/\\/g, '/');
    const idx = clean.lastIndexOf('/');
    return idx >= 0 ? clean.slice(idx + 1) : clean;
  });

  readonly activeLineRange = computed<{ readonly start: number; readonly end: number } | null>(
    () => {
      if (this.lineRangeCleared()) {
        return null;
      }
      const start = this.startLine();
      const end = this.endLine();
      if (start !== null && end !== null && start >= 1 && end >= start) {
        return { start, end };
      }
      return null;
    },
  );

  readonly filteredRows = computed<readonly FileHistoryGridRow[]>(() => {
    const needle = this.query().trim().toLowerCase();
    return this.commits()
      .filter((row) => {
        if (!needle) return true;
        return (
          row.commit.subject.toLowerCase().includes(needle) ||
          row.commit.author.toLowerCase().includes(needle) ||
          row.commit.shortHash.toLowerCase().includes(needle) ||
          row.commit.hash.toLowerCase().includes(needle)
        );
      })
      .map((row) => ({
        author: row.commit.author,
        date: formatHistoryDate(row.commit.timestamp),
        subject: row.commit.subject,
        shortHash: row.commit.shortHash,
        commitHash: row.commit.hash,
        row,
      }));
  });

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.filteredRows()],
      columnDefs: [
        ColumnDef.create({ property: 'author', headerLabel: 'Author', width: px120 }),
        ColumnDef.create({ property: 'date', headerLabel: 'Date', width: px130 }),
        ColumnDef.create({ property: 'subject', headerLabel: 'Commit Message', width: px400 }),
        ColumnDef.create({ property: 'shortHash', headerLabel: 'Hash', width: px80 }),
      ],
    }),
  );

  constructor() {
    effect(() => {
      const repo = this.repoPath().trim();
      const path = this.filePath().trim();
      const branch = this.branchScope();
      const range = this.activeLineRange();
      if (!repo || !path) {
        this.commits.set([]);
        this.selectedCommit.set(null);
        this.activeDiff.set(null);
        return;
      }
      untracked(() => {
        void this.fetchHistory(repo, path, branch === 'HEAD' ? 'HEAD' : undefined, range);
      });
    });

    effect(() => {
      const repo = this.repoPath().trim();
      const path = this.filePath().trim();
      const selected = this.selectedCommit();
      const base = this.compareBaseCommit();
      const withLocal = this.compareWithLocal();
      if (!repo || !path || !selected) {
        this.activeDiff.set(null);
        this.diffError.set(null);
        return;
      }
      untracked(() => {
        void this.fetchDiff(repo, path, selected, base, withLocal);
      });
    });

    effect((onCleanup) => {
      const api = this.historyTableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          this.onCommitRowClicked(evt);
        },
      });
      onCleanup(() => unsubscribe());
    });
  }

  onQueryInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
  }

  toggleBranchScope(): void {
    this.branchScope.update((prev) => (prev === 'HEAD' ? 'ALL' : 'HEAD'));
  }

  clearLineRangeFilter(): void {
    this.lineRangeCleared.set(true);
  }

  toggleCompareWithLocal(): void {
    this.compareBaseCommit.set(null);
    this.compareWithLocal.update((prev) => !prev);
  }

  toggleDiffPane(): void {
    this.showDiffPane.update((prev) => !prev);
  }

  clearCompareBase(): void {
    this.compareBaseCommit.set(null);
  }

  reloadHistory(): void {
    const repo = this.repoPath().trim();
    const path = this.filePath().trim();
    if (!repo || !path) {
      return;
    }
    void this.fetchHistory(
      repo,
      path,
      this.branchScope() === 'HEAD' ? 'HEAD' : undefined,
      this.activeLineRange(),
    );
  }

  onCommitRowClicked(event: GeMouseEvent): void {
    const idx = event.rowIndex;
    const item = this.filteredRows()[idx];
    if (!item || !isFileHistoryGridRow(item)) {
      return;
    }
    const nativeEv = event.originalEvent as MouseEvent | undefined;
    const isRangeSelect = Boolean(nativeEv?.shiftKey || nativeEv?.metaKey || nativeEv?.ctrlKey);
    const current = this.selectedCommit();

    if (isRangeSelect && current && current.commit.hash !== item.row.commit.hash) {
      this.compareWithLocal.set(false);
      this.compareBaseCommit.set(item.row);
      return;
    }

    this.compareBaseCommit.set(null);
    this.selectedCommit.set(item.row);
  }

  selectCommitByHash(hash: string): void {
    const found = this.commits().find((c) => c.commit.hash === hash || c.commit.shortHash === hash);
    if (found) {
      this.compareBaseCommit.set(null);
      this.selectedCommit.set(found);
    }
  }

  restoreSelectedRevision(): void {
    const selected = this.selectedCommit();
    const diff = this.activeDiff();
    if (!selected || !diff) {
      return;
    }
    const content = this.compareWithLocal() ? diff.leftContent : diff.rightContent;
    this.restoreContentRequested.emit({
      path: this.filePath(),
      content,
      commitShortHash: selected.commit.shortHash,
    });
  }

  onApplyModifiedLocal(content: string): void {
    const selected = this.selectedCommit();
    this.restoreContentRequested.emit({
      path: this.filePath(),
      content,
      commitShortHash: selected?.commit.shortHash ?? 'local',
    });
  }

  private async fetchHistory(
    repoPath: string,
    filePath: string,
    branch: string | undefined,
    range: { readonly start: number; readonly end: number } | null,
  ): Promise<void> {
    const seq = ++this.loadSeq;
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const rows = await this.backend.fileHistory(repoPath, filePath, 250, {
        branch,
        startLine: range?.start,
        endLine: range?.end,
      });
      if (seq !== this.loadSeq) {
        return;
      }
      this.commits.set(rows);
      const prevHash = this.selectedCommit()?.commit.hash;
      const retained = prevHash ? rows.find((r) => r.commit.hash === prevHash) : undefined;
      this.selectedCommit.set(retained ?? rows[0] ?? null);
      this.compareBaseCommit.set(null);
    } catch (err) {
      if (seq !== this.loadSeq) {
        return;
      }
      this.commits.set([]);
      this.selectedCommit.set(null);
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to load file history.');
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  private async fetchDiff(
    repoPath: string,
    filePath: string,
    selected: CommitGraphRow,
    base: CommitGraphRow | null,
    compareWithLocal: boolean,
  ): Promise<void> {
    const seq = ++this.diffSeq;
    this.diffLoading.set(true);
    this.diffError.set(null);
    try {
      let pair: GitFileDiffPair;
      if (this.backend.getFileRevisionsDiff) {
        pair = await this.backend.getFileRevisionsDiff(repoPath, filePath, {
          commitHash: selected.commit.hash,
          baseCommitHash: base?.commit.hash,
          compareWithLocal,
        });
      } else {
        pair = await this.backend.getCommitFileDiff(repoPath, selected.commit.hash, filePath);
      }
      if (seq !== this.diffSeq) {
        return;
      }
      this.activeDiff.set(pair);
    } catch (err: unknown) {
      if (seq !== this.diffSeq) {
        return;
      }
      // Say why there is no diff (e.g. a binary file or a folder compared with the local
      // version) instead of falling back to the "select a commit" placeholder.
      this.activeDiff.set(null);
      this.diffError.set(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === this.diffSeq) {
        this.diffLoading.set(false);
      }
    }
  }
}
