import { Component, inject } from '@angular/core';
import {
  GitBranchTagPickerDialogComponent,
  GitDirectoryDiffDialogComponent,
  GitRevisionPickerDialogComponent,
  gitFullRefName,
} from '@dev-commander/git-browser';
import type { BranchRef, CommitGraphRow } from '@dev-commander/git-browser/backend';
import { IdeWorkbenchController } from './ide-workbench.controller';

/**
 * Hosts the dialogs behind `Git > Compare with Revision...` and `Compare with Branch or Tag...`
 * (revision picker, branch and tag picker, directory diff). Loaded on demand by the modals host,
 * so none of the dialogs is part of the start bundle.
 */
@Component({
  selector: 'dc-workbench-git-compare-dialogs',
  imports: [
    GitBranchTagPickerDialogComponent,
    GitDirectoryDiffDialogComponent,
    GitRevisionPickerDialogComponent,
  ],
  host: { style: 'display: contents' },
  template: `
    @if (wb.gitActions.compareRequest(); as request) {
      @switch (request.kind) {
        @case ('revision') {
          <dc-git-revision-picker-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [relPath]="request.relPath"
            [isDir]="request.isDir"
            [targetLabel]="request.label"
            (revisionPicked)="onRevisionPicked($event)"
            (closed)="close()"
          />
        }
        @case ('branchTag') {
          <dc-git-branch-tag-picker-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [isDir]="request.isDir"
            [targetLabel]="request.label"
            (refPicked)="onRefPicked($event)"
            (closed)="close()"
          />
        }
        @case ('directoryDiff') {
          <dc-git-directory-diff-dialog
            [open]="true"
            [repoPath]="request.repoPath"
            [relDir]="request.relPath"
            [dirLabel]="request.label"
            [refName]="request.refName"
            [refLabel]="request.refLabel"
            (openInCompareRequested)="
              wb.gitActions.onCompareResult({ kind: 'file', pair: $event.pair })
            "
            (closed)="close()"
          />
        }
      }
    }
  `,
})
export class WorkbenchGitCompareDialogsComponent {
  readonly wb = inject(IdeWorkbenchController);

  onRevisionPicked(row: CommitGraphRow): void {
    this.wb.gitActions.onCompareResult({
      kind: 'ref',
      refName: row.commit.hash,
      refLabel: row.commit.hash.slice(0, 7),
    });
  }

  onRefPicked(ref: BranchRef): void {
    this.wb.gitActions.onCompareResult({
      kind: 'ref',
      refName: gitFullRefName(ref),
      refLabel: ref.name,
    });
  }

  close(): void {
    this.wb.gitActions.compareRequest.set(null);
  }
}
