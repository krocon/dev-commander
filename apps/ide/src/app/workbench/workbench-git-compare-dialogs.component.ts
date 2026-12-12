import { Component, inject } from '@angular/core';
import {
  GitBranchTagPickerDialogComponent,
  GitDirectoryDiffDialogComponent,
  GitRevisionPickerDialogComponent,
  gitRefArgument,
  gitRefDisplayName,
} from '@dev-commander/git-browser';
import type { BranchRef, CommitGraphRow } from '@dev-commander/git-browser/backend';
import { sameFsPath } from '@dev-commander/ide-workbench/tokens';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { resolvePath } from './services/workbench-helpers';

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
            [unsavedCheck]="hasUnsavedEdits"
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
      refName: gitRefArgument(ref),
      refLabel: gitRefDisplayName(ref),
    });
  }

  /**
   * Does the editor hold unsaved edits of a file of the repository the directory diff is open
   * for? The preview of the dialog shows the file on disk.
   */
  readonly hasUnsavedEdits = async (relPath: string): Promise<boolean> => {
    const repoPath = this.wb.gitActions.compareRequest()?.repoPath;
    if (!repoPath) {
      return false;
    }
    const localPath = resolvePath(repoPath, relPath);
    const buffers = (await this.wb.editorRef()?.getOpenBuffersSnapshot()) ?? [];
    return buffers.some(
      (buffer) => buffer.dirty && !!buffer.path && sameFsPath(buffer.path, localPath),
    );
  };

  close(): void {
    this.wb.gitActions.compareRequest.set(null);
  }
}
