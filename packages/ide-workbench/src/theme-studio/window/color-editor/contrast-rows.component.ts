import { Component, computed, inject, input } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { StudioLabels } from '../../shared/studio-labels';
import { pairsOf } from '../../shared/studio-logic';
import { StudioStore } from '../studio.store';

const SHOWN = 3;

/** Contrast of the color with its partners (WCAG), the worst first. A hint, never a stop. */
@Component({
  selector: 'dc-contrast-rows',
  imports: [DcIconComponent],
  template: `
    @if (rows().length > 0) {
      <h3>{{ i18n.t('themeStudio.contrast') }}</h3>
      <ul>
        @for (r of rows(); track $index) {
          <li [class.low]="!r.ok">
            <dc-icon [name]="r.ok ? 'check' : 'warning'" [size]="14" />
            <span class="label">{{ r.label }}</span>
            <span class="ratio">{{ r.ratio }} : 1</span>
            <span>{{
              r.ok
                ? i18n.t('themeStudio.contrastOk', { min: r.min })
                : i18n.t('themeStudio.contrastLow', { min: r.min })
            }}</span>
          </li>
        }
      </ul>
    }
  `,
  styles: `
    h3 {
      margin: 0 0 4px;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 400;
    }
    ul {
      display: grid;
      gap: 2px;
      margin: 0;
      padding: 0;
      list-style: none;
    }
    li {
      display: grid;
      grid-template-columns: 14px minmax(0, 1fr) auto auto;
      gap: 6px;
      align-items: baseline;
      font-size: 11px;
    }
    .label {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .ratio {
      font-variant-numeric: tabular-nums;
    }
    dc-icon {
      color: var(--dc-text-muted);
    }
    .low,
    .low dc-icon {
      color: var(--dc-danger);
    }
  `,
})
export class ContrastRowsComponent {
  readonly token = input.required<string>();
  private readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);

  protected readonly rows = computed(() =>
    pairsOf(this.token(), this.store.draft().tokens)
      .filter((r) => r.ratio !== null)
      .sort((a, b) => a.ratio! / a.pair.min - b.ratio! / b.pair.min)
      .slice(0, SHOWN)
      .map((r) => ({
        label: this.i18n.t('themeStudio.contrastPair', {
          fg: this.labels.label(r.pair.fg),
          bg: this.labels.label(r.pair.bg),
        }),
        // rounded down: 4.48 must not read as 4.5
        ratio: (Math.floor(r.ratio! * 10) / 10).toFixed(1),
        min: r.pair.min,
        ok: r.ok,
      })),
  );
}
