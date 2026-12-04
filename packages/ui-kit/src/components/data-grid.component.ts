import { Component, computed, input, model } from '@angular/core';
import { TableSignalComponent } from '@guiexpert/angular-table';
import { TableApi, TableModelIf, TableOptions } from '@guiexpert/table';

@Component({
  selector: 'dc-data-grid',
  imports: [TableSignalComponent],
  template: `
    <div class="dc-grid-host" [attr.aria-label]="ariaLabel()">
      <guiexpert-table-signal
        [tableModel]="tableModel()"
        [tableOptions]="resolvedOptions()"
        [(tableApi)]="tableApi"
      />
    </div>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-height: 0;
    }
  `,
})
export class DataGridComponent {
  readonly tableModel = input.required<TableModelIf>();
  readonly tableOptions = input<Partial<TableOptions> | null>(null);
  readonly ariaLabel = input<string>('Data table');
  readonly tableApi = model<TableApi | undefined>(undefined);

  readonly resolvedOptions = computed<TableOptions>(() => {
    const defaults = new TableOptions();
    const custom = this.tableOptions();
    return {
      ...defaults,
      hoverColumnVisible: false,
      defaultRowHeights: {
        header: 28,
        body: 26,
        footer: 0,
      },
      ...(custom ?? {}),
    };
  });
}
