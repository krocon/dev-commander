import { WritableSignal } from '@angular/core';
import {
  LspBackendApi,
  LspCallHierarchyResult,
  LspCodeAction,
  LspCodeLens,
  LspCompletionCaseSensitivity,
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionList,
  LspCompletionRankCandidate,
  LspDecodedSemanticToken,
  LspDiagnostic,
  LspDocumentHighlight,
  LspDocumentLink,
  LspDocumentSymbol,
  LspEditorPos1Based,
  LspExpectedTypeHint,
  LspFoldingRange,
  LspHippieCompletionResult,
  LspHover,
  LspInlayHint,
  LspLinkedEditingRanges,
  LspLiveTemplateEntry,
  LspLocation,
  LspParsedSnippet,
  LspPathCompletionItem,
  LspPosition,
  LspPrepareRenameResult,
  LspRange,
  LspScoredCompletion,
  LspSelectionRange,
  LspServerCapabilitiesSummary,
  LspServerKind,
  LspSignatureHelp,
  LspSnippetContext,
  LspStatementCompletionEdit,
  LspSymbolInformation,
  LspTextEdit,
  LspTypeHierarchyResult,
  LspWorkspaceEdit,
} from './lsp.models';
import { pathToFileUri, sameFsPath } from './lsp-utils.helper';

export abstract class LspFeaturesBase {
  protected readonly capabilitiesCache = new Map<string, LspServerCapabilitiesSummary | null>();
  protected abstract get backend(): LspBackendApi;
  protected abstract readonly workspaceRootSignal: WritableSignal<string>;
  protected abstract readonly diagnosticsSignal: WritableSignal<readonly LspDiagnostic[]>;

  async requestCompletion(
    filePath: string,
    position: LspPosition,
    context?: LspCompletionContext,
  ): Promise<LspCompletionList> {
    const raw = await this.backend.requestCompletion(pathToFileUri(filePath), position, context);
    if (Array.isArray(raw)) {
      return { isIncomplete: false, items: raw };
    }
    return raw as LspCompletionList;
  }

  async resolveCompletionItem(
    filePath: string,
    item: LspCompletionItem,
  ): Promise<LspCompletionItem> {
    if (!this.backend.resolveCompletionItem) {
      return item;
    }
    return this.backend.resolveCompletionItem(pathToFileUri(filePath), item);
  }

  async getServerCapabilities(filePath: string): Promise<LspServerCapabilitiesSummary | null> {
    if (!filePath || !this.backend.getServerCapabilities) {
      return null;
    }
    const uri = pathToFileUri(filePath);
    if (this.capabilitiesCache.has(uri)) {
      return this.capabilitiesCache.get(uri) ?? null;
    }
    try {
      const caps = await this.backend.getServerCapabilities(uri);
      if (caps !== null) {
        this.capabilitiesCache.set(uri, caps);
      }
      return caps;
    } catch {
      return null;
    }
  }

  async rankCompletions(
    language: string,
    prefix: string,
    candidates: readonly LspCompletionRankCandidate[],
    caseSensitivity: LspCompletionCaseSensitivity = 'firstLetter',
    filterNonMatching = true,
  ): Promise<readonly LspScoredCompletion[] | null> {
    if (!this.backend.rankCompletions) {
      return null;
    }
    try {
      return await this.backend.rankCompletions(
        language,
        prefix,
        candidates,
        caseSensitivity,
        filterNonMatching,
      );
    } catch {
      return null;
    }
  }

  async recordCompletionSelection(language: string, symbol: string): Promise<void> {
    if (!language || !symbol || !this.backend.recordCompletionSelection) {
      return;
    }
    try {
      await this.backend.recordCompletionSelection(language, symbol);
    } catch {
      // Non-critical telemetry/frecency update
    }
  }

  async resetCompletionFrecency(): Promise<void> {
    if (!this.backend.resetCompletionFrecency) {
      return;
    }
    await this.backend.resetCompletionFrecency();
  }

  async parseSnippet(
    body: string,
    context: LspSnippetContext,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspParsedSnippet | null> {
    if (!this.backend.parseSnippet) {
      return null;
    }
    try {
      return await this.backend.parseSnippet(body, context, indentStyle);
    } catch {
      return null;
    }
  }

  async loadLiveTemplates(): Promise<readonly LspLiveTemplateEntry[]> {
    if (!this.backend.loadLiveTemplates) {
      return [];
    }
    try {
      return await this.backend.loadLiveTemplates();
    } catch {
      return [];
    }
  }

  async saveLiveTemplates(templates: readonly LspLiveTemplateEntry[]): Promise<void> {
    if (!this.backend.saveLiveTemplates) {
      return;
    }
    await this.backend.saveLiveTemplates(templates);
  }

  async analyzeExpectedType(
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<LspExpectedTypeHint | null> {
    if (!this.backend.analyzeExpectedType) {
      return null;
    }
    try {
      return await this.backend.analyzeExpectedType(text, language, position);
    } catch {
      return null;
    }
  }

  async completeStatement(
    text: string,
    language: string,
    position: LspEditorPos1Based,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspStatementCompletionEdit | null> {
    if (!this.backend.completeStatement) {
      return null;
    }
    try {
      return await this.backend.completeStatement(text, language, position, indentStyle);
    } catch {
      return null;
    }
  }

  async hippieCandidates(
    text: string,
    position: LspEditorPos1Based,
    otherBuffers?: readonly (readonly [string, string])[],
    maxCandidates = 64,
  ): Promise<LspHippieCompletionResult | null> {
    if (!this.backend.hippieCandidates) {
      return null;
    }
    try {
      return await this.backend.hippieCandidates(text, position, otherBuffers, maxCandidates);
    } catch {
      return null;
    }
  }

  async pathCompletions(
    filePath: string,
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<readonly LspPathCompletionItem[]> {
    const wsRoot = this.workspaceRootSignal();
    if (!wsRoot || !filePath || !this.backend.pathCompletions) {
      return [];
    }
    try {
      return await this.backend.pathCompletions(wsRoot, filePath, text, language, position);
    } catch {
      return [];
    }
  }

  async requestHover(filePath: string, position: LspPosition): Promise<LspHover | null> {
    return this.backend.requestHover(pathToFileUri(filePath), position);
  }

  async requestSignatureHelp(
    filePath: string,
    position: LspPosition,
  ): Promise<LspSignatureHelp | null> {
    if (!this.backend.requestSignatureHelp) {
      return null;
    }
    return this.backend.requestSignatureHelp(pathToFileUri(filePath), position);
  }

  async requestDefinition(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestDefinition) {
      return [];
    }
    return this.backend.requestDefinition(pathToFileUri(filePath), position);
  }

  async requestTypeDefinition(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestTypeDefinition) {
      return [];
    }
    return this.backend.requestTypeDefinition(pathToFileUri(filePath), position);
  }

  async requestDeclaration(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestDeclaration) {
      return [];
    }
    return this.backend.requestDeclaration(pathToFileUri(filePath), position);
  }

  async requestImplementation(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestImplementation) {
      return [];
    }
    return this.backend.requestImplementation(pathToFileUri(filePath), position);
  }

  async requestReferences(
    filePath: string,
    position: LspPosition,
    includeDeclaration = true,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestReferences) {
      return [];
    }
    return this.backend.requestReferences(pathToFileUri(filePath), position, includeDeclaration);
  }

  async requestPrepareRename(
    filePath: string,
    position: LspPosition,
  ): Promise<LspPrepareRenameResult | null> {
    if (!this.backend.requestPrepareRename) {
      return null;
    }
    return this.backend.requestPrepareRename(pathToFileUri(filePath), position);
  }

  async requestRename(
    filePath: string,
    position: LspPosition,
    newName: string,
  ): Promise<LspWorkspaceEdit | null> {
    if (!this.backend.requestRename) {
      return null;
    }
    return this.backend.requestRename(pathToFileUri(filePath), position, newName);
  }

  async requestCodeActionsAt(filePath: string, range: LspRange): Promise<readonly LspCodeAction[]> {
    const uri = pathToFileUri(filePath);
    const matching = this.diagnosticsSignal().filter(
      (d) =>
        sameFsPath(d.uri, uri) &&
        d.range.start.line <= range.end.line &&
        d.range.end.line >= range.start.line,
    );
    return this.backend.requestCodeActions(uri, range, matching);
  }

  async requestInlayHints(filePath: string, range: LspRange): Promise<readonly LspInlayHint[]> {
    if (!this.backend.requestInlayHints) {
      return [];
    }
    return this.backend.requestInlayHints(pathToFileUri(filePath), range);
  }

  async requestFormatting(
    filePath: string,
    tabSize = 2,
    insertSpaces = true,
  ): Promise<readonly LspTextEdit[]> {
    if (!this.backend.requestFormatting) {
      return [];
    }
    return this.backend.requestFormatting(pathToFileUri(filePath), tabSize, insertSpaces);
  }

  async requestSemanticTokens(filePath: string): Promise<readonly LspDecodedSemanticToken[]> {
    if (!this.backend.requestSemanticTokens) {
      return [];
    }
    return this.backend.requestSemanticTokens(pathToFileUri(filePath));
  }

  async requestCodeLens(filePath: string): Promise<readonly LspCodeLens[]> {
    if (!this.backend.requestCodeLens) {
      return [];
    }
    return this.backend.requestCodeLens(pathToFileUri(filePath));
  }

  async requestDocumentSymbols(filePath: string): Promise<readonly LspDocumentSymbol[]> {
    if (!filePath || !this.backend.requestDocumentSymbols) {
      return [];
    }
    try {
      return await this.backend.requestDocumentSymbols(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }

  async requestWorkspaceSymbols(
    query: string,
    kind?: LspServerKind,
  ): Promise<readonly LspSymbolInformation[]> {
    if (!this.backend.requestWorkspaceSymbols) {
      return [];
    }
    try {
      return await this.backend.requestWorkspaceSymbols(query, kind);
    } catch {
      return [];
    }
  }

  async requestCallHierarchy(
    filePath: string,
    position: LspPosition,
  ): Promise<LspCallHierarchyResult> {
    if (!filePath || !this.backend.requestCallHierarchy) {
      return { root: null, incoming: [], outgoing: [] };
    }
    try {
      return await this.backend.requestCallHierarchy(pathToFileUri(filePath), position);
    } catch {
      return { root: null, incoming: [], outgoing: [] };
    }
  }

  async requestTypeHierarchy(
    filePath: string,
    position: LspPosition,
  ): Promise<LspTypeHierarchyResult> {
    if (!filePath || !this.backend.requestTypeHierarchy) {
      return { root: null, supertypes: [], subtypes: [] };
    }
    try {
      return await this.backend.requestTypeHierarchy(pathToFileUri(filePath), position);
    } catch {
      return { root: null, supertypes: [], subtypes: [] };
    }
  }

  async requestLinkedEditingRange(
    filePath: string,
    position: LspPosition,
  ): Promise<LspLinkedEditingRanges | null> {
    if (!filePath || !this.backend.requestLinkedEditingRange) {
      return null;
    }
    try {
      return await this.backend.requestLinkedEditingRange(pathToFileUri(filePath), position);
    } catch {
      return null;
    }
  }

  async requestDocumentHighlights(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspDocumentHighlight[]> {
    if (!filePath || !this.backend.requestDocumentHighlights) {
      return [];
    }
    try {
      return await this.backend.requestDocumentHighlights(pathToFileUri(filePath), position);
    } catch {
      return [];
    }
  }

  async requestFoldingRanges(filePath: string): Promise<readonly LspFoldingRange[]> {
    if (!filePath || !this.backend.requestFoldingRanges) {
      return [];
    }
    try {
      return await this.backend.requestFoldingRanges(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }

  async requestSelectionRanges(
    filePath: string,
    positions: readonly LspPosition[],
  ): Promise<readonly LspSelectionRange[]> {
    if (!filePath || positions.length === 0 || !this.backend.requestSelectionRanges) {
      return [];
    }
    try {
      return await this.backend.requestSelectionRanges(pathToFileUri(filePath), positions);
    } catch {
      return [];
    }
  }

  async requestDocumentLinks(filePath: string): Promise<readonly LspDocumentLink[]> {
    if (!filePath || !this.backend.requestDocumentLinks) {
      return [];
    }
    try {
      return await this.backend.requestDocumentLinks(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }
}
