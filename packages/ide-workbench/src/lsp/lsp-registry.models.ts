import type { LspServerKind } from './lsp.models';

export type GrammarRuntimeKind = 'native' | 'wasm';
export type LanguagePackSource = 'builtInNative' | 'builtInWasm' | 'extension';

export interface LanguageFileAssociations {
  readonly extensions: readonly string[];
  readonly filenames: readonly string[];
  readonly shebangs: readonly string[];
}

export interface LanguageGrammarSpec {
  readonly kind: GrammarRuntimeKind;
  readonly symbolName: string;
  readonly wasmPath?: string | null;
  readonly sha256?: string | null;
}

export interface LanguageQueryPaths {
  readonly highlights?: string | null;
  readonly folds?: string | null;
  readonly indents?: string | null;
  readonly injections?: string | null;
  readonly outline?: string | null;
  readonly textobjects?: string | null;
}

export interface LanguageEditorConfig {
  readonly lineComment?: string | null;
  readonly blockComment?: readonly [string, string] | null;
  readonly brackets: readonly (readonly [string, string])[];
  readonly autoClosingPairs: readonly (readonly [string, string])[];
  readonly tabSize: number;
  readonly useTabs: boolean;
}

export interface LanguagePackManifest {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly license: string;
  readonly upstream: string;
  readonly fileAssociations: LanguageFileAssociations;
  readonly grammar: LanguageGrammarSpec;
  readonly queries: LanguageQueryPaths;
  readonly editorConfig: LanguageEditorConfig;
  readonly lspServerIds: readonly string[];
  readonly source: LanguagePackSource;
  readonly enabled: boolean;
}

export interface LanguagePackStatus {
  readonly manifest: LanguagePackManifest;
  readonly loaded: boolean;
  readonly hasHighlightsQuery: boolean;
  readonly hasFoldsQuery: boolean;
  readonly hasOutlineQuery: boolean;
  readonly installDir?: string | null;
}

export interface LanguagePackSuggestion {
  readonly filePath: string;
  readonly extension?: string | null;
  readonly activePackId?: string | null;
  readonly disabledPackId?: string | null;
  readonly suggestedPackName?: string | null;
  readonly canInstallViaExtensions: boolean;
  readonly message: string;
}

export interface InstalledLanguagePackResult {
  readonly packId: string;
  readonly version: string;
  readonly sha256: string;
  readonly installDir: string;
  readonly status: LanguagePackStatus;
}

export type LspInstallStrategy =
  'npm' | 'githubRelease' | 'goInstall' | 'cargo' | 'pip' | 'uv' | 'dotnetTool' | 'gem' | 'system';

export type ServerDiscoverySource =
  | 'ideManaged'
  | 'customConfig'
  | 'workspaceNodeModules'
  | 'workspaceVenv'
  | 'systemPath'
  | 'rustup'
  | 'goBin'
  | 'javaEnv';

export interface LspRegistryServerStatus {
  readonly id: string;
  readonly displayName: string;
  readonly serverKind: LspServerKind;
  readonly languages: readonly string[];
  readonly fileExtensions: readonly string[];
  readonly rootMarkers: readonly string[];
  readonly version: string;
  readonly installedVersion?: string | null;
  readonly updateAvailable: boolean;
  readonly license: string;
  readonly homepage: string;
  readonly description: string;
  readonly installStrategy: LspInstallStrategy;
  readonly installed: boolean;
  readonly managedByIde: boolean;
  readonly supportsAutoInstall: boolean;
  readonly matchesActiveFile: boolean;
  readonly requiresRuntime?: string | null;
  readonly runtimeAvailable: boolean;
  readonly source?: ServerDiscoverySource | null;
  readonly resolvedCommand?: string | null;
  readonly installHint: string;
}

export type LspInstallStage =
  'downloading' | 'verifying' | 'extracting' | 'installing' | 'completed' | 'failed';

export interface LspInstallProgress {
  readonly serverId: string;
  readonly stage: LspInstallStage;
  readonly bytesDownloaded: number;
  readonly totalBytes?: number | null;
  readonly message: string;
}

export interface LspInstallResult {
  readonly serverId: string;
  readonly version: string;
  readonly sha256: string;
  readonly installDir: string;
  readonly entrypoint: string;
  readonly status: LspRegistryServerStatus;
}

export interface CustomLspServerSpec {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly languages: readonly string[];
  readonly fileExtensions: readonly string[];
  readonly rootMarkers: readonly string[];
  readonly initializationOptions: unknown;
  readonly env: Readonly<Record<string, string>>;
  readonly enabled: boolean;
}

export interface ProjectLspServerEntry {
  readonly spec: CustomLspServerSpec;
  readonly specHash: string;
  readonly approved: boolean;
  readonly blockedByRestrictedMode: boolean;
}

export interface CustomLspServersSnapshot {
  readonly userServers: readonly CustomLspServerSpec[];
  readonly projectServers: readonly ProjectLspServerEntry[];
  readonly projectConfigPath?: string | null;
  readonly workspaceTrusted: boolean;
}

export type PythonEnvSource =
  'explicitSetting' | 'workspaceVenv' | 'poetry' | 'pdm' | 'uv' | 'conda' | 'pyenv' | 'systemPath';

export interface PythonEnvironment {
  readonly pythonPath: string;
  readonly envName: string;
  readonly source: PythonEnvSource;
  readonly version?: string | null;
  readonly isVirtualEnv: boolean;
  readonly workspaceLocal: boolean;
  readonly trusted: boolean;
  readonly sitePackages?: string | null;
}

export interface PythonEnvDiscoveryResult {
  readonly selected?: PythonEnvironment | null;
  readonly candidates: readonly PythonEnvironment[];
  readonly workspaceTrusted: boolean;
  readonly restrictedSkippedLocalVenvs: readonly string[];
}

export type JavaBuildTool = 'maven' | 'gradle' | 'mavenAndGradle' | 'unmanaged';

export interface JdkInstallation {
  readonly javaHome: string;
  readonly javaBinary: string;
  readonly majorVersion?: number | null;
  readonly versionString?: string | null;
  readonly source: string;
  readonly supported: boolean;
}

export type JdtlsLaunchMode = 'wrapperScript' | 'equinoxLauncherJar';

export interface JdtlsInstallation {
  readonly mode: JdtlsLaunchMode;
  readonly command: string;
  readonly launcherJar?: string | null;
  readonly configDir?: string | null;
  readonly source: string;
}

export interface JavaEnvironmentInfo {
  readonly workspaceRoot: string;
  readonly workspaceTrusted: boolean;
  readonly jdk?: JdkInstallation | null;
  readonly jdkVersionValid: boolean;
  readonly jdtls?: JdtlsInstallation | null;
  readonly buildTool: JavaBuildTool;
  readonly mavenImportEnabled: boolean;
  readonly gradleImportEnabled: boolean;
  readonly dataDir: string;
  readonly ready: boolean;
  readonly installHint: string;
  readonly warnings: readonly string[];
}
