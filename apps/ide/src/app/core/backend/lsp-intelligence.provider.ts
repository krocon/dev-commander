import { Injectable, effect, inject, signal } from '@angular/core';
import { AiAssistantService } from '@dev-commander/ide-workbench/ai-service';
import { CODE_ANALYSIS_BACKEND_API } from '@dev-commander/ide-workbench/analysis-service';
import { SettingsStoreService } from '@dev-commander/ide-workbench/settings-store';
import {
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionTextEdit,
  LspServerCapabilitiesSummary,
  LspService,
  LspTextEdit,
  LspWorkspaceEdit,
  fileUriToPath,
  sameFsPath,
} from '@dev-commander/ide-workbench/lsp-service';
import {
  ClientCompletionFrecencyScorer,
  DefaultEditorIntelligenceProvider,
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorCompletionListResult,
  EditorCompletionRequestOptions,
  EditorCompletionTextEdit,
  EditorHoverCard,
  EditorInlineCompletion,
  EditorInlineCompletionRequest,
  EditorInlayHint,
  EditorIntelligenceProvider,
  EditorPeekLocation,
  EditorPosition,
  EditorSignatureHelp,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
  ExpectedTypeHint,
  HippieCompletionResult,
  IndentStyle,
  LanguageId,
  LiveTemplateRegistryService,
  StatementCompletionEdit,
  analyzeExpectedTypeClient,
  applySmartTypeMatching,
  buildEmmetCompletionItems,
  buildJsDocTagCompletions,
  buildPostfixCompletionItems,
  collectHippieCandidatesClient,
  completeCurrentStatementClient,
  detectPathCompletionContext,
  enrichExpectedTypeFromSignatureHelp,
  mapPathDtoToCompletionItem,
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
    utf16Columns: true,
  };
}

function fromLspCompletionTextEdit(
  edit: LspCompletionTextEdit | null | undefined,
): EditorCompletionTextEdit | undefined {
  if (!edit) {
    return undefined;
  }
  if (edit.kind === 'insertReplace') {
    return {
      kind: 'insertReplace',
      newText: edit.newText,
      insert: {
        start: { line: edit.insert.start.line + 1, column: edit.insert.start.character + 1 },
        end: { line: edit.insert.end.line + 1, column: edit.insert.end.character + 1 },
      },
      replace: {
        start: { line: edit.replace.start.line + 1, column: edit.replace.start.character + 1 },
        end: { line: edit.replace.end.line + 1, column: edit.replace.end.character + 1 },
      },
      utf16Columns: true,
    };
  }
  return {
    kind: 'textEdit',
    newText: edit.newText,
    range: {
      start: { line: edit.range.start.line + 1, column: edit.range.start.character + 1 },
      end: { line: edit.range.end.line + 1, column: edit.range.end.character + 1 },
    },
    utf16Columns: true,
  };
}

function mapLspItemToEditorItem(
  item: LspCompletionItem,
  supportsResolve: boolean,
): EditorCompletionItem {
  const mappedTextEdit = fromLspCompletionTextEdit(item.textEdit);
  const rawInsert = mappedTextEdit?.newText ?? item.insertText ?? item.label;
  const additionalTextEdits =
    item.additionalTextEdits.length > 0 ? item.additionalTextEdits.map(fromLspTextEdit) : undefined;
  const needsResolve =
    supportsResolve && (item.data !== undefined || (!item.documentation && !additionalTextEdits));

  return {
    label: item.label,
    kind: item.kind,
    labelDetails: item.labelDetails
      ? {
          detail: item.labelDetails.detail ?? undefined,
          description: item.labelDetails.description ?? undefined,
        }
      : undefined,
    detail: item.detail ?? item.labelDetails?.detail ?? undefined,
    documentation: item.documentation ?? undefined,
    sortText: item.sortText ?? undefined,
    filterText: item.filterText ?? undefined,
    preselect: item.preselect ?? false,
    deprecated: item.deprecated ?? false,
    insertText: rawInsert,
    isSnippet: item.insertTextFormat === 2,
    textEdit: mappedTextEdit,
    additionalTextEdits,
    commitCharacters:
      item.commitCharacters && item.commitCharacters.length > 0 ? item.commitCharacters : undefined,
    autoImport: item.additionalTextEdits[0]?.newText,
    needsResolve,
    rawLspItem: item,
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
  private readonly aiService = inject(AiAssistantService, { optional: true });
  private readonly codeAnalysisBackend = inject(CODE_ANALYSIS_BACKEND_API, { optional: true });
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });
  private readonly liveTemplates = inject(LiveTemplateRegistryService);
  private readonly fallback = new DefaultEditorIntelligenceProvider();
  private readonly localFrecency = new ClientCompletionFrecencyScorer();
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
    if (this.lsp.isDesktopLive()) {
      void this.lsp.loadLiveTemplates().then((entries) => {
        if (entries.length > 0) {
          this.liveTemplates.setUserTemplates(
            entries.map((entry) => ({
              trigger: entry.trigger,
              description: entry.description,
              body: entry.body,
              languages: entry.languages as readonly LanguageId[],
              source: 'user',
              enabled: entry.enabled,
            })),
          );
        }
      });
    }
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

  async getCompletionTriggerCharacters(filePath?: string): Promise<readonly string[]> {
    if (!filePath || !this.lsp.isDesktopLive()) {
      return ['.', ':', '@', '/', '<'];
    }
    const caps = await this.lsp.getServerCapabilities(filePath);
    return caps && caps.completionTriggerCharacters.length > 0
      ? caps.completionTriggerCharacters
      : ['.', ':', '@', '/', '<'];
  }

  async resolveCompletionItem(
    item: EditorCompletionItem,
    filePath?: string,
  ): Promise<EditorCompletionItem> {
    if (!this.lsp.isDesktopLive() || !filePath || !item.rawLspItem) {
      return { ...item, needsResolve: false };
    }
    try {
      const resolvedLsp = await this.lsp.resolveCompletionItem(
        filePath,
        item.rawLspItem as LspCompletionItem,
      );
      const mapped = mapLspItemToEditorItem(resolvedLsp, false);
      return {
        ...item,
        ...mapped,
        matchIndices: item.matchIndices,
        needsResolve: false,
      };
    } catch {
      return { ...item, needsResolve: false };
    }
  }

  recordCompletionSelection(language: LanguageId, symbol: string): void {
    this.localFrecency.recordSelection(language, symbol);
    void this.lsp.recordCompletionSelection(language, symbol);
  }

  async analyzeExpectedType(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
  ): Promise<ExpectedTypeHint | null> {
    if (this.lsp.isDesktopLive()) {
      const fromRust = await this.lsp.analyzeExpectedType(text, language, pos);
      if (fromRust) {
        return fromRust;
      }
    }
    return analyzeExpectedTypeClient(text, language, pos);
  }

  async completeCurrentStatement(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    indentStyle?: IndentStyle,
  ): Promise<StatementCompletionEdit | null> {
    if (this.lsp.isDesktopLive()) {
      const fromRust = await this.lsp.completeStatement(text, language, pos, indentStyle);
      if (fromRust) {
        return fromRust;
      }
    }
    return completeCurrentStatementClient(text, language, pos, indentStyle);
  }

  async provideHippieCandidates(
    text: string,
    pos: EditorPosition,
    otherBuffers: readonly (readonly [string, string])[] = [],
  ): Promise<HippieCompletionResult | null> {
    if (this.lsp.isDesktopLive()) {
      const fromRust = await this.lsp.hippieCandidates(text, pos, otherBuffers, 64);
      if (fromRust) {
        return fromRust;
      }
    }
    return collectHippieCandidatesClient(text, pos, otherBuffers, 64);
  }

  async providePathCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<readonly EditorCompletionItem[]> {
    if (!filePath || !detectPathCompletionContext(text, language, pos)) {
      return [];
    }
    if (this.lsp.isDesktopLive()) {
      const dtos = await this.lsp.pathCompletions(filePath, text, language, pos);
      return dtos.map(mapPathDtoToCompletionItem);
    }
    return [];
  }

  async provideCompletionList(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
    options?: EditorCompletionRequestOptions,
  ): Promise<EditorCompletionListResult> {
    const reqSeq = ++this.completionRequestSeq;

    const jsDocTags = buildJsDocTagCompletions(text, language, pos);
    if (jsDocTags.length > 0) {
      return { isIncomplete: false, items: jsDocTags };
    }

    // Confined File-Path & Import-Alias Completion inside string literals
    const pathCtx = detectPathCompletionContext(text, language, pos);
    if (pathCtx && filePath) {
      const pathItems = await this.providePathCompletions(text, language, pos, filePath);
      if (reqSeq !== this.completionRequestSeq) {
        return { isIncomplete: false, items: [] };
      }
      if (pathItems.length > 0) {
        return { isIncomplete: false, items: pathItems, isPathCompletion: true };
      }
    }

    const lineBefore = (text.split('\n')[pos.line - 1] ?? '').slice(0, Math.max(0, pos.column - 1));
    const postfix = prefix.includes('.') ? buildPostfixCompletionItems(lineBefore, language) : [];
    const emmet = buildEmmetCompletionItems(text, language, pos);
    const wordPrefix = (/([A-Za-z0-9_$]*)$/.exec(prefix)?.[1] ?? '').trim();
    const liveTemplateItems =
      !prefix.includes('.') && wordPrefix.length > 0
        ? this.liveTemplates.buildCompletionItems(language, wordPrefix)
        : [];
    const localPrefixExtras: EditorCompletionItem[] = [...postfix, ...emmet, ...liveTemplateItems];

    let isIncomplete = false;
    let combined: EditorCompletionItem[] = [...localPrefixExtras];

    if (this.isLanguageLspEnabled(language) && filePath) {
      try {
        // Flush any pending debounced didChange BEFORE querying completions so the server
        // always observes the exact latest buffer content at the caret (eliminating the 250 ms race).
        await this.lsp.flushDocumentSync(filePath);
        if (reqSeq !== this.completionRequestSeq) {
          return { isIncomplete: false, items: [] };
        }

        const caps = await this.lsp.getServerCapabilities(filePath);
        if (reqSeq !== this.completionRequestSeq) {
          return { isIncomplete: false, items: [] };
        }

        const effectiveContext: LspCompletionContext = options?.triggerKind
          ? {
              triggerKind: options.triggerKind,
              triggerCharacter: options.triggerCharacter ?? null,
            }
          : inferCompletionContext(lineBefore, caps?.completionTriggerCharacters);
        const completionList = await this.lsp.requestCompletion(
          filePath,
          toLspPos(pos),
          effectiveContext,
        );
        if (reqSeq !== this.completionRequestSeq) {
          return { isIncomplete: false, items: [] };
        }

        isIncomplete = completionList.isIncomplete;
        const supportsResolve = Boolean(caps?.completionResolveProvider);
        if (completionList.items.length > 0) {
          const mapped = completionList.items.map((item) =>
            mapLspItemToEditorItem(item, supportsResolve),
          );
          combined = [...localPrefixExtras, ...mapped];
        }
      } catch {
        if (reqSeq !== this.completionRequestSeq) {
          return { isIncomplete: false, items: [] };
        }
        // Fall through to local intelligence when server is warming up or unavailable.
      }
    }

    if (combined.length === localPrefixExtras.length) {
      const localItems = await this.fallback.provideCompletions(text, language, pos, prefix);
      const seenLabels = new Set(localPrefixExtras.map((item) => item.label));
      const dedupedLocal = localItems.filter((item) => !seenLabels.has(item.label));
      combined = [...localPrefixExtras, ...dedupedLocal];
    }

    // WebStorm Level 2 completion (second Ctrl+Space): merge unimported workspace index symbols.
    if (options?.secondInvocation && this.codeAnalysisBackend) {
      const wsRoot = this.lsp.workspaceRoot();
      if (wsRoot) {
        try {
          const hits = await this.codeAnalysisBackend.searchSymbols(wsRoot, wordPrefix, 40);
          if (reqSeq !== this.completionRequestSeq) {
            return { isIncomplete: false, items: [] };
          }
          const existingLabels = new Set(combined.map((i) => i.label));
          for (const hit of hits) {
            if (existingLabels.has(hit.name)) continue;
            existingLabels.add(hit.name);
            combined.push({
              label: hit.name,
              kind: hit.kind.toLowerCase(),
              labelDetails: {
                detail: hit.signature ?? undefined,
                description: hit.relPath,
              },
              detail: hit.signature ?? `Workspace symbol (${hit.relPath})`,
              documentation: `Indexed symbol from \`${hit.relPath}:${hit.line}\``,
              insertText: hit.name,
            });
          }
        } catch {
          // Ignore workspace index unavailability on second invocation
        }
      }
    }

    // Expected-type analysis & Smart Type-Matching filter (Prompt 004)
    const smartMode = Boolean(options?.smartMode);
    let expectedTypeHint: ExpectedTypeHint | null = null;
    let smartFallbackMessage: string | undefined;
    if (smartMode || combined.length > 0) {
      let hint = await this.analyzeExpectedType(text, language, pos);
      if (reqSeq !== this.completionRequestSeq) {
        return { isIncomplete: false, items: [] };
      }
      if (hint && hint.contextKind === 'callArgument' && !hint.typeName) {
        const sig = await this.provideSignatureHelp(text, language, pos, filePath);
        if (reqSeq !== this.completionRequestSeq) {
          return { isIncomplete: false, items: [] };
        }
        hint = enrichExpectedTypeFromSignatureHelp(hint, sig);
      }
      if (hint) {
        expectedTypeHint = hint;
        const smartResult = applySmartTypeMatching(
          combined,
          hint,
          smartMode,
          Boolean(options?.secondInvocation),
        );
        combined = [...smartResult.items];
        smartFallbackMessage = smartResult.fallbackMessage;
      }
    }
    const expectedTypeName =
      expectedTypeHint?.typeName ??
      (expectedTypeHint?.isBooleanContext
        ? language === 'rust'
          ? 'bool'
          : 'boolean'
        : expectedTypeHint?.isNumericContext
          ? language === 'rust'
            ? 'number'
            : 'number'
          : null);

    const ccSettings = this.settingsStore?.committed().codeCompletion;
    const caseSensitivity = ccSettings?.caseSensitivity ?? 'none';
    const sortByFrecency = ccSettings?.sortByFrecency ?? true;

    // Rank through Rust CompletionFrecencyScorer when available on desktop, else local scorer.
    if (combined.length > 0 && this.lsp.isDesktopLive()) {
      const candidates = combined.map((c) => ({
        label: c.label,
        filterText: c.filterText ?? null,
        sortText: c.sortText ?? null,
        kind: c.kind,
        scopeDistance: null,
        matchesExpectedType: Boolean(c.matchesExpectedType),
        preselect: Boolean(c.preselect),
        deprecated: Boolean(c.deprecated),
      }));
      const ranked = await this.lsp.rankCompletions(
        language,
        wordPrefix,
        candidates,
        caseSensitivity,
        false,
      );
      if (reqSeq !== this.completionRequestSeq) {
        return { isIncomplete: false, items: [] };
      }
      if (ranked && ranked.length > 0) {
        const byLabel = new Map<string, EditorCompletionItem[]>();
        for (const item of combined) {
          const list = byLabel.get(item.label) ?? [];
          list.push(item);
          byLabel.set(item.label, list);
        }
        const ordered: EditorCompletionItem[] = [];
        for (const scored of ranked) {
          const bucket = byLabel.get(scored.candidate.label);
          const next = bucket?.shift();
          if (next) {
            ordered.push({ ...next, matchIndices: scored.matchIndices });
          }
        }
        if (ordered.length > 0) {
          return {
            isIncomplete,
            items: ordered,
            smartMode,
            expectedTypeName,
            smartFallbackMessage,
          };
        }
      }
    }

    return {
      isIncomplete,
      items: this.localFrecency.rankItems(language, wordPrefix, combined, {
        caseSensitivity,
        sortByFrecency,
        filterNonMatching: false,
        limit: 200,
      }),
      smartMode,
      expectedTypeName,
      smartFallbackMessage,
    };
  }

  async provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
    options?: EditorCompletionRequestOptions,
  ): Promise<readonly EditorCompletionItem[]> {
    const result = await this.provideCompletionList(text, language, pos, prefix, filePath, options);
    return result.items;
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

  provideGhostCompletion(): string | null {
    // Honest desktop & browser behavior: never emit hardcoded demo strings.
    // Live ghost text is supplied asynchronously by `provideInlineCompletionsAsync`.
    return null;
  }

  async provideInlineCompletionsAsync(
    request: EditorInlineCompletionRequest,
    abortSignal: AbortSignal,
  ): Promise<readonly EditorInlineCompletion[]> {
    if (abortSignal.aborted || !this.aiService) {
      return [];
    }
    if (this.aiService.inlineCompletionMode() === 'disabled') {
      return [];
    }
    const response = await this.aiService.requestInlineCompletion(
      {
        requestId: request.requestId,
        bufferId: request.bufferId,
        filePath: request.filePath,
        language: request.language,
        prefix: request.prefix,
        suffix: request.suffix,
        multiline: request.multiline,
        maxCandidates: request.maxCandidates,
        workspaceRoot: this.lsp.workspaceRoot() || null,
        openTabs: request.openTabs,
      },
      abortSignal,
    );
    if (abortSignal.aborted || response.cancelled || response.excludedByIgnore) {
      return [];
    }
    return response.candidates.map((cand) => ({
      text: cand.text,
      displayText: cand.displayText,
      providerLabel: cand.providerLabel,
      model: cand.model,
      fromCache: cand.fromCache,
    }));
  }

  async cancelInlineCompletion(requestId: string): Promise<void> {
    if (!this.aiService || !requestId) {
      return;
    }
    await this.aiService.cancelInlineCompletion(requestId);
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
