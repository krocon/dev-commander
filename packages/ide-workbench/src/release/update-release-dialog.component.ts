import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { ReleaseTrustService } from './release-trust.service';
import { UnsavedRestartMode } from './release.models';

export interface DirtyBufferSummary {
  readonly id: string;
  readonly label: string;
}

@Component({
  selector: 'dc-update-release-dialog',
  imports: [DcIconComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Software Update"
      width="min(calc(92vw / var(--dc-ui-zoom, 1)), 600px)"
      [lightDismiss]="false"
      (closed)="onLater()"
    >
      <div class="dc-upd-body" data-testid="dc-update-dialog-body">
        @if (service.isPolicyDisabled()) {
          <div
            class="dc-upd-alert dc-upd-alert-warn"
            role="alert"
            data-testid="dc-upd-policy-alert"
          >
            <dc-icon name="shield-alert" [size]="15" tone="warning" />
            <div>
              <strong>Disabled by enterprise policy</strong>
              <p>
                {{ service.policyReason() || 'Auto-updates are disabled by organization policy.' }}
              </p>
            </div>
          </div>
        } @else {
          <div class="dc-upd-header-row">
            <div class="dc-upd-versions">
              <span class="dc-upd-chip">Current: v{{ currentVersion() }}</span>
              @if (availableVersion(); as nextVer) {
                <span aria-hidden="true">-&gt;</span>
                <span class="dc-upd-chip dc-upd-chip-accent" data-testid="dc-upd-available-version">
                  Available: v{{ nextVer }}
                </span>
              }
            </div>
            <span class="dc-upd-chip" data-testid="dc-upd-channel-badge">
              Channel: {{ channel() }}
            </span>
          </div>

          @if (service.lastCheck(); as check) {
            <p
              class="dc-upd-status"
              role="status"
              aria-live="polite"
              data-testid="dc-upd-status-text"
            >
              {{ check.message }}
            </p>
            @if (check.releaseNotes) {
              <section class="dc-upd-notes-section" aria-label="Release notes">
                <h3 class="dc-upd-section-title">Release Notes</h3>
                <pre class="dc-upd-notes" data-testid="dc-upd-release-notes">{{
                  check.releaseNotes
                }}</pre>
              </section>
            }
          } @else {
            <p class="dc-upd-status" role="status" aria-live="polite">
              Check GitHub Releases for signed Dev Commander updates.
            </p>
          }

          @if (service.stagedUpdate(); as staged) {
            <div
              class="dc-upd-alert dc-upd-alert-ok"
              role="status"
              data-testid="dc-upd-verified-banner"
            >
              <dc-icon name="check" [size]="14" tone="success" />
              <div>
                <strong>Cryptographic signature verified (Minisign / Ed25519)</strong>
                <p>
                  Version v{{ staged.version }} ({{ staged.byteLength }} bytes, SHA-256
                  <code>{{ staged.sha256.slice(0, 16) }}...</code>) is ready to install.
                </p>
              </div>
            </div>
          }

          @if (service.errorMessage(); as err) {
            <div
              class="dc-upd-alert dc-upd-alert-err"
              role="alert"
              data-testid="dc-upd-error-banner"
            >
              <dc-icon name="shield-alert" [size]="15" tone="danger" />
              <div>
                <strong>Update verification error</strong>
                <p>{{ err }}</p>
              </div>
            </div>
          }

          @if (dirtyConfirmOpen()) {
            <div
              class="dc-upd-alert dc-upd-alert-warn"
              role="alertdialog"
              aria-label="Unsaved changes confirmation before restart"
              data-testid="dc-update-dirty-guard"
            >
              <dc-icon name="shield-alert" [size]="16" tone="warning" />
              <div class="dc-upd-dirty-content">
                <strong>Unsaved changes detected ({{ dirtyBuffers().length }} file(s))</strong>
                <p>
                  Dev Commander never restarts automatically with unsaved edits. Save all files or
                  write a Hot-Exit recovery snapshot before restarting:
                </p>
                <ul class="dc-upd-dirty-list">
                  @for (buf of dirtyBuffers(); track buf.id) {
                    <li>{{ buf.label }}</li>
                  }
                </ul>
                <div class="dc-upd-dirty-actions">
                  <button
                    type="button"
                    class="dc-upd-btn"
                    data-testid="dc-update-dirty-cancel"
                    (click)="dirtyConfirmOpen.set(false)"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    class="dc-upd-btn"
                    data-testid="dc-update-dirty-hot-exit"
                    [disabled]="service.installing()"
                    (click)="confirmRestartWithMode('hotExitSnapshot')"
                  >
                    Save Hot-Exit Snapshot &amp; Restart
                  </button>
                  <button
                    type="button"
                    class="dc-upd-btn dc-upd-btn-primary"
                    data-testid="dc-update-dirty-save-all"
                    [disabled]="service.installing()"
                    (click)="onSaveAllAndRestart()"
                  >
                    Save All &amp; Restart
                  </button>
                </div>
              </div>
            </div>
          }
        }
      </div>

      <div dcModalFooter class="dc-upd-footer">
        <button
          type="button"
          class="dc-upd-btn"
          data-testid="dc-update-later-btn"
          (click)="onLater()"
        >
          Later
        </button>

        @if (!service.isPolicyDisabled()) {
          <button
            type="button"
            class="dc-upd-btn"
            data-testid="dc-update-check-btn"
            [disabled]="service.checking()"
            (click)="onCheckNow()"
          >
            {{ service.checking() ? 'Checking...' : 'Check Again' }}
          </button>

          @if (availableVersion() && !service.stagedUpdate()) {
            <button
              type="button"
              class="dc-upd-btn dc-upd-btn-primary"
              data-testid="dc-update-verify-btn"
              [disabled]="service.staging()"
              (click)="onVerifyAndDownload()"
            >
              {{ service.staging() ? 'Verifying Signature...' : 'Download & Verify' }}
            </button>
          }

          @if (service.stagedUpdate()) {
            <button
              type="button"
              class="dc-upd-btn dc-upd-btn-primary"
              data-testid="dc-update-restart-btn"
              [disabled]="service.installing()"
              (click)="onRestartNowClick()"
            >
              {{ service.installing() ? 'Installing...' : 'Restart Now' }}
            </button>
          }
        }
      </div>
    </dc-modal-dialog>
  `,
  styles: [
    `
      .dc-upd-body {
        display: flex;
        flex-direction: column;
        gap: 12px;
        color: var(--dc-text-primary);
        font-size: 13px;
      }
      .dc-upd-header-row {
        display: flex;
        justify-content: space-between;
        align-items: center;
        flex-wrap: wrap;
        gap: 8px;
      }
      .dc-upd-versions {
        display: flex;
        align-items: center;
        gap: 8px;
      }
      .dc-upd-chip {
        display: inline-flex;
        align-items: center;
        padding: 2px 8px;
        border-radius: var(--dc-radius-sm, 4px);
        background: var(--dc-bg-elevated);
        border: 1px solid var(--dc-border-subtle);
        font-size: 12px;
        font-weight: 500;
      }
      .dc-upd-chip-accent {
        border-color: var(--dc-accent);
        color: var(--dc-accent);
      }
      .dc-upd-status {
        margin: 0;
        color: var(--dc-text-secondary);
      }
      .dc-upd-section-title {
        margin: 0 0 6px;
        font-size: 12px;
        font-weight: 600;
        text-transform: uppercase;
        letter-spacing: 0.03em;
        color: var(--dc-text-muted);
      }
      .dc-upd-notes {
        margin: 0;
        padding: 10px 12px;
        max-height: 220px;
        overflow: auto;
        white-space: pre-wrap;
        font-family: var(--dc-font-mono);
        font-size: 12px;
        line-height: 1.45;
        background: var(--dc-bg-surface);
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm, 4px);
      }
      .dc-upd-alert {
        display: flex;
        align-items: flex-start;
        gap: 10px;
        padding: 10px 12px;
        border-radius: var(--dc-radius-sm, 4px);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-elevated);
      }
      .dc-upd-alert p {
        margin: 4px 0 0;
        color: var(--dc-text-secondary);
      }
      .dc-upd-alert-warn {
        border-color: var(--dc-warning);
      }
      .dc-upd-alert-err {
        border-color: var(--dc-danger);
      }
      .dc-upd-alert-ok {
        border-color: var(--dc-success);
      }
      .dc-upd-dirty-content {
        flex: 1;
        min-width: 0;
      }
      .dc-upd-dirty-list {
        margin: 6px 0 10px;
        padding-left: 18px;
        font-family: var(--dc-font-mono);
        font-size: 12px;
      }
      .dc-upd-dirty-actions,
      .dc-upd-footer {
        display: flex;
        justify-content: flex-end;
        flex-wrap: wrap;
        gap: 8px;
      }
      .dc-upd-btn {
        padding: 6px 12px;
        border-radius: var(--dc-radius-sm, 4px);
        border: 1px solid var(--dc-border-default);
        background: var(--dc-bg-elevated);
        color: var(--dc-text-primary);
        font-size: 12px;
        cursor: pointer;
      }
      .dc-upd-btn:hover:not(:disabled) {
        background: var(--dc-bg-hover);
      }
      .dc-upd-btn:disabled {
        opacity: 0.55;
        cursor: not-allowed;
      }
      .dc-upd-btn-primary {
        background: var(--dc-accent);
        border-color: var(--dc-accent);
        color: var(--dc-text-on-accent);
      }
      .dc-upd-btn-primary:hover:not(:disabled) {
        opacity: 0.92;
      }
    `,
  ],
})
export class UpdateReleaseDialogComponent {
  readonly service = inject(ReleaseTrustService);

  readonly open = input<boolean>(false);
  readonly dirtyBuffers = input<readonly DirtyBufferSummary[]>([]);
  readonly saveAllBeforeRestart = input<(() => Promise<void>) | null>(null);
  readonly closed = output<void>();

  readonly dirtyConfirmOpen = signal<boolean>(false);

  readonly currentVersion = computed(
    () => this.service.lastCheck()?.currentVersion ?? this.service.statusSnapshot().currentVersion,
  );
  readonly availableVersion = computed(() =>
    this.service.lastCheck()?.status === 'available'
      ? (this.service.lastCheck()?.availableVersion ?? null)
      : null,
  );
  readonly channel = computed(
    () => this.service.lastCheck()?.channel ?? this.service.statusSnapshot().settings.updateChannel,
  );

  constructor() {
    effect(() => {
      if (this.open()) {
        this.dirtyConfirmOpen.set(false);
        void this.service.refreshStatus();
      }
    });
  }

  onLater(): void {
    this.dirtyConfirmOpen.set(false);
    this.closed.emit();
  }

  async onCheckNow(): Promise<void> {
    this.dirtyConfirmOpen.set(false);
    await this.service.checkForUpdates(true);
  }

  async onVerifyAndDownload(): Promise<void> {
    this.dirtyConfirmOpen.set(false);
    try {
      await this.service.verifyAndStageUpdate();
    } catch {
      // Error signal is surfaced in the alert banner.
    }
  }

  onRestartNowClick(): void {
    const staged = this.service.stagedUpdate();
    if (!staged) return;
    if (this.dirtyBuffers().length > 0 || staged.hasUnsavedChanges) {
      this.dirtyConfirmOpen.set(true);
      return;
    }
    void this.confirmRestartWithMode('abortIfDirty');
  }

  async onSaveAllAndRestart(): Promise<void> {
    const saver = this.saveAllBeforeRestart();
    if (saver) {
      await saver();
    }
    await this.confirmRestartWithMode('savedAll');
  }

  async confirmRestartWithMode(mode: UnsavedRestartMode): Promise<void> {
    const staged = this.service.stagedUpdate();
    if (!staged) return;
    try {
      await this.service.installAndRestart(staged.version, mode);
      this.dirtyConfirmOpen.set(false);
    } catch {
      // Error surfaced via service.errorMessage()
    }
  }
}
