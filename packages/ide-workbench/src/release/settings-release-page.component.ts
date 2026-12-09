import { Component, OnInit, computed, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { ReleaseTrustService } from './release-trust.service';
import { UpdateChannel } from './release.models';

@Component({
  selector: 'dc-settings-release-page',
  imports: [DcIconComponent],
  template: `
    <div class="dc-rel-page" data-testid="dc-settings-release-page">
      <section class="dc-rel-section" aria-labelledby="dc-rel-updates-heading">
        <h3 id="dc-rel-updates-heading" class="dc-rel-heading">Auto-Updater</h3>

        @if (service.isPolicyDisabled()) {
          <div
            class="dc-rel-banner dc-rel-banner-warn"
            role="alert"
            data-testid="dc-updater-policy-banner"
          >
            <dc-icon name="shield-alert" [size]="15" tone="warning" />
            <div>
              <strong>Disabled by enterprise policy</strong>
              <p>
                {{
                  service.policyReason() ||
                    'Auto-updates are disabled by organization policy (DC_DISABLE_AUTO_UPDATER or policy.json).'
                }}
              </p>
            </div>
          </div>
        }

        <div class="dc-rel-row">
          <label class="dc-rel-check">
            <input
              type="checkbox"
              data-testid="dc-setting-auto-update-enabled"
              [checked]="effectiveAutoUpdate()"
              [disabled]="service.isPolicyDisabled()"
              (change)="onAutoUpdateToggle($event)"
            />
            <span>Automatically check for signed updates on startup</span>
          </label>
        </div>

        <div class="dc-rel-field">
          <label for="dc-update-channel-select">Update Channel</label>
          <select
            id="dc-update-channel-select"
            class="dc-rel-select"
            data-testid="dc-setting-update-channel"
            [value]="settings().updateChannel"
            [disabled]="service.isPolicyDisabled()"
            (change)="onChannelChange($event)"
          >
            <option value="stable">Stable (GitHub Releases latest)</option>
            <option value="beta">Beta (GitHub Releases prerelease)</option>
          </select>
        </div>

        <div class="dc-rel-meta">
          <span
            >Installed: <strong>v{{ snapshot().currentVersion }}</strong></span
          >
          <span
            >Target: <code>{{ snapshot().platformTarget }}</code></span
          >
          <span
            >Endpoint: <code>{{ snapshot().activeEndpoint }}</code></span
          >
        </div>

        <div class="dc-rel-actions">
          <button
            type="button"
            class="dc-rel-btn dc-rel-btn-primary"
            data-testid="dc-settings-check-updates-btn"
            [disabled]="service.isPolicyDisabled() || service.checking()"
            (click)="onCheckNow()"
          >
            {{ service.checking() ? 'Checking...' : 'Check for Updates Now' }}
          </button>
          @if (service.lastCheck(); as chk) {
            <span class="dc-rel-status" role="status" aria-live="polite">
              {{ chk.message }}
            </span>
          }
        </div>
      </section>

      <section class="dc-rel-section" aria-labelledby="dc-rel-privacy-heading">
        <h3 id="dc-rel-privacy-heading" class="dc-rel-heading">Crash Reports &amp; Privacy</h3>
        <p class="dc-rel-copy">
          Dev Commander collects <strong>zero usage telemetry by default</strong>. Local crash
          reports automatically scrub home directories (<code>&lt;HOME&gt;</code>), workspace paths
          (<code>&lt;WORKSPACE&gt;</code>), usernames (<code>&lt;USER&gt;</code>), API keys/secrets
          (<code>[REDACTED]</code>), and code snippets (<code>[CODE_REDACTED]</code>). See
          <code>PRIVACY.md</code>.
        </p>

        <div class="dc-rel-row">
          <label class="dc-rel-check">
            <input
              type="checkbox"
              data-testid="dc-setting-crash-opt-in"
              [checked]="settings().crashReportingOptIn"
              (change)="onCrashOptInToggle($event)"
            />
            <span>
              Enable opt-in crash report submission (always previews exact redacted content first)
            </span>
          </label>
        </div>

        <div class="dc-rel-field">
          <label for="dc-crash-endpoint-input">Optional HTTPS Crash Report Endpoint</label>
          <input
            id="dc-crash-endpoint-input"
            type="url"
            class="dc-rel-input"
            data-testid="dc-setting-crash-endpoint"
            placeholder="https://... (leave empty for local Export Report as File only)"
            [value]="settings().crashReportEndpoint ?? ''"
            (change)="onCrashEndpointChange($event)"
          />
        </div>
        @if (!settings().crashReportEndpoint) {
          <p class="dc-rel-copy" data-testid="dc-crash-endpoint-hint">
            No remote crash server configured &mdash; use <strong>Export Report as File</strong>.
          </p>
        }

        <div class="dc-rel-row">
          <label class="dc-rel-check">
            <input
              type="checkbox"
              data-testid="dc-setting-telemetry-opt-in"
              [checked]="settings().usageTelemetryOptIn"
              (change)="onTelemetryOptInToggle($event)"
            />
            <span>Allow opt-in anonymous usage telemetry (default: off)</span>
          </label>
        </div>

        <div class="dc-rel-crash-header">
          <strong>Local Scrubbed Crash Reports ({{ service.crashReports().length }})</strong>
          <button type="button" class="dc-rel-btn" (click)="service.refreshCrashReports()">
            Refresh
          </button>
        </div>

        @if (service.crashReports().length === 0) {
          <p class="dc-rel-empty" role="status">No local crash reports recorded.</p>
        } @else {
          <ul class="dc-rel-crash-list" data-testid="dc-crash-reports-list">
            @for (report of service.crashReports(); track report.id) {
              <li class="dc-rel-crash-item" [attr.data-report-id]="report.id">
                <div class="dc-rel-crash-info">
                  <div class="dc-rel-crash-title">
                    <span class="dc-rel-pill">{{ report.source }}</span>
                    <strong>{{ report.id }}</strong>
                    <span class="dc-rel-muted">({{ report.redactionCount }} redactions)</span>
                    @if (report.exported) {
                      <span class="dc-rel-pill dc-rel-pill-ok">Exported</span>
                    }
                  </div>
                  <div class="dc-rel-crash-summary">{{ report.summary }}</div>
                </div>
                <div class="dc-rel-crash-btns">
                  <button
                    type="button"
                    class="dc-rel-btn"
                    [attr.data-testid]="'dc-crash-preview-btn-' + report.id"
                    (click)="service.previewCrashReport(report.id)"
                  >
                    Preview
                  </button>
                  <button
                    type="button"
                    class="dc-rel-btn dc-rel-btn-primary"
                    [attr.data-testid]="'dc-crash-export-btn-' + report.id"
                    (click)="onExportReport(report.id)"
                  >
                    Export Report as File
                  </button>
                  <button
                    type="button"
                    class="dc-rel-btn"
                    (click)="service.deleteCrashReport(report.id)"
                  >
                    Delete
                  </button>
                </div>
              </li>
            }
          </ul>
        }

        @if (service.selectedCrashPreview(); as preview) {
          <div class="dc-rel-preview" data-testid="dc-crash-preview-pane">
            <div class="dc-rel-preview-header">
              <strong>Redacted Crash Report Preview: {{ preview.summary.id }}</strong>
              <div class="dc-rel-crash-btns">
                <button
                  type="button"
                  class="dc-rel-btn dc-rel-btn-primary"
                  data-testid="dc-crash-preview-export-btn"
                  (click)="onExportReport(preview.summary.id)"
                >
                  Export Report as File
                </button>
                @if (settings().crashReportingOptIn && settings().crashReportEndpoint) {
                  <button
                    type="button"
                    class="dc-rel-btn dc-rel-btn-primary"
                    data-testid="dc-crash-preview-submit-btn"
                    (click)="onSubmitReport(preview.summary.id)"
                  >
                    Submit Scrubbed Report
                  </button>
                }
              </div>
            </div>
            <div class="dc-rel-scrub-tags">
              @for (field of preview.scrubbedFields; track field) {
                <span class="dc-rel-pill">{{ field }}</span>
              }
            </div>
            <pre class="dc-rel-json" data-testid="dc-crash-preview-json">{{
              preview.scrubbedJson
            }}</pre>
          </div>
        }

        @if (service.lastSubmitResult(); as submitted) {
          <div
            class="dc-rel-banner dc-rel-banner-ok"
            role="status"
            data-testid="dc-crash-submit-status"
          >
            <dc-icon name="check" [size]="14" tone="success" />
            <span>
              Submitted scrubbed report <code>{{ submitted.reportId }}</code> to
              <code>{{ submitted.endpoint }}</code> (HTTP {{ submitted.httpStatus }}).
            </span>
          </div>
        }

        @if (service.lastExportResult(); as exported) {
          <div
            class="dc-rel-banner dc-rel-banner-ok"
            role="status"
            data-testid="dc-crash-export-status"
          >
            <dc-icon name="check" [size]="14" tone="success" />
            <span>
              Exported scrubbed report <code>{{ exported.reportId }}</code> to
              <code>{{ exported.exportPath }}</code> ({{ exported.byteLength }} bytes).
            </span>
          </div>
        }
      </section>
    </div>
  `,
  styles: [
    `
      .dc-rel-page {
        display: flex;
        flex-direction: column;
        gap: 20px;
        color: var(--dc-text);
        font-size: 13px;
      }
      .dc-rel-section {
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding-bottom: 16px;
        border-bottom: 1px solid var(--dc-border-subtle);
      }
      .dc-rel-heading {
        margin: 0;
        font-size: 14px;
        font-weight: 600;
      }
      .dc-rel-copy,
      .dc-rel-empty {
        margin: 0;
        color: var(--dc-text-muted);
        line-height: 1.45;
      }
      .dc-rel-banner {
        display: flex;
        align-items: flex-start;
        gap: 10px;
        padding: 10px 12px;
        border-radius: var(--dc-radius-sm, 4px);
        background: var(--dc-bg-surface-alt);
        border: 1px solid var(--dc-border-subtle);
      }
      .dc-rel-banner p {
        margin: 4px 0 0;
        color: var(--dc-text-muted);
      }
      .dc-rel-banner-warn {
        border-color: var(--dc-warning);
      }
      .dc-rel-banner-ok {
        border-color: var(--dc-success);
      }
      .dc-rel-row,
      .dc-rel-actions,
      .dc-rel-crash-header,
      .dc-rel-preview-header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: 10px;
      }
      .dc-rel-check {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        cursor: pointer;
      }
      .dc-rel-field {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 12px;
      }
      .dc-rel-select,
      .dc-rel-input {
        padding: 4px 8px;
        border-radius: var(--dc-radius-sm, 4px);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
      }
      .dc-rel-input {
        flex: 1 1 260px;
        min-width: 220px;
      }
      .dc-rel-meta {
        display: flex;
        flex-wrap: wrap;
        gap: 12px;
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .dc-rel-status {
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .dc-rel-btn {
        padding: 5px 10px;
        border-radius: var(--dc-radius-sm, 4px);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface-alt);
        color: var(--dc-text);
        font-size: 12px;
        cursor: pointer;
      }
      .dc-rel-btn:hover:not(:disabled) {
        background: var(--dc-bg-hover);
      }
      .dc-rel-btn:disabled {
        opacity: 0.55;
        cursor: not-allowed;
      }
      .dc-rel-btn-primary {
        background: var(--dc-accent);
        border-color: var(--dc-accent);
        color: var(--dc-accent-fg);
      }
      .dc-rel-crash-list {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 8px;
      }
      .dc-rel-crash-item {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 10px;
        flex-wrap: wrap;
        padding: 8px 10px;
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm, 4px);
        background: var(--dc-bg-surface);
      }
      .dc-rel-crash-info {
        min-width: 0;
        flex: 1;
      }
      .dc-rel-crash-title {
        display: flex;
        align-items: center;
        gap: 6px;
        flex-wrap: wrap;
        font-size: 12px;
      }
      .dc-rel-crash-summary {
        margin-top: 4px;
        font-family: var(--dc-font-mono);
        font-size: 12px;
        color: var(--dc-text-muted);
        word-break: break-word;
      }
      .dc-rel-crash-btns,
      .dc-rel-scrub-tags {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
      }
      .dc-rel-pill {
        display: inline-block;
        padding: 1px 6px;
        border-radius: var(--dc-radius-sm, 4px);
        background: var(--dc-bg-surface-alt);
        border: 1px solid var(--dc-border-subtle);
        font-size: 11px;
      }
      .dc-rel-pill-ok {
        border-color: var(--dc-success);
        color: var(--dc-success);
      }
      .dc-rel-muted {
        color: var(--dc-text-muted);
      }
      .dc-rel-preview {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 10px;
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm, 4px);
        background: var(--dc-bg-surface);
      }
      .dc-rel-json {
        margin: 0;
        max-height: 240px;
        overflow: auto;
        font-family: var(--dc-font-mono);
        font-size: 11.5px;
        line-height: 1.45;
        white-space: pre-wrap;
      }
    `,
  ],
})
export class SettingsReleasePageComponent implements OnInit {
  readonly service = inject(ReleaseTrustService);

  readonly snapshot = computed(() => this.service.statusSnapshot());
  readonly settings = computed(() => this.service.statusSnapshot().settings);
  readonly effectiveAutoUpdate = computed(
    () => !this.service.isPolicyDisabled() && this.settings().autoUpdateEnabled,
  );

  ngOnInit(): void {
    void this.service.refreshStatus();
    void this.service.refreshCrashReports();
  }

  onAutoUpdateToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.service.saveSettings({ ...this.settings(), autoUpdateEnabled: checked });
  }

  onChannelChange(event: Event): void {
    const channel = (event.target as HTMLSelectElement).value as UpdateChannel;
    void this.service.saveSettings({ ...this.settings(), updateChannel: channel });
  }

  onCrashOptInToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.service.saveSettings({ ...this.settings(), crashReportingOptIn: checked });
  }

  onTelemetryOptInToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.service.saveSettings({ ...this.settings(), usageTelemetryOptIn: checked });
  }

  onCheckNow(): void {
    void this.service.checkForUpdates(true);
  }

  onCrashEndpointChange(event: Event): void {
    const raw = (event.target as HTMLInputElement).value.trim();
    const crashReportEndpoint = raw.startsWith('https://') ? raw : null;
    void this.service.saveSettings({ ...this.settings(), crashReportEndpoint });
  }

  onExportReport(reportId: string): void {
    void this.service.exportCrashReport(reportId, true).catch(() => undefined);
  }

  onSubmitReport(reportId: string): void {
    void this.service.submitCrashReport(reportId, true).catch(() => undefined);
  }
}
