import { InjectionToken } from '@angular/core';
import type { ThemeMode } from '@dev-commander/ui-kit';

export type ExtensionPermission =
  | 'workspaceRead'
  | 'workspaceWrite'
  | 'spawnLanguageServer'
  | 'mcpServer'
  | 'webviewPanel'
  | 'network'
  | 'clipboard'
  | 'settingsWrite'
  | 'processSpawn'
  | 'debugAdapter'
  | 'testRunner'
  | 'acpAgent'
  | 'wasmExecution'
  | 'chatProvider'
  | 'editorIntelligence';

export type ExtensionSource = 'builtIn' | 'global' | 'workspace' | 'localDev';

export type ValidationSeverity = 'error' | 'warning';

export interface ExtensionValidationIssue {
  readonly extensionId: string;
  readonly severity: ValidationSeverity;
  readonly code: string;
  readonly message: string;
  readonly field?: string | null;
}

export interface ExtensionEngines {
  readonly devCommander: string;
}

export interface ThemeContribution {
  readonly id: string;
  readonly label: string;
  readonly mode: ThemeMode;
  readonly path?: string | null;
  readonly tokens: Readonly<Record<string, string>>;
  readonly description?: string | null;
}

export interface IconThemeContribution {
  readonly id: string;
  readonly label: string;
  readonly path: string;
  readonly description?: string | null;
}

export interface KeymapBindingContribution {
  readonly actionId: string;
  readonly shortcut: string;
  readonly when: string;
}

export interface KeymapContribution {
  readonly id: string;
  readonly label: string;
  readonly extends?: string | null;
  readonly bindings: readonly KeymapBindingContribution[];
}

export interface SnippetContribution {
  readonly id: string;
  readonly language: string;
  readonly prefix: string;
  readonly body: readonly string[];
  readonly description: string;
  readonly isPostfix: boolean;
  readonly reformat: boolean;
  readonly path?: string | null;
}

export interface AutoClosingPair {
  readonly open: string;
  readonly close: string;
}

export interface LanguageContribution {
  readonly id: string;
  readonly aliases: readonly string[];
  readonly extensions: readonly string[];
  readonly filenames: readonly string[];
  readonly lineComment?: string | null;
  readonly blockComment?: readonly [string, string] | null;
  readonly autoClosingPairs: readonly AutoClosingPair[];
  readonly grammarPath?: string | null;
  readonly grammarFormat?: string | null;
}

export interface LanguageServerContribution {
  readonly id: string;
  readonly name: string;
  readonly languages: readonly string[];
  readonly command: string;
  readonly args: readonly string[];
  readonly initializationOptions?: unknown;
}

export interface McpServerContribution {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly description?: string | null;
  readonly exposeIdeContextOptIn: boolean;
}

export interface CommandContribution {
  readonly id: string;
  readonly title: string;
  readonly category?: string | null;
  readonly icon?: string | null;
  readonly defaultShortcut?: string | null;
  readonly when?: string | null;
}

export type PanelLocation = 'left' | 'right' | 'bottom';

export interface PanelContribution {
  readonly id: string;
  readonly title: string;
  readonly icon?: string | null;
  readonly location: PanelLocation;
  readonly entryHtml: string;
  readonly csp: string;
}

export interface ExtensionContributes {
  readonly themes: readonly ThemeContribution[];
  readonly iconThemes: readonly IconThemeContribution[];
  readonly keymaps: readonly KeymapContribution[];
  readonly snippets: readonly SnippetContribution[];
  readonly liveTemplates: readonly SnippetContribution[];
  readonly languages: readonly LanguageContribution[];
  readonly languageServers: readonly LanguageServerContribution[];
  readonly mcpServers: readonly McpServerContribution[];
  readonly commands: readonly CommandContribution[];
  readonly panels: readonly PanelContribution[];
  readonly languagePacks?: readonly unknown[];
  readonly debugAdapters?: readonly unknown[];
  readonly testRunners?: readonly unknown[];
  readonly acpAgents?: readonly unknown[];
  readonly chatSlashCommands?: readonly {
    readonly name: string;
    readonly description: string;
    readonly argumentHint?: string | null;
  }[];
  readonly chatContextProviders?: readonly {
    readonly id: string;
    readonly label: string;
    readonly description: string;
  }[];
}

export interface ExtensionManifest {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly publisher: string;
  readonly description: string;
  readonly license: string;
  readonly icon?: string | null;
  readonly readmePath?: string | null;
  readonly categories: readonly string[];
  readonly engines: ExtensionEngines;
  readonly permissions: readonly ExtensionPermission[];
  readonly activationEvents?: readonly string[];
  readonly wasm?: {
    readonly entry: string;
    readonly witWorld: string;
    readonly sha256?: string | null;
    readonly maxFuel?: number | null;
    readonly maxMemoryMb?: number | null;
    readonly maxExecutionMs?: number | null;
  } | null;
  readonly allowedNetworkHosts?: readonly string[];
  readonly allowedProcesses?: readonly string[];
  readonly contributes: ExtensionContributes;
}

export interface InstalledExtension {
  readonly manifest: ExtensionManifest;
  readonly source: ExtensionSource;
  readonly enabled: boolean;
  readonly installDir?: string | null;
  readonly readmeMarkdown?: string | null;
  readonly issues: readonly ExtensionValidationIssue[];
  readonly valid: boolean;
}

export interface ExtensionRegistryState {
  readonly schemaVersion: number;
  readonly activeProfileId: string;
  readonly disabledByProfile: Readonly<Record<string, readonly string[]>>;
  readonly enabledByProfile: Readonly<Record<string, readonly string[]>>;
  readonly disabledByWorkspace?: Readonly<Record<string, readonly string[]>>;
  readonly localDevPaths: readonly string[];
}

export interface ActiveContributions {
  readonly profileId: string;
  readonly activeExtensionIds: readonly string[];
  readonly themes: readonly ThemeContribution[];
  readonly iconThemes: readonly IconThemeContribution[];
  readonly keymaps: readonly KeymapContribution[];
  readonly snippets: readonly SnippetContribution[];
  readonly liveTemplates: readonly SnippetContribution[];
  readonly languages: readonly LanguageContribution[];
  readonly languageServers: readonly LanguageServerContribution[];
  readonly mcpServers: readonly McpServerContribution[];
  readonly commands: readonly CommandContribution[];
  readonly panels: readonly PanelContribution[];
}

export type ImportSourceIde = 'vsCode' | 'webStorm';

export type ImportItemKind =
  | 'vscodeTheme'
  | 'vscodeSnippets'
  | 'vscodeKeybindings'
  | 'vscodeLaunch'
  | 'vscodeTasks'
  | 'webstormLiveTemplates';

export interface MigrationPreviewItem {
  readonly id: string;
  readonly sourceIde: ImportSourceIde;
  readonly kind: ImportItemKind;
  readonly label: string;
  readonly sourcePath: string;
  readonly itemCount: number;
  readonly selected: boolean;
  readonly warnings: readonly string[];
}

export type ImportPreviewItem = MigrationPreviewItem;

export interface ThemeContrastCheck {
  readonly pairLabel: string;
  readonly foregroundToken: string;
  readonly backgroundToken: string;
  readonly foreground: string;
  readonly background: string;
  readonly ratio: number;
  readonly minRequired: number;
  readonly passesWcagAa: boolean;
}

export interface ImportedThemeTokens {
  readonly id: string;
  readonly name: string;
  readonly mode: ThemeMode;
  readonly uiTokens: Readonly<Record<string, string>>;
  readonly editorTokens: Readonly<Record<string, string>>;
  readonly syntaxTokens: Readonly<Record<string, string>>;
  readonly allTokens: Readonly<Record<string, string>>;
  readonly contrastChecks: readonly ThemeContrastCheck[];
  readonly wcagAaWarnings: readonly string[];
  readonly unmappedKeys: readonly string[];
}

export interface ImportedSnippet {
  readonly id: string;
  readonly name: string;
  readonly prefix: string;
  readonly language: string;
  readonly body: readonly string[];
  readonly description: string;
  readonly sourceIde: ImportSourceIde;
  readonly reformat: boolean;
  readonly placeholders: readonly string[];
}

export type ExtensionKeymapConflictKind = 'actionCollision' | 'systemShortcut';

export interface ExtensionKeymapConflict {
  readonly shortcut: string;
  readonly kind: ExtensionKeymapConflictKind;
  readonly actionIds: readonly string[];
  readonly message: string;
}

export interface ImportedKeybinding {
  readonly sourceCommand: string;
  readonly actionId: string;
  readonly rawKey: string;
  readonly shortcut: string;
  readonly when: string;
  readonly isRemoval: boolean;
  readonly mapped: boolean;
}

export interface KeybindingImportResult {
  readonly bindings: readonly ImportedKeybinding[];
  readonly conflicts: readonly ExtensionKeymapConflict[];
  readonly warnings: readonly string[];
}

export interface ImportedLaunchConfig {
  readonly name: string;
  readonly request: string;
  readonly adapterType: string;
  readonly program?: string | null;
  readonly args: readonly string[];
  readonly cwd?: string | null;
  readonly env: Readonly<Record<string, string>>;
  readonly preLaunchTask?: string | null;
}

export interface ImportedTaskConfig {
  readonly label: string;
  readonly taskType: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly group?: string | null;
  readonly isBackground: boolean;
  readonly dependsOn: readonly string[];
  readonly problemMatcher: readonly string[];
}

export interface MigrationImportReport {
  readonly sourceDir: string;
  readonly previewItems: readonly MigrationPreviewItem[];
  readonly themes: readonly ImportedThemeTokens[];
  readonly snippets: readonly ImportedSnippet[];
  readonly keybindings: readonly ImportedKeybinding[];
  readonly keybindingConflicts: readonly ExtensionKeymapConflict[];
  readonly launchConfigs: readonly ImportedLaunchConfig[];
  readonly taskConfigs: readonly ImportedTaskConfig[];
  readonly warnings: readonly string[];
  readonly errors: readonly string[];
}

export type MigrationPasteKind =
  'vscodeTheme' | 'vscodeSnippets' | 'vscodeKeybindings' | 'webstormLiveTemplates';

export type ExtensionFilterTab = 'all' | 'installed' | 'builtIn' | 'disabled';

export type ExtensionDetailTab = 'overview' | 'contributions' | 'permissions';

export interface LocalFolderInstallPreview {
  readonly folderPath: string;
  readonly manifest: ExtensionManifest;
  readonly issues: readonly ExtensionValidationIssue[];
  readonly valid: boolean;
}

export interface ExtensionsBackendApi {
  listExtensions(
    profileId?: string,
    workspaceRoot?: string | null,
  ): Promise<readonly InstalledExtension[]>;
  setExtensionEnabled(
    extensionId: string,
    enabled: boolean,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]>;
  reloadExtensions(profileId?: string): Promise<readonly InstalledExtension[]>;
  previewLocalFolderInstall(folderPath: string): Promise<LocalFolderInstallPreview>;
  installFromFolder(folderPath: string, profileId?: string): Promise<InstalledExtension>;
  uninstallExtension(
    extensionId: string,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]>;
  previewMigrationFromFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]>;
  runMigrationFromFolder(
    sourceDir: string,
    selectedIds: readonly string[],
  ): Promise<MigrationImportReport>;
  previewMigrationFromText(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel?: string,
  ): Promise<MigrationImportReport>;
  applyMigrationReport(
    report: MigrationImportReport,
    profileId?: string,
  ): Promise<InstalledExtension>;
}

export const EXTENSIONS_BACKEND_API = new InjectionToken<ExtensionsBackendApi>(
  'DC_EXTENSIONS_BACKEND_API',
);
