import { Component, ElementRef, input, output, viewChild } from '@angular/core';
import { SplitDirection } from '../layout.service';

@Component({
  selector: 'dc-split-pane',
  template: `
    <div
      #container
      class="dc-split-container"
      [class.horizontal]="direction() === 'horizontal'"
      [class.vertical]="direction() === 'vertical'"
    >
      <div class="dc-split-first" [style.flexBasis.%]="ratio() * 100">
        <ng-content select="[dcSplitFirst]" />
      </div>

      <div
        class="dc-split-handle"
        role="separator"
        tabindex="0"
        [attr.aria-orientation]="direction() === 'horizontal' ? 'vertical' : 'horizontal'"
        [attr.aria-valuenow]="Math.round(ratio() * 100)"
        aria-valuemin="15"
        aria-valuemax="85"
        (pointerdown)="startDrag($event)"
        (keydown)="onKeydown($event)"
      ></div>

      <div class="dc-split-second">
        <ng-content select="[dcSplitSecond]" />
      </div>
    </div>
  `,
  styles: `
    .dc-split-container {
      display: flex;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-split-container.horizontal {
      flex-direction: row;
    }

    .dc-split-container.vertical {
      flex-direction: column;
    }

    .dc-split-first,
    .dc-split-second {
      min-width: 0;
      min-height: 0;
      overflow: hidden;
      display: flex;
      flex-direction: column;
    }

    .dc-split-first {
      flex-grow: 0;
      flex-shrink: 0;
    }

    .dc-split-second {
      flex: 1 1 0;
    }

    .dc-split-handle {
      flex: 0 0 6px;
      background: transparent;
      position: relative;
    }

    .dc-split-container.horizontal > .dc-split-handle {
      cursor: col-resize;
    }

    .dc-split-container.vertical > .dc-split-handle {
      cursor: row-resize;
    }

    .dc-split-handle::after {
      content: '';
      position: absolute;
      inset: 2px;
      border-radius: 3px;
      background: var(--dc-border-subtle);
      transition: background 120ms ease;
    }

    .dc-split-handle:hover::after,
    .dc-split-handle:focus-visible::after {
      background: var(--dc-accent);
    }
  `,
})
export class SplitPaneComponent {
  readonly direction = input<SplitDirection>('horizontal');
  readonly ratio = input<number>(0.5);
  readonly ratioChange = output<number>();
  protected readonly Math = Math;

  private readonly containerRef = viewChild<ElementRef<HTMLElement>>('container');

  startDrag(event: PointerEvent): void {
    const container = this.containerRef()?.nativeElement;
    if (!container) {
      return;
    }
    event.preventDefault();
    const rect = container.getBoundingClientRect();

    const onMove = (moveEvent: PointerEvent) => {
      const next =
        this.direction() === 'horizontal'
          ? (moveEvent.clientX - rect.left) / Math.max(1, rect.width)
          : (moveEvent.clientY - rect.top) / Math.max(1, rect.height);
      this.ratioChange.emit(Math.min(0.85, Math.max(0.15, Number(next.toFixed(3)))));
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }

  onKeydown(event: KeyboardEvent): void {
    const step = 0.05;
    if (
      (this.direction() === 'horizontal' && event.key === 'ArrowLeft') ||
      (this.direction() === 'vertical' && event.key === 'ArrowUp')
    ) {
      event.preventDefault();
      this.ratioChange.emit(Math.max(0.15, Number((this.ratio() - step).toFixed(3))));
    } else if (
      (this.direction() === 'horizontal' && event.key === 'ArrowRight') ||
      (this.direction() === 'vertical' && event.key === 'ArrowDown')
    ) {
      event.preventDefault();
      this.ratioChange.emit(Math.min(0.85, Number((this.ratio() + step).toFixed(3))));
    }
  }
}
