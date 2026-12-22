import { computed, effect, untracked } from '@angular/core';
import { LspServerKind } from '@dev-commander/ide-workbench/tokens';
import { WorkbenchHost } from './workbench-host.token';
import { isPathInsideProjectRoot } from './workbench-helpers';

export function registerWorkbenchEffects(wb: WorkbenchHost): void {
  wb.destroyRef.onDestroy(() => {
    if (wb.runtime.paletteSearchTimer !== null) {
      clearTimeout(wb.runtime.paletteSearchTimer);
      wb.runtime.paletteSearchTimer = null;
    }
  });

  // Hydrate IDE MCP Server live status + event channel immediately at startup so the status bar
  // pill, approval dialog, elicitation dialog, and `ide_open_file`/`ide_show_diff` tools work
  // even before the user opens the AI Assistant panel.
  void wb.aiAssistantService
    .ensureMcpEventSubscriptions()
    .then(() => wb.aiAssistantService.refreshIdeMcpState());

  let lastHandledMcpOpenSeq = 0;
  effect(() => {
    const ev = wb.aiAssistantService.ideMcpOpenFileEvent();
    if (!ev || ev.seq <= lastHandledMcpOpenSeq) {
      return;
    }
    lastHandledMcpOpenSeq = ev.seq;
    void wb.runtime.sessionRestore
      .then(() => wb.runtime.editorMounted)
      .then(() => wb.openFileInEditor(ev.path, ev.line ?? 1, ev.column ?? 1));
  });

  let lastHandledMcpDiffSeq = 0;
  effect(() => {
    const ev = wb.aiAssistantService.ideMcpShowDiffEvent();
    if (!ev || ev.seq <= lastHandledMcpDiffSeq) {
      return;
    }
    lastHandledMcpDiffSeq = ev.seq;
    wb.git.openCustomDiff({
      leftLabel: ev.leftLabel,
      rightLabel: ev.rightLabel,
      leftContent: ev.leftContent,
      rightContent: ev.rightContent,
      leftPath: ev.filePath ?? undefined,
    });
  });

  effect(() => {
    const root = wb.activeProjectRoot();
    untracked(() => void wb.trustPrompt.evaluate(root));
  });

  let onboardingAutoChecked = false;
  effect(() => {
    if (
      onboardingAutoChecked ||
      !wb.backend.isDesktop ||
      !wb.runtime.startupHydrationDone() ||
      !wb.computed.showWelcomeScreen()
    ) {
      return;
    }
    onboardingAutoChecked = true;
    // Auto-open the first-run setup wizard only on a genuine Welcome Screen (no workspace open),
    // never hijacking an explicitly opened CLI/project workspace with a modal top-layer dialog.
    // Never on top of a Clone Repository dialog that is already open (one modal at a time).
    if (
      !wb.activeProjectRoot() &&
      !wb.themeService.preferences().onboardingCompleted &&
      wb.cloneService.request() === null
    ) {
      untracked(() => wb.onboardingOpen.set(true));
    }
  });

  effect(() => {
    const editor = wb.editorRef();
    if (editor) {
      wb.runtime.resolveEditorMounted(editor);
    }
  });

  effect(() => {
    const activePath = wb.computed.activeFileDisplayPath();
    if (activePath && !wb.computed.showWelcomeScreen()) {
      void wb.lspService.refreshRegistry(activePath);
      void wb.lspService.checkLanguagePackSuggestion(activePath);
    } else {
      wb.lspService.dismissLanguagePackSuggestion();
    }
  });

  // Live-sync Code Completion inline FIM & Next-Edit settings into AiAssistantService (zero dead options).
  effect(() => {
    const _root = wb.computed.activeProjectRoot();
    void _root;
    const cc = wb.settingsStore.committed().codeCompletion;
    const lt = wb.settingsStore.committed().languagesAndTools;
    const _providers = wb.aiAssistantService.providers();
    void _providers;
    const mappedMode =
      cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
        ? 'disabled'
        : cc.inlineCompletionMode === 'cloud'
          ? cc.cloudCompletionConsent
            ? 'cloudFim'
            : 'disabled'
          : 'localFim';
    wb.aiAssistantService.setInlineCompletionMode(mappedMode);
    if (cc.localFimBaseUrl) {
      wb.aiAssistantService.setLocalFimBaseUrl(cc.localFimBaseUrl);
    }
    if (cc.localFimModel) {
      wb.aiAssistantService.setLocalFimModel(cc.localFimModel);
    }
    const mappedNextEditMode =
      cc.nextEditMode === 'local'
        ? 'localEditModel'
        : cc.nextEditMode === 'cloud'
          ? 'cloudFastModel'
          : 'disabled';
    wb.aiAssistantService.setNextEditConfig(
      mappedNextEditMode,
      cc.nextEditModel,
      cc.nextEditBaseUrl || cc.localFimBaseUrl,
    );
    const statusQueryMode =
      cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
        ? 'disabled'
        : cc.inlineCompletionMode === 'cloud'
          ? 'cloudFim'
          : 'localFim';
    untracked(() => {
      void wb.aiAssistantService.refreshInlineCompletionStatus(
        statusQueryMode,
        cc.cloudCompletionConsent,
        cc.localFimBaseUrl,
        cc.localFimModel || null,
      );
    });
  });

  // Record open editor tabs and the expanded project tree for the next start.
  effect(() => {
    const editor = wb.editorRef();
    if (!editor || !wb.runtime.sessionRestoreDone() || wb.runtime.switchingProjectSession()) {
      return;
    }
    const buffers = editor.buffers();
    const activeId = editor.activeBufferId();
    const openProjects = wb.explorerService.openProjects();
    const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
    const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
    untracked(() => {
      wb.layoutService.updateSession({ openFiles, activeFile });
      for (const proj of openProjects) {
        const projFiles = openFiles.filter((p) => isPathInsideProjectRoot(proj.rootPath, p));
        const projActive =
          activeFile && projFiles.includes(activeFile)
            ? activeFile
            : (projFiles[projFiles.length - 1] ?? null);
        wb.layoutService.updateProjectSession(proj.rootPath, {
          openFiles: projFiles,
          activeFile: projActive,
        });
      }
    });
  });
  effect(() => {
    const openProjects = wb.explorerService.openProjects();
    if (
      !wb.runtime.sessionRestoreDone() ||
      wb.runtime.switchingProjectSession() ||
      wb.explorerService.expandedRestorePending() ||
      openProjects.length === 0
    ) {
      return;
    }
    const expandedPaths = [...wb.explorerService.expandedPaths()];
    untracked(() => {
      wb.layoutService.updateSession({ expandedPaths });
      for (const proj of openProjects) {
        const projExpanded = expandedPaths.filter((p) => isPathInsideProjectRoot(proj.rootPath, p));
        wb.layoutService.updateProjectSession(proj.rootPath, {
          expandedPaths: projExpanded,
        });
      }
    });
  });

  // "Scroll to source": keep the Project tree selection on the active editor tab.
  // Covers every way the active tab changes (click, keyboard, closing a tab,
  // session restore) and catches up when the Project panel is shown again.
  const activeEditorFilePath = computed(() => wb.activeEditorBuffer()?.path ?? null);
  effect(() => {
    const filePath = activeEditorFilePath();
    const enabled = wb.settingsStore.committed().directories.selectOpenedFile;
    const dock = wb.layoutService.leftDock();
    const projectPanelShown =
      dock.open && (dock.primaryToolId === 'project' || dock.secondaryToolId === 'project');
    const hasProjects = wb.explorerService.openProjects().length > 0;
    if (!filePath || !enabled || !projectPanelShown || !hasProjects) {
      return;
    }
    untracked(() => void wb.explorerService.selectOpenedFile(filePath));
  });

  effect(() => {
    const shell = wb.shellRef();
    const pending = wb.runtime.pendingShellAction();
    if (shell && pending) {
      wb.runtime.pendingShellAction.set(null);
      pending(shell);
    }
  });

  effect(() => {
    const git = wb.gitBrowserRef();
    const pending = wb.runtime.pendingGitBrowserAction();
    if (git && pending) {
      wb.runtime.pendingGitBrowserAction.set(null);
      pending(git);
    }
  });

  // Trigger a Git status refresh whenever Project Explorer finishes a disk mutation
  // (delete, rename, move, create, paste) so `Git > Changes` updates immediately.
  effect(() => {
    const statusMsg = wb.explorerService.statusMessage();
    if (statusMsg && /^(Deleted |Moved |Renamed |Created |Pasted )/i.test(statusMsg)) {
      untracked(() => wb.git.scheduleGitStatusRefresh(100));
    }
  });

  effect(() => {
    const activeProj = wb.activeProject();
    const root = wb.computed.activeProjectRoot();
    untracked(() => {
      if (!root || (wb.runtime.hasHadWorkspaceRoot && !activeProj)) {
        if (wb.runtime.hasHadWorkspaceRoot || wb.backend.isDesktop) {
          wb.project.resetWorkspaceState();
        } else {
          wb.paletteWorkspaceFiles.set([]);
        }
        return;
      }
      wb.runtime.hasHadWorkspaceRoot = true;
      wb.securityService.setCurrentWorkspace(root);
      wb.lspService.setWorkspaceRoot(root);
      wb.searchService.setWorkspaceRoot(root);
      wb.aiAgentService.setWorkspaceRoot(root);
      wb.testRunnerService.setWorkspaceRoot(root);
      wb.paletteWorkspaceFiles.set([]);
      void wb.lspService.initialize();
      void wb.debugService.initialize(root);
      void wb.aiAssistantService.initialize(root);
      void wb.backend.watchWorkspaceFiles(root);
      void wb.project.refreshProjectContext(root);
      if (wb.backend.isDesktop && wb.runtime.syncedTrustWorkspace !== root) {
        wb.runtime.syncedTrustWorkspace = root;
        wb.runtime.syncingTrustFromBackend = true;
        wb.runtime.lastBackendTrustState = null;
        const syncGen = ++wb.runtime.trustSyncGeneration;
        void wb.codeAnalysisService.hydrateWorkspace(root);
        void wb.architectureService.hydrateWorkspace(root);
        void wb.productivityService.hydrateWorkspace(root);
        void wb.servicesStore.hydrateWorkspace(root);
        void wb.webStudioService.hydrateWorkspace(root);
        void wb.profilerService.hydrateDesktop();
        wb.marketplaceService.setWorkspaceRoot(root);
        void wb.marketplaceService.refreshLiveCatalog();
        void wb.remoteService.hydrateWorkspace(root);
        void wb.backend
          .checkWorkspaceTrusted(root)
          .then((backendTrusted) => {
            if (
              syncGen !== wb.runtime.trustSyncGeneration ||
              wb.computed.activeProjectRoot() !== root
            ) {
              return;
            }
            if (backendTrusted === true || backendTrusted === false) {
              wb.runtime.lastBackendTrustState = { root, trusted: backendTrusted };
              wb.securityService.syncTrustFromBackend(root, backendTrusted);
            }
          })
          .catch(() => {
            // Keep existing trust state if backend query fails.
          })
          .finally(() => {
            if (syncGen === wb.runtime.trustSyncGeneration) {
              wb.runtime.syncingTrustFromBackend = false;
            }
          });
      }
    });
  });

  effect(() => {
    const trusted = wb.securityService.workspaceTrusted();
    const root = wb.computed.activeProjectRoot();
    wb.aiAgentService.setWorkspaceTrusted(trusted);
    wb.remoteService.setWorkspaceTrusted(trusted);
    wb.marketplaceService.setWorkspaceTrusted(trusted);
    if (wb.backend.isDesktop && root && !wb.runtime.syncingTrustFromBackend) {
      if (
        wb.runtime.lastBackendTrustState &&
        wb.runtime.lastBackendTrustState.root === root &&
        wb.runtime.lastBackendTrustState.trusted === trusted
      ) {
        return;
      }
      wb.runtime.lastBackendTrustState = { root, trusted };
      void (
        trusted ? wb.backend.trustWorkspaceFolder(root) : wb.backend.revokeWorkspaceTrust(root)
      ).catch(() => {
        // Non-fatal persistence error; backend trust check enforces state on next call.
      });
    }
  });

  effect(() => {
    const dirty = wb.computed.hasDirtyBuffers();
    void wb.backend.setUnsavedChangesState(dirty).catch(() => {
      // Ignore when running outside Tauri desktop runtime.
    });
  });

  effect(() => {
    const modified = wb.lspService.lastAppliedWorkspaceEditFiles();
    if (modified.length > 0) {
      if (wb.backend.isDesktop) {
        void wb.editorRef()?.syncFromBackendState();
      } else {
        void wb.projFiles.syncOpenFilesWithDisk(modified);
      }
    }
  });

  effect(() => {
    const editor = wb.editorRef();
    const paths = (editor?.buffers() ?? [])
      .map((buf) => buf.path?.trim() ?? '')
      .filter((p) => p.length > 0);
    wb.searchService.openFiles.set(paths);
  });

  // Prompt 033: `Stash Changes...` counts unsaved editor buffers of a repository as local
  // changes, because the Stash dialog saves them first.
  effect(() => {
    const dirty = (wb.editorRef()?.buffers() ?? [])
      .filter((buf) => buf.dirty && !!buf.path)
      .map((buf) => buf.path as string);
    const roots = wb.explorerService.openProjects().map((project) => project.rootPath);
    untracked(() => {
      for (const root of roots) {
        const hasDirtyBuffers = dirty.some((path) => isPathInsideProjectRoot(root, path));
        wb.explorerService.setRepoFacts(root, { hasDirtyBuffers });
      }
    });
  });

  effect(() => {
    if (wb.unsavedCloseModalOpen()) {
      queueMicrotask(() => wb.unsavedCancelBtn()?.nativeElement.focus());
    }
  });

  effect(() => {
    const sizePx = wb.editorFontSize();
    if (typeof document !== 'undefined') {
      document.documentElement.style.setProperty('--dc-font-size-code', `${sizePx}px`);
    }
  });

  effect(() => {
    const bufferPath = activeEditorFilePath();
    const root = wb.computed.activeProjectRoot();
    const showBlame = wb.settingsStore.committed().versionControl.showInlineBlame;
    const skipHeavyOverlays = Boolean(wb.activeEditorBuffer()?.largeFileProfile?.disableLspSync);
    if (bufferPath) {
      wb.productivityService.setActiveFilePath(bufferPath);
    }
    if (root && bufferPath && !skipHeavyOverlays) {
      void wb.git.refreshActiveEditorVcsOverlays(bufferPath, showBlame);
    } else {
      wb.activeEditorGitHunks.set([]);
      wb.activeEditorBlameAnnotations.set([]);
    }
  });

  effect(() => {
    const bufferPath = activeEditorFilePath();
    const caretLine = wb.activeEditorFrame()?.caret?.line ?? 1;
    if (bufferPath) {
      wb.collabService.setActiveEditorLocation(bufferPath, caretLine);
    }
  });

  let lastFollowNavSeq = 0;
  effect(() => {
    const nav = wb.collabService.pendingFollowNavigation();
    if (nav && nav.seq !== lastFollowNavSeq && nav.filePath) {
      lastFollowNavSeq = nav.seq;
      wb.onCollabOpenLocation({ filePath: nav.filePath, lineNumber: nav.lineNumber });
    }
  });

  effect(() => {
    const editor = wb.editorRef();
    const openPaths = (editor?.buffers() ?? [])
      .map((b) => b.path)
      .filter((p): p is string => Boolean(p));
    wb.productivityService.syncOpenFilePaths(openPaths);
  });

  effect(() => {
    const bufferPath = wb.activeEditorBuffer()?.path ?? '';
    const text = wb.activeBufferText();
    if (!bufferPath || (wb.backend.isDesktop && !text)) {
      return;
    }
    const normRoot = wb.computed.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const normPath = bufferPath.replace(/\\/g, '/');
    const relPath =
      normRoot && normPath.startsWith(`${normRoot}/`)
        ? normPath.slice(normRoot.length + 1)
        : normPath;
    wb.productivityService.syncActiveFileTodos(normPath, relPath, text);
  });

  const unregisterMacroListener = wb.actionCatalog.addExecutionListener((actionId, label) => {
    if (wb.productivityService.recordingMacro() && !actionId.startsWith('macro.')) {
      wb.productivityService.recordMacroStep(actionId, label);
    }
  });
  wb.destroyRef.onDestroy(() => {
    unregisterMacroListener();
    wb.productivityService.setSsrFileWriter(null);
    wb.productivityService.setHttpScratchRunner(null);
    wb.servicesStore.setTaskExecutionDelegate(null);
    wb.servicesStore.setPortStopDelegate(null);
    wb.securityService.setVulnerabilityFixRunner(null);
    wb.remoteService.setWorkspaceFileDelegate(null);
  });

  wb.productivityService.setSsrFileWriter(async (payload) => {
    const filePath = payload.filePath;
    if (!filePath) {
      return false;
    }
    if (wb.backend.isDesktop) {
      try {
        const diskText = await wb.backend.readTextFile(filePath);
        const lines = diskText.split('\n');
        const idx = payload.line - 1;
        if (idx < 0 || idx >= lines.length || !lines[idx].includes(payload.matchedText)) {
          return false;
        }
        lines[idx] = lines[idx].replace(payload.matchedText, payload.replacementText);
        const nextText = lines.join('\n');
        await wb.backend.writeTextFile(filePath, nextText);
        const activeBuf = wb.activeEditorBuffer();
        if (activeBuf?.path === filePath) {
          await wb.editorRef()?.reloadBufferContent(activeBuf.id, nextText);
          wb.activeBufferText.set(nextText);
        }
        return true;
      } catch (err) {
        wb.toastService.show('Failed to apply SSR replacement to disk', {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
        return false;
      }
    }
    return true;
  });

  wb.productivityService.setHttpScratchRunner(async (content) => {
    const doc = await wb.httpClientService.parseHttpText(content);
    const firstBlock = doc.requests[0];
    if (!firstBlock) {
      return {
        status: 'error',
        output: 'No valid HTTP request block found in scratch file.',
      };
    }
    wb.httpClientService.loadRequestBlock(firstBlock);
    const response = await wb.httpClientService.sendRequest();
    if (!response) {
      return {
        status: 'error',
        output: wb.httpClientService.errorMessage() ?? 'HTTP request execution failed.',
      };
    }
    const ok = response.status >= 200 && response.status < 400;
    return {
      status: ok ? 'ok' : 'error',
      output: `${firstBlock.method} ${firstBlock.url} -> ${response.status} ${response.statusText} (${response.timing.totalMs} ms, ${response.bodySizeBytes} B)`,
    };
  });

  wb.servicesStore.setTaskExecutionDelegate((action, task) => {
    const cmdLine = [task.command, ...task.args].join(' ').trim();
    const cwd = task.cwd?.trim() || wb.computed.activeProjectRoot();
    if (action === 'start' || action === 'restart') {
      if (cmdLine) {
        wb.run.executeCommandInTerminal(cmdLine, cwd);
      }
    }
  });

  wb.servicesStore.setPortStopDelegate((portItem) => {
    if (portItem.pid !== null && portItem.pid > 0) {
      const isWin =
        typeof navigator !== 'undefined' && navigator.platform.toLowerCase().includes('win');
      const cmd = isWin ? `Stop-Process -Id ${portItem.pid} -Force` : `kill -TERM ${portItem.pid}`;
      wb.run.executeCommandInTerminal(cmd, wb.computed.activeProjectRoot());
    }
  });

  wb.securityService.setVulnerabilityFixRunner((vuln) => {
    if (!vuln.fixVersion) {
      return;
    }
    const pm = wb.packagesService.packageManager();
    const cmd =
      vuln.ecosystem === 'cargo'
        ? `cargo update -p ${vuln.packageName}`
        : pm === 'pnpm'
          ? `pnpm up ${vuln.packageName}@${vuln.fixVersion}`
          : `npm install ${vuln.packageName}@${vuln.fixVersion}`;
    wb.run.executeCommandInTerminal(cmd, wb.computed.activeProjectRoot());
  });

  wb.remoteService.setWorkspaceFileDelegate({
    readFile: async (path: string) => {
      if (!wb.backend.isDesktop) {
        return null;
      }
      try {
        return await wb.backend.readTextFile(path);
      } catch {
        return null;
      }
    },
    writeFile: async (path: string, content: string) => {
      if (wb.backend.isDesktop) {
        await wb.backend.writeTextFile(path, content);
      }
    },
  });

  let lastSyncedAiProvider: 'claude-code' | 'gemini-cli' | 'codex' | null = null;
  let lastSyncedFmtPriority: 'primaryFirst' | 'linterFirst' | null = null;
  effect(() => {
    const lt = wb.settingsStore.committed().languagesAndTools;
    wb.lspService.setTsServerMode(lt.tsServerMode);
    const fmtPriority = lt.lspFormattingPriority ?? 'primaryFirst';
    if (fmtPriority !== lastSyncedFmtPriority) {
      lastSyncedFmtPriority = fmtPriority;
      const tsOrder: readonly LspServerKind[] =
        fmtPriority === 'linterFirst' ? ['eslint', 'typeScript'] : ['typeScript', 'eslint'];
      const pyOrder: readonly LspServerKind[] =
        fmtPriority === 'linterFirst' ? ['pythonRuff', 'python'] : ['python', 'pythonRuff'];
      void wb.lspService.setFormattingPriority('typescript', tsOrder);
      void wb.lspService.setFormattingPriority('typescriptreact', tsOrder);
      void wb.lspService.setFormattingPriority('javascript', tsOrder);
      void wb.lspService.setFormattingPriority('javascriptreact', tsOrder);
      void wb.lspService.setFormattingPriority('python', pyOrder);
    }
    if (lt.aiDefaultProvider !== lastSyncedAiProvider) {
      lastSyncedAiProvider = lt.aiDefaultProvider;
      wb.aiAssistantService.applyDefaultProviderSetting(lt.aiDefaultProvider);
    }
  });

  effect(() => {
    const eg = wb.settingsStore.committed().editorGeneral;
    const key = `${eg.tabSize}:${eg.insertSpaces}`;
    if (wb.runtime.lastSyncedTabConfig === null) {
      wb.runtime.lastSyncedTabConfig = key;
      return;
    }
    if (key === wb.runtime.lastSyncedTabConfig) {
      return;
    }
    wb.runtime.lastSyncedTabConfig = key;
    untracked(() => {
      void wb.editorRef()?.setActiveTabSize(eg.tabSize, !eg.insertSpaces);
    });
  });

  // Multi-root LSP workspace folder synchronization.
  let lastSyncedWorkspaceFoldersKey = '';
  effect(() => {
    const folders = wb.explorerService.openProjects().map((p) => p.rootPath);
    const key = folders.join('\n');
    if (key === lastSyncedWorkspaceFoldersKey) {
      return;
    }
    lastSyncedWorkspaceFoldersKey = key;
    untracked(() => {
      if (folders.length > 0 && wb.lspService.isDesktopLive()) {
        void wb.lspService.updateWorkspaceFolders(folders);
      }
    });
  });

  // Productive WASM Component Extension Host synchronization (Prompt 027).
  wb.extensionHostService.setActiveDocumentProvider(() =>
    import('./workbench-extension-host.lazy').then((m) => m.resolveWorkbenchActiveExtDoc(wb)),
  );
  wb.extensionHostService.setProposedEditsApplier((label, edits) =>
    import('./workbench-extension-host.lazy').then((m) =>
      m.applyProposedExtensionEdits(wb, label, edits),
    ),
  );
  let lastExtHostTrustKey = '';
  effect(() => {
    const wsRoot = wb.computed.activeProjectRoot() || null;
    const restricted = wb.securityService.restrictedMode();
    const key = `${wsRoot ?? ''}|${restricted}`;
    if (key !== lastExtHostTrustKey) {
      lastExtHostTrustKey = key;
      untracked(
        () =>
          void wb.extensionHostService
            .syncWorkspaceContext(wsRoot, !restricted)
            .catch(() => undefined),
      );
    }
  });
  let lastAnalyzedExtFileKey = '';
  let prevActiveDirty = false;
  let extSaveEpoch = 0;
  effect(() => {
    const filePath = wb.computed.activeFileDisplayPath();
    const hasWasm = wb.extensionHostService.hasWasmExtensions();
    const loadedCount = wb.extensionHostService.loadedExtensions().length;
    const isDirty = Boolean(wb.activeEditorBuffer()?.dirty);
    if (prevActiveDirty && !isDirty) {
      extSaveEpoch += 1;
    }
    prevActiveDirty = isDirty;
    if (!filePath || !hasWasm || wb.securityService.restrictedMode()) return;
    const key = `${filePath}|${loadedCount}|${extSaveEpoch}`;
    if (key !== lastAnalyzedExtFileKey) {
      lastAnalyzedExtFileKey = key;
      untracked(
        () =>
          void import('./workbench-extension-host.lazy')
            .then((m) => m.syncAndAnalyzeActiveExtDoc(wb))
            .catch(() => undefined),
      );
    }
  });

  // Global WebView error & unhandledrejection capture -> scrubbed local crash report + Error Log.
  if (typeof window !== 'undefined') {
    let destroyed = false;
    const loadReleaseService = async () => {
      const mod = await import('@dev-commander/ide-workbench/release-service');
      return destroyed ? null : wb.envInjector.get(mod.ReleaseTrustService);
    };

    const onWindowError = (event: ErrorEvent): void => {
      const msg = event.message || String(event.error ?? 'Unhandled WebView error');
      const stack =
        event.error instanceof Error && event.error.stack
          ? event.error.stack
          : `${event.filename || 'webview'}:${event.lineno || 0}:${event.colno || 0}`;
      void loadReleaseService()
        .then((svc) =>
          svc?.recordWebViewError({
            source: 'webViewError',
            message: msg,
            stack,
            context: 'window.onerror',
          }),
        )
        .catch(() => undefined);
    };

    const onUnhandledRejection = (event: PromiseRejectionEvent): void => {
      const reason = event.reason;
      const msg =
        reason instanceof Error ? reason.message : String(reason ?? 'Unhandled rejection');
      const stack = reason instanceof Error && reason.stack ? reason.stack : '';
      void loadReleaseService()
        .then((svc) =>
          svc?.recordWebViewError({
            source: 'unhandledRejection',
            message: msg,
            stack,
            context: 'window.unhandledrejection',
          }),
        )
        .catch(() => undefined);
    };

    window.addEventListener('error', onWindowError);
    window.addEventListener('unhandledrejection', onUnhandledRejection);

    if (wb.backend.isDesktop) {
      void wb.tools.initializeRemoteSession();
    }

    // Non-blocking background update check on desktop startup (respects policy & autoUpdateEnabled).
    const updateTimer = wb.backend.isDesktop
      ? setTimeout(() => {
          void loadReleaseService()
            .then(async (svc) => {
              if (!svc) return;
              await svc.refreshStatus();
              const outcome = await svc.checkForUpdates(false);
              if (outcome.status === 'available' && outcome.availableVersion) {
                wb.servicesStore.pushNotification({
                  title: `Update Available: Dev Commander v${outcome.availableVersion}`,
                  message: `Signed ${outcome.channel} update v${outcome.availableVersion} is ready to review.`,
                  severity: 'info',
                  source: 'Updater',
                  actionLabel: 'View Release Notes',
                  actionCommandId: 'release.openUpdateDialog',
                });
              }
            })
            .catch(() => undefined);
        }, 1500)
      : null;

    wb.destroyRef.onDestroy(() => {
      destroyed = true;
      window.removeEventListener('error', onWindowError);
      window.removeEventListener('unhandledrejection', onUnhandledRejection);
      if (updateTimer !== null) {
        clearTimeout(updateTimer);
      }
    });
  }
}
