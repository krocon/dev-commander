import { Injectable, inject, signal } from '@angular/core';
import { DESKTOP_RUNTIME, I18nService, ToastService } from '@dev-commander/ui-kit';
import {
  OnboardingCompleteRequestDto,
  OnboardingImportApplyRequestDto,
  OnboardingImportApplyResultDto,
  OnboardingImportPreviewDto,
  OnboardingSourceEditorDto,
  OnboardingStateDto,
  SYNC_ONBOARDING_BACKEND_API,
  SettingsSyncConfigDto,
  SyncConflictPayloadDto,
  SyncConflictResolutionDto,
  SyncExportResultDto,
  SyncImportPreviewDto,
  SyncImportResultDto,
  SyncRunOutcomeDto,
} from './sync-onboarding.models';

const WEB_SYNC_CONFIG_KEY = 'dev-commander.sync-config.web.v1';
const WEB_ONBOARDING_DONE_KEY = 'dev-commander.onboarding-completed.web.v1';

const DEFAULT_SYNC_CONFIG: SettingsSyncConfigDto = {
  mode: 'disabled',
  folderPath: null,
  gitRepoUrl: null,
  gitBranch: 'main',
  deviceLabel: null,
  lastSyncAtMs: null,
  lastSyncHash: null,
};

function stripSecretsWebObject(val: unknown, path = '', stripped: string[] = []): unknown {
  if (Array.isArray(val)) {
    return val.map((item, idx) => stripSecretsWebObject(item, `${path}[${idx}]`, stripped));
  }
  if (val && typeof val === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(val as Record<string, unknown>)) {
      const nextPath = path ? `${path}.${k}` : k;
      if (
        /(?:api[_-]?key|token|secret|password|passwd|passphrase|private[_-]?key|credential)/i.test(
          k,
        )
      ) {
        stripped.push(nextPath);
        continue;
      }
      out[k] = stripSecretsWebObject(v, nextPath, stripped);
    }
    return out;
  }
  return val;
}

@Injectable({ providedIn: 'root' })
export class SyncOnboardingService {
  private readonly backend = inject(SYNC_ONBOARDING_BACKEND_API, { optional: true });
  private readonly isDesktop = inject(DESKTOP_RUNTIME);
  private readonly i18n = inject(I18nService);
  private readonly toast = inject(ToastService);

  readonly syncConfig = signal<SettingsSyncConfigDto>(DEFAULT_SYNC_CONFIG);
  readonly syncBusy = signal<boolean>(false);
  readonly lastSyncOutcome = signal<SyncRunOutcomeDto | null>(null);
  readonly activeConflict = signal<SyncConflictPayloadDto | null>(null);
  readonly lastExportResult = signal<SyncExportResultDto | null>(null);
  readonly lastError = signal<string | null>(null);

  readonly onboardingState = signal<OnboardingStateDto | null>(null);
  readonly onboardingLoading = signal<boolean>(false);
  readonly importPreview = signal<OnboardingImportPreviewDto | null>(null);
  readonly importPreviewLoading = signal<boolean>(false);

  async loadSyncConfig(): Promise<SettingsSyncConfigDto> {
    this.lastError.set(null);
    if (this.backend) {
      try {
        const cfg = await this.backend.getSyncConfig();
        this.syncConfig.set(cfg);
        return cfg;
      } catch (err) {
        this.lastError.set(this.i18n.formatBackendError(err));
        throw err;
      }
    }
    if (this.isDesktop()) {
      return this.syncConfig();
    }
    try {
      const raw = globalThis.localStorage?.getItem(WEB_SYNC_CONFIG_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as SettingsSyncConfigDto;
        this.syncConfig.set(parsed);
        return parsed;
      }
    } catch {
      // Ignore invalid web storage
    }
    return this.syncConfig();
  }

  async saveSyncConfig(
    config: SettingsSyncConfigDto,
    workspaceRoot?: string | null,
  ): Promise<SettingsSyncConfigDto> {
    this.lastError.set(null);
    if (this.backend) {
      try {
        const saved = await this.backend.saveSyncConfig(config, workspaceRoot);
        this.syncConfig.set(saved);
        return saved;
      } catch (err) {
        const msg = this.i18n.formatBackendError(err);
        this.lastError.set(msg);
        this.toast.show(this.i18n.t('settings.tree.settings-sync'), {
          detail: msg,
          severity: 'error',
        });
        throw err;
      }
    }
    this.syncConfig.set(config);
    try {
      globalThis.localStorage?.setItem(WEB_SYNC_CONFIG_KEY, JSON.stringify(config));
    } catch {
      // Ignore storage failures
    }
    return config;
  }

  async exportProfileJson(deviceLabel?: string | null): Promise<SyncExportResultDto> {
    this.lastError.set(null);
    if (this.backend) {
      try {
        const res = await this.backend.exportProfileJson(deviceLabel);
        this.lastExportResult.set(res);
        return res;
      } catch (err) {
        const msg = this.i18n.formatBackendError(err);
        this.lastError.set(msg);
        throw err;
      }
    }
    const stripped: string[] = [];
    const bundle = {
      formatVersion: 2,
      exportedAtMs: Date.now(),
      deviceLabel: deviceLabel ?? 'Web Browser',
      appearance: stripSecretsWebObject(
        { locale: this.i18n.localePreference() },
        'appearance',
        stripped,
      ),
      sections: ['appearance'],
    };
    const profileJson = JSON.stringify(bundle, null, 2);
    const res: SyncExportResultDto = {
      json: profileJson,
      contentHash: 'web-local-preview',
      writtenPath: null,
      secretAudit: { strippedCount: stripped.length, strippedPaths: stripped },
      snippetCount: 0,
      extensionProfileCount: 0,
      aiProviderCount: 0,
    };
    this.lastExportResult.set(res);
    return res;
  }

  async exportProfileFile(
    targetPath: string,
    deviceLabel?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncExportResultDto> {
    this.lastError.set(null);
    if (!this.backend) {
      return this.exportProfileJson(deviceLabel);
    }
    try {
      const res = await this.backend.exportProfileFile(targetPath, deviceLabel, workspaceRoot);
      this.lastExportResult.set(res);
      return res;
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    }
  }

  async previewImportJson(profileJson: string): Promise<SyncImportPreviewDto> {
    this.lastError.set(null);
    if (this.backend) {
      return this.backend.previewImportJson(profileJson);
    }
    const parsed = JSON.parse(profileJson) as Record<string, unknown>;
    const stripped: string[] = [];
    stripSecretsWebObject(parsed, '', stripped);
    return {
      schemaVersion: Number(parsed['schemaVersion'] ?? 2),
      deviceLabel: typeof parsed['deviceLabel'] === 'string' ? parsed['deviceLabel'] : 'Web',
      locale: this.i18n.activeLocale(),
      changedSections: Object.keys(parsed),
      snippetCount: 0,
      aiProviderCount: 0,
      keymapOverrideCount: 0,
      secretAudit: { strippedCount: stripped.length, strippedPaths: stripped },
    };
  }

  async importProfileJson(
    profileJson: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto> {
    this.lastError.set(null);
    if (this.backend) {
      try {
        return await this.backend.importProfileJson(profileJson, workspaceRoot);
      } catch (err) {
        const msg = this.i18n.formatBackendError(err);
        this.lastError.set(msg);
        throw err;
      }
    }
    const preview = await this.previewImportJson(profileJson);
    return {
      appliedSections: preview.changedSections,
      snippetCount: 0,
      aiProviderCount: 0,
      secretAudit: preview.secretAudit,
      effectiveLocale: this.i18n.activeLocale(),
    };
  }

  async importProfileFile(
    sourcePath: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto> {
    this.lastError.set(null);
    if (!this.backend) {
      throw new Error(this.i18n.t('errors.unsupported'));
    }
    try {
      return await this.backend.importProfileFile(sourcePath, workspaceRoot);
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    }
  }

  async runSync(workspaceRoot?: string | null): Promise<SyncRunOutcomeDto> {
    this.syncBusy.set(true);
    this.lastError.set(null);
    try {
      if (this.backend) {
        const outcome = await this.backend.runSync(workspaceRoot);
        this.lastSyncOutcome.set(outcome);
        this.syncConfig.set(outcome.config);
        this.activeConflict.set(outcome.conflict ?? null);
        return outcome;
      }
      const cfg = this.syncConfig();
      const outcome: SyncRunOutcomeDto = {
        status: 'upToDate',
        messageKey:
          cfg.mode === 'disabled' ? 'settingsSync.status.disabled' : 'settingsSync.status.upToDate',
        changedSections: [],
        secretAudit: { strippedCount: 0, strippedPaths: [] },
        conflict: null,
        config: { ...cfg, lastSyncAtMs: Date.now() },
      };
      this.lastSyncOutcome.set(outcome);
      this.syncConfig.set(outcome.config);
      return outcome;
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    } finally {
      this.syncBusy.set(false);
    }
  }

  async resolveConflict(
    resolution: SyncConflictResolutionDto,
    mergedJson?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncRunOutcomeDto> {
    this.syncBusy.set(true);
    this.lastError.set(null);
    try {
      if (this.backend) {
        const outcome = await this.backend.resolveConflict(resolution, mergedJson, workspaceRoot);
        this.lastSyncOutcome.set(outcome);
        this.syncConfig.set(outcome.config);
        this.activeConflict.set(outcome.conflict ?? null);
        return outcome;
      }
      const keyMap: Record<SyncConflictResolutionDto, string> = {
        useLocal: 'settingsSync.status.resolvedLocal',
        useRemote: 'settingsSync.status.resolvedRemote',
        useMerged: 'settingsSync.status.resolvedMerged',
      };
      const outcome: SyncRunOutcomeDto = {
        status: 'upToDate',
        messageKey: keyMap[resolution],
        changedSections: ['appearance'],
        secretAudit: { strippedCount: 0, strippedPaths: [] },
        conflict: null,
        config: { ...this.syncConfig(), lastSyncAtMs: Date.now() },
      };
      this.lastSyncOutcome.set(outcome);
      this.activeConflict.set(null);
      return outcome;
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    } finally {
      this.syncBusy.set(false);
    }
  }

  async loadOnboardingState(workspaceRoot?: string | null): Promise<OnboardingStateDto> {
    this.onboardingLoading.set(true);
    this.lastError.set(null);
    try {
      if (this.backend) {
        const state = await this.backend.getOnboardingState(workspaceRoot);
        this.onboardingState.set(state);
        return state;
      }
      const completed = globalThis.localStorage?.getItem(WEB_ONBOARDING_DONE_KEY) === 'true';
      const fallback: OnboardingStateDto = {
        osLocale: this.i18n.osLocale(),
        savedLocale: this.i18n.localePreference(),
        effectiveLocale: this.i18n.activeLocale(),
        onboardingCompleted: completed,
        detectedEditors: [
          {
            editor: 'vsCode',
            displayName: 'VS Code',
            installed: false,
            configDir: null,
            detectedCategories: [],
          },
          {
            editor: 'cursor',
            displayName: 'Cursor',
            installed: false,
            configDir: null,
            detectedCategories: [],
          },
          {
            editor: 'jetBrains',
            displayName: 'JetBrains',
            installed: false,
            configDir: null,
            detectedCategories: [],
          },
          {
            editor: 'zed',
            displayName: 'Zed',
            installed: false,
            configDir: null,
            detectedCategories: [],
          },
        ],
        localModels: [],
        detectedAcpAgents: [],
        providerStatuses: [],
      };
      this.onboardingState.set(fallback);
      return fallback;
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    } finally {
      this.onboardingLoading.set(false);
    }
  }

  async previewEditorImport(
    editor: OnboardingSourceEditorDto,
    sourceDir?: string | null,
    workspaceRoot?: string | null,
  ): Promise<OnboardingImportPreviewDto> {
    this.importPreviewLoading.set(true);
    this.lastError.set(null);
    try {
      if (this.backend) {
        const preview = await this.backend.previewEditorImport(editor, sourceDir, workspaceRoot);
        this.importPreview.set(preview);
        return preview;
      }
      const names: Record<OnboardingSourceEditorDto, string> = {
        vsCode: 'VS Code',
        cursor: 'Cursor',
        jetBrains: 'JetBrains',
        zed: 'Zed',
      };
      const empty: OnboardingImportPreviewDto = {
        editor,
        displayName: names[editor],
        found: false,
        sourceDir: sourceDir ?? null,
        recommendedKeymapProfile: editor === 'jetBrains' ? 'webstorm-macos' : 'vscode',
        mappedSettings: {},
        willImport: [],
        willNotImport: [
          {
            category: 'extensions',
            reasonKey:
              editor === 'jetBrains'
                ? 'onboarding.skip.jetbrainsPlugins'
                : 'onboarding.skip.jsExtensions',
            itemCount: 0,
            detail: '',
          },
          {
            category: 'secrets',
            reasonKey: 'onboarding.skip.secretsStripped',
            itemCount: 0,
            detail: '',
          },
        ],
        keybindingsCount: 0,
        snippetsCount: 0,
        mcpServers: [],
        rules: [],
      };
      this.importPreview.set(empty);
      return empty;
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    } finally {
      this.importPreviewLoading.set(false);
    }
  }

  async applyEditorImport(
    request: OnboardingImportApplyRequestDto,
  ): Promise<OnboardingImportApplyResultDto> {
    this.lastError.set(null);
    if (!this.backend) {
      return {
        editor: request.editor,
        appliedCategories: request.selectedCategories,
        settingsApplied: 0,
        keybindingsImported: 0,
        snippetsImported: 0,
        mcpServersImported: 0,
        rulesImported: 0,
        secretsStripped: 0,
        skippedItemsCount: 0,
      };
    }
    try {
      return await this.backend.applyEditorImport(request);
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    }
  }

  async saveProviderKey(
    providerId: string,
    apiKey: string,
    workspaceRoot?: string | null,
  ): Promise<void> {
    this.lastError.set(null);
    if (!this.backend) {
      this.toast.show(this.i18n.t('onboarding.ai.keySaved'), { severity: 'success' });
      return;
    }
    try {
      const statuses = await this.backend.saveProviderKey(providerId, apiKey, workspaceRoot);
      this.onboardingState.update((cur) => (cur ? { ...cur, providerStatuses: statuses } : cur));
      this.toast.show(this.i18n.t('onboarding.ai.keySaved'), { severity: 'success' });
    } catch (err) {
      const msg = this.i18n.formatBackendError(err);
      this.lastError.set(msg);
      throw err;
    }
  }

  async completeOnboarding(request: OnboardingCompleteRequestDto): Promise<string> {
    this.lastError.set(null);
    if (this.backend) {
      const effective = await this.backend.completeOnboarding(request);
      this.onboardingState.update((cur) =>
        cur ? { ...cur, onboardingCompleted: true, effectiveLocale: effective } : cur,
      );
      return effective;
    }
    try {
      globalThis.localStorage?.setItem(WEB_ONBOARDING_DONE_KEY, 'true');
    } catch {
      // Ignore storage failures
    }
    this.onboardingState.update((cur) => (cur ? { ...cur, onboardingCompleted: true } : cur));
    return this.i18n.activeLocale();
  }
}
