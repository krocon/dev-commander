import { InjectionToken } from '@angular/core';
import { EditorPosition, EncodingKind, IndentStyle, LanguageId } from './editor-backend.api';
import { buildEmmetCompletionItems } from './emmet-completion.helper';
import { HippieCompletionResult } from './hippie-completion.helper';
import { buildJsDocCodeAction, buildJsDocTagCompletions } from './jsdoc.helper';
import { ExpectedTypeHint } from './smart-completion.helper';
import { previewSnippetExpanded } from './snippet-session.helper';
import { StatementCompletionEdit } from './statement-complete.helper';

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
  | 'gitCompareWithHead'
  | 'gitAnnotateBlame'
  | 'renameFile'
  | 'showNpmScripts'
  | 'runPackageInstall'
  | 'addToIgnoreFile'
  | 'removeFromIgnoreFile'
  | 'createGist'
  | 'reopenWithEncoding'
  | 'saveWithEncoding'
  | 'toggleReadOnly';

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

export interface EditorInlineCompletionRequest {
  readonly requestId: string;
  readonly bufferId: string;
  readonly filePath: string;
  readonly language: LanguageId;
  readonly text: string;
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
  provideInlayHints(
    text: string,
    language: LanguageId,
    filePath?: string,
  ): readonly EditorInlayHint[];
  provideCodeLenses(
    text: string,
    language: LanguageId,
    filePath?: string,
  ): readonly EditorCodeLens[];
  provideGhostCompletion(text: string, language: LanguageId, pos: EditorPosition): string | null;
  provideInlineCompletionsAsync?(
    request: EditorInlineCompletionRequest,
    abortSignal: AbortSignal,
  ): Promise<readonly EditorInlineCompletion[]>;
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
 * Expands a postfix trigger (e.g. `user.name.log` -> `console.log(user.name)`) on `lineBeforeCaret`.
 */
export function buildPostfixCompletionItems(
  lineBeforeCaret: string,
  language: LanguageId,
): EditorCompletionItem[] {
  const dotIdx = lineBeforeCaret.lastIndexOf('.');
  if (dotIdx <= 0) {
    return [];
  }
  const suffix = lineBeforeCaret.slice(dotIdx);
  if (!/^\.[A-Za-z]*$/.test(suffix)) {
    return [];
  }
  const exprSlice = lineBeforeCaret.slice(0, dotIdx);
  const exprMatch = /([A-Za-z0-9_$.()[\]]+)$/.exec(exprSlice);
  const target = exprMatch?.[1]?.trim();
  if (!target) {
    return [];
  }
  const replaceStartCol = dotIdx - target.length + 1;

  const escapedTarget = target.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
  const negatedTarget = target.startsWith('!') ? target.slice(1) : `!${target}`;

  const templates =
    language === 'python'
      ? [
          {
            label: '.print',
            detail: `print(${target})`,
            doc: 'Wrap expression in print(...)',
            insertText: `print(${target})$0`,
          },
          {
            label: '.if',
            detail: `if ${target}:`,
            doc: 'Wrap expression in if block',
            insertText: `if ${target}:\n    $0`,
          },
          {
            label: '.not',
            detail: target.startsWith('not ') ? target.slice(4) : `not ${target}`,
            doc: 'Negate boolean expression with not',
            insertText: `${target.startsWith('not ') ? target.slice(4) : `not ${target}`}$0`,
          },
          {
            label: '.for',
            detail: `for item in ${target}:`,
            doc: 'Iterate over expression with for..in',
            insertText: `for \${1:item} in ${target}:\n    $0`,
          },
          {
            label: '.fori',
            detail: `for i, item in enumerate(${target}):`,
            doc: 'Iterate with enumerate(...) index loop',
            insertText: `for \${1:i}, \${2:item} in enumerate(${target}):\n    $0`,
          },
          {
            label: '.len',
            detail: `len(${target})`,
            doc: 'Wrap expression in len(...)',
            insertText: `len(${target})$0`,
          },
          {
            label: '.none',
            detail: `if ${target} is None:`,
            doc: 'Check if expression is None',
            insertText: `if ${target} is None:\n    $0`,
          },
          {
            label: '.notnull',
            detail: `if ${target} is not None:`,
            doc: 'Check if expression is not None',
            insertText: `if ${target} is not None:\n    $0`,
          },
          {
            label: '.return',
            detail: `return ${target}`,
            doc: 'Return expression from function',
            insertText: `return ${target}$0`,
          },
          {
            label: '.var',
            detail: `value = ${target}`,
            doc: 'Assign expression to local variable',
            insertText: `\${1:value} = ${target}$0`,
          },
          {
            label: '.await',
            detail: `await ${target}`,
            doc: 'Await coroutine expression',
            insertText: `await ${target}$0`,
          },
          {
            label: '.try',
            detail: `try: ${target} except Exception as err:`,
            doc: 'Wrap expression in try / except',
            insertText: `try:\n    ${target}\nexcept \${1:Exception} as \${2:err}:\n    $0`,
          },
          {
            label: '.with',
            detail: `with ${target} as ctx:`,
            doc: 'Wrap context manager in with statement',
            insertText: `with ${target} as \${1:ctx}:\n    $0`,
          },
          {
            label: '.list',
            detail: `list(${target})`,
            doc: 'Convert iterable to list(...)',
            insertText: `list(${target})$0`,
          },
        ]
      : language === 'java'
        ? [
            {
              label: '.sout',
              detail: `System.out.println(${target});`,
              doc: 'Print expression with System.out.println',
              insertText: `System.out.println(${target});$0`,
            },
            {
              label: '.soutv',
              detail: `System.out.println("${escapedTarget} = " + ${target});`,
              doc: 'Print expression name and value',
              insertText: `System.out.println("${escapedTarget} = " + ${target});$0`,
            },
            {
              label: '.souf',
              detail: `System.out.printf("%s%n", ${target});`,
              doc: 'Format expression with System.out.printf',
              insertText: `System.out.printf("\${1:%s}%n", ${target});$0`,
            },
            {
              label: '.serr',
              detail: `System.err.println(${target});`,
              doc: 'Print expression to stderr',
              insertText: `System.err.println(${target});$0`,
            },
            {
              label: '.var',
              detail: `var value = ${target};`,
              doc: 'Introduce local var variable',
              insertText: `var \${1:value} = ${target};$0`,
            },
            {
              label: '.field',
              detail: `this.field = ${target};`,
              doc: 'Assign expression to instance field',
              insertText: `this.\${1:field} = ${target};$0`,
            },
            {
              label: '.if',
              detail: `if (${target}) { ... }`,
              doc: 'Wrap expression in if block',
              insertText: `if (${target}) {\n    $0\n}`,
            },
            {
              label: '.else',
              detail: `if (${negatedTarget}) { ... }`,
              doc: 'Wrap negated expression in if (!...) block',
              insertText: `if (${negatedTarget}) {\n    $0\n}`,
            },
            {
              label: '.not',
              detail: negatedTarget,
              doc: 'Negate boolean expression',
              insertText: `${negatedTarget}$0`,
            },
            {
              label: '.null',
              detail: `if (${target} == null) { ... }`,
              doc: 'Check if expression is null',
              insertText: `if (${target} == null) {\n    $0\n}`,
            },
            {
              label: '.nn',
              detail: `if (${target} != null) { ... }`,
              doc: 'Check if expression is non-null',
              insertText: `if (${target} != null) {\n    $0\n}`,
            },
            {
              label: '.for',
              detail: `for (var item : ${target}) { ... }`,
              doc: 'Iterate with enhanced for-each loop',
              insertText: `for (\${1:var} \${2:item} : ${target}) {\n    $0\n}`,
            },
            {
              label: '.fori',
              detail: `for (int i = 0; i < ${target}.size(); i++)`,
              doc: 'Iterate with indexed for loop',
              insertText: `for (int \${1:i} = 0; $1 < ${target}.size(); $1++) {\n    $0\n}`,
            },
            {
              label: '.forr',
              detail: `for (int i = ${target}.size() - 1; i >= 0; i--)`,
              doc: 'Iterate in reverse with indexed for loop',
              insertText: `for (int \${1:i} = ${target}.size() - 1; $1 >= 0; $1--) {\n    $0\n}`,
            },
            {
              label: '.return',
              detail: `return ${target};`,
              doc: 'Return expression from method',
              insertText: `return ${target};$0`,
            },
            {
              label: '.try',
              detail: `try { ${target} } catch (Exception e) { ... }`,
              doc: 'Wrap expression in try / catch',
              insertText: `try {\n    ${target}\n} catch (\${1:Exception} \${2:e}) {\n    $0\n}`,
            },
            {
              label: '.opt',
              detail: `Optional.ofNullable(${target})`,
              doc: 'Wrap expression in Optional.ofNullable(...)',
              insertText: `Optional.ofNullable(${target})$0`,
            },
            {
              label: '.cast',
              detail: `((Type) ${target})`,
              doc: 'Cast expression to target type',
              insertText: `((\${1:Type}) ${target})$0`,
            },
            {
              label: '.inst',
              detail: `if (${target} instanceof Type value) { ... }`,
              doc: 'Pattern-match expression with instanceof',
              insertText: `if (${target} instanceof \${1:Type} \${2:value}) {\n    $0\n}`,
            },
            {
              label: '.synchronized',
              detail: `synchronized (${target}) { ... }`,
              doc: 'Wrap expression in synchronized block',
              insertText: `synchronized (${target}) {\n    $0\n}`,
            },
            {
              label: '.switch',
              detail: `switch (${target}) { case ... -> ... }`,
              doc: 'Expand Java 21 switch expression',
              insertText: `switch (${target}) {\n    case \${1:value} -> $0;\n    default -> throw new IllegalStateException("Unexpected value: " + ${target});\n}`,
            },
            {
              label: '.lambda',
              detail: `(item) -> ${target}`,
              doc: 'Wrap expression in lambda',
              insertText: `(\${1:item}) -> ${target}$0`,
            },
          ]
        : language === 'rust'
          ? [
              {
                label: '.dbg',
                detail: `dbg!(${target})`,
                doc: 'Wrap expression in dbg!()',
                insertText: `dbg!(${target})$0`,
              },
              {
                label: '.println',
                detail: `println!("{:?}", ${target});`,
                doc: 'Print debug representation',
                insertText: `println!("{:?}", ${target});$0`,
              },
              {
                label: '.some',
                detail: `Some(${target})`,
                doc: 'Wrap expression in Option::Some',
                insertText: `Some(${target})$0`,
              },
              {
                label: '.ok',
                detail: `Ok(${target})`,
                doc: 'Wrap expression in Result::Ok',
                insertText: `Ok(${target})`,
              },
              {
                label: '.let',
                detail: `let value = ${target};`,
                doc: 'Bind expression to immutable variable',
                insertText: `let \${1:value} = ${target};$0`,
              },
              {
                label: '.letm',
                detail: `let mut value = ${target};`,
                doc: 'Bind expression to mutable variable',
                insertText: `let mut \${1:value} = ${target};$0`,
              },
              {
                label: '.if',
                detail: `if ${target} { ... }`,
                doc: 'Wrap expression in if block',
                insertText: `if ${target} {\n    $0\n}`,
              },
              {
                label: '.match',
                detail: `match ${target} { ... }`,
                doc: 'Expand match block',
                insertText: `match ${target} {\n    \${1:pattern} => $0,\n    _ => todo!(),\n}`,
              },
            ]
          : [
              {
                label: '.log',
                detail: `console.log(${target})`,
                doc: 'Log expression to console',
                insertText: `console.log(${target})`,
              },
              {
                label: '.if',
                detail: `if (${target}) { ... }`,
                doc: 'Wrap expression in if block',
                insertText: `if (${target}) {\n  $0\n}`,
              },
              {
                label: '.for',
                detail: `for (const item of ${target})`,
                doc: 'Iterate over collection',
                insertText: `for (const \${1:item} of ${target}) {\n  $0\n}`,
              },
              {
                label: '.fori',
                detail: `for (let i = 0; i < ${target}.length; i++)`,
                doc: 'Iterate with indexed for loop',
                insertText: `for (let \${1:i} = 0; $1 < ${target}.length; $1++) {\n  $0\n}`,
              },
              {
                label: '.await',
                detail: `await ${target}`,
                doc: 'Await promise expression',
                insertText: `await ${target}$0`,
              },
              {
                label: '.return',
                detail: `return ${target};`,
                doc: 'Return expression',
                insertText: `return ${target};$0`,
              },
              {
                label: '.const',
                detail: `const value = ${target};`,
                doc: 'Extract const variable',
                insertText: `const \${1:value} = ${target};$0`,
              },
              {
                label: '.let',
                detail: `let value = ${target};`,
                doc: 'Extract let variable',
                insertText: `let \${1:value} = ${target};$0`,
              },
              {
                label: '.try',
                detail: `try { ${target} } catch (err) { ... }`,
                doc: 'Wrap expression in try / catch',
                insertText: `try {\n  ${target}\n} catch (\${1:err}) {\n  $0\n}`,
              },
            ];

  return templates
    .filter((tpl) => tpl.label.startsWith(suffix))
    .map((tpl) => ({
      label: tpl.label,
      kind: 'snippet',
      detail: `Postfix: ${tpl.detail}`,
      documentation: tpl.doc,
      insertText: tpl.insertText,
      isSnippet: true,
      replaceStartCol,
    }));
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

const JAVA_FALLBACK_KEYWORDS: readonly string[] = [
  'abstract',
  'boolean',
  'break',
  'case',
  'catch',
  'class',
  'continue',
  'default',
  'double',
  'else',
  'enum',
  'extends',
  'false',
  'final',
  'finally',
  'for',
  'if',
  'implements',
  'import',
  'instanceof',
  'int',
  'interface',
  'long',
  'new',
  'null',
  'package',
  'permits',
  'private',
  'protected',
  'public',
  'record',
  'return',
  'sealed',
  'static',
  'super',
  'switch',
  'synchronized',
  'this',
  'throw',
  'throws',
  'true',
  'try',
  'var',
  'void',
  'while',
  'yield',
];

const JAVA_FALLBACK_STDLIB: readonly {
  readonly label: string;
  readonly kind: string;
  readonly detail: string;
  readonly documentation: string;
}[] = [
  {
    label: 'String',
    kind: 'class',
    detail: 'java.lang.String',
    documentation: 'Immutable UTF-16 character sequence in `java.lang`.',
  },
  {
    label: 'Object',
    kind: 'class',
    detail: 'java.lang.Object',
    documentation: 'Root of the Java class hierarchy.',
  },
  {
    label: 'System',
    kind: 'class',
    detail: 'java.lang.System',
    documentation:
      'Standard input, output (`System.out`), error (`System.err`), and environment utilities.',
  },
  {
    label: 'List',
    kind: 'interface',
    detail: 'java.util.List<E>',
    documentation: 'Ordered collection interface in `java.util`.',
  },
  {
    label: 'ArrayList',
    kind: 'class',
    detail: 'java.util.ArrayList<E>',
    documentation: 'Resizable-array implementation of `java.util.List`.',
  },
  {
    label: 'Map',
    kind: 'interface',
    detail: 'java.util.Map<K, V>',
    documentation: 'Key-value mapping interface in `java.util`.',
  },
  {
    label: 'HashMap',
    kind: 'class',
    detail: 'java.util.HashMap<K, V>',
    documentation: 'Hash table implementation of `java.util.Map`.',
  },
  {
    label: 'Set',
    kind: 'interface',
    detail: 'java.util.Set<E>',
    documentation: 'Collection containing no duplicate elements in `java.util`.',
  },
  {
    label: 'Optional',
    kind: 'class',
    detail: 'java.util.Optional<T>',
    documentation: 'Container object which may or may not contain a non-null value.',
  },
  {
    label: 'Stream',
    kind: 'interface',
    detail: 'java.util.stream.Stream<T>',
    documentation: 'Sequence of elements supporting sequential and parallel aggregate operations.',
  },
  {
    label: 'Objects',
    kind: 'class',
    detail: 'java.util.Objects',
    documentation: 'Null-safe utility methods (`Objects.requireNonNull`, `Objects.equals`).',
  },
  {
    label: 'Collectors',
    kind: 'class',
    detail: 'java.util.stream.Collectors',
    documentation: 'Implementations of `Collector` for stream reductions.',
  },
  {
    label: 'CompletableFuture',
    kind: 'class',
    detail: 'java.util.concurrent.CompletableFuture<T>',
    documentation: 'Asynchronous `Future` supporting composable completion stages.',
  },
  {
    label: 'Path',
    kind: 'interface',
    detail: 'java.nio.file.Path',
    documentation: 'Cross-platform filesystem path abstraction (`Path.of(...)`).',
  },
  {
    label: 'Files',
    kind: 'class',
    detail: 'java.nio.file.Files',
    documentation: 'Static filesystem I/O utilities in `java.nio.file`.',
  },
  {
    label: 'Override',
    kind: 'interface',
    detail: '@java.lang.Override',
    documentation: 'Indicates a method declaration overrides a supertype method.',
  },
];

export class DefaultEditorIntelligenceProvider implements EditorIntelligenceProvider {
  async provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
  ): Promise<readonly EditorCompletionItem[]> {
    const jsDocTags = buildJsDocTagCompletions(text, language, pos);
    if (jsDocTags.length > 0) {
      return jsDocTags;
    }

    const items: EditorCompletionItem[] = [];
    const seen = new Set<string>();

    // Emmet live suggestions in HTML, Svelte, CSS, JSX/TSX, and Angular inline templates
    const emmetItems = buildEmmetCompletionItems(text, language, pos);
    for (const em of emmetItems) {
      items.push(em);
      seen.add(em.label);
    }

    // Built-in Live Templates (preserving full $1/$0 snippet tabstops!)
    for (const tpl of BUILTIN_LIVE_TEMPLATES) {
      if (tpl.languages.includes(language)) {
        const preview = previewSnippetExpanded(tpl.body);
        items.push({
          label: tpl.trigger,
          kind: 'snippet',
          detail: `Live Template - ${tpl.description}`,
          documentation: `${tpl.description}\n\n\`\`\`${language}\n${preview}\n\`\`\``,
          insertText: tpl.body,
          isSnippet: true,
        });
        seen.add(tpl.trigger);
      }
    }

    // Real postfix completions when line before caret ends with `<expr>.<trigger>`
    if (prefix.includes('.')) {
      const lines = text.split('\n');
      const lineBefore = (lines[pos.line - 1] ?? '').slice(0, Math.max(0, pos.column - 1));
      const postfixItems = buildPostfixCompletionItems(lineBefore, language);
      items.push(...postfixItems);
    }

    // Python keywords & builtins fallback when offline or before LSP warms up
    if (language === 'python' && !prefix.includes('.')) {
      for (const kw of PYTHON_COMPLETION_KEYWORDS) {
        if (!seen.has(kw)) {
          seen.add(kw);
          items.push({
            label: kw,
            kind: 'keyword',
            detail: 'Python keyword',
            documentation: `Python keyword \`${kw}\`.`,
            insertText: kw,
          });
        }
      }
      for (const builtin of PYTHON_COMPLETION_BUILTINS) {
        if (!seen.has(builtin.label)) {
          seen.add(builtin.label);
          items.push({
            label: builtin.label,
            kind: builtin.kind,
            detail: builtin.detail,
            documentation: builtin.doc,
            insertText: builtin.insertText,
            isSnippet: builtin.insertText.includes('$'),
          });
        }
      }
    }

    // Document identifiers
    const regex = /[A-Za-z_$][A-Za-z0-9_$]*/g;
    let m = regex.exec(text);
    while (m) {
      const word = m[0];
      if (word.length >= 2 && !seen.has(word)) {
        seen.add(word);
        const kind = /^[A-Z]/.test(word) ? 'class' : 'variable';
        items.push({
          label: word,
          kind,
          detail: kind === 'class' ? 'Symbol / Type' : 'Identifier',
          documentation: `Local ${kind} \`${word}\` in active document.`,
          insertText: word,
        });
      }
      m = regex.exec(text);
    }

    // Java keyword and core JDK stdlib completion fallback when jdtls is unavailable
    if (language === 'java' && !prefix.includes('.')) {
      for (const kw of JAVA_FALLBACK_KEYWORDS) {
        if (!seen.has(kw)) {
          seen.add(kw);
          items.push({
            label: kw,
            kind: 'keyword',
            detail: 'Java keyword',
            documentation: `Java language keyword \`${kw}\`.`,
            insertText: kw,
          });
        }
      }
      for (const std of JAVA_FALLBACK_STDLIB) {
        if (!seen.has(std.label)) {
          seen.add(std.label);
          items.push({
            label: std.label,
            kind: std.kind,
            detail: std.detail,
            documentation: std.documentation,
            insertText: std.label,
          });
        }
      }
    }

    const q = prefix.includes('.') ? prefix.slice(prefix.lastIndexOf('.')) : prefix;
    return items
      .map((item) => ({ item, score: camelFuzzyMatch(q, item.label) }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score || a.item.label.localeCompare(b.item.label))
      .slice(0, 24)
      .map((entry) => entry.item);
  }

  async provideHover(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
  ): Promise<EditorHoverCard | null> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const idx = Math.max(0, Math.min(pos.column - 1, Math.max(0, line.length - 1)));
    let start = idx;
    let end = idx;
    while (start > 0 && /[A-Za-z0-9_$]/.test(line[start - 1] ?? '')) start -= 1;
    while (end < line.length && /[A-Za-z0-9_$]/.test(line[end] ?? '')) end += 1;
    const symbol = line.slice(start, end);
    if (!symbol) {
      return null;
    }
    const declLine = lines.find((l) =>
      new RegExp(
        `\\b(?:function|class|interface|record|const|let|fn|def|struct|enum|trait)\\s+${symbol}\\b`,
      ).test(l),
    );
    return {
      symbol,
      signature: declLine?.trim() || `${language}: ${symbol}`,
      documentation: declLine
        ? `Declared in active document. Press F12 to jump or Alt+F12 to peek definition.`
        : `Symbol \`${symbol}\` (${language}).`,
      lineNumber: pos.line,
      column: start + 1,
    };
  }

  async provideSignatureHelp(
    text: string,
    _language: LanguageId,
    pos: EditorPosition,
  ): Promise<EditorSignatureHelp | null> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const before = line.slice(0, pos.column - 1);
    const callMatch = /([A-Za-z_$][A-Za-z0-9_$]*)\(([^()]*)$/.exec(before);
    if (!callMatch) {
      return null;
    }
    const fnName = callMatch[1] ?? '';
    const argText = callMatch[2] ?? '';
    const activeParameter = argText.split(',').length - 1;
    const declRegex = new RegExp(`(?:function|fn|def)?\\s*${fnName}\\s*\\(([^)]*)\\)`);
    const declMatch = declRegex.exec(text);
    const rawParams = declMatch?.[1]?.trim() ?? 'arg0: unknown, arg1?: unknown';
    const params = rawParams
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      signatures: [
        {
          label: `${fnName}(${params.join(', ')})`,
          parameters: params,
          documentation: `Signature help for \`${fnName}\`.`,
        },
      ],
      activeSignature: 0,
      activeParameter: Math.max(0, Math.min(activeParameter, Math.max(0, params.length - 1))),
    };
  }

  async provideCodeActions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
  ): Promise<readonly EditorCodeActionItem[]> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const actions: EditorCodeActionItem[] = [];
    const jsDocAction = buildJsDocCodeAction(text, language, pos);
    if (jsDocAction) {
      actions.push(jsDocAction);
    }
    if (line.includes('var ')) {
      actions.push({
        id: 'quickfix.var-to-const',
        title: "Convert 'var' to 'const'",
        category: 'quickfix',
        replacement: {
          start: { line: pos.line, column: 1 },
          end: { line: pos.line, column: line.length + 1 },
          text: line.replace(/\bvar\b/, 'const'),
        },
      });
    }
    if (language === 'rust' && line.includes('.unwrap()')) {
      actions.push({
        id: 'quickfix.unwrap-to-expect',
        title: "Replace '.unwrap()' with '.expect(...)'",
        category: 'quickfix',
        replacement: {
          start: { line: pos.line, column: 1 },
          end: { line: pos.line, column: line.length + 1 },
          text: line.replace('.unwrap()', '.expect("expected value")'),
        },
      });
    }
    actions.push(
      {
        id: 'refactor.extract-const',
        title: 'Extract to constant / variable',
        category: 'refactor',
      },
      { id: 'refactor.rename', title: 'Rename symbol (F2)', category: 'refactor' },
      { id: 'source.organize-imports', title: 'Optimize Imports', category: 'source' },
      { id: 'source.format', title: 'Reformat Document', category: 'source' },
      { id: 'ai.explain-or-fix', title: 'Ask AI to explain or refactor selection', category: 'ai' },
    );
    return actions;
  }

  async providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
  ): Promise<readonly EditorPeekLocation[]> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const idx = Math.max(0, Math.min(pos.column - 1, Math.max(0, line.length - 1)));
    let start = idx;
    let end = idx;
    while (start > 0 && /[A-Za-z0-9_$]/.test(line[start - 1] ?? '')) start -= 1;
    while (end < line.length && /[A-Za-z0-9_$]/.test(line[end] ?? '')) end += 1;
    const symbol = line.slice(start, end);
    if (!symbol) {
      return [];
    }
    const locations: EditorPeekLocation[] = [];
    const wordRe = new RegExp(`\\b${symbol}\\b`);
    for (let i = 0; i < lines.length; i += 1) {
      const m = wordRe.exec(lines[i] ?? '');
      if (m) {
        const from = Math.max(0, i - 2);
        const to = Math.min(lines.length, i + 4);
        const snippetLines = [];
        for (let k = from; k < to; k += 1) {
          snippetLines.push({ lineNumber: k + 1, text: lines[k] ?? '' });
        }
        locations.push({
          filePath,
          line: i + 1,
          column: m.index + 1,
          symbolName: symbol,
          snippetLines,
        });
      }
    }
    return locations;
  }

  provideInlayHints(text: string, language: LanguageId): readonly EditorInlayHint[] {
    if (language !== 'typeScript' && language !== 'javaScript' && language !== 'rust') {
      return [];
    }
    const lines = text.split('\n');
    const hints: EditorInlayHint[] = [];
    for (let i = 0; i < Math.min(lines.length, 400); i += 1) {
      const line = lines[i] ?? '';
      const constMatch = /^\s*(?:export\s+)?(?:const|let)\s+([a-zA-Z_$][\w$]*)\s*=\s*(.+)$/.exec(
        line,
      );
      if (constMatch && !line.includes(':')) {
        const rhs = (constMatch[2] ?? '').trim();
        const inferred =
          rhs.startsWith('"') || rhs.startsWith("'") || rhs.startsWith('`')
            ? ': string'
            : /^(?:true|false)\b/.test(rhs)
              ? ': boolean'
              : /^\d/.test(rhs)
                ? ': number'
                : rhs.startsWith('[')
                  ? ': readonly []'
                  : null;
        if (inferred) {
          const nameIdx = line.indexOf(constMatch[1] ?? '');
          hints.push({
            lineNumber: i + 1,
            column: nameIdx + (constMatch[1]?.length ?? 0) + 1,
            label: inferred,
            kind: 'type',
          });
        }
      }
    }
    return hints;
  }

  provideCodeLenses(text: string, language: LanguageId): readonly EditorCodeLens[] {
    if (
      language !== 'typeScript' &&
      language !== 'javaScript' &&
      language !== 'rust' &&
      language !== 'python'
    ) {
      return [];
    }
    const lines = text.split('\n');
    const lenses: EditorCodeLens[] = [];
    for (let i = 0; i < Math.min(lines.length, 400); i += 1) {
      const trimmed = (lines[i] ?? '').trim();
      const symMatch =
        /^(?:export\s+)?(?:pub\s+)?(?:async\s+)?(?:class|interface|function|fn|def|struct|trait)\s+([A-Za-z_]\w*)/.exec(
          trimmed,
        );
      if (symMatch?.[1]) {
        const name = symMatch[1];
        const refs = Math.max(0, (text.match(new RegExp(`\\b${name}\\b`, 'g'))?.length ?? 1) - 1);
        lenses.push({
          lineNumber: i + 1,
          label: `${refs} ${refs === 1 ? 'reference' : 'references'}`,
          commandId: 'editor.peekReferences',
          payload: name,
        });
      }
      if (
        trimmed.startsWith('#[test]') ||
        trimmed.startsWith('#[tokio::test]') ||
        /^(?:it|test)\(/.test(trimmed) ||
        (language === 'python' && /^(?:async\s+)?def\s+test_[A-Za-z0-9_]*\s*\(/.test(trimmed))
      ) {
        lenses.push({
          lineNumber: i + 1,
          label: 'Run Test | Debug',
          commandId: 'test.runAtLine',
          payload: String(i + 1),
        });
      }
    }
    return lenses;
  }

  provideGhostCompletion(): string | null {
    return null;
  }
}

const PYTHON_COMPLETION_KEYWORDS: readonly string[] = [
  'False',
  'None',
  'True',
  'and',
  'as',
  'assert',
  'async',
  'await',
  'break',
  'case',
  'class',
  'continue',
  'def',
  'del',
  'elif',
  'else',
  'except',
  'finally',
  'for',
  'from',
  'global',
  'if',
  'import',
  'in',
  'is',
  'lambda',
  'match',
  'nonlocal',
  'not',
  'or',
  'pass',
  'raise',
  'return',
  'try',
  'while',
  'with',
  'yield',
];

const PYTHON_COMPLETION_BUILTINS: readonly {
  readonly label: string;
  readonly kind: string;
  readonly detail: string;
  readonly doc: string;
  readonly insertText: string;
}[] = [
  {
    label: 'print',
    kind: 'function',
    detail: '(*values: object, sep=" ", end="\\n") -> None',
    doc: 'Print objects to the text stream.',
    insertText: 'print($1)$0',
  },
  {
    label: 'len',
    kind: 'function',
    detail: '(obj: Sized) -> int',
    doc: 'Return the number of items in a container.',
    insertText: 'len($1)$0',
  },
  {
    label: 'range',
    kind: 'function',
    detail: '(start: int, stop?: int, step?: int) -> range',
    doc: 'Return an immutable sequence of numbers.',
    insertText: 'range($1)$0',
  },
  {
    label: 'enumerate',
    kind: 'function',
    detail: '(iterable: Iterable[T], start: int = 0) -> enumerate[T]',
    doc: 'Yield pairs containing a count and a value from iterable.',
    insertText: 'enumerate($1)$0',
  },
  {
    label: 'isinstance',
    kind: 'function',
    detail: '(obj: object, class_or_tuple) -> bool',
    doc: 'Return whether an object is an instance of a class or subclass.',
    insertText: 'isinstance(${1:obj}, ${2:type})$0',
  },
  {
    label: 'zip',
    kind: 'function',
    detail: '(*iterables, strict: bool = False)',
    doc: 'Iterate over several iterables in parallel.',
    insertText: 'zip($1)$0',
  },
  {
    label: 'sorted',
    kind: 'function',
    detail: '(iterable: Iterable[T], *, key=None, reverse=False) -> list[T]',
    doc: 'Return a new sorted list from the items in iterable.',
    insertText: 'sorted($1)$0',
  },
  {
    label: 'list',
    kind: 'class',
    detail: 'class list[T]',
    doc: 'Built-in mutable sequence.',
    insertText: 'list',
  },
  {
    label: 'dict',
    kind: 'class',
    detail: 'class dict[K, V]',
    doc: 'Built-in mapping type.',
    insertText: 'dict',
  },
  {
    label: 'set',
    kind: 'class',
    detail: 'class set[T]',
    doc: 'Built-in unordered collection of unique elements.',
    insertText: 'set',
  },
  {
    label: 'tuple',
    kind: 'class',
    detail: 'class tuple[T, ...]',
    doc: 'Built-in immutable sequence.',
    insertText: 'tuple',
  },
  {
    label: 'str',
    kind: 'class',
    detail: 'class str',
    doc: 'Built-in Unicode string type.',
    insertText: 'str',
  },
  {
    label: 'int',
    kind: 'class',
    detail: 'class int',
    doc: 'Built-in integer type.',
    insertText: 'int',
  },
  {
    label: 'float',
    kind: 'class',
    detail: 'class float',
    doc: 'Built-in floating-point number type.',
    insertText: 'float',
  },
  {
    label: 'bool',
    kind: 'class',
    detail: 'class bool',
    doc: 'Built-in boolean type.',
    insertText: 'bool',
  },
  {
    label: 'Exception',
    kind: 'class',
    detail: 'class Exception(BaseException)',
    doc: 'Common base class for all non-exit exceptions.',
    insertText: 'Exception',
  },
];

export const EDITOR_INTELLIGENCE_PROVIDER = new InjectionToken<EditorIntelligenceProvider>(
  'DC_EDITOR_INTELLIGENCE_PROVIDER',
  {
    providedIn: 'root',
    factory: () => new DefaultEditorIntelligenceProvider(),
  },
);
