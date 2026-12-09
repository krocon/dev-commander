import { InjectionToken } from '@angular/core';

export type UpdateChannel = 'stable' | 'beta';

export type UpdaterPolicySource = 'environment' | 'policyFile';

export interface UpdaterPolicyStatusDto {
  readonly disabled: boolean;
  readonly source?: UpdaterPolicySource | null;
  readonly reason?: string | null;
}

export interface ReleaseSettingsDto {
  readonly autoUpdateEnabled: boolean;
  readonly updateChannel: UpdateChannel;
  readonly crashReportingOptIn: boolean;
  readonly usageTelemetryOptIn: boolean;
  readonly crashReportEndpoint?: string | null;
}

export interface ReleaseStatusSnapshotDto {
  readonly currentVersion: string;
  readonly platformTarget: string;
  readonly activeEndpoint: string;
  readonly settings: ReleaseSettingsDto;
  readonly policy: UpdaterPolicyStatusDto;
}

export type UpdateCheckStatus =
  'available' | 'upToDate' | 'disabledByPolicy' | 'disabledBySetting' | 'error';

export interface UpdateCheckOutcomeDto {
  readonly status: UpdateCheckStatus;
  readonly currentVersion: string;
  readonly availableVersion?: string | null;
  readonly channel: UpdateChannel;
  readonly target: string;
  readonly releaseNotes: string;
  readonly pubDate?: string | null;
  readonly downloadUrl?: string | null;
  readonly signature?: string | null;
  readonly policy: UpdaterPolicyStatusDto;
  readonly message: string;
}

export interface UpdateStageResultDto {
  readonly version: string;
  readonly verified: boolean;
  readonly sha256: string;
  readonly byteLength: number;
  readonly hasUnsavedChanges: boolean;
  readonly message: string;
}

export type UnsavedRestartMode =
  'abortIfDirty' | 'hotExitSnapshot' | 'discardConfirmed' | 'savedAll';

export interface UpdateInstallOutcomeDto {
  readonly installed: boolean;
  readonly restarted: boolean;
  readonly hotExitSavedCount: number;
  readonly version: string;
  readonly message: string;
}

export type CrashReportSource =
  'rustPanic' | 'webViewError' | 'unhandledRejection' | 'backendError';

export interface WebViewCrashInputDto {
  readonly source: CrashReportSource;
  readonly message: string;
  readonly stack: string;
  readonly context: string;
}

export interface CrashReportSummaryDto {
  readonly id: string;
  readonly createdAtMs: number;
  readonly source: CrashReportSource;
  readonly appVersion: string;
  readonly summary: string;
  readonly redactionCount: number;
  readonly exported: boolean;
}

export interface CrashReportPreviewDto {
  readonly summary: CrashReportSummaryDto;
  readonly scrubbedJson: string;
  readonly scrubbedFields: readonly string[];
}

export interface CrashReportExportResultDto {
  readonly reportId: string;
  readonly exportPath: string;
  readonly byteLength: number;
  readonly scrubbedJson: string;
}

export interface CrashReportSubmitResultDto {
  readonly reportId: string;
  readonly endpoint: string;
  readonly httpStatus: number;
  readonly byteLength: number;
  readonly scrubbedJson: string;
}

export interface ReleaseTrustBackendApi {
  getSettings(): Promise<ReleaseStatusSnapshotDto>;
  saveSettings(settings: ReleaseSettingsDto): Promise<ReleaseStatusSnapshotDto>;
  checkForUpdate(manual: boolean): Promise<UpdateCheckOutcomeDto>;
  verifyAndStageUpdate(manifest?: UpdateCheckOutcomeDto | null): Promise<UpdateStageResultDto>;
  installAndRestart(
    version: string,
    unsavedMode: UnsavedRestartMode,
  ): Promise<UpdateInstallOutcomeDto>;
  recordWebViewError(input: WebViewCrashInputDto): Promise<CrashReportSummaryDto>;
  listCrashReports(): Promise<readonly CrashReportSummaryDto[]>;
  previewCrashReport(reportId: string): Promise<CrashReportPreviewDto>;
  exportCrashReport(
    reportId: string,
    useNativeDialog?: boolean,
  ): Promise<CrashReportExportResultDto>;
  submitCrashReport(reportId: string, confirmed: boolean): Promise<CrashReportSubmitResultDto>;
  deleteCrashReport(reportId: string): Promise<boolean>;
}

export const RELEASE_TRUST_BACKEND_API = new InjectionToken<ReleaseTrustBackendApi | null>(
  'DC_RELEASE_TRUST_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);
