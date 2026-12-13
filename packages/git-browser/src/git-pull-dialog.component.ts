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
import { BranchRef, GIT_BACKEND_API, GitOperationKind, RemoteInfo } from './git-backend.api';
import {
  GitConflictNoteComponent,
  GitOperationNoteComponent,
  GitUnsavedNoteComponent,
} from './git-sync-dialog-parts.component';
import {
  GitSyncCompletedEvent,
  GitWorkingCopyHost,
  errorText,
  hasConflicts,
  operationInProgress,
  runOnWorkingCopy,
} from './git-sync-dialogs.models';

/** Branch name below `refs/remotes/<remote>/`, or null for another remote or `<remote>/HEAD`. */
function remoteBranchName(ref: BranchRef, remote: string): string | null {
  const prefix = `refs/remotes/${remote}/`;
  const full = ref.fullRef || `refs/remotes/${ref.name}`;
  if (ref.kind !== 'remote' || !full.startsWith(prefix)) {
    return null;
  }
  const name = full.slice(prefix.length);
  return name && name !== 'HEAD' ? name : null;
}

/**
 * `Git > Pull...`: remote, remote branch and strategy (merge or `--rebase`). Unsaved editor
 * changes are saved first and open editors reload afterwards; a conflict leaves the dialog in a
 * conflict state with the way to the resolution (and back out of a paused rebase).
 */
@Component({
  selector: 'dc-git-pull-dialog',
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
      [title]="i18n.t('git.pull.title')"
      width="560px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-pull-dialog">
        @if (loading()) {
          <p class="dc-gsd-muted" role="status">{{ i18n.t('git.sync.loading') }}</p>
        } @else if (remotes().length === 0) {
          <div class="dc-gsd-note" data-testid="git-pull-no-remote">
            <dc-icon name="info" [size]="14" tone="accent" />
            <span>{{ i18n.t('git.sync.noRemote') }}</span>
          </div>
          <div class="dc-gsd-actions">
            <button type="button" class="dc-gsd-link" (click)="manageRemotesRequested.emit()">
              {{ i18n.t('git.sync.manageRemotes') }}
            </button>
          </div>
        } @else {
          <p class="dc-gsd-head">
            <dc-icon name="git-branch" [size]="14" tone="accent" />
            <span>{{ i18n.t('git.pull.into', { branch: branchLabel() }) }}</span>
          </p>
          <div class="dc-gsd-grid">
            <label for="dc-git-pull-remote">{{ i18n.t('git.sync.remote') }}</label>
            <select
              id="dc-git-pull-remote"
              class="dc-gsd-select"
              data-testid="git-pull-remote"
              [disabled]="busy()"
              (change)="onRemoteChange($event)"
            >
              @for (r of remotes(); track r.name) {
                <option [value]="r.name" [selected]="r.name === remote()">{{ r.name }}</option>
              }
            </select>
            <label for="dc-git-pull-branch">{{ i18n.t('git.pull.branch') }}</label>
            <select
              id="dc-git-pull-branch"
              class="dc-gsd-select dc-gsd-mono"
              data-testid="git-pull-branch"
              [disabled]="busy() || branches().length === 0"
              (change)="branch.set(valueOf($event))"
            >
              @for (b of branches(); track b) {
                <option [value]="b" [selected]="b === branch()">{{ b }}</option>
              }
            </select>
          </div>
          @if (branches().length === 0) {
            <p class="dc-gsd-empty" data-testid="git-pull-no-branches">
              {{ i18n.t('git.pull.noBranches', { remote: remote() }) }}
            </p>
          }
          <fieldset class="dc-gsd-options" [disabled]="busy()">
            <legend class="dc-gsd-muted">{{ i18n.t('git.pull.strategy') }}</legend>
            <label class="dc-gsd-radio">
              <input
                type="radio"
                name="dc-git-pull-strategy"
                data-testid="git-pull-merge"
                [checked]="!rebase()"
                (change)="rebase.set(false)"
              />
              <span>{{ i18n.t('git.pull.merge') }}</span>
            </label>
            <label class="dc-gsd-radio">
              <input
                type="radio"
                name="dc-git-pull-strategy"
                data-testid="git-pull-rebase"
                [checked]="rebase()"
                (change)="rebase.set(true)"
              />
              <span>{{ i18n.t('git.pull.rebase') }}</span>
            </label>
          </fieldset>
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
            [message]="i18n.t('git.pull.conflicts')"
            [detail]="error() ?? ''"
            (resolve)="resolveConflictsRequested.emit()"
          />
        } @else if (error(); as message) {
          <div class="dc-gsd-error" data-testid="git-pull-error" role="alert">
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
          data-testid="git-pull-cancel"
          (click)="closed.emit()"
        >
          {{ conflict() || operation() ? i18n.t('common.close') : i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-primary"
          data-testid="git-pull-confirm"
          data-autofocus="true"
          [disabled]="!canPull()"
          (click)="pull()"
        >
          {{ busy() ? i18n.t('git.pull.running') : i18n.t('git.pull.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitPullDialogComponent {
  readonly i18n = inject(I18nService);
  readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);

  readonly pulled = output<GitSyncCompletedEvent>();
  readonly resolveConflictsRequested = output<void>();
  readonly manageRemotesRequested = output<void>();
  readonly closed = output<void>();

  readonly loading = signal(false);
  readonly remotes = signal<readonly RemoteInfo[]>([]);
  readonly refs = signal<readonly BranchRef[]>([]);
  readonly currentBranch = signal<string | null>(null);
  /** Checked out branch, or `HEAD` while it is detached. */
  readonly branchLabel = computed(() => this.currentBranch() ?? 'HEAD');
  readonly remote = signal('');
  readonly branch = signal('');
  readonly rebase = signal(false);
  readonly unsaved = signal<readonly string[]>([]);
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  readonly conflict = signal(false);
  readonly notice = signal<string | null>(null);
  readonly operation = signal<GitOperationKind | null>(null);

  readonly branches = computed(() => {
    const remote = this.remote();
    const names = this.refs()
      .map((ref) => remoteBranchName(ref, remote))
      .filter((name): name is string => !!name);
    return [...new Set(names)].sort((a, b) => a.localeCompare(b));
  });

  readonly canPull = computed(
    () =>
      !this.busy() && !this.conflict() && !this.operation() && !!this.remote() && !!this.branch(),
  );

  /** Upstream of the checked out branch, used for the initial selection. */
  private upstream: { remote: string; branch: string } | null = null;

  constructor() {
    effect(() => {
      if (this.open()) {
        // Untracked: the signals `load` reads must not re-run it (that would reset the
        // user's choices whenever the preview changes).
        untracked(() => void this.load());
      }
    });
  }

  valueOf(event: Event): string {
    return (event.target as HTMLSelectElement).value;
  }

  onRemoteChange(event: Event): void {
    this.remote.set(this.valueOf(event));
    this.branch.set(this.defaultBranch());
  }

  async load(): Promise<void> {
    const repoPath = this.repoPath();
    this.loading.set(true);
    this.error.set(null);
    this.conflict.set(false);
    try {
      const [remotes, refs, preview, status, unsaved, operation] = await Promise.all([
        this.backend.listRemotes(repoPath),
        this.backend.listBranchesAndTags(repoPath),
        this.backend.pushPreview(repoPath, { limit: 0 }),
        this.backend.getStatus(repoPath),
        this.workingCopy()?.unsavedFiles(repoPath) ?? Promise.resolve([]),
        operationInProgress(this.backend, repoPath),
      ]);
      this.operation.set(operation);
      this.remotes.set(remotes);
      this.refs.set(refs);
      this.unsaved.set(unsaved);
      this.currentBranch.set(status.branch ?? null);
      this.upstream =
        preview.hasUpstream && preview.remote && preview.remoteBranch
          ? { remote: preview.remote, branch: preview.remoteBranch }
          : null;
      this.remote.set(this.upstream?.remote ?? preview.remote ?? remotes[0]?.name ?? '');
      this.branch.set(this.defaultBranch());
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.loading.set(false);
    }
  }

  /** Upstream branch on that remote, else the branch of the same name, else the first one. */
  private defaultBranch(): string {
    const list = this.branches();
    const preferred = [
      this.upstream?.remote === this.remote() ? this.upstream.branch : null,
      this.currentBranch(),
    ];
    return preferred.find((name) => !!name && list.includes(name)) ?? list[0] ?? '';
  }

  async pull(): Promise<void> {
    const pullFn = this.backend.pull?.bind(this.backend);
    if (!this.canPull() || !pullFn) {
      return;
    }
    const repoPath = this.repoPath();
    const remote = this.remote();
    const branch = this.branch();
    this.busy.set(true);
    this.error.set(null);
    this.notice.set(null);
    try {
      const out = await runOnWorkingCopy(this.workingCopy(), repoPath, () =>
        pullFn(repoPath, { remote, branch, rebase: this.rebase() }),
      );
      this.pulled.emit({ kind: 'pull', output: out, target: `${remote}/${branch}` });
    } catch (err: unknown) {
      this.error.set(errorText(err));
      this.operation.set(await operationInProgress(this.backend, repoPath));
      this.conflict.set(await hasConflicts(this.backend, repoPath));
    } finally {
      this.busy.set(false);
    }
  }

  /** The stopped merge or rebase was aborted: back to a clean dialog. */
  onAborted(): void {
    this.operation.set(null);
    this.conflict.set(false);
    this.error.set(null);
    this.notice.set(this.i18n.t('git.operation.aborted'));
  }
}
