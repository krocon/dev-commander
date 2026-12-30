import type {
  GitRollbackCompletedEvent,
  GitRollbackScopeKind,
  GitSyncCompletedEvent,
} from '@dev-commander/git-browser';
import type {
  GitFileDiffPair,
  GitOperationKind,
  HostingCreatedPullRequest,
  HostingPullRequestContext,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import { ProjectExplorerActionEvent } from '@dev-commander/ide-workbench/tokens';
import { EditorGitContext, EditorTabActionEvent } from '@dev-commander/super-editor/core';
import {
  ActionCatalogService,
  GitContextMenuSyncCommand,
  I18nService,
} from '@dev-commander/ui-kit';
import { Injectable, inject, signal } from '@angular/core';
import type { GitContextActionOps } from './workbench-git-context-actions.ops';
import { WorkbenchHost } from './workbench-host.token';

/** A file, folder or repository root a Git context action is applied to (absolute path). */
export interface GitActionTarget {
  readonly path: string;
  readonly isDir: boolean;
  readonly name: string;
}

/** Everything the rollback dialog needs; `null` while the dialog is closed. */
export interface GitRollbackRequest {
  readonly repoPath: string;
  readonly scopeKind: GitRollbackScopeKind;
  readonly scopeLabel: string;
  readonly files: readonly WorkingTreeFile[];
}

/**
 * The open Git compare dialog (`null` while none is open): the revision picker, the branch and
 * tag picker, or the directory diff against the picked revision.
 */
export type GitCompareRequest =
  | {
      readonly kind: 'revision' | 'branchTag';
      readonly repoPath: string;
      /** Repository-relative file or folder; empty for the repository root. */
      readonly relPath: string;
      readonly isDir: boolean;
      /** Path as shown to the user. */
      readonly label: string;
    }
  | {
      readonly kind: 'directoryDiff';
      readonly repoPath: string;
      readonly relPath: string;
      readonly label: string;
      /** Revision, branch or tag as passed to Git. */
      readonly refName: string;
      /** Revision, branch or tag as shown to the user. */
      readonly refLabel: string;
    };

/** The open Push, Pull, Update Project, Rebase, Stash, Unstash, or In-IDE PR/MR dialog (`null` while closed). */
export interface GitSyncDialogRequest {
  /** `operation`: Git is stopped in a merge/rebase/...; shown instead of the requested action. */
  readonly kind:
    'push' | 'pull' | 'update' | 'rebase' | 'stash' | 'unstash' | 'operation' | 'createPullRequest';
  readonly repoPath: string;
  /** For `operation`: what Git stopped in. */
  readonly operation?: GitOperationKind;
  /** For `createPullRequest`: matched hosting accounts & repository coordinates. */
  readonly prContext?: HostingPullRequestContext;
}

/** What a Git compare dialog reported: a picked revision/ref or a file of the directory diff. */
export type GitCompareResult =
  | { readonly kind: 'ref'; readonly refName: string; readonly refLabel: string }
  | { readonly kind: 'file'; readonly pair: GitFileDiffPair };

/**
 * Entry point of the shared `Git >` context menu (Project Explorer, editor tabs, editor canvas)
 * and its keymap actions. Deliberately thin: the handlers live in `GitContextActionOps`, which
 * is loaded on first use and therefore stays out of the start bundle.
 */
@Injectable({ providedIn: 'root' })
export class WorkbenchGitContextActionsService {
  private wb!: WorkbenchHost;
  private readonly i18n = inject(I18nService);
  private ops: Promise<GitContextActionOps> | null = null;
  private pending: Promise<void> = Promise.resolve();

  readonly rollbackRequest = signal<GitRollbackRequest | null>(null);
  readonly compareRequest = signal<GitCompareRequest | null>(null);
  readonly syncRequest = signal<GitSyncDialogRequest | null>(null);

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('git.add', () => this.run((ops) => ops.addCurrent()));
    catalog.registerHandler('git.showDiff', () => this.run((ops) => ops.showDiffCurrent()));
    catalog.registerHandler('git.rollback', () => this.run((ops) => ops.rollbackCurrent()));
    catalog.registerHandler('git.blame', () => this.run((ops) => ops.toggleInlineBlame()));
    catalog.registerHandler('git.compareWithRevision', () =>
      this.run((ops) => ops.compareCurrent('revision')),
    );
    catalog.registerHandler('git.compareWithBranchOrTag', () =>
      this.run((ops) => ops.compareCurrent('branchTag')),
    );
    catalog.registerHandler('git.showCurrentRevision', () =>
      this.run((ops) => ops.showCurrentRevisionCurrent()),
    );
    // Groups 3 to 7 of the `Git >` menu, from the keymap, the main menu or the palette.
    const sync = (command: GitContextMenuSyncCommand) => () =>
      this.run((ops) => ops.gitCommandCurrent(command));
    catalog.registerHandler('git.push', sync('push'));
    catalog.registerHandler('git.pull', sync('pull'));
    catalog.registerHandler('git.fetch', sync('fetch'));
    catalog.registerHandler('git.rebase', sync('rebase'));
    catalog.registerHandler('git.stash', sync('stash'));
    catalog.registerHandler('git.unstash', sync('unstash'));
    catalog.registerHandler('git.openOnHosting', sync('openOnHosting'));
    catalog.registerHandler('git.copyHostingLink', sync('copyHostingLink'));
    catalog.registerHandler('git.updateProject', () => this.run((ops) => ops.updateProject()));
  }

  /** Git facts for the Super-Editor `Git >` menus (stable reference, bound as an input). */
  readonly editorGitContext = (path: string | null): EditorGitContext | null => {
    if (!path) {
      return null;
    }
    const context = this.wb.explorerService.gitContextFor(path);
    return {
      isGitRepo: context.isGitRepo,
      isRepoRoot: context.isRepoRoot,
      relativePath: context.relativePath,
      gitStatus: context.status,
      hasStagedChanges: context.hasStagedChanges,
      hasUnstagedChanges: context.hasUnstagedChanges,
      hasUntrackedChanges: context.hasUntrackedChanges,
      stashCount: context.repo.stashCount,
      remoteCount: context.repo.remoteCount,
      repoHasLocalChanges: context.repo.hasLocalChanges,
      repoHasCommits: context.repo.hasCommits,
      hostingProvider: context.repo.hostingProvider,
    };
  };

  /** Handles the Git entries of the Project Explorer menu; false for every other action. */
  handleExplorerAction(event: ProjectExplorerActionEvent): boolean {
    // Every `git*` explorer action is handled here except the long-standing .gitignore entry.
    if (!event.kind.startsWith('git') || event.kind === 'gitAddToGitignore') {
      return false;
    }
    this.run((ops) => ops.explorerAction(event));
    return true;
  }

  requestRollbackForPath(path: string, isDir: boolean): void {
    const name = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
    this.run((ops) => ops.requestRollback({ path, name, isDir }));
  }

  /** Handles the Git entries of the tab and editor menus; false for every other action. */
  handleTabAction(ev: EditorTabActionEvent, filePath: string): boolean {
    if (!ev.action.startsWith('git')) {
      return false;
    }
    this.run((ops) => ops.tabAction(ev, filePath));
    return true;
  }

  /** Called by the rollback dialog after the backend finished; closes the dialog right away. */
  onRollbackCompleted(ev: GitRollbackCompletedEvent): void {
    const request = this.rollbackRequest();
    this.rollbackRequest.set(null);
    this.run((ops) => ops.onRollbackCompleted(ev, request));
  }

  /** Called by a Git compare dialog; the dialog closes before its result is handled. */
  onCompareResult(result: GitCompareResult): void {
    const request = this.compareRequest();
    this.compareRequest.set(null);
    this.run((ops) => ops.onCompareResult(request, result));
  }

  /**
   * Called by a sync dialog after Git finished. Every dialog but Unstash after `Drop` closes
   * before the result is handled.
   */
  onSyncCompleted(ev: GitSyncCompletedEvent): void {
    const request = this.syncRequest();
    if (ev.kind !== 'drop') {
      this.syncRequest.set(null);
    }
    this.run((ops) => ops.onSyncCompleted(request, ev));
  }

  /** Called after an In-IDE PR/MR is created; keeps the dialog open to show the confirmation link. */
  onPullRequestCreated(ev: HostingCreatedPullRequest): void {
    this.run((ops) => ops.onPullRequestCreated(ev));
  }

  /** Refreshes the working trees of attached projects other than the active one. */
  refreshAttachedRoots(activeRoot: string): void {
    this.run((ops) => ops.refreshAttachedRoots(activeRoot));
  }

  /** Resolves once every Git context action started so far has finished. */
  idle(): Promise<void> {
    return this.pending;
  }

  /**
   * Runs one action on the lazily loaded handlers. Actions are independent: a slow or hanging
   * one never delays the next, and a failed chunk load is retried on the next action.
   */
  private run(work: (ops: GitContextActionOps) => Promise<void> | void): void {
    this.ops ??= import('./workbench-git-context-actions.ops').then(
      (m) =>
        new m.GitContextActionOps(
          this.wb,
          this.i18n,
          this.rollbackRequest,
          this.compareRequest,
          this.syncRequest,
        ),
    );
    const loaded = this.ops;
    const done = loaded.then(work).catch((err: unknown) => {
      if (this.ops === loaded) {
        void loaded.catch(() => {
          this.ops = null;
        });
      }
      this.wb.toastService.show(err instanceof Error ? err.message : String(err), {
        severity: 'error',
      });
    });
    this.pending = Promise.all([this.pending, done]).then(() => undefined);
  }
}
