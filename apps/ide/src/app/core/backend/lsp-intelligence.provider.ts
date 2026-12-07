import { Injectable, effect, inject, signal } from '@angular/core';
import {
  LspCompletionContext,
  LspCompletionItem,
  LspServerCapabilitiesSummary,
  LspService,
  LspTextEdit,
  LspWorkspaceEdit,
  fileUriToPath,
  sameFsPath,
} from '@dev-commander/ide-workbench/lsp-service';
import {
  DefaultEditorIntelligenceProvider,
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorHoverCard,
  EditorInlayHint,
  EditorIntelligenceProvider,
  EditorPeekLocation,
  EditorPosition,
  EditorSignatureHelp,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
  LanguageId,
  buildJsDocTagCompletions,
  buildPostfixCompletionItems,
} from '@dev-commander/super-editor';

function inferCompletionContext(
  lineBefore: string,
  serverTriggers?: readonly string[],
): LspCompletionContext {
  const lastChar = lineBefore.slice(-1);
  const triggers =
    serverTriggers && serverTriggers.length > 0 ? serverTriggers : ['.', ':', '@', '/', '<'];
  if (lastChar && triggers.includes(lastChar)) {
    return { triggerKind: 2, triggerCharacter: lastChar };
  }
  return { triggerKind: 1 };
}

function toLspPos(pos: EditorPosition): { line: number; character: number } {
  return {
    line: Math.max(0, pos.line - 1),
    character: Math.max(0, pos.column - 1),
  };
}

function fromLspTextEdit(edit: LspTextEdit): EditorTextEdit {
  return {
    start: { line: edit.range.start.line + 1, column: edit.range.start.character + 1 },
    end: { line: edit.range.end.line + 1, column: edit.range.end.character + 1 },
    newText: edit.newText,
  };
}

function fromLspWorkspaceEdit(ws: LspWorkspaceEdit): EditorWorkspaceEditPayload {
  const changes: Record<string, readonly EditorTextEdit[]> = {};
  for (const [uri, edits] of Object.entries(ws.changes)) {
    changes[fileUriToPath(uri)] = edits.map(fromLspTextEdit);
  }
  return { changes };
}

function extractHoverSymbol(text: string, pos: EditorPosition): string {
  const line = text.split('\n')[pos.line - 1] ?? '';
  const idx = Math.max(0, Math.min(pos.column - 1, Math.max(0, line.length - 1)));
  let start = idx;
  let end = idx;
  while (start > 0 && /[A-Za-z0-9_$]/.test(line[start - 1] ?? '')) start -= 1;
  while (end < line.length && /[A-Za-z0-9_$]/.test(line[end] ?? '')) end += 1;
  return line.slice(start, end) || 'symbol';
}

export function hashTextContentFnv1a(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return `${text.length}:${hash.toString(16).padStart(8, '0')}`;
}

/**
 * Live LSP-backed `EditorIntelligenceProvider` wired to `LspService` (`dc-lsp::LspOrchestrator`
 * over Tauri IPC on desktop), merging postfix/live templates and gracefully supplementing
 * when no server binary handles the active file.
 */
@Injectable({ providedIn: 'root' })
export class LspEditorIntelligenceProvider implements EditorIntelligenceProvider {
  private readonly lsp = inject(LspService);
  private readonly fallback = new DefaultEditorIntelligenceProvider();
  private readonly inlayCache = new Map<string, readonly EditorInlayHint[]>();
  private readonly inlayFetchKey = new Map<string, string>();
  private readonly lensCache = new Map<string, readonly EditorCodeLens[]>();
  private readonly lensFetchKey = new Map<string, string>();
  private readonly cacheRevision = signal(0);
  private completionRequestSeq = 0;

  constructor() {
    effect(() => {
      this.lsp.workspaceRevision();
      this.clearCaches();
    });
  }

  clearCaches(): void {
    this.inlayCache.clear();
    this.inlayFetchKey.clear();
    this.lensCache.clear();
    this.lensFetchKey.clear();
  }

  private isLanguageLspEnabled(language: LanguageId): boolean {
    if (
      (language === 'typeScript' || language === 'javaScript') &&
      this.lsp.tsServerMode() === 'disabled'
    ) {
      return false;
    }
    return this.lsp.isDesktopLive();
  }

  async getServerCapabilities(filePath: string): Promise<LspServerCapabilitiesSummary | null> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return null;
    }
    return this.lsp.getServerCapabilities(filePath);
  }

  async resolveCompletionItem(
    filePath: string,
    item: LspCompletionItem,
  ): Promise<LspCompletionItem> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return item;
    }
    return this.lsp.resolveCompletionItem(filePath, item);
  }

  async provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
    context?: LspCompletionContext,
  ): Promise<readonly EditorCompletionItem[]> {
    const reqSeq = ++this.completionRequestSeq;

    const jsDocTags = buildJsDocTagCompletions(text, language, pos);
    if (jsDocTags.length > 0) {
      return jsDocTags;
    }

    const lineBefore = (text.split('\n')[pos.line - 1] ?? '').slice(0, Math.max(0, pos.column - 1));
    const postfix = prefix.includes('.') ? buildPostfixCompletionItems(lineBefore, language) : [];

    if (this.isLanguageLspEnabled(language) && filePath) {
      try {
        // Flush any pending debounced didChange BEFORE querying completions so the server
        // always observes the exact latest buffer content at the caret (eliminating the 250 ms race).
        await this.lsp.flushDocumentSync(filePath);
        if (reqSeq !== this.completionRequestSeq) {
          return [];
        }

        const caps = await this.lsp.getServerCapabilities(filePath);
        if (reqSeq !== this.completionRequestSeq) {
          return [];
        }

        const effectiveContext =
          context ?? inferCompletionContext(lineBefore, caps?.completionTriggerCharacters);
        const completionList = await this.lsp.requestCompletion(
          filePath,
          toLspPos(pos),
          effectiveContext,
        );
        if (reqSeq !== this.completionRequestSeq) {
          return [];
        }

        if (completionList.items.length > 0) {
          const mapped: EditorCompletionItem[] = completionList.items.slice(0, 40).map((item) => ({
            label: item.label,
            kind: item.kind,
            detail: item.detail ?? item.labelDetails?.detail ?? undefined,
            documentation: item.documentation ?? undefined,
            insertText: (item.insertText ?? item.label)
              .replace(/\$\{\d+:([^}]*)\}/g, '$1')
              .replace(/\$\d+/g, ''),
            isSnippet: item.insertTextFormat === 2,
            autoImport: item.additionalTextEdits[0]?.newText,
          }));
          return [...postfix, ...mapped];
        }
      } catch {
        if (reqSeq !== this.completionRequestSeq) {
          return [];
        }
        // Fall through to local intelligence when server is warming up or unavailable.
      }
    }

    return this.fallback.provideCompletions(text, language, pos, prefix);
  }

  async provideHover(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorHoverCard | null> {
    if (this.lsp.isDesktopLive() && filePath) {
      try {
        const hover = await this.lsp.requestHover(filePath, toLspPos(pos));
        if (hover?.contents) {
          const lines = hover.contents.split('\n');
          const sig = lines[0]?.replace(/^```[a-z]*$/, '').trim() || extractHoverSymbol(text, pos);
          return {
            symbol: extractHoverSymbol(text, pos),
            signature: sig,
            documentation: hover.contents,
            lineNumber: (hover.range?.start.line ?? pos.line - 1) + 1,
            column: (hover.range?.start.character ?? pos.column - 1) + 1,
          };
        }
      } catch {
        // Fall back gracefully when server is unavailable.
      }
    }
    return this.fallback.provideHover(text, language, pos);
  }

  async provideSignatureHelp(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorSignatureHelp | null> {
    if (this.lsp.isDesktopLive() && filePath) {
      try {
        const help = await this.lsp.requestSignatureHelp(filePath, toLspPos(pos));
        if (help && help.signatures.length > 0) {
          return {
            signatures: help.signatures.map((s) => ({
              label: s.label,
              parameters: s.parameters.map((p) => p.label),
              documentation: s.documentation ?? undefined,
            })),
            activeSignature: help.activeSignature,
            activeParameter: help.activeParameter,
          };
        }
      } catch {
        // Fall back gracefully.
      }
    }
    return this.fallback.provideSignatureHelp(text, language, pos);
  }

  async provideCodeActions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<readonly EditorCodeActionItem[]> {
    const base = await this.fallback.provideCodeActions(text, language, pos);
    if (!this.lsp.isDesktopLive() || !filePath) {
      return base;
    }

    try {
      const lspPos = toLspPos(pos);
      const lspActions = await this.lsp.requestCodeActionsAt(filePath, {
        start: lspPos,
        end: lspPos,
      });
      const mapped: EditorCodeActionItem[] = lspActions.map((act, idx) => ({
        id: `lsp.action.${idx}`,
        title: act.title,
        category: act.kind?.startsWith('refactor')
          ? 'refactor'
          : act.kind?.startsWith('source')
            ? 'source'
            : 'quickfix',
        workspaceEdit: act.edit ? fromLspWorkspaceEdit(act.edit) : undefined,
      }));
      return [...mapped, ...base];
    } catch {
      return base;
    }
  }

  async providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
  ): Promise<readonly EditorPeekLocation[]> {
    if (this.lsp.isDesktopLive() && filePath) {
      try {
        const lspPos = toLspPos(pos);
        const defs = await this.lsp.requestDefinition(filePath, lspPos);
        const refs = defs.length > 0 ? defs : await this.lsp.requestReferences(filePath, lspPos);
        if (refs.length > 0) {
          const symbolName = extractHoverSymbol(text, pos);
          const activeLines = text.split('\n');
          return refs.slice(0, 30).map((loc) => {
            const targetPath = fileUriToPath(loc.uri);
            const line1 = loc.range.start.line + 1;
            const col1 = loc.range.start.character + 1;
            const snippetLines = sameFsPath(loc.uri, filePath)
              ? activeLines
                  .slice(Math.max(0, line1 - 3), Math.min(activeLines.length, line1 + 3))
                  .map((lineText, idx) => ({
                    lineNumber: Math.max(1, line1 - 2) + idx,
                    text: lineText,
                  }))
              : [{ lineNumber: line1, text: `${targetPath}:${line1}:${col1}` }];
            return {
              filePath: targetPath,
              line: line1,
              column: col1,
              symbolName,
              snippetLines,
            };
          });
        }
      } catch {
        // Fall through to local peek.
      }
    }
    return this.fallback.providePeekLocations(text, filePath, pos);
  }

  provideInlayHints(
    text: string,
    language: LanguageId,
    filePath?: string,
  ): readonly EditorInlayHint[] {
    this.cacheRevision();
    if (this.lsp.isDesktopLive() && filePath) {
      const cached = this.inlayCache.get(filePath);
      const key = hashTextContentFnv1a(text);
      if (this.inlayFetchKey.get(filePath) !== key) {
        this.inlayFetchKey.set(filePath, key);
        const lineCount = Math.max(1, text.split('\n').length);
        void this.lsp
          .requestInlayHints(filePath, {
            start: { line: 0, character: 0 },
            end: { line: lineCount, character: 0 },
          })
          .then((hints) => {
            this.inlayCache.set(
              filePath,
              hints.map((h) => ({
                lineNumber: h.position.line + 1,
                column: h.position.character + 1,
                label: h.label,
                kind: h.kind === 'parameter' ? 'parameter' : 'type',
              })),
            );
            this.cacheRevision.update((v) => v + 1);
          })
          .catch(() => undefined);
      }
      if (cached && cached.length > 0) {
        return cached;
      }
    }
    return this.fallback.provideInlayHints(text, language);
  }

  provideCodeLenses(
    text: string,
    language: LanguageId,
    filePath?: string,
  ): readonly EditorCodeLens[] {
    this.cacheRevision();
    if (this.lsp.isDesktopLive() && filePath) {
      const cached = this.lensCache.get(filePath);
      const key = hashTextContentFnv1a(text);
      if (this.lensFetchKey.get(filePath) !== key) {
        this.lensFetchKey.set(filePath, key);
        void this.lsp
          .requestCodeLens(filePath)
          .then((lenses) => {
            this.lensCache.set(
              filePath,
              lenses.map((l) => ({
                lineNumber: l.range.start.line + 1,
                label: l.title,
                commandId: l.command ?? 'editor.peekReferences',
              })),
            );
            this.cacheRevision.update((v) => v + 1);
          })
          .catch(() => undefined);
      }
      if (cached && cached.length > 0) {
        return cached;
      }
    }
    return this.fallback.provideCodeLenses(text, language);
  }

  provideGhostCompletion(text: string, language: LanguageId, pos: EditorPosition): string | null {
    return this.fallback.provideGhostCompletion(text, language, pos);
  }

  async provideRenameEdit(
    _text: string,
    filePath: string,
    _language: LanguageId,
    pos: EditorPosition,
    newName: string,
  ): Promise<EditorWorkspaceEditPayload | null> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return null;
    }
    try {
      const edit = await this.lsp.requestRename(filePath, toLspPos(pos), newName);
      return edit ? fromLspWorkspaceEdit(edit) : null;
    } catch {
      return null;
    }
  }

  async provideFormatEdits(_text: string, filePath: string): Promise<readonly EditorTextEdit[]> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return [];
    }
    try {
      const edits = await this.lsp.requestFormatting(filePath, 2, true);
      return edits.map(fromLspTextEdit);
    } catch {
      return [];
    }
  }
}
