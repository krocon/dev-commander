import { Component, computed, input } from '@angular/core';
import { DcIconComponent } from './icon.component';
import { resolveFileIcon } from './icon-registry';

@Component({
  selector: 'dc-file-icon',
  imports: [DcIconComponent],
  host: {
    class: 'dc-file-icon-host',
    '[attr.data-variant]': 'resolved().variant',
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
export class DcFileIconComponent {
  readonly path = input.required<string>();
  readonly isDir = input<boolean>(false);
  readonly expanded = input<boolean>(false);
  readonly directoryMark = input<string | null>(null);
  readonly size = input<number>(15);

  readonly resolved = computed(() =>
    resolveFileIcon(this.path(), this.isDir(), this.expanded(), this.directoryMark()),
  );
}
