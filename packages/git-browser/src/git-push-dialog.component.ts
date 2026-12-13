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
import { GIT_BACKEND_API, GitOperationKind, GitPushPreview, RemoteInfo } from './git-backend.api';
import { GitOperationNoteComponent } from './git-sync-dialog-parts.component';
import {
  GitSyncCompletedEvent,
  GitWorkingCopyHost,
  errorText,
  operationInProgress,
} from './git-sync-dialogs.models';

/** Git's wording when the remote has commits the local branch does not have. */
const REJECTED_PUSH = /\[rejected\]|non-fast-forward|fetch first|stale info/i;

/**
 * `Git > Push...`: shows the branch, the target remote and branch and the outgoing commits
 * before anything is sent. Sends the branch with a full refspec, optionally with `-u` and
 * `--force-with-lease`; a rejected push stays in the dialog with Git's message.
 */
@Component({
  selector: 'dc-git-push-dialog',
  imports: [DcIconComponent, GitOperationNoteComponent, ModalDialogComponent],
  styleUrl: './git-sync-dialogs.css',
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.push.title')"
      width="620px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-push-dialog">
        @if (operation(); as op) {
          <dc-git-operation-note
            [kind]="op"
            [repoPath]="repoPath()"
            [workingCopy]="workingCopy()"
            (resolve)="resolveConflictsRequested.emit()"
            (aborted)="operation.set(null)"
          />
        }
        @if (loading()) {
          <p class="dc-gsd-muted" role="status">{{ i18n.t('git.sync.loading') }}</p>
        } @else if (loadError(); as message) {
          <div class="dc-gsd-error" role="alert">
            <span class="dc-gsd-error-text">{{ message }}</span>
          </div>
        } @else if (preview(); as p) {
          @if (remotes().length === 0) {
            <div class="dc-gsd-note" data-testid="git-push-no-remote">
              <dc-icon name="info" [size]="14" tone="accent" />
              <span>{{ i18n.t('git.sync.noRemote') }}</span>
            </div>
            <div class="dc-gsd-actions">
              <button type="button" class="dc-gsd-link" (click)="manageRemotesRequested.emit()">
                {{ i18n.t('git.sync.manageRemotes') }}
              </button>
            </div>
          } @else if (!p.hasCommits) {
            <div class="dc-gsd-note" data-testid="git-push-no-commits">
              <dc-icon name="info" [size]="14" tone="accent" />
              <span>{{ i18n.t('git.push.noCommits') }}</span>
            </div>
          } @else if (!p.branch) {
            <div class="dc-gsd-note" data-testid="git-push-detached">
              <dc-icon name="warning" [size]="14" tone="warning" />
              <span>{{ i18n.t('git.push.detached') }}</span>
            </div>
          } @else {
            <p class="dc-gsd-head" data-testid="git-push-route">
              <dc-icon name="git-branch" [size]="14" tone="accent" />
              <span class="dc-gsd-mono">{{ p.branch }}</span>
              <dc-icon name="arrow-right" [size]="12" tone="muted" />
              <span class="dc-gsd-mono">{{ remote() }} : {{ targetBranch() }}</span>
            </p>
            <div class="dc-gsd-grid">
              <label for="dc-git-push-remote">{{ i18n.t('git.sync.remote') }}</label>
              <select
                id="dc-git-push-remote"
                class="dc-gsd-select"
                data-testid="git-push-remote"
                [value]="remote()"
                [disabled]="busy()"
                (change)="onRemoteChange($event)"
              >
                @for (r of remotes(); track r.name) {
                  <option [value]="r.name" [selected]="r.name === remote()">{{ r.name }}</option>
                }
              </select>
              <label for="dc-git-push-branch">{{ i18n.t('git.push.targetBranch') }}</label>
              <input
                id="dc-git-push-branch"
                class="dc-gsd-input dc-gsd-mono"
                data-testid="git-push-target"
                [value]="targetBranch()"
                [disabled]="busy()"
                (change)="onTargetChange($event)"
              />
            </div>

            <p class="dc-gsd-muted">
              {{ i18n.t('git.push.outgoing', { count: p.commits.length }) }}
              @if (p.truncated) {
                {{ i18n.t('git.push.truncated') }}
              }
            </p>
            @if (p.commits.length === 0) {
              <p class="dc-gsd-empty" data-testid="git-push-up-to-date">
                {{
                  p.remoteBranchExists
                    ? i18n.t('git.push.upToDate')
                    : i18n.t('git.push.newBranch', { branch: targetBranch() })
                }}
              </p>
            } @else {
              <ul class="dc-gsd-list" [attr.aria-label]="i18n.t('git.push.commitsAria')">
                @for (c of p.commits; track c.hash) {
                  <li class="dc-gsd-row" data-testid="git-push-commit">
                    <span class="dc-gsd-hash">{{ c.shortHash }}</span>
                    <span class="dc-gsd-subject" [title]="c.subject">{{ c.subject }}</span>
                    <span class="dc-gsd-meta">{{ c.author }}</span>
                  </li>
                }
              </ul>
            }

            <div class="dc-gsd-options">
              <label class="dc-gsd-option">
                <input
                  type="checkbox"
                  data-testid="git-push-set-upstream"
                  [checked]="setUpstream()"
                  [disabled]="busy()"
                  (change)="setUpstream.set(checkedOf($event))"
                />
                <span>{{ i18n.t('git.push.setUpstream') }}</span>
              </label>
              <label class="dc-gsd-option">
                <input
                  type="checkbox"
                  data-testid="git-push-force"
                  [checked]="forceWithLease()"
                  [disabled]="busy()"
                  (change)="forceWithLease.set(checkedOf($event))"
                />
                <span>{{ i18n.t('git.push.force') }}</span>
                @if (forceWithLease()) {
                  <span class="dc-gsd-badge" data-testid="git-push-force-warning">
                    {{ i18n.t('git.push.forceWarning') }}
                  </span>
                }
              </label>
            </div>
          }
        }

        @if (pushError(); as message) {
          <div class="dc-gsd-error" data-testid="git-push-error" role="alert">
            <span class="dc-gsd-error-text">{{ message }}</span>
            @if (rejected()) {
              <span>{{ i18n.t('git.push.rejectedHint') }}</span>
            }
          </div>
        }
      </div>

      <div dcModalFooter class="dc-gsd-footer">
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-push-cancel"
          [attr.data-autofocus]="canPush() ? null : 'true'"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn"
          [class.dc-gsd-btn-primary]="!forceWithLease()"
          [class.dc-gsd-btn-danger]="forceWithLease()"
          data-testid="git-push-confirm"
          [attr.data-autofocus]="canPush() ? 'true' : null"
          [disabled]="!canPush()"
          (click)="push()"
        >
          {{ busy() ? i18n.t('git.push.running') : i18n.t('git.push.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitPushDialogComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);
  readonly resolveConflictsRequested = output<void>();
  /** A merge or rebase Git stopped in: no push until it is finished or aborted. */
  readonly operation = signal<GitOperationKind | null>(null);

  readonly pushed = output<GitSyncCompletedEvent>();
  readonly manageRemotesRequested = output<void>();
  readonly closed = output<void>();

  readonly loading = signal(false);
  readonly loadError = signal<string | null>(null);
  readonly remotes = signal<readonly RemoteInfo[]>([]);
  readonly preview = signal<GitPushPreview | null>(null);
  readonly remote = signal('');
  readonly targetBranch = signal('');
  readonly setUpstream = signal(false);
  readonly forceWithLease = signal(false);
  readonly busy = signal(false);
  readonly pushError = signal<string | null>(null);
  readonly rejected = computed(() => REJECTED_PUSH.test(this.pushError() ?? ''));

  readonly canPush = computed(() => {
    const p = this.preview();
    if (
      !p ||
      this.busy() ||
      this.operation() ||
      !p.hasCommits ||
      !p.branch ||
      !this.remote() ||
      !this.targetBranch().trim()
    ) {
      return false;
    }
    return p.commits.length > 0 || !p.remoteBranchExists || this.forceWithLease();
  });

  private loadSeq = 0;

  constructor() {
    effect(() => {
      if (this.open()) {
        // Untracked: the signals `load` reads must not re-run it (that would reset the
        // user's choices whenever the preview changes).
        untracked(() => void this.load());
      }
    });
  }

  checkedOf(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  onRemoteChange(event: Event): void {
    this.remote.set((event.target as HTMLSelectElement).value);
    void this.load(this.remote(), this.targetBranch());
  }

  onTargetChange(event: Event): void {
    this.targetBranch.set((event.target as HTMLInputElement).value.trim());
    void this.load(this.remote(), this.targetBranch());
  }

  /** Loads remotes and the preview; an explicit remote or branch keeps the user's choice. */
  async load(remote?: string, branch?: string): Promise<void> {
    const seq = ++this.loadSeq;
    const repoPath = this.repoPath();
    this.loading.set(this.preview() === null);
    this.loadError.set(null);
    this.pushError.set(null);
    try {
      const [remotes, preview, operation] = await Promise.all([
        this.backend.listRemotes(repoPath),
        this.backend.pushPreview(repoPath, {
          remote: remote || undefined,
          branch: branch || undefined,
        }),
        operationInProgress(this.backend, repoPath),
      ]);
      if (seq !== this.loadSeq) {
        return;
      }
      this.operation.set(operation);
      this.remotes.set(remotes);
      this.preview.set(preview);
      this.remote.set(preview.remote ?? '');
      this.targetBranch.set(preview.remoteBranch ?? '');
      // A branch without upstream gets one with this push (WebStorm does the same).
      this.setUpstream.set(!preview.hasUpstream);
    } catch (err: unknown) {
      if (seq === this.loadSeq) {
        this.loadError.set(errorText(err));
      }
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  async push(): Promise<void> {
    const p = this.preview();
    if (!p?.branch || !this.canPush()) {
      return;
    }
    const target = this.targetBranch().trim();
    this.busy.set(true);
    this.pushError.set(null);
    try {
      const result = await this.backend.push(this.repoPath(), {
        remote: this.remote(),
        // Full refspec: unambiguous even when a tag has the branch's name.
        branch: `refs/heads/${p.branch}:refs/heads/${target}`,
        setUpstream: this.setUpstream(),
        forceWithLease: this.forceWithLease(),
      });
      this.pushed.emit({
        kind: 'push',
        output: result,
        target: `${p.branch} -> ${this.remote()}/${target}`,
      });
    } catch (err: unknown) {
      this.pushError.set(errorText(err));
    } finally {
      this.busy.set(false);
    }
  }
}
