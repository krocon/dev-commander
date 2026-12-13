import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import { GIT_BACKEND_API, GitOperationKind, StashEntry } from './git-backend.api';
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

/**
 * `Git > Stash Changes...`: message, `Include untracked (-u)` and `Keep index (--keep-index)`.
 * Unsaved editor changes are saved first, so they are part of the stash.
 */
@Component({
  selector: 'dc-git-stash-dialog',
  imports: [
    DcIconComponent,
    GitOperationNoteComponent,
    GitUnsavedNoteComponent,
    ModalDialogComponent,
  ],
  styleUrl: './git-sync-dialogs.css',
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.stash.title')"
      width="520px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-stash-dialog">
        @if (operation(); as op) {
          <dc-git-operation-note
            [kind]="op"
            [repoPath]="repoPath()"
            [workingCopy]="workingCopy()"
            (resolve)="resolveConflictsRequested.emit()"
            (aborted)="operation.set(null)"
          />
        }
        <label class="dc-gsd-grid">
          <span>{{ i18n.t('git.stash.message') }}</span>
          <input
            class="dc-gsd-input"
            data-testid="git-stash-message"
            data-autofocus="true"
            [placeholder]="i18n.t('git.stash.messagePlaceholder')"
            [value]="message()"
            [disabled]="busy()"
            (input)="message.set(valueOf($event))"
            (keydown.enter)="stash()"
          />
        </label>
        <div class="dc-gsd-options">
          <label class="dc-gsd-option">
            <input
              type="checkbox"
              data-testid="git-stash-untracked"
              [checked]="includeUntracked()"
              [disabled]="busy()"
              (change)="includeUntracked.set(checkedOf($event))"
            />
            <span>{{ i18n.t('git.stash.includeUntracked') }}</span>
          </label>
          <label class="dc-gsd-option">
            <input
              type="checkbox"
              data-testid="git-stash-keep-index"
              [checked]="keepIndex()"
              [disabled]="busy()"
              (change)="keepIndex.set(checkedOf($event))"
            />
            <span>{{ i18n.t('git.stash.keepIndex') }}</span>
          </label>
        </div>
        <dc-git-unsaved-note [files]="unsaved()" />
        @if (error(); as message) {
          <div class="dc-gsd-error" data-testid="git-stash-error" role="alert">
            <dc-icon name="error" [size]="14" tone="danger" />
            <span class="dc-gsd-error-text">{{ message }}</span>
          </div>
        }
      </div>
      <div dcModalFooter class="dc-gsd-footer">
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-stash-cancel"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-primary"
          data-testid="git-stash-confirm"
          [disabled]="busy() || !!operation()"
          (click)="stash()"
        >
          {{ busy() ? i18n.t('git.stash.running') : i18n.t('git.stash.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitStashDialogComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);

  readonly stashed = output<GitSyncCompletedEvent>();
  readonly resolveConflictsRequested = output<void>();
  readonly operation = signal<GitOperationKind | null>(null);
  readonly closed = output<void>();

  readonly message = signal('');
  readonly includeUntracked = signal(false);
  readonly keepIndex = signal(false);
  readonly unsaved = signal<readonly string[]>([]);
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);

  constructor() {
    effect(() => {
      if (this.open()) {
        untracked(() => {
          void operationInProgress(this.backend, this.repoPath()).then((op) =>
            this.operation.set(op),
          );
          const host = this.workingCopy();
          void (host?.unsavedFiles(this.repoPath()) ?? Promise.resolve([])).then(
            (files) => this.unsaved.set(files),
            () => this.unsaved.set([]),
          );
        });
      }
    });
  }

  valueOf(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  checkedOf(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  async stash(): Promise<void> {
    if (this.busy() || this.operation()) {
      return;
    }
    const repoPath = this.repoPath();
    const message = this.message().trim();
    this.busy.set(true);
    this.error.set(null);
    try {
      await runOnWorkingCopy(this.workingCopy(), repoPath, () =>
        this.backend.stashPush(
          repoPath,
          message || undefined,
          this.includeUntracked(),
          this.keepIndex(),
        ),
      );
      this.stashed.emit({ kind: 'stash', output: '', target: message || 'stash@{0}' });
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.busy.set(false);
    }
  }
}

/**
 * `Git > Unstash Changes...`: every stash entry with its patch as preview and the actions
 * `Apply`, `Pop` and `Drop` (Drop asks first). A conflicting apply/pop keeps the stash entry and
 * says so, with the way to the conflict resolution.
 */
@Component({
  selector: 'dc-git-unstash-dialog',
  imports: [
    GitConflictNoteComponent,
    GitOperationNoteComponent,
    GitUnsavedNoteComponent,
    ModalDialogComponent,
  ],
  styleUrl: './git-sync-dialogs.css',
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.unstash.title')"
      width="720px"
      (closed)="closed.emit()"
    >
      <div class="dc-gsd-body" data-testid="git-unstash-dialog">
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
        } @else if (entries().length === 0) {
          <p class="dc-gsd-empty" data-testid="git-unstash-empty">
            {{ i18n.t('git.unstash.empty') }}
          </p>
        } @else {
          <ul class="dc-gsd-list" role="listbox" [attr.aria-label]="i18n.t('git.unstash.listAria')">
            @for (entry of entries(); track entry.reference) {
              <li role="none">
                <button
                  type="button"
                  role="option"
                  class="dc-gsd-row dc-gsd-row-button"
                  data-testid="git-unstash-entry"
                  [attr.data-index]="entry.index"
                  [attr.aria-selected]="entry.index === selected()?.index"
                  [attr.data-autofocus]="entry.index === selected()?.index ? 'true' : null"
                  [disabled]="busy()"
                  (click)="select(entry)"
                >
                  <span class="dc-gsd-hash">{{ entry.reference }}</span>
                  <span class="dc-gsd-subject" [title]="entry.message">{{ entry.message }}</span>
                  <span class="dc-gsd-meta">{{ entry.branch }}</span>
                </button>
              </li>
            }
          </ul>
          @if (patchLoading()) {
            <p class="dc-gsd-muted" role="status">{{ i18n.t('git.unstash.loadingPatch') }}</p>
          } @else if (patchError(); as message) {
            <div class="dc-gsd-error" role="alert">
              <span class="dc-gsd-error-text">{{ message }}</span>
            </div>
          } @else {
            <pre
              class="dc-gsd-patch"
              data-testid="git-unstash-patch"
              tabindex="0"
              [attr.aria-label]="i18n.t('git.unstash.patchAria')"
              >{{ patch() }}</pre>
          }
          <dc-git-unsaved-note [files]="unsaved()" />
          @if (confirmDrop()) {
            <div class="dc-gsd-error" data-testid="git-unstash-drop-confirm" role="alertdialog">
              <span>{{
                i18n.t('git.unstash.dropConfirm', { ref: selected()?.reference ?? '' })
              }}</span>
              <div class="dc-gsd-actions">
                <button
                  type="button"
                  class="dc-gsd-btn dc-gsd-btn-danger"
                  data-testid="git-unstash-drop-yes"
                  [disabled]="busy()"
                  (click)="drop()"
                >
                  {{ i18n.t('git.unstash.drop') }}
                </button>
                <button
                  type="button"
                  class="dc-gsd-btn"
                  data-testid="git-unstash-drop-no"
                  (click)="confirmDrop.set(false)"
                >
                  {{ i18n.t('common.cancel') }}
                </button>
              </div>
            </div>
          }
        }
        @if (conflict()) {
          <dc-git-conflict-note
            [message]="i18n.t('git.unstash.conflicts')"
            [detail]="error() ?? ''"
            (resolve)="resolveConflictsRequested.emit()"
          />
        } @else if (error(); as message) {
          <div class="dc-gsd-error" data-testid="git-unstash-error" role="alert">
            <span class="dc-gsd-error-text">{{ message }}</span>
          </div>
        }
      </div>
      <div dcModalFooter class="dc-gsd-footer">
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-unstash-cancel"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.close') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-unstash-drop"
          [disabled]="!canAct()"
          (click)="confirmDrop.set(true)"
        >
          {{ i18n.t('git.unstash.drop') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn"
          data-testid="git-unstash-apply"
          [disabled]="!canAct()"
          (click)="unstash('apply')"
        >
          {{ i18n.t('git.unstash.apply') }}
        </button>
        <button
          type="button"
          class="dc-gsd-btn dc-gsd-btn-primary"
          data-testid="git-unstash-pop"
          [disabled]="!canAct()"
          (click)="unstash('pop')"
        >
          {{ i18n.t('git.unstash.pop') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitUnstashDialogComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly workingCopy = input<GitWorkingCopyHost | null>(null);

  /** Apply, Pop or Drop finished; Apply and Pop close the dialog, Drop keeps it open. */
  readonly unstashed = output<GitSyncCompletedEvent>();
  readonly resolveConflictsRequested = output<void>();
  readonly closed = output<void>();

  readonly loading = signal(false);
  readonly entries = signal<readonly StashEntry[]>([]);
  readonly selected = signal<StashEntry | null>(null);
  readonly patch = signal('');
  readonly patchLoading = signal(false);
  readonly patchError = signal<string | null>(null);
  readonly unsaved = signal<readonly string[]>([]);
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  readonly conflict = signal(false);
  readonly confirmDrop = signal(false);
  readonly operation = signal<GitOperationKind | null>(null);
  readonly canAct = computed(
    () => !this.busy() && !!this.selected() && !this.confirmDrop() && !this.operation(),
  );

  private patchSeq = 0;
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    effect(() => {
      if (this.open()) {
        // Untracked: the signals `load` reads must not re-run it (that would reset the
        // user's choices whenever the preview changes).
        untracked(() => void this.load());
      }
    });
  }

  async load(keepIndex?: number): Promise<void> {
    const repoPath = this.repoPath();
    this.loading.set(this.entries().length === 0);
    try {
      const [entries, unsaved, operation] = await Promise.all([
        this.backend.stashList(repoPath),
        this.workingCopy()?.unsavedFiles(repoPath) ?? Promise.resolve([]),
        operationInProgress(this.backend, repoPath),
      ]);
      this.operation.set(operation);
      this.entries.set(entries);
      this.unsaved.set(unsaved);
      const next = entries.find((e) => e.index === keepIndex) ?? entries[0] ?? null;
      const first = this.loading();
      await this.select(next);
      if (first) {
        this.focusSelectedEntry();
      }
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.loading.set(false);
    }
  }

  /**
   * The list arrives after the dialog opened, so its autofocus found nothing yet: the selected
   * entry gets the focus, unless the user already moved it into the dialog.
   */
  private focusSelectedEntry(): void {
    setTimeout(() => {
      const root = this.host.nativeElement;
      const active = root.ownerDocument.activeElement;
      if (active && root.querySelector('.dc-gsd-body')?.contains(active)) {
        return;
      }
      root
        .querySelector<HTMLElement>('[data-testid="git-unstash-entry"][aria-selected="true"]')
        ?.focus();
    });
  }

  async select(entry: StashEntry | null): Promise<void> {
    const seq = ++this.patchSeq;
    this.selected.set(entry);
    this.confirmDrop.set(false);
    this.patch.set('');
    this.patchError.set(null);
    if (!entry) {
      return;
    }
    this.patchLoading.set(true);
    try {
      const patch = await this.backend.stashShowPatch(this.repoPath(), entry.index);
      if (seq === this.patchSeq) {
        this.patch.set(patch);
      }
    } catch (err: unknown) {
      if (seq === this.patchSeq) {
        this.patchError.set(errorText(err));
      }
    } finally {
      if (seq === this.patchSeq) {
        this.patchLoading.set(false);
      }
    }
  }

  async unstash(kind: 'apply' | 'pop'): Promise<void> {
    const entry = this.selected();
    const run =
      kind === 'pop'
        ? this.backend.stashPop.bind(this.backend)
        : this.backend.stashApply?.bind(this.backend);
    if (!entry || !this.canAct()) {
      return;
    }
    if (!run) {
      this.error.set(this.i18n.t('git.sync.unsupported'));
      return;
    }
    const repoPath = this.repoPath();
    this.busy.set(true);
    this.error.set(null);
    this.conflict.set(false);
    try {
      await runOnWorkingCopy(this.workingCopy(), repoPath, () => run(repoPath, entry.index));
      this.unstashed.emit({ kind, output: '', target: entry.reference });
    } catch (err: unknown) {
      this.error.set(errorText(err));
      this.conflict.set(await hasConflicts(this.backend, repoPath));
      await this.load(entry.index);
    } finally {
      this.busy.set(false);
    }
  }

  async drop(): Promise<void> {
    const entry = this.selected();
    const dropFn = this.backend.stashDrop?.bind(this.backend);
    if (!entry || this.busy()) {
      return;
    }
    if (!dropFn) {
      this.error.set(this.i18n.t('git.sync.unsupported'));
      return;
    }
    this.busy.set(true);
    this.error.set(null);
    try {
      await dropFn(this.repoPath(), entry.index);
      this.confirmDrop.set(false);
      this.unstashed.emit({ kind: 'drop', output: '', target: entry.reference });
      await this.load();
    } catch (err: unknown) {
      this.error.set(errorText(err));
    } finally {
      this.busy.set(false);
    }
  }
}
