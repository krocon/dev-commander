import {
  CustomLspServerSpec,
  CustomLspServersSnapshot,
  InstalledLanguagePackResult,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspBackendApi,
  LspInstallProgress,
  LspInstallResult,
  LspRegistryServerStatus,
  JavaEnvironmentInfo,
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
  LspEvent,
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
  LspPullDiagnosticsResult,
  LspRange,
  LspScoredCompletion,
  LspSelectionRange,
  LspServerCapabilitiesSummary,
  LspServerKind,
  LspServerStatus,
  LspSignatureHelp,
  LspSnippetContext,
  LspStatementCompletionEdit,
  LspSymbolInformation,
  LspTextEdit,
  LspTypeHierarchyResult,
  LspWorkspaceDiagnosticsResult,
  LspWorkspaceEdit,
  LspWorkspaceEditPreview,
  PythonEnvDiscoveryResult,
  RustRunnableTarget,
} from '@dev-commander/ide-workbench/tokens';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriLspBackend implements LspBackendApi {
  readonly isDesktopLive = true;
  private workspaceRoot = '.';

  setWorkspaceRoot(root: string): void {
    this.workspaceRoot = root.trim();
  }

  async listServerStatuses(): Promise<readonly LspServerStatus[]> {
    return invokeCommand<LspServerStatus[]>('lsp_list_statuses', {
      workspaceRoot: this.workspaceRoot,
    });
  }

  async startServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    this.workspaceRoot = root;
    return invokeCommand<LspServerStatus>('lsp_start_server', {
      workspaceRoot: root,
      kind,
    });
  }

  async stopServer(kind: LspServerKind): Promise<void> {
    await invokeCommand<void>('lsp_stop_server', { kind });
  }

  async restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    if (!this.workspaceRoot && root) {
      this.workspaceRoot = root;
    }
    return invokeCommand<LspServerStatus>('lsp_restart_server', {
      workspaceRoot: root,
      kind,
    });
  }

  async subscribeEvents(onEvent: (event: LspEvent) => void): Promise<void> {
    const channel = createIpcChannel<LspEvent>(onEvent);
    await invokeCommand<void>('lsp_subscribe_events', { onEvent: channel });
  }

  async getLogs(kind: LspServerKind): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_get_logs', { kind });
  }

  async updateWorkspaceFolders(folders: readonly string[]): Promise<void> {
    await invokeCommand<void>('lsp_update_workspace_folders', { folders: [...folders] });
  }

  async setFormattingPriority(languageId: string, order: readonly LspServerKind[]): Promise<void> {
    await invokeCommand<void>('lsp_set_formatting_priority', {
      languageId,
      order: [...order],
    });
  }

  async getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]> {
    return invokeCommand<LspDiagnostic[]>('lsp_get_diagnostics', {
      uri: uri ?? null,
    });
  }

  async pullDiagnostics(uri: string): Promise<LspPullDiagnosticsResult> {
    return invokeCommand<LspPullDiagnosticsResult>('lsp_pull_diagnostics', { uri });
  }

  async pullWorkspaceDiagnostics(): Promise<LspWorkspaceDiagnosticsResult> {
    return invokeCommand<LspWorkspaceDiagnosticsResult>('lsp_pull_workspace_diagnostics', {});
  }

  async requestCompletion(
    uri: string,
    position: LspPosition,
    context?: LspCompletionContext,
  ): Promise<LspCompletionList> {
    return invokeCommand<LspCompletionList>('lsp_completion', {
      uri,
      position,
      context: context ?? null,
    });
  }

  async resolveCompletionItem(uri: string, item: LspCompletionItem): Promise<LspCompletionItem> {
    return invokeCommand<LspCompletionItem>('lsp_completion_resolve', { uri, item });
  }

  async getServerCapabilities(uri: string): Promise<LspServerCapabilitiesSummary | null> {
    return invokeCommand<LspServerCapabilitiesSummary | null>('lsp_server_capabilities', { uri });
  }

  async rankCompletions(
    language: string,
    prefix: string,
    candidates: readonly LspCompletionRankCandidate[],
    caseSensitivity: LspCompletionCaseSensitivity = 'firstLetter',
    filterNonMatching = true,
  ): Promise<readonly LspScoredCompletion[]> {
    return invokeCommand<LspScoredCompletion[]>('editor_rank_completions', {
      language,
      prefix,
      candidates,
      caseSensitivity,
      filterNonMatching,
    });
  }

  async recordCompletionSelection(language: string, symbol: string): Promise<void> {
    await invokeCommand<void>('editor_record_completion_selection', {
      language,
      symbol,
    });
  }

  async resetCompletionFrecency(): Promise<void> {
    await invokeCommand<void>('editor_reset_completion_frecency', {});
  }

  async parseSnippet(
    body: string,
    context: LspSnippetContext,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspParsedSnippet> {
    return invokeCommand<LspParsedSnippet>('editor_parse_snippet', {
      body,
      context,
      indentStyle: indentStyle ?? null,
    });
  }

  async loadLiveTemplates(): Promise<readonly LspLiveTemplateEntry[]> {
    return invokeCommand<LspLiveTemplateEntry[]>('editor_load_live_templates', {});
  }

  async saveLiveTemplates(templates: readonly LspLiveTemplateEntry[]): Promise<void> {
    await invokeCommand<void>('editor_save_live_templates', {
      templates,
    });
  }

  async analyzeExpectedType(
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<LspExpectedTypeHint> {
    return invokeCommand<LspExpectedTypeHint>('editor_expected_type', {
      text,
      language,
      position,
    });
  }

  async completeStatement(
    text: string,
    language: string,
    position: LspEditorPos1Based,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspStatementCompletionEdit> {
    return invokeCommand<LspStatementCompletionEdit>('editor_complete_statement', {
      text,
      language,
      position,
      indentStyle: indentStyle ?? null,
    });
  }

  async hippieCandidates(
    text: string,
    position: LspEditorPos1Based,
    otherBuffers?: readonly (readonly [string, string])[],
    maxCandidates = 64,
  ): Promise<LspHippieCompletionResult> {
    return invokeCommand<LspHippieCompletionResult>('editor_hippie_candidates', {
      text,
      position,
      otherBuffers: otherBuffers ?? null,
      maxCandidates,
    });
  }

  async pathCompletions(
    workspaceRoot: string,
    filePath: string,
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<readonly LspPathCompletionItem[]> {
    return invokeCommand<LspPathCompletionItem[]>('editor_path_completions', {
      workspaceRoot,
      filePath,
      text,
      language,
      position,
    });
  }

  async requestHover(uri: string, position: LspPosition): Promise<LspHover | null> {
    return invokeCommand<LspHover | null>('lsp_hover', { uri, position });
  }

  async requestSignatureHelp(uri: string, position: LspPosition): Promise<LspSignatureHelp | null> {
    return invokeCommand<LspSignatureHelp | null>('lsp_signature_help', { uri, position });
  }

  async requestDefinition(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_definition', { uri, position });
  }

  async requestDeclaration(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_declaration', { uri, position });
  }

  async requestTypeDefinition(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_type_definition', { uri, position });
  }

  async requestImplementation(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_implementation', { uri, position });
  }

  async requestReferences(
    uri: string,
    position: LspPosition,
    includeDeclaration = true,
  ): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_references', {
      uri,
      position,
      includeDeclaration,
    });
  }

  async requestPrepareRename(
    uri: string,
    position: LspPosition,
  ): Promise<LspPrepareRenameResult | null> {
    return invokeCommand<LspPrepareRenameResult | null>('lsp_prepare_rename', { uri, position });
  }

  async requestRename(
    uri: string,
    position: LspPosition,
    newName: string,
  ): Promise<LspWorkspaceEdit | null> {
    return invokeCommand<LspWorkspaceEdit | null>('lsp_rename', { uri, position, newName });
  }

  async requestCodeActions(
    uri: string,
    range: LspRange,
    diagnostics: readonly LspDiagnostic[],
  ): Promise<readonly LspCodeAction[]> {
    return invokeCommand<LspCodeAction[]>('lsp_code_action', { uri, range, diagnostics });
  }

  async requestInlayHints(uri: string, range: LspRange): Promise<readonly LspInlayHint[]> {
    return invokeCommand<LspInlayHint[]>('lsp_inlay_hints', { uri, range });
  }

  async requestFormatting(
    uri: string,
    tabSize = 2,
    insertSpaces = true,
  ): Promise<readonly LspTextEdit[]> {
    return invokeCommand<LspTextEdit[]>('lsp_formatting', { uri, tabSize, insertSpaces });
  }

  async requestSemanticTokens(uri: string): Promise<readonly LspDecodedSemanticToken[]> {
    return invokeCommand<LspDecodedSemanticToken[]>('lsp_semantic_tokens', { uri });
  }

  async requestCodeLens(uri: string): Promise<readonly LspCodeLens[]> {
    return invokeCommand<LspCodeLens[]>('lsp_code_lens', { uri });
  }

  async previewWorkspaceEdit(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview> {
    return invokeCommand<LspWorkspaceEditPreview>('lsp_preview_workspace_edit', {
      workspaceRoot: this.workspaceRoot,
      edit: {
        changes: edit.changes,
        resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
        orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
      },
      label: label ?? null,
    });
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_apply_workspace_edit', {
      workspaceRoot: this.workspaceRoot,
      edit: {
        changes: edit.changes,
        resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
        orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
      },
    });
  }

  async respondApplyEdit(
    editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
    failureReason?: string | null,
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_respond_apply_edit', {
      workspaceRoot: this.workspaceRoot,
      editId,
      approved,
      edit: edit
        ? {
            changes: edit.changes,
            resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
            orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
          }
        : null,
      failureReason: failureReason ?? null,
    });
  }

  async extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]> {
    return invokeCommand<RustRunnableTarget[]>('lsp_extract_rust_runnables', { source: text });
  }

  async detectServers(workspaceRoot: string): Promise<readonly LspServerStatus[]> {
    return invokeCommand<LspServerStatus[]>('lsp_detect_servers', {
      workspaceRoot,
    });
  }

  async requestDocumentSymbols(uri: string): Promise<readonly LspDocumentSymbol[]> {
    return invokeCommand<LspDocumentSymbol[]>('lsp_document_symbol', { uri });
  }

  async requestWorkspaceSymbols(
    query: string,
    kind?: LspServerKind,
  ): Promise<readonly LspSymbolInformation[]> {
    return invokeCommand<LspSymbolInformation[]>('lsp_workspace_symbol', {
      query,
      kind: kind ?? null,
    });
  }

  async requestCallHierarchy(uri: string, position: LspPosition): Promise<LspCallHierarchyResult> {
    return invokeCommand<LspCallHierarchyResult>('lsp_call_hierarchy', { uri, position });
  }

  async requestTypeHierarchy(uri: string, position: LspPosition): Promise<LspTypeHierarchyResult> {
    return invokeCommand<LspTypeHierarchyResult>('lsp_type_hierarchy', { uri, position });
  }

  async requestLinkedEditingRange(
    uri: string,
    position: LspPosition,
  ): Promise<LspLinkedEditingRanges | null> {
    return invokeCommand<LspLinkedEditingRanges | null>('lsp_linked_editing_range', {
      uri,
      position,
    });
  }

  async requestDocumentHighlights(
    uri: string,
    position: LspPosition,
  ): Promise<readonly LspDocumentHighlight[]> {
    return invokeCommand<LspDocumentHighlight[]>('lsp_document_highlight', { uri, position });
  }

  async requestFoldingRanges(uri: string): Promise<readonly LspFoldingRange[]> {
    return invokeCommand<LspFoldingRange[]>('lsp_folding_ranges', { uri });
  }

  async requestSelectionRanges(
    uri: string,
    positions: readonly LspPosition[],
  ): Promise<readonly LspSelectionRange[]> {
    return invokeCommand<LspSelectionRange[]>('lsp_selection_ranges', {
      uri,
      positions: [...positions],
    });
  }

  async requestDocumentLinks(uri: string): Promise<readonly LspDocumentLink[]> {
    return invokeCommand<LspDocumentLink[]>('lsp_document_links', { uri });
  }

  async detectPythonEnvironment(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<PythonEnvDiscoveryResult>('lsp_detect_python_env', {
      workspaceRoot: root,
      explicitPythonPath: explicitPythonPath ?? null,
    });
  }
  async detectJavaEnvironment(workspaceRoot?: string): Promise<JavaEnvironmentInfo> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<JavaEnvironmentInfo>('lsp_detect_java_env', {
      workspaceRoot: root,
    });
  }

  async cleanJavaWorkspaceCache(workspaceRoot?: string): Promise<boolean> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<boolean>('lsp_clean_java_workspace_cache', {
      workspaceRoot: root,
    });
  }

  async requestJavaClassfileContents(uri: string): Promise<string | null> {
    return invokeCommand<string | null>('lsp_java_classfile_contents', { uri });
  }

  async listLanguagePacks(): Promise<readonly LanguagePackStatus[]> {
    return invokeCommand<LanguagePackStatus[]>('language_pack_list');
  }

  async suggestLanguagePackForPath(path: string): Promise<LanguagePackSuggestion> {
    return invokeCommand<LanguagePackSuggestion>('language_pack_suggest_for_path', { path });
  }

  async setLanguagePackEnabled(
    packId: string,
    enabled: boolean,
    workspaceRoot?: string,
  ): Promise<LanguagePackStatus> {
    return invokeCommand<LanguagePackStatus>('language_pack_set_enabled', {
      packId,
      enabled,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async installLanguagePackExtension(
    sourcePath: string,
    confirmed: boolean,
    workspaceRoot?: string,
  ): Promise<InstalledLanguagePackResult> {
    return invokeCommand<InstalledLanguagePackResult>('language_pack_install_extension', {
      sourcePath,
      confirmed,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async uninstallLanguagePackExtension(packId: string, workspaceRoot?: string): Promise<void> {
    await invokeCommand<void>('language_pack_uninstall_extension', {
      packId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async listLspRegistry(
    workspaceRoot?: string,
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]> {
    const root = workspaceRoot?.trim() || this.workspaceRoot || null;
    return invokeCommand<LspRegistryServerStatus[]>('lsp_registry_list', {
      workspaceRoot: root,
      activeFilePath: activeFilePath?.trim() || null,
    });
  }

  async installLspServer(
    serverId: string,
    confirmed: boolean,
    onProgress: (progress: LspInstallProgress) => void,
    workspaceRoot?: string,
  ): Promise<LspInstallResult> {
    const onProgressChannel = createIpcChannel<LspInstallProgress>((progress) => {
      onProgress(progress);
    });
    return invokeCommand<LspInstallResult>('lsp_install_server', {
      serverId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
      confirmed,
      onProgress: onProgressChannel,
    });
  }

  async uninstallLspServer(serverId: string, workspaceRoot?: string): Promise<void> {
    await invokeCommand<void>('lsp_uninstall_server', {
      serverId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async loadCustomLspServers(workspaceRoot?: string): Promise<CustomLspServersSnapshot> {
    return invokeCommand<CustomLspServersSnapshot>('lsp_load_custom_servers', {
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async saveUserCustomLspServers(
    servers: readonly CustomLspServerSpec[],
    workspaceRoot?: string,
  ): Promise<readonly CustomLspServerSpec[]> {
    return invokeCommand<CustomLspServerSpec[]>('lsp_save_user_custom_servers', {
      servers: [...servers],
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async approveProjectLspServer(
    workspaceRoot: string,
    serverId: string,
    specHash: string,
    approved: boolean,
    confirmed: boolean,
  ): Promise<CustomLspServersSnapshot> {
    return invokeCommand<CustomLspServersSnapshot>('lsp_approve_project_server', {
      workspaceRoot,
      serverId,
      specHash,
      approved,
      confirmed,
    });
  }
}

/**
 * Direct Tauri IPC implementation of `DatabaseBackendApi` backed by Rust `crates/dc-sql`
 * (live SQLite, PostgreSQL, and MySQL drivers with TLS/SSL, cancellation, timeouts,
 * server-side LIMIT/OFFSET pagination, EXPLAIN, and dialect-aware exports).
 * Never extends `BrowserDatabaseBackendFake`.
 */

export function createLspBackend(): LspBackendApi {
  return isDesktopRuntime()
    ? new TauriLspBackend()
    : createLazyBackendProxy<LspBackendApi>(
        () =>
          import('@dev-commander/ide-workbench/lsp-in-memory').then(
            (m) => new m.BrowserLspBackendFake(),
          ),
        { isDesktopLive: false },
      );
}
