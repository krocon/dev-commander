import { Directive, ElementRef, effect, inject, input } from '@angular/core';
import { mountSanitizedHtml } from './safe-html';

/**
 * Mounts untrusted HTML (e.g. rendered Markdown with embedded HTML fragments) through the
 * Super-Editor allowlist sanitizer instead of `[innerHTML]`, so every preview shares one policy.
 */
@Directive({
  selector: '[dcSafeHtml]',
})
export class DcSafeHtmlDirective {
  readonly dcSafeHtml = input.required<string>();

  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    effect(() => {
      mountSanitizedHtml(this.host.nativeElement, this.dcSafeHtml());
    });
  }
}
