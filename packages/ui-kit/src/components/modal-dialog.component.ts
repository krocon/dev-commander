import { Component, ElementRef, effect, input, output, viewChild } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';

let modalIdSeq = 0;

@Component({
  selector: 'dc-modal-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #dialogEl
      class="dc-modal"
      [attr.aria-labelledby]="titleId"
      [attr.closedby]="lightDismiss() ? 'any' : 'closerequest'"
      (cancel)="onCancel($event)"
      (close)="onNativeClose()"
      (pointerdown)="onPointerDown($event)"
      (pointerup)="onPointerUp($event)"
    >
      <div class="dc-modal-surface" [style.width]="width()">
        <header class="dc-modal-header">
          <h1 [id]="titleId" class="dc-modal-title">{{ title() }}</h1>
          <button
            type="button"
            class="dc-modal-close"
            aria-label="Close dialog"
            title="Close"
            (click)="requestClose()"
          >
            <dc-icon name="close" [size]="14" />
          </button>
        </header>
        <div class="dc-modal-body">
          <ng-content />
        </div>
        <footer class="dc-modal-footer">
          <ng-content select="[dcModalFooter]" />
        </footer>
      </div>
    </dialog>
  `,
  styles: `
    .dc-modal {
      margin: auto;
      padding: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-lg);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow);
      max-width: min(94vw, 960px);
      max-height: 90vh;
      overflow: hidden;
    }

    .dc-modal[open] {
      display: flex;
      flex-direction: column;
    }

    .dc-modal::backdrop {
      background: color-mix(in oklab, var(--dc-bg-canvas) 65%, black 35%);
      backdrop-filter: blur(2px);
    }

    .dc-modal-surface {
      display: flex;
      flex-direction: column;
      max-height: 90vh;
    }

    .dc-modal-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      padding: 12px 16px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-modal-title {
      margin: 0;
      font-size: 15px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-modal-close {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 26px;
      height: 26px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      cursor: pointer;
    }

    .dc-modal-close:hover {
      background: var(--dc-bg-hover);
    }

    .dc-modal-close:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-modal-body {
      padding: 16px;
      overflow: auto;
      flex: 1;
      min-height: 0;
    }

    .dc-modal-footer {
      display: flex;
      align-items: center;
      justify-content: flex-end;
      gap: 8px;
      padding: 10px 16px;
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
    }

    .dc-modal-footer:empty {
      display: none;
    }
  `,
})
export class ModalDialogComponent {
  readonly open = input<boolean>(false);
  readonly title = input.required<string>();
  readonly width = input<string>('540px');
  readonly lightDismiss = input<boolean>(true);
  readonly closed = output<void>();

  readonly titleId = `dc-modal-title-${++modalIdSeq}`;
  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');
  private pressedOutside = false;

  constructor() {
    effect(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) {
        return;
      }
      if (this.open()) {
        if (!dialog.open) {
          if (typeof dialog.showModal === 'function') {
            dialog.showModal();
          } else {
            dialog.setAttribute('open', '');
          }
        }
      } else if (dialog.open) {
        dialog.close();
      }
    });
  }

  requestClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog?.open) {
      dialog.close();
    } else {
      this.closed.emit();
    }
  }

  onCancel(event: Event): void {
    event.preventDefault();
    this.requestClose();
  }

  onNativeClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog) {
      dialog.returnValue = '';
    }
    if (this.open()) {
      this.closed.emit();
    }
  }

  onPointerDown(event: PointerEvent): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (!dialog || !this.lightDismiss()) {
      this.pressedOutside = false;
      return;
    }
    this.pressedOutside = this.isOutsideDialog(event, dialog);
  }

  onPointerUp(event: PointerEvent): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (!dialog || !this.lightDismiss()) {
      return;
    }
    if (this.pressedOutside && this.isOutsideDialog(event, dialog)) {
      this.requestClose();
    }
    this.pressedOutside = false;
  }

  private isOutsideDialog(event: PointerEvent, dialog: HTMLDialogElement): boolean {
    const rect = dialog.getBoundingClientRect();
    return (
      event.clientX < rect.left ||
      event.clientX > rect.right ||
      event.clientY < rect.top ||
      event.clientY > rect.bottom
    );
  }
}
