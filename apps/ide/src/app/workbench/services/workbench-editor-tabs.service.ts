import {
  AiDiskFileSyncEvent,
  LspWorkspaceEdit,
  ProjectTreeNode,
  parseFileLinkTarget,
  pathToFileUri,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import {
  BufferSummary,
  EditorDocumentLink,
  EditorImageMetrics,
  EditorWorkspaceEditPayload,
  ViewportFrame,
  VimStatusDto,
  binaryFileCategoryLabel,
  extractBinaryErrorMessage,
  isRasterImagePath,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor/core';
import { NotebookActionBridgeService } from '@dev-commander/super-editor/notebook-token';
import {
  ActionCatalogService,
  BreadcrumbPickerEntry,
  BreadcrumbSegment,
  MarkdownViewMode,
} from '@dev-commander/ui-kit';
import { Injectable, inject } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import {
  basenameOf,
  buildFrameSelectionSignature,
  isFocusInsideFindPanel,
  mapLspDocSymbolToStructure,
} from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchEditorTabsService {
  private readonly notebookActions = inject(NotebookActionBridgeService);
  private wb!: WorkbenchHost;
  private findInFilesOpenSeq = 0;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- Edit ---
    catalog.registerHandler('edit.undo', () => {
      void this.wb.editorRef()?.undoActive();
    });
    catalog.registerHandler('edit.redo', () => {
      void this.wb.editorRef()?.redoActive();
    });
    catalog.registerHandler('edit.cut', () => {
      void this.wb.editorRef()?.cutSelection();
    });
    catalog.registerHandler('edit.copy', () => {
      void this.wb.editorRef()?.copySelection();
    });
    catalog.registerHandler('edit.copyPlain', () => {
      void this.wb.editorRef()?.copySelection();
    });
    catalog.registerHandler('edit.copyPathReference', () => {
      this.wb.actions.openCopyPathModal(this.wb.computed.activeFileDisplayPath());
    });
    catalog.registerHandler('edit.paste', () => {
      void this.wb.editorRef()?.pasteFromClipboard();
    });
    catalog.registerHandler('edit.delete', () => {
      void this.wb.editorRef()?.deleteSelectionOrForwardChar();
    });
    catalog.registerHandler('edit.find', () => {
      void this.wb.editorRef()?.openFind(false);
    });
    catalog.registerHandler('edit.replace', () => {
      void this.wb.editorRef()?.openFind(true);
    });
    catalog.registerHandler('edit.findInFiles', () => {
      void this.openFindInFiles({ replaceMode: false });
    });
    catalog.registerHandler('edit.replaceInFiles', () => {
      void this.openFindInFiles({ replaceMode: true });
    });
    catalog.registerHandler('edit.findUsages', () => {
      const symbol = this.extractWordAtCaret();
      this.wb.findInFilesReplaceMode.set(false);
      this.wb.nav.ensureBottomTool('find');
      if (symbol) {
        this.wb.searchService.query.set(symbol);
        void this.wb.searchService.search();
      } else {
        this.wb.searchService.focusQueryRequestSeq.update((n) => n + 1);
      }
    });
    catalog.registerHandler('edit.searchInSelection', () => {
      const editor = this.wb.editorRef();
      if (!editor) {
        return;
      }
      if (!editor.searchOptions().inSelection) {
        editor.toggleSearchOption('inSelection');
      }
      void editor.openFind(false, { skipSelectionPrefill: true });
    });
    catalog.registerHandler('edit.selectAll', () => {
      void this.wb.editorRef()?.executeOperation('selectAll');
    });
    catalog.registerHandler('edit.addCaretsToLineEnds', () => {
      void this.wb.editorRef()?.executeOperation('addCursorsToLineEnds');
    });
    catalog.registerHandler('edit.extendSelection', () => {
      void this.wb.editorRef()?.executeOperation('expandWordSelection');
    });
    catalog.registerHandler('edit.shrinkSelection', () => {
      void this.wb.editorRef()?.shrinkSelection();
    });
    catalog.registerHandler('edit.toggleCase', () => {
      void this.wb.editorRef()?.executeOperation('toggleCase');
    });
    catalog.registerHandler('edit.joinLines', () => {
      void this.wb.editorRef()?.executeOperation('joinLines');
    });
    catalog.registerHandler('edit.duplicateLine', () => {
      void this.wb.editorRef()?.executeOperation('duplicateLine');
    });
    catalog.registerHandler('edit.sortLines', () => {
      void this.wb.editorRef()?.executeOperation('sortLinesAsc');
    });
    catalog.registerHandler('edit.reverseLines', () => {
      void this.wb.editorRef()?.executeOperation('reverseLines');
    });
    catalog.registerHandler('edit.transposeLines', () => {
      void this.wb.editorRef()?.executeOperation('transposeLines');
    });
    catalog.registerHandler('edit.indent', () => {
      void this.wb.editorRef()?.executeOperation('indentLines');
    });
    catalog.registerHandler('edit.unindent', () => {
      void this.wb.editorRef()?.executeOperation('unindentLines');
    });
    catalog.registerHandler('edit.convertIndents', () => {
      void this.wb.editorRef()?.toggleIndentStyle();
    });
    catalog.registerHandler('edit.encodeXmlHtml', () => {
      void this.wb.editorRef()?.encodeXmlHtmlActiveSelection();
    });

    // --- Code ---
    catalog.registerHandler('code.overrideMethods', () => {
      void this.wb.editorRef()?.toggleCodeActions();
    });
    catalog.registerHandler('code.implementMethods', () => {
      void this.wb.editorRef()?.toggleCodeActions();
    });
    catalog.registerHandler('code.generate', () => {
      this.wb.generatorOpen.set(true);
    });
    catalog.registerHandler('code.createJsDoc', () => {
      void this.wb
        .editorRef()
        ?.createJsDocAtCaret()
        .then((inserted) => {
          if (inserted) {
            this.wb.toastService.show('Created JSDoc comment', { severity: 'success' });
          } else {
            this.wb.toastService.show(
              'Place the caret on a JavaScript or TypeScript declaration to create a JSDoc comment',
              { severity: 'info' },
            );
          }
        });
    });
    catalog.registerHandler('code.generateWithAi', () => {
      void this.wb.ai.openInlineAiPrompt();
    });
    catalog.registerHandler('code.completion', () => {
      void this.wb.editorRef()?.triggerCompletions();
    });
    catalog.registerHandler('code.smartCompletion', () => {
      void this.wb.editorRef()?.triggerSmartCompletions();
    });
    catalog.registerHandler('code.completeStatement', () => {
      void this.wb.editorRef()?.completeCurrentStatement();
    });
    catalog.registerHandler('code.hippieCompletion', () => {
      void this.wb.editorRef()?.triggerHippieCompletion(1);
    });
    catalog.registerHandler('code.hippieCompletionBackward', () => {
      void this.wb.editorRef()?.triggerHippieCompletion(-1);
    });
    catalog.registerHandler('code.acceptInlineWord', () => {
      void this.wb.editorRef()?.acceptInlineWord();
    });
    catalog.registerHandler('code.acceptInlineLine', () => {
      void this.wb.editorRef()?.acceptInlineLine();
    });
    catalog.registerHandler('code.nextInlineCompletion', () => {
      this.wb.editorRef()?.nextInlineCompletion();
    });
    catalog.registerHandler('code.prevInlineCompletion', () => {
      this.wb.editorRef()?.prevInlineCompletion();
    });
    catalog.registerHandler('code.inspectCode', () => {
      this.wb.tools.openAnalysisSection('metrics');
      this.wb.nav.ensureBottomTool('problems');
    });
    catalog.registerHandler('code.cleanup', () => {
      void this.wb
        .editorRef()
        ?.optimizeImportsActiveBuffer()
        .then(() => this.wb.editorRef()?.reformatActiveBuffer());
      this.wb.toastService.show('Cleaned up imports and formatting in active file', {
        severity: 'success',
      });
    });
    catalog.registerHandler('code.liveTemplate', () => {
      void this.wb.editorRef()?.triggerCompletions();
    });
    catalog.registerHandler('code.surroundWith', () => {
      void this.wb.editorRef()?.surroundActiveSelection('try');
    });
    catalog.registerHandler('code.folding.collapse', () => {
      this.wb.editorRef()?.collapseFoldAtCaret();
    });
    catalog.registerHandler('code.folding.expand', () => {
      this.wb.editorRef()?.expandFoldAtCaret();
    });
    catalog.registerHandler('code.lineComment', () => {
      void this.wb.editorRef()?.executeOperation('toggleLineComment');
    });
    catalog.registerHandler('code.blockComment', () => {
      void this.wb.editorRef()?.executeOperation('toggleBlockComment');
    });
    catalog.registerHandler('code.reformat', () => {
      void this.wb.editorRef()?.reformatActiveBuffer();
    });
    catalog.registerHandler('code.autoIndent', () => {
      void this.wb.editorRef()?.reformatActiveBuffer();
    });
    catalog.registerHandler('code.optimizeImports', () => {
      void this.wb.editorRef()?.optimizeImportsActiveBuffer();
    });
    catalog.registerHandler('code.moveStatementUp', () => {
      void this.wb.editorRef()?.executeOperation('moveLinesUp');
    });
    catalog.registerHandler('code.moveStatementDown', () => {
      void this.wb.editorRef()?.executeOperation('moveLinesDown');
    });
    catalog.registerHandler('code.moveLineUp', () => {
      void this.wb.editorRef()?.executeOperation('moveLinesUp');
    });
    catalog.registerHandler('code.moveLineDown', () => {
      void this.wb.editorRef()?.executeOperation('moveLinesDown');
    });

    // --- Refactor ---
    catalog.registerHandler('refactor.rename', () => {
      this.wb.editorRef()?.openInlineRename();
    });
    catalog.registerHandler('refactor.extractMethod', () => {
      void this.wb.editorRef()?.toggleCodeActions();
    });
    catalog.registerHandler('refactor.moveSymbol', () => {
      this.wb.analysisInitialTab.set('metrics');
      this.wb.nav.ensureLeftTool('analysis');
    });

    // --- Accessibility & Modal Editing ---
    catalog.registerHandler('editor.toggleScreenReaderMode', () => {
      this.toggleScreenReaderMode();
    });
    catalog.registerHandler('editor.toggleTabFocusMode', () => {
      this.toggleTabFocusMode();
    });
    catalog.registerHandler('editor.readCurrentLine', () => {
      this.wb.editorRef()?.readCurrentLineAloud();
    });

    // --- Jupyter Notebooks (delegated to lazy @defer <dc-notebook-editor>) ---
    const notebookIds = [
      'notebook.runCell',
      'notebook.runCellInPlace',
      'notebook.runAll',
      'notebook.interruptKernel',
      'notebook.restartKernel',
      'notebook.addCodeCell',
      'notebook.addMarkdownCell',
      'notebook.clearOutputs',
      'notebook.toggleRawSource',
    ] as const;
    for (const actionId of notebookIds) {
      catalog.registerHandler(actionId, () => {
        if (!this.notebookActions.dispatch(actionId)) {
          this.wb.toastService.show('Open a .ipynb notebook first', { severity: 'info' });
        }
      });
    }
    catalog.registerHandler('editor.readLineDiagnostics', () => {
      this.wb.editorRef()?.readCurrentLineDiagnosticsAloud();
    });
    catalog.registerHandler('diff.accessibleNextChange', () => {
      this.navigateAccessibleDiff(1);
    });
    catalog.registerHandler('diff.accessiblePrevChange', () => {
      this.navigateAccessibleDiff(-1);
    });
    catalog.registerHandler('editor.toggleVimMode', () => {
      this.toggleVimMode();
    });
    catalog.registerHandler('help.accessibilityHelp', () => {
      this.wb.editorRef()?.openAccessibilityHelp();
    });
  }

  async openFindInFiles(
    options: {
      readonly replaceMode?: boolean;
      readonly onlyIfStaleQuery?: boolean;
      readonly ensureOpen?: boolean;
    } = {},
  ): Promise<void> {
    const focusInFindPanel = isFocusInsideFindPanel();
    if (options.replaceMode !== undefined) {
      this.wb.findInFilesReplaceMode.set(options.replaceMode);
    }
    if (options.ensureOpen !== false) {
      this.wb.nav.ensureBottomTool('find');
    }
    const seq = ++this.findInFilesOpenSeq;
    const shouldTryPrefill =
      !focusInFindPanel &&
      (!options.onlyIfStaleQuery || this.wb.searchService.shouldPrefillOnTabSwitch());

    if (shouldTryPrefill) {
      const editor = this.wb.editorRef();
      const selected =
        editor && typeof editor.readSearchSelection === 'function'
          ? await editor.readSearchSelection()
          : null;
      if (seq !== this.findInFilesOpenSeq) {
        return;
      }
      if (selected !== null) {
        this.wb.searchService.query.set(selected);
        this.wb.searchService.requestQueryFocus();
        const root = this.wb.computed.activeProjectRoot() || this.wb.searchService.workspaceRoot();
        void this.wb.searchService.search(root);
        return;
      }
    }

    this.wb.searchService.requestQueryFocus();
  }

  notifyUnsupportedBinaryFile(path: string, backendReason?: string): void {
    const name = basenameOf(path) || path;
    const category = binaryFileCategoryLabel(path);
    const reason =
      backendReason && backendReason.trim().length > 0
        ? backendReason.trim()
        : `${category} - use right-click -> Open In -> Open in Associated Application`;
    this.wb.lastRunMessage.set(
      `Skipped binary file ${name} (${category}) - not displayable in editor`,
    );
    this.wb.toastService.show(`Binary file '${name}' cannot be displayed in the editor`, {
      detail: reason,
      severity: 'info',
    });
  }

  async openFileInEditor(path: string, line = 1, column = 1): Promise<void> {
    if (isUnsupportedBinaryPath(path)) {
      this.notifyUnsupportedBinaryFile(path);
      return;
    }
    const editor = this.wb.editorRef();
    if (editor) {
      try {
        await editor.openFileAt(path, line, column);
      } catch (err: unknown) {
        if (isUnsupportedBinaryError(err)) {
          this.notifyUnsupportedBinaryFile(path, extractBinaryErrorMessage(err));
          return;
        }
        const detail = extractBinaryErrorMessage(err);
        this.wb.toastService.show(`Failed to open ${basenameOf(path) || path}`, {
          detail: detail || undefined,
          severity: 'error',
        });
        return;
      }
      this.wb.activeEditorWorkspacePanel.set(null);
      const activeBuf =
        this.wb.activeEditorBuffer() ??
        editor.buffers().find((b) => b.id === editor.activeBufferId()) ??
        null;
      const isImage = isRasterImagePath(path);
      const skipFullText =
        isImage ||
        Boolean(activeBuf?.largeFileProfile?.disableFullTextSync) ||
        this.wb.backend.isDesktop;
      let text = '';
      if (!skipFullText) {
        if (activeBuf && this.wb.runtime.pendingActiveBufferTextFetch?.bufferId === activeBuf.id) {
          text = await this.wb.runtime.pendingActiveBufferTextFetch.promise;
        } else {
          text = await editor.getActiveBufferText();
        }
      }
      this.wb.activeBufferText.set(text);
      this.recordEditorRecentLocation(
        activeBuf ?? {
          title: basenameOf(path),
          path,
        },
        this.wb.activeEditorFrame(),
        false,
        { line, column, fullText: text },
      );
    } else {
      this.wb.activeEditorWorkspacePanel.set(null);
    }
    const match = this.wb.files().find((f) => f.path === path || f.name === basenameOf(path));
    if (match) {
      this.wb.activeFileId.set(match.id);
    }
  }

  onEditorBufferSaved(buffer: BufferSummary): void {
    if (buffer.path) {
      const normPath = buffer.path.replace(/\\/g, '/');
      this.wb.runtime.recentSelfSaves.set(normPath, Date.now());
      this.wb.runtime.dismissedConflictContent.delete(normPath);
      this.wb.runtime.knownDiskContent.delete(normPath);
    }
    this.wb.toastService.show(`Saved ${buffer.title}`, {
      detail: buffer.path ?? undefined,
      severity: 'success',
    });
    if (buffer.path && this.wb.testRunnerService.liveTestingEnabled()) {
      void this.wb.testRunnerService.notifyFilesChanged([buffer.path]);
    }
    if (buffer.path) {
      const savedPath = buffer.path;
      const skipFullText = Boolean(buffer.largeFileProfile?.disableFullTextSync);
      const skipLsp = Boolean(buffer.largeFileProfile?.disableLspSync);
      if (skipFullText) {
        this.recordEditorRecentLocation(buffer, this.wb.activeEditorFrame(), true, {
          fullText: '',
        });
      } else {
        void this.wb
          .editorRef()
          ?.getActiveBufferText()
          .then((text) => {
            this.recordEditorRecentLocation(buffer, this.wb.activeEditorFrame(), true, {
              fullText: text,
            });
            if (!this.wb.backend.isDesktop && this.wb.workspaceBackend?.recordHistorySnapshot) {
              void this.wb.workspaceBackend.recordHistorySnapshot(savedPath, text, 'save');
            }
          });
      }
      if (!skipLsp) {
        void this.wb.lspService.pullDiagnostics(savedPath);
        void this.refreshLspOutlineSymbols(savedPath);
        void this.wb.productivityService.refreshTodosFromBackend();
        void this.wb.git.refreshActiveEditorVcsOverlays(
          savedPath,
          this.wb.settingsStore.committed().versionControl.showInlineBlame,
        );
      }
    }
    void this.wb.project.refreshProjectContext(this.wb.computed.activeProjectRoot());
  }

  onEditorBreakpointToggled(line: number): void {
    const filePath = this.wb.computed.activeFileDisplayPath();
    void this.wb.debugService.toggleBreakpoint(filePath, line);
    this.wb.toastService.show(`Toggled breakpoint at ${basenameOf(filePath)}:${line}`, {
      severity: 'info',
      durationMs: 1800,
    });
  }

  async resolveActiveBufferTextOnDemand(): Promise<string> {
    const cached = this.wb.activeBufferText();
    if (cached) {
      return cached;
    }
    const editor = this.wb.editorRef();
    if (!editor || typeof editor.getActiveBufferText !== 'function') {
      return '';
    }
    try {
      return await editor.getActiveBufferText();
    } catch {
      return '';
    }
  }

  onExplorerFileOpened(node: ProjectTreeNode): void {
    if (isUnsupportedBinaryPath(node.path)) {
      this.notifyUnsupportedBinaryFile(node.path);
      return;
    }
    this.wb.lastRunMessage.set(`Opened ${node.relativePath || node.name}`);
    void this.wb.openFileInEditor(node.path, 1, 1);
  }

  onActiveImageMetricsChange(metrics: EditorImageMetrics | null): void {
    this.wb.activeImageMetrics.set(metrics);
  }

  onActiveEditorBufferChange(buffer: BufferSummary | null): void {
    this.wb.activeEditorBuffer.set(buffer);
    if (!buffer || !isRasterImagePath(buffer.path ?? buffer.title)) {
      this.wb.activeImageMetrics.set(null);
    }
    if (buffer) {
      const path = buffer.path ?? buffer.title;
      const caretLine = this.wb.activeEditorFrame()?.caret?.line ?? 1;
      const caretCol = this.wb.activeEditorFrame()?.caret?.column ?? 1;
      this.wb.searchService.recordLocation({
        filePath: path,
        relPath: path,
        line: caretLine,
        column: caretCol,
        label: buffer.title,
      });
      if (isRasterImagePath(path)) {
        this.wb.activeBufferText.set('');
        this.recordEditorRecentLocation(buffer, null, false, {
          line: 1,
          column: 1,
          fullText: '',
        });
        return;
      }
      if (buffer.largeFileProfile?.disableFullTextSync || this.wb.backend.isDesktop) {
        this.wb.runtime.pendingActiveBufferTextFetch = null;
        this.wb.activeBufferText.set('');
        this.recordEditorRecentLocation(buffer, this.wb.activeEditorFrame(), buffer.dirty, {
          line: caretLine,
          column: caretCol,
          fullText: '',
        });
      } else {
        const editor = this.wb.editorRef();
        if (editor) {
          const promise = editor.getActiveBufferText();
          this.wb.runtime.pendingActiveBufferTextFetch = { bufferId: buffer.id, promise };
          void promise.then((text) => {
            if (this.wb.runtime.pendingActiveBufferTextFetch?.promise === promise) {
              this.wb.runtime.pendingActiveBufferTextFetch = null;
            }
            if (this.wb.activeEditorBuffer()?.id !== buffer.id) {
              return;
            }
            this.wb.activeBufferText.set(text);
            this.recordEditorRecentLocation(buffer, this.wb.activeEditorFrame(), buffer.dirty, {
              line: caretLine,
              column: caretCol,
              fullText: text,
            });
          });
        }
      }
      if (
        buffer.path &&
        !isRasterImagePath(buffer.path) &&
        !isUnsupportedBinaryPath(buffer.path) &&
        !buffer.largeFileProfile?.disableLspSync
      ) {
        this.wb.lspService.setActiveFileUri(pathToFileUri(buffer.path));
        void this.wb.lspService.pullDiagnostics(buffer.path);
        void this.refreshLspOutlineSymbols(buffer.path);
      } else {
        this.wb.runtime.lspOutlineSymbols.set([]);
      }
    }
  }

  onActiveEditorFrameChange(frame: ViewportFrame | null): void {
    this.wb.activeEditorFrame.set(frame);
    const buffer = this.wb.activeEditorBuffer();
    if (!frame || !buffer) {
      this.wb.searchService.notifyEditorSelectionChanged('');
      return;
    }
    this.wb.searchService.notifyEditorSelectionChanged(
      buildFrameSelectionSignature(buffer.id, frame),
    );
    const filePath = buffer.path ?? buffer.title;
    if (frame.trackedBookmarks && frame.trackedBookmarks.length > 0 && filePath) {
      this.wb.searchService.applyTrackedBookmarkLines(filePath, frame.trackedBookmarks);
    }
    const prev = this.wb.runtime.lastRecordedLocation;
    const lineDelta =
      prev && prev.filePath === filePath ? Math.abs(prev.line - frame.caret.line) : 99;
    const becameChanged = frame.dirty && (!prev || prev.filePath !== filePath || !prev.changed);
    if (!prev || prev.filePath !== filePath || lineDelta >= 3 || becameChanged) {
      this.recordEditorRecentLocation(buffer, frame, frame.dirty);
    }
  }

  async refreshLspOutlineSymbols(filePath: string): Promise<void> {
    if (!filePath || !this.wb.lspService.isDesktopLive()) {
      this.wb.runtime.lspOutlineSymbols.set([]);
      return;
    }
    const seq = ++this.wb.runtime.lspOutlineSeq;
    const symbols = await this.wb.lspService.requestDocumentSymbols(filePath);
    if (
      seq !== this.wb.runtime.lspOutlineSeq ||
      !sameFsPath(this.wb.activeEditorBuffer()?.path, filePath)
    ) {
      return;
    }
    this.wb.runtime.lspOutlineSymbols.set(symbols.map(mapLspDocSymbolToStructure));
  }

  onEditorDocumentLinkActivated(link: EditorDocumentLink): void {
    const target = link.target?.trim();
    if (!target) {
      return;
    }
    if (/^https?:\/\//i.test(target)) {
      void this.wb.openExternalUrl(target);
      return;
    }
    const parsed = parseFileLinkTarget(target);
    if (!parsed.path) {
      return;
    }
    void this.wb.openFileInEditor(parsed.path, parsed.line, parsed.column);
  }

  async onEditorWorkspaceEdit(payload: EditorWorkspaceEditPayload): Promise<void> {
    const changes: Record<
      string,
      {
        range: {
          start: { line: number; column: number };
          end: { line: number; column: number };
        };
        newText: string;
      }[]
    > = {};
    for (const [filePath, edits] of Object.entries(payload.changes)) {
      const uri = filePath.startsWith('file://') ? filePath : pathToFileUri(filePath);
      changes[uri] = edits.map((e) => ({
        range: {
          start: { line: e.start.line, column: e.start.column },
          end: { line: e.end.line, column: e.end.column },
        },
        newText: e.newText,
      }));
    }
    const wsEdit: LspWorkspaceEdit = {
      changes,
      resourceOperations: payload.resourceOperations,
      orderedOperations: payload.orderedOperations as LspWorkspaceEdit['orderedOperations'],
    };
    if ((payload.resourceOperations?.length ?? 0) > 0) {
      await this.wb.lspService.requestWorkspaceEditWithPreview(
        wsEdit,
        payload.label ?? 'Apply Workspace Edit',
      );
      return;
    }
    const touched = await this.wb.lspService.applyWorkspaceEdit(wsEdit);
    if (touched.length > 0) {
      if (this.wb.backend.isDesktop) {
        await this.wb.editorRef()?.syncFromBackendState();
      } else {
        await this.wb.projFiles.syncOpenFilesWithDisk(touched);
      }
      this.wb.toastService.show(`Applied workspace edit to ${touched.length} file(s)`, {
        severity: 'success',
      });
    }
  }

  recordEditorRecentLocation(
    buffer: Pick<BufferSummary, 'title' | 'path'>,
    frame: ViewportFrame | null,
    changed: boolean,
    override?: { readonly line?: number; readonly column?: number; readonly fullText?: string },
  ): void {
    const filePath = (buffer.path ?? buffer.title).replace(/\\/g, '/');
    if (!filePath) {
      return;
    }
    const line = Math.max(1, Math.floor(override?.line ?? frame?.caret?.line ?? 1));
    const column = Math.max(1, Math.floor(override?.column ?? frame?.caret?.column ?? 1));
    const root = this.wb.computed.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const prefix = root ? `${root}/` : '';
    const relPath =
      prefix && filePath.startsWith(prefix) ? filePath.slice(prefix.length) : filePath;

    const snippetLines: {
      readonly lineNumber: number;
      readonly text: string;
      readonly highlighted?: boolean;
    }[] = [];

    if (frame && frame.lines.length > 0) {
      for (const fl of frame.lines) {
        if (fl.lineNumber >= line - 2 && fl.lineNumber <= line + 2) {
          snippetLines.push({
            lineNumber: fl.lineNumber,
            text: fl.text,
            highlighted: fl.lineNumber === line,
          });
        }
      }
    }
    if (snippetLines.length === 0 && override?.fullText) {
      const allLines = override.fullText.split(/\r?\n/);
      const start = Math.max(1, line - 2);
      const end = Math.min(allLines.length, line + 2);
      for (let ln = start; ln <= end; ln++) {
        snippetLines.push({
          lineNumber: ln,
          text: allLines[ln - 1] ?? '',
          highlighted: ln === line,
        });
      }
    }

    this.wb.runtime.lastRecordedLocation = { filePath, line, changed };
    this.wb.productivityService.recordLocation({
      filePath,
      relPath,
      line,
      column,
      changed,
      label: buffer.title,
      snippetLines: snippetLines.length > 0 ? snippetLines : undefined,
    });
  }

  selectFile(fileId: string): void {
    this.wb.activeEditorWorkspacePanel.set(null);
    this.wb.activeFileId.set(fileId);
    this.wb.layoutService.openTabInPane(this.wb.layoutService.activePaneId(), fileId);
    const tab = this.wb.files().find((f) => f.id === fileId);
    if (tab) {
      void this.wb.editorRef()?.openFileAt(tab.path, 1, 1, tab.lines.map((l) => l.text).join('\n'));
    }
  }

  openWelcomeNewScratch(): void {
    this.wb.activeEditorWorkspacePanel.set(null);
    void this.wb.editorRef()?.createUntitledBuffer();
  }

  cycleEditorLineEnding(): void {
    void this.wb.editorRef()?.cycleLineEnding();
  }

  toggleEditorEncoding(): void {
    this.wb.editorRef()?.toggleEncodingPicker();
  }

  toggleEditorIndentStyle(): void {
    void this.wb.editorRef()?.toggleIndentStyle();
  }

  toggleScreenReaderMode(): void {
    const next = !this.wb.computed.isScreenReaderModeActive();
    this.wb.settingsStore.patchAppearance({
      screenReaderMode: next ? 'on' : 'off',
      supportScreenReaders: next,
    });
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
    this.wb.toastService.show(
      next ? 'Screen Reader Optimized Mode enabled' : 'Screen Reader Optimized Mode disabled',
      { severity: 'info' },
    );
  }

  toggleTabFocusMode(): void {
    const editor = this.wb.editorRef();
    const next = editor ? editor.toggleTabFocusMode() : !this.wb.editorTabFocusMode();
    this.wb.editorTabFocusMode.set(next);
    this.wb.toastService.show(
      next
        ? 'Tab Moves Focus enabled (Tab moves focus instead of indenting)'
        : 'Tab Moves Focus disabled (Tab indents in editor)',
      { severity: 'info' },
    );
  }

  toggleVimMode(): void {
    const next = !this.wb.settingsStore.committed().editorGeneral.vimModeEnabled;
    this.wb.settingsStore.patchEditorGeneral({ vimModeEnabled: next });
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
    this.wb.toastService.show(next ? 'Vim Mode enabled' : 'Vim Mode disabled', {
      severity: 'info',
    });
  }

  onVimStatusChange(status: VimStatusDto): void {
    this.wb.activeVimStatus.set(status);
  }

  onVimCloseRequested(action: 'close' | 'saveAndClose' | 'forceClose'): void {
    const editor = this.wb.editorRef();
    const activeId = editor?.activeBufferId();
    if (!editor || !activeId) {
      return;
    }
    if (action === 'saveAndClose') {
      void editor.saveActiveBuffer().then(() => editor.closeTab(activeId));
    } else if (action === 'forceClose') {
      void editor.closeTab(activeId, { force: true });
    } else {
      void editor.closeTab(activeId);
    }
  }

  navigateAccessibleDiff(direction: 1 | -1): void {
    const compare = this.wb.fileCompareRef();
    const compareVisible =
      this.wb.activeEditorWorkspacePanel() === 'compare' ||
      (this.wb.layoutService.bottomDock().open &&
        this.wb.layoutService.bottomDock().activeToolId === 'compare');
    if (compare && compareVisible) {
      if (direction > 0) {
        compare.nextDifference();
      } else {
        compare.prevDifference();
      }
      return;
    }
    void this.wb.editorRef()?.navigateAccessibleDiff(direction);
  }

  openEditorFileTypePicker(): void {
    this.wb.editorRef()?.openActiveFileTypePicker();
  }

  extractWordAtCaret(): string {
    const frame = this.wb.activeEditorFrame();
    if (!frame) {
      return '';
    }
    const fullText = this.wb.activeBufferText();
    let lineText: string;
    let col = Math.max(0, frame.caret.column - 1);
    if (fullText) {
      const lines = fullText.split('\n');
      lineText = lines[Math.max(0, frame.caret.line - 1)] ?? '';
      col = Math.min(lineText.length, col);
    } else {
      const frameLine = frame.lines.find((l) => l.lineNumber === frame.caret.line);
      if (!frameLine) return '';
      lineText = frameLine.text;
      col = Math.max(0, Math.min(lineText.length, frame.caret.column - 1 - frame.firstCol));
    }
    const isWord = (ch: string) => /[A-Za-z0-9_$]/.test(ch);
    let start = col;
    let end = col;
    if (start > 0 && !isWord(lineText[start] ?? '') && isWord(lineText[start - 1] ?? '')) {
      start -= 1;
      end = start;
    }
    while (start > 0 && isWord(lineText[start - 1] ?? '')) {
      start -= 1;
    }
    while (end < lineText.length && isWord(lineText[end] ?? '')) {
      end += 1;
    }
    return lineText.slice(start, end).trim();
  }

  async resolveContentForTab(bufferId?: string, filePath?: string | null): Promise<string> {
    const editor = this.wb.editorRef();
    if (editor && bufferId) {
      try {
        return await editor.getBufferText(bufferId);
      } catch {
        // Fall through to path lookup.
      }
    }
    if (filePath && this.wb.backend.isDesktop) {
      try {
        return await this.wb.backend.readTextFile(filePath);
      } catch {
        // Fall through to active buffer text.
      }
    }
    return this.wb.activeBufferText();
  }

  onEditorMinimapChange(enabled: boolean): void {
    this.wb.layoutService.updateSession({ minimapEnabled: enabled });
  }

  onEditorMarkdownViewModeChange(mode: MarkdownViewMode): void {
    this.wb.layoutService.updateSession({ markdownViewMode: mode });
  }

  onEditorWordWrapChange(enabled: boolean): void {
    if (this.wb.settingsStore.committed().editorGeneral.softWrapsEnabled === enabled) {
      return;
    }
    this.wb.settingsStore.patchEditorGeneral({ softWrapsEnabled: enabled });
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
  }

  async refreshOpenEditorBuffersForPaths(events: readonly AiDiskFileSyncEvent[]): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor || events.length === 0) {
      return;
    }
    const openBuffers = editor.buffers();
    if (openBuffers.length === 0) {
      return;
    }
    for (const ev of events) {
      const targetNorm = ev.filePath.replace(/\\/g, '/');
      const relNorm = ev.relPath ? ev.relPath.replace(/\\/g, '/') : '';
      const matching = openBuffers.filter((b) => {
        const bp = (b.path ?? '').replace(/\\/g, '/');
        if (!bp) return false;
        return (
          bp === targetNorm ||
          (relNorm.length > 0 && (bp.endsWith(`/${relNorm}`) || bp === relNorm)) ||
          targetNorm.endsWith(`/${bp}`)
        );
      });
      if (matching.length === 0) {
        continue;
      }
      let nextText = ev.content;
      if (nextText === undefined) {
        try {
          nextText = await this.wb.backend.readTextFile(matching[0].path ?? ev.filePath);
        } catch {
          continue;
        }
      }
      for (const buf of matching) {
        await editor.reloadBufferContent(buf.id, nextText);
        if (this.wb.activeEditorBuffer()?.id === buf.id) {
          this.wb.activeBufferText.set(nextText);
        }
      }
    }
  }

  onBreadcrumbSelect(segment: BreadcrumbSegment): void {
    const targetPath = segment.path ?? this.wb.computed.activeFileDisplayPath();
    this.wb.nav.ensureLeftTool('project');
    if (targetPath) {
      void this.wb.explorerService.revealPath(targetPath);
      this.wb.lastRunMessage.set(`Revealed ${segment.label} in Project Explorer`);
    }
  }

  async loadBreadcrumbEntries(dirPath: string): Promise<readonly BreadcrumbPickerEntry[]> {
    const { loadBreadcrumbDirectoryEntries } = await import('./breadcrumb-entries.loader');
    return loadBreadcrumbDirectoryEntries(
      this.wb.workspaceBackend,
      dirPath,
      this.wb.explorerService.openProjects(),
      this.wb.activeProject(),
      this.wb.computed.activeProjectRoot(),
      this.wb.settingsStore.committed().directories.hideIgnoredFiles,
    );
  }

  onBreadcrumbEntryActivated(entry: BreadcrumbPickerEntry): void {
    if (!entry.path) {
      return;
    }
    if (entry.isDir) {
      this.wb.nav.ensureLeftTool('project');
      void this.wb.explorerService.revealPath(entry.path);
      this.wb.lastRunMessage.set(`Revealed ${entry.label} in Project Explorer`);
      return;
    }
    void this.wb.openFileInEditor(entry.path, 1, 1);
  }
}
