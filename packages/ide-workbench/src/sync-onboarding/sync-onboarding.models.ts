import { InjectionToken } from '@angular/core';
import { ApiProviderConfig } from '../ai/ai.models';

export type SyncBackendModeDto = 'disabled' | 'folder' | 'git';

export interface SettingsSyncConfigDto {
  readonly mode: SyncBackendModeDto;
  readonly folderPath?: string | null;
  readonly gitRepoUrl?: string | null;
  readonly gitBranch: string;
  readonly deviceLabel?: string | null;
  readonly lastSyncAtMs?: number | null;
  readonly lastSyncHash?: string | null;
}

export interface SyncSecretStripReportDto {
  readonly strippedCount: number;
  readonly strippedPaths: readonly string[];
}

export interface SyncExportResultDto {
  readonly json: string;
  readonly contentHash: string;
  readonly writtenPath?: string | null;
  readonly secretAudit: SyncSecretStripReportDto;
  readonly snippetCount: number;
  readonly extensionProfileCount: number;
  readonly aiProviderCount: number;
}

export interface SyncImportPreviewDto {
  readonly schemaVersion: number;
  readonly deviceLabel: string;
  readonly locale: string;
  readonly changedSections: readonly string[];
  readonly snippetCount: number;
  readonly aiProviderCount: number;
  readonly keymapOverrideCount: number;
  readonly secretAudit: SyncSecretStripReportDto;
}

export interface SyncImportResultDto {
  readonly appliedSections: readonly string[];
  readonly snippetCount: number;
  readonly aiProviderCount: number;
  readonly secretAudit: SyncSecretStripReportDto;
  readonly effectiveLocale: string;
}

export type SyncOutcomeStatusDto = 'upToDate' | 'pushed' | 'pulled' | 'conflict';

export interface SyncConflictPayloadDto {
  readonly localJson: string;
  readonly remoteJson: string;
  readonly baseJson?: string | null;
  readonly changedSections: readonly string[];
  readonly remoteLabel: string;
}

export type SyncConflictResolutionDto = 'useLocal' | 'useRemote' | 'useMerged';

export interface SyncRunOutcomeDto {
  readonly status: SyncOutcomeStatusDto;
  readonly messageKey: string;
  readonly changedSections: readonly string[];
  readonly secretAudit: SyncSecretStripReportDto;
  readonly conflict?: SyncConflictPayloadDto | null;
  readonly config: SettingsSyncConfigDto;
}

export type OnboardingSourceEditorDto = 'vsCode' | 'cursor' | 'jetBrains' | 'zed';

export interface DetectedExternalEditorDto {
  readonly editor: OnboardingSourceEditorDto;
  readonly displayName: string;
  readonly installed: boolean;
  readonly configDir?: string | null;
  readonly detectedCategories: readonly string[];
}

export interface OnboardingPreviewItemDto {
  readonly id: string;
  readonly category: string;
  readonly titleKey: string;
  readonly detail: string;
  readonly itemCount: number;
  readonly selected: boolean;
}

export interface OnboardingSkippedItemDto {
  readonly category: string;
  readonly reasonKey: string;
  readonly detail: string;
  readonly itemCount: number;
}

export interface OnboardingMcpServerPreviewDto {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly url?: string | null;
  readonly strippedSecretEnvCount: number;
}

export interface OnboardingRulePreviewDto {
  readonly id: string;
  readonly title: string;
  readonly sourceFile: string;
  readonly globs: readonly string[];
  readonly contentChars: number;
}

export interface OnboardingMappedSettingsDto {
  readonly themeName?: string | null;
  readonly mappedThemeId?: string | null;
  readonly fontSize?: number | null;
  readonly tabSize?: number | null;
  readonly insertSpaces?: boolean | null;
  readonly wordWrap?: boolean | null;
  readonly vimMode?: boolean | null;
}

export interface OnboardingImportPreviewDto {
  readonly editor: OnboardingSourceEditorDto;
  readonly displayName: string;
  readonly found: boolean;
  readonly sourceDir?: string | null;
  readonly recommendedKeymapProfile: string;
  readonly mappedSettings: OnboardingMappedSettingsDto;
  readonly willImport: readonly OnboardingPreviewItemDto[];
  readonly willNotImport: readonly OnboardingSkippedItemDto[];
  readonly keybindingsCount: number;
  readonly snippetsCount: number;
  readonly mcpServers: readonly OnboardingMcpServerPreviewDto[];
  readonly rules: readonly OnboardingRulePreviewDto[];
}

export interface OnboardingImportApplyRequestDto {
  readonly editor: OnboardingSourceEditorDto;
  readonly sourceDir?: string | null;
  readonly workspaceRoot?: string | null;
  readonly selectedCategories: readonly string[];
}

export interface OnboardingImportApplyResultDto {
  readonly editor: OnboardingSourceEditorDto;
  readonly appliedCategories: readonly string[];
  readonly settingsApplied: number;
  readonly keybindingsImported: number;
  readonly snippetsImported: number;
  readonly mcpServersImported: number;
  readonly rulesImported: number;
  readonly secretsStripped: number;
  readonly skippedItemsCount: number;
}

export interface LocalAiModelInfoDto {
  readonly runtime: string;
  readonly endpoint: string;
  readonly modelId: string;
}

export interface OnboardingAcpAgentSummaryDto {
  readonly id: string;
  readonly name: string;
  readonly installed: boolean;
  readonly command?: string | null;
}

export interface OnboardingStateDto {
  readonly osLocale: string;
  readonly savedLocale: string;
  readonly effectiveLocale: string;
  readonly onboardingCompleted: boolean;
  readonly detectedEditors: readonly DetectedExternalEditorDto[];
  readonly localModels: readonly LocalAiModelInfoDto[];
  readonly detectedAcpAgents: readonly OnboardingAcpAgentSummaryDto[];
  readonly providerStatuses: readonly ApiProviderConfig[];
}

export interface OnboardingCompleteRequestDto {
  readonly locale: string;
  readonly keymapProfile?: string | null;
}

export interface SyncOnboardingBackendApi {
  getSyncConfig(): Promise<SettingsSyncConfigDto>;
  saveSyncConfig(
    config: SettingsSyncConfigDto,
    workspaceRoot?: string | null,
  ): Promise<SettingsSyncConfigDto>;
  exportProfileJson(deviceLabel?: string | null): Promise<SyncExportResultDto>;
  exportProfileFile(
    targetPath: string,
    deviceLabel?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncExportResultDto>;
  previewImportJson(profileJson: string): Promise<SyncImportPreviewDto>;
  importProfileJson(
    profileJson: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto>;
  importProfileFile(
    sourcePath: string,
    workspaceRoot?: string | null,
  ): Promise<SyncImportResultDto>;
  runSync(workspaceRoot?: string | null): Promise<SyncRunOutcomeDto>;
  resolveConflict(
    resolution: SyncConflictResolutionDto,
    mergedJson?: string | null,
    workspaceRoot?: string | null,
  ): Promise<SyncRunOutcomeDto>;
  getOnboardingState(workspaceRoot?: string | null): Promise<OnboardingStateDto>;
  completeOnboarding(request: OnboardingCompleteRequestDto): Promise<string>;
  previewEditorImport(
    editor: OnboardingSourceEditorDto,
    sourceDir?: string | null,
    workspaceRoot?: string | null,
  ): Promise<OnboardingImportPreviewDto>;
  applyEditorImport(
    request: OnboardingImportApplyRequestDto,
  ): Promise<OnboardingImportApplyResultDto>;
  saveProviderKey(
    providerId: string,
    apiKey: string,
    workspaceRoot?: string | null,
  ): Promise<readonly ApiProviderConfig[]>;
}

export const SYNC_ONBOARDING_BACKEND_API = new InjectionToken<SyncOnboardingBackendApi>(
  'DC_SYNC_ONBOARDING_BACKEND_API',
);
