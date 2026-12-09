import { Injectable, computed, inject, signal } from '@angular/core';
import {
  CrashReportExportResultDto,
  CrashReportPreviewDto,
  CrashReportSubmitResultDto,
  CrashReportSummaryDto,
  RELEASE_TRUST_BACKEND_API,
  ReleaseSettingsDto,
  ReleaseStatusSnapshotDto,
  UnsavedRestartMode,
  UpdateCheckOutcomeDto,
  UpdateInstallOutcomeDto,
  UpdateStageResultDto,
  WebViewCrashInputDto,
} from './release.models';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';

const STABLE_ENDPOINT =
  'https://github.com/krocon/dev-commander/releases/latest/download/latest.json';
const BETA_ENDPOINT = 'https://github.com/krocon/dev-commander/releases/download/beta/latest.json';

const DEFAULT_BROWSER_STATUS: ReleaseStatusSnapshotDto = {
  currentVersion: '1.0.0',
  platformTarget: 'browser-web',
  activeEndpoint: STABLE_ENDPOINT,
  settings: {
    autoUpdateEnabled: true,
    updateChannel: 'stable',
    crashReportingOptIn: false,
    usageTelemetryOptIn: false,
    crashReportEndpoint: null,
  },
  policy: {
    disabled: false,
    source: null,
    reason: null,
  },
};

function scrubBrowserText(raw: string): string {
  return raw
    .replace(/```[\s\S]*?```/g, '[CODE_REDACTED]')
    .replace(/(\/(?:Users|home)\/[A-Za-z0-9._-]+)/g, '<HOME>')
    .replace(/([A-Za-z]:[/\\]Users[/\\][A-Za-z0-9._-]+)/g, '<HOME>')
    .replace(
      /(?:Bearer\s+[A-Za-z0-9._~+/=-]{8,}|sk-(?:proj-|ant-)?[A-Za-z0-9_-]{12,}|ghp_[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16})/gi,
      '[REDACTED]',
    );
}

@Injectable({ providedIn: 'root' })
export class ReleaseTrustService {
  private readonly backend = inject(RELEASE_TRUST_BACKEND_API, { optional: true });
  private readonly registry = inject(WorkbenchServiceRegistry);

  readonly statusSnapshot = signal<ReleaseStatusSnapshotDto>(DEFAULT_BROWSER_STATUS);
  readonly checking = signal<boolean>(false);
  readonly staging = signal<boolean>(false);
  readonly installing = signal<boolean>(false);
  readonly lastCheck = signal<UpdateCheckOutcomeDto | null>(null);
  readonly stagedUpdate = signal<UpdateStageResultDto | null>(null);
  readonly lastInstallOutcome = signal<UpdateInstallOutcomeDto | null>(null);
  readonly errorMessage = signal<string | null>(null);

  readonly crashReports = signal<readonly CrashReportSummaryDto[]>([]);
  readonly selectedCrashPreview = signal<CrashReportPreviewDto | null>(null);
  readonly lastExportResult = signal<CrashReportExportResultDto | null>(null);
  readonly lastSubmitResult = signal<CrashReportSubmitResultDto | null>(null);

  private readonly browserCrashPayloads = new Map<string, string>();
  private browserCrashSeq = 1;

  readonly isPolicyDisabled = computed(
    () => this.statusSnapshot().policy.disabled || this.lastCheck()?.policy.disabled === true,
  );
  readonly policyReason = computed(
    () => this.statusSnapshot().policy.reason ?? this.lastCheck()?.policy.reason ?? null,
  );
  readonly hasAvailableUpdate = computed(() => this.lastCheck()?.status === 'available');

  constructor() {
    this.registry.register('release-trust', this);
  }

  async refreshStatus(): Promise<ReleaseStatusSnapshotDto> {
    if (!this.backend) {
      return this.statusSnapshot();
    }
    try {
      const snap = await this.backend.getSettings();
      this.statusSnapshot.set(snap);
      return snap;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return this.statusSnapshot();
    }
  }

  async saveSettings(next: ReleaseSettingsDto): Promise<ReleaseStatusSnapshotDto> {
    this.errorMessage.set(null);
    if (!this.backend) {
      const updated: ReleaseStatusSnapshotDto = {
        ...this.statusSnapshot(),
        activeEndpoint: next.updateChannel === 'beta' ? BETA_ENDPOINT : STABLE_ENDPOINT,
        settings: { ...next },
      };
      this.statusSnapshot.set(updated);
      return updated;
    }
    const saved = await this.backend.saveSettings(next);
    this.statusSnapshot.set(saved);
    return saved;
  }

  async checkForUpdates(manual: boolean): Promise<UpdateCheckOutcomeDto> {
    this.checking.set(true);
    this.errorMessage.set(null);
    try {
      if (!this.backend) {
        const snap = this.statusSnapshot();
        const outcome: UpdateCheckOutcomeDto = snap.policy.disabled
          ? {
              status: 'disabledByPolicy',
              currentVersion: snap.currentVersion,
              availableVersion: null,
              channel: snap.settings.updateChannel,
              target: snap.platformTarget,
              releaseNotes: '',
              policy: snap.policy,
              message: snap.policy.reason ?? 'Disabled by enterprise policy.',
            }
          : !manual && !snap.settings.autoUpdateEnabled
            ? {
                status: 'disabledBySetting',
                currentVersion: snap.currentVersion,
                availableVersion: null,
                channel: snap.settings.updateChannel,
                target: snap.platformTarget,
                releaseNotes: '',
                policy: snap.policy,
                message: 'Automatic update checks are disabled in Settings.',
              }
            : {
                status: 'upToDate',
                currentVersion: snap.currentVersion,
                availableVersion: null,
                channel: snap.settings.updateChannel,
                target: snap.platformTarget,
                releaseNotes: '',
                policy: snap.policy,
                message: `Dev Commander ${snap.currentVersion} is up to date.`,
              };
        this.lastCheck.set(outcome);
        return outcome;
      }

      const outcome = await this.backend.checkForUpdate(manual);
      this.lastCheck.set(outcome);
      if (outcome.policy.disabled) {
        this.statusSnapshot.update((prev) => ({ ...prev, policy: outcome.policy }));
      }
      return outcome;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      const snap = this.statusSnapshot();
      const errOutcome: UpdateCheckOutcomeDto = {
        status: 'error',
        currentVersion: snap.currentVersion,
        availableVersion: null,
        channel: snap.settings.updateChannel,
        target: snap.platformTarget,
        releaseNotes: '',
        policy: snap.policy,
        message: msg,
      };
      this.lastCheck.set(errOutcome);
      return errOutcome;
    } finally {
      this.checking.set(false);
    }
  }

  async verifyAndStageUpdate(
    manifestOverride?: UpdateCheckOutcomeDto | null,
  ): Promise<UpdateStageResultDto> {
    this.staging.set(true);
    this.errorMessage.set(null);
    this.stagedUpdate.set(null);
    try {
      const targetManifest = manifestOverride ?? this.lastCheck();
      if (!this.backend) {
        throw new Error('Desktop updater backend is unavailable in browser preview mode.');
      }
      const staged = await this.backend.verifyAndStageUpdate(targetManifest);
      this.stagedUpdate.set(staged);
      return staged;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      throw err;
    } finally {
      this.staging.set(false);
    }
  }

  async installAndRestart(
    version: string,
    unsavedMode: UnsavedRestartMode,
  ): Promise<UpdateInstallOutcomeDto> {
    this.installing.set(true);
    this.errorMessage.set(null);
    try {
      if (!this.backend) {
        throw new Error('Desktop updater backend is unavailable in browser preview mode.');
      }
      const outcome = await this.backend.installAndRestart(version, unsavedMode);
      this.lastInstallOutcome.set(outcome);
      return outcome;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      throw err;
    } finally {
      this.installing.set(false);
    }
  }

  async recordWebViewError(input: WebViewCrashInputDto): Promise<CrashReportSummaryDto> {
    if (!this.backend) {
      const id = `crash-${Date.now()}-${this.browserCrashSeq++}`;
      const scrubbedSummary = scrubBrowserText(input.message);
      const scrubbedStack = scrubBrowserText(input.stack);
      const scrubbedContext = scrubBrowserText(input.context);
      const summary: CrashReportSummaryDto = {
        id,
        createdAtMs: Date.now(),
        source: input.source,
        appVersion: this.statusSnapshot().currentVersion,
        summary: scrubbedSummary,
        redactionCount:
          (scrubbedSummary !== input.message ? 1 : 0) +
          (scrubbedStack !== input.stack ? 1 : 0) +
          (scrubbedContext !== input.context ? 1 : 0),
        exported: false,
      };
      this.browserCrashPayloads.set(
        id,
        JSON.stringify(
          {
            ...summary,
            stackTrace: scrubbedStack,
            context: scrubbedContext,
          },
          null,
          2,
        ),
      );
      this.crashReports.update((prev) => [summary, ...prev].slice(0, 50));
      return summary;
    }
    const created = await this.backend.recordWebViewError(input);
    await this.refreshCrashReports();
    return created;
  }

  async refreshCrashReports(): Promise<readonly CrashReportSummaryDto[]> {
    if (!this.backend) {
      return this.crashReports();
    }
    const list = await this.backend.listCrashReports();
    this.crashReports.set(list);
    return list;
  }

  async previewCrashReport(reportId: string): Promise<CrashReportPreviewDto> {
    this.errorMessage.set(null);
    if (!this.backend) {
      const summary = this.crashReports().find((r) => r.id === reportId);
      if (!summary) {
        throw new Error(`Crash report '${reportId}' not found.`);
      }
      const preview: CrashReportPreviewDto = {
        summary,
        scrubbedJson: this.browserCrashPayloads.get(reportId) ?? JSON.stringify(summary, null, 2),
        scrubbedFields: [
          'Home directories (<HOME>)',
          'Workspace paths (<WORKSPACE>)',
          'OS usernames (<USER>)',
          'API keys, tokens & credentials ([REDACTED])',
          'Source code snippets & fenced blocks ([CODE_REDACTED])',
        ],
      };
      this.selectedCrashPreview.set(preview);
      return preview;
    }
    const preview = await this.backend.previewCrashReport(reportId);
    this.selectedCrashPreview.set(preview);
    return preview;
  }

  async exportCrashReport(
    reportId: string,
    useNativeDialog = true,
  ): Promise<CrashReportExportResultDto> {
    this.errorMessage.set(null);
    if (!this.backend) {
      const preview = await this.previewCrashReport(reportId);
      const res: CrashReportExportResultDto = {
        reportId,
        exportPath: `browser-download/${reportId}.json`,
        byteLength: preview.scrubbedJson.length,
        scrubbedJson: preview.scrubbedJson,
      };
      this.lastExportResult.set(res);
      this.crashReports.update((prev) =>
        prev.map((item) => (item.id === reportId ? { ...item, exported: true } : item)),
      );
      return res;
    }
    const res = await this.backend.exportCrashReport(reportId, useNativeDialog);
    this.lastExportResult.set(res);
    await this.refreshCrashReports();
    return res;
  }

  async submitCrashReport(
    reportId: string,
    confirmed: boolean,
  ): Promise<CrashReportSubmitResultDto> {
    this.errorMessage.set(null);
    this.lastSubmitResult.set(null);
    try {
      if (!this.backend) {
        throw new Error('Remote crash report submission requires the desktop runtime.');
      }
      const res = await this.backend.submitCrashReport(reportId, confirmed);
      this.lastSubmitResult.set(res);
      await this.refreshCrashReports();
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      throw err;
    }
  }

  async deleteCrashReport(reportId: string): Promise<boolean> {
    this.errorMessage.set(null);
    if (!this.backend) {
      this.browserCrashPayloads.delete(reportId);
      this.crashReports.update((prev) => prev.filter((r) => r.id !== reportId));
      if (this.selectedCrashPreview()?.summary.id === reportId) {
        this.selectedCrashPreview.set(null);
      }
      return true;
    }
    const deleted = await this.backend.deleteCrashReport(reportId);
    if (this.selectedCrashPreview()?.summary.id === reportId) {
      this.selectedCrashPreview.set(null);
    }
    await this.refreshCrashReports();
    return deleted;
  }
}
