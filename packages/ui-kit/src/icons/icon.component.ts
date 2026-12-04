import { Component, computed, input } from '@angular/core';
import { DcIconDefinition, DcIconName, DcIconTone, ICON_REGISTRY } from './icon-registry';

@Component({
  selector: 'dc-icon',
  host: {
    class: 'dc-icon-host',
    '[attr.data-tone]': 'tone()',
    '[class.dc-icon-spin]': 'spin()',
    '[style.--dc-icon-size.px]': 'size()',
  },
  template: `
    <svg
      class="dc-icon-svg"
      viewBox="0 0 16 16"
      [attr.width]="size()"
      [attr.height]="size()"
      fill="none"
      stroke-linecap="round"
      stroke-linejoin="round"
      [attr.aria-hidden]="label() ? null : 'true'"
      [attr.role]="label() ? 'img' : null"
      [attr.aria-label]="label()"
      focusable="false"
    >
      @for (prim of definition().primitives; track $index) {
        @switch (prim.kind) {
          @case ('path') {
            <path
              [attr.d]="prim.d"
              [attr.fill]="prim.fill ?? 'none'"
              [attr.stroke]="prim.stroke ?? 'currentColor'"
              [attr.stroke-width]="prim.strokeWidth ?? null"
              [attr.opacity]="prim.opacity ?? null"
            />
          }
          @case ('circle') {
            <circle
              [attr.cx]="prim.cx"
              [attr.cy]="prim.cy"
              [attr.r]="prim.r"
              [attr.fill]="prim.fill ?? 'none'"
              [attr.stroke]="prim.stroke ?? 'currentColor'"
              [attr.stroke-width]="prim.strokeWidth ?? null"
            />
          }
          @case ('rect') {
            <rect
              [attr.x]="prim.x"
              [attr.y]="prim.y"
              [attr.width]="prim.width"
              [attr.height]="prim.height"
              [attr.rx]="prim.rx ?? null"
              [attr.fill]="prim.fill ?? 'none'"
              [attr.stroke]="prim.stroke ?? 'currentColor'"
              [attr.stroke-width]="prim.strokeWidth ?? null"
            />
          }
          @case ('line') {
            <line
              [attr.x1]="prim.x1"
              [attr.y1]="prim.y1"
              [attr.x2]="prim.x2"
              [attr.y2]="prim.y2"
              stroke="currentColor"
              [attr.stroke-width]="prim.strokeWidth ?? null"
            />
          }
          @case ('polyline') {
            <polyline
              [attr.points]="prim.points"
              fill="none"
              stroke="currentColor"
              [attr.stroke-width]="prim.strokeWidth ?? null"
            />
          }
          @case ('polygon') {
            <polygon
              [attr.points]="prim.points"
              [attr.fill]="prim.fill ?? 'none'"
              [attr.stroke]="prim.stroke ?? 'currentColor'"
              [attr.stroke-width]="prim.strokeWidth ?? null"
            />
          }
        }
      }
    </svg>
  `,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex: none;
      width: var(--dc-icon-size, 16px);
      height: var(--dc-icon-size, 16px);
      line-height: 1;
      vertical-align: middle;
      pointer-events: none;
      color: currentColor;
    }

    :host([data-tone='muted']) {
      color: var(--dc-text-muted);
    }

    :host([data-tone='accent']) {
      color: var(--dc-accent);
    }

    :host([data-tone='success']) {
      color: var(--dc-success);
    }

    :host([data-tone='warning']) {
      color: var(--dc-warning);
    }

    :host([data-tone='danger']) {
      color: var(--dc-danger);
    }

    :host([data-tone='type']) {
      color: var(--syn-type);
    }

    :host([data-tone='property']) {
      color: var(--syn-property);
    }

    :host([data-tone='function']) {
      color: var(--syn-function);
    }

    :host([data-tone='keyword']) {
      color: var(--syn-keyword);
    }

    .dc-icon-svg {
      display: block;
      width: 100%;
      height: 100%;
      stroke-width: var(--dc-icon-stroke-width, 1.45);
      overflow: visible;
    }

    :host(.dc-icon-spin) .dc-icon-svg {
      animation: dc-icon-rotate 1s linear infinite;
    }

    @keyframes dc-icon-rotate {
      from {
        transform: rotate(0deg);
      }
      to {
        transform: rotate(360deg);
      }
    }

    @media (prefers-reduced-motion: reduce) {
      :host(.dc-icon-spin) .dc-icon-svg {
        animation: none;
      }
    }
  `,
})
export class DcIconComponent {
  readonly name = input.required<DcIconName>();
  readonly size = input<number>(15);
  readonly tone = input<DcIconTone>('default');
  readonly label = input<string | null>(null);
  readonly spin = input<boolean>(false);

  readonly definition = computed<DcIconDefinition>(
    () => ICON_REGISTRY[this.name()] ?? ICON_REGISTRY.file,
  );
}
