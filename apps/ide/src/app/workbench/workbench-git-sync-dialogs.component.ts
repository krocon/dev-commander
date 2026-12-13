import { Component, inject } from '@angular/core';
import {
  GitOperationDialogComponent,
  GitPullDialogComponent,
  GitPushDialogComponent,
  GitRebaseDialogComponent,
  GitStashDialogComponent,
  GitUnstashDialogComponent,
} from '@dev-commander/git-browser';
import { I18nService } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkbenchGitWorkingCopy } from './services/workbench-git-working-copy';

/**
 * Hosts the dialogs behind `Git > Push...`, `Pull...`, `Rebase...`, `Stash Changes...` and
 * `Unstash Changes...`. Loaded on demand by the modals host, so none of the dialogs is part of
 * the start bundle. The working-copy host saves unsaved editor changes before Git rewrites
 * files and reloads open editors afterwards.
 */
@Component({
  selector: 'dc-workbench-git-sync-dialogs',
  imports: [
    GitOperationDialogComponent,
    GitPullDialogComponent,
    GitPushDialogComponent,
    GitRebaseDialogComponent,
    GitStashDialogComponent,
    GitUnstashDialogComponent,
  ],
  host: { style: 'display: contents' },
  template: `
    @if (wb.gitActions.syncRequest(); as request) {
      @switch (request.kind) {
        @case ('push') {
          <dc-git-push-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [workingCopy]="workingCopy"
            (pushed)="wb.gitActions.onSyncCompleted($event)"
            (resolveConflictsRequested)="resolveConflicts()"
            (manageRemotesRequested)="runAction('git.manageRemotes')"
            (closed)="close()"
          />
        }
        @case ('pull') {
          <dc-git-pull-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [workingCopy]="workingCopy"
            (pulled)="wb.gitActions.onSyncCompleted($event)"
            (resolveConflictsRequested)="resolveConflicts()"
            (manageRemotesRequested)="runAction('git.manageRemotes')"
            (closed)="close()"
          />
        }
        @case ('rebase') {
          <dc-git-rebase-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [workingCopy]="workingCopy"
            (rebased)="wb.gitActions.onSyncCompleted($event)"
            (interactiveRequested)="openInteractiveRebase()"
            (resolveConflictsRequested)="resolveConflicts()"
            (closed)="close()"
          />
        }
        @case ('stash') {
          <dc-git-stash-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [workingCopy]="workingCopy"
            (stashed)="wb.gitActions.onSyncCompleted($event)"
            (resolveConflictsRequested)="resolveConflicts()"
            (closed)="close()"
          />
        }
        @case ('operation') {
          <dc-git-operation-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [kind]="request.operation ?? 'merge'"
            [workingCopy]="workingCopy"
            (aborted)="close()"
            (resolveConflictsRequested)="resolveConflicts()"
            (closed)="close()"
          />
        }
        @case ('unstash') {
          <dc-git-unstash-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [workingCopy]="workingCopy"
            (unstashed)="wb.gitActions.onSyncCompleted($event)"
            (resolveConflictsRequested)="resolveConflicts()"
            (closed)="close()"
          />
        }
      }
    }
  `,
})
export class WorkbenchGitSyncDialogsComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly workingCopy = new WorkbenchGitWorkingCopy(this.wb, inject(I18nService));

  close(): void {
    this.wb.gitActions.syncRequest.set(null);
  }

  runAction(id: string): void {
    this.close();
    void this.wb.actionCatalog.execute(id);
  }

  /** Conflicted files are listed (with their 3-way merge) in the commit view. */
  resolveConflicts(): void {
    this.close();
    this.wb.git.openGitSection('commit');
  }

  openInteractiveRebase(): void {
    this.close();
    this.wb.git.openGitSection('rebase');
  }
}
