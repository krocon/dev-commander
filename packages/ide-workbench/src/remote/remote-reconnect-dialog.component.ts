import { Component, ElementRef, effect, input, output, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';

@Component({
  selector: 'dc-remote-reconnect-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #dialogEl
      class="dc-rrc-dialog"
      aria-labelledby="dc-rrc-title"
      (cancel)="onNativeCancel($event)"
      (close)="onNativeClose()"
    >
      <header class="dc-rrc-header">
        <div class="dc-rrc-title-row">
          <dc-icon name="shield-alert" [size]="15" tone="warning" />
          <h2 id="dc-rrc-title">Remote Connection Interrupted</h2>
        </div>
      </header>

      <div class="dc-rrc-body">
        <p class="dc-rrc-lead">
          Lost connection to <strong>{{ targetLabel() }}</strong>.
          @if (reconnecting()) {
            Attempting automatic recovery...
          }
        </p>

        @if (reason(); as err) {
          <div class="dc-rrc-reason" role="status">
            <code>{{ err }}</code>
          </div>
        }

        <div class="dc-rrc-protection" role="status">
          <dc-icon name="shield" [size]="14" tone="success" />
          <div>
            <strong>
              @if (protectedDirtyBuffers() > 0) {
                {{ protectedDirtyBuffers() }} unsaved buffer(s) safely preserved locally
              } @else {
                All open buffers are cleanly synchronized
              }
            </strong>
            <p class="dc-rrc-sub">
              Reconnecting restores all unsaved edits automatically without data loss.
            </p>
            @if (dirtyPaths().length > 0) {
              <ul class="dc-rrc-paths">
                @for (path of dirtyPaths(); track path) {
                  <li>
                    <code>{{ path }}</code>
                  </li>
                }
              </ul>
            }
          </div>
        </div>
      </div>

      <footer class="dc-rrc-footer">
        <button type="button" class="dc-rrc-btn" (click)="disconnectRequested.emit()">
          Disconnect &amp; Return Local
        </button>
        <button
          type="button"
          class="dc-rrc-btn-primary"
          autofocus
          [disabled]="reconnecting()"
          (click)="reconnectRequested.emit()"
        >
          {{ reconnecting() ? 'Reconnecting...' : 'Reconnect Now' }}
        </button>
      </footer>
    </dialog>
  `,
  styles: `
    .dc-rrc-dialog {
      width: min(500px, calc(100vw - 32px));
      padding: 0;
      border: 1px solid var(--dc-border-strong);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-elevated);
      color: var(--dc-text-primary);
      box-shadow: var(--dc-shadow-lg);
      overflow: hidden;
    }
    .dc-rrc-dialog[open] {
      display: flex;
      flex-direction: column;
    }
    .dc-rrc-dialog:modal {
      overscroll-behavior: contain;
    }
    .dc-rrc-dialog::backdrop {
      background: var(--dc-backdrop);
      overflow: hidden;
      overscroll-behavior: contain;
    }
    .dc-rrc-header,
    .dc-rrc-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 10px 14px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }
    .dc-rrc-footer {
      border-bottom: 0;
      border-top: 1px solid var(--dc-border-subtle);
      justify-content: flex-end;
    }
    .dc-rrc-title-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .dc-rrc-title-row h2 {
      margin: 0;
      font-size: 13px;
      font-weight: 600;
    }
    .dc-rrc-body {
      padding: 14px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }
    .dc-rrc-lead {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-primary);
    }
    .dc-rrc-reason {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text-secondary);
      overflow-x: auto;
    }
    .dc-rrc-protection {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-default);
      background: var(--dc-bg-surface);
      font-size: 12px;
    }
    .dc-rrc-sub {
      margin: 2px 0 0;
      font-size: 11px;
      color: var(--dc-text-secondary);
    }
    .dc-rrc-paths {
      margin: 6px 0 0;
      padding-left: 16px;
      font-size: 11px;
      color: var(--dc-text-secondary);
    }
    .dc-rrc-btn,
    .dc-rrc-btn-primary {
      font: inherit;
      font-size: 12px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      border: 1px solid var(--dc-border-default);
      background: var(--dc-bg-surface);
      color: var(--dc-text-primary);
      padding: 5px 12px;
    }
    .dc-rrc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-text-on-accent);
    }
    .dc-rrc-btn-primary:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }
  `,
})
export class RemoteReconnectDialogComponent {
  readonly open = input<boolean>(false);
  readonly targetLabel = input<string>('Remote');
  readonly reason = input<string | null>(null);
  readonly protectedDirtyBuffers = input<number>(0);
  readonly dirtyPaths = input<readonly string[]>([]);
  readonly reconnecting = input<boolean>(false);

  readonly reconnectRequested = output<void>();
  readonly disconnectRequested = output<void>();
  readonly closed = output<void>();

  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');

  constructor() {
    effect(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) {
        return;
      }
      if (this.open()) {
        if (!dialog.open) {
          dialog.returnValue = '';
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

  onNativeCancel(event: Event): void {
    event.preventDefault();
    this.closed.emit();
  }

  onNativeClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog) {
      dialog.returnValue = '';
    }
    this.closed.emit();
  }
}
