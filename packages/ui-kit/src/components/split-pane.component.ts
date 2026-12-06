import { Component, DestroyRef, ElementRef, inject, input, model, viewChild } from '@angular/core';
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
      <div
        class="dc-split-first"
        [hidden]="!showFirst()"
        [class.dc-split-solo]="showFirst() && !showSecond()"
        [style.flexBasis.%]="showSecond() ? ratio() * 100 : null"
      >
        <ng-content select="[dcSplitFirst]" />
      </div>

      <div
        class="dc-split-handle"
        role="separator"
        tabindex="0"
        [hidden]="!showFirst() || !showSecond()"
        [attr.aria-label]="ariaLabel()"
        [attr.aria-orientation]="direction() === 'horizontal' ? 'vertical' : 'horizontal'"
        [attr.aria-valuenow]="Math.round(ratio() * 100)"
        aria-valuemin="15"
        aria-valuemax="85"
        (pointerdown)="startDrag($event)"
        (keydown)="onKeydown($event)"
      ></div>

      <div class="dc-split-second" [hidden]="!showSecond()">
        <ng-content select="[dcSplitSecond]" />
      </div>
    </div>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      flex: 1 1 0;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-split-container {
      display: flex;
      flex: 1 1 0;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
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

    .dc-split-first.dc-split-solo {
      flex: 1 1 0;
    }

    .dc-split-first[hidden],
    .dc-split-second[hidden],
    .dc-split-handle[hidden] {
      display: none;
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
      background: transparent;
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
  readonly ratio = model<number>(0.5);
  readonly ariaLabel = input<string>('Resize split pane');
  readonly showFirst = input<boolean>(true);
  readonly showSecond = input<boolean>(true);
  protected readonly Math = Math;

  private readonly destroyRef = inject(DestroyRef);
  private readonly containerRef = viewChild<ElementRef<HTMLElement>>('container');
  private activeDragCleanup: (() => void) | null = null;

  constructor() {
    this.destroyRef.onDestroy(() => {
      this.activeDragCleanup?.();
      this.activeDragCleanup = null;
    });
  }

  startDrag(event: PointerEvent): void {
    const container = this.containerRef()?.nativeElement;
    if (!container) {
      return;
    }
    event.preventDefault();
    this.activeDragCleanup?.();

    const rect = container.getBoundingClientRect();
    const prevUserSelect = typeof document !== 'undefined' ? document.body.style.userSelect : '';
    const prevCursor = typeof document !== 'undefined' ? document.body.style.cursor : '';
    if (typeof document !== 'undefined') {
      document.body.style.userSelect = 'none';
      document.body.style.cursor = this.direction() === 'horizontal' ? 'col-resize' : 'row-resize';
    }

    const onMove = (moveEvent: PointerEvent) => {
      const next =
        this.direction() === 'horizontal'
          ? (moveEvent.clientX - rect.left) / Math.max(1, rect.width)
          : (moveEvent.clientY - rect.top) / Math.max(1, rect.height);
      this.ratio.set(Math.min(0.85, Math.max(0.15, Number(next.toFixed(3)))));
    };

    const cleanup = () => {
      if (typeof document !== 'undefined') {
        document.body.style.userSelect = prevUserSelect;
        document.body.style.cursor = prevCursor;
      }
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', cleanup);
      window.removeEventListener('pointercancel', cleanup);
      if (this.activeDragCleanup === cleanup) {
        this.activeDragCleanup = null;
      }
    };

    this.activeDragCleanup = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', cleanup);
    window.addEventListener('pointercancel', cleanup);
  }

  onKeydown(event: KeyboardEvent): void {
    const step = 0.05;
    if (
      (this.direction() === 'horizontal' && event.key === 'ArrowLeft') ||
      (this.direction() === 'vertical' && event.key === 'ArrowUp')
    ) {
      event.preventDefault();
      this.ratio.set(Math.max(0.15, Number((this.ratio() - step).toFixed(3))));
    } else if (
      (this.direction() === 'horizontal' && event.key === 'ArrowRight') ||
      (this.direction() === 'vertical' && event.key === 'ArrowDown')
    ) {
      event.preventDefault();
      this.ratio.set(Math.min(0.85, Number((this.ratio() + step).toFixed(3))));
    }
  }
}
