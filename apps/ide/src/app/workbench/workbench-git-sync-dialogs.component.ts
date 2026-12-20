import { Component, inject } from '@angular/core';
import {
  GitCreatePrDialogComponent,
  GitOperationDialogComponent,
  GitPullDialogComponent,
  GitPushDialogComponent,
  GitRebaseDialogComponent,
  GitStashDialogComponent,
  GitUnstashDialogComponent,
} from '@dev-commander/git-browser';
import { IdeWorkbenchController } from './ide-workbench.controller';

/**
 * Hosts the dialogs behind `Git > Push...`, `Pull...`, `Rebase...`, `Stash Changes...` and
 * `Unstash Changes...`. Loaded on demand by the modals host, so none of the dialogs is part of
 * the start bundle. The working-copy host saves unsaved editor changes before Git rewrites
 * files and reloads open editors afterwards.
 */
@Component({
  selector: 'dc-workbench-git-sync-dialogs',
  imports: [
    GitCreatePrDialogComponent,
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
        @case ('createPullRequest') {
          @if (request.prContext; as prContext) {
            @defer (when request.kind === 'createPullRequest') {
              <dc-git-create-pr-dialog
                [open]="true"
                [repoPath]="request.repoPath"
                [context]="prContext"
                (created)="wb.gitActions.onPullRequestCreated($event)"
                (openExternalUrl)="wb.openExternalUrl($event)"
                (closed)="close()"
              />
            }
          }
        }
      }
    }
  `,
})
export class WorkbenchGitSyncDialogsComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly workingCopy = this.wb.gitWorkingCopy;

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
