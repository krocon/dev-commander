import {
  ContextMenuItem,
  GitContextMenuCommand,
  GitContextMenuShortcuts,
  buildGitContextSubmenu,
} from '@dev-commander/ui-kit';
import { FlatTreeRow, GitPathContext, ProjectExplorerActionKind } from './project-explorer.models';

const EXPLORER_GIT_ACTIONS: Readonly<Record<GitContextMenuCommand, ProjectExplorerActionKind>> = {
  commit: 'gitCommit',
  add: 'gitAdd',
  addToGitignore: 'gitAddToGitignore',
  removeFromGitignore: 'gitRemoveFromGitignore',
  blame: 'gitBlame',
  showDiff: 'gitShowDiff',
  compareWithRevision: 'gitCompareWithRevision',
  compareWithBranchOrTag: 'gitCompareWithBranch',
  showHistory: 'gitHistory',
  showHistorySelection: 'gitHistory',
  showCurrentRevision: 'gitShowCurrentRevision',
  rollback: 'gitRollback',
};

/** Builds the Project Explorer `Git >` submenu for one tree row from the shared menu builder. */
export function buildExplorerGitSubmenu(
  row: FlatTreeRow,
  context: GitPathContext,
  deps: {
    readonly t: (key: string) => string;
    readonly shortcuts: GitContextMenuShortcuts;
    readonly emit: (kind: ProjectExplorerActionKind) => void;
  },
): ContextMenuItem {
  return buildGitContextSubmenu(
    {
      surface: 'explorer',
      isGitRepo: context.isGitRepo,
      isDir: row.node.isDir,
      isRepoRoot: row.depth === 0 || context.isRepoRoot,
      isDotGitignore: row.node.name === '.gitignore',
      fileName: row.node.name,
      relativePath: context.relativePath,
      gitStatus:
        context.status === 'clean' && row.gitStatus === 'ignored' ? 'ignored' : context.status,
      hasStagedChanges: context.hasStagedChanges,
      hasUnstagedChanges: context.hasUnstagedChanges,
      hasUntrackedChanges: context.hasUntrackedChanges,
      hasSelection: false,
      showInlineBlame: false,
    },
    {
      t: deps.t,
      shortcuts: deps.shortcuts,
      run: (command) => deps.emit(EXPLORER_GIT_ACTIONS[command]),
    },
  );
}
