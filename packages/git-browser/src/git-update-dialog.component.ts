import {
  Component,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import {
  GIT_BACKEND_API,
  GitOperationKind,
  GitPushPreview,
  WorkingTreeFile,
} from './git-backend.api';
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

export type GitUpdateMethod = 'merge' | 'rebase';

/** Reported when the user confirms an update; a reset never changes the preference. */
export interface GitUpdatePreference {
  readonly method: GitUpdateMethod;
  /** `false`: "Don't show again" was ticked. */
  readonly showDialog: boolean;
}

/** What a reset to the remote branch does, read after the fetch. */
interface ResetPreview {
  /** Full hash the branch must still point to when the reset runs. */
  readonly expectedHead: string;
  readonly outgoing: GitPushPreview;
  readonly files: readonly WorkingTreeFile[];
}

/** Longer lists only repeat what the count already says. */
const MAX_LISTED = 200;

/**
 * `Git > Update Project...` (Design 043): merge or rebase the upstream branch, or make the
 * branch equal to it. The reset shows after a fetch what leaves the branch and asks a second
 * time; uncommitted changes go to the stash first.
 */
@Component({
  selector: 'dc-git-update-dialog',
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
      [title]="resetting() ? i18n.t('git.update.resetTitle') : i18n.t('git.update.title')"
      width="600px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-update-dialog">
        @if (loading()) {
          <p class="dc-gsd-muted" role="status">{{ i18n.t('git.sync.loading') }}</p>
        } @else if (resetting()) {
          @if (resetPreview(); as preview) {
            <p data-testid="git-update-reset-intro">
              {{ i18n.t('git.update.resetIntro', { branch: branch(), upstream: upstream() }) }}
            </p>
            @if (preview.outgoing.commits.length > 0) {
              <p>
                {{ i18n.t('git.update.resetCommits', { count: preview.outgoing.commits.length }) }}
                @if (preview.outgoing.truncated) {
                  {{ i18n.t('git.push.truncated') }}
                }
              </p>
              <ul class="dc-gsd-list" [attr.aria-label]="i18n.t('git.update.commitsAria')">
                @for (c of preview.outgoing.commits; track c.hash) {
                  <li class="dc-gsd-row" data-testid="git-update-reset-commit">
                    <span class="dc-gsd-hash">{{ c.shortHash }}</span>
                    <span class="dc-gsd-subject" [title]="c.subject">{{ c.subject }}</span>
                    <span class="dc-gsd-meta">{{ c.author }}</span>
                  </li>
                }
              </ul>
            }
            @if (preview.files.length > 0) {
              <p>{{ i18n.t('git.update.resetFiles', { count: preview.files.length }) }}</p>
              <ul class="dc-gsd-list" [attr.aria-label]="i18n.t('git.update.filesAria')">
                @for (file of listedFiles(); track file.path) {
                  <li class="dc-gsd-row dc-gsd-mono" data-testid="git-update-reset-file">
                    {{ file.path }}
                  </li>
                }
                @if (preview.files.length > listedFiles().length) {
                  <li class="dc-gsd-row" aria-hidden="true">...</li>
                }
              </ul>
            }
            @if (
              preview.outgoing.commits.length === 0 &&
              preview.files.length === 0 &&
              unsaved().length === 0
            ) {
              <p class="dc-gsd-muted" data-testid="git-update-reset-nothing">
                {{ i18n.t('git.update.resetNothing') }}
              </p>
            }
            <dc-git-unsaved-note [files]="unsaved()" />
          } @else if (busy()) {
            <p class="dc-gsd-muted" role="status">{{ i18n.t('git.update.preparing') }}</p>
          }
        } @else if (hasUpstream()) {
          <p class="dc-gsd-head" data-testid="git-update-route">
            <dc-icon name="git-branch" [size]="14" tone="accent" />
            <span class="dc-gsd-mono">{{ upstream() }}</span>
            <dc-icon name="arrow-right" [size]="12" tone="muted" />
            <span class="dc-gsd-mono">{{ branch() }}</span>
          </p>
          <div
            class="dc-gsd-stack"
            role="radiogroup"
            [attr.aria-label]="i18n.t('git.update.method')"
          >
            <label class="dc-gsd-radio">
              <input
                type="radio"
                name="dc-git-update-method"
                data-testid="git-update-merge"
                [disabled]="busy()"
                [checked]="selected() === 'merge'"
                (change)="selected.set('merge')"
                (keydown.enter)="update()"
              />
              <span>{{ i18n.t('git.update.merge') }}</span>
            </label>
            <label class="dc-gsd-radio">
              <input
                type="radio"
                name="dc-git-update-method"
                data-testid="git-update-rebase"
                [disabled]="busy()"
                [checked]="selected() === 'rebase'"
                (change)="selected.set('rebase')"
                (keydown.enter)="update()"
              />
              <span>{{ i18n.t('git.update.rebase') }}</span>
            </label>
          </div>
          <label class="dc-gsd-option">
            <input
              type="checkbox"
              data-testid="git-update-dont-show"
              [disabled]="busy()"
              [checked]="dontShowAgain()"
              (change)="dontShowAgain.set(checkedOf($event))"
              (keydown.enter)="update()"
            />
            <span>{{ i18n.t('git.update.dontShowAgain') }}</span>
          </label>
          <dc-git-unsaved-note [files]="unsaved()" />
          @if (!resetSupported()) {
            <p id="dc-git-update-reset-hint" class="dc-gsd-muted">
              {{ i18n.t('git.update.reset') }}: {{ i18n.t('git.update.resetRemoteSession') }}
            </p>
          }
        } @else if (loaded()) {
          <div class="dc-gsd-note" data-testid="git-update-no-upstream">
            <dc-icon name="info" [size]="14" tone="accent" />
            <span>{{ i18n.t('git.update.noUpstream') }}</span>
          </div>
          <div class="dc-gsd-actions">
            <button
              type="button"
              class="dc-gsd-link"
              data-testid="git-update-open-pull"
              (click)="pullRequested.emit()"
            >
              {{ i18n.t('git.menu.pull') }}
            </button>
          </div>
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
            [message]="i18n.t('git.update.conflicts')"
            [detail]="error() ?? ''"
            (resolve)="resolveConflictsRequested.emit()"
          />
        } @else if (error(); as message) {
          <div class="dc-gsd-error" data-testid="git-update-error" role="alert">
            <span class="dc-gsd-error-text">{{ message }}</span>
          </div>
        }
        @if (notice(); as message) {
          <p class="dc-gsd-note" role="status">{{ message }}</p>
        }
      </div>

      <div dcModalFooter class="dc-gsd-footer">
        @if (resetting()) {
          <button
            #backButton
            type="button"
            class="dc-gsd-btn"
            data-testid="git-update-back"
            [disabled]="busy() && !!resetPreview()"
            (click)="leaveReset()"
          >
            {{ i18n.t('common.back') }}
          </button>
          <button
            type="button"
            class="dc-gsd-btn dc-gsd-btn-danger"
            data-testid="git-update-reset-confirm"
            [disabled]="busy() || !resetPreview()"
            (click)="reset()"
          >
            {{
              busy() && resetPreview()
                ? i18n.t('git.update.resetRunning')
                : i18n.t('git.update.resetConfirm', { upstream: upstream() })
            }}
          </button>
        } @else {
          @if (hasUpstream()) {
            <button
              #resetButton
              type="button"
              class="dc-gsd-btn dc-gsd-btn-start"
              data-testid="git-update-reset"
              [disabled]="!canRun() || !resetSupported()"
              [attr.aria-describedby]="resetSupported() ? null : 'dc-git-update-reset-hint'"
              (click)="prepareReset()"
            >
              {{ i18n.t('git.update.reset') }}
            </button>
          }
          <button
            type="button"
            class="dc-gsd-btn"
            data-testid="git-update-cancel"
            (click)="closed.emit()"
          >
            {{
              conflict() || operation() || !hasUpstream()
                ? i18n.t('common.close')
                : i18n.t('common.cancel')
            }}
          </button>
          <button
            #okButton
            type="button"
            class="dc-gsd-btn dc-gsd-btn-primary"
            data-testid="git-update-confirm"
            [disabled]="!canRun()"
            (click)="update()"
          >
            {{ busy() ? i18n.t('git.update.running') : i18n.t('common.ok') }}
          </button>
        }
      </div>
    </dc-modal-dialog>
  `,
})
export class GitUpdateDialogComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);
  private readonly injector = inject(Injector);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);
  /** Preselected method: the last used one. */
  readonly method = input<GitUpdateMethod>('merge');
  /** `false` in remote workspaces: stash and reset only work on local repositories. */
  readonly resetSupported = input(true);

  readonly updated = output<GitSyncCompletedEvent>();
  readonly preferenceChanged = output<GitUpdatePreference>();
  readonly resolveConflictsRequested = output<void>();
  readonly pullRequested = output<void>();
  readonly closed = output<void>();

  readonly loading = signal(false);
  readonly loaded = signal(false);
  readonly busy = signal(false);
  readonly target = signal<GitPushPreview | null>(null);
  readonly selected = signal<GitUpdateMethod>('merge');
  readonly dontShowAgain = signal(false);
  readonly unsaved = signal<readonly string[]>([]);
  readonly error = signal<string | null>(null);
  readonly conflict = signal(false);
  readonly notice = signal<string | null>(null);
  readonly operation = signal<GitOperationKind | null>(null);
  /** The second step, "Reset to the Remote Branch", is shown. */
  readonly resetting = signal(false);
  readonly resetPreview = signal<ResetPreview | null>(null);

  readonly hasUpstream = computed(() => !!this.target()?.hasUpstream);
  readonly branch = computed(() => this.target()?.branch ?? 'HEAD');
  readonly upstream = computed(() => `${this.target()?.remote}/${this.target()?.remoteBranch}`);
  readonly listedFiles = computed(() => this.resetPreview()?.files.slice(0, MAX_LISTED) ?? []);
  readonly canRun = computed(
    () => this.hasUpstream() && !this.busy() && !this.conflict() && !this.operation(),
  );

  private readonly okButton = viewChild<ElementRef<HTMLButtonElement>>('okButton');
  private readonly backButton = viewChild<ElementRef<HTMLButtonElement>>('backButton');
  private readonly resetButton = viewChild<ElementRef<HTMLButtonElement>>('resetButton');
  /** Discards the answer of a preview the user left with `Back`. */
  private previewRun = 0;

  constructor() {
    effect(() => {
      if (this.open()) {
        // Untracked: a changed preference must not reset the open dialog.
        untracked(() => void this.load());
      }
    });
  }

  checkedOf(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  async load(): Promise<void> {
    const repoPath = this.repoPath();
    this.selected.set(this.method());
    this.dontShowAgain.set(false);
    this.resetting.set(false);
    this.resetPreview.set(null);
    this.error.set(null);
    this.conflict.set(false);
    this.loading.set(true);
    this.loaded.set(false);
    try {
      const [target, unsaved, operation] = await Promise.all([
        this.backend.pushPreview(repoPath, { limit: 0 }),
        this.workingCopy()?.unsavedFiles(repoPath) ?? Promise.resolve([]),
        operationInProgress(this.backend, repoPath),
      ]);
      this.target.set(target);
      this.unsaved.set(unsaved);
      this.operation.set(operation);
      this.loaded.set(true);
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.loading.set(false);
    }
    // `OK` is disabled until the facts are there, so it cannot take the focus on opening.
    this.focusAfterRender(() => this.okButton());
  }

  async update(): Promise<void> {
    const pull = this.backend.pull?.bind(this.backend);
    if (!this.canRun() || !pull) {
      return;
    }
    const repoPath = this.repoPath();
    const method = this.selected();
    this.preferenceChanged.emit({ method, showDialog: !this.dontShowAgain() });
    this.busy.set(true);
    this.error.set(null);
    this.notice.set(null);
    try {
      const output = await runOnWorkingCopy(this.workingCopy(), repoPath, () =>
        pull(repoPath, { rebase: method === 'rebase' }),
      );
      this.updated.emit({ kind: 'update', output, target: this.upstream() });
    } catch (err: unknown) {
      this.error.set(errorText(err));
      this.operation.set(await operationInProgress(this.backend, repoPath));
      this.conflict.set(await hasConflicts(this.backend, repoPath));
    } finally {
      this.busy.set(false);
    }
  }

  /** Fetches the upstream remote and lists what a reset would take out of the branch. */
  async prepareReset(): Promise<void> {
    if (!this.canRun() || !this.resetSupported()) {
      return;
    }
    const repoPath = this.repoPath();
    const remote = this.target()?.remote ?? undefined;
    const run = ++this.previewRun;
    this.resetting.set(true);
    this.resetPreview.set(null);
    this.error.set(null);
    this.notice.set(null);
    this.busy.set(true);
    // The focus must not land on the reset: `Enter` twice would run it unseen.
    this.focusAfterRender(() => this.backButton());
    try {
      await this.backend.fetch?.(repoPath, remote, true);
      // Status first: a commit made between the two reads then makes the reset refuse instead
      // of dropping a commit that is not listed here.
      const status = await this.backend.getStatus(repoPath);
      const outgoing = await this.backend.pushPreview(repoPath);
      const unsaved = (await this.workingCopy()?.unsavedFiles(repoPath)) ?? [];
      if (run !== this.previewRun) {
        return;
      }
      if (!outgoing.remoteBranchExists || !status.headHash) {
        this.error.set(this.i18n.t('git.update.upstreamGone'));
        return;
      }
      this.unsaved.set(unsaved);
      this.resetPreview.set({ expectedHead: status.headHash, outgoing, files: status.files });
    } catch (err: unknown) {
      if (run === this.previewRun) {
        this.error.set(errorText(err));
      }
    } finally {
      if (run === this.previewRun) {
        this.busy.set(false);
      }
    }
  }

  leaveReset(): void {
    this.previewRun++;
    this.busy.set(false);
    this.resetting.set(false);
    this.resetPreview.set(null);
    this.error.set(null);
    this.focusAfterRender(() => this.resetButton());
  }

  async reset(): Promise<void> {
    const preview = this.resetPreview();
    if (this.busy() || !preview) {
      return;
    }
    const repoPath = this.repoPath();
    this.busy.set(true);
    this.error.set(null);
    try {
      if (!this.backend.resetToUpstream) {
        throw new Error(this.i18n.t('git.sync.unsupported'));
      }
      const resetToUpstream = this.backend.resetToUpstream.bind(this.backend);
      // Unsaved editor changes are saved first and so end up in the stash as well.
      const result = await runOnWorkingCopy(this.workingCopy(), repoPath, () =>
        resetToUpstream(repoPath, preview.expectedHead),
      );
      this.updated.emit({
        kind: 'reset',
        output: result.stashed ? this.i18n.t('git.update.stashedNote') : '',
        target: result.upstream,
      });
    } catch (err: unknown) {
      this.error.set(errorText(err));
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

  private focusAfterRender(target: () => ElementRef<HTMLButtonElement> | undefined): void {
    afterNextRender(() => target()?.nativeElement.focus(), { injector: this.injector });
  }
}
