import { Component, inject } from '@angular/core';
import { CompareClipboardDialogComponent } from '@dev-commander/file-compare';
import { IdeWorkbenchController } from './ide-workbench.controller';

/**
 * Hosts the `Compare with Clipboard` dialog (Prompts 036 & 037); loaded on demand by the modals
 * host. Observes live buffer revision, read-only, and closed state without IPC polling.
 */
@Component({
  selector: 'dc-workbench-clipboard-compare-dialog',
  imports: [CompareClipboardDialogComponent],
  host: { style: 'display: contents' },
  template: `
    @if (wb.clipboardCompare.request(); as data) {
      <dc-compare-clipboard-dialog
        [data]="data"
        [liveRevision]="wb.clipboardCompare.liveRevision()"
        [liveReadOnly]="wb.clipboardCompare.liveReadOnly()"
        [liveReadOnlyReason]="wb.clipboardCompare.liveReadOnlyReason()"
        [bufferClosed]="wb.clipboardCompare.bufferClosed()"
        [applyHandler]="wb.clipboardCompare.applyWorkingCopy"
        [refreshHandler]="wb.clipboardCompare.refreshSnapshot"
        (closed)="wb.clipboardCompare.close()"
        (jumpToSource)="wb.clipboardCompare.jumpToSource($event)"
      />
    }
  `,
})
export class WorkbenchClipboardCompareDialogComponent {
  readonly wb = inject(IdeWorkbenchController);
}
