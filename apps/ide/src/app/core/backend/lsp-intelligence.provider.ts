import { DestroyRef, Injectable, effect, inject, signal } from '@angular/core';
import { CODE_ANALYSIS_BACKEND_API } from '@dev-commander/ide-workbench/tokens';
import { SettingsStoreService } from '@dev-commander/ide-workbench/settings-store';
import { LazyWorkbenchServices } from '../../workbench/services/lazy-workbench-services';
import { DebouncedTextRefresh } from './debounced-text-refresh';
import { IdeBackendApi } from './ide-backend.api';
import { createWorkspaceFileReader } from './workspace-symbol-resolver';
import {
  decorationsInText,
  textLineSpan,
  toEditorCodeLens,
  toEditorInlayHint,
} from './lsp-text-decorations';
import {
  extractDebugHoverExpression,
  extractHoverSymbol,
  hashTextContentFnv1a,
} from './extension-intelligence.helper';

export { hashTextContentFnv1a };
import {
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionTextEdit,
  LspSelectionRange,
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
  EditorDocumentHighlight,
  EditorDocumentLink,
  EditorFoldingRange,
  EditorHoverCard,
  EditorInlineCompletion,
  EditorInlineCompletionRequest,
  EditorInlayHint,
  EditorIntelligenceProvider,
  EditorLinkedEditingRanges,
  EditorNextEditProposal,
  EditorNextEditRequest,
  EditorPeekLocation,
  EditorPeekMode,
  EditorPosition,
  EditorPrepareRenameResult,
  EditorSelectionRangeNode,
  EditorSignatureHelp,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
  ExpectedTypeHint,
  HippieCompletionResult,
  IndentStyle,
  LanguageId,
  LiveTemplateRegistryService,
  StatementCompletionEdit,
  buildEmmetCompletionItems,
  detectPathCompletionContext,
  mapPathDtoToCompletionItem,
} from '@dev-commander/super-editor/core';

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

function fromLspTextEdit(edit: LspTextEdit): EditorTextEdit {
  return {
    start: { line: edit.range.start.line, column: edit.range.start.column },
    end: { line: edit.range.end.line, column: edit.range.end.column },
    newText: edit.newText,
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
        start: { line: edit.insert.start.line, column: edit.insert.start.column },
        end: { line: edit.insert.end.line, column: edit.insert.end.column },
      },
      replace: {
        start: { line: edit.replace.start.line, column: edit.replace.start.column },
        end: { line: edit.replace.end.line, column: edit.replace.end.column },
      },
    };
  }
  return {
    kind: 'textEdit',
    newText: edit.newText,
    range: {
      start: { line: edit.range.start.line, column: edit.range.start.column },
      end: { line: edit.range.end.line, column: edit.range.end.column },
    },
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
    sourceLabel: item.sourceLabel ?? undefined,
    needsResolve,
    rawLspItem: item,
  };
}

function fromLspWorkspaceEdit(ws: LspWorkspaceEdit, label?: string): EditorWorkspaceEditPayload {
  const changes: Record<string, readonly EditorTextEdit[]> = {};
  for (const [uri, edits] of Object.entries(ws.changes)) {
    changes[fileUriToPath(uri)] = edits.map(fromLspTextEdit);
  }
  return {
    changes,
    resourceOperations: ws.resourceOperations?.length ? ws.resourceOperations : undefined,
    orderedOperations: ws.orderedOperations?.length ? ws.orderedOperations : undefined,
    label,
  };
}

function mapSelectionRangeNode(node: LspSelectionRange): EditorSelectionRangeNode {
  return {
    start: { line: node.range.start.line, column: node.range.start.column },
    end: { line: node.range.end.line, column: node.range.end.column },
    parent: node.parent ? mapSelectionRangeNode(node.parent) : null,
  };
}

/**
 * Live LSP-backed `EditorIntelligenceProvider` wired to `LspService` (`dc-lsp::LspOrchestrator`
 * over Tauri IPC on desktop). All coordinates are 1-based Unicode scalar editor coordinates;
 * UTF-8 / UTF-16 LSP position conversion and incremental document sync run exclusively inside Rust.
 */
@Injectable({ providedIn: 'root' })
export class LspEditorIntelligenceProvider implements EditorIntelligenceProvider {
  private readonly lsp = inject(LspService);
  private readonly lazyServices = inject(LazyWorkbenchServices, { optional: true });
  private readonly extensionHost = this.lazyServices?.extensionHostService ?? null;
  private readonly debugService = this.lazyServices?.debugService ?? null;
  private readonly aiService = this.lazyServices?.aiAssistantService ?? null;
  private readonly codeAnalysisBackend = inject(CODE_ANALYSIS_BACKEND_API, { optional: true });
  private readonly ideBackend = inject(IdeBackendApi, { optional: true });
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });
  private readonly liveTemplates = inject(LiveTemplateRegistryService);
  private readonly fallback = new DefaultEditorIntelligenceProvider(
    createWorkspaceFileReader(this.ideBackend),
  );
  private readonly localFrecency = new ClientCompletionFrecencyScorer();
  private readonly inlayCache = new Map<string, readonly EditorInlayHint[]>();
  private readonly inlayRefresh = new DebouncedTextRefresh();
  private readonly lensCache = new Map<string, readonly EditorCodeLens[]>();
  private readonly lensRefresh = new DebouncedTextRefresh();
  private readonly cacheRevision = signal(0);
  private completionRequestSeq = 0;

  constructor() {
    effect(() => {
      this.lsp.workspaceRevision();
      this.clearCaches();
    });
    inject(DestroyRef).onDestroy(() => this.clearCaches());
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
    this.inlayRefresh.clear();
    this.lensCache.clear();
    this.lensRefresh.clear();
    // Pending debounced refreshes were just dropped: make open editors ask again.
    this.cacheRevision.update((v) => v + 1);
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
    const { analyzeExpectedTypeClient } =
      await import('@dev-commander/super-editor/completion-helpers');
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
    const { completeCurrentStatementClient } =
      await import('@dev-commander/super-editor/completion-helpers');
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
    const { collectHippieCandidatesClient } =
      await import('@dev-commander/super-editor/completion-helpers');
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

    if (text.includes('/**')) {
      const { buildJsDocTagCompletions } = await import('@dev-commander/super-editor/jsdoc');
      const jsDocTags = buildJsDocTagCompletions(text, language, pos);
      if (jsDocTags.length > 0) {
        return { isIncomplete: false, items: jsDocTags };
      }
    }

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

    const lineScalars = Array.from(text.split('\n')[pos.line - 1] ?? '');
    const lineBefore = lineScalars.slice(0, Math.max(0, pos.column - 1)).join('');
    const postfix = prefix.includes('.')
      ? (
          await import('@dev-commander/super-editor/completion-helpers')
        ).buildPostfixCompletionItems(lineBefore, language)
      : [];
    const emmet = buildEmmetCompletionItems(text, language, pos);
    const wordPrefix = (/([A-Za-z0-9_$]*)$/.exec(prefix)?.[1] ?? '').trim();
    const liveTemplateItems =
      !prefix.includes('.') && wordPrefix.length > 0
        ? this.liveTemplates.buildCompletionItems(language, wordPrefix)
        : [];
    const localPrefixExtras: EditorCompletionItem[] = [...postfix, ...emmet, ...liveTemplateItems];

    let isIncomplete = false;
    const extItems =
      this.extensionHost &&
      filePath &&
      (this.extensionHost.hasWasmExtensions?.() ?? this.extensionHost.loadedExtensions().length > 0)
        ? await (
            await import('./extension-intelligence.lazy')
          ).collectExtensionCompletions(this.extensionHost, text, language, pos, filePath)
        : [];
    let combined: EditorCompletionItem[] = [...localPrefixExtras, ...extItems];

    if (this.isLanguageLspEnabled(language) && filePath) {
      try {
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
        const completionList = await this.lsp.requestCompletion(filePath, pos, effectiveContext);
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
        const { enrichExpectedTypeFromSignatureHelp } =
          await import('@dev-commander/super-editor/completion-helpers');
        hint = enrichExpectedTypeFromSignatureHelp(hint, sig);
      }
      if (hint) {
        expectedTypeHint = hint;
        const { applySmartTypeMatching } =
          await import('@dev-commander/super-editor/completion-helpers');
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
          ? 'number'
          : null);

    const ccSettings = this.settingsStore?.committed().codeCompletion;
    const caseSensitivity = ccSettings?.caseSensitivity ?? 'none';
    const sortByFrecency = ccSettings?.sortByFrecency ?? true;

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
    if (this.debugService?.isPaused()) {
      const expr = extractDebugHoverExpression(text, pos);
      if (expr) {
        try {
          const evaluated = await this.debugService.evaluateHover(expr);
          if (evaluated && !evaluated.isError && evaluated.result.length > 0) {
            const typeSuffix = evaluated.varType ? `: ${evaluated.varType}` : '';
            return {
              symbol: expr,
              signature: `${expr}${typeSuffix} = ${evaluated.result}`,
              documentation: `Debug DataTip (${this.debugService.sessionId() ?? 'paused'})\n\n\`${expr} = ${evaluated.result}\``,
              lineNumber: pos.line,
              column: pos.column,
            };
          }
        } catch {
          // Fall through to LSP hover when expression is not in scope.
        }
      }
    }

    if (this.lsp.isDesktopLive() && filePath) {
      try {
        const hover = await this.lsp.requestHover(filePath, pos);
        if (hover?.contents) {
          const lines = hover.contents.split('\n');
          const sig = lines[0]?.replace(/^```[a-z]*$/, '').trim() || extractHoverSymbol(text, pos);
          return {
            symbol: extractHoverSymbol(text, pos),
            signature: sig,
            documentation: hover.contents,
            lineNumber: hover.range?.start.line ?? pos.line,
            column: hover.range?.start.column ?? pos.column,
          };
        }
      } catch {
        // Fall back gracefully when server is unavailable.
      }
    }
    if (
      this.extensionHost &&
      filePath &&
      (this.extensionHost.hasWasmExtensions?.() ?? this.extensionHost.loadedExtensions().length > 0)
    ) {
      const extHover = await (
        await import('./extension-intelligence.lazy')
      ).collectExtensionHover(this.extensionHost, text, language, pos, filePath);
      if (extHover) {
        return extHover;
      }
    }
    return this.fallback.provideHover(text, language, pos, filePath);
  }

  async provideSignatureHelp(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorSignatureHelp | null> {
    if (this.lsp.isDesktopLive() && filePath) {
      try {
        const help = await this.lsp.requestSignatureHelp(filePath, pos);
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
    const extActions =
      this.extensionHost &&
      filePath &&
      (this.extensionHost.hasWasmExtensions?.() ?? this.extensionHost.loadedExtensions().length > 0)
        ? await (
            await import('./extension-intelligence.lazy')
          ).collectExtensionCodeActions(
            this.extensionHost,
            text,
            language,
            pos,
            filePath,
            this.lsp.workspaceRoot() ?? undefined,
          )
        : [];
    if (!this.lsp.isDesktopLive() || !filePath) {
      return [...extActions, ...base];
    }

    try {
      const lspActions = await this.lsp.requestCodeActionsAt(filePath, {
        start: pos,
        end: pos,
      });
      const mapped: EditorCodeActionItem[] = lspActions.map((act, idx) => ({
        id: `lsp.action.${idx}`,
        title: act.title,
        category: act.kind?.startsWith('refactor')
          ? 'refactor'
          : act.kind?.startsWith('source')
            ? 'source'
            : 'quickfix',
        workspaceEdit: act.edit ? fromLspWorkspaceEdit(act.edit, act.title) : undefined,
      }));
      return [...extActions, ...mapped, ...base];
    } catch {
      return [...extActions, ...base];
    }
  }

  async providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
    mode: EditorPeekMode = 'definition',
  ): Promise<readonly EditorPeekLocation[]> {
    if (this.lsp.isDesktopLive() && filePath) {
      try {
        let locations =
          mode === 'declaration'
            ? await this.lsp.requestDeclaration(filePath, pos)
            : mode === 'typeDefinition'
              ? await this.lsp.requestTypeDefinition(filePath, pos)
              : mode === 'implementation'
                ? await this.lsp.requestImplementation(filePath, pos)
                : mode === 'references'
                  ? await this.lsp.requestReferences(filePath, pos)
                  : await this.lsp.requestDefinition(filePath, pos);
        if (mode === 'declaration' && locations.length === 0) {
          locations = await this.lsp.requestDefinition(filePath, pos);
        }
        if (mode === 'definition' && locations.length === 0) {
          locations = await this.lsp.requestReferences(filePath, pos);
        }
        if (locations.length > 0) {
          const symbolName = extractHoverSymbol(text, pos);
          const activeLines = text.split('\n');
          return locations.slice(0, 30).map((loc) => {
            const targetPath = fileUriToPath(loc.uri);
            const line1 = loc.range.start.line;
            const col1 = loc.range.start.column;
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
    return this.fallback.providePeekLocations(text, filePath, pos, mode);
  }

  async prepareRename(
    filePath: string,
    pos: EditorPosition,
  ): Promise<EditorPrepareRenameResult | null> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return null;
    }
    try {
      const prepared = await this.lsp.requestPrepareRename(filePath, pos);
      if (!prepared) {
        return null;
      }
      return {
        range: {
          start: { line: prepared.range.start.line, column: prepared.range.start.column },
          end: { line: prepared.range.end.line, column: prepared.range.end.column },
        },
        placeholder: prepared.placeholder ?? undefined,
        defaultBehavior: prepared.defaultBehavior,
      };
    } catch {
      return null;
    }
  }

  async provideLinkedEditingRanges(
    filePath: string,
    pos: EditorPosition,
  ): Promise<EditorLinkedEditingRanges | null> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return null;
    }
    const res = await this.lsp.requestLinkedEditingRange(filePath, pos);
    if (!res || res.ranges.length < 2) {
      return null;
    }
    return {
      ranges: res.ranges.map((r) => ({
        start: { line: r.start.line, column: r.start.column },
        end: { line: r.end.line, column: r.end.column },
      })),
      wordPattern: res.wordPattern ?? null,
    };
  }

  async provideDocumentHighlights(
    filePath: string,
    pos: EditorPosition,
  ): Promise<readonly EditorDocumentHighlight[]> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return [];
    }
    const highlights = await this.lsp.requestDocumentHighlights(filePath, pos);
    return highlights.map((h) => ({
      start: { line: h.range.start.line, column: h.range.start.column },
      end: { line: h.range.end.line, column: h.range.end.column },
      kind: h.kind,
    }));
  }

  async provideFoldingRanges(filePath: string): Promise<readonly EditorFoldingRange[]> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return [];
    }
    const ranges = await this.lsp.requestFoldingRanges(filePath);
    return ranges.map((r) => ({
      startLine: r.startLine,
      endLine: r.endLine,
      kind: r.kind ?? null,
    }));
  }

  async provideSelectionRanges(
    filePath: string,
    pos: EditorPosition,
  ): Promise<EditorSelectionRangeNode | null> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return null;
    }
    const ranges = await this.lsp.requestSelectionRanges(filePath, [pos]);
    const first = ranges[0];
    return first ? mapSelectionRangeNode(first) : null;
  }

  async provideDocumentLinks(filePath: string): Promise<readonly EditorDocumentLink[]> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return [];
    }
    const links = await this.lsp.requestDocumentLinks(filePath);
    return links.map((link) => ({
      start: { line: link.range.start.line, column: link.range.start.column },
      end: { line: link.range.end.line, column: link.range.end.column },
      target: link.target ?? null,
      tooltip: link.tooltip ?? null,
    }));
  }

  async refreshSemanticTokens(filePath: string): Promise<boolean> {
    if (!this.lsp.isDesktopLive() || !filePath) {
      return false;
    }
    try {
      const tokens = await this.lsp.requestSemanticTokens(filePath);
      return tokens.length > 0;
    } catch {
      return false;
    }
  }

  provideInlayHints(
    text: string,
    language: LanguageId,
    filePath?: string,
    lineNumbers?: readonly number[],
  ): readonly EditorInlayHint[] {
    this.cacheRevision();
    if (this.lsp.isDesktopLive() && filePath) {
      const span = textLineSpan(text, lineNumbers);
      const cached = this.inlayCache.get(filePath);
      // Debounced: the hashed viewport text changes with every keystroke and scroll step.
      const textKey = `${span.firstLine}:${hashTextContentFnv1a(text)}`;
      this.inlayRefresh.request(filePath, textKey, () => {
        void this.lsp
          .requestInlayHints(filePath, {
            start: { line: span.firstLine, column: 1 },
            end: { line: span.lastLine, column: 1_000_000 },
          })
          .then((hints) => {
            this.inlayCache.set(filePath, hints.map(toEditorInlayHint));
            this.cacheRevision.update((v) => v + 1);
          })
          .catch(() => undefined);
      });
      if (cached && cached.length > 0) {
        return decorationsInText(cached, span);
      }
    }
    return this.fallback.provideInlayHints(text, language);
  }

  provideCodeLenses(
    text: string,
    language: LanguageId,
    filePath?: string,
    lineNumbers?: readonly number[],
  ): readonly EditorCodeLens[] {
    this.cacheRevision();
    if (this.lsp.isDesktopLive() && filePath) {
      const cached = this.lensCache.get(filePath);
      this.lensRefresh.request(filePath, hashTextContentFnv1a(text), () => {
        void this.lsp
          .requestCodeLens(filePath)
          .then((lenses) => {
            this.lensCache.set(filePath, lenses.map(toEditorCodeLens));
            this.cacheRevision.update((v) => v + 1);
          })
          .catch(() => undefined);
      });
      if (cached && cached.length > 0) {
        return decorationsInText(cached, textLineSpan(text, lineNumbers));
      }
    }
    return this.fallback.provideCodeLenses(text, language);
  }

  provideGhostCompletion(): string | null {
    return null;
  }

  /** Lets the editor skip the request and its context round trips while inline AI is off. */
  isInlineCompletionActive(): boolean {
    return this.aiService !== null && this.aiService.inlineCompletionMode() !== 'disabled';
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
        recentEdits: request.recentEdits,
        imports: request.imports,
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

  async provideNextEditAsync(
    request: EditorNextEditRequest,
    abortSignal: AbortSignal,
  ): Promise<EditorNextEditProposal | null> {
    if (abortSignal.aborted || !this.aiService) {
      return null;
    }
    if (this.aiService.nextEditMode() === 'disabled') {
      return null;
    }
    const resp = await this.aiService.predictNextEdit(
      {
        requestId: request.requestId,
        bufferId: request.bufferId,
        filePath: request.filePath,
        language: request.language,
        documentVersion: request.documentVersion,
        caretLine: request.caretLine,
        caretColumn: request.caretColumn,
        windowStartLine: request.windowStartLine,
        documentWindow: request.documentWindow,
        openFiles: request.openFiles,
        workspaceRoot: this.lsp.workspaceRoot() || null,
      },
      abortSignal,
    );
    if (abortSignal.aborted || resp.cancelled || resp.stale || resp.excludedByIgnore) {
      return null;
    }
    return resp.proposal ?? null;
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
      const edit = await this.lsp.requestRename(filePath, pos, newName);
      return edit ? fromLspWorkspaceEdit(edit, `Rename to ${newName}`) : null;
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
