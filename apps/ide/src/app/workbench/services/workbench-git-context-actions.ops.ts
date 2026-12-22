import type { GitRollbackCompletedEvent, GitSyncCompletedEvent } from '@dev-commander/git-browser';
import type {
  GitStatusSummary,
  HostingCreatedPullRequest,
} from '@dev-commander/git-browser/backend';
import {
  GitPathContext,
  ProjectExplorerActionEvent,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import { EditorTabActionEvent, detectLanguageFromPath } from '@dev-commander/super-editor/core';
import {
  GIT_CONTEXT_MENU_SYNC_COMMANDS,
  GitContextMenuSyncCommand,
  I18nService,
} from '@dev-commander/ui-kit';
import { WritableSignal } from '@angular/core';
import type {
  GitActionTarget,
  GitCompareRequest,
  GitCompareResult,
  GitRollbackRequest,
  GitSyncDialogRequest,
} from './workbench-git-context-actions.service';
import type { GitLineRange, GitSyncActionOps } from './workbench-git-sync-actions.ops';
import { WorkbenchHost } from './workbench-host.token';
import { basenameOf, resolvePath, toRelativeRepoPath } from './workbench-helpers';

interface ResolvedTarget {
  readonly root: string;
  readonly context: GitPathContext;
  /** Repository-relative path, empty for the repository root. */
  readonly rel: string;
  /** Path as shown to the user (`site/`, `src/app.ts`, or the project folder name). */
  readonly label: string;
  readonly isDir: boolean;
  readonly path: string;
}

/** True when `file` is `scope` itself or lies below the folder `scope` (empty = repository). */
function isWithinGitPath(file: string, scope: string): boolean {
  return !scope || file === scope || file.startsWith(`${scope}/`);
}

/**
 * Implementation behind the shared `Git >` context menu and its keymap actions: Add, Commit for
 * a path, Show Diff, Show History, inline Blame and Rollback. Loaded on first use so the start
 * bundle only carries the thin `WorkbenchGitContextActionsService` facade.
 */
export class GitContextActionOps {
  constructor(
    private readonly wb: WorkbenchHost,
    private readonly i18n: I18nService,
    private readonly rollbackRequest: WritableSignal<GitRollbackRequest | null>,
    private readonly compareRequest: WritableSignal<GitCompareRequest | null>,
    private readonly syncRequest: WritableSignal<GitSyncDialogRequest | null>,
  ) {}

  private syncOps: Promise<GitSyncActionOps> | null = null;

  /** Handlers of the groups 3 to 7, loaded on their first use (a chunk of their own). */
  private sync(): Promise<GitSyncActionOps> {
    this.syncOps ??= import('./workbench-git-sync-actions.ops').then(
      (m) => new m.GitSyncActionOps(this.wb, this.i18n, this.syncRequest),
    );
    const loaded = this.syncOps;
    loaded.catch(() => {
      if (this.syncOps === loaded) {
        this.syncOps = null;
      }
    });
    return loaded;
  }

  /** Runs a command of the groups 3 to 7 for a file, folder or project root. */
  async gitCommand(
    command: string | undefined,
    target: GitActionTarget,
    lines?: GitLineRange,
  ): Promise<void> {
    if (!GIT_CONTEXT_MENU_SYNC_COMMANDS.includes(command as GitContextMenuSyncCommand)) {
      this.wb.lastRunMessage.set('Unsupported Git action');
      return;
    }
    const root = this.repoRootOf(target.path);
    const context = this.wb.explorerService.gitContextFor(target.path);
    const ops = await this.sync();
    await ops.run(
      command as GitContextMenuSyncCommand,
      {
        root,
        rel: context.relativePath || (toRelativeRepoPath(target.path, root) ?? ''),
        isDir: target.isDir || context.isRepoRoot,
        path: target.path,
        isGitRepo: context.isGitRepo,
      },
      lines,
    );
  }

  /** A command of the groups 3 to 7 from the keymap, the main menu or the command palette. */
  gitCommandCurrent(command: GitContextMenuSyncCommand): Promise<void> {
    // Push, Pull, Stash & Co. act on the repository; only the web links point at a path.
    const pathScoped = command === 'openOnHosting' || command === 'copyHostingLink';
    if (pathScoped && this.revisionTabIsTarget()) {
      this.reportRevisionTab();
      return Promise.resolve();
    }
    const target = (pathScoped ? this.currentTarget() : null) ?? this.rootTarget();
    const activePath = this.wb.computed.activeFileDisplayPath();
    const isActiveFile = !target.isDir && !!activePath && sameFsPath(activePath, target.path);
    const range = isActiveFile ? this.wb.editorRef()?.getActiveSelectionLineRange() : null;
    return this.gitCommand(command, target, range ?? undefined);
  }

  /** `Update Project` (pull with rebase) for the active project. */
  async updateProject(): Promise<void> {
    await (await this.sync()).updateProject(this.wb.computed.activeProjectRoot());
  }

  /** Toast and refresh after a sync dialog finished. */
  async onSyncCompleted(
    request: GitSyncDialogRequest | null,
    ev: GitSyncCompletedEvent,
  ): Promise<void> {
    await (await this.sync()).onSyncCompleted(request, ev);
  }

  /** Toast and status update after an In-IDE PR/MR was created. */
  async onPullRequestCreated(ev: HostingCreatedPullRequest): Promise<void> {
    (await this.sync()).onPullRequestCreated(ev);
  }

  /**
   * Attached projects other than the active one get their own working tree in the explorer
   * (folder colors, Git menu state). Branch label and tab colors stay with the active project.
   */
  async refreshAttachedRoots(activeRoot: string): Promise<void> {
    for (const project of this.wb.explorerService.openProjects()) {
      const root = project.rootPath;
      if (!root || root === activeRoot) {
        continue;
      }
      try {
        const status = await this.wb.gitBackend.getStatus(root);
        this.wb.explorerService.setWorkingTreeFiles(root, status.files);
        void this.wb.git.refreshRepoFacts(root);
      } catch (err: unknown) {
        if (/not a git repository/i.test(err instanceof Error ? err.message : String(err))) {
          this.wb.explorerService.clearWorkingTree(root);
          this.wb.explorerService.setRepoFacts(root, null);
        }
      }
    }
  }

  /** `git.add` from the keymap or the command palette. */
  addCurrent(): Promise<void> | void {
    if (this.revisionTabIsTarget()) {
      return this.reportRevisionTab();
    }
    const target = this.currentTarget();
    if (target) {
      return this.addPath(target);
    }
    this.wb.toastService.show(this.i18n.t('git.toast.noTarget'), { severity: 'info' });
  }

  /** `git.showDiff` from the keymap (Project Explorer context). */
  showDiffCurrent(): void {
    if (this.revisionTabIsTarget()) {
      return this.reportRevisionTab();
    }
    const target = this.currentTarget();
    if (target) {
      this.showDiff(target);
    }
  }

  /** `git.rollback` from the keymap: the current target, otherwise the whole repository. */
  rollbackCurrent(): Promise<void> | void {
    if (this.revisionTabIsTarget()) {
      return this.reportRevisionTab();
    }
    return this.requestRollback(this.currentTarget() ?? this.rootTarget());
  }

  /**
   * The keyboard is in the editor and its active tab has no file (a read-only revision tab or
   * another pathless buffer): file actions must not fall back to the repository silently.
   */
  private revisionTabIsTarget(): boolean {
    const buffer = this.wb.activeEditorBuffer();
    return !!buffer && !buffer.path && this.wb.keyboardDispatcher.activeContext() !== 'projectTree';
  }

  private reportRevisionTab(): void {
    this.wb.toastService.show(this.i18n.t('git.toast.revisionTabTarget'), { severity: 'info' });
  }

  /** `git.blame` from the keymap: toggles inline blame for the active editor. */
  toggleInlineBlame(): void {
    this.wb.git.onShowInlineBlameChange(!this.inlineBlameEnabled());
  }

  /** `git.compareWithRevision` / `git.compareWithBranchOrTag` from the keymap or the palette. */
  compareCurrent(kind: 'revision' | 'branchTag'): void {
    if (this.revisionTabIsTarget()) {
      return this.reportRevisionTab();
    }
    this.requestCompare(kind, this.currentTarget() ?? this.rootTarget());
  }

  /** `git.showCurrentRevision` from the keymap or the palette. */
  showCurrentRevisionCurrent(): Promise<void> | void {
    if (this.revisionTabIsTarget()) {
      return this.reportRevisionTab();
    }
    const target = this.currentTarget();
    if (target && !target.isDir) {
      return this.showCurrentRevision(target);
    }
    this.wb.toastService.show(this.i18n.t('git.toast.noFileTarget'), { severity: 'info' });
  }

  /** Runs one Git entry of the Project Explorer menu. */
  explorerAction(event: ProjectExplorerActionEvent): Promise<void> | void {
    const target: GitActionTarget = {
      path: event.node.path,
      isDir: event.node.isDir,
      name: event.node.name,
    };
    switch (event.kind) {
      case 'gitAdd':
        return this.addPath(target);
      case 'gitCommit':
        return this.commitPath(target);
      case 'gitShowDiff':
        return this.showDiff(target);
      case 'gitHistory':
        return this.showHistory(target);
      case 'gitRollback':
        return this.requestRollback(target);
      case 'gitCompareWithRevision':
        return this.requestCompare('revision', target);
      case 'gitCompareWithBranch':
        return this.requestCompare('branchTag', target);
      case 'gitShowCurrentRevision':
        return this.showCurrentRevision(target);
      case 'gitBlame':
        return this.annotateFile(target);
      case 'gitCommand':
        return this.gitCommand(event.payload, target);
      case 'gitRemoveFromGitignore':
        this.wb.actions.onEditorTabAction({
          action: 'removeFromIgnoreFile',
          bufferId: '',
          title: target.name,
          path: target.path,
          payload: '.gitignore',
        });
        return;
      default:
        this.wb.lastRunMessage.set('Unsupported Git action');
        return;
    }
  }

  /** Runs one Git entry of the tab or editor menu. */
  tabAction(ev: EditorTabActionEvent, filePath: string): Promise<void> | void {
    const target: GitActionTarget = { path: filePath, isDir: false, name: ev.title };
    switch (ev.action) {
      case 'gitAdd':
        return this.addPath(target);
      case 'gitCommitFile':
        return this.commitPath(target);
      case 'gitShowDiff':
        return this.showDiff(target);
      case 'gitShowHistory':
        return this.showHistory(target);
      case 'gitShowHistorySelection':
        return this.showHistory(
          target,
          ev.selectionStartLine && ev.selectionEndLine
            ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
            : undefined,
        );
      case 'gitRollback':
        return this.requestRollback(target);
      case 'gitCompareWithRevision':
        return this.requestCompare('revision', target);
      case 'gitCompareWithBranch':
        return this.requestCompare('branchTag', target);
      case 'gitShowCurrentRevision':
        return this.showCurrentRevision(target);
      case 'gitCommand':
        return this.gitCommand(
          ev.payload,
          target,
          ev.selectionStartLine && ev.selectionEndLine
            ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
            : undefined,
        );
      case 'gitAnnotateBlame':
        // The editor already switched its own inline blame (`showInlineBlameChange`).
        this.wb.lastRunMessage.set(`Git blame: ${ev.title}`);
        return;
      default:
        this.wb.lastRunMessage.set('Unsupported Git action');
        return;
    }
  }

  /** `git add` for a file, a folder or the repository root. */
  async addPath(target: GitActionTarget): Promise<void> {
    const resolved = this.resolve(target, true);
    if (!resolved) {
      return;
    }
    const { root, rel, label } = resolved;
    try {
      const backend = this.wb.gitBackend;
      let added = 0;
      if (backend.stagePaths) {
        added = await backend.stagePaths(root, [rel || '.']);
      } else {
        const pending = (await backend.getStatus(root)).files.filter(
          (file) => file.unstaged && isWithinGitPath(file.path, rel),
        );
        for (const file of pending) {
          await backend.stageFile(root, file.path);
        }
        added = pending.length;
      }
      await this.afterWorkingTreeChange(root);
      if (added === 0) {
        this.wb.toastService.show(this.i18n.t('git.toast.nothingToAdd', { path: label }), {
          severity: 'info',
        });
        return;
      }
      this.wb.toastService.show(this.i18n.t('git.toast.added', { path: label }), {
        detail: this.i18n.t('git.toast.addedDetail', { count: added }),
        severity: 'success',
      });
    } catch (err: unknown) {
      this.wb.toastService.show(this.i18n.t('git.toast.addFailed', { path: label }), {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  /** Opens the commit view narrowed to the file or folder. */
  commitPath(target: GitActionTarget): void {
    const resolved = this.resolve(target, true);
    if (!resolved || !this.requireActiveProject(resolved)) {
      return;
    }
    this.wb.git.openGitSection('commit', false, (git) =>
      git.openCommitForPath(resolved.rel, resolved.isDir),
    );
    this.wb.lastRunMessage.set(`Git commit: ${resolved.label}`);
  }

  /** File: side-by-side diff against HEAD. Folder or root: the changes list of that folder. */
  showDiff(target: GitActionTarget): void {
    const resolved = this.resolve(target);
    if (!resolved || !this.requireActiveProject(resolved)) {
      return;
    }
    if (!resolved.isDir) {
      void this.wb.git.compareFileWithHead(resolved.path);
      return;
    }
    this.wb.git.openGitSection('commit', false, (git) =>
      git.openChangesForPath(resolved.rel, true),
    );
    this.wb.lastRunMessage.set(`Git changes: ${resolved.label}`);
  }

  showHistory(
    target: GitActionTarget,
    range?: { readonly startLine: number; readonly endLine: number },
  ): void {
    const resolved = this.resolve(target);
    if (!resolved || !this.requireActiveProject(resolved)) {
      return;
    }
    this.wb.git.openGitSection('log', false, (git) =>
      git.openFileHistory(resolved.rel || '.', range),
    );
    this.wb.lastRunMessage.set(`Git History: ${resolved.label}`);
  }

  /** Explorer entry: opens the file if necessary and switches inline blame on. */
  async annotateFile(target: GitActionTarget): Promise<void> {
    if (target.isDir || !this.resolve(target)) {
      return;
    }
    await this.wb.openFileInEditor(target.path);
    this.wb.git.onShowInlineBlameChange(true);
    await this.wb.git.refreshActiveEditorVcsOverlays(target.path, true);
  }

  /** Collects the affected files from a fresh status and opens the rollback dialog. */
  async requestRollback(target: GitActionTarget): Promise<void> {
    const resolved = this.resolve(target, true);
    if (!resolved) {
      return;
    }
    const { root, rel, label } = resolved;
    try {
      const status = await this.wb.gitBackend.getStatus(root);
      this.applyStatus(root, status);
      const files = status.files.filter((file) => isWithinGitPath(file.path, rel));
      if (files.length === 0) {
        this.wb.toastService.show(this.i18n.t('git.toast.nothingToRollback', { path: label }), {
          severity: 'info',
        });
        return;
      }
      this.rollbackRequest.set({
        repoPath: root,
        scopeKind: !rel ? 'repository' : resolved.isDir ? 'directory' : 'file',
        scopeLabel: rel ? target.name : '',
        files,
      });
    } catch (err: unknown) {
      this.wb.toastService.show(this.i18n.t('git.toast.rollbackFailed'), {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  /** Called by the rollback dialog after the backend finished. */
  async onRollbackCompleted(
    ev: GitRollbackCompletedEvent,
    request: GitRollbackRequest | null,
  ): Promise<void> {
    const root = request?.repoPath ?? this.wb.computed.activeProjectRoot();
    const { revertedFiles, unstagedFiles, deletedUntracked } = ev.result;
    const touched = [...new Set([...revertedFiles, ...unstagedFiles, ...deletedUntracked])];
    await this.wb.projFiles.syncOpenFilesWithDisk(touched.map((rel) => resolvePath(root, rel)));
    await this.afterWorkingTreeChange(root);
    this.wb.toastService.show(
      this.i18n.t('git.toast.rolledBack', { count: revertedFiles.length + unstagedFiles.length }),
      {
        detail:
          deletedUntracked.length > 0
            ? this.i18n.t('git.toast.rolledBackDeleted', { count: deletedUntracked.length })
            : undefined,
        severity: 'success',
      },
    );
  }

  /** Opens the revision picker or the branch and tag picker for a file, folder or the root. */
  requestCompare(kind: 'revision' | 'branchTag', target: GitActionTarget): void {
    const resolved = this.resolve(target, true);
    if (!resolved) {
      return;
    }
    this.compareRequest.set({
      kind,
      repoPath: resolved.root,
      relPath: resolved.rel,
      isDir: resolved.isDir,
      label: resolved.label,
    });
  }

  /**
   * A compare dialog reported its result. A picked revision or ref opens the side-by-side diff
   * of a file or the directory diff of a folder; a file of the directory diff goes to the
   * compare panel.
   */
  async onCompareResult(
    request: GitCompareRequest | null,
    result: GitCompareResult,
  ): Promise<void> {
    if (!request) {
      return;
    }
    const { repoPath, relPath, label } = request;
    if (result.kind === 'file') {
      await this.openRefDiffInComparePanel(repoPath, result.pair.path, result.pair);
      return;
    }
    if (request.kind === 'directoryDiff') {
      return;
    }
    const { refName, refLabel } = result;
    if (request.isDir) {
      this.compareRequest.set({
        kind: 'directoryDiff',
        repoPath,
        relPath,
        label,
        refName,
        refLabel,
      });
      return;
    }
    await this.openRefFileDiff(repoPath, relPath, refName, refLabel);
  }

  /**
   * `Show Current Revision`: opens the `HEAD` content of a file in a locked read-only tab. The
   * working copy and an open buffer of the file are left alone.
   */
  async showCurrentRevision(target: GitActionTarget): Promise<void> {
    const resolved = this.resolve(target, true);
    if (!resolved || resolved.isDir) {
      return;
    }
    const name = basenameOf(resolved.rel);
    try {
      const editor = this.wb.editorRef();
      if (!editor) {
        throw new Error('The editor is not available.');
      }
      const revision = await this.wb.gitBackend.readFileAtRevision(
        resolved.root,
        'HEAD',
        resolved.rel,
      );
      if (revision.isBinary) {
        this.wb.toastService.show(this.i18n.t('git.toast.binaryRevision'), {
          detail: name,
          severity: 'info',
        });
        return;
      }
      const rev = `HEAD:${revision.resolvedShortHash}`;
      const title = `${name} (${rev})`;
      await editor.openReadOnlySnapshot({
        title,
        text: revision.content,
        language: detectLanguageFromPath(name, revision.content.split('\n', 1)[0]),
        hint: this.i18n.t('git.revision.readOnlyHint', { name: resolved.rel, rev }),
      });
      this.wb.activeEditorWorkspacePanel.set(null);
      this.wb.lastRunMessage.set(`Git revision: ${title}`);
    } catch (err: unknown) {
      if ((err as { readonly code?: unknown } | null)?.code === 'notFound') {
        this.wb.toastService.show(this.i18n.t('git.toast.notInHead', { name }), {
          severity: 'info',
        });
        return;
      }
      this.wb.toastService.show(this.i18n.t('git.toast.revisionFailed', { name }), {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  /**
   * Side-by-side diff of one file: `refName` on the left, the local file (editable) on the
   * right. Tells the user when both sides are identical or the file does not exist in the ref.
   */
  private async openRefFileDiff(
    root: string,
    rel: string,
    refName: string,
    refLabel: string,
  ): Promise<void> {
    const name = basenameOf(rel);
    try {
      const backend = this.wb.gitBackend;
      if (!backend.getFileRevisionsDiff) {
        throw new Error(this.i18n.t('git.toast.revisionUnsupported'));
      }
      const [pair, changes] = await Promise.all([
        backend.getFileRevisionsDiff(root, rel, { commitHash: refName, compareWithLocal: true }),
        backend.diffPathAgainstRev(root, refName, rel, true),
      ]);
      await this.openRefDiffInComparePanel(root, rel, {
        ...pair,
        leftLabel: `${refLabel}: ${name}`,
        rightLabel: this.i18n.t('git.compare.localLabel', { name }),
      });
      const change = changes.find((entry) => entry.path === rel);
      if (!change) {
        this.wb.toastService.show(
          this.i18n.t('git.toast.identicalToRef', { name, ref: refLabel }),
          {
            severity: 'info',
          },
        );
      } else if (change?.status === 'added' || change?.status === 'untracked') {
        this.wb.toastService.show(this.i18n.t('git.toast.missingInRef', { name, ref: refLabel }), {
          severity: 'info',
        });
      }
    } catch (err: unknown) {
      this.wb.toastService.show(this.i18n.t('git.toast.compareFailed', { name, ref: refLabel }), {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  private async openRefDiffInComparePanel(
    root: string,
    rel: string,
    pair: {
      readonly leftLabel: string;
      readonly rightLabel: string;
      readonly leftContent: string;
      readonly rightContent: string;
    },
  ): Promise<void> {
    const localPath = resolvePath(root, rel);
    this.wb.git.openCustomDiff({
      leftLabel: pair.leftLabel,
      rightLabel: pair.rightLabel,
      leftContent: pair.leftContent,
      rightContent: pair.rightContent,
      rightPath: localPath,
      mode: 'sideBySide',
    });
    this.wb.lastRunMessage.set(`${pair.leftLabel} <> ${pair.rightLabel}`);
    // The local side is the file on disk. With unsaved edits in the editor the two differ, and
    // the user has to know which one the comparison shows.
    const buffers = (await this.wb.editorRef()?.getOpenBuffersSnapshot()) ?? [];
    const unsaved = buffers.some(
      (buffer) => buffer.dirty && !!buffer.path && sameFsPath(buffer.path, localPath),
    );
    if (unsaved) {
      this.wb.toastService.show(
        this.i18n.t('git.toast.compareUnsaved', { name: basenameOf(rel) }),
        { severity: 'warning' },
      );
    }
  }

  private inlineBlameEnabled(): boolean {
    return this.wb.settingsStore.committed().versionControl.showInlineBlame;
  }

  private rootTarget(): GitActionTarget {
    const root = this.wb.computed.activeProjectRoot();
    return { path: root, isDir: true, name: basenameOf(root) };
  }

  /** Selected explorer row while the project tree has the keyboard, otherwise the active file. */
  private currentTarget(): GitActionTarget | null {
    const selectedPath = this.wb.explorerService.selectedPath();
    const row = selectedPath
      ? this.wb.explorerService.visibleRows().find((r) => r.node.path === selectedPath)
      : undefined;
    const fromRow = row
      ? { path: row.node.path, isDir: row.node.isDir, name: row.node.name }
      : null;
    if (fromRow && this.wb.keyboardDispatcher.activeContext() === 'projectTree') {
      return fromRow;
    }
    // A pathless buffer (read-only revision tab) has only a title, never a file to act on.
    const activeBuffer = this.wb.activeEditorBuffer();
    const activePath = activeBuffer ? activeBuffer.path : this.wb.computed.activeFileDisplayPath();
    if (activePath) {
      return { path: activePath, isDir: false, name: this.wb.computed.activeFileDisplayName() };
    }
    return fromRow;
  }

  /**
   * Resolves the repository of a target. Commands that change the repository pass
   * `requireRepo`: outside a known Git repository they are reported and skipped. Read-only views
   * (diff, history, blame) proceed and let the backend answer.
   */
  private resolve(target: GitActionTarget, requireRepo = false): ResolvedTarget | null {
    const context = this.wb.explorerService.gitContextFor(target.path);
    const root = this.repoRootOf(target.path);
    if (!root || (requireRepo && !context.isGitRepo)) {
      this.wb.toastService.show(this.i18n.t('git.toast.notARepo'), { severity: 'info' });
      return null;
    }
    const rel = context.relativePath || (toRelativeRepoPath(target.path, root) ?? '');
    const isDir = target.isDir || context.isRepoRoot;
    return {
      root,
      context,
      rel,
      isDir,
      path: target.path,
      label: rel ? (isDir ? `${rel}/` : rel) : basenameOf(root),
    };
  }

  private repoRootOf(path: string): string {
    const norm = path.replace(/\\/g, '/');
    const owner = this.wb.explorerService.openProjects().find((project) => {
      const root = project.rootPath.replace(/\\/g, '/').replace(/\/+$/, '');
      return norm === root || norm.startsWith(`${root}/`);
    });
    return owner?.rootPath ?? this.wb.computed.activeProjectRoot();
  }

  /**
   * Branch label, tab colors and changed-file list belong to the active project. A status of
   * another (attached) root only updates that root's working tree in the explorer.
   */
  private applyStatus(root: string, status: GitStatusSummary): void {
    if (root === this.wb.computed.activeProjectRoot()) {
      this.wb.git.applyGitStatusSummary(root, status);
    } else {
      this.wb.explorerService.setWorkingTreeFiles(root, status.files);
    }
  }

  /**
   * The Git tool window and the compare view are bound to the active project. For a path of
   * another attached project they would show the wrong repository, so the user is told to
   * switch instead.
   */
  private requireActiveProject(resolved: ResolvedTarget): boolean {
    if (resolved.root === this.wb.computed.activeProjectRoot()) {
      return true;
    }
    this.wb.toastService.show(
      this.i18n.t('git.toast.otherProject', { name: basenameOf(resolved.root) }),
      { severity: 'info' },
    );
    return false;
  }

  /** Refreshes explorer status, editor gutter/blame overlays and the Git tool window. */
  private async afterWorkingTreeChange(root: string): Promise<void> {
    try {
      this.applyStatus(root, await this.wb.gitBackend.getStatus(root));
    } catch {
      this.wb.git.scheduleGitStatusRefresh(0);
    }
    await this.wb.git.refreshActiveEditorVcsOverlays(
      this.wb.activeEditorBuffer()?.path ?? null,
      this.inlineBlameEnabled(),
    );
    void this.wb.gitBrowserRef()?.reloadStatus();
    void this.wb.commitSidebarRef()?.reloadStatus();
  }
}
