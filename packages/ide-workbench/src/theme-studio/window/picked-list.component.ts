import { Component, computed, inject } from '@angular/core';
import { I18nService, formatColor, resolveColor } from '@dev-commander/ui-kit';
import { StudioLabels } from '../shared/studio-labels';
import { DcSwatchComponent } from '../shared/swatch.component';
import { StudioStore } from './studio.store';

/** The colors of the spot that was clicked with the pointer. */
@Component({
  selector: 'dc-picked-list',
  imports: [DcSwatchComponent],
  template: `
    <h2 id="studio-spot">{{ i18n.t('themeStudio.atThisSpot') }}</h2>
    @for (r of rows(); track $index) {
      <button
        type="button"
        [disabled]="r.token === null"
        [attr.aria-current]="r.token !== null && r.token === store.editing() ? 'true' : null"
        (click)="store.edit(r.token)"
      >
        <dc-swatch [color]="r.value" />
        <span class="text">
          <span class="name">{{ r.label }}</span>
          <span class="detail">{{ r.detail }}</span>
        </span>
        <span class="value">{{ r.value }}</span>
      </button>
    }
  `,
  styleUrl: './picked-list.component.css',
  host: { role: 'group', 'aria-labelledby': 'studio-spot' },
})
export class PickedListComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);

  protected readonly rows = computed(() => {
    const tokens = this.store.draft().tokens;
    return this.store.picked().map((i) => {
      // what is edited here shows at once; mixed colors keep what was measured
      const c = i.token !== null && !i.mixed ? resolveColor(i.token, tokens) : null;
      return { token: i.token, value: c ? formatColor(c) : i.value, ...this.labels.item(i) };
    });
  });
}
