import type {
  OnboardingCompleteRequest as RustOnboardingCompleteRequest,
  OnboardingImportApplyRequest as RustOnboardingImportApplyRequest,
  OnboardingImportApplyResult as RustOnboardingImportApplyResult,
  OnboardingImportPreview as RustOnboardingImportPreview,
  OnboardingSourceEditor as RustOnboardingSourceEditor,
  OnboardingStateDto as RustOnboardingStateDto,
  ProviderCredentialStatus as RustProviderCredentialStatus,
  SettingsSyncConfig as RustSettingsSyncConfig,
  SyncConflictResolution as RustSyncConflictResolution,
  SyncExportResult as RustSyncExportResult,
  SyncImportPreview as RustSyncImportPreview,
  SyncImportResult as RustSyncImportResult,
  SyncRunOutcome as RustSyncRunOutcome,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  ApiProviderConfig,
  OnboardingCompleteRequestDto,
  OnboardingImportApplyRequestDto,
  OnboardingImportApplyResultDto,
  OnboardingImportPreviewDto,
  OnboardingSourceEditorDto,
  OnboardingStateDto,
  SettingsSyncConfigDto,
  SyncConflictResolutionDto,
  SyncExportResultDto,
  SyncImportPreviewDto,
  SyncImportResultDto,
  SyncOnboardingBackendApi,
  SyncRunOutcomeDto,
} from '@dev-commander/ide-workbench/tokens';
import { I18nBackendBridge, LocalePreference, UiLocale } from '@dev-commander/ui-kit';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriSyncOnboardingBackend implements SyncOnboardingBackendApi {
  async getSyncConfig(): Promise<SettingsSyncConfigDto> {
    return invokeCommand<RustSettingsSyncConfig>('settings_sync_get_config');
  }

  async saveSyncConfig(
    config: SettingsSyncConfigDto,
    workspaceRoot?: string | null,
  ): Promise<SettingsSyncConfigDto> {
    const payload: RustSettingsSyncConfig = {
      mode: config.mode,
      folderPath: config.folderPath ?? null,
      gitRepoUrl: config.gitRepoUrl ?? null,
      gitBranch: config.gitBranch || 'main',
      deviceLabel: config.deviceLabel ?? null,
      lastSyncAtMs: config.lastSyncAtMs ?? null,
      lastSyncHash: config.lastSyncHash ?? null,
    };
    return invokeCommand<RustSettingsSyncConfig>('settings_sync_save_config', {
      config: payload,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async exportProfileJson(deviceLabel?: string | null): Promise<SyncExportResultDto> {
    return invokeCommand<RustSyncExportResult>('settings_sync_export_profile_json', {
      deviceLabel: deviceLabel ?? null,
    });
  }

  async exportProfileFile(
    targetPath: string,
    deviceLabel?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncExportResultDto> {
    return invokeCommand<RustSyncExportResult>('settings_sync_export_profile_file', {
      targetPath,
      deviceLabel: deviceLabel ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async previewImportJson(profileJson: string): Promise<SyncImportPreviewDto> {
    return invokeCommand<RustSyncImportPreview>('settings_sync_preview_import_json', {
      profileJson,
    });
  }

  async importProfileJson(
    profileJson: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto> {
    return invokeCommand<RustSyncImportResult>('settings_sync_import_profile_json', {
      profileJson,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async importProfileFile(
    sourcePath: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto> {
    return invokeCommand<RustSyncImportResult>('settings_sync_import_profile_file', {
      sourcePath,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async runSync(workspaceRoot?: string | null): Promise<SyncRunOutcomeDto> {
    return invokeCommand<RustSyncRunOutcome>('settings_sync_run', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async resolveConflict(
    resolution: SyncConflictResolutionDto,
    mergedJson?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncRunOutcomeDto> {
    const res: RustSyncConflictResolution = resolution;
    return invokeCommand<RustSyncRunOutcome>('settings_sync_resolve_conflict', {
      resolution: res,
      mergedJson: mergedJson ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async getOnboardingState(workspaceRoot?: string | null): Promise<OnboardingStateDto> {
    return invokeCommand<RustOnboardingStateDto>('onboarding_get_state', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async completeOnboarding(request: OnboardingCompleteRequestDto): Promise<string> {
    const payload: RustOnboardingCompleteRequest = {
      locale: request.locale,
      keymapProfile: request.keymapProfile ?? null,
    };
    return invokeCommand<string>('onboarding_complete', { request: payload });
  }

  async previewEditorImport(
    editor: OnboardingSourceEditorDto,
    sourceDir?: string | null,
    workspaceRoot?: string | null,
  ): Promise<OnboardingImportPreviewDto> {
    const srcEditor: RustOnboardingSourceEditor = editor;
    return invokeCommand<RustOnboardingImportPreview>('onboarding_preview_editor_import', {
      editor: srcEditor,
      sourceDir: sourceDir ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async applyEditorImport(
    request: OnboardingImportApplyRequestDto,
  ): Promise<OnboardingImportApplyResultDto> {
    const payload: RustOnboardingImportApplyRequest = {
      editor: request.editor,
      sourceDir: request.sourceDir ?? null,
      workspaceRoot: request.workspaceRoot ?? null,
      selectedCategories: [...request.selectedCategories],
    };
    return invokeCommand<RustOnboardingImportApplyResult>('onboarding_apply_editor_import', {
      request: payload,
    });
  }

  async saveProviderKey(
    providerId: string,
    apiKey: string,
    workspaceRoot?: string | null,
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<RustProviderCredentialStatus[]>('onboarding_save_provider_key', {
      providerId,
      apiKey,
      workspaceRoot: workspaceRoot ?? null,
    });
  }
}

export function createSyncOnboardingBackend(): SyncOnboardingBackendApi | null {
  return isDesktopRuntime() ? new TauriSyncOnboardingBackend() : null;
}

export function createI18nBackendBridge(
  onLocalePreferenceChanged?: (pref: LocalePreference) => void,
): I18nBackendBridge {
  return {
    detectOsLocale: async () => {
      if (!isDesktopRuntime()) {
        return typeof navigator !== 'undefined' ? navigator.language || 'en' : 'en';
      }
      return invokeCommand<string>('i18n_detect_os_locale');
    },
    setNativeMenuLocale: async (locale: UiLocale) => {
      if (!isDesktopRuntime()) {
        return;
      }
      await invokeCommand<string>('i18n_set_native_menu_locale', { locale });
    },
    onLocalePreferenceChanged,
  };
}
