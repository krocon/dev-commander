import type { GitRollbackCompletedEvent } from '@dev-commander/git-browser';
import type { GitStatusSummary } from '@dev-commander/git-browser/backend';
import { GitPathContext, ProjectExplorerActionEvent } from '@dev-commander/ide-workbench/tokens';
import { EditorTabActionEvent } from '@dev-commander/super-editor/core';
import { I18nService } from '@dev-commander/ui-kit';
import { WritableSignal } from '@angular/core';
import type { GitActionTarget, GitRollbackRequest } from './workbench-git-context-actions.service';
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
  ) {}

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
      } catch (err: unknown) {
        if (/not a git repository/i.test(err instanceof Error ? err.message : String(err))) {
          this.wb.explorerService.clearWorkingTree(root);
        }
      }
    }
  }

  /** `git.add` from the keymap or the command palette. */
  addCurrent(): Promise<void> | void {
    const target = this.currentTarget();
    if (target) {
      return this.addPath(target);
    }
    this.wb.toastService.show(this.i18n.t('git.toast.noTarget'), { severity: 'info' });
  }

  /** `git.showDiff` from the keymap (Project Explorer context). */
  showDiffCurrent(): void {
    const target = this.currentTarget();
    if (target) {
      this.showDiff(target);
    }
  }

  /** `git.rollback` from the keymap: the current target, otherwise the whole repository. */
  rollbackCurrent(): Promise<void> {
    return this.requestRollback(this.currentTarget() ?? this.rootTarget());
  }

  /** `git.blame` from the keymap: toggles inline blame for the active editor. */
  toggleInlineBlame(): void {
    this.wb.git.onShowInlineBlameChange(!this.inlineBlameEnabled());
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
      case 'gitBlame':
        return this.annotateFile(target);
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
    const activePath = this.wb.computed.activeFileDisplayPath();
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
  }
}
