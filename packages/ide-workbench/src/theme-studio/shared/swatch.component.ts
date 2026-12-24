import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { parseColor } from '@dev-commander/ui-kit';

/**
 * A color chip: squared pattern under transparency, an inner line so that white on
 * white stays visible. Only colors we can read are painted, never raw text.
 */
@Component({
  selector: 'dc-swatch',
  template: `<span [style.background-color]="css()"></span>`,
  styles: `
    :host {
      display: inline-block;
      flex: none;
      width: 20px;
      height: 20px;
      overflow: hidden;
      background: repeating-conic-gradient(#b9b9b9 0 25%, #fff 0 50%) 0 0 / 8px 8px;
      border-radius: 4px;
    }
    span {
      display: block;
      width: 100%;
      height: 100%;
      border-radius: inherit;
      box-shadow: inset 0 0 0 1px rgb(128 128 128 / 45%);
    }
  `,
  host: { 'aria-hidden': 'true' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DcSwatchComponent {
  /** Any color value, or `null` for none. */
  readonly color = input.required<string | null>();
  protected readonly css = computed(() => {
    const c = parseColor(this.color() ?? '');
    return c ? `rgb(${c.r} ${c.g} ${c.b} / ${c.a})` : 'transparent';
  });
}
