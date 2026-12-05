import { DOCUMENT, DestroyRef, Directive, ElementRef, inject, input, signal } from '@angular/core';

let tooltipSeq = 0;

@Directive({
  selector: '[dcTooltip]',
  host: {
    '[attr.data-dc-tooltip]': 'dcTooltip()',
    '[attr.aria-describedby]': 'visible() ? tooltipId : null',
    '(mouseenter)': 'show()',
    '(mouseleave)': 'hide()',
    '(focusin)': 'show()',
    '(focusout)': 'hide()',
    '(keydown.escape)': 'hide()',
    '(pointerdown)': 'hide()',
  },
})
export class TooltipDirective {
  readonly dcTooltip = input.required<string>();

  readonly visible = signal<boolean>(false);
  readonly tooltipId = `dc-tooltip-${++tooltipSeq}`;

  private readonly hostRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly document = inject(DOCUMENT);
  private readonly destroyRef = inject(DestroyRef);
  private tooltipEl: HTMLElement | null = null;

  constructor() {
    this.destroyRef.onDestroy(() => {
      this.removeTooltipEl();
    });
  }

  show(): void {
    const text = this.dcTooltip().trim();
    if (!text || !this.document.body) {
      return;
    }
    this.removeTooltipEl();

    const tip = this.document.createElement('div');
    tip.id = this.tooltipId;
    tip.setAttribute('role', 'tooltip');
    tip.className = 'dc-floating-tooltip';
    tip.textContent = text;
    this.document.body.appendChild(tip);
    this.tooltipEl = tip;
    this.visible.set(true);

    const anchor = this.hostRef.nativeElement.getBoundingClientRect();
    const tipRect = tip.getBoundingClientRect();
    const vw = this.document.defaultView?.innerWidth ?? 1280;
    const vh = this.document.defaultView?.innerHeight ?? 800;
    const margin = 8;

    let left = anchor.left + anchor.width / 2 - tipRect.width / 2;
    left = Math.max(margin, Math.min(left, vw - tipRect.width - margin));

    let top = anchor.bottom + 6;
    if (top + tipRect.height > vh - margin) {
      top = Math.max(margin, anchor.top - tipRect.height - 6);
    }

    tip.style.left = `${Math.round(left)}px`;
    tip.style.top = `${Math.round(top)}px`;
  }

  hide(): void {
    this.visible.set(false);
    this.removeTooltipEl();
  }

  private removeTooltipEl(): void {
    if (this.tooltipEl) {
      this.tooltipEl.remove();
      this.tooltipEl = null;
    }
  }
}
