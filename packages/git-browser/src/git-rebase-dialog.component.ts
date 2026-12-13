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
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import { BranchRef, GIT_BACKEND_API, GitOperationKind } from './git-backend.api';
import { gitRefArgument, gitRefDisplayName } from './git-branch-tag-picker-dialog.component';
import {
  GitConflictNoteComponent,
  GitOperationNoteComponent,
  GitUnsavedNoteComponent,
} from './git-sync-dialog-parts.component';
import {
  GitSyncCompletedEvent,
  GitWorkingCopyHost,
  errorText,
  operationInProgress,
  runOnWorkingCopy,
} from './git-sync-dialogs.models';

/** Most refs the list renders at once; the filter narrows larger repositories. */
export const GIT_REBASE_LIST_LIMIT = 200;

const KIND_ORDER: Readonly<Record<BranchRef['kind'], number>> = { local: 0, remote: 1, tag: 2 };

/**
 * `Git > Rebase...`: rebases the checked out branch onto a branch, remote branch or tag
 * (`git rebase <full ref>`). Conflicts leave the dialog with the way to the resolution and to
 * `Abort Rebase`; `Open Interactive Rebase...` leads to the existing interactive rebase view.
 */
@Component({
  selector: 'dc-git-rebase-dialog',
  imports: [
    DcIconComponent,
    GitConflictNoteComponent,
    GitOperationNoteComponent,
    GitUnsavedNoteComponent,
    ModalDialogComponent,
  ],
  styleUrl: './git-sync-dialogs.css',
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.rebase.title')"
      width="560px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-rebase-dialog" (keydown)="onKeydown($event)">
        <p class="dc-gsd-head">
          <dc-icon name="git-branch" [size]="14" tone="accent" />
          <span>{{ i18n.t('git.rebase.current', { branch: branchLabel() }) }}</span>
        </p>
        <input
          class="dc-gsd-input"
          data-testid="git-rebase-filter"
          data-autofocus="true"
          [attr.aria-label]="i18n.t('git.rebase.filterAria')"
          [placeholder]="i18n.t('git.rebase.filterPlaceholder')"
          [value]="filter()"
          [disabled]="busy()"
          (input)="onFilter($event)"
        />
        @if (loading()) {
          <p class="dc-gsd-muted" role="status">{{ i18n.t('git.sync.loading') }}</p>
        } @else {
          @if (visible().length === 0) {
            <p class="dc-gsd-empty" data-testid="git-rebase-empty">
              {{ i18n.t('git.rebase.noMatch') }}
            </p>
          } @else {
            <ul
              class="dc-gsd-list"
              role="listbox"
              [attr.aria-label]="i18n.t('git.rebase.ontoAria')"
            >
              @for (ref of visible(); track ref.fullRef || ref.name; let idx = $index) {
                <li role="none">
                  <button
                    type="button"
                    role="option"
                    class="dc-gsd-row dc-gsd-row-button"
                    data-testid="git-rebase-ref"
                    [attr.data-ref]="refArg(ref)"
                    [attr.aria-selected]="idx === selectedIndex()"
                    [disabled]="busy()"
                    (click)="selectedIndex.set(idx)"
                    (dblclick)="selectedIndex.set(idx); rebase()"
                  >
                    <span class="dc-gsd-subject dc-gsd-mono">{{ display(ref) }}</span>
                    <span class="dc-gsd-meta">{{ kindLabel(ref) }}</span>
                  </button>
                </li>
              }
            </ul>
            @if (hiddenCount() > 0) {
              <p class="dc-gsd-muted">{{ i18n.t('git.rebase.more', { count: hiddenCount() }) }}</p>
            }
          }
          <div class="dc-gsd-actions">
            <button
              type="button"
              class="dc-gsd-link"
              data-testid="git-rebase-interactive"
              (click)="interactiveRequested.emit()"
            >
              {{ i18n.t('git.rebase.openInteractive') }}
            </button>
          </div>
          <dc-git-unsaved-note [files]="unsaved()" />
        }

        @if (operation(); as op) {
          <dc-git-operation-note
            [kind]="op"
            [repoPath]="repoPath()"
            [workingCopy]="workingCopy()"
            [detail]="error() ?? ''"
            (resolve)="resolveConflictsRequested.emit()"
            (aborted)="onAborted()"
          />
        } @else if (conflict()) {
          <dc-git-conflict-note
            [message]="i18n.t('git.rebase.conflicts')"
            [detail]="error() ?? ''"
            (resolve)="resolveConflictsRequested.emit()"
          />
        } @else if (error(); as message) {
          <div class="dc-gsd-error" data-testid="git-rebase-error" role="alert">
            <span class="dc-gsd-error-text">{{ message }}</span>
          </div>
        }
        @if (notice(); as message) {
          <p class="dc-gsd-note" role="status">{{ message }}</p>
        }
      </div>

      <div dcModalFooter class="dc-gsd-footer">
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-rebase-cancel"
          (click)="closed.emit()"
        >
          {{ conflict() || operation() ? i18n.t('common.close') : i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-primary"
          data-testid="git-rebase-confirm"
          [disabled]="!canRebase()"
          (click)="rebase()"
        >
          {{ busy() ? i18n.t('git.rebase.running') : i18n.t('git.rebase.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitRebaseDialogComponent {
  readonly i18n = inject(I18nService);
  readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);

  readonly rebased = output<GitSyncCompletedEvent>();
  readonly interactiveRequested = output<void>();
  readonly resolveConflictsRequested = output<void>();
  readonly closed = output<void>();

  readonly loading = signal(false);
  readonly refs = signal<readonly BranchRef[]>([]);
  readonly currentBranch = signal<string | null>(null);
  /** Checked out branch, or `HEAD` while it is detached. */
  readonly branchLabel = computed(() => this.currentBranch() ?? 'HEAD');
  readonly filter = signal('');
  readonly selectedIndex = signal(0);
  readonly unsaved = signal<readonly string[]>([]);
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  readonly notice = signal<string | null>(null);
  readonly conflict = signal(false);
  readonly operation = signal<GitOperationKind | null>(null);

  /** Every ref except the checked out branch, local first, then remote branches and tags. */
  private readonly matches = computed(() => {
    const needle = this.filter().trim().toLowerCase();
    return this.refs()
      .filter((ref) => !(ref.kind === 'local' && ref.isHead))
      .filter((ref) => !needle || this.display(ref).toLowerCase().includes(needle))
      .sort(
        (a, b) =>
          KIND_ORDER[a.kind] - KIND_ORDER[b.kind] || this.display(a).localeCompare(this.display(b)),
      );
  });
  readonly visible = computed(() => this.matches().slice(0, GIT_REBASE_LIST_LIMIT));
  readonly hiddenCount = computed(() => Math.max(0, this.matches().length - GIT_REBASE_LIST_LIMIT));
  readonly selected = computed(() => this.visible()[this.selectedIndex()] ?? null);
  readonly canRebase = computed(
    () => !this.busy() && !this.conflict() && !this.operation() && !!this.selected(),
  );

  constructor() {
    effect(() => {
      if (this.open()) {
        // Untracked: the signals `load` reads must not re-run it (that would reset the
        // user's choices whenever the preview changes).
        untracked(() => void this.load());
      }
    });
  }

  display(ref: BranchRef): string {
    return gitRefDisplayName(ref);
  }

  refArg(ref: BranchRef): string {
    return gitRefArgument(ref);
  }

  kindLabel(ref: BranchRef): string {
    return ref.kind === 'local'
      ? this.i18n.t('git.rebase.kindLocal')
      : ref.kind === 'remote'
        ? this.i18n.t('git.rebase.kindRemote')
        : this.i18n.t('git.rebase.kindTag');
  }

  onFilter(event: Event): void {
    this.filter.set((event.target as HTMLInputElement).value);
    this.selectedIndex.set(0);
  }

  /** Arrow keys move the selection, `Enter` rebases (unless a button has the focus). */
  onKeydown(event: KeyboardEvent): void {
    const count = this.visible().length;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      this.selectedIndex.set(Math.min(Math.max(this.selectedIndex() + step, 0), count - 1));
    } else if (event.key === 'Enter' && (event.target as HTMLElement).tagName === 'INPUT') {
      event.preventDefault();
      void this.rebase();
    }
  }

  async load(): Promise<void> {
    const repoPath = this.repoPath();
    this.loading.set(true);
    this.error.set(null);
    this.notice.set(null);
    this.conflict.set(false);
    try {
      const [refs, status, unsaved, operation] = await Promise.all([
        this.backend.listBranchesAndTags(repoPath),
        this.backend.getStatus(repoPath),
        this.workingCopy()?.unsavedFiles(repoPath) ?? Promise.resolve([]),
        operationInProgress(this.backend, repoPath),
      ]);
      this.operation.set(operation);
      this.refs.set(refs);
      this.currentBranch.set(status.branch ?? null);
      this.unsaved.set(unsaved);
      this.selectedIndex.set(0);
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.loading.set(false);
    }
  }

  async rebase(): Promise<void> {
    const ref = this.selected();
    const rebaseFn = this.backend.rebase?.bind(this.backend);
    if (!ref || !this.canRebase()) {
      return;
    }
    if (!rebaseFn) {
      this.error.set(this.i18n.t('git.sync.unsupported'));
      return;
    }
    const repoPath = this.repoPath();
    this.busy.set(true);
    this.error.set(null);
    this.notice.set(null);
    try {
      const result = await runOnWorkingCopy(this.workingCopy(), repoPath, () =>
        rebaseFn(repoPath, gitRefArgument(ref)),
      );
      if (result.hasConflicts) {
        this.conflict.set(true);
        this.error.set(result.output);
        this.operation.set(await operationInProgress(this.backend, repoPath));
        return;
      }
      this.rebased.emit({ kind: 'rebase', output: result.output, target: this.display(ref) });
    } catch (err: unknown) {
      this.error.set(errorText(err));
      // Stopped part way without conflict entries (signature, foreign lock): say so.
      this.operation.set(await operationInProgress(this.backend, repoPath));
    } finally {
      this.busy.set(false);
    }
  }

  /** The stopped operation was aborted: back to a clean dialog. */
  onAborted(): void {
    this.operation.set(null);
    this.conflict.set(false);
    this.error.set(null);
    this.notice.set(this.i18n.t('git.operation.aborted'));
  }
}
