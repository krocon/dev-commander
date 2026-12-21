import { InjectionToken } from '@angular/core';
import {
  computeClientCodeLenses,
  computeClientInlayHints,
} from './editor-inline-decorations.helper';
import type {
  EditorPosition,
  EncodingKind,
  IndentStyle,
  LanguageId,
} from './editor-backend.models';
import type { HippieCompletionResult } from './hippie-completion.helper';
import type { ExpectedTypeHint } from './smart-completion.helper';
import type { StatementCompletionEdit } from './statement-complete.helper';

/** Git working-tree file status used for WebStorm-style file/tab text coloring. */
export type EditorGitFileStatus =
  'clean' | 'modified' | 'added' | 'untracked' | 'ignored' | 'conflict' | 'deleted' | 'renamed';

export interface EditorInlineDiagnostic {
  readonly lineNumber: number;
  readonly severity: 'error' | 'warning' | 'info' | 'hint';
  readonly message: string;
  readonly source?: string;
  readonly code?: string;
}

export interface EditorRemotePresence {
  readonly participantId: string;
  readonly name: string;
  readonly colorToken: string;
  readonly line: number;
  readonly column: number;
  readonly selectionEndLine?: number;
  readonly selectionEndCol?: number;
}

export type EditorTabActionKind =
  | 'copyPathReference'
  | 'openInNewWindow'
  | 'configureEditorTabs'
  | 'closeUnmodifiedTabs'
  | 'closeIgnoredTabs'
  | 'toggleFileBookmark'
  | 'showBookmarks'
  | 'overrideFileType'
  | 'revertFileTypeOverride'
  | 'openInExternalTerminal'
  | 'setDefaultExternalTerminalDir'
  | 'openInFileManager'
  | 'openInBuiltInTerminal'
  | 'openInExternalTerminalSub'
  | 'openInProjectView'
  | 'openInStructureView'
  | 'openInGitLog'
  | 'openInDefaultBrowser'
  | 'localHistoryShow'
  | 'localHistoryShowSelection'
  | 'localHistoryShowProject'
  | 'localHistoryRecentChanges'
  | 'localHistoryPutLabel'
  | 'gitCommitFile'
  | 'gitShowHistory'
  | 'gitShowHistorySelection'
  | 'gitAdd'
  | 'gitShowDiff'
  | 'gitCompareWithRevision'
  | 'gitCompareWithBranch'
  | 'gitShowCurrentRevision'
  | 'gitRollback'
  | 'gitAnnotateBlame'
  /** A command of the `Git >` groups 3 to 7; the command name travels as `payload`. */
  | 'gitCommand'
  | 'renameFile'
  | 'showNpmScripts'
  | 'runPackageInstall'
  | 'addToIgnoreFile'
  | 'removeFromIgnoreFile'
  | 'createGist'
  | 'reopenWithEncoding'
  | 'saveWithEncoding'
  | 'toggleReadOnly';

/** Text shown in a locked read-only tab that has no file behind it (e.g. a Git revision). */
export interface EditorReadOnlySnapshot {
  readonly title: string;
  readonly text: string;
  readonly language?: LanguageId;
  /** Banner text shown while the tab is active. */
  readonly hint: string;
}

export interface EditorTabActionEvent {
  readonly action: EditorTabActionKind;
  readonly bufferId: string;
  readonly title: string;
  readonly path: string | null;
  readonly line?: number;
  readonly column?: number;
  readonly selectionStartLine?: number;
  readonly selectionEndLine?: number;
  readonly payload?: string;
}

export interface EditorLanguageOption {
  readonly id: LanguageId;
  readonly label: string;
  readonly sampleFile: string;
}

export const EDITOR_LANGUAGE_OPTIONS: readonly EditorLanguageOption[] = [
  { id: 'typeScript', label: 'TypeScript', sampleFile: 'file.ts' },
  { id: 'javaScript', label: 'JavaScript', sampleFile: 'file.js' },
  { id: 'json', label: 'JSON / JSONC', sampleFile: 'file.json' },
  { id: 'java', label: 'Java', sampleFile: 'Main.java' },
  { id: 'rust', label: 'Rust', sampleFile: 'file.rs' },
  { id: 'python', label: 'Python', sampleFile: 'main.py' },
  { id: 'sql', label: 'SQL', sampleFile: 'file.sql' },
  { id: 'html', label: 'HTML', sampleFile: 'file.html' },
  { id: 'css', label: 'CSS / SCSS', sampleFile: 'file.css' },
  { id: 'svelte', label: 'Svelte', sampleFile: 'file.svelte' },
  { id: 'xml', label: 'XML / SVG', sampleFile: 'file.xml' },
  { id: 'yaml', label: 'YAML', sampleFile: 'file.yaml' },
  { id: 'toml', label: 'TOML', sampleFile: 'file.toml' },
  { id: 'markdown', label: 'Markdown', sampleFile: 'file.md' },
  { id: 'shell', label: 'Shell Script', sampleFile: 'file.sh' },
  { id: 'dockerfile', label: 'Dockerfile', sampleFile: 'Dockerfile' },
  { id: 'http', label: 'HTTP Request', sampleFile: 'file.http' },
  { id: 'plainText', label: 'Plain Text', sampleFile: 'file.txt' },
];

export interface EditorEncodingOption {
  readonly id: EncodingKind;
  readonly label: string;
  readonly description: string;
}

export const EDITOR_ENCODING_OPTIONS: readonly EditorEncodingOption[] = [
  { id: 'utf8', label: 'UTF-8', description: 'Unicode UTF-8 (recommended default)' },
  { id: 'utf8Bom', label: 'UTF-8 BOM', description: 'Unicode UTF-8 with Byte Order Mark' },
  { id: 'utf16Le', label: 'UTF-16 LE', description: 'Unicode UTF-16 Little Endian' },
  { id: 'utf16Be', label: 'UTF-16 BE', description: 'Unicode UTF-16 Big Endian' },
  { id: 'latin1', label: 'ISO-8859-1', description: 'Western European Latin-1' },
  { id: 'windows1252', label: 'Windows-1252', description: 'Windows Western European' },
  { id: 'shiftJis', label: 'Shift-JIS', description: 'Japanese Shift-JIS' },
  { id: 'eucKr', label: 'EUC-KR', description: 'Korean EUC-KR' },
  { id: 'gb18030', label: 'GB18030', description: 'Chinese GB18030' },
];

export interface EditorTextEdit {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly newText: string;
  /** When true, start/end columns are 1-based UTF-16 code units (LSP coordinates). */
  readonly utf16Columns?: boolean;
}

export interface EditorCompletionLabelDetails {
  readonly detail?: string;
  readonly description?: string;
}

export type EditorCompletionTextEdit =
  | {
      readonly kind: 'textEdit';
      readonly range: { readonly start: EditorPosition; readonly end: EditorPosition };
      readonly newText: string;
      readonly utf16Columns?: boolean;
    }
  | {
      readonly kind: 'insertReplace';
      readonly newText: string;
      readonly insert: { readonly start: EditorPosition; readonly end: EditorPosition };
      readonly replace: { readonly start: EditorPosition; readonly end: EditorPosition };
      readonly utf16Columns?: boolean;
    };

export interface EditorCompletionRequestOptions {
  readonly triggerKind?: 1 | 2 | 3;
  readonly triggerCharacter?: string;
  readonly secondInvocation?: boolean;
  readonly smartMode?: boolean;
}

export interface EditorCompletionListResult {
  readonly isIncomplete: boolean;
  readonly items: readonly EditorCompletionItem[];
  readonly smartMode?: boolean;
  readonly expectedTypeName?: string | null;
  readonly smartFallbackMessage?: string;
  readonly isPathCompletion?: boolean;
}

export type EditorResourceOperation =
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

export interface EditorWorkspaceEditPayload {
  readonly changes: Readonly<Record<string, readonly EditorTextEdit[]>>;
  readonly resourceOperations?: readonly EditorResourceOperation[];
  readonly orderedOperations?: readonly unknown[];
  readonly label?: string;
}

export type EditorPeekMode =
  'definition' | 'declaration' | 'typeDefinition' | 'implementation' | 'references';

export interface EditorPrepareRenameResult {
  readonly range: { readonly start: EditorPosition; readonly end: EditorPosition };
  readonly placeholder?: string;
  readonly defaultBehavior?: boolean;
}

export interface EditorLinkedEditingRanges {
  readonly ranges: readonly { readonly start: EditorPosition; readonly end: EditorPosition }[];
  readonly wordPattern?: string | null;
}

export type EditorDocumentHighlightKind = 'text' | 'read' | 'write';

export interface EditorDocumentHighlight {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly kind: EditorDocumentHighlightKind;
}

export interface EditorSelectionRangeNode {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly parent?: EditorSelectionRangeNode | null;
}

export interface EditorDocumentLink {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly target?: string | null;
  readonly tooltip?: string | null;
}

export interface EditorFoldingRange {
  readonly startLine: number;
  readonly endLine: number;
  readonly kind?: string | null;
}

export interface EditorCompletionItem {
  readonly label: string;
  readonly kind: string;
  readonly labelDetails?: EditorCompletionLabelDetails;
  readonly detail?: string;
  readonly documentation?: string;
  readonly sortText?: string;
  readonly filterText?: string;
  readonly preselect?: boolean;
  readonly deprecated?: boolean;
  readonly insertText: string;
  readonly isSnippet?: boolean;
  readonly textEdit?: EditorCompletionTextEdit;
  readonly additionalTextEdits?: readonly EditorTextEdit[];
  readonly commitCharacters?: readonly string[];
  readonly autoImport?: string;
  /** Optional 1-based column on the active line from which replacement should start (used by postfix expansion). */
  readonly replaceStartCol?: number;
  /** True when the server supports `completionItem/resolve` and full docs/auto-imports are pending. */
  readonly needsResolve?: boolean;
  /** Character indices in `label` matching the active prefix for `<mark>` highlighting. */
  readonly matchIndices?: readonly number[];
  /** Whether the candidate matches the expected target type at the caret (used in Smart Completion). */
  readonly matchesExpectedType?: boolean;
  /** Short source badge identifying which language server produced this item (e.g. TS, ESLint, Ruff). */
  readonly sourceLabel?: string;
  /** Opaque LSP payload preserved for `completionItem/resolve`. */
  readonly rawLspItem?: unknown;
}

export interface EditorSignatureInfo {
  readonly label: string;
  readonly parameters: readonly string[];
  readonly documentation?: string;
}

export interface EditorSignatureHelp {
  readonly signatures: readonly EditorSignatureInfo[];
  readonly activeSignature: number;
  readonly activeParameter: number;
}

export interface EditorHoverCard {
  readonly symbol: string;
  readonly signature: string;
  readonly documentation: string;
  readonly diagnostic?: string | null;
  readonly lineNumber: number;
  readonly column: number;
}

export interface EditorCodeActionItem {
  readonly id: string;
  readonly title: string;
  readonly category: 'quickfix' | 'refactor' | 'source' | 'ai';
  readonly replacement?: {
    readonly start: EditorPosition;
    readonly end: EditorPosition;
    readonly text: string;
  };
  readonly workspaceEdit?: EditorWorkspaceEditPayload;
}

export interface EditorPeekLocation {
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly symbolName: string;
  readonly snippetLines: readonly { readonly lineNumber: number; readonly text: string }[];
}

export interface EditorInlayHint {
  readonly lineNumber: number;
  readonly column: number;
  readonly label: string;
  readonly kind: 'parameter' | 'type';
}

export interface EditorCodeLens {
  readonly lineNumber: number;
  readonly label: string;
  readonly commandId: string;
  readonly payload?: string;
}

export interface EditorGitHunk {
  readonly startLine: number;
  readonly endLine: number;
  readonly kind: 'added' | 'modified' | 'deleted';
  readonly originalLines: readonly string[];
}

export interface EditorBlameAnnotation {
  readonly lineNumber: number;
  readonly author: string;
  readonly relativeTime: string;
  readonly summary: string;
  readonly commitHash: string;
}

export interface EditorBreakpoint {
  readonly lineNumber: number;
  readonly kind: 'line' | 'conditional' | 'logpoint';
  readonly condition?: string;
  readonly hitCondition?: string;
  readonly logMessage?: string;
  readonly enabled: boolean;
}

export interface EditorBookmarkMarker {
  readonly id: string;
  readonly lineNumber: number;
  readonly mnemonic?: string;
  readonly description?: string;
}

export interface EditorInlineDebugValue {
  readonly lineNumber: number;
  readonly label: string;
  readonly changed?: boolean;
}

export interface EditorCoverageLine {
  readonly lineNumber: number;
  readonly status: 'covered' | 'partial' | 'uncovered';
  readonly hits: number;
}

export interface EditorTestGutterMarker {
  readonly lineNumber: number;
  readonly testId: string;
  readonly testName: string;
  readonly fullName: string;
  readonly framework?: string;
  readonly supportsDebug?: boolean;
  readonly status: 'pending' | 'running' | 'passed' | 'failed' | 'skipped' | 'error';
}

export interface EditorLiveTemplate {
  readonly trigger: string;
  readonly description: string;
  readonly languages: readonly LanguageId[];
  readonly body: string;
}

export const BUILTIN_LIVE_TEMPLATES: readonly EditorLiveTemplate[] = [
  {
    trigger: 'clg',
    description: 'Console log statement',
    languages: ['typeScript', 'javaScript'],
    body: "console.log('$1', $2);",
  },
  {
    trigger: 'afn',
    description: 'Async arrow function',
    languages: ['typeScript', 'javaScript'],
    body: 'const $1 = async ($2) => {\n  $0\n};',
  },
  {
    trigger: 'ngcomp',
    description: 'Angular 22 zoneless component',
    languages: ['typeScript'],
    body: "@Component({\n  selector: 'dc-$1',\n  template: `<div>$0</div>`,\n})\nexport class $2Component {}",
  },
  {
    trigger: 'desc',
    description: 'Vitest describe/it test block',
    languages: ['typeScript', 'javaScript'],
    body: "describe('$1', () => {\n  it('$2', () => {\n    $0\n  });\n});",
  },
  {
    trigger: 'rtest',
    description: 'Rust #[test] unit test function',
    languages: ['rust'],
    body: '#[test]\nfn $1() {\n    $0\n}',
  },
  {
    trigger: 'rmatch',
    description: 'Rust match expression',
    languages: ['rust'],
    body: 'match $1 {\n    $2 => $0,\n    _ => todo!(),\n}',
  },
  {
    trigger: 'selsql',
    description: 'SQL SELECT query',
    languages: ['sql'],
    body: 'SELECT $1\nFROM $2\nWHERE $0;',
  },
  {
    trigger: 'psvm',
    description: 'Java public static void main entrypoint',
    languages: ['java'],
    body: 'public static void main(String[] args) {\n    $0\n}',
  },
  {
    trigger: 'sout',
    description: 'Java System.out.println statement',
    languages: ['java'],
    body: 'System.out.println($1);$0',
  },
  {
    trigger: 'soutv',
    description: 'Java print variable name and value',
    languages: ['java'],
    body: 'System.out.println("${1:value} = " + ${1:value});$0',
  },
  {
    trigger: 'fori',
    description: 'Java indexed for loop',
    languages: ['java'],
    body: 'for (int ${1:i} = 0; $1 < ${2:items.size()}; $1++) {\n    $0\n}',
  },
  {
    trigger: 'iter',
    description: 'Java enhanced for-each loop',
    languages: ['java'],
    body: 'for (${1:var} ${2:item} : ${3:items}) {\n    $0\n}',
  },
  {
    trigger: 'rec',
    description: 'Java 21 public record declaration',
    languages: ['java'],
    body: 'public record ${1:Name}(${2:String value}) {\n    $0\n}',
  },
  {
    trigger: 'junit',
    description: 'JUnit 5 @Test method',
    languages: ['java'],
    body: '@Test\nvoid ${1:shouldWork}() {\n    $0\n}',
  },
];

import { EditorNextEditProposal } from './next-edit.helper';

export interface EditorInlineCompletionTabContext {
  readonly path: string;
  readonly language: string;
  readonly header: string;
}

export interface EditorInlineCompletionRecentEdit {
  readonly filePath: string;
  readonly line: number;
  readonly snippet: string;
}

/**
 * Context for one inline (ghost text) completion. The editor never materializes the whole
 * document for it: `prefix` / `suffix` are bounded windows around the caret, `imports` and
 * `openTabs` come from the first lines of the respective files.
 */
export interface EditorInlineCompletionRequest {
  readonly requestId: string;
  readonly bufferId: string;
  readonly filePath: string;
  readonly language: LanguageId;
  readonly prefix: string;
  readonly suffix: string;
  readonly position: EditorPosition;
  readonly multiline: boolean;
  readonly maxCandidates: number;
  readonly openTabs?: readonly EditorInlineCompletionTabContext[];
  readonly recentEdits?: readonly EditorInlineCompletionRecentEdit[];
  readonly imports?: readonly string[];
}

export interface EditorNextEditRequest {
  readonly requestId: string;
  readonly bufferId: string;
  readonly filePath: string;
  readonly language: LanguageId;
  readonly documentVersion: number;
  readonly caretLine: number;
  readonly caretColumn: number;
  readonly windowStartLine: number;
  readonly documentWindow: string;
  readonly openFiles?: readonly {
    readonly bufferId: string;
    readonly filePath: string;
    readonly language: string;
    readonly documentVersion: number;
    readonly startLine: number;
    readonly content: string;
  }[];
}

export interface EditorInlineCompletion {
  readonly text: string;
  readonly displayText?: string;
  readonly providerLabel?: string;
  readonly model?: string;
  readonly fromCache?: boolean;
}

export interface EditorIntelligenceProvider {
  provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
    options?: EditorCompletionRequestOptions,
  ): Promise<readonly EditorCompletionItem[]>;
  provideCompletionList?(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
    options?: EditorCompletionRequestOptions,
  ): Promise<EditorCompletionListResult>;
  resolveCompletionItem?(
    item: EditorCompletionItem,
    filePath?: string,
  ): Promise<EditorCompletionItem>;
  recordCompletionSelection?(language: LanguageId, symbol: string): void;
  getCompletionTriggerCharacters?(filePath?: string): Promise<readonly string[]>;
  provideHover(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorHoverCard | null>;
  provideSignatureHelp(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorSignatureHelp | null>;
  provideCodeActions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<readonly EditorCodeActionItem[]>;
  providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
    mode?: EditorPeekMode,
  ): Promise<readonly EditorPeekLocation[]>;
  prepareRename?(filePath: string, pos: EditorPosition): Promise<EditorPrepareRenameResult | null>;
  provideLinkedEditingRanges?(
    filePath: string,
    pos: EditorPosition,
  ): Promise<EditorLinkedEditingRanges | null>;
  provideDocumentHighlights?(
    filePath: string,
    pos: EditorPosition,
  ): Promise<readonly EditorDocumentHighlight[]>;
  provideFoldingRanges?(filePath: string): Promise<readonly EditorFoldingRange[]>;
  provideSelectionRanges?(
    filePath: string,
    pos: EditorPosition,
  ): Promise<EditorSelectionRangeNode | null>;
  provideDocumentLinks?(filePath: string): Promise<readonly EditorDocumentLink[]>;
  refreshSemanticTokens?(filePath: string): Promise<boolean>;
  /**
   * Inlay hints for `text`, which is the whole document or, for a buffer without a full-text
   * mirror, only its visible lines. In the second case `lineNumbers[i]` is the document line of
   * the i-th line of `text`, for providers whose source (a language server) addresses the
   * document. The answer always carries 1-based line numbers relative to `text`.
   */
  provideInlayHints(
    text: string,
    language: LanguageId,
    filePath?: string,
    lineNumbers?: readonly number[],
  ): readonly EditorInlayHint[];
  /** Code lenses for `text`; `text`, `lineNumbers` and the answer as for `provideInlayHints`. */
  provideCodeLenses(
    text: string,
    language: LanguageId,
    filePath?: string,
    lineNumbers?: readonly number[],
  ): readonly EditorCodeLens[];
  provideGhostCompletion(text: string, language: LanguageId, pos: EditorPosition): string | null;
  provideInlineCompletionsAsync?(
    request: EditorInlineCompletionRequest,
    abortSignal: AbortSignal,
  ): Promise<readonly EditorInlineCompletion[]>;
  /**
   * Whether `provideInlineCompletionsAsync` can currently produce anything (a model/provider is
   * switched on). While this returns `false` the editor neither schedules a request nor gathers
   * its context from the backend. Providers without the hook count as active.
   */
  isInlineCompletionActive?(): boolean;
  cancelInlineCompletion?(requestId: string): void | Promise<void>;
  provideNextEditAsync?(
    request: EditorNextEditRequest,
    abortSignal: AbortSignal,
  ): Promise<EditorNextEditProposal | null>;
  provideRenameEdit?(
    text: string,
    filePath: string,
    language: LanguageId,
    pos: EditorPosition,
    newName: string,
  ): Promise<EditorWorkspaceEditPayload | null>;
  provideFormatEdits?(
    text: string,
    filePath: string,
    language: LanguageId,
  ): Promise<readonly EditorTextEdit[]>;
  analyzeExpectedType?(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
  ): Promise<ExpectedTypeHint | null>;
  completeCurrentStatement?(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    indentStyle?: IndentStyle,
  ): Promise<StatementCompletionEdit | null>;
  provideHippieCandidates?(
    text: string,
    pos: EditorPosition,
    otherBuffers?: readonly (readonly [string, string])[],
  ): Promise<HippieCompletionResult | null>;
  providePathCompletions?(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<readonly EditorCompletionItem[]>;
}

/**
 * CamelCase & fuzzy matcher: `cra` matches `createApplication`.
 */
export function camelFuzzyMatch(query: string, candidate: string): number {
  const q = query.trim();
  if (!q) return 1;
  const qLow = q.toLowerCase();
  const cLow = candidate.toLowerCase();
  if (cLow === qLow) return 1000;
  if (cLow.startsWith(qLow)) return 700 - candidate.length;

  // CamelCase uppercase initials match (e.g. "cra" -> "createApp")
  let qi = 0;
  let score = 0;
  for (let ci = 0; ci < candidate.length && qi < qLow.length; ci += 1) {
    const ch = candidate[ci] ?? '';
    const isBoundary =
      ci === 0 ||
      (ch >= 'A' && ch <= 'Z') ||
      candidate[ci - 1] === '_' ||
      candidate[ci - 1] === '-';
    if (ch.toLowerCase() === qLow[qi]) {
      score += isBoundary ? 40 : 12;
      qi += 1;
    }
  }
  return qi === qLow.length ? score : 0;
}

/**
 * Lazy wrapper around `DefaultEditorIntelligenceProvider` that keeps synchronous
 * inlay-hint and code-lens heuristics zero-latency while deferring the full
 * fallback completion/hover/symbol-resolution chunk until first async request.
 */
export class LazyDefaultEditorIntelligenceProvider implements EditorIntelligenceProvider {
  private instancePromise: Promise<EditorIntelligenceProvider> | null = null;

  constructor(private readonly readFile?: (filePath: string) => Promise<string | null>) {}

  private load(): Promise<EditorIntelligenceProvider> {
    if (!this.instancePromise) {
      this.instancePromise = import('./editor-intelligence.default').then(
        (m) => new m.DefaultEditorIntelligenceProvider(this.readFile),
      );
    }
    return this.instancePromise;
  }

  async provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
  ): Promise<readonly EditorCompletionItem[]> {
    return (await this.load()).provideCompletions(text, language, pos, prefix, filePath);
  }

  async provideHover(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorHoverCard | null> {
    return (await this.load()).provideHover(text, language, pos, filePath);
  }

  async provideSignatureHelp(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorSignatureHelp | null> {
    return (await this.load()).provideSignatureHelp(text, language, pos, filePath);
  }

  async provideCodeActions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<readonly EditorCodeActionItem[]> {
    return (await this.load()).provideCodeActions(text, language, pos, filePath);
  }

  async providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
    mode?: EditorPeekMode,
  ): Promise<readonly EditorPeekLocation[]> {
    return (await this.load()).providePeekLocations(text, filePath, pos, mode);
  }

  provideInlayHints(text: string, language: LanguageId): readonly EditorInlayHint[] {
    return computeClientInlayHints(text, language);
  }

  provideCodeLenses(text: string, language: LanguageId): readonly EditorCodeLens[] {
    return computeClientCodeLenses(text, language);
  }

  provideGhostCompletion(): string | null {
    return null;
  }
}

export const EDITOR_INTELLIGENCE_PROVIDER = new InjectionToken<EditorIntelligenceProvider>(
  'DC_EDITOR_INTELLIGENCE_PROVIDER',
  {
    providedIn: 'root',
    factory: () => new LazyDefaultEditorIntelligenceProvider(),
  },
);
