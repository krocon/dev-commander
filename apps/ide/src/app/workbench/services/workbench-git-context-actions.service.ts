import type { GitRollbackCompletedEvent, GitRollbackScopeKind } from '@dev-commander/git-browser';
import type { WorkingTreeFile } from '@dev-commander/git-browser/backend';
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

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('git.add', () => this.run((ops) => ops.addCurrent()));
    catalog.registerHandler('git.showDiff', () => this.run((ops) => ops.showDiffCurrent()));
    catalog.registerHandler('git.rollback', () => this.run((ops) => ops.rollbackCurrent()));
    catalog.registerHandler('git.blame', () => this.run((ops) => ops.toggleInlineBlame()));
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
      (m) => new m.GitContextActionOps(this.wb, this.i18n, this.rollbackRequest),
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
