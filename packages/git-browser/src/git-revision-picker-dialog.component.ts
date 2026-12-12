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
import {
  DataGridComponent,
  DcIconComponent,
  I18nService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import { ColumnDef, TableFactory, TableModelIf, px130, px140, px400, px80 } from '@guiexpert/table';
import { CommitGraphRow, GIT_BACKEND_API } from './git-backend.api';
import {
  GIT_PICKER_ROW_HEIGHTS,
  GIT_PICKER_STYLES,
  GitPickerGrid,
  formatGitTimestamp,
  gitErrorMessage,
} from './git-picker-grid.helper';

/** Number of commits loaded for the picker (newest first). */
export const GIT_REVISION_PICKER_LIMIT = 200;

interface RevisionGridRow {
  readonly hash: string;
  readonly subject: string;
  readonly author: string;
  readonly date: string;
  readonly row: CommitGraphRow;
}

/**
 * Picker for `Git > Compare with Revision...`: lists the commits that touched a file or folder
 * and reports the chosen one. Opening the comparison is up to the host.
 */
@Component({
  selector: 'dc-git-revision-picker-dialog',
  imports: [DataGridComponent, DcIconComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.revisionPicker.title')"
      width="800px"
      (closed)="closed.emit()"
    >
      <div class="dc-gpk-body" role="group" tabindex="-1" (keydown)="grid.onKeydown($event)">
        <p class="dc-gpk-target" data-testid="git-revision-picker-target">
          <dc-icon [name]="isDir() ? 'folder' : 'file'" [size]="14" tone="accent" />
          <span>{{ targetLabel() }}</span>
        </p>
        <div class="dc-gpk-toolbar">
          <label class="dc-gpk-search">
            <dc-icon name="search" [size]="12" tone="muted" />
            <input
              type="search"
              class="dc-gpk-input"
              data-autofocus="true"
              data-testid="git-revision-picker-search"
              [attr.aria-label]="i18n.t('git.revisionPicker.searchAria')"
              [placeholder]="i18n.t('git.revisionPicker.searchPlaceholder')"
              [value]="query()"
              (input)="onQueryInput($event)"
            />
          </label>
        </div>

        <div class="dc-gpk-grid">
          @if (loading()) {
            <p class="dc-gpk-state" role="status" data-testid="git-revision-picker-loading">
              {{ i18n.t('git.revisionPicker.loading') }}
            </p>
          } @else if (errorMessage(); as message) {
            <p class="dc-gpk-state dc-gpk-state-error" role="alert">{{ message }}</p>
          } @else if (commits().length === 0) {
            <p class="dc-gpk-state" data-testid="git-revision-picker-empty">
              {{ i18n.t('git.revisionPicker.empty', { path: targetLabel() }) }}
            </p>
          } @else if (rows().length === 0) {
            <p class="dc-gpk-state" data-testid="git-revision-picker-no-match">
              {{ i18n.t('git.revisionPicker.noMatch') }}
            </p>
          } @else {
            <dc-data-grid
              [tableModel]="tableModel()"
              [tableOptions]="grid.options"
              [ariaLabel]="i18n.t('git.revisionPicker.gridAria', { path: targetLabel() })"
              [(tableApi)]="grid.api"
            />
          }
        </div>
        <p class="dc-gpk-hint" aria-live="polite" data-testid="git-revision-picker-count">
          {{ i18n.t('git.revisionPicker.count', { count: rows().length }) }}
        </p>
      </div>

      <div dcModalFooter class="dc-gpk-footer">
        <button
          type="button"
          class="dc-gpk-btn"
          data-testid="git-revision-picker-cancel"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gpk-btn dc-gpk-btn-primary"
          data-testid="git-revision-picker-confirm"
          [disabled]="rows().length === 0"
          (click)="grid.confirm()"
        >
          {{ i18n.t('git.revisionPicker.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: [GIT_PICKER_STYLES],
})
export class GitRevisionPickerDialogComponent {
  private readonly backend = inject(GIT_BACKEND_API);
  readonly i18n = inject(I18nService);

  readonly open = input<boolean>(false);
  readonly repoPath = input.required<string>();
  /** Repository-relative file or folder; empty for the repository root. */
  readonly relPath = input<string>('');
  readonly isDir = input<boolean>(false);
  /** Path as shown to the user. */
  readonly targetLabel = input<string>('');

  readonly revisionPicked = output<CommitGraphRow>();
  readonly closed = output<void>();

  readonly query = signal<string>('');
  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly commits = signal<readonly CommitGraphRow[]>([]);
  private loadSeq = 0;

  readonly rows = computed<readonly RevisionGridRow[]>(() => {
    const needle = this.query().trim().toLowerCase();
    return this.commits()
      .filter(
        ({ commit }) =>
          !needle ||
          commit.hash.toLowerCase().includes(needle) ||
          commit.author.toLowerCase().includes(needle) ||
          commit.subject.toLowerCase().includes(needle),
      )
      .map((row) => ({
        hash: row.commit.hash.slice(0, 7),
        subject: row.commit.subject,
        author: row.commit.author,
        date: formatGitTimestamp(row.commit.timestamp),
        row,
      }));
  });

  readonly grid = new GitPickerGrid<RevisionGridRow>(this.rows, (picked) =>
    this.revisionPicked.emit(picked.row),
  );

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.rows()],
      defaultRowHeights: GIT_PICKER_ROW_HEIGHTS,
      columnDefs: [
        ColumnDef.create({
          property: 'hash',
          headerLabel: this.i18n.t('git.revisionPicker.col.hash'),
          width: px80,
        }),
        ColumnDef.create({
          property: 'subject',
          headerLabel: this.i18n.t('git.revisionPicker.col.subject'),
          width: px400,
        }),
        ColumnDef.create({
          property: 'author',
          headerLabel: this.i18n.t('git.revisionPicker.col.author'),
          width: px140,
        }),
        ColumnDef.create({
          property: 'date',
          headerLabel: this.i18n.t('git.revisionPicker.col.date'),
          width: px130,
        }),
      ],
    }),
  );

  constructor() {
    effect(() => {
      const repo = this.repoPath();
      const path = this.relPath();
      if (!this.open()) {
        return;
      }
      untracked(() => {
        this.query.set('');
        this.grid.select(0);
        void this.load(repo, path);
      });
    });
  }

  onQueryInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
    this.grid.selectedIndex.set(0);
  }

  private async load(repoPath: string, relPath: string): Promise<void> {
    const seq = ++this.loadSeq;
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      // The history of the checked-out branch, like `Show History`; without a branch Git would
      // list the commits of every branch.
      const rows = await this.backend.fileHistory(
        repoPath,
        relPath || '.',
        GIT_REVISION_PICKER_LIMIT,
        { branch: 'HEAD' },
      );
      if (seq === this.loadSeq) {
        this.commits.set(rows);
      }
    } catch (err: unknown) {
      if (seq === this.loadSeq) {
        this.commits.set([]);
        this.errorMessage.set(gitErrorMessage(err));
      }
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }
}
