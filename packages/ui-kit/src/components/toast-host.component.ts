import { Component, inject } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcIconName, DcIconTone } from '../icons/icon-registry';
import { I18nService } from '../i18n/i18n.service';
import { ToastService } from './toast.service';

@Component({
  selector: 'dc-toast-host',
  imports: [DcIconComponent],
  template: `
    <div class="dc-toast-stack" aria-atomic="false">
      @for (toast of toastService.toasts(); track toast.id) {
        <div
          class="dc-toast"
          [attr.role]="toast.severity === 'error' ? 'alert' : 'status'"
          [attr.aria-live]="toast.severity === 'error' ? 'assertive' : 'polite'"
          [class.info]="toast.severity === 'info'"
          [class.success]="toast.severity === 'success'"
          [class.warning]="toast.severity === 'warning'"
          [class.error]="toast.severity === 'error'"
        >
          <span class="dc-toast-badge" aria-hidden="true">
            <dc-icon
              [name]="iconFor(toast.severity)"
              [tone]="toneFor(toast.severity)"
              [size]="16"
            />
          </span>
          <div class="dc-toast-copy">
            <strong>{{ toast.title }}</strong>
            @if (toast.detail) {
              <p>{{ toast.detail }}</p>
            }
          </div>
          <button
            type="button"
            class="dc-toast-close"
            [attr.aria-label]="i18n.t('toast.dismiss')"
            [title]="i18n.t('common.dismiss')"
            (click)="toastService.dismiss(toast.id)"
          >
            <dc-icon name="close" [size]="13" />
          </button>
        </div>
      }
    </div>
  `,
  styles: `
    .dc-toast-stack {
      position: fixed;
      right: 14px;
      bottom: 36px;
      z-index: 1300;
      display: flex;
      flex-direction: column;
      gap: 8px;
      max-width: 360px;
    }

    .dc-toast {
      display: grid;
      grid-template-columns: auto minmax(0, 1fr) auto;
      align-items: start;
      gap: 10px;
      padding: 10px 12px;
      max-width: 100%;
      box-sizing: border-box;
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-left: 4px solid var(--dc-accent);
      box-shadow: var(--dc-shadow);
    }

    .dc-toast.success {
      border-left-color: var(--dc-success);
    }

    .dc-toast.warning {
      border-left-color: var(--dc-warning);
    }

    .dc-toast.error {
      border-left-color: var(--dc-danger);
    }

    .dc-toast-badge {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      color: var(--dc-text-muted);
    }

    .dc-toast-copy {
      min-width: 0;
      overflow-wrap: anywhere;
      word-break: break-word;
    }

    .dc-toast-copy strong {
      display: block;
      font-size: 12px;
    }

    .dc-toast-copy p {
      margin: 2px 0 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-toast-close {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      padding: 2px 4px;
    }
  `,
})
export class ToastHostComponent {
  readonly toastService = inject(ToastService);
  readonly i18n = inject(I18nService);

  iconFor(severity: string): DcIconName {
    switch (severity) {
      case 'success':
        return 'check-circle';
      case 'warning':
        return 'warning';
      case 'error':
        return 'error';
      default:
        return 'info';
    }
  }

  toneFor(severity: string): DcIconTone {
    switch (severity) {
      case 'success':
        return 'success';
      case 'warning':
        return 'warning';
      case 'error':
        return 'danger';
      default:
        return 'accent';
    }
  }
}
