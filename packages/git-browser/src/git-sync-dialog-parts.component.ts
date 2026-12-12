import { Component, inject, input, output } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';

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
