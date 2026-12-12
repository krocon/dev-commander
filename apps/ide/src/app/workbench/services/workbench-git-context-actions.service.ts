import type { GitRollbackCompletedEvent, GitRollbackScopeKind } from '@dev-commander/git-browser';
import type { GitFileDiffPair, WorkingTreeFile } from '@dev-commander/git-browser/backend';
import { ProjectExplorerActionEvent } from '@dev-commander/ide-workbench/tokens';
import { EditorGitContext, EditorTabActionEvent } from '@dev-commander/super-editor/core';
import { ActionCatalogService, I18nService } from '@dev-commander/ui-kit';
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
        new m.GitContextActionOps(this.wb, this.i18n, this.rollbackRequest, this.compareRequest),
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
