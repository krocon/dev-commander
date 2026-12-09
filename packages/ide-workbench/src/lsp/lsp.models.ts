import { InjectionToken } from '@angular/core';

/**
 * 1-based editor coordinates (line >= 1, column >= 1 in Unicode scalar values).
 * Wire UTF-8 / UTF-16 position encoding conversions live exclusively in Rust (`crates/dc-lsp`).
 */
export interface LspPosition {
  readonly line: number;
  readonly column: number;
}

export interface LspRange {
  readonly start: LspPosition;
  readonly end: LspPosition;
}

export interface LspLocation {
  readonly uri: string;
  readonly range: LspRange;
}

export type PositionEncoding = 'utf-8' | 'utf-16' | 'utf-32';

export type DiagnosticSeverity = 'error' | 'warning' | 'information' | 'hint';

export interface LspDiagnostic {
  readonly uri: string;
  readonly range: LspRange;
  readonly severity: DiagnosticSeverity;
  readonly code?: string | null;
  readonly source?: string | null;
  readonly serverKind?: LspServerKind | null;
  readonly message: string;
  readonly tags: readonly string[];
}

export type CompletionItemKind =
  | 'text'
  | 'method'
  | 'function'
  | 'constructor'
  | 'field'
  | 'variable'
  | 'class'
  | 'interface'
  | 'module'
  | 'property'
  | 'unit'
  | 'value'
  | 'enum'
  | 'keyword'
  | 'snippet'
  | 'color'
  | 'file'
  | 'reference'
  | 'folder'
  | 'enumMember'
  | 'constant'
  | 'struct'
  | 'event'
  | 'operator'
  | 'typeParameter';

export interface LspTextEdit {
  readonly range: LspRange;
  readonly newText: string;
}

export type LspResourceOperation =
  | {
      readonly kind: 'createFile';
      readonly uri: string;
      readonly overwrite: boolean;
      readonly ignoreIfExists: boolean;
    }
  | {
      readonly kind: 'renameFile';
      readonly oldUri: string;
      readonly newUri: string;
      readonly overwrite: boolean;
      readonly ignoreIfExists: boolean;
    }
  | {
      readonly kind: 'deleteFile';
      readonly uri: string;
      readonly recursive: boolean;
      readonly ignoreIfNotExists: boolean;
    };

export type LspResourceOperationKind = 'createFile' | 'renameFile' | 'deleteFile';

export type LspDocumentChangeStep =
  | {
      readonly stepKind: 'textEdits';
      readonly uri: string;
      readonly edits: readonly LspTextEdit[];
    }
  | {
      readonly stepKind: 'resourceOp';
      readonly operation: LspResourceOperation;
    };

export interface LspWorkspaceEdit {
  readonly changes: Readonly<Record<string, readonly LspTextEdit[]>>;
  readonly resourceOperations?: readonly LspResourceOperation[];
  readonly orderedOperations?: readonly LspDocumentChangeStep[];
}

export interface LspWorkspaceEditFilePreview {
  readonly uri: string;
  readonly path: string;
  readonly editCount: number;
  readonly beforeSnippet: string;
  readonly afterSnippet: string;
}

export interface LspResourceOperationPreview {
  readonly kind: LspResourceOperationKind;
  readonly path: string;
  readonly targetPath?: string | null;
  readonly detail: string;
}

export interface LspWorkspaceEditPreview {
  readonly label?: string | null;
  readonly fileEdits: readonly LspWorkspaceEditFilePreview[];
  readonly resourceOperations: readonly LspResourceOperationPreview[];
  readonly warnings: readonly string[];
}

export interface PendingApplyEditRequest {
  readonly editId: string | null;
  readonly kind: LspServerKind | null;
  readonly label: string;
  readonly edit: LspWorkspaceEdit;
  readonly preview: LspWorkspaceEditPreview;
  readonly applying: boolean;
  readonly error: string | null;
}

export interface LspCompletionLabelDetails {
  readonly detail?: string | null;
  readonly description?: string | null;
}

export type LspCompletionTextEdit =
  | {
      readonly kind: 'textEdit';
      readonly range: LspRange;
      readonly newText: string;
    }
  | {
      readonly kind: 'insertReplace';
      readonly newText: string;
      readonly insert: LspRange;
      readonly replace: LspRange;
    };

/**
 * LSP 3.17 CompletionContext: `triggerKind` 1 = Invoked, 2 = TriggerCharacter, 3 = TriggerForIncompleteCompletions.
 */
export interface LspCompletionContext {
  readonly triggerKind: 1 | 2 | 3;
  readonly triggerCharacter?: string | null;
}

export interface LspCompletionList {
  readonly isIncomplete: boolean;
  readonly items: readonly LspCompletionItem[];
}

export interface LspServerCapabilitiesSummary {
  readonly positionEncoding?: PositionEncoding;
  readonly completionTriggerCharacters: readonly string[];
  readonly completionCommitCharacters: readonly string[];
  readonly completionResolveProvider: boolean;
  readonly signatureHelpTriggerCharacters: readonly string[];
  readonly signatureHelpRetriggerCharacters: readonly string[];
  readonly incrementalSync: boolean;
  readonly saveIncludeText?: boolean;
  readonly supportsPullDiagnostics?: boolean;
  readonly supportsWorkspacePullDiagnostics?: boolean;
  readonly supportsFormatting?: boolean;
  readonly supportsSemanticTokensDelta?: boolean;
  readonly supportsImplementation?: boolean;
  readonly supportsTypeDefinition?: boolean;
  readonly supportsDocumentHighlight?: boolean;
  readonly supportsFoldingRange?: boolean;
  readonly supportsSelectionRange?: boolean;
  readonly supportsDocumentLink?: boolean;
  readonly supportsLinkedEditing?: boolean;
  readonly supportsCallHierarchy?: boolean;
  readonly supportsTypeHierarchy?: boolean;
  readonly supportsPrepareRename?: boolean;
  readonly supportsWorkspaceFoldersChange?: boolean;
}

export interface LspCompletionItem {
  readonly label: string;
  readonly kind: CompletionItemKind;
  readonly labelDetails?: LspCompletionLabelDetails | null;
  readonly detail?: string | null;
  readonly documentation?: string | null;
  readonly sortText?: string | null;
  readonly filterText?: string | null;
  readonly preselect?: boolean;
  readonly deprecated?: boolean;
  readonly insertText?: string | null;
  readonly insertTextFormat?: number | null;
  readonly textEdit?: LspCompletionTextEdit | null;
  readonly additionalTextEdits: readonly LspTextEdit[];
  readonly commitCharacters?: readonly string[];
  readonly serverKind?: LspServerKind | null;
  readonly sourceLabel?: string | null;
  readonly data?: unknown;
}

export interface LspHover {
  readonly contents: string;
  readonly range?: LspRange | null;
}

export interface LspCodeAction {
  readonly title: string;
  readonly kind?: string | null;
  readonly isPreferred: boolean;
  readonly edit?: LspWorkspaceEdit | null;
  readonly serverKind?: LspServerKind | null;
}

export interface LspInlayHint {
  readonly position: LspPosition;
  readonly label: string;
  readonly kind?: string | null;
  readonly paddingLeft: boolean;
  readonly paddingRight: boolean;
}

export interface LspProgressStatus {
  readonly token: string;
  readonly title: string;
  readonly message?: string | null;
  readonly percentage?: number | null;
  readonly done: boolean;
}

export type LspServerKind =
  | 'typeScript'
  | 'eslint'
  | 'angular'
  | 'vue'
  | 'rustAnalyzer'
  | 'java'
  | 'html'
  | 'css'
  | 'json'
  | 'tailwind'
  | 'svelte'
  | 'sql'
  | 'python'
  | 'pythonRuff'
  | 'go'
  | 'clangd'
  | 'cSharp'
  | 'php'
  | 'ruby'
  | 'kotlin'
  | 'swift'
  | 'bash'
  | 'yaml'
  | 'toml'
  | 'dockerfile'
  | 'lua'
  | 'zig'
  | 'terraform'
  | 'graphQl'
  | 'protobuf'
  | 'custom';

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

export interface LspParameterInfo {
  readonly label: string;
  readonly documentation?: string | null;
}

export interface LspSignatureInfo {
  readonly label: string;
  readonly documentation?: string | null;
  readonly parameters: readonly LspParameterInfo[];
}

export interface LspSignatureHelp {
  readonly signatures: readonly LspSignatureInfo[];
  readonly activeSignature: number;
  readonly activeParameter: number;
}

export interface LspPrepareRenameResult {
  readonly range: LspRange;
  readonly placeholder?: string | null;
  readonly defaultBehavior?: boolean;
}

export interface LspCodeLens {
  readonly range: LspRange;
  readonly title: string;
  readonly command?: string | null;
  readonly arguments: readonly unknown[];
}

export interface LspDocumentSymbol {
  readonly name: string;
  readonly detail?: string | null;
  readonly kind: number;
  readonly range: LspRange;
  readonly selectionRange: LspRange;
  readonly children: readonly LspDocumentSymbol[];
}

export interface LspSymbolInformation {
  readonly name: string;
  readonly kind: number;
  readonly location: LspLocation;
  readonly containerName?: string | null;
}

export interface LspCallHierarchyItem {
  readonly name: string;
  readonly kind: number;
  readonly uri: string;
  readonly range: LspRange;
  readonly selectionRange: LspRange;
  readonly detail?: string | null;
  readonly raw?: unknown;
}

export interface LspCallHierarchyCall {
  readonly item: LspCallHierarchyItem;
  readonly fromRanges: readonly LspRange[];
}

export interface LspCallHierarchyResult {
  readonly root?: LspCallHierarchyItem | null;
  readonly incoming: readonly LspCallHierarchyCall[];
  readonly outgoing: readonly LspCallHierarchyCall[];
}

export interface LspTypeHierarchyItem {
  readonly name: string;
  readonly kind: number;
  readonly uri: string;
  readonly range: LspRange;
  readonly selectionRange: LspRange;
  readonly detail?: string | null;
  readonly raw?: unknown;
}

export interface LspTypeHierarchyResult {
  readonly root?: LspTypeHierarchyItem | null;
  readonly supertypes: readonly LspTypeHierarchyItem[];
  readonly subtypes: readonly LspTypeHierarchyItem[];
}

export interface LspLinkedEditingRanges {
  readonly ranges: readonly LspRange[];
  readonly wordPattern?: string | null;
}

export type LspDocumentHighlightKind = 'text' | 'read' | 'write';

export interface LspDocumentHighlight {
  readonly range: LspRange;
  readonly kind: LspDocumentHighlightKind;
}

export type LspFoldingRangeKind = 'comment' | 'imports' | 'region';

export interface LspFoldingRange {
  readonly startLine: number;
  readonly endLine: number;
  readonly kind?: LspFoldingRangeKind | null;
  readonly collapsedText?: string | null;
}

export interface LspSelectionRange {
  readonly range: LspRange;
  readonly parent?: LspSelectionRange | null;
}

export interface LspDocumentLink {
  readonly range: LspRange;
  readonly target?: string | null;
  readonly tooltip?: string | null;
}

export interface LspPullDiagnosticsResult {
  readonly uri: string;
  readonly resultId?: string | null;
  readonly unchanged: boolean;
  readonly usedPullProtocol: boolean;
  readonly diagnostics: readonly LspDiagnostic[];
}

export interface LspWorkspaceDiagnosticsResult {
  readonly usedPullProtocol: boolean;
  readonly documents: readonly LspPullDiagnosticsResult[];
  readonly diagnostics: readonly LspDiagnostic[];
}

export interface LspDecodedSemanticToken {
  readonly line: number;
  readonly startChar: number;
  readonly length: number;
  readonly tokenType: string;
  readonly modifiers?: readonly string[];
}

export type LspEvent =
  | {
      readonly type: 'diagnostics';
      readonly kind: LspServerKind;
      readonly uri: string;
      readonly diagnostics: readonly LspDiagnostic[];
    }
  | {
      readonly type: 'progress';
      readonly kind: LspServerKind;
      readonly progress: LspProgressStatus;
    }
  | {
      readonly type: 'statusChanged';
      readonly status: LspServerStatus;
    }
  | {
      readonly type: 'logMessage';
      readonly kind: LspServerKind;
      readonly message: string;
    }
  | {
      readonly type: 'applyEdit';
      readonly editId: string;
      readonly kind: LspServerKind;
      readonly label?: string | null;
      readonly edit: LspWorkspaceEdit;
    };

export type LspServerState = 'stopped' | 'starting' | 'indexing' | 'ready' | 'error';

export interface LspServerStatus {
  readonly kind: LspServerKind;
  readonly serverId?: string | null;
  readonly name: string;
  readonly version?: string | null;
  readonly state: LspServerState;
  readonly binaryPath?: string | null;
  readonly workspaceRoot?: string | null;
  readonly positionEncoding?: PositionEncoding;
  readonly progress?: LspProgressStatus | null;
  readonly message?: string | null;
  readonly restartCount: number;
}

export type RustRunnableKind = 'main' | 'test' | 'asyncTest';

export interface RustRunnableTarget {
  readonly kind: RustRunnableKind;
  readonly name: string;
  readonly line: number;
  readonly command: string;
  readonly args: readonly string[];
}

export type ProblemsScope = 'file' | 'project';

export type ProblemsSeverityFilter = 'all' | 'error' | 'warning' | 'info';

export type InspectionHealth = 'clean' | 'info' | 'warnings' | 'errors';

export type LspCompletionCaseSensitivity = 'firstLetter' | 'all' | 'none';

export interface LspCompletionRankCandidate {
  readonly label: string;
  readonly filterText?: string | null;
  readonly sortText?: string | null;
  readonly kind?: string | null;
  readonly scopeDistance?: number | null;
  readonly matchesExpectedType?: boolean;
  readonly preselect?: boolean;
  readonly deprecated?: boolean;
}

export interface LspScoredCompletion {
  readonly candidate: LspCompletionRankCandidate;
  readonly score: number;
  readonly matchIndices: readonly number[];
  readonly matched: boolean;
}

export interface LspSnippetContext {
  readonly baseIndent: string;
  readonly filePath?: string | null;
  readonly currentLine?: string | null;
  readonly selectedText?: string | null;
  readonly clipboard?: string | null;
  readonly currentYear?: string | null;
  readonly currentMonth?: string | null;
  readonly currentDate?: string | null;
}

export interface LspSnippetTabstopRange {
  readonly startOffset: number;
  readonly endOffset: number;
}

export interface LspSnippetTabstopGroup {
  readonly index: number;
  readonly ranges: readonly LspSnippetTabstopRange[];
  readonly defaultText: string;
  readonly choices: readonly string[];
}

export interface LspParsedSnippet {
  readonly expandedText: string;
  readonly tabstops: readonly LspSnippetTabstopGroup[];
}

export interface LspLiveTemplateEntry {
  readonly trigger: string;
  readonly description: string;
  readonly languages: readonly string[];
  readonly body: string;
  readonly source: 'builtin' | 'user' | 'imported';
  readonly enabled: boolean;
}

export type LspExpectedTypeCategory =
  | 'unknown'
  | 'boolean'
  | 'number'
  | 'string'
  | 'array'
  | 'object'
  | 'function'
  | 'promise'
  | 'option'
  | 'result'
  | 'enum'
  | 'class'
  | 'interface'
  | 'struct'
  | 'custom';

export type LspExpectedTypeContextKind =
  | 'declaration'
  | 'assignment'
  | 'return'
  | 'callArgument'
  | 'condition'
  | 'propertyValue'
  | 'unknown';

export interface LspExpectedTypeHint {
  readonly typeName?: string | null;
  readonly category: LspExpectedTypeCategory;
  readonly contextKind: LspExpectedTypeContextKind;
  readonly isBooleanContext: boolean;
  readonly isNumericContext: boolean;
  readonly confidence: number;
  readonly argIndex?: number | null;
  readonly propertyName?: string | null;
}

export interface LspEditorPos1Based {
  readonly line: number;
  readonly column: number;
}

export interface LspBatchTextEdit {
  readonly start: LspEditorPos1Based;
  readonly end: LspEditorPos1Based;
  readonly newText: string;
  readonly utf16Columns?: boolean;
}

export interface LspStatementCompletionEdit {
  readonly edits: readonly LspBatchTextEdit[];
  readonly nextCaret: LspEditorPos1Based;
  readonly description: string;
  readonly changed: boolean;
}

export interface LspHippieCandidate {
  readonly word: string;
  readonly sourceBufferId?: string | null;
  readonly lineDistance: number;
  readonly aboveCaret: boolean;
}

export interface LspHippieCompletionResult {
  readonly prefix: string;
  readonly replaceStart: LspEditorPos1Based;
  readonly replaceEnd: LspEditorPos1Based;
  readonly candidates: readonly LspHippieCandidate[];
}

export interface LspPathCompletionItem {
  readonly label: string;
  readonly insertText: string;
  readonly kind: string;
  readonly detail?: string | null;
  readonly isDir: boolean;
  readonly replaceStart: LspEditorPos1Based;
  readonly replaceEnd: LspEditorPos1Based;
}

export interface LspBackendApi {
  readonly isDesktopLive?: boolean;
  setWorkspaceRoot?(root: string): void;
  listServerStatuses(): Promise<readonly LspServerStatus[]>;
  startServer?(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus>;
  stopServer?(kind: LspServerKind): Promise<void>;
  restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus>;
  subscribeEvents?(onEvent: (event: LspEvent) => void): Promise<void>;
  getLogs?(kind: LspServerKind): Promise<readonly string[]>;
  updateWorkspaceFolders?(folders: readonly string[]): Promise<void>;
  setFormattingPriority?(languageId: string, order: readonly LspServerKind[]): Promise<void>;
  getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]>;
  pullDiagnostics?(uri: string): Promise<LspPullDiagnosticsResult>;
  pullWorkspaceDiagnostics?(): Promise<LspWorkspaceDiagnosticsResult>;
  requestCompletion(
    uri: string,
    position: LspPosition,
    context?: LspCompletionContext,
  ): Promise<LspCompletionList | readonly LspCompletionItem[]>;
  resolveCompletionItem?(uri: string, item: LspCompletionItem): Promise<LspCompletionItem>;
  getServerCapabilities?(uri: string): Promise<LspServerCapabilitiesSummary | null>;
  rankCompletions?(
    language: string,
    prefix: string,
    candidates: readonly LspCompletionRankCandidate[],
    caseSensitivity?: LspCompletionCaseSensitivity,
    filterNonMatching?: boolean,
  ): Promise<readonly LspScoredCompletion[]>;
  recordCompletionSelection?(language: string, symbol: string): Promise<void>;
  resetCompletionFrecency?(): Promise<void>;
  parseSnippet?(
    body: string,
    context: LspSnippetContext,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspParsedSnippet>;
  loadLiveTemplates?(): Promise<readonly LspLiveTemplateEntry[]>;
  saveLiveTemplates?(templates: readonly LspLiveTemplateEntry[]): Promise<void>;
  analyzeExpectedType?(
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<LspExpectedTypeHint>;
  completeStatement?(
    text: string,
    language: string,
    position: LspEditorPos1Based,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspStatementCompletionEdit>;
  hippieCandidates?(
    text: string,
    position: LspEditorPos1Based,
    otherBuffers?: readonly (readonly [string, string])[],
    maxCandidates?: number,
  ): Promise<LspHippieCompletionResult>;
  pathCompletions?(
    workspaceRoot: string,
    filePath: string,
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<readonly LspPathCompletionItem[]>;
  requestHover(uri: string, position: LspPosition): Promise<LspHover | null>;
  requestSignatureHelp?(uri: string, position: LspPosition): Promise<LspSignatureHelp | null>;
  requestDefinition?(uri: string, position: LspPosition): Promise<readonly LspLocation[]>;
  requestDeclaration?(uri: string, position: LspPosition): Promise<readonly LspLocation[]>;
  requestTypeDefinition?(uri: string, position: LspPosition): Promise<readonly LspLocation[]>;
  requestImplementation?(uri: string, position: LspPosition): Promise<readonly LspLocation[]>;
  requestReferences?(
    uri: string,
    position: LspPosition,
    includeDeclaration?: boolean,
  ): Promise<readonly LspLocation[]>;
  requestPrepareRename?(uri: string, position: LspPosition): Promise<LspPrepareRenameResult | null>;
  requestRename?(
    uri: string,
    position: LspPosition,
    newName: string,
  ): Promise<LspWorkspaceEdit | null>;
  requestCodeActions(
    uri: string,
    range: LspRange,
    diagnostics: readonly LspDiagnostic[],
  ): Promise<readonly LspCodeAction[]>;
  requestInlayHints?(uri: string, range: LspRange): Promise<readonly LspInlayHint[]>;
  requestFormatting?(
    uri: string,
    tabSize?: number,
    insertSpaces?: boolean,
  ): Promise<readonly LspTextEdit[]>;
  requestSemanticTokens?(uri: string): Promise<readonly LspDecodedSemanticToken[]>;
  requestCodeLens?(uri: string): Promise<readonly LspCodeLens[]>;
  requestDocumentSymbols?(uri: string): Promise<readonly LspDocumentSymbol[]>;
  requestWorkspaceSymbols?(
    query: string,
    kind?: LspServerKind,
  ): Promise<readonly LspSymbolInformation[]>;
  requestCallHierarchy?(uri: string, position: LspPosition): Promise<LspCallHierarchyResult>;
  requestTypeHierarchy?(uri: string, position: LspPosition): Promise<LspTypeHierarchyResult>;
  requestLinkedEditingRange?(
    uri: string,
    position: LspPosition,
  ): Promise<LspLinkedEditingRanges | null>;
  requestDocumentHighlights?(
    uri: string,
    position: LspPosition,
  ): Promise<readonly LspDocumentHighlight[]>;
  requestFoldingRanges?(uri: string): Promise<readonly LspFoldingRange[]>;
  requestSelectionRanges?(
    uri: string,
    positions: readonly LspPosition[],
  ): Promise<readonly LspSelectionRange[]>;
  requestDocumentLinks?(uri: string): Promise<readonly LspDocumentLink[]>;
  previewWorkspaceEdit?(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview>;
  applyWorkspaceEdit?(edit: LspWorkspaceEdit): Promise<readonly string[]>;
  respondApplyEdit?(
    editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
    failureReason?: string | null,
  ): Promise<readonly string[]>;
  extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]>;
  detectPythonEnvironment?(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult>;
  detectJavaEnvironment?(workspaceRoot?: string): Promise<JavaEnvironmentInfo>;
  cleanJavaWorkspaceCache?(workspaceRoot?: string): Promise<boolean>;
  requestJavaClassfileContents?(uri: string): Promise<string | null>;
  listLanguagePacks?(): Promise<readonly LanguagePackStatus[]>;
  suggestLanguagePackForPath?(path: string): Promise<LanguagePackSuggestion>;
  setLanguagePackEnabled?(
    packId: string,
    enabled: boolean,
    workspaceRoot?: string,
  ): Promise<LanguagePackStatus>;
  installLanguagePackExtension?(
    sourcePath: string,
    confirmed: boolean,
    workspaceRoot?: string,
  ): Promise<InstalledLanguagePackResult>;
  uninstallLanguagePackExtension?(packId: string, workspaceRoot?: string): Promise<void>;
  listLspRegistry?(
    workspaceRoot?: string,
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]>;
  installLspServer?(
    serverId: string,
    confirmed: boolean,
    onProgress: (progress: LspInstallProgress) => void,
    workspaceRoot?: string,
  ): Promise<LspInstallResult>;
  uninstallLspServer?(serverId: string, workspaceRoot?: string): Promise<void>;
  loadCustomLspServers?(workspaceRoot?: string): Promise<CustomLspServersSnapshot>;
  saveUserCustomLspServers?(
    servers: readonly CustomLspServerSpec[],
    workspaceRoot?: string,
  ): Promise<readonly CustomLspServerSpec[]>;
  approveProjectLspServer?(
    workspaceRoot: string,
    serverId: string,
    specHash: string,
    approved: boolean,
    confirmed: boolean,
  ): Promise<CustomLspServersSnapshot>;
}

export const LSP_BACKEND_API = new InjectionToken<LspBackendApi>('DC_LSP_BACKEND_API');
