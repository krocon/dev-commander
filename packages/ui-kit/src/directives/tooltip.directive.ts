import { DOCUMENT, DestroyRef, Directive, ElementRef, inject, input, signal } from '@angular/core';

let tooltipSeq = 0;

@Directive({
  selector: '[dcTooltip]',
  host: {
    '[attr.data-dc-tooltip]': 'dcTooltip()',
    '[attr.aria-describedby]': 'visible() ? tooltipId : null',
    '(mouseenter)': 'show()',
    '(mouseleave)': 'onMouseLeave()',
    '(focusin)': 'onFocusIn()',
    '(focusout)': 'onFocusOut()',
    '(keydown.escape)': 'hide()',
    '(dragstart)': 'hide()',
    '(pointerdown)': 'onPointerDown()',
    '(click)': 'onPointerDown()',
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
  private suppressFocusShow = false;
  private suppressTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    const onGlobalDismiss = (): void => {
      if (this.visible()) {
        this.hide();
      }
    };
    const win = this.document.defaultView;
    win?.addEventListener('scroll', onGlobalDismiss, true);
    win?.addEventListener('blur', onGlobalDismiss);

    this.destroyRef.onDestroy(() => {
      win?.removeEventListener('scroll', onGlobalDismiss, true);
      win?.removeEventListener('blur', onGlobalDismiss);
      this.clearSuppressTimer();
      this.removeTooltipEl();
    });
  }

  onPointerDown(): void {
    this.suppressFocusShow = true;
    this.clearSuppressTimer();
    this.suppressTimer = setTimeout(() => {
      this.suppressFocusShow = false;
      this.suppressTimer = null;
    }, 350);
    this.hide();
  }

  onFocusIn(): void {
    if (this.suppressFocusShow) {
      return;
    }
    const hostEl = this.hostRef.nativeElement;
    if (typeof hostEl.matches === 'function') {
      try {
        if (!hostEl.matches(':focus-visible') && this.document.activeElement === hostEl) {
          // Only suppress when browser explicitly indicates non-keyboard focus.
          return;
        }
      } catch {
        // Ignore unsupported :focus-visible selector in older runtimes.
      }
    }
    this.show();
  }

  onFocusOut(): void {
    this.suppressFocusShow = false;
    this.clearSuppressTimer();
    this.hide();
  }

  onMouseLeave(): void {
    this.hide();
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

  private clearSuppressTimer(): void {
    if (this.suppressTimer !== null) {
      clearTimeout(this.suppressTimer);
      this.suppressTimer = null;
    }
  }

  private removeTooltipEl(): void {
    if (this.tooltipEl) {
      this.tooltipEl.remove();
      this.tooltipEl = null;
    }
  }
}
