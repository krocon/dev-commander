import { Component, computed, input } from '@angular/core';
import { DcIconComponent } from './icon.component';
import { resolveSymbolIcon } from './symbol-icon-kinds';

@Component({
  selector: 'dc-symbol-icon',
  imports: [DcIconComponent],
  host: {
    class: 'dc-symbol-icon-host',
    '[attr.data-symbol-kind]': 'kind()',
  },
  template: ` <dc-icon [name]="resolved().icon" [tone]="resolved().tone" [size]="size()" /> `,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex: none;
    }
  `,
})
export class DcSymbolIconComponent {
  readonly kind = input.required<string>();
  readonly size = input<number>(14);

  readonly resolved = computed(() => resolveSymbolIcon(this.kind()));
}
