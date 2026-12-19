import { Component, inject } from '@angular/core';
import { CloneCompletion, CloneRepositoryDialogComponent } from '@dev-commander/git-browser';
import { IdeWorkbenchController } from './ide-workbench.controller';

/**
 * Hosts `Clone Repository` (Prompt 034); loaded on demand by the modals host. After a clone
 * without an open project the repository opens right away; with a project the user picks Open
 * (replaces it, unsaved-changes guard included), Attach to Workspace or Close. Opening goes
 * through the normal project path, so the cloned folder is not trusted silently.
 */
@Component({
  selector: 'dc-workbench-clone-dialog',
  imports: [CloneRepositoryDialogComponent],
  host: { style: 'display: contents' },
  template: `
    @if (wb.cloneService.request(); as request) {
      <dc-clone-repository-dialog
        [open]="true"
        [hasOpenProject]="request.hasProject"
        [defaultCloneProtocol]="wb.settingsStore.committed().versionControl.defaultCloneProtocol"
        [restrictedMode]="
          request.hasProject &&
          (wb.securityService.restrictedMode() || wb.remoteStatusBarLabel() !== 'Local')
        "
        (cloned)="onCloned($event)"
        (closed)="wb.cloneService.close()"
        (openExternalUrl)="wb.openExternalUrl($event)"
      />
    }
  `,
})
export class WorkbenchCloneDialogComponent {
  readonly wb = inject(IdeWorkbenchController);

  async onCloned(event: CloneCompletion): Promise<void> {
    this.wb.cloneService.close();
    if (event.action === 'close') {
      this.wb.toastService.show(this.wb.i18n.t('clone.toast.cloned', { path: event.path }), {
        severity: 'success',
      });
      return;
    }
    await this.wb.project.loadProjectAtPath(event.path, event.action === 'attach');
  }
}
