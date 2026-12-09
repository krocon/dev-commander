import {
  CopyPathCopiedEvent,
  CopyReferenceFormatId,
  CopyReferenceOption,
  DeadCodeRow,
  GeneratedFile,
  LocalHistoryDialogMode,
  LocalHistoryLabelCreatedEvent,
  LocalHistoryLabelEvent,
  LocalHistoryRevertEvent,
  LocalHistorySelectionRange,
  LspDiagnostic,
  ProjectExplorerActionEvent,
  ScratchFileEntry,
  TimelineDiffRequest,
  fileUriToPath,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import {
  EditorTabActionEvent,
  extractBinaryErrorMessage,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor/core';
import { BackendCopyReferenceOption } from '../../core/backend/ide-backend.api';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import { EditorFileTab, basenameOf, buildRunFileCommand } from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchEditorActionsService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  onTimelineDiffRequested(req: TimelineDiffRequest): void {
    this.wb.git.openCustomDiff({
      leftLabel: req.leftLabel,
      rightLabel: req.rightLabel,
      leftContent: req.leftContent,
      rightContent: req.rightContent,
    });
  }

  onScratchOpened(scratch: ScratchFileEntry): void {
    void this.wb.editorRef()?.openFileAt(scratch.path, 1, 1, scratch.content);
    this.wb.lastRunMessage.set(`Opened scratch: ${scratch.name}`);
  }

  onDiagnosticSelected(diag: LspDiagnostic): void {
    const filePath = fileUriToPath(diag.uri);
    void this.wb.openFileInEditor(filePath, diag.range.start.line, diag.range.start.column);
    this.wb.toastService.show(`${diag.severity.toUpperCase()}: ${diag.message}`, {
      detail: `${basenameOf(filePath)}:${diag.range.start.line}:${diag.range.start.column}`,
      severity: diag.severity === 'error' ? 'error' : 'warning',
    });
  }

  onFilesGenerated(files: readonly GeneratedFile[]): void {
    this.wb.generatorOpen.set(false);
    void this.wb.explorerService.reloadAll();
    this.wb.toastService.show(`Generated ${files.length} framework file(s)`, {
      severity: 'success',
    });
  }

  onExplorerAction(event: ProjectExplorerActionEvent): void {
    switch (event.kind) {
      case 'openInFinder':
        void this.wb.backend.revealInOsFileManager(event.node.path);
        this.wb.toastService.show(`Revealed ${event.node.name}`, {
          detail: event.node.path,
          severity: 'info',
        });
        break;
      case 'openInAssociatedApp':
        void this.openPathInAssociatedApp(event.node.path, event.node.name);
        break;
      case 'openPathPopup':
        this.openCopyPathModal(event.node.path);
        break;
      case 'openInTerminal': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.wb.computed.activeProjectRoot();
        this.wb.run.openTerminalInDirectory(targetDir);
        this.wb.lastRunMessage.set(`Built-in Terminal opened at ${targetDir}`);
        break;
      }
      case 'openInExternalTerminal': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.wb.computed.activeProjectRoot();
        void this.wb.projFiles.openInExternalTerminal(targetDir);
        break;
      }
      case 'openInRightSplit':
        if (!event.node.isDir) {
          void this.openFileInRightSplit(event.node.path, event.node.name);
        }
        break;
      case 'openInNewWindow':
        if (!event.node.isDir) {
          void this.openPathInNewWindow(event.node.path, event.node.name);
        }
        break;
      case 'openInBrowser':
        if (!event.node.isDir) {
          void this.openFileInBrowser(event.node.path, event.node.name);
        }
        break;
      case 'copyPath':
        if (typeof navigator !== 'undefined' && navigator.clipboard) {
          void navigator.clipboard.writeText(event.payload ?? event.node.path);
        }
        this.wb.toastService.show('Copied path to clipboard', {
          detail: event.payload ?? event.node.path,
          severity: 'success',
        });
        break;
      case 'findInFiles': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.wb.computed.activeProjectRoot();
        this.wb.searchService.scopeKind.set('directory');
        this.wb.searchService.scopeDirectory.set(targetDir);
        this.wb.nav.ensureBottomTool('find');
        this.wb.searchService.requestQueryFocus();
        break;
      }
      case 'gitHistory':
        this.wb.git.openGitFileHistoryTab(event.node.path);
        break;
      case 'gitCompareWithHead':
        void this.wb.git.compareFileWithHead(event.node.path);
        break;
      case 'gitAddToGitignore':
        void this.wb.projFiles.requestAddToIgnoreFile(
          event.node.path,
          event.node.name,
          'gitIgnore',
          {
            projectId: event.projectId,
            isDir: event.node.isDir,
          },
        );
        break;
      case 'localHistoryShow':
        this.openLocalHistoryDialog({
          mode: event.node.isDir ? 'project' : 'file',
          path: event.node.path,
        });
        break;
      case 'localHistoryProject':
        this.openLocalHistoryDialog({
          mode: 'project',
          path: this.wb.computed.activeProjectRoot(),
        });
        break;
      case 'localHistoryRecentChanges':
        this.openLocalHistoryDialog({
          mode: 'recentChanges',
          path: this.wb.computed.activeProjectRoot(),
        });
        break;
      case 'localHistoryPutLabel':
        this.openHistoryLabelModal(event.node.path);
        break;
      case 'compareWith':
        void this.wb.git.compareNodeWithActiveFile(event.node);
        break;
      case 'runFile': {
        const resolved = buildRunFileCommand(event.node.path);
        if ('error' in resolved) {
          this.wb.toastService.show(resolved.error, {
            detail: event.node.path,
            severity: 'warning',
          });
          break;
        }
        const cwd = this.parentDirectoryOf(event.node.path) || this.wb.computed.activeProjectRoot();
        this.wb.run.executeCommandInTerminal(resolved.command, cwd);
        break;
      }
      case 'showNpmScripts':
        this.wb.run.showNpmScriptsInLeftSplit(event.node.path);
        break;
      case 'runHtmlServer':
        void this.wb.run.runHtmlFileInStaticServer(event.node.path, event.node.name);
        break;
      case 'closeProject':
        void this.wb.project.closeActiveProject(event.projectId, event.node.name);
        break;
      case 'closeOtherProjects':
        void this.wb.project.closeOtherProjects(event.projectId, event.node.name);
        break;
      case 'closeAllProjects':
        void this.wb.project.closeAllProjects();
        break;
    }
  }

  async openPathInAssociatedApp(path: string, displayName: string): Promise<void> {
    if (!this.wb.backend.isDesktop) {
      this.wb.toastService.show(
        `Open in Associated Application requires desktop app (${displayName})`,
        { detail: path, severity: 'info' },
      );
      return;
    }
    try {
      await this.wb.backend.openInAssociatedApp(path);
      this.wb.lastRunMessage.set(`Opened ${displayName} in associated application`);
      this.wb.toastService.show(`Opened ${displayName} in associated application`, {
        detail: path,
        severity: 'info',
      });
    } catch (err: unknown) {
      const detail = err instanceof Error ? err.message : String(err);
      this.wb.toastService.show(`Failed to open ${displayName}`, {
        detail,
        severity: 'error',
      });
    }
  }

  async openFileInRightSplit(filePath: string, displayName: string): Promise<void> {
    if (isUnsupportedBinaryPath(filePath)) {
      this.wb.tabs.notifyUnsupportedBinaryFile(filePath);
      return;
    }
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    try {
      await editor.openFileInRightSplit(filePath);
      this.wb.activeEditorWorkspacePanel.set(null);
      this.wb.lastRunMessage.set(`Opened ${displayName} in right split`);
    } catch (err: unknown) {
      if (isUnsupportedBinaryError(err)) {
        this.wb.tabs.notifyUnsupportedBinaryFile(filePath, extractBinaryErrorMessage(err));
        return;
      }
      this.wb.toastService.show(`Failed to open ${displayName} in right split`, {
        detail: extractBinaryErrorMessage(err),
        severity: 'error',
      });
    }
  }

  async openPathInNewWindow(filePath: string, title: string): Promise<void> {
    if (isUnsupportedBinaryPath(filePath)) {
      this.wb.tabs.notifyUnsupportedBinaryFile(filePath);
      return;
    }
    if (this.wb.backend.isDesktop) {
      try {
        await this.wb.backend.openFileInNewWindow(filePath, title);
        this.wb.toastService.show(`Opened ${title} in new window`, {
          detail: filePath,
          severity: 'success',
        });
      } catch (err: unknown) {
        this.wb.toastService.show('Failed to open new window', {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      }
    } else {
      await this.openFileInRightSplit(filePath, title);
      this.wb.toastService.show(`Opened ${title} in side-by-side split pane`, {
        detail: filePath,
        severity: 'info',
      });
    }
  }

  buildRemoteFileWebUrl(filePath: string): string | null {
    const remote = this.wb.activeGitRemoteUrl()?.trim();
    if (!remote || !/^https?:\/\//i.test(remote)) {
      return null;
    }
    const rel = this.wb.git.toRelativeRepoPath(filePath);
    if (!rel) {
      return null;
    }
    const rawBranch = this.wb.gitBranchLabel().trim();
    const branch = rawBranch && rawBranch !== 'no-git' && rawBranch !== 'HEAD' ? rawBranch : 'main';
    const cleanRemote = remote.replace(/\/+$/, '');
    const encodedRel = rel
      .split('/')
      .map((seg) => encodeURIComponent(seg))
      .join('/');
    if (cleanRemote.toLowerCase().includes('gitlab')) {
      return `${cleanRemote}/-/blob/${encodeURIComponent(branch)}/${encodedRel}`;
    }
    if (cleanRemote.toLowerCase().includes('bitbucket')) {
      return `${cleanRemote}/src/${encodeURIComponent(branch)}/${encodedRel}`;
    }
    return `${cleanRemote}/blob/${encodeURIComponent(branch)}/${encodedRel}`;
  }

  async openFileInBrowser(filePath: string, displayName: string): Promise<void> {
    const trimmed = filePath.trim();
    if (!trimmed) {
      return;
    }
    if (/^https?:\/\//i.test(trimmed)) {
      await this.wb.openExternalUrl(trimmed);
      return;
    }
    if (/\.html?$/i.test(trimmed)) {
      await this.wb.run.runHtmlFileInStaticServer(trimmed, displayName || basenameOf(trimmed));
      return;
    }
    const remoteUrl = this.buildRemoteFileWebUrl(trimmed);
    if (remoteUrl) {
      await this.wb.openExternalUrl(remoteUrl);
      this.wb.toastService.show(`Opened ${displayName} in browser`, {
        detail: remoteUrl,
        severity: 'info',
      });
      return;
    }
    await this.wb.run.runHtmlFileInStaticServer(trimmed, displayName || basenameOf(trimmed));
  }

  parentDirectoryOf(path: string): string {
    const normalized = path.replace(/\\/g, '/');
    const idx = normalized.lastIndexOf('/');
    return idx > 0 ? normalized.slice(0, idx) : normalized;
  }

  openCopyPathModal(path: string, line?: number, column?: number): void {
    const targetPath = path || this.wb.computed.activeFileDisplayPath();
    const targetLine = line ?? this.wb.activeEditorFrame()?.caret?.line ?? 1;
    const targetCol = column ?? this.wb.activeEditorFrame()?.caret?.column ?? 1;
    this.wb.copyPathTarget.set(targetPath);
    this.wb.copyPathLine.set(targetLine);
    this.wb.copyPathColumn.set(targetCol);
    this.wb.copyPathOptions.set(null);
    this.wb.copyPathDialogOpen.set(true);
    if (this.wb.backend.isDesktop) {
      void this.wb.backend
        .buildCopyPathReferences({
          filePath: targetPath,
          contentRoot: this.wb.computed.activeProjectRoot(),
          repoRoot: this.wb.computed.activeProjectRoot(),
          line: targetLine,
          column: targetCol,
          gitRef: this.wb.gitBranchLabel(),
        })
        .then((backendOpts) => {
          if (backendOpts && backendOpts.length > 0) {
            this.wb.copyPathOptions.set(backendOpts.map((opt) => this.mapBackendCopyRef(opt)));
          }
        })
        .catch(() => {
          // Falls back cleanly to client-side copy path calculation in CopyPathDialogComponent.
        });
    }
  }

  mapBackendCopyRef(opt: BackendCopyReferenceOption): CopyReferenceOption {
    const idMap: Readonly<Record<BackendCopyReferenceOption['format'], CopyReferenceFormatId>> = {
      absolutePath: 'absolutePath',
      fileName: 'fileName',
      fromContentRoot: 'contentRootPath',
      fromRepoRoot: 'repoRootPath',
      withLineColumn: 'pathWithLineCol',
      remotePermalink: 'remotePermalink',
    };
    return {
      id: idMap[opt.format],
      keyIndex: opt.shortcutKey,
      label: opt.label,
      description: opt.label,
      value: opt.value,
      available: opt.available,
    };
  }

  openHistoryLabelModal(path: string): void {
    this.wb.historyLabelTargetPath.set(path || this.wb.computed.activeFileDisplayPath());
    this.wb.historyLabelDialogOpen.set(true);
  }

  openLocalHistoryDialog(options: {
    readonly mode: LocalHistoryDialogMode;
    readonly path?: string;
    readonly selectionRange?: LocalHistorySelectionRange | null;
  }): void {
    const root = this.wb.computed.activeProjectRoot();
    const targetPath =
      options.mode === 'project' || options.mode === 'recentChanges'
        ? options.path || root
        : options.path || this.wb.computed.activeFileDisplayPath() || root;
    const editor = this.wb.editorRef();
    const range =
      options.mode === 'selection'
        ? (options.selectionRange ??
          (editor && typeof editor.getActiveSelectionLineRange === 'function'
            ? editor.getActiveSelectionLineRange()
            : null))
        : null;
    this.wb.localHistoryMode.set(options.mode);
    this.wb.localHistoryTargetPath.set(targetPath);
    this.wb.localHistorySelectionRange.set(range);
    const activePath = this.wb.computed.activeFileDisplayPath();
    if (
      (options.mode === 'file' || options.mode === 'selection') &&
      targetPath &&
      sameFsPath(targetPath, activePath)
    ) {
      this.wb.localHistoryCurrentContent.set(this.wb.activeBufferText());
      if (editor && typeof editor.getActiveBufferText === 'function') {
        void editor
          .getActiveBufferText()
          .then((live) => {
            if (
              this.wb.localHistoryDialogOpen() &&
              sameFsPath(this.wb.localHistoryTargetPath(), targetPath)
            ) {
              this.wb.localHistoryCurrentContent.set(live);
            }
          })
          .catch(() => undefined);
      }
    } else {
      this.wb.localHistoryCurrentContent.set(null);
    }
    if (targetPath && (options.mode === 'file' || options.mode === 'selection')) {
      this.wb.productivityService.setActiveFilePath(targetPath);
    }
    this.wb.localHistoryDialogOpen.set(true);
    this.wb.lastRunMessage.set(
      options.mode === 'project'
        ? `Local History: ${basenameOf(targetPath || 'Project')}`
        : options.mode === 'recentChanges'
          ? 'Local History: Recent Changes'
          : `Local History: ${basenameOf(targetPath || 'File')}`,
    );
  }

  async onLocalHistoryReverted(ev: LocalHistoryRevertEvent): Promise<void> {
    const normPath = ev.filePath.replace(/\\/g, '/');
    this.wb.runtime.recentSelfSaves.set(normPath, Date.now());
    try {
      if (this.wb.backend.isDesktop) {
        await this.wb.backend.writeTextFile(ev.filePath, ev.content);
      }
      const editor = this.wb.editorRef();
      if (editor) {
        const openBuffers = await editor.getOpenBuffersSnapshot();
        for (const buf of openBuffers) {
          if (buf.path && sameFsPath(buf.path, ev.filePath)) {
            await editor.reloadBufferContent(buf.id, ev.content);
            if (this.wb.activeEditorBuffer()?.id === buf.id) {
              this.wb.activeBufferText.set(ev.content);
            }
          }
        }
      }
      if (sameFsPath(this.wb.localHistoryTargetPath(), ev.filePath)) {
        this.wb.localHistoryCurrentContent.set(ev.content);
      }
      this.wb.lastRunMessage.set(`Reverted ${basenameOf(ev.filePath)} (${ev.label})`);
      this.wb.toastService.show(`Reverted ${basenameOf(ev.filePath)}`, {
        detail: ev.label,
        severity: 'success',
      });
      void this.wb.project.refreshProjectContext(this.wb.computed.activeProjectRoot());
    } catch (err: unknown) {
      this.wb.toastService.show('Failed to apply Local History revert', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onLocalHistoryDialogLabelCreated(ev: LocalHistoryLabelCreatedEvent): void {
    this.wb.toastService.show(`Saved Local History label "${ev.label}"`, {
      detail: ev.filePath,
      severity: 'success',
    });
  }

  onCopyPathCopied(ev: CopyPathCopiedEvent): void {
    this.wb.toastService.show(`Copied ${ev.option.label}`, {
      detail: ev.option.value,
      severity: 'success',
    });
  }

  openSaveAsModal(): void {
    const currentPath =
      this.wb.activeEditorBuffer()?.path ??
      (this.wb.computed.activeProjectRoot()
        ? `${this.wb.computed.activeProjectRoot().replace(/[\\/]+$/, '')}/${this.wb.computed.activeFileDisplayName() || 'untitled.txt'}`
        : this.wb.computed.activeFileDisplayName() || 'untitled.txt');
    this.wb.saveAsPathDraft.set(currentPath);
    this.wb.saveAsModalOpen.set(true);
  }

  onSaveAsPathInput(event: Event): void {
    this.wb.saveAsPathDraft.set((event.target as HTMLInputElement).value);
  }

  async submitSaveAsModal(event: Event): Promise<void> {
    event.preventDefault();
    const targetPath = this.wb.saveAsPathDraft().trim();
    if (!targetPath) {
      return;
    }
    this.wb.saveAsModalOpen.set(false);
    try {
      const saved = await this.wb.editorRef()?.saveActiveBuffer(targetPath);
      if (!saved && this.wb.backend.isDesktop) {
        await this.wb.backend.writeTextFile(targetPath, this.wb.activeBufferText());
      }
      this.wb.lastRunMessage.set(`Saved file as ${targetPath}`);
      this.wb.toastService.show(`Saved as ${basenameOf(targetPath)}`, {
        detail: targetPath,
        severity: 'success',
      });
    } catch (err: unknown) {
      this.wb.toastService.show('Save As failed', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onLocalHistoryLabelCreated(ev: LocalHistoryLabelEvent): void {
    this.wb.historyLabelDialogOpen.set(false);
    void this.wb.tabs.resolveContentForTab(undefined, ev.filePath).then((content) => {
      if (this.wb.backend.isDesktop) {
        void this.wb.backend
          .putLocalHistoryLabel(ev.filePath, content, ev.label)
          .then(() => {
            this.wb.toastService.show(`Saved Local History label "${ev.label}"`, {
              detail: ev.filePath,
              severity: 'success',
            });
          })
          .catch((err: unknown) => {
            this.wb.toastService.show('Failed to save Local History label', {
              detail: err instanceof Error ? err.message : String(err),
              severity: 'error',
            });
          });
        return;
      }
      this.wb.productivityService.addLocalHistorySnapshot(ev.filePath, ev.label, content, content);
      if (this.wb.workspaceBackend?.putHistoryLabel) {
        void this.wb.workspaceBackend.putHistoryLabel(ev.filePath, content, ev.label);
      }
      this.wb.toastService.show(`Saved Local History label "${ev.label}"`, {
        detail: ev.filePath,
        severity: 'success',
      });
    });
  }

  onEditorTabAction(ev: EditorTabActionEvent): void {
    const filePath = ev.path ?? this.wb.computed.activeFileDisplayPath();
    switch (ev.action) {
      case 'copyPathReference':
        this.openCopyPathModal(filePath, ev.line, ev.column);
        break;
      case 'createGist':
        this.wb.git.openCreateGistModal(ev.title, this.wb.activeBufferText());
        void this.wb.tabs.resolveContentForTab(ev.bufferId, filePath).then((content) => {
          if (this.wb.createGistDialogOpen()) {
            this.wb.gistTargetContent.set(content);
          }
        });
        break;
      case 'localHistoryPutLabel':
        this.openHistoryLabelModal(filePath);
        break;
      case 'localHistoryShow':
        this.openLocalHistoryDialog({ mode: 'file', path: filePath });
        break;
      case 'localHistoryShowSelection':
        this.openLocalHistoryDialog({
          mode: 'selection',
          path: filePath,
          selectionRange:
            ev.selectionStartLine && ev.selectionEndLine
              ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
              : null,
        });
        break;
      case 'localHistoryShowProject':
        this.openLocalHistoryDialog({
          mode: 'project',
          path: this.wb.computed.activeProjectRoot(),
        });
        break;
      case 'localHistoryRecentChanges':
        this.openLocalHistoryDialog({
          mode: 'recentChanges',
          path: this.wb.computed.activeProjectRoot(),
        });
        break;
      case 'configureEditorTabs':
        this.wb.nav.openSettings('editor-tabs');
        this.wb.toastService.show('Opened Settings > Editor Tabs', { severity: 'info' });
        break;
      case 'openInNewWindow':
        if (this.wb.backend.isDesktop) {
          void this.wb.backend
            .openFileInNewWindow(filePath, ev.title)
            .then(() => {
              this.wb.toastService.show(`Opened ${ev.title} in new window`, {
                detail: filePath,
                severity: 'success',
              });
            })
            .catch((err: unknown) => {
              this.wb.toastService.show('Failed to open new window', {
                detail: err instanceof Error ? err.message : String(err),
                severity: 'error',
              });
            });
        } else {
          void this.wb.editorRef()?.openSplit('horizontal');
          this.wb.toastService.show(`Opened ${ev.title} in side-by-side split pane`, {
            detail: filePath,
            severity: 'info',
          });
        }
        break;
      case 'toggleFileBookmark': {
        const line = ev.line ?? 1;
        void this.wb.searchService.toggleBookmark(filePath, line, ev.title);
        this.wb.nav.ensureLeftTool('bookmarks');
        this.wb.toastService.show(`Toggled bookmark for ${ev.title}:${line}`, { severity: 'info' });
        break;
      }
      case 'showBookmarks':
        this.wb.nav.ensureLeftTool('bookmarks');
        break;
      case 'openInExternalTerminal':
      case 'openInExternalTerminalSub':
        void this.wb.projFiles.openInExternalTerminal(filePath, ev.payload);
        break;
      case 'setDefaultExternalTerminalDir': {
        const parentDir = this.wb.run.resolveDirectoryForPath(filePath);
        this.wb.defaultExternalTerminalDir.set(parentDir);
        this.wb.toastService.show('Updated default External Terminal directory', {
          detail: parentDir,
          severity: 'success',
        });
        break;
      }
      case 'openInFileManager':
        void this.wb.backend.revealInOsFileManager(filePath);
        this.wb.toastService.show(`Revealed ${ev.title} in OS file manager`, {
          detail: filePath,
          severity: 'info',
        });
        break;
      case 'openInBuiltInTerminal': {
        const targetDir = this.wb.run.resolveDirectoryForPath(filePath);
        this.wb.run.openTerminalInDirectory(targetDir);
        this.wb.lastRunMessage.set(`Built-in Terminal opened at ${targetDir}`);
        break;
      }
      case 'openInProjectView':
        this.wb.nav.ensureLeftTool('project');
        void this.wb.explorerService.revealPath(filePath);
        break;
      case 'openInStructureView':
        this.wb.nav.ensureLeftTool('structure');
        break;
      case 'openInGitLog':
        this.wb.git.openGitSection('log');
        this.wb.lastRunMessage.set(`Git log for ${ev.title}`);
        break;
      case 'gitShowHistory':
        this.wb.git.openGitFileHistoryTab(filePath);
        break;
      case 'gitShowHistorySelection':
        this.wb.git.openGitFileHistoryTab(
          filePath,
          ev.selectionStartLine && ev.selectionEndLine
            ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
            : undefined,
        );
        break;
      case 'gitCompareWithHead':
        void this.wb.git.compareFileWithHead(filePath);
        break;
      case 'gitCommitFile':
        this.wb.git.openGitSection('commit');
        this.wb.lastRunMessage.set(`Git commit staging for ${ev.title}`);
        break;
      case 'gitAnnotateBlame':
        this.wb.git.openGitSection('commit', true);
        this.wb.lastRunMessage.set(`Git blame for ${ev.title}`);
        break;
      case 'openInDefaultBrowser':
        if (filePath) {
          void this.openFileInBrowser(filePath, ev.title);
        }
        break;
      case 'showNpmScripts':
        this.wb.nav.ensureLeftTool('npm');
        break;
      case 'runPackageInstall':
        this.wb.run.executeCommandInTerminal(`${this.wb.packagesService.packageManager()} install`);
        break;
      case 'addToIgnoreFile': {
        const kind = this.wb.projFiles.mapIgnoreFileKind(ev.payload);
        void this.wb.projFiles.requestAddToIgnoreFile(filePath, ev.title, kind);
        break;
      }
      case 'removeFromIgnoreFile': {
        const kind = this.wb.projFiles.mapIgnoreFileKind(ev.payload);
        if (this.wb.backend.isDesktop) {
          void this.wb.backend
            .removeIgnoreEntry(this.wb.computed.activeProjectRoot(), filePath, kind)
            .then((status) => {
              this.wb.toastService.show(
                `Removed ${ev.title} from ${status?.relativeFileName ?? ev.payload ?? '.gitignore'}`,
                { severity: 'success' },
              );
            })
            .catch((err: unknown) => {
              this.wb.toastService.show('Failed to remove ignore entry', {
                detail: err instanceof Error ? err.message : String(err),
                severity: 'error',
              });
            });
        } else {
          this.wb.toastService.show(`Removed ${ev.title} from ${ev.payload ?? '.gitignore'}`, {
            severity: 'success',
          });
        }
        break;
      }
      case 'renameFile':
        this.wb.projFiles.openRenameFileModal(filePath, ev.title);
        break;
      case 'overrideFileType':
        if (this.wb.backend.isDesktop && ev.payload) {
          void this.wb.backend.setFileTypeOverride(filePath, ev.payload).catch(() => undefined);
        }
        this.wb.lastRunMessage.set(`Overrode file type for ${ev.title}`);
        break;
      case 'closeUnmodifiedTabs':
      case 'closeIgnoredTabs':
      case 'revertFileTypeOverride':
      case 'reopenWithEncoding':
      case 'saveWithEncoding':
      case 'toggleReadOnly':
        this.wb.lastRunMessage.set(`Tab action ${ev.action}: ${ev.title}`);
        break;
    }
  }

  async runSafeDeleteCheck(rows: readonly DeadCodeRow[]): Promise<void> {
    if (rows.length === 0) {
      return;
    }
    const root = this.wb.computed.activeProjectRoot();
    const { removedIds, blockedIds } = await this.wb.codeAnalysisService.safeDeleteItems(
      rows,
      async (row) => {
        if (this.wb.backend.isDesktop) {
          try {
            const report = await this.wb.backend.checkSafeDelete(root, row.filePath);
            if (report && !report.canSafelyDelete && report.usages.length > 0) {
              return false;
            }
            if (row.line > 0) {
              const diskText = await this.wb.backend.readTextFile(row.filePath);
              const lines = diskText.split('\n');
              const idx = row.line - 1;
              if (idx >= 0 && idx < lines.length && lines[idx].includes(row.symbolName)) {
                lines.splice(idx, 1);
                const nextText = lines.join('\n');
                await this.wb.backend.writeTextFile(row.filePath, nextText);
                const activeBuf = this.wb.activeEditorBuffer();
                if (activeBuf?.path === row.filePath) {
                  await this.wb.editorRef()?.reloadBufferContent(activeBuf.id, nextText);
                  this.wb.activeBufferText.set(nextText);
                }
              }
            }
          } catch {
            // If safe-delete check cannot inspect a non-file symbol path, defer to dead-code result.
          }
        }
        return true;
      },
    );

    if (blockedIds.length > 0) {
      this.wb.toastService.show(
        `Removed ${removedIds.length} safe dead-code item(s); ${blockedIds.length} blocked by active references`,
        { severity: 'warning' },
      );
    } else {
      this.wb.toastService.show(`Safely removed ${removedIds.length} unused item(s)`, {
        severity: 'success',
      });
    }
  }

  onFileContextMenu(event: MouseEvent, file: EditorFileTab): void {
    event.preventDefault();
    this.wb.contextMenu.openAt(
      event.clientX,
      event.clientY,
      [
        { id: 'open', label: 'Open in Editor', action: () => this.wb.tabs.selectFile(file.id) },
        {
          id: 'split',
          label: 'Split Right',
          shortcut: 'Cmd+\\',
          action: () => {
            this.wb.layoutService.splitPane(this.wb.layoutService.activePaneId(), 'horizontal');
            void this.wb.editorRef()?.openSplit('horizontal');
            this.wb.toastService.show(`Split editor pane for ${file.name}`, { severity: 'info' });
          },
        },
        {
          id: 'copy-path',
          label: 'Copy Path',
          shortcut: 'Shift+Cmd+C',
          separatorBefore: true,
          action: () => {
            if (typeof navigator !== 'undefined' && navigator.clipboard) {
              void navigator.clipboard.writeText(file.path);
            }
            this.wb.toastService.show('Copied path', { detail: file.path, severity: 'success' });
          },
        },
      ],
      `Actions for ${file.name}`,
    );
  }
}
