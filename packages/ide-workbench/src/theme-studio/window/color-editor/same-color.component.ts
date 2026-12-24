import { Component, computed, inject, input } from '@angular/core';
import { DcIconComponent, I18nService, formatColor, resolveColor } from '@dev-commander/ui-kit';
import { StudioLabels } from '../../shared/studio-labels';
import { DcSwatchComponent } from '../../shared/swatch.component';
import { follows, sameColor } from '../../shared/studio-logic';
import { StudioStore } from '../studio.store';

/** The other items with the color in the editor: found with one click, changed together. */
@Component({
  selector: 'dc-same-color',
  imports: [DcIconComponent, DcSwatchComponent],
  template: `
    <button
      type="button"
      class="btn find"
      [attr.aria-expanded]="open()"
      [disabled]="!open() && found() === 0"
      [title]="open() ? '' : i18n.t('themeStudio.findSameTip')"
      (click)="open() ? store.endTogether() : store.findSame()"
    >
      <dc-icon [name]="open() ? 'close' : 'copy'" [size]="14" />
      {{
        open() ? i18n.t('themeStudio.onlyThis') : i18n.t('themeStudio.findSame', { count: found() })
      }}
    </button>
    @if (open()) {
      <div
        class="box"
        role="group"
        [attr.aria-label]="i18n.t('themeStudio.together', { count: count() })"
      >
        <label class="all">
          <input
            type="checkbox"
            [checked]="all() === true"
            [indeterminate]="all() === null"
            (change)="store.chooseAll(all() !== true)"
          />
          <span role="status">{{ i18n.t('themeStudio.together', { count: count() }) }}</span>
        </label>
        <ul>
          @for (r of rows(); track r.token) {
            <li>
              <label [title]="r.label + ' (' + r.group + ')'">
                <input
                  type="checkbox"
                  [checked]="r.on"
                  [disabled]="r.along"
                  (change)="store.choose(r.token, !r.on)"
                />
                <dc-swatch [color]="r.color" />
                <span class="name">{{ r.label }}</span>
                <span class="group">{{ r.group }}</span>
                @if (r.along) {
                  <dc-icon
                    name="link"
                    [size]="14"
                    [label]="i18n.t('themeStudio.alongTip')"
                    [title]="i18n.t('themeStudio.alongTip')"
                  />
                }
              </label>
            </li>
          }
        </ul>
      </div>
    }
  `,
  styleUrl: './same-color.component.css',
})
export class SameColorComponent {
  readonly token = input.required<string>();
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);

  private readonly tokens = computed(() => this.store.draft().tokens);
  protected readonly open = computed(() => this.store.together() !== null);
  protected readonly found = computed(() => sameColor(this.token(), this.tokens()).length);

  protected readonly rows = computed(() => {
    const { list, chosen } = this.store.together() ?? { list: [], chosen: [] };
    const tokens = this.tokens();
    const group = new Set([this.token(), ...chosen]);
    return list.map((token) => {
      const along = follows(token, group, tokens);
      const c = resolveColor(token, tokens);
      return {
        token,
        along,
        on: along || group.has(token),
        color: c && formatColor(c),
        label: this.labels.label(token),
        group: this.labels.groupOf(token),
      };
    });
  });
  /** With the color in the editor itself. */
  protected readonly count = computed(() => 1 + this.rows().filter((r) => r.on).length);
  /** `null`: some of them. */
  protected readonly all = computed(() => {
    const free = this.rows().filter((r) => !r.along);
    const on = free.filter((r) => r.on).length;
    return on === free.length ? true : on === 0 ? false : null;
  });
}
