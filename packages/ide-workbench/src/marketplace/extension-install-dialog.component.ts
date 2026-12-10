import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { getExtensionPermissionMeta } from '../extensions/extension-permissions.meta';
import { ExtensionHostService } from '../extensions/extension-host.service';

@Component({
  selector: 'dc-extension-install-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #dialogEl
      id="dc-ext-install-dialog"
      class="ext-install-dialog"
      aria-labelledby="dc-ext-install-dialog-title"
      (cancel)="onNativeCancel($event)"
    >
      @if (host.pendingInstallApproval(); as pending) {
        <header class="dlg-header">
          <div class="dlg-title-row">
            <dc-icon name="shield" [size]="18" />
            <div>
              <h2 id="dc-ext-install-dialog-title" class="dlg-title">
                Install {{ pending.title }}
              </h2>
              <p class="dlg-subtitle">
                {{ pending.extensionId }} · v{{ pending.version }} · by {{ pending.publisher }}
              </p>
            </div>
          </div>
          <button
            type="button"
            class="dlg-close"
            aria-label="Close install dialog"
            (click)="cancel()"
          >
            <dc-icon name="close" [size]="15" />
          </button>
        </header>

        <div class="dlg-body">
          @if (pending.description) {
            <p class="dlg-desc">{{ pending.description }}</p>
          }

          <div class="dlg-badges">
            @if (pending.hasWasm) {
              <span class="dlg-chip dlg-chip-accent">WASM Component (WIT v1)</span>
            }
            @for (summary of pending.contributionsSummary; track summary) {
              <span class="dlg-chip">{{ summary }}</span>
            }
            @if (pending.sha256) {
              <span class="dlg-chip dlg-chip-mono" [title]="pending.sha256">
                SHA-256: {{ pending.sha256.slice(0, 12) }}...
              </span>
            }
          </div>

          @if (pending.vsixReport; as vsix) {
            <section
              class="dlg-section dlg-vsix-box"
              [class.dlg-vsix-warn]="vsix.hasUnexecutedCode"
              aria-label="VSIX compatibility report"
            >
              <h3 class="dlg-section-title">Open VSX / VSIX Compatibility</h3>
              <p class="dlg-vsix-summary">{{ vsix.summary }}</p>
              @if (vsix.adoptedDeclarative.length > 0) {
                <div class="dlg-vsix-group">
                  <span class="dlg-vsix-label">Adopted declarative contributions:</span>
                  <ul class="dlg-list">
                    @for (item of vsix.adoptedDeclarative; track item) {
                      <li>{{ item }}</li>
                    }
                  </ul>
                </div>
              }
              @if (vsix.ignoredCodeParts.length > 0) {
                <div class="dlg-vsix-group">
                  <span class="dlg-vsix-label dlg-vsix-label-warn">
                    Not executed in Dev Commander (JS/TS runtime disabled):
                  </span>
                  <ul class="dlg-list">
                    @for (item of vsix.ignoredCodeParts; track item) {
                      <li>{{ item }}</li>
                    }
                  </ul>
                </div>
              }
            </section>
          }

          <section class="dlg-section" aria-label="Requested permissions">
            <h3 class="dlg-section-title">
              Requested Permissions ({{ pending.permissions.length }})
            </h3>
            @if (pending.permissions.length === 0) {
              <p class="dlg-muted">
                This extension is purely declarative and requests no runtime permissions.
              </p>
            } @else {
              <ul class="perm-list">
                @for (perm of pending.permissions; track perm) {
                  @let meta = permissionMeta(perm);
                  <li class="perm-row" [attr.data-risk]="meta.risk">
                    <div class="perm-head">
                      <span class="perm-label">{{ meta.label }}</span>
                      <span class="perm-risk" [attr.data-risk]="meta.risk">
                        {{ meta.risk }}
                      </span>
                    </div>
                    <p class="perm-desc">{{ meta.description }}</p>
                  </li>
                }
              </ul>
            }
          </section>

          @if (pending.allowedNetworkHosts.length > 0) {
            <section class="dlg-section">
              <h3 class="dlg-section-title">Allowed Network Hosts (SSRF-Guarded)</h3>
              <div class="dlg-badges">
                @for (hostName of pending.allowedNetworkHosts; track hostName) {
                  <span class="dlg-chip dlg-chip-mono">{{ hostName }}</span>
                }
              </div>
            </section>
          }

          @if (pending.allowedProcesses.length > 0) {
            <section class="dlg-section">
              <h3 class="dlg-section-title">Allowed Binaries (Trusted Workspaces Only)</h3>
              <div class="dlg-badges">
                @for (bin of pending.allowedProcesses; track bin) {
                  <span class="dlg-chip dlg-chip-mono">{{ bin }}</span>
                }
              </div>
            </section>
          }

          @if (host.lastError(); as err) {
            <p class="dlg-error" role="alert">{{ err }}</p>
          }
        </div>

        <footer class="dlg-footer">
          <button
            type="button"
            class="dlg-btn dlg-btn-secondary"
            autofocus
            [disabled]="host.busy()"
            (click)="cancel()"
          >
            Cancel
          </button>
          <button
            id="dc-ext-confirm-install-btn"
            type="button"
            class="dlg-btn dlg-btn-primary"
            [disabled]="host.busy()"
            (click)="approveAndInstall()"
          >
            {{ host.busy() ? 'Installing...' : 'Approve Permissions & Install' }}
          </button>
        </footer>
      }
    </dialog>
  `,
  styles: [
    `
      .ext-install-dialog {
        width: min(560px, calc(100vw - 32px));
        max-height: min(82vh, 720px);
        padding: 0;
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-md);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        box-shadow: var(--dc-shadow-popover);
        overflow: hidden;
        font-family: var(--dc-font-ui);
      }
      .ext-install-dialog:modal {
        display: flex;
        flex-direction: column;
        overscroll-behavior: contain;
      }
      .ext-install-dialog::backdrop {
        background: var(--dc-backdrop);
        overscroll-behavior: contain;
      }
      .dlg-header {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 12px;
        padding: 14px 16px;
        border-bottom: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }
      .dlg-title-row {
        display: flex;
        align-items: flex-start;
        gap: 10px;
      }
      .dlg-title {
        margin: 0;
        font-size: 14px;
        font-weight: 600;
        color: var(--dc-text);
      }
      .dlg-subtitle {
        margin: 2px 0 0;
        font-size: 12px;
        color: var(--dc-text-muted);
        font-family: var(--dc-font-mono);
      }
      .dlg-close {
        border: 0;
        background: transparent;
        color: var(--dc-text-muted);
        cursor: pointer;
        padding: 4px;
        border-radius: var(--dc-radius-sm);
      }
      .dlg-close:hover {
        background: var(--dc-bg-hover);
        color: var(--dc-text);
      }
      .dlg-body {
        padding: 14px 16px;
        overflow-y: auto;
        display: flex;
        flex-direction: column;
        gap: 12px;
      }
      .dlg-desc {
        margin: 0;
        font-size: 13px;
        line-height: 1.45;
        color: var(--dc-text);
      }
      .dlg-badges {
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
      }
      .dlg-chip {
        font-size: 11px;
        padding: 2px 8px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-control);
        color: var(--dc-text);
        border: 1px solid var(--dc-border-subtle);
      }
      .dlg-chip-accent {
        background: var(--dc-accent-subtle);
        color: var(--dc-accent);
        border-color: var(--dc-accent);
        font-weight: 600;
      }
      .dlg-chip-mono {
        font-family: var(--dc-font-mono);
      }
      .dlg-section {
        display: flex;
        flex-direction: column;
        gap: 6px;
      }
      .dlg-section-title {
        margin: 0;
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }
      .dlg-muted {
        margin: 0;
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .dlg-vsix-box {
        padding: 10px 12px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface-alt);
      }
      .dlg-vsix-warn {
        border-color: var(--dc-warning);
      }
      .dlg-vsix-summary {
        margin: 0;
        font-size: 12px;
        color: var(--dc-text);
      }
      .dlg-vsix-group {
        display: flex;
        flex-direction: column;
        gap: 3px;
      }
      .dlg-vsix-label {
        font-size: 11px;
        font-weight: 600;
        color: var(--dc-success);
      }
      .dlg-vsix-label-warn {
        color: var(--dc-warning);
      }
      .dlg-list {
        margin: 0;
        padding-left: 16px;
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .perm-list {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 6px;
      }
      .perm-row {
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }
      .perm-head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }
      .perm-label {
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }
      .perm-risk {
        font-size: 10px;
        font-weight: 600;
        text-transform: uppercase;
        padding: 1px 6px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-control);
        color: var(--dc-text-muted);
      }
      .perm-risk[data-risk='elevated'] {
        color: var(--dc-warning);
      }
      .perm-risk[data-risk='high'] {
        color: var(--dc-danger);
      }
      .perm-desc {
        margin: 3px 0 0;
        font-size: 11px;
        color: var(--dc-text-muted);
      }
      .dlg-error {
        margin: 0;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-danger);
        color: var(--dc-danger);
        font-size: 12px;
      }
      .dlg-footer {
        display: flex;
        justify-content: flex-end;
        gap: 8px;
        padding: 12px 16px;
        border-top: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }
      .dlg-btn {
        font-size: 12px;
        font-weight: 600;
        padding: 6px 14px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        cursor: pointer;
      }
      .dlg-btn:focus-visible {
        outline: none;
        box-shadow: var(--dc-focus-ring);
      }
      .dlg-btn:disabled {
        opacity: 0.6;
        cursor: not-allowed;
      }
      .dlg-btn-secondary {
        background: var(--dc-bg-control);
        color: var(--dc-text);
      }
      .dlg-btn-secondary:hover:not(:disabled) {
        background: var(--dc-bg-control-hover);
      }
      .dlg-btn-primary {
        background: var(--dc-accent);
        color: var(--dc-accent-fg);
        border-color: var(--dc-accent);
      }
    `,
  ],
})
export class ExtensionInstallDialogComponent {
  protected readonly host = inject(ExtensionHostService);
  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');

  constructor() {
    effect(() => {
      const pending = this.host.pendingInstallApproval();
      const el = this.dialogRef()?.nativeElement;
      if (!el) {
        return;
      }
      if (pending && !el.open) {
        el.showModal();
      } else if (!pending && el.open) {
        el.close();
      }
    });
  }

  protected permissionMeta = getExtensionPermissionMeta;

  protected onNativeCancel(event: Event): void {
    event.preventDefault();
    this.cancel();
  }

  protected cancel(): void {
    this.host.cancelInstallApproval();
  }

  protected async approveAndInstall(): Promise<void> {
    const pending = this.host.pendingInstallApproval();
    if (!pending) {
      return;
    }
    await this.host.confirmPendingInstall(pending.permissions);
  }
}
