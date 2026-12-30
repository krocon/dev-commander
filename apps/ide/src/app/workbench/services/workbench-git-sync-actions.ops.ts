import type {
  GitRemoteWebLink,
  HostingCreatedPullRequest,
} from '@dev-commander/git-browser/backend';
import { errorText, runOnWorkingCopy } from '@dev-commander/git-browser';
import { ClipboardUnavailableError } from '@dev-commander/tauri-adapters/clipboard';
import type { GitSyncCompletedEvent } from '@dev-commander/git-browser';
import { sameFsPath } from '@dev-commander/ide-workbench/tokens';
import { GitContextMenuSyncCommand, I18nService } from '@dev-commander/ui-kit';
import { WritableSignal } from '@angular/core';
import type { GitSyncDialogRequest } from './workbench-git-context-actions.service';
import { WorkbenchGitWorkingCopy } from './workbench-git-working-copy';
import { WorkbenchHost } from './workbench-host.token';
import { basenameOf } from './workbench-helpers';

/** A path a sync command was started for, already resolved to its repository. */
export interface GitSyncTarget {
  /** Project root the repository commands run in. */
  readonly root: string;
  /** Path relative to `root`; empty for the root itself. */
  readonly rel: string;
  readonly isDir: boolean;
  /** Absolute path of the file or folder. */
  readonly path: string;
  readonly isGitRepo: boolean;
}

/** 1-based line range of an editor selection (hosting links). */
export interface GitLineRange {
  readonly startLine: number;
  readonly endLine: number;
}

/** Actions behind the existing Git tool window flows, keyed by menu command. */
const DELEGATED_ACTIONS: Partial<Record<GitContextMenuSyncCommand, string>> = {
  merge: 'git.merge',
  branches: 'git.branches',
  newBranch: 'git.newBranch',
  newTag: 'git.newTag',
  resetHead: 'git.resetHead',
  manageRemotes: 'git.manageRemotes',
};

const DIALOG_KINDS: Partial<Record<GitContextMenuSyncCommand, GitSyncDialogRequest['kind']>> = {
  push: 'push',
  pull: 'pull',
  rebase: 'rebase',
  stash: 'stash',
  unstash: 'unstash',
};

const TOAST_KEYS: Readonly<Record<GitSyncCompletedEvent['kind'], string>> = {
  push: 'git.toast.pushed',
  pull: 'git.toast.pulled',
  update: 'git.toast.updated',
  reset: 'git.toast.reset',
  rebase: 'git.toast.rebased',
  stash: 'git.toast.stashed',
  apply: 'git.toast.stashApplied',
  pop: 'git.toast.stashPopped',
  drop: 'git.toast.stashDropped',
};

/** `owner/repo/compare/<branch>` (GitHub) or the new merge request page (GitLab). */
export function pullRequestUrl(link: GitRemoteWebLink, branch: string): string {
  if (link.provider === 'gitLab') {
    return `${link.repoUrl}/-/merge_requests/new?merge_request%5Bsource_branch%5D=${encodeURIComponent(branch)}`;
  }
  const path = branch
    .split('/')
    .filter(Boolean)
    .map((segment) => encodeURIComponent(segment))
    .join('/');
  return `${link.repoUrl}/compare/${path}?expand=1`;
}

/**
 * Handlers of the `Git >` groups 3 to 7 (Push, Pull, Fetch, Merge, Rebase, branches, Stash,
 * Unstash, GitHub/GitLab, remotes, Clone) and of their keymap actions. Loaded on first use by
 * `GitContextActionOps`, so none of it is part of the start bundle.
 */
export class GitSyncActionOps {
  readonly workingCopy: WorkbenchGitWorkingCopy;

  constructor(
    private readonly wb: WorkbenchHost,
    private readonly i18n: I18nService,
    private readonly syncRequest: WritableSignal<GitSyncDialogRequest | null>,
  ) {
    this.workingCopy = new WorkbenchGitWorkingCopy(wb, i18n);
  }

  run(
    command: GitContextMenuSyncCommand,
    target: GitSyncTarget,
    lines?: GitLineRange,
  ): Promise<void> | void {
    if (command === 'clone') {
      return void this.wb.actionCatalog.execute('git.clone');
    }
    if (command === 'createGist') {
      return this.createGist(target);
    }
    if (!target.isGitRepo) {
      this.wb.toastService.show(this.i18n.t('git.toast.notARepo'), { severity: 'info' });
      return;
    }
    const dialog = DIALOG_KINDS[command];
    if (dialog) {
      return this.openDialog(dialog, target.root);
    }
    const delegated = DELEGATED_ACTIONS[command];
    if (delegated) {
      return this.delegate(command, delegated, target.root);
    }
    switch (command) {
      case 'fetch':
        return this.fetch(target.root);
      case 'openOnHosting':
        return this.openOnHosting(target, lines);
      case 'copyHostingLink':
        return this.copyHostingLink(target, lines);
      case 'createPullRequest':
        return this.createPullRequest(target);
      case 'viewPullRequests':
        if (this.requireActiveProject(target.root)) {
          this.wb.git.openGitSection('prs');
        }
        return;
      default:
        return;
    }
  }

  /**
   * Opens a sync dialog. Palette, keymap and native menu bypass the disabled rules of the
   * context menu, so the states the menu disables are checked here as well (Checklist E20).
   */
  private async openDialog(kind: GitSyncDialogRequest['kind'], root: string): Promise<void> {
    const info = (key: string): void => {
      this.wb.toastService.show(this.i18n.t(key), { severity: 'info' });
    };
    if (kind === 'stash') {
      if (!this.wb.explorerService.gitContextFor(root).repo.hasCommits) {
        return info('git.stash.noInitialCommit');
      }
      const [status, unsaved] = await Promise.all([
        this.wb.gitBackend.getStatus(root),
        this.workingCopy.unsavedFiles(root),
      ]);
      if (status.files.length === 0 && unsaved.length === 0) {
        return info('git.stash.nothingToStash');
      }
    }
    if (kind === 'unstash' && (await this.wb.gitBackend.stashList(root)).length === 0) {
      return info('git.toast.stashEmpty');
    }
    this.syncRequest.set({ kind, repoPath: root });
  }

  /**
   * Merge and Reset HEAD run in the Git tool window dialogs; while Git is stopped in another
   * operation they would fail or make it worse, so the operation is shown instead (E24).
   */
  private async delegate(
    command: GitContextMenuSyncCommand,
    actionId: string,
    root: string,
  ): Promise<void> {
    if (!this.requireActiveProject(root)) {
      return;
    }
    if ((command === 'merge' || command === 'resetHead') && (await this.showOperation(root))) {
      return;
    }
    void this.wb.actionCatalog.execute(actionId);
  }

  /** Opens the operation dialog when Git is stopped in a merge, rebase, ...; true if so. */
  private async showOperation(root: string): Promise<boolean> {
    const operation = await this.wb.gitBackend
      .repoContextSummary(root)
      .then((summary) => summary.operationInProgress ?? null)
      .catch(() => null);
    if (operation) {
      this.syncRequest.set({ kind: 'operation', repoPath: root, operation });
    }
    return !!operation;
  }

  /** A sync dialog finished: toast with Git's output, then status and menu facts. */
  async onSyncCompleted(request: GitSyncDialogRequest | null, ev: GitSyncCompletedEvent) {
    this.wb.toastService.show(this.i18n.t(TOAST_KEYS[ev.kind], { target: ev.target }), {
      detail: ev.output || undefined,
      severity: 'success',
    });
    this.wb.lastRunMessage.set(this.i18n.t(TOAST_KEYS[ev.kind], { target: ev.target }));
    if (request) {
      await this.workingCopy.refreshRepository(request.repoPath);
    }
  }

  /** `Git > Fetch`: all remotes with `--prune`; no dialog, like WebStorm. */
  async fetch(root: string): Promise<void> {
    try {
      if ((await this.wb.gitBackend.listRemotes(root)).length === 0) {
        this.wb.toastService.show(this.i18n.t('git.toast.noRemote'), { severity: 'info' });
        return;
      }
      const out = (await this.wb.gitBackend.fetch?.(root, undefined, true)) ?? '';
      this.wb.toastService.show(this.i18n.t('git.toast.fetched'), {
        detail: out || undefined,
        severity: 'success',
      });
    } catch (err: unknown) {
      this.wb.toastService.show(this.i18n.t('git.toast.fetchFailed'), {
        detail: errorText(err),
        severity: 'error',
      });
    }
    await this.workingCopy.refreshRepository(root);
  }

  /**
   * `Update Project`: the dialog, or after "Don't show again" a pull with the stored method. A
   * branch without upstream always gets the dialog, which explains it and leads to `Pull...`.
   */
  async updateProject(root: string): Promise<void> {
    const pull = this.wb.gitBackend.pull?.bind(this.wb.gitBackend);
    if (!root || !pull) {
      return;
    }
    if (!this.wb.explorerService.gitContextFor(root).isGitRepo) {
      this.wb.toastService.show(this.i18n.t('git.toast.notARepo'), { severity: 'info' });
      return;
    }
    if (await this.showOperation(root)) {
      return;
    }
    const { showUpdateProjectDialog, updateProjectMethod } =
      this.wb.settingsStore.committed().versionControl;
    const upstream = showUpdateProjectDialog ? null : await this.upstreamLabel(root);
    if (!upstream) {
      this.syncRequest.set({ kind: 'update', repoPath: root });
      return;
    }
    try {
      const out = await runOnWorkingCopy(this.workingCopy, root, () =>
        pull(root, { rebase: updateProjectMethod === 'rebase' }),
      );
      this.wb.toastService.show(this.i18n.t('git.toast.updated', { target: upstream }), {
        detail: out || undefined,
        severity: 'success',
      });
    } catch (err: unknown) {
      // A rebase stopped part way (conflict, signature, foreign lock) is shown with Abort.
      const stopped = await this.showOperation(root);
      const conflicts =
        stopped || (await this.wb.gitBackend.getStatus(root).catch(() => null))?.hasConflicts;
      this.wb.toastService.show(
        this.i18n.t(conflicts ? 'git.toast.updateConflicts' : 'git.toast.updateFailed'),
        { detail: errorText(err), severity: 'error' },
      );
      if (conflicts && !stopped) {
        this.wb.git.openGitSection('commit');
      }
    }
  }

  /** `origin/main`, or `null` when the checked out branch has no (readable) upstream. */
  private async upstreamLabel(root: string): Promise<string | null> {
    const preview = await this.wb.gitBackend.pushPreview(root, { limit: 0 }).catch(() => null);
    return preview?.hasUpstream ? `${preview.remote}/${preview.remoteBranch}` : null;
  }

  private buildLink(target: GitSyncTarget, preferCommitSha: boolean, lines?: GitLineRange) {
    return this.wb.gitBackend.buildRemoteWebUrl(target.root, {
      relPath: target.rel || null,
      isDir: target.isDir,
      startLine: target.isDir ? null : (lines?.startLine ?? null),
      endLine: target.isDir ? null : (lines?.endLine ?? null),
      preferCommitSha,
    });
  }

  private linkFailed(err: unknown): void {
    this.wb.toastService.show(this.i18n.t('git.toast.linkFailed'), {
      detail: errorText(err),
      severity: 'error',
    });
  }

  async openOnHosting(target: GitSyncTarget, lines?: GitLineRange): Promise<void> {
    let link: GitRemoteWebLink;
    try {
      link = await this.buildLink(target, false, lines);
    } catch (err: unknown) {
      return this.linkFailed(err);
    }
    await this.wb.openExternalUrl(link.url);
  }

  async copyHostingLink(target: GitSyncTarget, lines?: GitLineRange): Promise<void> {
    let link: GitRemoteWebLink;
    try {
      link = await this.buildLink(target, true, lines);
    } catch (err: unknown) {
      return this.linkFailed(err);
    }
    try {
      await this.wb.backend.writeClipboardText(link.url);
      this.wb.toastService.show(this.i18n.t('git.toast.linkCopied'), {
        detail: link.url,
        severity: 'success',
      });
      this.wb.lastRunMessage.set(`Copied ${link.url}`);
    } catch (err: unknown) {
      // Never a silent success: the link is shown so it can still be copied by hand.
      const reason =
        err instanceof ClipboardUnavailableError
          ? this.i18n.t('git.toast.clipboardUnavailable')
          : errorText(err);
      this.wb.toastService.show(this.i18n.t('git.toast.copyFailed', { reason }), {
        detail: link.url,
        severity: 'error',
      });
    }
  }

  async createPullRequest(target: GitSyncTarget): Promise<void> {
    if (this.wb.gitBackend.prepareHostingPullRequest) {
      try {
        const prContext = await this.wb.gitBackend.prepareHostingPullRequest(target.root);
        if (prContext && prContext.accounts.length > 0) {
          this.syncRequest.set({
            kind: 'createPullRequest',
            repoPath: target.root,
            prContext,
          });
          return;
        }
      } catch {
        // Fall through to `buildLink`: in local Restricted Mode `buildLink` fails closed via
        // `require_trusted_workspace`, while trusted Remote Workspaces cleanly open the provider
        // compare URL in the system browser.
      }
    }
    let link: GitRemoteWebLink;
    try {
      link = await this.buildLink({ ...target, rel: '', isDir: true }, false);
    } catch (err: unknown) {
      return this.linkFailed(err);
    }
    if (!link.upstreamBranch) {
      this.wb.toastService.show(this.i18n.t('git.toast.pushBranchFirst'), { severity: 'info' });
      return;
    }
    await this.wb.openExternalUrl(pullRequestUrl(link, link.upstreamBranch));
  }

  onPullRequestCreated(pr: HostingCreatedPullRequest): void {
    const key =
      pr.provider === 'gitlab'
        ? 'git.prCreate.toastCreated.gitlab'
        : 'git.prCreate.toastCreated.github';
    const message = this.i18n.t(key, { number: pr.number });
    this.wb.toastService.show(message, {
      detail: pr.title || undefined,
      severity: 'success',
    });
    this.wb.lastRunMessage.set(message);
  }

  /** Opens the existing Create Gist dialog with the file's (editor or disk) content. */
  async createGist(target: GitSyncTarget): Promise<void> {
    if (target.isDir) {
      return;
    }
    const name = basenameOf(target.path);
    const active = this.wb.activeEditorBuffer();
    if (active?.path && sameFsPath(active.path, target.path)) {
      this.wb.git.openCreateGistModal(name, this.wb.activeBufferText());
      return;
    }
    try {
      this.wb.git.openCreateGistModal(name, await this.wb.backend.readTextFile(target.path));
    } catch (err: unknown) {
      this.wb.toastService.show(this.i18n.t('git.toast.gistReadFailed', { name }), {
        detail: errorText(err),
        severity: 'error',
      });
    }
  }

  private requireActiveProject(root: string): boolean {
    if (root === this.wb.computed.activeProjectRoot()) {
      return true;
    }
    this.wb.toastService.show(this.i18n.t('git.toast.otherProject', { name: basenameOf(root) }), {
      severity: 'info',
    });
    return false;
  }
}
