import type {
  CrashReportExportResult as RustCrashReportExportResult,
  CrashReportPreview as RustCrashReportPreview,
  CrashReportSubmitResult as RustCrashReportSubmitResult,
  CrashReportSummary as RustCrashReportSummary,
  ReleaseSettings as RustReleaseSettings,
  ReleaseStatusSnapshot as RustReleaseStatusSnapshot,
  UpdateCheckOutcome as RustUpdateCheckOutcome,
  UpdateInstallOutcome as RustUpdateInstallOutcome,
  UpdateInstallRequest as RustUpdateInstallRequest,
  UpdateStageResult as RustUpdateStageResult,
  WebViewCrashInput as RustWebViewCrashInput,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  CrashReportExportResultDto,
  CrashReportPreviewDto,
  CrashReportSubmitResultDto,
  CrashReportSummaryDto,
  ReleaseSettingsDto,
  ReleaseStatusSnapshotDto,
  ReleaseTrustBackendApi,
  UnsavedRestartMode,
  UpdateCheckOutcomeDto,
  UpdateInstallOutcomeDto,
  UpdateStageResultDto,
  WebViewCrashInputDto,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriReleaseTrustBackend implements ReleaseTrustBackendApi {
  async getSettings(): Promise<ReleaseStatusSnapshotDto> {
    return invokeCommand<RustReleaseStatusSnapshot>('release_get_settings');
  }

  async saveSettings(settings: ReleaseSettingsDto): Promise<ReleaseStatusSnapshotDto> {
    const payload: RustReleaseSettings = {
      autoUpdateEnabled: settings.autoUpdateEnabled,
      updateChannel: settings.updateChannel,
      crashReportingOptIn: settings.crashReportingOptIn,
      usageTelemetryOptIn: settings.usageTelemetryOptIn,
      crashReportEndpoint: settings.crashReportEndpoint ?? null,
    };
    return invokeCommand<RustReleaseStatusSnapshot>('release_save_settings', {
      settings: payload,
    });
  }

  async checkForUpdate(manual: boolean): Promise<UpdateCheckOutcomeDto> {
    return invokeCommand<RustUpdateCheckOutcome>('updater_check', { manual });
  }

  async verifyAndStageUpdate(
    manifest?: UpdateCheckOutcomeDto | null,
  ): Promise<UpdateStageResultDto> {
    return invokeCommand<RustUpdateStageResult>('updater_verify_and_stage', {
      manifest: manifest ?? null,
    });
  }

  async installAndRestart(
    version: string,
    unsavedMode: UnsavedRestartMode,
  ): Promise<UpdateInstallOutcomeDto> {
    const request: RustUpdateInstallRequest = {
      version,
      unsavedMode,
    };
    return invokeCommand<RustUpdateInstallOutcome>('updater_install_and_restart', { request });
  }

  async recordWebViewError(input: WebViewCrashInputDto): Promise<CrashReportSummaryDto> {
    const payload: RustWebViewCrashInput = {
      source: input.source,
      message: input.message,
      stack: input.stack,
      context: input.context,
    };
    return invokeCommand<RustCrashReportSummary>('crash_report_record_webview_error', {
      input: payload,
    });
  }

  async listCrashReports(): Promise<readonly CrashReportSummaryDto[]> {
    return invokeCommand<RustCrashReportSummary[]>('crash_report_list');
  }

  async previewCrashReport(reportId: string): Promise<CrashReportPreviewDto> {
    return invokeCommand<RustCrashReportPreview>('crash_report_preview', { reportId });
  }

  async exportCrashReport(
    reportId: string,
    useNativeDialog = true,
  ): Promise<CrashReportExportResultDto> {
    return invokeCommand<RustCrashReportExportResult>('crash_report_export', {
      reportId,
      useNativeDialog,
    });
  }

  async submitCrashReport(
    reportId: string,
    confirmed: boolean,
  ): Promise<CrashReportSubmitResultDto> {
    return invokeCommand<RustCrashReportSubmitResult>('crash_report_submit', {
      reportId,
      confirmed,
    });
  }

  async deleteCrashReport(reportId: string): Promise<boolean> {
    return invokeCommand<boolean>('crash_report_delete', { reportId });
  }
}

export function createReleaseTrustBackend(): ReleaseTrustBackendApi | null {
  return isDesktopRuntime() ? new TauriReleaseTrustBackend() : null;
}
