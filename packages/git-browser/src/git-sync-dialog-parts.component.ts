import { Component, computed, inject, input, output, signal } from '@angular/core';
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import { GIT_BACKEND_API, GitOperationKind } from './git-backend.api';
import { GitWorkingCopyHost, errorText, runWithoutSaving } from './git-sync-dialogs.models';

/** Catalog keys per stopped operation (literal for the i18n check). */
const OPERATION_KEYS: Readonly<Record<GitOperationKind, string>> = {
  merge: 'git.operation.merge',
  rebase: 'git.operation.rebase',
  cherryPick: 'git.operation.cherryPick',
  revert: 'git.operation.revert',
  bisect: 'git.operation.bisect',
};

/** Notice of the Pull, Rebase, Stash and Unstash dialogs: these unsaved files are saved first. */
@Component({
  selector: 'dc-git-unsaved-note',
  imports: [DcIconComponent],
  styleUrl: './git-sync-dialogs.css',
  host: { style: 'display: contents' },
  template: `
    @if (files().length > 0) {
      <div class="dc-gsd-note" data-testid="git-sync-unsaved" role="note">
        <dc-icon name="save" [size]="14" tone="accent" />
        <div>
          <span>{{ i18n.t('git.sync.unsavedNote', { count: files().length }) }}</span>
          <ul>
            @for (file of files(); track file) {
              <li class="dc-gsd-mono">{{ file }}</li>
            }
          </ul>
        </div>
      </div>
    }
  `,
})
export class GitUnsavedNoteComponent {
  readonly i18n = inject(I18nService);
  readonly files = input<readonly string[]>([]);
}

/**
 * Conflict state shared by Pull, Rebase and Unstash: Git's message, the way to the conflict
 * resolution and (while a rebase is paused) the way back.
 */
@Component({
  selector: 'dc-git-conflict-note',
  imports: [DcIconComponent],
  styleUrl: './git-sync-dialogs.css',
  host: { style: 'display: contents' },
  template: `
    <div class="dc-gsd-conflict" data-testid="git-sync-conflict" role="alert">
      <span class="dc-gsd-head">
        <dc-icon name="warning" [size]="14" tone="danger" />
        {{ message() }}
      </span>
      @if (detail()) {
        <span class="dc-gsd-error-text">{{ detail() }}</span>
      }
      <div class="dc-gsd-actions">
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-primary"
          data-testid="git-sync-resolve"
          (click)="resolve.emit()"
        >
          {{ i18n.t('git.sync.resolveConflicts') }}
        </button>
        @if (canAbort()) {
          <button
            type="button"
            class="dc-gsd-btn"
            data-testid="git-sync-abort"
            [disabled]="busy()"
            (click)="abort.emit()"
          >
            {{ i18n.t('git.rebase.abort') }}
          </button>
        }
      </div>
    </div>
  `,
})
export class GitConflictNoteComponent {
  readonly i18n = inject(I18nService);
  readonly message = input.required<string>();
  readonly detail = input('');
  readonly canAbort = input(false);
  readonly busy = input(false);
  readonly resolve = output<void>();
  readonly abort = output<void>();
}

/**
 * A merge, rebase, cherry-pick, revert or bisect that Git stopped in, also without conflict
 * entries (failed commit signature, foreign index.lock): said plainly, with `Abort` and the way
 * to the conflict resolution. Writing actions stay disabled while it is shown (Checklist E24).
 */
@Component({
  selector: 'dc-git-operation-note',
  imports: [DcIconComponent],
  styleUrl: './git-sync-dialogs.css',
  host: { style: 'display: contents' },
  template: `
    <div class="dc-gsd-conflict" data-testid="git-operation-note" role="alert">
      <span class="dc-gsd-head">
        <dc-icon name="warning" [size]="14" tone="danger" />
        {{ message() }}
      </span>
      @if (detail()) {
        <span class="dc-gsd-error-text">{{ detail() }}</span>
      }
      @if (error(); as text) {
        <span class="dc-gsd-error-text" data-testid="git-operation-error">{{ text }}</span>
      }
      @if (confirming()) {
        <div class="dc-gsd-note" data-testid="git-operation-confirm" role="alertdialog">
          <span>{{ i18n.t('git.operation.abortConfirm') }}</span>
          <div class="dc-gsd-actions">
            <button
              type="button"
              class="dc-gsd-btn dc-gsd-btn-danger"
              data-testid="git-operation-abort-yes"
              [disabled]="busy()"
              (click)="abort()"
            >
              {{ i18n.t('git.operation.abort') }}
            </button>
            <button
              type="button"
              class="dc-gsd-btn"
              data-testid="git-operation-abort-no"
              [disabled]="busy()"
              (click)="confirming.set(false)"
            >
              {{ i18n.t('common.cancel') }}
            </button>
          </div>
        </div>
      }
      <div class="dc-gsd-actions">
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-danger"
          data-testid="git-operation-abort"
          [disabled]="busy() || confirming()"
          (click)="confirming.set(true)"
        >
          {{ i18n.t('git.operation.abort') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-operation-resolve"
          (click)="resolve.emit()"
        >
          {{ i18n.t('git.sync.resolveConflicts') }}
        </button>
      </div>
    </div>
  `,
})
export class GitOperationNoteComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);
  readonly kind = input.required<GitOperationKind>();
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);
  /** Git's output of the step that stopped, if the dialog has it. */
  readonly detail = input('');
  readonly resolve = output<void>();
  /** The operation was aborted; the dialog reloads. */
  readonly aborted = output<void>();

  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  /** `Abort` asks first: it discards what happened since Git stopped. */
  readonly confirming = signal(false);
  readonly message = computed(() => this.i18n.t(OPERATION_KEYS[this.kind()]));

  /**
   * Aborts after the confirmation. Unsaved editor buffers are NOT saved first: `--abort` resets
   * the working tree and would throw a just saved change away. They stay unsaved; the reload
   * afterwards asks before it touches a buffer with unsaved edits (File Changed on Disk).
   */
  async abort(): Promise<void> {
    const repoPath = this.repoPath();
    this.busy.set(true);
    this.error.set(null);
    try {
      await runWithoutSaving(this.workingCopy(), repoPath, () =>
        this.backend.abortOperation(repoPath),
      );
      this.confirming.set(false);
      this.aborted.emit();
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.busy.set(false);
    }
  }
}

/**
 * Shown instead of Merge, Reset HEAD or Update Project while Git is stopped in another
 * operation: what is running, `Abort`, and the way to the conflict resolution.
 */
@Component({
  selector: 'dc-git-operation-dialog',
  imports: [GitOperationNoteComponent, ModalDialogComponent],
  styleUrl: './git-sync-dialogs.css',
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.operation.title')"
      width="520px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-operation-dialog">
        <dc-git-operation-note
          [kind]="kind()"
          [repoPath]="repoPath()"
          [workingCopy]="workingCopy()"
          (resolve)="resolveConflictsRequested.emit()"
          (aborted)="aborted.emit()"
        />
      </div>
      <div dcModalFooter class="dc-gsd-footer">
        <button
          type="button"
          class="dc-gsd-btn"
          data-autofocus="true"
          data-testid="git-operation-close"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.close') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitOperationDialogComponent {
  readonly i18n = inject(I18nService);
  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly kind = input.required<GitOperationKind>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);
  readonly closed = output<void>();
  readonly aborted = output<void>();
  readonly resolveConflictsRequested = output<void>();
}
