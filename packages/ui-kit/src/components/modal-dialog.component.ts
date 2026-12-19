import {
  DOCUMENT,
  Component,
  DestroyRef,
  ElementRef,
  effect,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { I18nService } from '../i18n/i18n.service';

let modalIdSeq = 0;

@Component({
  selector: 'dc-modal-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #dialogEl
      class="dc-modal"
      [style.max-width]="maxWidth() || null"
      [style.height]="height() || null"
      [attr.aria-labelledby]="titleId"
      [attr.aria-describedby]="ariaDescribedBy()"
      [attr.role]="alertDialog() ? 'alertdialog' : null"
      [attr.closedby]="lightDismiss() ? 'any' : 'closerequest'"
      (cancel)="onCancel($event)"
      (keydown)="onKeydown($event)"
      (close)="onNativeClose()"
      (pointerdown)="onPointerDown($event)"
      (pointerup)="onPointerUp($event)"
    >
      <div
        class="dc-modal-surface"
        [style.width]="width()"
        [style.height]="height() ? '100%' : null"
      >
        <header class="dc-modal-header">
          <h2 [id]="titleId" class="dc-modal-title">{{ title() }}</h2>
          <button
            type="button"
            class="dc-modal-close"
            [attr.aria-label]="i18n.t('modal.close')"
            [title]="i18n.t('common.close')"
            (click)="requestClose()"
          >
            <dc-icon name="close" [size]="14" />
          </button>
        </header>
        <div class="dc-modal-body" [class.dc-modal-body-fixed]="!bodyScrollable()">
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
      max-width: min(calc(94vw / var(--dc-ui-zoom, 1)), 960px);
      max-height: calc(90dvh / var(--dc-ui-zoom, 1));
      overflow: hidden;
    }

    .dc-modal[open] {
      display: flex;
      flex-direction: column;
    }

    .dc-modal:modal {
      overscroll-behavior: contain;
    }

    .dc-modal::backdrop {
      background: var(--dc-backdrop);
      -webkit-backdrop-filter: blur(2px);
      backdrop-filter: blur(2px);
      overflow: hidden;
      overscroll-behavior: contain;
    }

    .dc-modal-surface {
      display: flex;
      flex-direction: column;
      max-width: 100%;
      max-height: 100%;
      min-height: 0;
      box-sizing: border-box;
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

    .dc-modal-body-fixed {
      overflow: hidden;
      display: flex;
      flex-direction: column;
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
  readonly i18n = inject(I18nService);
  readonly open = input<boolean>(false);
  readonly title = input.required<string>();
  readonly width = input<string>('540px');
  readonly maxWidth = input<string | null>(null);
  readonly height = input<string | null>(null);
  readonly lightDismiss = input<boolean>(true);
  readonly bodyScrollable = input<boolean>(true);
  readonly ariaDescribedBy = input<string | null>(null);
  readonly alertDialog = input<boolean>(false);
  /**
   * Asked before `Escape`, the close button or a backdrop click closes the dialog; returning
   * `false` keeps it open (the owner then asks, e.g. while a clone runs).
   */
  readonly closeGuard = input<(() => boolean) | null>(null);
  readonly closed = output<void>();

  readonly titleId = `dc-modal-title-${++modalIdSeq}`;
  private readonly document = inject(DOCUMENT);
  private readonly destroyRef = inject(DestroyRef);
  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');
  private pressedOutside = false;
  private previouslyFocused: HTMLElement | null = null;
  private suppressNextNativeClose = false;
  private openedWithoutRestore = false;

  constructor() {
    effect(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) {
        return;
      }
      if (this.open()) {
        this.suppressNextNativeClose = false;
        if (!dialog.open) {
          const active = this.document.activeElement;
          this.previouslyFocused = active instanceof HTMLElement ? active : null;
          this.openedWithoutRestore = true;
          if (typeof dialog.showModal === 'function') {
            dialog.showModal();
          } else {
            dialog.setAttribute('open', '');
          }
          queueMicrotask(() => {
            if (!this.openedWithoutRestore) {
              return;
            }
            const autoTarget = dialog.querySelector<HTMLElement>('[autofocus], [data-autofocus]');
            if (autoTarget && typeof autoTarget.focus === 'function') {
              autoTarget.focus();
            }
          });
        }
      } else if (dialog.open) {
        if (typeof dialog.close === 'function') {
          this.suppressNextNativeClose = true;
          dialog.close();
        } else {
          dialog.removeAttribute('open');
        }
        this.restoreFocus();
      }
    });

    this.destroyRef.onDestroy(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (dialog && (dialog.open || dialog.hasAttribute('open'))) {
        if (typeof dialog.close === 'function') {
          this.suppressNextNativeClose = true;
          dialog.close();
        } else {
          dialog.removeAttribute('open');
        }
      }
      if (this.openedWithoutRestore) {
        this.restoreFocus();
      }
    });
  }

  requestClose(): void {
    const guard = this.closeGuard();
    if (guard && !guard()) {
      return;
    }
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog?.open) {
      if (typeof dialog.close === 'function') {
        this.suppressNextNativeClose = true;
        dialog.close();
      } else {
        dialog.removeAttribute('open');
      }
    }
    this.restoreFocus();
    this.closed.emit();
  }

  /**
   * Focus trap: `Tab` on the last and `Shift+Tab` on the first focusable element wrap around
   * inside the dialog. A modal `<dialog>` makes the page inert, but the browser would still move
   * the focus out to its own chrome; WebViews differ there.
   */
  onKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Tab' || event.defaultPrevented) {
      return;
    }
    const dialog = this.dialogRef()?.nativeElement;
    if (!dialog) {
      return;
    }
    const focusable = Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => !el.hasAttribute('disabled') && el.getAttribute('aria-hidden') !== 'true');
    if (focusable.length === 0) {
      return;
    }
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = dialog.ownerDocument.activeElement;
    const outside = !active || !dialog.contains(active);
    if (event.shiftKey && (active === first || outside)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (active === last || outside)) {
      event.preventDefault();
      first.focus();
    }
  }

  onCancel(event: Event): void {
    event.preventDefault();
    const dialog = this.dialogRef()?.nativeElement;
    if (
      dialog?.querySelector('.dc-dropdown-panel') ||
      this.document.querySelector('.dc-context-menu')
    ) {
      return;
    }
    this.requestClose();
  }

  onNativeClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog) {
      dialog.returnValue = '';
    }
    if (this.suppressNextNativeClose) {
      this.suppressNextNativeClose = false;
      return;
    }
    this.restoreFocus();
    if (this.open()) {
      this.closed.emit();
    }
  }

  suppressFocusRestore(): void {
    this.previouslyFocused = null;
    this.openedWithoutRestore = false;
  }

  private restoreFocus(): void {
    this.openedWithoutRestore = false;
    const target = this.previouslyFocused;
    this.previouslyFocused = null;
    if (target && target.isConnected && typeof target.focus === 'function') {
      queueMicrotask(() => {
        if (this.document.querySelector('dialog[open]') && !target.closest('dialog[open]')) {
          return;
        }
        if (target.isConnected) {
          target.focus();
        }
      });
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
