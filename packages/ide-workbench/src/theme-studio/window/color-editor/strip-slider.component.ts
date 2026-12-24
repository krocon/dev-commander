import { Component, computed, ElementRef, inject, input, output } from '@angular/core';
import { drag, KeyHold, keyStep, Move } from './slider';

/** A slider on a strip of colors: hue, opacity, or one channel. Whole numbers 0...`max`. */
@Component({
  selector: 'dc-strip-slider',
  template: `<i [style.left.%]="percent()"></i>`,
  styles: `
    :host {
      position: relative;
      display: block;
      height: 14px;
      /* the knob stays inside of the strip */
      padding: 0;
      border-radius: 7px;
      box-shadow: inset 0 0 0 1px rgb(128 128 128 / 45%);
      cursor: pointer;
      touch-action: none;
    }
    /* the knob can be taken where it sticks out */
    :host::before {
      position: absolute;
      inset: -5px -9px;
      content: '';
    }
    :host(:focus-visible) {
      outline: 2px solid var(--dc-accent);
      outline-offset: 3px;
    }
    i {
      position: absolute;
      top: -2px;
      width: 18px;
      height: 18px;
      margin-left: -9px;
      background: #fff;
      border: 1px solid rgb(0 0 0 / 55%);
      border-radius: 50%;
      box-shadow: 0 1px 3px rgb(0 0 0 / 35%);
      pointer-events: none;
    }
  `,
  host: {
    role: 'slider',
    tabindex: '0',
    'aria-valuemin': '0',
    '[attr.aria-valuemax]': 'max()',
    '[attr.aria-label]': 'label()',
    '[attr.aria-valuenow]': 'round()',
    '[attr.aria-valuetext]': 'round() + unit()',
    '[style.background]': 'track()',
    '(pointerdown)': 'start($event)',
    '(keydown)': 'key($event)',
    '(keyup)': 'hold.release()',
    '(blur)': 'hold.release()',
  },
})
export class StripSliderComponent {
  readonly value = input.required<number>();
  readonly max = input.required<number>();
  readonly label = input.required<string>();
  readonly unit = input('');
  /** A gradient made of numbers of ours - never of raw values. */
  readonly track = input.required<string>();
  readonly moved = output<Move<number>>();
  protected readonly hold = new KeyHold<number>((m) => this.moved.emit(m));
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  protected readonly round = computed(() => Math.round(this.value()));
  protected readonly percent = computed(() => (this.value() / this.max()) * 100);

  protected start(e: PointerEvent): void {
    drag(e, this.host.nativeElement, (x, _, step) =>
      this.moved.emit({ value: x * this.max(), step }),
    );
  }

  protected key(e: KeyboardEvent): void {
    const by = keyStep(e);
    if (by) {
      e.preventDefault();
      const next = this.round() + by.x + by.y;
      this.hold.press(Math.min(this.max(), Math.max(0, next)));
    }
  }
}
