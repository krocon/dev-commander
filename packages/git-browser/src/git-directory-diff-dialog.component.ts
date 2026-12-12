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
import {
  DataGridComponent,
  DcIconComponent,
  I18nService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import { ColumnDef, TableFactory, TableModelIf, px100, px500, px60 } from '@guiexpert/table';
import {
  ChangedFileEntry,
  FileStatusKind,
  GIT_BACKEND_API,
  GitFileDiffPair,
} from './git-backend.api';
import {
  GIT_PICKER_ROW_HEIGHTS,
  GIT_PICKER_STYLES,
  GitBadgeCellRenderer,
  GitBadgeTone,
  GitPickerGrid,
  gitErrorMessage,
  gitFileName,
} from './git-picker-grid.helper';

/** Tells whether the host holds unsaved edits of a repository-relative file. */
export type GitUnsavedCheck = (relPath: string) => boolean | Promise<boolean>;

/** A file of the directory diff the user wants in the host's compare panel. */
export interface GitDirectoryDiffOpenEvent {
  /** Repository-relative path of the file. */
  readonly path: string;
  readonly pair: GitFileDiffPair;
}

const STATUS_BADGES: Readonly<Record<FileStatusKind, string>> = {
  modified: 'M',
  added: 'A',
  deleted: 'D',
  renamed: 'R',
  conflicted: 'C',
  untracked: '?',
};

const BADGE_TONES: Readonly<Record<string, GitBadgeTone>> = {
  A: 'added',
  '?': 'added',
  D: 'removed',
  C: 'removed',
};

interface DirectoryDiffGridRow {
  readonly status: string;
  readonly path: string;
  readonly stats: string;
  readonly entry: ChangedFileEntry;
}

/**
 * Lists every file below a folder (or the repository root) that differs between a revision,
 * branch or tag and the working tree, and shows the side-by-side diff of the chosen file.
 */
@Component({
  selector: 'dc-git-directory-diff-dialog',
  imports: [DataGridComponent, DcIconComponent, FileCompareComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.directoryDiff.title')"
      width="920px"
      (closed)="closed.emit()"
    >
      <!-- No search field here: the list itself takes the initial focus, so the keys work. -->
      <div
        class="dc-gpk-body"
        role="group"
        tabindex="-1"
        data-autofocus="true"
        [attr.aria-label]="i18n.t('git.directoryDiff.gridAria', { dir: dirLabel() })"
        (keydown)="grid.onKeydown($event)"
      >
        <p class="dc-gpk-target" data-testid="git-directory-diff-target">
          <dc-icon name="folder" [size]="14" tone="accent" />
          <span>{{
            i18n.t('git.directoryDiff.summary', { dir: dirLabel(), ref: refLabel() })
          }}</span>
        </p>

        <div class="dc-gpk-grid dc-gdd-grid">
          @if (loading()) {
            <p class="dc-gpk-state" role="status" data-testid="git-directory-diff-loading">
              {{ i18n.t('git.directoryDiff.loading') }}
            </p>
          } @else if (errorMessage(); as message) {
            <p class="dc-gpk-state dc-gpk-state-error" role="alert">{{ message }}</p>
          } @else if (rows().length === 0) {
            <p class="dc-gpk-state" data-testid="git-directory-diff-empty">
              {{ i18n.t('git.directoryDiff.empty', { dir: dirLabel(), ref: refLabel() }) }}
            </p>
          } @else {
            <dc-data-grid
              [tableModel]="tableModel()"
              [tableOptions]="grid.options"
              [ariaLabel]="i18n.t('git.directoryDiff.gridAria', { dir: dirLabel() })"
              [(tableApi)]="grid.api"
            />
          }
        </div>
        <p class="dc-gpk-hint" aria-live="polite" data-testid="git-directory-diff-count">
          {{ i18n.t('git.directoryDiff.count', { count: rows().length }) }}
        </p>

        @if (unsavedHint(); as hint) {
          <p class="dc-gdd-unsaved" role="status" data-testid="git-directory-diff-unsaved">
            <dc-icon name="warning" [size]="14" tone="warning" />
            <span>{{ hint }}</span>
          </p>
        }
        <div class="dc-gdd-diff" data-testid="git-directory-diff-preview">
          @if (diffLoading()) {
            <p class="dc-gpk-state" role="status">{{ i18n.t('git.directoryDiff.diffLoading') }}</p>
          } @else if (diffError(); as message) {
            <p class="dc-gpk-state dc-gpk-state-error" role="alert">{{ message }}</p>
          } @else if (activeDiff(); as diff) {
            <dc-file-compare
              [embedded]="true"
              [(mode)]="diffMode"
              [leftReadOnly]="true"
              [rightReadOnly]="true"
              [leftLabel]="diff.leftLabel"
              [rightLabel]="diff.rightLabel"
              [leftContent]="diff.leftContent"
              [rightContent]="diff.rightContent"
            />
          } @else if (rows().length > 0) {
            <p class="dc-gpk-state">{{ i18n.t('git.directoryDiff.selectHint') }}</p>
          }
        </div>
      </div>

      <div dcModalFooter class="dc-gpk-footer">
        <button
          type="button"
          class="dc-gpk-btn"
          data-testid="git-directory-diff-close"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.close') }}
        </button>
        <button
          type="button"
          class="dc-gpk-btn dc-gpk-btn-primary"
          data-testid="git-directory-diff-open"
          [disabled]="!activeDiff()"
          (click)="openInComparePanel()"
        >
          {{ i18n.t('git.directoryDiff.openInCompare') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: [
    GIT_PICKER_STYLES,
    `
      .dc-gdd-grid {
        height: 170px;
        flex-shrink: 0;
      }

      .dc-gdd-diff {
        display: flex;
        flex-direction: column;
        height: 300px;
        min-height: 0;
        overflow: hidden;
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface);
      }

      .dc-gdd-unsaved {
        display: flex;
        align-items: center;
        gap: 6px;
        margin: 0;
        padding: 5px 8px;
        border: 1px solid var(--dc-warning);
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface-alt);
        color: var(--dc-text);
        font-size: 12px;
        overflow-wrap: anywhere;
      }

      .dc-gdd-diff dc-file-compare {
        flex: 1 1 auto;
        min-height: 0;
      }
    `,
  ],
})
export class GitDirectoryDiffDialogComponent {
  private readonly backend = inject(GIT_BACKEND_API);
  readonly i18n = inject(I18nService);

  readonly open = input<boolean>(false);
  readonly repoPath = input.required<string>();
  /** Repository-relative folder; empty for the repository root. */
  readonly relDir = input<string>('');
  /** Folder as shown to the user. */
  readonly dirLabel = input<string>('');
  /** Revision, branch or tag as passed to Git. */
  readonly refName = input.required<string>();
  /** Revision, branch or tag as shown to the user (short hash, branch name). */
  readonly refLabel = input<string>('');

  /**
   * Asked for the file whose diff is shown: does the host hold unsaved edits of it (an open
   * editor buffer)? The local side of the preview is the file on disk, so the dialog says so.
   * Supplied by the host, because this package knows nothing about editors.
   */
  readonly unsavedCheck = input<GitUnsavedCheck | null>(null);

  readonly openInCompareRequested = output<GitDirectoryDiffOpenEvent>();
  readonly closed = output<void>();

  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly entries = signal<readonly ChangedFileEntry[]>([]);
  readonly diffLoading = signal<boolean>(false);
  readonly diffError = signal<string | null>(null);
  readonly unsavedHint = signal<string | null>(null);
  readonly activeDiff = signal<GitFileDiffPair | null>(null);
  readonly diffMode = signal<CompareViewMode>('sideBySide');
  private loadSeq = 0;
  private diffSeq = 0;
  private readonly statusBadge = new GitBadgeCellRenderer(
    (badge) => BADGE_TONES[badge] ?? 'modified',
  );

  readonly rows = computed<readonly DirectoryDiffGridRow[]>(() =>
    this.entries().map((entry) => ({
      status: STATUS_BADGES[entry.status],
      path: entry.oldPath ? `${entry.oldPath} -> ${entry.path}` : entry.path,
      stats: entry.additions + entry.deletions > 0 ? `+${entry.additions} -${entry.deletions}` : '',
      entry,
    })),
  );

  readonly grid = new GitPickerGrid<DirectoryDiffGridRow>(
    this.rows,
    (picked) => void this.loadDiff(picked.entry),
    true,
  );

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.rows()],
      defaultRowHeights: GIT_PICKER_ROW_HEIGHTS,
      columnDefs: [
        ColumnDef.create({
          property: 'status',
          headerLabel: this.i18n.t('git.directoryDiff.col.status'),
          width: px60,
          bodyRenderer: this.statusBadge,
        }),
        ColumnDef.create({
          property: 'path',
          headerLabel: this.i18n.t('git.directoryDiff.col.path'),
          width: px500,
        }),
        ColumnDef.create({
          property: 'stats',
          headerLabel: this.i18n.t('git.directoryDiff.col.changes'),
          width: px100,
        }),
      ],
    }),
  );

  constructor() {
    effect(() => {
      const repo = this.repoPath();
      const dir = this.relDir();
      const ref = this.refName();
      if (!this.open()) {
        return;
      }
      untracked(() => {
        this.grid.select(0);
        this.diffSeq++;
        this.activeDiff.set(null);
        this.diffError.set(null);
        this.unsavedHint.set(null);
        this.diffLoading.set(false);
        void this.load(repo, dir, ref);
      });
    });
  }

  openInComparePanel(): void {
    const pair = this.activeDiff();
    if (pair) {
      this.openInCompareRequested.emit({ path: pair.path, pair });
    }
  }

  private async load(repoPath: string, relDir: string, refName: string): Promise<void> {
    const seq = ++this.loadSeq;
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const entries = await this.backend.diffPathAgainstRev(
        repoPath,
        refName,
        relDir || null,
        true,
      );
      if (seq === this.loadSeq) {
        this.entries.set(entries);
      }
    } catch (err: unknown) {
      if (seq === this.loadSeq) {
        this.entries.set([]);
        this.errorMessage.set(gitErrorMessage(err));
      }
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  /** Loads `<ref>` versus the local file. A renamed file is read under its old name in `<ref>`. */
  private async loadDiff(entry: ChangedFileEntry): Promise<void> {
    const seq = ++this.diffSeq;
    const repoPath = this.repoPath();
    const refName = this.refName();
    this.diffLoading.set(true);
    this.diffError.set(null);
    this.unsavedHint.set(null);
    try {
      if (!this.backend.getFileRevisionsDiff) {
        throw new Error(this.i18n.t('git.directoryDiff.unsupported'));
      }
      const pair = await this.backend.getFileRevisionsDiff(repoPath, entry.path, {
        commitHash: refName,
        compareWithLocal: true,
      });
      let leftContent = pair.leftContent;
      if (entry.oldPath) {
        const old = await this.backend.readFileAtRevision(repoPath, refName, entry.oldPath);
        if (old.isBinary) {
          throw new Error(this.i18n.t('git.compare.binary', { name: gitFileName(entry.oldPath) }));
        }
        leftContent = old.content;
      }
      const unsaved = (await this.unsavedCheck()?.(entry.path)) ?? false;
      if (seq !== this.diffSeq) {
        return;
      }
      const name = gitFileName(entry.path);
      this.unsavedHint.set(unsaved ? this.i18n.t('git.directoryDiff.unsavedHint', { name }) : null);
      this.activeDiff.set({
        path: entry.path,
        leftLabel: `${this.refLabel() || refName}: ${gitFileName(entry.oldPath ?? entry.path)}`,
        rightLabel: this.i18n.t('git.compare.localLabel', { name }),
        leftContent,
        rightContent: pair.rightContent,
      });
    } catch (err: unknown) {
      if (seq === this.diffSeq) {
        this.activeDiff.set(null);
        this.diffError.set(gitErrorMessage(err));
      }
    } finally {
      if (seq === this.diffSeq) {
        this.diffLoading.set(false);
      }
    }
  }
}
