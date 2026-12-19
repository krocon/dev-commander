import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  model,
  viewChild,
} from '@angular/core';
import { TableSignalComponent } from '@guiexpert/angular-table';
import { TableApi, TableModelIf, TableOptions } from '@guiexpert/table';
import { LazyStylesheetLoader } from '../runtime/lazy-stylesheet';

@Component({
  selector: 'dc-data-grid',
  imports: [TableSignalComponent],
  template: `
    <div #gridHost class="dc-grid-host" role="region" [attr.aria-label]="ariaLabel()">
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
      min-width: 0;
      min-height: 0;
    }

    .dc-grid-host {
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }
  `,
})
export class DataGridComponent {
  private readonly gridHost = viewChild<ElementRef<HTMLElement>>('gridHost');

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

  constructor() {
    let destroyed = false;
    inject(DestroyRef).onDestroy(() => {
      destroyed = true;
    });
    void inject(LazyStylesheetLoader)
      .ensure('guiexpert-table')
      .then(() => {
        if (!destroyed) {
          this.tableApi()?.repaint();
        }
      });
    effect((onCleanup) => {
      const host = this.gridHost()?.nativeElement;
      // Re-run whenever table model or tableApi updates.
      this.tableModel();
      this.tableApi();
      if (!host) {
        return;
      }
      const patchViewportA11y = (): void => {
        for (const vp of Array.from(host.querySelectorAll('.ge-table-scroll-viewport'))) {
          // Keep the scroll viewport purely presentational (not an invalid child of role="grid"),
          // while ensuring a descendant rowgroup/row is keyboard-focusable for scrollable-region-focusable.
          if (vp.getAttribute('role') !== 'presentation') {
            vp.setAttribute('role', 'presentation');
          }
          if (vp.hasAttribute('tabindex')) {
            vp.removeAttribute('tabindex');
          }
          const focusTarget =
            vp.querySelector('[role="row"]') ?? vp.querySelector('[role="rowgroup"]');
          if (focusTarget && focusTarget.getAttribute('tabindex') !== '0') {
            focusTarget.setAttribute('tabindex', '0');
          }
        }
      };
      patchViewportA11y();
      queueMicrotask(patchViewportA11y);
      if (typeof MutationObserver !== 'undefined') {
        const obs = new MutationObserver(() => patchViewportA11y());
        obs.observe(host, { childList: true, subtree: true });
        onCleanup(() => obs.disconnect());
      }
    });
  }
}
