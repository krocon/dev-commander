import { Directive, input } from '@angular/core';

@Directive({
  selector: '[dcTooltip]',
  host: {
    '[attr.title]': 'dcTooltip()',
    '[attr.data-dc-tooltip]': 'dcTooltip()',
  },
})
export class TooltipDirective {
  readonly dcTooltip = input.required<string>();
}
