import { Component, inject } from '@angular/core';
import { ToastService } from './toast.service';

@Component({
  selector: 'dc-toast-host',
  template: `
    <div class="dc-toast-stack" aria-live="polite" aria-atomic="false">
      @for (toast of toastService.toasts(); track toast.id) {
        <div
          class="dc-toast"
          role="status"
          [class.info]="toast.severity === 'info'"
          [class.success]="toast.severity === 'success'"
          [class.warning]="toast.severity === 'warning'"
          [class.error]="toast.severity === 'error'"
        >
          <span class="dc-toast-badge" aria-hidden="true">{{ badgeFor(toast.severity) }}</span>
          <div class="dc-toast-copy">
            <strong>{{ toast.title }}</strong>
            @if (toast.detail) {
              <p>{{ toast.detail }}</p>
            }
          </div>
          <button
            type="button"
            class="dc-toast-close"
            aria-label="Dismiss notification"
            (click)="toastService.dismiss(toast.id)"
          >
            x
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
      grid-template-columns: auto 1fr auto;
      align-items: start;
      gap: 10px;
      padding: 10px 12px;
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

  badgeFor(severity: string): string {
    switch (severity) {
      case 'success':
        return '[OK]';
      case 'warning':
        return '[!]';
      case 'error':
        return '[ERR]';
      default:
        return '[i]';
    }
  }
}
