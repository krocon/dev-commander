import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DcFileIconComponent,
  DcIconComponent,
  I18nService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  FileStatusKind,
  GIT_BACKEND_API,
  GitRollbackResult,
  WorkingTreeFile,
} from './git-backend.api';

export type GitRollbackScopeKind = 'file' | 'directory' | 'repository';

export interface GitRollbackCompletedEvent {
  readonly result: GitRollbackResult;
  /** Repository-relative files that were sent to the rollback. */
  readonly paths: readonly string[];
  readonly deleteUntracked: boolean;
}

interface RollbackRow {
  readonly file: WorkingTreeFile;
  readonly badge: string;
  readonly untracked: boolean;
  readonly selectable: boolean;
  readonly checked: boolean;
}

const STATUS_BADGES: Readonly<Record<FileStatusKind, string>> = {
  modified: 'M',
  added: 'A',
  deleted: 'D',
  renamed: 'R',
  conflicted: 'C',
  untracked: '?',
};

/**
 * Confirmation dialog for `Git > Rollback...`. Lists every affected file, preselects tracked
 * changes and deletes untracked files only after the explicit option was switched on.
 */
@Component({
  selector: 'dc-git-rollback-dialog',
  imports: [DcFileIconComponent, DcIconComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.rollback.title')"
      width="560px"
      (closed)="closed.emit()"
    >
      <div class="dc-grb-body">
        <p class="dc-grb-scope" data-testid="git-rollback-scope">
          <dc-icon [name]="scopeKind() === 'file' ? 'file' : 'folder'" [size]="14" tone="accent" />
          <span>{{ scopeText() }}</span>
        </p>
        <p class="dc-grb-intro">{{ i18n.t('git.rollback.intro') }}</p>

        @if (rows().length === 0) {
          <p class="dc-grb-empty" data-testid="git-rollback-empty">
            {{ i18n.t('git.rollback.empty') }}
          </p>
        } @else {
          <div class="dc-grb-toolbar">
            <span class="dc-grb-count" aria-live="polite">{{
              i18n.t('git.rollback.selectedCount', { count: selectedPaths().length })
            }}</span>
            <span class="dc-grb-toolbar-actions">
              <button
                type="button"
                class="dc-grb-link"
                data-testid="git-rollback-select-all"
                (click)="selectAll()"
              >
                {{ i18n.t('git.rollback.selectAll') }}
              </button>
              <button
                type="button"
                class="dc-grb-link"
                data-testid="git-rollback-select-none"
                (click)="selectNone()"
              >
                {{ i18n.t('git.rollback.selectNone') }}
              </button>
            </span>
          </div>

          <ul class="dc-grb-list" [attr.aria-label]="i18n.t('git.rollback.fileListAria')">
            @for (row of rows(); track row.file.path) {
              <li class="dc-grb-row" [class.dc-grb-row-off]="!row.selectable">
                <label class="dc-grb-row-label">
                  <input
                    type="checkbox"
                    [attr.data-path]="row.file.path"
                    [checked]="row.checked"
                    [disabled]="!row.selectable || busy()"
                    (change)="toggle(row.file.path, $event)"
                  />
                  <span class="dc-grb-badge" [attr.data-status]="row.file.status">{{
                    row.badge
                  }}</span>
                  <dc-file-icon [path]="row.file.path" [size]="14" />
                  <span class="dc-grb-path">{{ row.file.path }}</span>
                  @if (row.untracked && !row.selectable) {
                    <span class="dc-grb-note">{{ i18n.t('git.rollback.untrackedKept') }}</span>
                  }
                </label>
              </li>
            }
          </ul>
        }

        <label class="dc-grb-option">
          <input
            type="checkbox"
            data-testid="git-rollback-delete-untracked"
            [checked]="deleteUntracked()"
            [disabled]="busy()"
            (change)="onDeleteUntrackedChange($event)"
          />
          <span>{{ i18n.t('git.rollback.deleteUntracked') }}</span>
        </label>
        @if (deleteUntracked()) {
          <p class="dc-grb-warning" role="alert">
            <dc-icon name="warning" [size]="14" tone="danger" />
            <span>{{ i18n.t('git.rollback.deleteWarning') }}</span>
          </p>
        }
        @if (errorMessage(); as message) {
          <p class="dc-grb-error" data-testid="git-rollback-error" role="alert">
            <dc-icon name="error" [size]="14" tone="danger" />
            <span>{{ message }}</span>
          </p>
        }
      </div>

      <div dcModalFooter class="dc-grb-footer">
        <button
          type="button"
          class="dc-grb-btn"
          data-autofocus="true"
          data-testid="git-rollback-cancel"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-grb-btn dc-grb-btn-danger"
          data-testid="git-rollback-confirm"
          [disabled]="selectedPaths().length === 0 || busy()"
          (click)="confirm()"
        >
          {{ busy() ? i18n.t('git.rollback.running') : i18n.t('git.rollback.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-grb-body {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-size: 13px;
      color: var(--dc-text);
    }

    .dc-grb-scope,
    .dc-grb-intro,
    .dc-grb-empty,
    .dc-grb-warning,
    .dc-grb-error {
      margin: 0;
    }

    .dc-grb-scope {
      display: flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
      overflow-wrap: anywhere;
    }

    .dc-grb-intro,
    .dc-grb-empty,
    .dc-grb-count,
    .dc-grb-note {
      color: var(--dc-text-muted);
    }

    .dc-grb-toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-grb-toolbar-actions {
      display: inline-flex;
      gap: 10px;
    }

    .dc-grb-link {
      padding: 2px 4px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-accent);
      font: inherit;
      cursor: pointer;
    }

    .dc-grb-link:hover {
      background: var(--dc-bg-hover);
    }

    .dc-grb-list {
      margin: 0;
      padding: 4px;
      list-style: none;
      max-height: 260px;
      overflow: auto;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-grb-row-label,
    .dc-grb-option {
      display: flex;
      align-items: center;
      gap: 7px;
      cursor: pointer;
    }

    .dc-grb-row-label {
      padding: 3px 6px;
      border-radius: var(--dc-radius-sm);
    }

    .dc-grb-row-label:hover {
      background: var(--dc-bg-hover);
    }

    .dc-grb-row-off .dc-grb-row-label {
      cursor: default;
    }

    .dc-grb-row-off .dc-grb-path {
      color: var(--dc-text-muted);
    }

    .dc-grb-path {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow-wrap: anywhere;
    }

    .dc-grb-note {
      margin-left: auto;
      font-size: 11px;
      white-space: nowrap;
    }

    .dc-grb-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex-shrink: 0;
      width: 18px;
      height: 18px;
      border-radius: var(--dc-radius-sm);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      background: var(--ed-diff-modified);
      color: var(--dc-accent);
    }

    .dc-grb-badge[data-status='added'],
    .dc-grb-badge[data-status='untracked'] {
      background: var(--ed-diff-added);
      color: var(--dc-success);
    }

    .dc-grb-badge[data-status='deleted'],
    .dc-grb-badge[data-status='conflicted'] {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-grb-warning,
    .dc-grb-error {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      padding: 6px 8px;
      border: 1px solid var(--dc-danger);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-diff-removed);
      color: var(--dc-text);
    }

    .dc-grb-footer {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
    }

    .dc-grb-btn {
      padding: 5px 14px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font: inherit;
      font-size: 13px;
      cursor: pointer;
    }

    .dc-grb-btn:hover:not(:disabled) {
      background: var(--dc-bg-control-hover);
    }

    .dc-grb-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-grb-btn-danger {
      border-color: var(--dc-danger);
      background: var(--dc-danger);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-grb-btn-danger:hover:not(:disabled) {
      background: var(--dc-danger);
      opacity: 0.9;
    }

    .dc-grb-btn:focus-visible,
    .dc-grb-link:focus-visible,
    .dc-grb-row-label:focus-within,
    .dc-grb-option:focus-within {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class GitRollbackDialogComponent {
  private readonly backend = inject(GIT_BACKEND_API);
  readonly i18n = inject(I18nService);

  readonly open = input<boolean>(false);
  readonly repoPath = input.required<string>();
  readonly scopeKind = input<GitRollbackScopeKind>('file');
  /** File name, folder name or empty for the whole repository. */
  readonly scopeLabel = input<string>('');
  readonly files = input<readonly WorkingTreeFile[]>([]);

  readonly rolledBack = output<GitRollbackCompletedEvent>();
  readonly closed = output<void>();

  readonly deleteUntracked = signal<boolean>(false);
  readonly busy = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  private readonly unchecked = signal<ReadonlySet<string>>(new Set());

  readonly rows = computed<readonly RollbackRow[]>(() => {
    const allowUntracked = this.deleteUntracked();
    const unchecked = this.unchecked();
    return this.files().map((file) => {
      const untracked = file.status === 'untracked';
      const selectable = !untracked || allowUntracked;
      return {
        file,
        badge: STATUS_BADGES[file.status],
        untracked,
        selectable,
        checked: selectable && !unchecked.has(file.path),
      };
    });
  });

  readonly selectedPaths = computed<readonly string[]>(() =>
    this.rows()
      .filter((row) => row.checked)
      .map((row) => row.file.path),
  );

  readonly scopeText = computed<string>(() => {
    const kind = this.scopeKind();
    return kind === 'repository'
      ? this.i18n.t('git.rollback.scope.repository')
      : this.i18n.t(kind === 'file' ? 'git.rollback.scope.file' : 'git.rollback.scope.directory', {
          name: this.scopeLabel(),
        });
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.deleteUntracked.set(false);
        this.unchecked.set(new Set());
        this.errorMessage.set(null);
        this.busy.set(false);
      }
    });
  }

  toggle(path: string, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.unchecked.update((prev) => {
      const next = new Set(prev);
      if (checked) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }

  selectAll(): void {
    this.unchecked.set(new Set());
  }

  selectNone(): void {
    this.unchecked.set(new Set(this.files().map((file) => file.path)));
  }

  onDeleteUntrackedChange(event: Event): void {
    this.deleteUntracked.set((event.target as HTMLInputElement).checked);
  }

  async confirm(): Promise<void> {
    const paths = this.selectedPaths();
    if (paths.length === 0 || this.busy()) {
      return;
    }
    if (!this.backend.rollbackPaths) {
      this.errorMessage.set(this.i18n.t('git.rollback.unsupported'));
      return;
    }
    const deleteUntracked = this.deleteUntracked();
    this.busy.set(true);
    this.errorMessage.set(null);
    try {
      const result = await this.backend.rollbackPaths(this.repoPath(), paths, deleteUntracked);
      this.rolledBack.emit({ result, paths, deleteUntracked });
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.busy.set(false);
    }
  }
}
