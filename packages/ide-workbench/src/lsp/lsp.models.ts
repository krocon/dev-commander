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

export interface LspCompletionItem {
  readonly label: string;
  readonly kind: CompletionItemKind;
  readonly detail?: string | null;
  readonly documentation?: string | null;
  readonly insertText?: string | null;
  readonly insertTextFormat?: number | null;
  readonly additionalTextEdits: readonly LspTextEdit[];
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

export type LspServerKind = 'typeScript' | 'angular' | 'vue' | 'rustAnalyzer';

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

export interface LspBackendApi {
  listServerStatuses(): Promise<readonly LspServerStatus[]>;
  restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus>;
  getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]>;
  requestCompletion(uri: string, position: LspPosition): Promise<readonly LspCompletionItem[]>;
  requestHover(uri: string, position: LspPosition): Promise<LspHover | null>;
  requestCodeActions(
    uri: string,
    range: LspRange,
    diagnostics: readonly LspDiagnostic[],
  ): Promise<readonly LspCodeAction[]>;
  extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]>;
}

export const LSP_BACKEND_API = new InjectionToken<LspBackendApi>('DC_LSP_BACKEND_API');
