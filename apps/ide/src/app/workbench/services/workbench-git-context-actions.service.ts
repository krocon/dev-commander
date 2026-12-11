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

const EXPLORER_GIT_KINDS: ReadonlySet<string> = new Set([
  'gitAdd',
  'gitCommit',
  'gitShowDiff',
  'gitHistory',
  'gitRollback',
  'gitBlame',
  'gitRemoveFromGitignore',
]);

const TAB_GIT_ACTIONS: ReadonlySet<string> = new Set([
  'gitAdd',
  'gitCommitFile',
  'gitShowDiff',
  'gitShowHistory',
  'gitShowHistorySelection',
  'gitRollback',
  'gitAnnotateBlame',
]);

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
    if (!EXPLORER_GIT_KINDS.has(event.kind)) {
      return false;
    }
    this.run((ops) => ops.explorerAction(event));
    return true;
  }

  /** Handles the Git entries of the tab and editor menus; false for every other action. */
  handleTabAction(ev: EditorTabActionEvent, filePath: string): boolean {
    if (!TAB_GIT_ACTIONS.has(ev.action)) {
      return false;
    }
    this.run((ops) => ops.tabAction(ev, filePath));
    return true;
  }

  /** Called by the rollback dialog after the backend finished. */
  onRollbackCompleted(ev: GitRollbackCompletedEvent): void {
    this.run((ops) => ops.onRollbackCompleted(ev));
  }

  /** Resolves once every Git context action started so far has finished. */
  idle(): Promise<void> {
    return this.pending;
  }

  private run(work: (ops: GitContextActionOps) => Promise<void> | void): void {
    this.ops ??= import('./workbench-git-context-actions.ops').then(
      (m) => new m.GitContextActionOps(this.wb, this.i18n, this.rollbackRequest),
    );
    const loaded = this.ops;
    this.pending = this.pending
      .then(() => loaded)
      .then(work)
      .catch((err: unknown) => {
        this.wb.toastService.show(err instanceof Error ? err.message : String(err), {
          severity: 'error',
        });
      });
  }
}
