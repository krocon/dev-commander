import { InjectionToken } from '@angular/core';

export interface LspPosition {
  readonly line: number;
  readonly character: number;
}

export interface LspRange {
  readonly start: LspPosition;
  readonly end: LspPosition;
}

export interface LspLocation {
  readonly uri: string;
  readonly range: LspRange;
}

export type DiagnosticSeverity = 'error' | 'warning' | 'information' | 'hint';

export interface LspDiagnostic {
  readonly uri: string;
  readonly range: LspRange;
  readonly severity: DiagnosticSeverity;
  readonly code?: string | null;
  readonly source?: string | null;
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

export interface LspWorkspaceEdit {
  readonly changes: Readonly<Record<string, readonly LspTextEdit[]>>;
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
  readonly completionTriggerCharacters: readonly string[];
  readonly completionCommitCharacters: readonly string[];
  readonly completionResolveProvider: boolean;
  readonly signatureHelpTriggerCharacters: readonly string[];
  readonly signatureHelpRetriggerCharacters: readonly string[];
  readonly incrementalSync: boolean;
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
  | 'pythonRuff';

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

export interface LspDecodedSemanticToken {
  readonly line: number;
  readonly startChar: number;
  readonly length: number;
  readonly tokenType: string;
  readonly modifiers: readonly string[];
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
      readonly kind: LspServerKind;
      readonly label?: string | null;
      readonly edit: LspWorkspaceEdit;
    };

export type LspServerState = 'stopped' | 'starting' | 'indexing' | 'ready' | 'error';

export interface LspServerStatus {
  readonly kind: LspServerKind;
  readonly name: string;
  readonly state: LspServerState;
  readonly binaryPath?: string | null;
  readonly workspaceRoot?: string | null;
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
  didOpen?(uri: string, languageId: string, version: number, text: string): Promise<void>;
  didChange?(uri: string, version: number, text: string): Promise<void>;
  didSave?(uri: string, text?: string): Promise<void>;
  didClose?(uri: string): Promise<void>;
  getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]>;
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
  applyWorkspaceEdit?(edit: LspWorkspaceEdit): Promise<readonly string[]>;
  extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]>;
  detectPythonEnvironment?(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult>;
  detectJavaEnvironment?(workspaceRoot?: string): Promise<JavaEnvironmentInfo>;
  cleanJavaWorkspaceCache?(workspaceRoot?: string): Promise<boolean>;
  requestJavaClassfileContents?(uri: string): Promise<string | null>;
}

export const LSP_BACKEND_API = new InjectionToken<LspBackendApi>('DC_LSP_BACKEND_API');
