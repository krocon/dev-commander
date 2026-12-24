import { FsChangeEvent, rankDefaultRootFiles } from '@dev-commander/ide-workbench/tokens';
import { ActionCatalogService, ContextMenuItem } from '@dev-commander/ui-kit';
import {
  listenDesktopEvent,
  listenDesktopEventForThisWindow,
  listenDragDropEvent,
} from '../../core/backend/ipc';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import { isPathInsideProjectRoot, sameProjectRoot } from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchProjectService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- File ---
    catalog.registerHandler('file.new', () => {
      void this.wb.editorRef()?.createUntitledBuffer();
    });
    catalog.registerHandler('file.open', () => void this.openProjectFolder(false));
    catalog.registerHandler('file.attachProject', () => void this.openProjectFolder(true));
    catalog.registerHandler('file.recentProjects', () => this.wb.nav.openQuickNav('recent'));
    catalog.registerHandler('file.pruneMissingRecentProjects', () => {
      void this.wb.recentProjects.pruneMissingRecentProjects();
    });
    catalog.registerHandler('file.clearRecentProjects', () => {
      void this.wb.recentProjects.clearRecentProjects();
    });
    catalog.registerHandler('file.saveAll', () => {
      void this.saveAllBuffers();
    });
    catalog.registerHandler('file.saveAs', () => {
      this.wb.actions.openSaveAsModal();
    });
    catalog.registerHandler('file.reloadAllFromDisk', () => {
      void this.wb.explorerService.reloadAll();
      void this.wb.projFiles.syncOpenFilesWithDisk();
      this.wb.git.scheduleGitStatusRefresh(0);
      this.wb.toastService.show('Reloaded workspace from disk', { severity: 'info' });
    });
    catalog.registerHandler('file.closeProject', () => {
      const proj = this.wb.activeProject();
      if (proj) {
        void this.closeActiveProject(proj.id, proj.name);
      } else {
        this.wb.toastService.show('No open project to close', { severity: 'info' });
      }
    });
    catalog.registerHandler('file.closeOtherProjects', () => {
      const proj = this.wb.activeProject();
      if (!proj) {
        this.wb.toastService.show('No open project', { severity: 'info' });
        return;
      }
      if (this.wb.explorerService.openProjects().length <= 1) {
        this.wb.toastService.show('No other open projects to close', { severity: 'info' });
        return;
      }
      void this.closeOtherProjects(proj.id, proj.name);
    });
    catalog.registerHandler('file.closeAllProjects', () => {
      void this.closeAllProjects();
    });
    catalog.registerHandler('file.renameProject', () => {
      const proj = this.wb.activeProject();
      if (proj) {
        this.wb.projFiles.openRenameFileModal(proj.rootPath, proj.name);
      } else {
        this.wb.projFiles.openRenameFileModal(
          this.wb.computed.activeFileDisplayPath(),
          this.wb.computed.activeFileDisplayName(),
        );
      }
    });
    catalog.registerHandler('file.properties', () => {
      this.wb.editorRef()?.toggleEncodingPicker();
    });
    catalog.registerHandler('file.localHistory', () => {
      this.wb.actions.openLocalHistoryDialog({
        mode: 'file',
        path: this.wb.computed.activeFileDisplayPath(),
      });
    });
    catalog.registerHandler('file.localHistorySelection', () => {
      this.wb.actions.openLocalHistoryDialog({
        mode: 'selection',
        path: this.wb.computed.activeFileDisplayPath(),
      });
    });
    catalog.registerHandler('file.localHistoryProject', () => {
      this.wb.actions.openLocalHistoryDialog({
        mode: 'project',
        path: this.wb.computed.activeProjectRoot(),
      });
    });
    catalog.registerHandler('file.recentChanges', () => {
      this.wb.actions.openLocalHistoryDialog({
        mode: 'recentChanges',
        path: this.wb.computed.activeProjectRoot(),
      });
    });
    catalog.registerHandler('file.localHistoryPutLabel', () => {
      this.wb.actions.openHistoryLabelModal(this.wb.computed.activeFileDisplayPath());
    });
    catalog.registerHandler('file.repairIde', () => {
      this.wb.tools.openSecuritySection('processes-logs');
    });
    catalog.registerHandler('file.openWorkspaceFile', () => {
      this.wb.tools.openSecuritySection('env-workspaces');
    });
    catalog.registerHandler('file.createGist', () => {
      this.wb.git.openCreateGistModal(
        this.wb.computed.activeFileDisplayName(),
        this.wb.activeBufferText(),
      );
    });
    catalog.registerHandler('file.manageSettings', () => this.wb.nav.openSettings());
    catalog.registerHandler('file.powerSaveMode', () => {
      const next = !this.wb.powerSaveMode();
      this.wb.powerSaveMode.set(next);
      if (next && this.wb.testRunnerService.liveTestingEnabled()) {
        this.wb.testRunnerService.toggleLiveTesting();
      }
      this.wb.toastService.show(
        next
          ? 'Power Save Mode enabled (background live checks paused)'
          : 'Power Save Mode disabled',
        { severity: 'info' },
      );
    });
    catalog.registerHandler('file.settings', () => this.wb.nav.openSettings());
  }

  registerCleanup(cleanup: () => void): boolean {
    if (this.wb.destroyRef.destroyed) {
      cleanup();
      return false;
    }
    this.wb.destroyRef.onDestroy(cleanup);
    return true;
  }

  /**
   * A debounced batch of the workspace watcher: files changed outside the IDE. Updates the
   * project tree, the open editors and the Git status.
   */
  handleWorkspaceFsEvents(events: readonly FsChangeEvent[]): void {
    if (events.length === 0) {
      return;
    }
    void this.wb.explorerService.applyFsChanges(events);
    void this.wb.projFiles.syncOpenFilesWithDisk(events.map((ev) => ev.path));
    this.wb.git.scheduleGitStatusRefresh(250);
  }

  async init(): Promise<void> {
    this.wb.registerAllDomainActions();
    this.registerCleanup(() => {
      if (this.wb.runtime.gitStatusRefreshTimer !== null) {
        clearTimeout(this.wb.runtime.gitStatusRefreshTimer);
        this.wb.runtime.gitStatusRefreshTimer = null;
      }
    });
    // Window-targeted: `Compare with Clipboard` is sent with `emit_to` to the focused window only
    // (menu.rs); a listener targeting `Any` would receive it in every window. Broadcast menu
    // actions still reach every window.
    const unlistenMenu = await listenDesktopEventForThisWindow<string>(
      'dc://menu-action',
      (actionId) => {
        void this.wb.actionCatalog.execute(actionId);
      },
    );
    if (!this.registerCleanup(() => unlistenMenu())) {
      return;
    }
    // Window-targeted as well: each window answers for its own files only (quit.rs).
    const unlistenCloseReq = await listenDesktopEventForThisWindow<unknown>(
      'dc://close-requested',
      () => {
        void this.wb.backend.closeRequestHeard();
        if (this.wb.computed.hasDirtyBuffers()) {
          this.wb.runtime.pendingUnsavedAction.set({ kind: 'closeWindow' });
          this.wb.unsavedCloseModalOpen.set(true);
        } else {
          void this.wb.backend.confirmCloseWindow();
        }
      },
    );
    if (!this.registerCleanup(() => unlistenCloseReq())) {
      return;
    }
    const unlistenFsWatch = await listenDesktopEvent<readonly FsChangeEvent[]>(
      'dc://file-changed',
      (events) => this.handleWorkspaceFsEvents(events),
    );
    if (!this.registerCleanup(() => unlistenFsWatch())) {
      return;
    }
    const unlistenDragDrop = await listenDragDropEvent((payload) => {
      if (payload.type === 'enter') {
        this.wb.osFileDropActive.set(true);
      } else if (payload.type === 'leave') {
        this.wb.osFileDropActive.set(false);
      } else if (payload.type === 'drop') {
        this.wb.osFileDropActive.set(false);
        void this.wb.projFiles.handleDroppedPaths(payload.paths);
      }
    });
    if (!this.registerCleanup(() => unlistenDragDrop())) {
      return;
    }
    if (typeof window !== 'undefined') {
      const onBeforeUnload = (event: BeforeUnloadEvent): void => {
        if (this.wb.computed.hasDirtyBuffers()) {
          event.preventDefault();
          event.returnValue = '';
        }
      };
      window.addEventListener('beforeunload', onBeforeUnload);
      if (
        !this.registerCleanup(() => {
          window.removeEventListener('beforeunload', onBeforeUnload);
        })
      ) {
        return;
      }
    }
    if (this.wb.externalFileSource?.subscribe) {
      const unsubscribeExternal = this.wb.externalFileSource.subscribe((paths) => {
        void this.wb.projFiles.syncOpenFilesWithDisk(paths);
      });
      this.registerCleanup(() => {
        unsubscribeExternal();
      });
    }
    const [info, profiles, persistedOverrides] = await Promise.all([
      this.wb.backend.getAppInfo(),
      this.wb.backend.detectShellProfiles(),
      this.wb.backend.loadFileTypeOverrides().catch(() => null),
    ]);
    this.wb.appInfo.set(info);
    this.wb.shellProfiles.set(profiles);
    if (persistedOverrides?.overrides) {
      this.wb.editorRef()?.applyPersistedFileTypeOverrides(persistedOverrides.overrides);
    }
    // Runs in the background: it has to wait for the editor to be rendered.
    this.wb.runtime.sessionRestore = this.restoreSession();
    if (typeof window !== 'undefined' && window.location?.search) {
      const params = new URLSearchParams(window.location.search);
      const openFileParam = params.get('openFile')?.trim();
      if (openFileParam) {
        void this.wb.runtime.sessionRestore.then(() =>
          this.wb.openFileInEditor(openFileParam, 1, 1),
        );
      }
    }
    await this.hydrateIdeCliLaunch();
    await this.wb.runtime.sessionRestore;
    this.wb.runtime.startupHydrationDone.set(true);
  }

  async restoreSession(): Promise<void> {
    if (!this.wb.backend.isDesktop) {
      return;
    }
    try {
      await this.wb.layoutService.whenHydrated;
      // The project explorer only loads the workspace while its panel is shown;
      // load it here so a start with that panel hidden still has its project.
      if (this.wb.explorerService.openProjects().length === 0) {
        await this.wb.explorerService.initialize();
      }
      const editor = await this.wb.runtime.editorMounted;
      await editor.ready;
      const openProjects = this.wb.explorerService.openProjects();
      const session = this.collectSessionForProjects(openProjects);
      void this.wb.explorerService.restoreExpandedDirectories(session.expandedPaths);
      const restored: string[] = [];
      for (const path of session.openFiles) {
        try {
          await editor.openFileAt(path);
          restored.push(path);
        } catch {
          // Deleted or moved since the last session.
        }
      }
      const active =
        session.activeFile && restored.includes(session.activeFile)
          ? session.activeFile
          : restored[restored.length - 1];
      if (active) {
        await this.wb.openFileInEditor(active, 1, 1);
      } else if (openProjects.length > 0 && editor.buffers().length === 0) {
        const primary = this.wb.explorerService.activeProject() ?? openProjects[0];
        if (primary) {
          await this.openDefaultProjectRootFile(primary);
        }
      }
    } catch {
      // A failed restore must never block the workbench from starting.
    } finally {
      this.wb.runtime.sessionRestoreDone.set(true);
    }
  }

  async openDefaultProjectRootFile(project: {
    readonly id: string;
    readonly rootPath: string;
  }): Promise<string | null> {
    const editor = this.wb.editorRef();
    if (!editor) {
      return null;
    }
    await editor.ready;
    if (editor.buffers().length > 0) {
      return null;
    }
    let entries = this.wb.explorerService.getDirectoryChildren(project.rootPath);
    if (entries.length === 0) {
      await this.wb.explorerService.reloadDirectory(project.id, project.rootPath);
      entries = this.wb.explorerService.getDirectoryChildren(project.rootPath);
    }
    const candidates = rankDefaultRootFiles(entries).slice(0, 5);
    for (const candidate of candidates) {
      // The default file only fills an empty editor. A file opened while this start-up step was
      // still waiting (for the directory listing or for the default file itself) keeps its tab.
      if (editor.buffers().length > 0) {
        return null;
      }
      try {
        const opened = await editor.openFallbackFile(candidate.path);
        if (!opened || editor.activeBufferId() !== opened.id) {
          return null;
        }
        await this.wb.openFileInEditor(candidate.path, 1, 1);
        return candidate.path;
      } catch {
        // Unreadable or binary file: silently try the next root candidate.
      }
    }
    return null;
  }

  collectSessionForProjects(projects: readonly { readonly rootPath: string }[]): {
    readonly openFiles: readonly string[];
    readonly activeFile: string | null;
    readonly expandedPaths: readonly string[];
  } {
    if (projects.length === 0) {
      return { openFiles: [], activeFile: null, expandedPaths: [] };
    }
    const legacy = this.wb.layoutService.session();
    const openFiles: string[] = [];
    const seenFiles = new Set<string>();
    const expandedPaths: string[] = [];
    const seenDirs = new Set<string>();
    const activeCandidates: string[] = [];

    for (const proj of projects) {
      const saved = this.wb.layoutService.projectSession(proj.rootPath);
      const projFiles = (saved ? saved.openFiles : legacy.openFiles).filter((p) =>
        isPathInsideProjectRoot(proj.rootPath, p),
      );
      for (const file of projFiles) {
        if (!seenFiles.has(file)) {
          seenFiles.add(file);
          openFiles.push(file);
        }
      }
      const projActive = saved ? saved.activeFile : legacy.activeFile;
      if (projActive && isPathInsideProjectRoot(proj.rootPath, projActive)) {
        activeCandidates.push(projActive);
      }
      const projDirs = (saved ? saved.expandedPaths : legacy.expandedPaths).filter((d) =>
        isPathInsideProjectRoot(proj.rootPath, d),
      );
      for (const dir of projDirs) {
        if (!seenDirs.has(dir)) {
          seenDirs.add(dir);
          expandedPaths.push(dir);
        }
      }
    }

    const activeRoot = this.wb.activeProject()?.rootPath;
    const activeProjSaved = activeRoot ? this.wb.layoutService.projectSession(activeRoot) : null;
    const activeFile =
      activeProjSaved?.activeFile && seenFiles.has(activeProjSaved.activeFile)
        ? activeProjSaved.activeFile
        : legacy.activeFile && seenFiles.has(legacy.activeFile)
          ? legacy.activeFile
          : (activeCandidates.find((c) => seenFiles.has(c)) ?? null);

    return { openFiles, activeFile, expandedPaths };
  }

  persistProjectSessionsFor(projects: readonly { readonly rootPath: string }[]): void {
    if (projects.length === 0) {
      return;
    }
    const editor = this.wb.editorRef();
    const buffers = editor?.buffers() ?? [];
    const activeId = editor?.activeBufferId() ?? null;
    const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
    const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
    const expandedPaths = [...this.wb.explorerService.expandedPaths()];

    for (const proj of projects) {
      const projFiles = openFiles.filter((p) => isPathInsideProjectRoot(proj.rootPath, p));
      const projActive =
        activeFile && projFiles.includes(activeFile)
          ? activeFile
          : (projFiles[projFiles.length - 1] ?? null);
      const projExpanded = expandedPaths.filter((d) => isPathInsideProjectRoot(proj.rootPath, d));
      this.wb.layoutService.updateProjectSession(proj.rootPath, {
        openFiles: projFiles,
        activeFile: projActive,
        expandedPaths: projExpanded,
      });
    }
  }

  async closeBuffersBelongingToRoots(
    closedRoots: readonly string[],
    remainingProjects: readonly { readonly rootPath: string }[],
  ): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor || closedRoots.length === 0) {
      return;
    }
    const targets = editor.buffers().filter((buf) => {
      if (!buf.path) {
        return false;
      }
      const inClosed = closedRoots.some((root) => isPathInsideProjectRoot(root, buf.path));
      if (!inClosed) {
        return false;
      }
      return !remainingProjects.some((proj) => isPathInsideProjectRoot(proj.rootPath, buf.path));
    });
    for (const target of targets) {
      await editor.closeTab(target.id, { force: true, skipHistory: true });
    }
    if (editor.buffers().length === 0) {
      this.wb.activeEditorBuffer.set(null);
      this.wb.activeEditorFrame.set(null);
      this.wb.activeBufferText.set('');
      this.wb.activeEditorGitHunks.set([]);
      this.wb.activeEditorBlameAnnotations.set([]);
      this.wb.runtime.vcsOverlayGeneration++;
    }
  }

  syncCurrentSessionSnapshot(): void {
    const editor = this.wb.editorRef();
    const buffers = editor?.buffers() ?? [];
    const activeId = editor?.activeBufferId() ?? null;
    const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
    const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
    const openProjects = this.wb.explorerService.openProjects();
    const expandedPaths =
      openProjects.length > 0 ? [...this.wb.explorerService.expandedPaths()] : [];
    this.wb.layoutService.updateSession({ openFiles, activeFile, expandedPaths });
    this.persistProjectSessionsFor(openProjects);
  }

  async hydrateIdeCliLaunch(): Promise<void> {
    try {
      const cli = await this.wb.backend.getCliLaunchContext();
      if (!cli) {
        return;
      }
      // Files named on the command line open after, and on top of, the restored tabs.
      await this.wb.runtime.sessionRestore;
      const action = cli.action;
      if (action.kind === 'openWorkspace' && action.path) {
        await this.loadProjectAtPath(action.path, false);
      } else if (action.kind === 'openFile' && action.path) {
        await this.wb.openFileInEditor(action.path, action.line ?? 1, action.column ?? 1);
      } else if (action.kind === 'lightEdit' && action.path) {
        this.wb.layoutService.toggleSideDock('left');
        await this.wb.openFileInEditor(action.path, 1, 1);
      } else if (action.kind === 'openDiff' && action.left && action.right) {
        const [leftContent, rightContent] = await Promise.all([
          this.wb.backend.readTextFile(action.left).catch(() => ''),
          this.wb.backend.readTextFile(action.right).catch(() => ''),
        ]);
        this.wb.compareLeftLabel.set(action.left);
        this.wb.compareRightLabel.set(action.right);
        this.wb.compareLeftPath.set(action.left);
        this.wb.compareRightPath.set(action.right);
        this.wb.compareLeftContent.set(leftContent);
        this.wb.compareRightContent.set(rightContent);
        this.wb.hasCustomCompare.set(true);
        this.wb.compareModeOverride.set('sideBySide');
        this.wb.nav.ensureBottomTool('compare');
      } else if (action.kind === 'openMerge' && action.base && action.left && action.right) {
        const [baseContent, leftContent, rightContent] = await Promise.all([
          this.wb.backend.readTextFile(action.base).catch(() => ''),
          this.wb.backend.readTextFile(action.left).catch(() => ''),
          this.wb.backend.readTextFile(action.right).catch(() => ''),
        ]);
        this.wb.compareBaseContent.set(baseContent);
        this.wb.compareMergeLeftContent.set(leftContent);
        this.wb.compareMergeRightContent.set(rightContent);
        this.wb.compareMergeTargetPath.set(action.output ?? action.left);
        this.wb.hasCustomCompare.set(true);
        this.wb.compareModeOverride.set('merge');
        this.wb.nav.ensureBottomTool('compare');
      }
      if (cli.files.length > 1) {
        for (const extra of cli.files.slice(1)) {
          await this.wb.openFileInEditor(extra.path, extra.line ?? 1, extra.column ?? 1);
        }
      }
    } catch {
      // Ignore CLI context errors outside desktop launch.
    }
  }

  async refreshProjectContext(root: string): Promise<void> {
    if (!root) {
      return;
    }
    try {
      const status = await this.wb.gitBackend.getStatus(root);
      if (this.wb.computed.activeProjectRoot() !== root) {
        return;
      }
      this.wb.git.applyGitStatusSummary(root, status);
      try {
        const remotes = await this.wb.gitBackend.listRemotes(root);
        if (this.wb.computed.activeProjectRoot() === root) {
          const origin = remotes.find((r) => r.name === 'origin') ?? remotes[0] ?? null;
          const rawUrl = origin?.fetchUrl?.trim() || origin?.pushUrl?.trim() || '';
          const normalizedRemote = rawUrl
            ? rawUrl.replace(/^git@([^:]+):(.+)$/, 'https://$1/$2').replace(/\.git$/i, '')
            : null;
          this.wb.activeGitRemoteUrl.set(normalizedRemote);
        }
      } catch {
        if (this.wb.computed.activeProjectRoot() === root) {
          this.wb.activeGitRemoteUrl.set(null);
        }
      }
    } catch {
      if (this.wb.computed.activeProjectRoot() !== root) {
        return;
      }
      this.wb.gitBranchLabel.set('no-git');
      this.wb.activeGitRemoteUrl.set(null);
      this.wb.explorerService.setGitStatuses(new Map());
      this.wb.explorerService.clearWorkingTree(root);
    }

    try {
      await this.wb.packagesService.refresh(root);
      if (this.wb.computed.activeProjectRoot() !== root) {
        return;
      }
      const scripts = this.wb.computed.availableScripts();
      if (scripts.length === 0) {
        this.wb.activeRunConfig.set('');
      } else if (!scripts.includes(this.wb.activeRunConfig())) {
        this.wb.activeRunConfig.set(scripts[0]);
      }
    } catch {
      if (this.wb.computed.activeProjectRoot() === root) {
        this.wb.activeRunConfig.set('');
      }
    }
  }

  async openProjectFolder(attach = false): Promise<void> {
    if (this.wb.backend.isDesktop) {
      const picked = await this.wb.backend.pickFolderDialog(
        attach ? 'Attach Folder to Workspace' : 'Open Project Folder',
        this.wb.activeProject()?.rootPath,
      );
      if (!picked) {
        return;
      }
      await this.loadProjectAtPath(picked, attach);
      return;
    }

    this.wb.folderModalAttach.set(attach);
    this.wb.folderPathDraft.set(this.wb.computed.activeProjectRoot());
    this.wb.folderModalOpen.set(true);
  }

  async openSingleFile(): Promise<void> {
    if (!this.wb.backend.isDesktop) {
      this.wb.toastService.show('Select any file in the Project Explorer to open it', {
        severity: 'info',
      });
      return;
    }
    const picked = await this.wb.backend.pickFileDialog(
      'Open File',
      this.wb.activeProject()?.rootPath,
    );
    if (!picked) {
      return;
    }
    await this.wb.openFileInEditor(picked, 1, 1);
  }

  async submitFolderModal(event: Event): Promise<void> {
    event.preventDefault();
    const path = this.wb.folderPathDraft().trim();
    if (!path) {
      return;
    }
    this.wb.folderModalOpen.set(false);
    await this.loadProjectAtPath(path, this.wb.folderModalAttach());
  }

  onFolderPathInput(event: Event): void {
    this.wb.folderPathDraft.set((event.target as HTMLInputElement).value);
  }

  async loadProjectAtPath(path: string, attach: boolean): Promise<void> {
    if (attach) {
      const project = await this.wb.explorerService.attachProject(path);
      if (project) {
        if ((this.wb.editorRef()?.buffers().length ?? 0) === 0) {
          await this.openDefaultProjectRootFile(project);
        }
        this.wb.lastRunMessage.set(`Workspace: ${project.name} (${project.rootPath})`);
        this.wb.toastService.show(`Attached project ${project.name}`, {
          detail: project.rootPath,
          severity: 'success',
        });
        if (!this.wb.layoutService.leftDock().open) {
          this.wb.layoutService.toggleSideDock('left', 'project');
        }
      } else if (this.wb.explorerService.errorMessage()) {
        this.wb.toastService.show('Could not open folder', {
          detail: this.wb.explorerService.errorMessage() ?? undefined,
          severity: 'error',
        });
      }
      return;
    }

    const prevProjects = this.wb.explorerService.openProjects();
    if (prevProjects.length === 1 && sameProjectRoot(prevProjects[0].rootPath, path)) {
      const current = prevProjects[0];
      if ((this.wb.editorRef()?.buffers().length ?? 0) === 0) {
        await this.openDefaultProjectRootFile(current);
      }
      this.wb.lastRunMessage.set(`Workspace: ${current.name} (${current.rootPath})`);
      if (!this.wb.layoutService.leftDock().open) {
        this.wb.layoutService.toggleSideDock('left', 'project');
      }
      return;
    }

    if (this.wb.computed.hasDirtyBuffers()) {
      this.wb.runtime.pendingUnsavedAction.set({ kind: 'switchProject', path });
      this.wb.unsavedCloseModalOpen.set(true);
      return;
    }

    await this.performProjectSwitch(path);
  }

  async performProjectSwitch(path: string): Promise<void> {
    const prevProjects = this.wb.explorerService.openProjects();
    this.persistProjectSessionsFor(prevProjects);

    this.wb.runtime.switchingProjectSession.set(true);
    try {
      const project = await this.wb.explorerService.openProject(path);
      if (!project) {
        if (this.wb.explorerService.errorMessage()) {
          this.wb.toastService.show('Could not open folder', {
            detail: this.wb.explorerService.errorMessage() ?? undefined,
            severity: 'error',
          });
        }
        return;
      }

      const editor = this.wb.editorRef();
      if (editor) {
        await editor.ready;
        await editor.closeAllBuffers(true, { force: true, clearHistory: true });
      }
      this.wb.activeEditorBuffer.set(null);
      this.wb.activeEditorFrame.set(null);
      this.wb.activeBufferText.set('');
      this.wb.activeEditorWorkspacePanel.set(null);
      this.wb.activeEditorGitHunks.set([]);
      this.wb.activeEditorBlameAnnotations.set([]);
      this.wb.runtime.vcsOverlayGeneration++;

      const savedSession = this.collectSessionForProjects([project]);
      if (savedSession.expandedPaths.length > 0) {
        await this.wb.explorerService.restoreExpandedDirectories(savedSession.expandedPaths);
      }
      let restoredCount = 0;
      if (editor && savedSession.openFiles.length > 0) {
        const restored: string[] = [];
        for (const filePath of savedSession.openFiles) {
          try {
            await editor.openFileAt(filePath);
            restored.push(filePath);
          } catch {
            // Deleted or moved since the project was last open.
          }
        }
        restoredCount = restored.length;
        const activeTarget =
          savedSession.activeFile && restored.includes(savedSession.activeFile)
            ? savedSession.activeFile
            : restored[restored.length - 1];
        if (activeTarget) {
          await this.wb.openFileInEditor(activeTarget, 1, 1);
        }
      }
      if (editor && restoredCount === 0) {
        await this.openDefaultProjectRootFile(project);
      }

      this.syncCurrentSessionSnapshot();

      this.wb.lastRunMessage.set(`Workspace: ${project.name} (${project.rootPath})`);
      this.wb.toastService.show(`Opened project ${project.name}`, {
        detail: project.rootPath,
        severity: 'success',
      });
      if (!this.wb.layoutService.leftDock().open) {
        this.wb.layoutService.toggleSideDock('left', 'project');
      }
    } finally {
      this.wb.runtime.switchingProjectSession.set(false);
    }
  }

  openProjectMenu(event: MouseEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const x = rect ? rect.left : event.clientX;
    const y = rect ? rect.bottom + 4 : event.clientY;

    const items: ContextMenuItem[] = [
      {
        id: 'project.openFolder',
        label: 'Open Folder...',
        shortcut: 'Cmd+O',
        action: () => void this.openProjectFolder(false),
      },
      {
        id: 'project.cloneRepository',
        label: this.wb.i18n.t('project.cloneRepository'),
        icon: 'git-branch',
        action: () => void this.wb.actionCatalog.execute('git.clone'),
      },
      {
        id: 'project.attachFolder',
        label: 'Attach Folder to Workspace...',
        action: () => void this.openProjectFolder(true),
      },
      {
        id: 'project.openFile',
        label: 'Open File...',
        action: () => void this.openSingleFile(),
      },
    ];

    const openProjects = this.wb.explorerService.openProjects();
    if (openProjects.length > 0) {
      openProjects.forEach((proj, idx) => {
        items.push({
          id: `project.switch.${proj.id}`,
          label: `${proj.id === this.wb.activeProject()?.id ? '* ' : ''}${proj.name}`,
          separatorBefore: idx === 0,
          action: () => void this.switchToOpenProject(proj.id),
        });
      });
      const activeProj = this.wb.activeProject() ?? openProjects[0];
      items.push({
        id: 'project.closeActive',
        label:
          openProjects.length > 1 ? `Close Project (${activeProj.name})` : 'Close Project / Folder',
        icon: 'close',
        separatorBefore: true,
        action: () => void this.closeActiveProject(activeProj.id, activeProj.name),
      });
      if (openProjects.length > 1) {
        items.push({
          id: 'project.closeAll',
          label: 'Close All Projects',
          icon: 'close',
          action: () => void this.closeAllProjects(),
        });
      }
    }

    const allRecent = this.wb.explorerService.recentProjects();
    const recent = allRecent.filter((r) => !openProjects.some((o) => o.rootPath === r.rootPath));
    if (recent.length > 0) {
      recent.slice(0, 6).forEach((proj, idx) => {
        items.push({
          id: `project.recent.${proj.id}`,
          label: `Recent: ${proj.name}`,
          separatorBefore: idx === 0,
          action: () => void this.loadProjectAtPath(proj.rootPath, false),
        });
      });
    }
    const manageRecent = this.wb.recentProjects.buildManageRecentMenuItem(
      allRecent,
      recent.length === 0,
    );
    if (manageRecent) {
      items.push(manageRecent);
    }

    this.wb.contextMenu.openAt(x, y, items, 'Workspace Projects');
  }

  async saveAllBuffers(): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    const count = await editor.saveAllBuffers();
    this.wb.toastService.show(
      count > 0 ? `Saved ${count} modified file(s)` : 'All open buffers are already saved',
      { severity: 'success' },
    );
    await this.refreshProjectContext(this.wb.computed.activeProjectRoot());
  }

  async switchToOpenProject(projectId: string): Promise<void> {
    const switched = await this.wb.explorerService.setActiveProject(projectId);
    if (switched) {
      this.wb.lastRunMessage.set(`Active workspace: ${switched.name} (${switched.rootPath})`);
      this.wb.toastService.show(`Switched active project to ${switched.name}`, {
        detail: switched.rootPath,
        severity: 'info',
      });
    }
  }

  async closeActiveProject(projectId: string, projectName: string): Promise<void> {
    const closingProject = this.wb.explorerService.openProjects().find((p) => p.id === projectId);
    if (closingProject) {
      this.persistProjectSessionsFor([closingProject]);
    }
    this.wb.runtime.switchingProjectSession.set(true);
    try {
      await this.wb.explorerService.closeProject(projectId);
      const remainingProjects = this.wb.explorerService.openProjects();
      if (remainingProjects.length === 0) {
        await this.wb.editorRef()?.closeAllBuffers(true, { force: true, clearHistory: true });
        this.wb.activeEditorBuffer.set(null);
        this.wb.activeEditorFrame.set(null);
        this.wb.activeBufferText.set('');
        this.resetWorkspaceState();
      } else if (closingProject) {
        await this.closeBuffersBelongingToRoots([closingProject.rootPath], remainingProjects);
      }
      this.syncCurrentSessionSnapshot();
    } finally {
      this.wb.runtime.switchingProjectSession.set(false);
    }
    this.wb.toastService.show(`Closed project ${projectName}`, { severity: 'info' });
  }

  async closeOtherProjects(keepProjectId: string, keepProjectName: string): Promise<void> {
    const closingProjects = this.wb.explorerService
      .openProjects()
      .filter((p) => p.id !== keepProjectId);
    this.persistProjectSessionsFor(closingProjects);
    this.wb.runtime.switchingProjectSession.set(true);
    try {
      await this.wb.explorerService.closeOtherProjects(keepProjectId);
      await this.closeBuffersBelongingToRoots(
        closingProjects.map((p) => p.rootPath),
        this.wb.explorerService.openProjects(),
      );
      this.syncCurrentSessionSnapshot();
    } finally {
      this.wb.runtime.switchingProjectSession.set(false);
    }
    this.wb.toastService.show(`Closed all projects except ${keepProjectName}`, {
      severity: 'info',
    });
  }

  resetWorkspaceState(): void {
    this.wb.runtime.syncedTrustWorkspace = null;
    this.wb.runtime.syncingTrustFromBackend = false;
    this.wb.runtime.lastBackendTrustState = null;
    this.wb.runtime.trustSyncGeneration++;
    this.wb.runtime.vcsOverlayGeneration++;
    this.wb.gitBranchLabel.set('');
    this.wb.activeGitRemoteUrl.set(null);
    this.wb.activeRunConfig.set('');
    this.wb.activeEditorGitHunks.set([]);
    this.wb.activeEditorBlameAnnotations.set([]);
    this.wb.defaultExternalTerminalDir.set('');
    this.wb.paletteWorkspaceFiles.set([]);
    this.wb.externalFileConflict.set(null);
    this.wb.activeEditorWorkspacePanel.set(null);
    this.wb.runtime.lspOutlineSymbols.set([]);
    this.wb.runtime.lastRecordedLocation = null;
    this.wb.packagesService.reset();
    this.wb.lspService.resetWorkspace();
    this.wb.searchService.resetWorkspace();
    this.wb.debugService.resetWorkspace();
    this.wb.testRunnerService.resetWorkspace();
    this.wb.securityService.clearCurrentWorkspace();
    this.wb.codeAnalysisService.resetWorkspace();
    this.wb.architectureService.resetWorkspace();
    this.wb.productivityService.resetWorkspace();
    this.wb.servicesStore.resetWorkspace();
    this.wb.webStudioService.resetWorkspace();
    this.wb.marketplaceService.setWorkspaceRoot('');
    this.wb.remoteService.resetWorkspace();
    this.wb.aiAgentService.setWorkspaceRoot('');
  }

  async closeAllProjects(): Promise<void> {
    this.persistProjectSessionsFor(this.wb.explorerService.openProjects());
    this.wb.runtime.switchingProjectSession.set(true);
    try {
      await this.wb.explorerService.closeAllProjects();
      await this.wb.editorRef()?.closeAllBuffers(true, { force: true, clearHistory: true });
      this.wb.activeEditorBuffer.set(null);
      this.wb.activeEditorFrame.set(null);
      this.wb.activeBufferText.set('');
      this.resetWorkspaceState();
      this.syncCurrentSessionSnapshot();
    } finally {
      this.wb.runtime.switchingProjectSession.set(false);
    }
    this.wb.lastRunMessage.set('Closed all projects and open files');
    this.wb.toastService.show('Closed all projects', { severity: 'info' });
  }
}
