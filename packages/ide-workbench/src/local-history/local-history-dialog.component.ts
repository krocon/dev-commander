import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { CompareViewMode, FileCompareComponent } from '@dev-commander/file-compare';
import {
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DesktopRuntimeService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  HistoryAction,
  HistorySnapshot,
  WORKSPACE_BACKEND_API,
  WorkspaceBackendApi,
} from '../project-explorer/project-explorer.models';
import { BrowserWorkspaceBackendFake } from '../project-explorer/project-explorer.in-memory';
import {
  LocalHistoryDialogMode,
  LocalHistoryLabelCreatedEvent,
  LocalHistoryRevertEvent,
  LocalHistorySelectionRange,
} from './local-history.models';

function formatLocalHistoryTimestamp(ms: number): string {
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) {
    return '';
  }
  return date.toLocaleString([], {
    month: 'numeric',
    day: 'numeric',
    year: '2-digit',
    hour: 'numeric',
    minute: '2-digit',
  });
}

function baseNameOf(path: string): string {
  const clean = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

function relativePathForDisplay(path: string, projectRoot: string): string {
  const normPath = path.replace(/\\/g, '/');
  const normRoot = projectRoot.replace(/\\/g, '/').replace(/\/+$/, '');
  if (normRoot && normPath.startsWith(`${normRoot}/`)) {
    return normPath.slice(normRoot.length + 1);
  }
  return normPath;
}

function defaultActionTitle(action: HistoryAction): string {
  switch (action) {
    case 'save':
      return 'Saved';
    case 'externalChange':
      return 'External change';
    case 'vcsUpdate':
      return 'Update from VCS';
    case 'batchReplace':
      return 'Replace in Files';
    case 'rename':
      return 'Renamed';
    case 'delete':
      return 'Deleted';
    case 'create':
      return 'Created';
    case 'revert':
      return 'Reverted';
    case 'label':
      return 'Milestone label';
  }
}

function iconForSnapshot(snap: HistorySnapshot): DcIconName {
  switch (snap.action) {
    case 'save':
      return snap.label ? 'tag' : 'save';
    case 'externalChange':
      return 'refresh';
    case 'vcsUpdate':
      return 'git-commit';
    case 'batchReplace':
      return 'replace-all';
    case 'rename':
      return 'edit';
    case 'delete':
      return 'trash';
    case 'create':
      return 'file-plus';
    case 'revert':
      return 'undo';
    case 'label':
      return 'tag';
  }
}

function sliceLines(text: string, range: LocalHistorySelectionRange): string {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const startIdx = Math.max(0, range.startLine - 1);
  const endIdx = Math.min(lines.length, Math.max(range.startLine, range.endLine));
  return lines.slice(startIdx, endIdx).join('\n');
}

function spliceLines(
  fullText: string,
  range: LocalHistorySelectionRange,
  replacementSlice: string,
): string {
  const eol = fullText.includes('\r\n') ? '\r\n' : '\n';
  const lines = fullText.replace(/\r\n/g, '\n').split('\n');
  const startIdx = Math.max(0, range.startLine - 1);
  const endIdx = Math.min(lines.length, Math.max(range.startLine, range.endLine));
  const nextLines = replacementSlice.length === 0 ? [] : replacementSlice.split('\n');
  const merged = [...lines.slice(0, startIdx), ...nextLines, ...lines.slice(endIdx)];
  return merged.join(eol);
}

function buildSimpleUnifiedPatch(
  filePath: string,
  leftLabel: string,
  rightLabel: string,
  leftText: string,
  rightText: string,
): string {
  const leftLines = leftText.replace(/\r\n/g, '\n').split('\n');
  const rightLines = rightText.replace(/\r\n/g, '\n').split('\n');
  const header = [
    `--- ${filePath} (${leftLabel})`,
    `+++ ${filePath} (${rightLabel})`,
    `@@ -1,${leftLines.length} +1,${rightLines.length} @@`,
  ];
  const body = [...leftLines.map((l) => `-${l}`), ...rightLines.map((l) => `+${l}`)];
  return [...header, ...body].join('\n');
}

@Component({
  selector: 'dc-local-history-dialog',
  imports: [DcFileIconComponent, DcIconComponent, FileCompareComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="dialogTitle()"
      width="min(calc(94vw / var(--dc-ui-zoom, 1)), 1420px)"
      maxWidth="min(calc(96vw / var(--dc-ui-zoom, 1)), 1440px)"
      height="min(calc(88dvh / var(--dc-ui-zoom, 1)), 860px)"
      [bodyScrollable]="false"
      (closed)="closed.emit()"
    >
      <div class="dc-lh-shell">
        <!-- Left Revision Timeline Sidebar (matching WebStorm Local History) -->
        <aside class="dc-lh-sidebar" aria-label="Local History revisions">
          <div class="dc-lh-toolbar">
            <div class="dc-lh-search">
              <dc-icon name="search" [size]="12" tone="muted" />
              <input
                type="search"
                class="dc-lh-search-input"
                data-autofocus="true"
                aria-label="Search local history by content or label"
                placeholder="Search by content..."
                [value]="searchQuery()"
                (input)="onSearchInput($event)"
              />
            </div>

            <button
              type="button"
              class="dc-lh-tool-btn"
              [disabled]="!selectedSnapshot() || busy()"
              aria-label="Revert file to selected revision"
              title="Revert selected revision"
              (click)="revertSelectedRevision()"
            >
              <dc-icon name="undo" [size]="13" />
            </button>

            <button
              type="button"
              class="dc-lh-tool-btn"
              [disabled]="!selectedSnapshot()"
              aria-label="Copy unified patch to clipboard"
              title="Create / Copy Patch"
              (click)="copyPatchToClipboard()"
            >
              <dc-icon name="copy" [size]="13" />
            </button>

            <button
              type="button"
              class="dc-lh-tool-btn"
              [class.active]="labelFormOpen()"
              aria-label="Put Local History label"
              title="Put Label..."
              (click)="toggleLabelForm()"
            >
              <dc-icon name="tag" [size]="13" />
            </button>

            <button
              type="button"
              class="dc-lh-tool-btn"
              [class.active]="compareAgainstPrevious()"
              [attr.aria-pressed]="compareAgainstPrevious()"
              aria-label="Toggle compare against Current vs Previous revision"
              [title]="
                compareAgainstPrevious()
                  ? 'Comparing against Previous revision (click for Current)'
                  : 'Comparing against Current (click for Previous revision)'
              "
              (click)="toggleCompareAgainstPrevious()"
            >
              <dc-icon name="arrow-swap" [size]="13" />
            </button>

            <button
              type="button"
              class="dc-lh-tool-btn"
              [class.active]="showDetails()"
              [attr.aria-pressed]="showDetails()"
              aria-label="Toggle revision details"
              title="Show / Hide Details"
              (click)="toggleShowDetails()"
            >
              <dc-icon name="eye" [size]="13" />
            </button>
          </div>

          @if (labelFormOpen()) {
            <form class="dc-lh-label-form" (submit)="submitQuickLabel($event)">
              <input
                type="text"
                class="dc-lh-label-input"
                aria-label="Milestone label name"
                placeholder="Label name (e.g. Before refactor)"
                [value]="labelDraft()"
                (input)="onLabelDraftInput($event)"
              />
              <button type="submit" class="dc-lh-mini-primary" [disabled]="!labelDraft().trim()">
                Save
              </button>
              <button type="button" class="dc-lh-mini-btn" (click)="labelFormOpen.set(false)">
                Cancel
              </button>
            </form>
          }

          @if (selectionRange(); as range) {
            <div class="dc-lh-banner">
              <span>Selection: Lines {{ range.startLine }}-{{ range.endLine }}</span>
              <button type="button" class="dc-lh-mini-btn" (click)="toggleSelectionScopeOnly()">
                {{ selectionOnly() ? 'Show Full File' : 'Selection Only' }}
              </button>
            </div>
          }

          @if (compareSecondSnapshot(); as second) {
            <div class="dc-lh-banner accent" role="status">
              <span>Comparing 2 revisions</span>
              <button
                type="button"
                class="dc-lh-mini-btn"
                (click)="compareSecondSnapshot.set(null)"
              >
                vs Current
              </button>
            </div>
          }

          <div
            class="dc-lh-list"
            role="listbox"
            aria-label="Local History snapshots"
            (keydown)="onListKeydown($event)"
          >
            @if (loading()) {
              <div class="dc-lh-empty">Loading Local History...</div>
            } @else if (snapshots().length === 0) {
              <div class="dc-lh-empty">
                @if (searchQuery().trim()) {
                  No revisions match "{{ searchQuery() }}".
                } @else {
                  No Local History snapshots recorded yet. Save a file or click Put Label to capture
                  a milestone.
                }
              </div>
            } @else {
              @for (snap of snapshots(); track snap.id) {
                <button
                  type="button"
                  role="option"
                  class="dc-lh-row"
                  [class.selected]="selectedSnapshot()?.id === snap.id"
                  [class.secondary-selected]="compareSecondSnapshot()?.id === snap.id"
                  [class.is-label]="!!snap.label"
                  [attr.aria-selected]="selectedSnapshot()?.id === snap.id"
                  (click)="onSnapshotClick(snap, $event)"
                >
                  <div class="dc-lh-row-title">
                    <dc-icon
                      [name]="snapshotIcon(snap)"
                      [size]="13"
                      [tone]="snap.label ? 'accent' : 'muted'"
                    />
                    <span class="dc-lh-row-label">{{ snapshotTitle(snap) }}</span>
                  </div>
                  <div class="dc-lh-row-time">{{ formatTimestamp(snap.timestampMs) }}</div>
                  @if (isProjectScope()) {
                    <div class="dc-lh-row-file" [title]="snap.filePath">
                      <dc-file-icon [path]="snap.filePath" [size]="12" />
                      <span>{{ displayRelPath(snap.filePath) }}</span>
                    </div>
                  }
                  @if (showDetails()) {
                    <div class="dc-lh-row-meta">
                      <span>{{ snap.action }}</span>
                      <span>{{ formatBytes(snap.byteLen) }}</span>
                      <code>{{ snap.sha256.slice(0, 8) }}</code>
                    </div>
                  }
                </button>
              }
            }
          </div>
        </aside>

        <!-- Right Side-by-Side / Unified Compare Pane (matching WebStorm Image 3) -->
        <section class="dc-lh-compare" aria-label="Local History diff viewer">
          @if (diffLoading()) {
            <div class="dc-lh-empty">Loading revision content...</div>
          } @else if (selectedSnapshot()) {
            <dc-file-compare
              [embedded]="true"
              [(mode)]="diffViewMode"
              [leftReadOnly]="true"
              [rightReadOnly]="isRightReadOnly()"
              [showApplyButton]="!isRightReadOnly()"
              [leftLabel]="leftCompareLabel()"
              [rightLabel]="rightCompareLabel()"
              [leftContent]="leftCompareContent()"
              [rightContent]="rightCompareContent()"
              (rightApplyRequested)="onApplyPartialChanges($event)"
            />
          } @else {
            <div class="dc-lh-empty">
              Select a revision on the left to compare it side-by-side with Current.
            </div>
          }
        </section>
      </div>

      <div dcModalFooter class="dc-lh-footer">
        <div class="dc-lh-status" role="status" aria-live="polite">
          @if (statusMessage(); as msg) {
            <span>{{ msg }}</span>
          } @else if (selectedSnapshot(); as snap) {
            <span>
              {{ displayRelPath(snap.filePath) }} - Shift+Click a second revision to compare two
              snapshots
            </span>
          }
        </div>
        <div class="dc-lh-footer-actions">
          <button
            type="button"
            class="dc-lh-btn dc-lh-btn-primary"
            [disabled]="!selectedSnapshot() || busy()"
            (click)="revertSelectedRevision()"
          >
            <dc-icon name="undo" [size]="13" />
            <span>Revert</span>
          </button>
          <button type="button" class="dc-lh-btn" (click)="closed.emit()">Close</button>
        </div>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-lh-shell {
      display: grid;
      grid-template-columns: 310px minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      height: 100%;
      margin: -16px;
      overflow: hidden;
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-ui);
    }

    .dc-lh-sidebar {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      border-right: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
    }

    .dc-lh-toolbar {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-header);
      flex-shrink: 0;
    }

    .dc-lh-search {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      flex: 1 1 auto;
      min-width: 0;
      height: 24px;
      padding: 0 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-lh-search-input {
      border: 0;
      outline: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 11px;
      width: 100%;
      min-width: 0;
    }

    .dc-lh-tool-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 24px;
      padding: 0;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-lh-tool-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border-subtle);
    }

    .dc-lh-tool-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-lh-tool-btn:disabled {
      opacity: 0.4;
      cursor: not-allowed;
    }

    .dc-lh-tool-btn:focus-visible,
    .dc-lh-row:focus-visible,
    .dc-lh-btn:focus-visible,
    .dc-lh-mini-btn:focus-visible,
    .dc-lh-mini-primary:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-lh-label-form {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-lh-label-input {
      flex: 1 1 auto;
      min-width: 0;
      height: 24px;
      padding: 0 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-lh-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 5px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-lh-banner.accent {
      background: var(--ed-diff-modified);
      color: var(--dc-text);
    }

    .dc-lh-mini-btn,
    .dc-lh-mini-primary {
      height: 22px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-lh-mini-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-lh-list {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      padding: 4px;
      gap: 2px;
    }

    .dc-lh-row {
      display: flex;
      flex-direction: column;
      gap: 2px;
      width: 100%;
      padding: 7px 9px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
      font: inherit;
    }

    .dc-lh-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-lh-row.is-label {
      border-left: 3px solid var(--dc-accent);
    }

    .dc-lh-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-lh-row.secondary-selected {
      background: var(--ed-diff-modified);
      border-color: var(--dc-border);
    }

    .dc-lh-row-title {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-lh-row-label {
      font-size: 12px;
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-lh-row-time {
      font-size: 11px;
      color: var(--dc-text-muted);
      padding-left: 19px;
    }

    .dc-lh-row-file {
      display: flex;
      align-items: center;
      gap: 5px;
      padding-left: 19px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-lh-row-meta {
      display: flex;
      align-items: center;
      gap: 8px;
      padding-left: 19px;
      font-size: 10px;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }

    .dc-lh-compare {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      overflow: hidden;
      background: var(--ed-bg);
    }

    .dc-lh-empty {
      display: flex;
      align-items: center;
      justify-content: center;
      flex: 1 1 auto;
      padding: 24px 16px;
      text-align: center;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-lh-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      width: 100%;
    }

    .dc-lh-status {
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-lh-footer-actions {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-shrink: 0;
    }

    .dc-lh-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-lh-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-lh-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-lh-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }
  `,
})
export class LocalHistoryDialogComponent {
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly injectedBackend = inject(WORKSPACE_BACKEND_API, { optional: true });
  private readonly backend: WorkspaceBackendApi | null =
    this.injectedBackend ??
    (this.runtime.isDesktopRuntime() ? null : new BrowserWorkspaceBackendFake());
  private readonly destroyRef = inject(DestroyRef);

  readonly open = input<boolean>(false);
  readonly mode = input<LocalHistoryDialogMode>('file');
  readonly filePath = input<string>('');
  readonly projectRoot = input<string>('');
  readonly currentBufferContent = input<string | null>(null);
  readonly selectionRange = input<LocalHistorySelectionRange | null>(null);

  readonly reverted = output<LocalHistoryRevertEvent>();
  readonly labelCreated = output<LocalHistoryLabelCreatedEvent>();
  readonly closed = output<void>();

  readonly searchQuery = signal<string>('');
  readonly loading = signal<boolean>(false);
  readonly diffLoading = signal<boolean>(false);
  readonly busy = signal<boolean>(false);
  readonly snapshots = signal<readonly HistorySnapshot[]>([]);
  readonly selectedSnapshot = signal<HistorySnapshot | null>(null);
  readonly compareSecondSnapshot = signal<HistorySnapshot | null>(null);
  readonly compareAgainstPrevious = signal<boolean>(false);
  readonly showDetails = signal<boolean>(false);
  readonly selectionOnly = signal<boolean>(true);
  readonly diffViewMode = signal<CompareViewMode>('sideBySide');
  readonly labelFormOpen = signal<boolean>(false);
  readonly labelDraft = signal<string>('');
  readonly statusMessage = signal<string | null>(null);

  private readonly rawLeftContent = signal<string>('');
  private readonly rawRightContent = signal<string>('');
  private readonly rawLeftHeader = signal<string>('Before');
  private readonly rawRightHeader = signal<string>('Current');

  private loadSeq = 0;
  private diffSeq = 0;
  private searchTimer: ReturnType<typeof setTimeout> | null = null;

  readonly isProjectScope = computed(
    () => this.mode() === 'project' || this.mode() === 'recentChanges',
  );

  readonly scopePath = computed(() =>
    this.isProjectScope() ? this.projectRoot() || this.filePath() : this.filePath(),
  );

  readonly dialogTitle = computed(() => {
    const m = this.mode();
    if (m === 'recentChanges') {
      const rootName = baseNameOf(this.projectRoot()) || 'Workspace';
      return `Recent Changes: ${rootName}`;
    }
    if (m === 'project') {
      const rootName = baseNameOf(this.projectRoot() || this.filePath()) || 'Project';
      return `Local History: ${rootName}`;
    }
    const name = baseNameOf(this.filePath()) || 'Active File';
    const range = this.selectionRange();
    if (m === 'selection' && range) {
      return `Local History: ${name} (Lines ${range.startLine}-${range.endLine})`;
    }
    return `Local History: ${name}`;
  });

  readonly isRightReadOnly = computed(
    () => this.compareSecondSnapshot() !== null || this.compareAgainstPrevious(),
  );

  readonly leftCompareLabel = computed(() => this.rawLeftHeader());
  readonly rightCompareLabel = computed(() => this.rawRightHeader());

  readonly leftCompareContent = computed(() => {
    const range = this.selectionRange();
    if (this.mode() === 'selection' && range && this.selectionOnly()) {
      return sliceLines(this.rawLeftContent(), range);
    }
    return this.rawLeftContent();
  });

  readonly rightCompareContent = computed(() => {
    const range = this.selectionRange();
    if (this.mode() === 'selection' && range && this.selectionOnly()) {
      return sliceLines(this.rawRightContent(), range);
    }
    return this.rawRightContent();
  });

  constructor() {
    this.destroyRef.onDestroy(() => {
      if (this.searchTimer !== null) {
        clearTimeout(this.searchTimer);
        this.searchTimer = null;
      }
    });

    effect(() => {
      const isOpen = this.open();
      const scope = this.scopePath().trim();
      const projectScope = this.isProjectScope();
      if (!isOpen) {
        return;
      }
      untracked(() => {
        this.searchQuery.set('');
        this.compareSecondSnapshot.set(null);
        this.compareAgainstPrevious.set(false);
        this.labelFormOpen.set(false);
        this.labelDraft.set('');
        this.statusMessage.set(null);
        this.selectionOnly.set(this.mode() === 'selection');
        if (scope) {
          void this.loadSnapshots(scope, '', projectScope);
        } else {
          this.snapshots.set([]);
          this.selectedSnapshot.set(null);
        }
      });
    });

    effect(() => {
      if (!this.open()) {
        return;
      }
      const primary = this.selectedSnapshot();
      const secondary = this.compareSecondSnapshot();
      const vsPrev = this.compareAgainstPrevious();
      const all = this.snapshots();
      if (!primary) {
        this.rawLeftContent.set('');
        this.rawRightContent.set('');
        return;
      }
      untracked(() => {
        void this.loadDiffPair(primary, secondary, vsPrev, all);
      });
    });
  }

  snapshotIcon(snap: HistorySnapshot): DcIconName {
    return iconForSnapshot(snap);
  }

  snapshotTitle(snap: HistorySnapshot): string {
    return snap.label?.trim() || defaultActionTitle(snap.action);
  }

  formatTimestamp(ms: number): string {
    return formatLocalHistoryTimestamp(ms);
  }

  formatBytes(len: number): string {
    if (len < 1024) return `${len} B`;
    return `${(len / 1024).toFixed(1)} KiB`;
  }

  displayRelPath(path: string): string {
    return relativePathForDisplay(path, this.projectRoot());
  }

  onSearchInput(event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    this.searchQuery.set(val);
    if (this.searchTimer !== null) {
      clearTimeout(this.searchTimer);
    }
    const scope = this.scopePath().trim();
    const projectScope = this.isProjectScope();
    this.searchTimer = setTimeout(() => {
      this.searchTimer = null;
      if (scope) {
        void this.loadSnapshots(scope, val, projectScope);
      }
    }, 120);
  }

  toggleLabelForm(): void {
    this.labelFormOpen.update((v) => !v);
    if (this.labelFormOpen()) {
      this.labelDraft.set('');
    }
  }

  onLabelDraftInput(event: Event): void {
    this.labelDraft.set((event.target as HTMLInputElement).value);
  }

  toggleCompareAgainstPrevious(): void {
    this.compareSecondSnapshot.set(null);
    this.compareAgainstPrevious.update((v) => !v);
  }

  toggleShowDetails(): void {
    this.showDetails.update((v) => !v);
  }

  toggleSelectionScopeOnly(): void {
    this.selectionOnly.update((v) => !v);
  }

  onSnapshotClick(snap: HistorySnapshot, event: MouseEvent): void {
    const current = this.selectedSnapshot();
    const isRange = event.shiftKey || event.metaKey || event.ctrlKey;
    if (isRange && current && current.id !== snap.id) {
      this.compareAgainstPrevious.set(false);
      this.compareSecondSnapshot.set(snap);
      return;
    }
    this.compareSecondSnapshot.set(null);
    this.selectedSnapshot.set(snap);
  }

  onListKeydown(event: KeyboardEvent): void {
    const list = this.snapshots();
    if (list.length === 0) {
      return;
    }
    const idx = list.findIndex((s) => s.id === this.selectedSnapshot()?.id);
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = list[Math.min(list.length - 1, idx + 1)];
      if (next) {
        this.compareSecondSnapshot.set(null);
        this.selectedSnapshot.set(next);
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = list[Math.max(0, idx - 1)];
      if (prev) {
        this.compareSecondSnapshot.set(null);
        this.selectedSnapshot.set(prev);
      }
    } else if (event.key === 'Home') {
      event.preventDefault();
      this.compareSecondSnapshot.set(null);
      this.selectedSnapshot.set(list[0]);
    } else if (event.key === 'End') {
      event.preventDefault();
      this.compareSecondSnapshot.set(null);
      this.selectedSnapshot.set(list[list.length - 1]);
    }
  }

  async submitQuickLabel(event: Event): Promise<void> {
    event.preventDefault();
    const label = this.labelDraft().trim();
    const targetPath = this.selectedSnapshot()?.filePath || this.filePath();
    if (!label || !targetPath) {
      return;
    }
    const backend = this.backend;
    if (!backend) {
      this.statusMessage.set('Local History backend is unavailable in desktop runtime.');
      return;
    }
    this.busy.set(true);
    try {
      const content = await this.resolveCurrentContent(targetPath);
      let snap: HistorySnapshot;
      if (backend.putHistoryLabel) {
        snap = await backend.putHistoryLabel(targetPath, content, label);
      } else if (backend.recordHistorySnapshot) {
        snap = await backend.recordHistorySnapshot(targetPath, content, 'label', label);
      } else {
        throw new Error('Local History label persistence is unavailable.');
      }
      this.labelFormOpen.set(false);
      this.labelDraft.set('');
      this.statusMessage.set(`Added label "${label}".`);
      this.labelCreated.emit({ filePath: targetPath, label, snapshot: snap });
      await this.loadSnapshots(this.scopePath(), this.searchQuery(), this.isProjectScope());
    } catch (err) {
      this.statusMessage.set(err instanceof Error ? err.message : 'Failed to create label.');
    } finally {
      this.busy.set(false);
    }
  }

  async revertSelectedRevision(): Promise<void> {
    const snap = this.selectedSnapshot();
    if (!snap) {
      return;
    }
    const backend = this.backend;
    if (!backend) {
      this.statusMessage.set('Local History backend is unavailable in desktop runtime.');
      return;
    }
    this.busy.set(true);
    try {
      const snapContent = await backend.readHistorySnapshotContent(snap.id);
      const range = this.selectionRange();
      let finalContent = snapContent;
      if (this.mode() === 'selection' && range && this.selectionOnly()) {
        const currentFull = await this.resolveCurrentContent(snap.filePath);
        finalContent = spliceLines(currentFull, range, sliceLines(snapContent, range));
        if (backend.recordHistorySnapshot) {
          await backend.recordHistorySnapshot(
            snap.filePath,
            finalContent,
            'revert',
            `Reverted lines ${range.startLine}-${range.endLine}`,
          );
        }
      } else {
        await backend.restoreHistorySnapshot(snap.id, snap.filePath);
      }
      this.reverted.emit({
        filePath: snap.filePath,
        content: finalContent,
        snapshotId: snap.id,
        label: this.snapshotTitle(snap),
      });
      this.statusMessage.set(
        `Reverted ${baseNameOf(snap.filePath)} to "${this.snapshotTitle(snap)}".`,
      );
      await this.loadSnapshots(this.scopePath(), this.searchQuery(), this.isProjectScope());
    } catch (err) {
      this.statusMessage.set(err instanceof Error ? err.message : 'Failed to revert revision.');
    } finally {
      this.busy.set(false);
    }
  }

  async onApplyPartialChanges(updatedRightSlice: string): Promise<void> {
    const snap = this.selectedSnapshot();
    if (!snap) {
      return;
    }
    const range = this.selectionRange();
    const finalContent =
      this.mode() === 'selection' && range && this.selectionOnly()
        ? spliceLines(this.rawRightContent(), range, updatedRightSlice)
        : updatedRightSlice;
    this.busy.set(true);
    try {
      if (this.backend?.recordHistorySnapshot) {
        await this.backend.recordHistorySnapshot(
          snap.filePath,
          finalContent,
          'revert',
          'Applied partial Local History revert',
        );
      }
      this.rawRightContent.set(finalContent);
      this.reverted.emit({
        filePath: snap.filePath,
        content: finalContent,
        snapshotId: snap.id,
        label: 'Partial revert from Local History',
      });
      this.statusMessage.set(`Applied partial changes to ${baseNameOf(snap.filePath)}.`);
      await this.loadSnapshots(this.scopePath(), this.searchQuery(), this.isProjectScope());
    } catch (err) {
      this.statusMessage.set(err instanceof Error ? err.message : 'Failed to apply changes.');
    } finally {
      this.busy.set(false);
    }
  }

  async copyPatchToClipboard(): Promise<void> {
    const snap = this.selectedSnapshot();
    if (!snap) {
      return;
    }
    const patch = buildSimpleUnifiedPatch(
      this.displayRelPath(snap.filePath),
      this.leftCompareLabel(),
      this.rightCompareLabel(),
      this.leftCompareContent(),
      this.rightCompareContent(),
    );
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(patch);
      }
      this.statusMessage.set('Copied Local History diff patch to clipboard.');
    } catch {
      this.statusMessage.set('Patch prepared (clipboard unavailable in headless environment).');
    }
  }

  private async loadSnapshots(
    scopePath: string,
    query: string,
    projectScope: boolean,
  ): Promise<void> {
    const backend = this.backend;
    if (!backend) {
      this.snapshots.set([]);
      this.selectedSnapshot.set(null);
      this.statusMessage.set('Local History backend is unavailable in desktop runtime.');
      return;
    }
    const seq = ++this.loadSeq;
    this.loading.set(true);
    try {
      let list: readonly HistorySnapshot[];
      if (query.trim() && backend.searchHistorySnapshots) {
        list = await backend.searchHistorySnapshots(scopePath, query.trim(), projectScope, 500);
      } else if (projectScope && backend.listProjectHistorySnapshots) {
        list = await backend.listProjectHistorySnapshots(scopePath, 500);
      } else {
        list = await backend.listHistorySnapshots(scopePath);
      }

      if (seq !== this.loadSeq) {
        return;
      }

      const trimmedQuery = query.trim().toLowerCase();
      if (trimmedQuery && !backend.searchHistorySnapshots) {
        list = list.filter(
          (snap) =>
            (snap.label?.toLowerCase().includes(trimmedQuery) ?? false) ||
            snap.filePath.toLowerCase().includes(trimmedQuery) ||
            snap.action.toLowerCase().includes(trimmedQuery),
        );
      }

      this.snapshots.set(list);
      const currentSelected = this.selectedSnapshot();
      const retained = currentSelected
        ? list.find((item) => item.id === currentSelected.id)
        : undefined;
      this.selectedSnapshot.set(retained ?? list[0] ?? null);
    } catch (err) {
      if (seq !== this.loadSeq) {
        return;
      }
      this.snapshots.set([]);
      this.selectedSnapshot.set(null);
      this.statusMessage.set(err instanceof Error ? err.message : 'Failed to load Local History.');
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  private async loadDiffPair(
    primary: HistorySnapshot,
    secondary: HistorySnapshot | null,
    vsPrev: boolean,
    all: readonly HistorySnapshot[],
  ): Promise<void> {
    const backend = this.backend;
    if (!backend) {
      return;
    }
    const seq = ++this.diffSeq;
    this.diffLoading.set(true);
    try {
      if (secondary) {
        const [older, newer] =
          primary.timestampMs <= secondary.timestampMs
            ? [primary, secondary]
            : [secondary, primary];
        const [leftText, rightText] = await Promise.all([
          backend.readHistorySnapshotContent(older.id),
          backend.readHistorySnapshotContent(newer.id),
        ]);
        if (seq !== this.diffSeq) return;
        this.rawLeftHeader.set(
          `${this.snapshotTitle(older)} (${formatLocalHistoryTimestamp(older.timestampMs)})`,
        );
        this.rawRightHeader.set(
          `${this.snapshotTitle(newer)} (${formatLocalHistoryTimestamp(newer.timestampMs)})`,
        );
        this.rawLeftContent.set(leftText);
        this.rawRightContent.set(rightText);
        return;
      }

      if (vsPrev) {
        const sameFileSnaps = all.filter((s) => s.filePath === primary.filePath);
        const idx = sameFileSnaps.findIndex((s) => s.id === primary.id);
        const older = idx >= 0 ? (sameFileSnaps[idx + 1] ?? null) : null;
        const [leftText, rightText] = await Promise.all([
          older ? backend.readHistorySnapshotContent(older.id) : Promise.resolve(''),
          backend.readHistorySnapshotContent(primary.id),
        ]);
        if (seq !== this.diffSeq) return;
        this.rawLeftHeader.set(
          older ? `Before ${formatLocalHistoryTimestamp(older.timestampMs)}` : 'Before (Empty)',
        );
        this.rawRightHeader.set(
          `${this.snapshotTitle(primary)} (${formatLocalHistoryTimestamp(primary.timestampMs)})`,
        );
        this.rawLeftContent.set(leftText);
        this.rawRightContent.set(rightText);
        return;
      }

      // Default WebStorm Local History view (Image 3): selected revision on left vs Current on right.
      const [leftText, currentText] = await Promise.all([
        backend.readHistorySnapshotContent(primary.id),
        this.resolveCurrentContent(primary.filePath),
      ]);
      if (seq !== this.diffSeq) return;
      this.rawLeftHeader.set(`Before ${formatLocalHistoryTimestamp(primary.timestampMs)}`);
      this.rawRightHeader.set('Current');
      this.rawLeftContent.set(leftText);
      this.rawRightContent.set(currentText);
    } catch (err) {
      if (seq !== this.diffSeq) return;
      this.statusMessage.set(
        err instanceof Error ? err.message : 'Failed to load snapshot content.',
      );
    } finally {
      if (seq === this.diffSeq) {
        this.diffLoading.set(false);
      }
    }
  }

  private async resolveCurrentContent(targetPath: string): Promise<string> {
    const normTarget = targetPath.replace(/\\/g, '/');
    const normActive = this.filePath().replace(/\\/g, '/');
    const live = this.currentBufferContent();
    if (live !== null && normTarget === normActive) {
      return live;
    }
    if (this.backend?.readCurrentFileContent) {
      const fromDisk = await this.backend.readCurrentFileContent(targetPath);
      if (fromDisk !== null) {
        return fromDisk;
      }
    }
    return '';
  }
}
