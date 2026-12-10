import { InjectionToken } from '@angular/core';
import type {
  ExtensionManifest,
  ExtensionPermission,
  ExtensionRegistryState,
  InstalledExtension,
} from './extensions.models';

export interface ExtensionPositionDto {
  readonly line: number;
  readonly column: number;
}

export interface ExtensionTextRangeDto {
  readonly start: ExtensionPositionDto;
  readonly end: ExtensionPositionDto;
}

export interface ExtensionTextEditDto {
  readonly filePath: string;
  readonly range: ExtensionTextRangeDto;
  readonly newText: string;
}

export interface ExtensionDocumentSnapshot {
  readonly filePath: string;
  readonly languageId: string;
  readonly text: string;
}

export interface ExtensionRuntimeCommandDto {
  readonly extensionId: string;
  readonly id: string;
  readonly title: string;
  readonly category?: string | null;
}

export interface ExtensionStatusBarItemDto {
  readonly extensionId: string;
  readonly id: string;
  readonly text: string;
  readonly tooltip?: string | null;
  readonly commandId?: string | null;
}

export interface ExtensionNotificationDto {
  readonly extensionId: string;
  readonly level: string;
  readonly title: string;
  readonly detail?: string | null;
}

export interface ExtensionDiagnosticDto {
  readonly extensionId: string;
  readonly filePath: string;
  readonly range: ExtensionTextRangeDto;
  readonly severity: string;
  readonly code?: string | null;
  readonly source: string;
  readonly message: string;
}

export interface ExtensionCompletionDto {
  readonly extensionId: string;
  readonly label: string;
  readonly kind: string;
  readonly detail?: string | null;
  readonly documentation?: string | null;
  readonly insertText: string;
}

export interface ExtensionHoverDto {
  readonly extensionId: string;
  readonly contentsMarkdown: string;
  readonly range?: ExtensionTextRangeDto | null;
}

export interface ExtensionCodeActionDto {
  readonly extensionId: string;
  readonly title: string;
  readonly kind: string;
  readonly isPreferred: boolean;
  readonly edits: readonly ExtensionTextEditDto[];
  readonly commandId?: string | null;
}

export interface ExtensionServerConfigDto {
  readonly extensionId: string;
  readonly id: string;
  readonly kind: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly env: readonly (readonly [string, string])[];
  readonly downloadUrl?: string | null;
  readonly sha256?: string | null;
}

export interface ExtensionChatSlashCommandDto {
  readonly extensionId: string;
  readonly name: string;
  readonly description: string;
  readonly argumentHint?: string | null;
}

export interface ExtensionChatContextProviderDto {
  readonly extensionId: string;
  readonly id: string;
  readonly label: string;
  readonly description: string;
}

export interface ExtensionChatResponseDto {
  readonly markdown: string;
  readonly proposedEdits: readonly ExtensionTextEditDto[];
}

export interface ExtensionCommandExecutionResult {
  readonly ok: boolean;
  readonly message: string;
  readonly proposedEdits: readonly ExtensionTextEditDto[];
}

export interface ExtensionRuntimeStatusDto {
  readonly extensionId: string;
  readonly version: string;
  readonly active: boolean;
  readonly fuelConsumedTotal: number;
  readonly activationEvents: readonly string[];
  readonly lastError?: string | null;
}

export interface ExtensionHostSnapshot {
  readonly restrictedMode: boolean;
  readonly hasInstalledWasmExtensions?: boolean;
  readonly disabledForActiveWorkspace?: readonly string[];
  readonly loadedExtensions: readonly ExtensionRuntimeStatusDto[];
  readonly commands: readonly ExtensionRuntimeCommandDto[];
  readonly statusBarItems: readonly ExtensionStatusBarItemDto[];
  readonly notifications: readonly ExtensionNotificationDto[];
  readonly diagnostics: readonly ExtensionDiagnosticDto[];
  readonly serverConfigs: readonly ExtensionServerConfigDto[];
  readonly chatSlashCommands: readonly ExtensionChatSlashCommandDto[];
  readonly chatContextProviders: readonly ExtensionChatContextProviderDto[];
  readonly logs: readonly string[];
}

export interface VsixCompatibilityReport {
  readonly packageId: string;
  readonly hasUnexecutedCode: boolean;
  readonly adoptedDeclarative: readonly string[];
  readonly ignoredCodeParts: readonly string[];
  readonly summary: string;
}

export interface UnifiedExtensionInstallResult {
  readonly extension: InstalledExtension;
  readonly sha256: string;
  readonly approvedPermissions: readonly ExtensionPermission[];
  readonly installedLanguagePackIds: readonly string[];
  readonly vsixReport?: VsixCompatibilityReport | null;
}

export interface ExtensionBinaryDownloadResult {
  readonly extensionId: string;
  readonly serverId: string;
  readonly binaryPath: string;
  readonly sha256: string;
  readonly bytesDownloaded: number;
}

export interface StaticRegistryRelease {
  readonly version: string;
  readonly engineRequirement: string;
  readonly archivePath: string;
  readonly sha256: string;
  readonly releasedAt: string;
  readonly changelog: string;
}

export interface StaticRegistryPackage {
  readonly id: string;
  readonly name: string;
  readonly publisher: string;
  readonly description: string;
  readonly license: string;
  readonly categories: readonly string[];
  readonly permissions: readonly ExtensionPermission[];
  readonly contributionsSummary: readonly string[];
  readonly hasWasm: boolean;
  readonly latestVersion: string;
  readonly releases: readonly StaticRegistryRelease[];
}

export interface StaticRegistryIndex {
  readonly schemaVersion: number;
  readonly registryId: string;
  readonly name: string;
  readonly updatedAt: string;
  readonly packages: readonly StaticRegistryPackage[];
}

export type ExtensionRegistryKind = 'official' | 'openVsx' | 'private';

export interface ExtensionRegistrySourceDto {
  readonly id: string;
  readonly name: string;
  readonly kind: ExtensionRegistryKind;
  readonly baseUrl: string;
  readonly enabled: boolean;
  readonly authKeyringKey?: string | null;
}

export interface WorkspaceExtensionRecommendations {
  readonly recommendations: readonly string[];
  readonly unwantedRecommendations: readonly string[];
  readonly sources: readonly string[];
}

export interface PendingExtensionInstallApproval {
  readonly mode: 'local' | 'staticRegistry' | 'vsix';
  readonly title: string;
  readonly extensionId: string;
  readonly version: string;
  readonly publisher: string;
  readonly description: string;
  readonly sourcePath?: string;
  readonly registryBaseUrl?: string;
  readonly permissions: readonly ExtensionPermission[];
  readonly allowedNetworkHosts: readonly string[];
  readonly allowedProcesses: readonly string[];
  readonly contributionsSummary: readonly string[];
  readonly hasWasm: boolean;
  readonly sha256?: string | null;
  readonly vsixReport?: VsixCompatibilityReport | null;
  readonly manifest?: ExtensionManifest;
}

export type PermissionRiskLevel = 'low' | 'elevated' | 'high';

export const EMPTY_EXTENSION_HOST_SNAPSHOT: ExtensionHostSnapshot = {
  restrictedMode: true,
  hasInstalledWasmExtensions: false,
  disabledForActiveWorkspace: [],
  loadedExtensions: [],
  commands: [],
  statusBarItems: [],
  notifications: [],
  diagnostics: [],
  serverConfigs: [],
  chatSlashCommands: [],
  chatContextProviders: [],
  logs: [],
};

export interface ExtensionHostBackendApi {
  installUnified(
    sourcePath: string,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
    workspaceRoot?: string | null,
  ): Promise<UnifiedExtensionInstallResult>;
  setWorkspaceDisabled(
    workspaceRoot: string,
    extensionId: string,
    disabled: boolean,
  ): Promise<ExtensionRegistryState>;
  getHostSnapshot(workspaceRoot?: string | null): Promise<ExtensionHostSnapshot>;
  activateEvent(
    activationEvent: string,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionHostSnapshot>;
  executeCommand(
    commandId: string,
    argsJson?: string | null,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionCommandExecutionResult>;
  analyzeDocument(
    doc: ExtensionDocumentSnapshot,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<readonly ExtensionDiagnosticDto[]>;
  provideCompletions(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionCompletionDto[]>;
  provideHover(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionHoverDto[]>;
  provideCodeActions(
    doc: ExtensionDocumentSnapshot,
    line: number,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionCodeActionDto[]>;
  handleChatSlashCommand(
    name: string,
    prompt: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionChatResponseDto>;
  resolveChatContext(
    providerId: string,
    query: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
  ): Promise<string>;
  downloadVerifiedBinary(
    extensionId: string,
    serverId: string,
    url: string,
    expectedSha256: string,
    binaryName: string,
    confirmed: boolean,
    workspaceRoot?: string | null,
  ): Promise<ExtensionBinaryDownloadResult>;
  listRegistrySources(): Promise<readonly ExtensionRegistrySourceDto[]>;
  saveRegistrySources(
    sources: readonly ExtensionRegistrySourceDto[],
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionRegistrySourceDto[]>;
  fetchStaticRegistryIndex(
    baseUrl: string,
    workspaceRoot?: string | null,
  ): Promise<StaticRegistryIndex>;
  installFromStaticRegistry(
    baseUrl: string,
    packageId: string,
    version: string | null,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
    workspaceRoot?: string | null,
  ): Promise<UnifiedExtensionInstallResult>;
  getWorkspaceRecommendations(workspaceRoot: string): Promise<WorkspaceExtensionRecommendations>;
  auditVsixPath(packageId: string, targetPath?: string | null): Promise<VsixCompatibilityReport>;
}

export const EXTENSION_HOST_BACKEND_API = new InjectionToken<ExtensionHostBackendApi>(
  'DC_EXTENSION_HOST_BACKEND_API',
);
