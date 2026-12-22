import type { CompareViewMode, FileCompareSaveEvent } from '@dev-commander/file-compare';
import type { FileComparePair } from '@dev-commander/file-compare/backend';
import {
  GitConflictThreeWayPayload,
  GitStatusSummary,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import {
  CreateGistResult,
  GitFileStatus,
  ProjectTreeNode,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import {
  EditorBlameAnnotation,
  EditorGitHunk,
  isRasterImagePath,
} from '@dev-commander/super-editor/core';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { GitBrowserHandle, GitBrowserTabKind } from '../workbench.handles';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import { basenameOf, resolvePath, toRelativeRepoPath } from './workbench-helpers';

const rootKey = (root: string): string => root.replace(/\\/g, '/').replace(/\/+$/, '');

@Injectable({ providedIn: 'root' })
export class WorkbenchGitService {
  private wb!: WorkbenchHost;
  /** Roots with a writing Git operation of the IDE in progress (Stash, Pull, Rebase, ...). */
  private readonly gitWriters = new Map<string, number>();
  /** Background Git queries of the IDE that are still running. */
  private readonly backgroundGit = new Set<Promise<unknown>>();
  /** Roots whose status refresh was held back during a writing operation. */
  private readonly deferredRefresh = new Set<string>();

  /** True while a writing Git operation of the IDE runs for `root`. */
  isGitWriteActive(root: string): boolean {
    return (this.gitWriters.get(rootKey(root)) ?? 0) > 0;
  }

  /**
   * Runs a writing Git operation without background queries of the IDE for that repository:
   * waits for the running ones (status, facts, gutter diffs) and holds new ones back until the
   * operation ends. `git diff` and friends take `index.lock`; a writer that meets it fails half
   * way (Checklist E19/E23).
   */
  async runGitExclusive<T>(root: string, operation: () => Promise<T>): Promise<T> {
    const key = rootKey(root);
    this.gitWriters.set(key, (this.gitWriters.get(key) ?? 0) + 1);
    try {
      await Promise.allSettled([...this.backgroundGit]);
      return await operation();
    } finally {
      const left = (this.gitWriters.get(key) ?? 1) - 1;
      if (left > 0) {
        this.gitWriters.set(key, left);
      } else {
        this.gitWriters.delete(key);
        if (this.deferredRefresh.delete(key)) {
          this.scheduleGitStatusRefresh(0);
        }
      }
    }
  }

  private trackBackgroundGit<T>(query: Promise<T>): Promise<T> {
    this.backgroundGit.add(query);
    void query.finally(() => this.backgroundGit.delete(query)).catch(() => undefined);
    return query;
  }

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- Git ---
    catalog.registerHandler('git.commit', () => this.openCommitSidebar());
    // Push, Pull, Fetch, Update Project, Rebase, Stash and Unstash: WorkbenchGitContextActionsService.
    catalog.registerHandler('git.merge', () =>
      this.openGitSection('log', false, (git) => git.openMergeDialog()),
    );
    catalog.registerHandler('git.branches', () =>
      this.openGitSection('log', false, (git) => git.focusBranchesPane()),
    );
    catalog.registerHandler('git.newBranch', () =>
      this.openGitSection('log', false, (git) => git.openNewBranchFlow()),
    );
    catalog.registerHandler('git.newTag', () =>
      this.openGitSection('log', false, (git) => git.openCreateTagDialog()),
    );
    catalog.registerHandler('git.resetHead', () =>
      this.openGitSection('log', false, (git) => git.openResetHeadDialog()),
    );
    catalog.registerHandler('git.newWorktree', () => this.openGitSection('worktrees'));
    catalog.registerHandler('git.worktrees', () => this.openGitSection('worktrees'));
    catalog.registerHandler('git.showLog', () => this.openGitSection('log'));
    catalog.registerHandler('git.createPatch', () => this.openGitSection('changelists'));
    catalog.registerHandler('git.applyPatch', () => this.openGitSection('changelists'));
    catalog.registerHandler('git.fileHistory', () => {
      this.openGitFileHistoryTab(this.wb.computed.activeFileDisplayPath());
    });
    catalog.registerHandler('git.fileHistorySelection', () => {
      this.openGitFileHistoryTab(
        this.wb.computed.activeFileDisplayPath(),
        this.wb.editorRef()?.getActiveSelectionLineRange() ?? undefined,
      );
    });
    catalog.registerHandler('git.addToGitignore', () => {
      const selectedPath = this.wb.explorerService.selectedPath();
      const selectedRow = selectedPath
        ? this.wb.explorerService.visibleRows().find((r) => r.node.path === selectedPath)
        : undefined;
      if (selectedRow && selectedRow.depth > 0 && selectedRow.node.name !== '.gitignore') {
        void this.wb.projFiles.requestAddToIgnoreFile(
          selectedRow.node.path,
          selectedRow.node.name,
          'gitIgnore',
          { projectId: selectedRow.projectId, isDir: selectedRow.node.isDir },
        );
        return;
      }
      const activePath = this.wb.computed.activeFileDisplayPath();
      const activeName = this.wb.computed.activeFileDisplayName();
      if (activePath && activeName.toLowerCase() !== '.gitignore') {
        void this.wb.projFiles.requestAddToIgnoreFile(activePath, activeName, 'gitIgnore');
      } else {
        this.wb.toastService.show('Select a file or folder to add to .gitignore', {
          severity: 'info',
        });
      }
    });
    catalog.registerHandler('git.manageRemotes', () =>
      this.openGitSection('log', false, (git) => {
        void git.openManageRemotesDialog();
      }),
    );
    catalog.registerHandler('git.vcsOperationsPopup', () => {
      this.openVcsOperationsPopup();
    });
  }

  applyGitStatusSummary(root: string, status: GitStatusSummary): void {
    const branch = status.branch ?? (status.detached ? 'detached' : 'no-git');
    this.wb.gitBranchLabel.set(branch);
    const normRoot = root.replace(/\\/g, '/').replace(/\/+$/, '');
    const statusMap = new Map<string, GitFileStatus>();
    for (const file of status.files) {
      const mapped = this.mapGitFileStatus(file.status);
      const normRel = file.path.replace(/\\/g, '/').replace(/^\/+/, '');
      if (normRel) {
        statusMap.set(normRel, mapped);
        if (normRoot) {
          statusMap.set(`${normRoot}/${normRel}`, mapped);
        }
      }
    }
    this.wb.explorerService.setGitStatuses(statusMap);
    this.wb.explorerService.setWorkingTreeFiles(root, status.files);
    const changedPaths = new Set<string>();
    for (const [pathKey, gitStatus] of statusMap.entries()) {
      if (gitStatus !== 'clean' && gitStatus !== 'ignored') {
        changedPaths.add(pathKey);
      }
    }
    this.wb.productivityService.syncChangedFilePaths(changedPaths);
  }

  onGitBrowserStatusChanged(status: GitStatusSummary): void {
    const root = this.wb.computed.activeProjectRoot();
    if (!root) {
      return;
    }
    this.applyGitStatusSummary(root, status);
    this.wb.commitSidebarRef()?.applyExternalStatus(root, status);
    void this.refreshRepoFacts(root);
  }

  openCommitSidebar(): void {
    this.wb.nav.ensureLeftTool('commit');
    const sidebar = this.wb.commitSidebarRef();
    if (sidebar) {
      void sidebar.reloadStatus();
      sidebar.focusCommitMessage();
    } else {
      this.scheduleGitStatusRefresh(0);
    }
  }

  onCommitSidebarStatusChanged(status: GitStatusSummary): void {
    const root = this.wb.computed.activeProjectRoot();
    if (!root) {
      return;
    }
    this.applyGitStatusSummary(root, status);
    this.wb.gitBrowserRef()?.applyExternalStatus?.(root, status);
    void this.refreshRepoFacts(root);
  }

  onCommitSidebarFileDiff(relPath: string): void {
    const root = this.wb.computed.activeProjectRoot();
    if (!root || !relPath.trim()) {
      return;
    }
    void this.compareFileWithHead(resolvePath(root, relPath));
  }

  onCommitSidebarFileOpen(relPath: string): void {
    const root = this.wb.computed.activeProjectRoot();
    if (!root || !relPath.trim()) {
      return;
    }
    void this.wb.openFileInEditor(resolvePath(root, relPath));
  }

  onCommitSidebarRollback(relPaths: readonly string[]): void {
    const root = this.wb.computed.activeProjectRoot();
    if (!root || relPaths.length === 0) {
      return;
    }
    const targetPath = relPaths.length === 1 ? resolvePath(root, relPaths[0]) : root;
    this.wb.gitActions.requestRollbackForPath(targetPath, relPaths.length > 1);
  }

  onCommitSidebarCommitted(event: { readonly message: string; readonly pushed: boolean }): void {
    const title = event.pushed ? 'Committed and pushed' : 'Commit created';
    this.wb.toastService.show(title, {
      detail: event.message.split(/\r?\n/, 1)[0],
      severity: 'success',
    });
    this.wb.lastRunMessage.set(`${title}: ${event.message.split(/\r?\n/, 1)[0]}`);
    void this.wb.gitBrowserRef()?.reloadStatus();
  }

  scheduleGitStatusRefresh(delayMs = 250): void {
    if (this.wb.destroyRef.destroyed || !this.wb.computed.activeProjectRoot()) {
      return;
    }
    if (this.wb.runtime.gitStatusRefreshTimer !== null) {
      clearTimeout(this.wb.runtime.gitStatusRefreshTimer);
      this.wb.runtime.gitStatusRefreshTimer = null;
    }
    if (delayMs <= 0) {
      void this.refreshGitStatusesOnly(this.wb.computed.activeProjectRoot());
      return;
    }
    this.wb.runtime.gitStatusRefreshTimer = setTimeout(() => {
      this.wb.runtime.gitStatusRefreshTimer = null;
      if (!this.wb.destroyRef.destroyed) {
        void this.refreshGitStatusesOnly(this.wb.computed.activeProjectRoot());
      }
    }, delayMs);
  }

  async refreshGitStatusesOnly(root: string): Promise<void> {
    if (!root || this.wb.runtime.gitStatusRefreshInFlight) {
      return;
    }
    if (this.isGitWriteActive(root)) {
      this.deferredRefresh.add(rootKey(root));
      return;
    }
    this.wb.runtime.gitStatusRefreshInFlight = true;
    try {
      const status = await this.trackBackgroundGit(this.wb.gitBackend.getStatus(root));
      if (this.wb.computed.activeProjectRoot() !== root) {
        return;
      }
      this.applyGitStatusSummary(root, status);
      this.wb.gitBrowserRef()?.applyExternalStatus?.(root, status);
      this.wb.commitSidebarRef()?.applyExternalStatus(root, status);
      void this.refreshRepoFacts(root);
      if (this.wb.explorerService.openProjects().length > 1) {
        this.wb.gitActions.refreshAttachedRoots(root);
      }
    } catch (err: unknown) {
      // Keep the existing status on transient git failures (e.g. index.lock contention); only a
      // folder that is no repository at all loses its working tree.
      if (/not a git repository/i.test(err instanceof Error ? err.message : String(err))) {
        this.wb.explorerService.clearWorkingTree(root);
        this.wb.explorerService.setRepoFacts(root, null);
        this.wb.explorerService.setGitStatuses(new Map());
      }
    } finally {
      this.wb.runtime.gitStatusRefreshInFlight = false;
    }
  }

  /**
   * Stash count, remotes and hosting provider of a root for the `Git >` menu. A failure keeps
   * the last known facts (the menu reads them synchronously from the explorer cache).
   */
  async refreshRepoFacts(root: string): Promise<void> {
    if (this.isGitWriteActive(root)) {
      this.deferredRefresh.add(rootKey(root));
      return;
    }
    try {
      const summary = await this.trackBackgroundGit(this.wb.gitBackend.repoContextSummary(root));
      const provider = summary.hostingProvider;
      this.wb.explorerService.setRepoFacts(
        root,
        summary.isGitRepo
          ? {
              stashCount: summary.stashCount,
              remoteCount: summary.remoteCount,
              hostingProvider:
                provider === 'gitHub' ? 'github' : provider === 'gitLab' ? 'gitlab' : null,
              hasCommits: !!summary.headShortHash,
            }
          : null,
      );
    } catch {
      // Keep the last known facts on transient failures.
    }
  }

  mapGitFileStatus(status: WorkingTreeFile['status']): GitFileStatus {
    return status === 'conflicted' ? 'conflict' : status;
  }

  openGitSection(
    tab: GitBrowserTabKind,
    enableBlame = false,
    afterReady?: (git: GitBrowserHandle) => void,
  ): void {
    this.wb.nav.ensureBottomTool('git');
    const apply = (git: GitBrowserHandle) => {
      git.setTab(tab);
      if (enableBlame) {
        void git.setWorkingPreviewMode('blame');
      }
      afterReady?.(git);
    };
    const current = this.wb.gitBrowserRef();
    if (current) {
      apply(current);
    } else {
      this.wb.runtime.pendingGitBrowserAction.set(apply);
    }
  }

  openVcsOperationsPopup(): void {
    const x = typeof window !== 'undefined' ? Math.round(window.innerWidth / 2 - 140) : 200;
    const y = 96;
    this.wb.contextMenu.openAt(
      x,
      y,
      [
        {
          id: 'vcs.commit',
          label: 'Commit...',
          shortcut: 'Cmd+K',
          action: () => this.openCommitSidebar(),
        },
        {
          id: 'vcs.push',
          label: 'Push...',
          shortcut: 'Shift+Cmd+K',
          action: () => void this.wb.actionCatalog.execute('git.push'),
        },
        {
          id: 'vcs.pull',
          label: 'Pull / Update Project',
          shortcut: 'Cmd+T',
          action: () => void this.wb.actionCatalog.execute('git.updateProject'),
        },
        {
          id: 'vcs.log',
          label: 'Show Git Log',
          separatorBefore: true,
          action: () => this.openGitSection('log'),
        },
        {
          id: 'vcs.stash',
          label: 'Stash Changes...',
          action: () => this.openGitSection('stash'),
        },
        {
          id: 'vcs.worktrees',
          label: 'Manage Worktrees...',
          action: () => this.openGitSection('worktrees'),
        },
        {
          id: 'vcs.blame',
          label: 'Annotate Current File with Git Blame',
          separatorBefore: true,
          action: () => void this.wb.actionCatalog.execute('git.blame'),
        },
      ],
      'VCS Operations',
    );
  }

  openCustomDiff(opts: {
    readonly leftLabel: string;
    readonly rightLabel: string;
    readonly leftContent: string;
    readonly rightContent: string;
    readonly leftPath?: string;
    readonly rightPath?: string;
    readonly mode?: CompareViewMode;
  }): void {
    this.wb.compareLeftLabel.set(opts.leftLabel);
    this.wb.compareRightLabel.set(opts.rightLabel);
    this.wb.compareLeftContent.set(opts.leftContent);
    this.wb.compareRightContent.set(opts.rightContent);
    this.wb.compareLeftPath.set(opts.leftPath ?? '');
    this.wb.compareRightPath.set(opts.rightPath ?? '');
    this.wb.compareMergeTargetPath.set('');
    this.wb.compareModeOverride.set(opts.mode ?? 'sideBySide');
    this.wb.hasCustomCompare.set(true);
    this.wb.nav.ensureBottomTool('compare');
  }

  async compareNodeWithActiveFile(node: ProjectTreeNode): Promise<void> {
    let leftText: string | null = null;
    if (this.wb.backend.isDesktop) {
      try {
        leftText = await this.wb.backend.readTextFile(node.path);
      } catch (err) {
        this.wb.toastService.show(`Could not read ${node.name} for comparison`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
        return;
      }
    } else {
      const editor = this.wb.editorRef();
      if (editor) {
        const openBuffers = editor.buffers();
        const matchBuf = openBuffers.find((b) => b.path === node.path || b.title === node.name);
        if (matchBuf) {
          leftText = await editor.getBufferText(matchBuf.id);
        }
      }
      if (leftText === null) {
        const initMatch = this.wb.files().find((f) => f.path === node.path || f.name === node.name);
        leftText = initMatch
          ? initMatch.lines.map((l) => l.text).join('\n')
          : `// ${node.path}\n// Open this file or run in desktop mode to compare disk contents.\n`;
      }
    }
    const rightContent =
      this.wb.activeBufferText() ||
      (this.wb.backend.isDesktop ? await this.wb.tabs.resolveActiveBufferTextOnDemand() : '');
    this.openCustomDiff({
      leftLabel: node.name,
      rightLabel: this.wb.computed.activeFileDisplayName(),
      leftContent: leftText,
      rightContent,
      leftPath: node.path,
      rightPath: this.wb.computed.activeFileDisplayPath(),
    });
  }

  openCreateGistModal(fileName: string, content: string): void {
    const targetName = fileName || this.wb.computed.activeFileDisplayName();
    const initialContent = content || this.wb.activeBufferText();
    this.wb.gistTargetFileName.set(targetName);
    this.wb.gistTargetContent.set(initialContent);
    this.wb.createGistDialogOpen.set(true);
    if (!initialContent && this.wb.backend.isDesktop) {
      void this.wb.tabs.resolveActiveBufferTextOnDemand().then((live) => {
        if (
          this.wb.createGistDialogOpen() &&
          this.wb.gistTargetFileName() === targetName &&
          !this.wb.gistTargetContent()
        ) {
          this.wb.gistTargetContent.set(live);
        }
      });
    }
  }

  openGitFileHistoryTab(
    rawPath: string,
    options?: { readonly startLine?: number; readonly endLine?: number },
  ): void {
    const rel = this.toRelativeRepoPath(rawPath) ?? rawPath.trim();
    this.openGitSection('log', false, (git) => {
      if (rel) {
        git.openFileHistory(rel, options);
      }
    });
    const suffix =
      options?.startLine && options?.endLine
        ? ` (lines ${options.startLine}-${options.endLine})`
        : '';
    this.wb.lastRunMessage.set(`Git History: ${basenameOf(rel || rawPath)}${suffix}`);
  }

  async compareFileWithHead(rawPath: string): Promise<void> {
    const repo = this.wb.computed.activeProjectRoot();
    const rel = this.toRelativeRepoPath(rawPath) ?? rawPath.trim();
    if (!repo || !rel) {
      this.wb.nav.ensureBottomTool('compare');
      return;
    }
    try {
      const pair = await this.wb.gitBackend.getWorkingTreeFileDiff(repo, rel);
      const absPath = resolvePath(repo, rel);
      this.openCustomDiff({
        leftLabel: pair.leftLabel || `HEAD: ${basenameOf(rel)}`,
        rightLabel: pair.rightLabel || `Local: ${basenameOf(rel)}`,
        leftContent: pair.leftContent,
        rightContent: pair.rightContent,
        rightPath: absPath,
        mode: 'sideBySide',
      });
      this.wb.lastRunMessage.set(`Compare with HEAD: ${basenameOf(rel)}`);
    } catch (err: unknown) {
      this.wb.toastService.show('Compare with HEAD failed', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onGistCreated(result: CreateGistResult): void {
    this.wb.lastRunMessage.set(`Created ${result.visibility} gist: ${result.url}`);
    this.wb.toastService.show(`Created ${result.visibility} ${result.provider} gist`, {
      detail: result.url,
      severity: 'success',
    });
  }

  toRelativeRepoPath(rawPath: string | null | undefined): string | null {
    return toRelativeRepoPath(rawPath, this.wb.computed.activeProjectRoot());
  }

  formatRelativeBlameTime(timestamp: string): string {
    const trimmed = timestamp.trim();
    const numeric = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
    const parsed = Number.isFinite(numeric)
      ? numeric < 1_000_000_000_000
        ? numeric * 1000
        : numeric
      : Date.parse(trimmed);
    if (!Number.isFinite(parsed)) {
      return timestamp;
    }
    const diffMs = Math.max(0, Date.now() - parsed);
    const mins = Math.floor(diffMs / 60_000);
    if (mins < 60) {
      return `${Math.max(1, mins)}m ago`;
    }
    const hours = Math.floor(mins / 60);
    if (hours < 24) {
      return `${hours}h ago`;
    }
    const days = Math.floor(hours / 24);
    if (days < 30) {
      return `${days}d ago`;
    }
    const months = Math.floor(days / 30);
    if (months < 12) {
      return `${months}mo ago`;
    }
    return `${Math.floor(months / 12)}y ago`;
  }

  async refreshActiveEditorVcsOverlays(
    filePath: string | null,
    showInlineBlame: boolean,
  ): Promise<void> {
    const gen = ++this.wb.runtime.vcsOverlayGeneration;
    const relPath = this.toRelativeRepoPath(filePath);
    const root = this.wb.computed.activeProjectRoot();
    if (!relPath || !root || isRasterImagePath(filePath)) {
      this.wb.activeEditorGitHunks.set([]);
      this.wb.activeEditorBlameAnnotations.set([]);
      return;
    }
    if (this.isGitWriteActive(root)) {
      // Picked up by the refresh after the writing operation.
      this.deferredRefresh.add(rootKey(root));
      return;
    }
    try {
      const rawHunks = await this.trackBackgroundGit(
        this.wb.gitBackend.gutterDiffHunks(root, relPath),
      );
      if (gen !== this.wb.runtime.vcsOverlayGeneration) {
        return;
      }
      const mappedHunks: EditorGitHunk[] = rawHunks.map((h) => ({
        startLine: Math.max(1, h.startLine),
        endLine: Math.max(Math.max(1, h.startLine), h.startLine + Math.max(h.lineCount, 1) - 1),
        kind: h.kind,
        originalLines: h.originalLines,
      }));
      this.wb.activeEditorGitHunks.set(mappedHunks);
    } catch {
      if (gen !== this.wb.runtime.vcsOverlayGeneration) {
        return;
      }
      this.wb.activeEditorGitHunks.set([]);
    }

    if (!showInlineBlame) {
      this.wb.activeEditorBlameAnnotations.set([]);
      return;
    }
    try {
      const blameLines = await this.trackBackgroundGit(this.wb.gitBackend.blameFile(root, relPath));
      if (gen !== this.wb.runtime.vcsOverlayGeneration) {
        return;
      }
      const mappedBlame: EditorBlameAnnotation[] = blameLines.map((b) => ({
        lineNumber: b.lineNumber,
        author: b.author,
        relativeTime: this.formatRelativeBlameTime(b.timestamp),
        summary: b.summary,
        commitHash: b.shortHash || b.commitHash.slice(0, 7),
      }));
      this.wb.activeEditorBlameAnnotations.set(mappedBlame);
    } catch {
      if (gen !== this.wb.runtime.vcsOverlayGeneration) {
        return;
      }
      this.wb.activeEditorBlameAnnotations.set([]);
    }
  }

  onShowInlineBlameChange(enabled: boolean): void {
    const current = this.wb.settingsStore.committed().versionControl.showInlineBlame;
    if (current !== enabled) {
      this.wb.settingsStore.patchVersionControl({ showInlineBlame: enabled });
      if (!this.wb.settingsStore.editing()) {
        this.wb.settingsStore.apply();
      }
    }
    const bufferPath = this.wb.activeEditorBuffer()?.path ?? null;
    if (this.wb.computed.activeProjectRoot() && bufferPath) {
      void this.refreshActiveEditorVcsOverlays(bufferPath, enabled);
    } else if (!enabled) {
      this.wb.activeEditorBlameAnnotations.set([]);
    }
  }

  async onStageEditorGitHunk(hunk: EditorGitHunk): Promise<void> {
    const relPath = this.toRelativeRepoPath(this.wb.activeEditorBuffer()?.path);
    const root = this.wb.computed.activeProjectRoot();
    if (!relPath || !root) {
      return;
    }
    try {
      if (
        !this.wb.gitBackend.diffFileUnified ||
        !this.wb.gitBackend.parseDiffHunks ||
        !this.wb.gitBackend.buildHunkPatch ||
        !this.wb.gitBackend.stageHunkPatch
      ) {
        await this.wb.gitBackend.stageFile(root, relPath);
      } else {
        const unified = await this.wb.gitBackend.diffFileUnified(root, relPath, false);
        const parsed = await this.wb.gitBackend.parseDiffHunks(unified);
        const match = parsed.find((candidate) => {
          const end = candidate.newStart + Math.max(candidate.newCount, 1) - 1;
          return hunk.startLine <= end && hunk.endLine >= candidate.newStart;
        });
        if (!match) {
          this.wb.toastService.show('Hunk no longer matches working tree', { severity: 'warning' });
          await this.refreshActiveEditorVcsOverlays(
            this.wb.activeEditorBuffer()?.path ?? null,
            this.wb.settingsStore.committed().versionControl.showInlineBlame,
          );
          return;
        }
        const patch = await this.wb.gitBackend.buildHunkPatch(match);
        await this.wb.gitBackend.stageHunkPatch(root, patch);
      }
      this.wb.toastService.show(`Staged hunk in ${relPath}`, { severity: 'success' });
      await this.refreshActiveEditorVcsOverlays(
        this.wb.activeEditorBuffer()?.path ?? null,
        this.wb.settingsStore.committed().versionControl.showInlineBlame,
      );
      await this.wb.project.refreshProjectContext(root);
    } catch (err: unknown) {
      this.wb.toastService.show('Failed to stage Git hunk', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  async onRevertEditorGitHunk(hunk: EditorGitHunk): Promise<void> {
    const buffer = this.wb.activeEditorBuffer();
    const relPath = this.toRelativeRepoPath(buffer?.path);
    const root = this.wb.computed.activeProjectRoot();
    if (!relPath || !root) {
      return;
    }
    try {
      if (
        !this.wb.gitBackend.diffFileUnified ||
        !this.wb.gitBackend.parseDiffHunks ||
        !this.wb.gitBackend.buildHunkPatch ||
        !this.wb.gitBackend.revertHunkPatch
      ) {
        if (this.wb.gitBackend.rollbackFile) {
          await this.wb.gitBackend.rollbackFile(root, relPath);
        }
      } else {
        const unified = await this.wb.gitBackend.diffFileUnified(root, relPath, false);
        const parsed = await this.wb.gitBackend.parseDiffHunks(unified);
        const match = parsed.find((candidate) => {
          const end = candidate.newStart + Math.max(candidate.newCount, 1) - 1;
          return hunk.startLine <= end && hunk.endLine >= candidate.newStart;
        });
        if (!match) {
          this.wb.toastService.show('Hunk no longer matches working tree', { severity: 'warning' });
          return;
        }
        const patch = await this.wb.gitBackend.buildHunkPatch(match);
        await this.wb.gitBackend.revertHunkPatch(root, patch);
      }
      if (buffer?.path) {
        await this.wb.projFiles.syncOpenFilesWithDisk([buffer.path]);
      }
      this.wb.toastService.show(`Reverted hunk in ${relPath}`, { severity: 'info' });
      await this.refreshActiveEditorVcsOverlays(
        buffer?.path ?? null,
        this.wb.settingsStore.committed().versionControl.showInlineBlame,
      );
      await this.wb.project.refreshProjectContext(root);
    } catch (err: unknown) {
      this.wb.toastService.show('Failed to revert Git hunk', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onGitResolveConflict(payload: GitConflictThreeWayPayload): void {
    const normRoot = this.wb.computed.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const fullPath =
      payload.path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(payload.path)
        ? payload.path
        : `${normRoot}/${payload.path}`;
    this.wb.compareLeftLabel.set(`${payload.path} (Current / HEAD)`);
    this.wb.compareRightLabel.set(`${payload.path} (Incoming)`);
    this.wb.compareLeftPath.set('');
    this.wb.compareRightPath.set('');
    this.wb.compareMergeTargetPath.set(fullPath);
    this.wb.compareBaseContent.set(payload.base);
    this.wb.compareMergeLeftContent.set(payload.left);
    this.wb.compareMergeRightContent.set(payload.right);
    this.wb.compareModeOverride.set('merge');
    this.wb.hasCustomCompare.set(true);
    this.wb.nav.ensureBottomTool('compare');
  }

  onFileCompareSave(ev: FileCompareSaveEvent): void {
    this.wb.lastRunMessage.set(`Saved ${ev.side} file: ${ev.path}`);
    this.wb.toastService.show(`Saved ${ev.side} compare file`, {
      detail: ev.path,
      severity: 'success',
    });
    if (!this.wb.backend.isDesktop && ev.path) {
      void this.wb
        .editorRef()
        ?.getOpenBuffersSnapshot()
        .then(async (buffers) => {
          const editor = this.wb.editorRef();
          if (!editor) {
            return;
          }
          for (const buf of buffers) {
            // A buffer with unsaved edits is never replaced silently: `syncOpenFilesWithDisk`
            // below raises the "File Changed on Disk" conflict for it instead.
            if (buf.path && !buf.dirty && sameFsPath(buf.path, ev.path)) {
              await editor.reloadBufferContent(buf.id, ev.content);
              if (this.wb.activeEditorBuffer()?.id === buf.id) {
                this.wb.activeBufferText.set(ev.content);
              }
            }
          }
        });
      if (this.wb.workspaceBackend?.recordHistorySnapshot) {
        void this.wb.workspaceBackend.recordHistorySnapshot(ev.path, ev.content, 'save');
      }
    }
    void this.wb.projFiles.syncOpenFilesWithDisk([ev.path]);
    void this.wb.project.refreshProjectContext(this.wb.computed.activeProjectRoot());
  }

  onFileCompareMergedOutput(merged: string): void {
    this.wb.compareMergedContent.set(merged);
    const target = this.wb.compareMergeTargetPath();
    this.wb.lastRunMessage.set(
      target
        ? `Applied 3-way merge output (${merged.length} chars) to ${target}`
        : `Applied 3-way merge output (${merged.length} chars)`,
    );
    if (target) {
      void this.wb.projFiles.syncOpenFilesWithDisk([target]);
      void this.wb.project.refreshProjectContext(this.wb.computed.activeProjectRoot());
    }
  }

  onFileComparePairOpened(pair: FileComparePair): void {
    this.wb.compareLeftLabel.set(pair.leftLabel);
    this.wb.compareRightLabel.set(pair.rightLabel);
    this.wb.compareLeftPath.set('');
    this.wb.compareRightPath.set('');
    this.wb.compareLeftContent.set(pair.leftContent);
    this.wb.compareRightContent.set(pair.rightContent);
    this.wb.compareModeOverride.set('sideBySide');
    this.wb.hasCustomCompare.set(true);
  }
}
