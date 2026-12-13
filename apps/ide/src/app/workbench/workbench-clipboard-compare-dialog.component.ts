import { Component, inject } from '@angular/core';
import { CompareClipboardDialogComponent } from '@dev-commander/file-compare';
import { IdeWorkbenchController } from './ide-workbench.controller';

/**
 * Hosts the `Compare with Clipboard` dialog (Prompt 036); loaded on demand by the modals host.
 * Closing drops the comparison and returns the focus to the editor.
 */
@Component({
  selector: 'dc-workbench-clipboard-compare-dialog',
  imports: [CompareClipboardDialogComponent],
  host: { style: 'display: contents' },
  template: `
    @if (wb.clipboardCompare.request(); as data) {
      <dc-compare-clipboard-dialog [data]="data" (closed)="wb.clipboardCompare.close()" />
    }
  `,
})
export class WorkbenchClipboardCompareDialogComponent {
  readonly wb = inject(IdeWorkbenchController);
}
