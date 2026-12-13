import {
  ContextMenuItem,
  GitContextMenuCommand,
  GitContextMenuShortcuts,
  buildGitContextSubmenu,
} from '@dev-commander/ui-kit';
import { FlatTreeRow, GitPathContext, ProjectExplorerActionKind } from './project-explorer.models';

/** Explorer action kinds of the groups 1 and 2; every other command travels as `gitCommand`. */
const EXPLORER_GIT_ACTIONS: Readonly<
  Partial<Record<GitContextMenuCommand, ProjectExplorerActionKind>>
> = {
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
    readonly emit: (kind: ProjectExplorerActionKind, payload?: string) => void;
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
      stashCount: context.repo.stashCount,
      remoteCount: context.repo.remoteCount,
      repoHasLocalChanges: context.repo.hasLocalChanges,
      repoHasCommits: context.repo.hasCommits,
      hostingProvider: context.repo.hostingProvider,
    },
    {
      t: deps.t,
      shortcuts: deps.shortcuts,
      run: (command) => {
        const kind = EXPLORER_GIT_ACTIONS[command];
        return kind ? deps.emit(kind) : deps.emit('gitCommand', command);
      },
    },
  );
}
