import { ContextMenuItem } from '../components/context-menu.component';

export type GitMenuFileStatus =
  'clean' | 'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'ignored' | 'conflict';

export type GitContextMenuSurface = 'explorer' | 'tab' | 'editor';

/** Everything the shared `Git >` menu needs to know about the path it was opened for. */
export interface GitContextMenuTarget {
  readonly surface: GitContextMenuSurface;
  readonly isGitRepo: boolean;
  readonly isDir: boolean;
  readonly isRepoRoot: boolean;
  readonly isDotGitignore: boolean;
  readonly fileName: string;
  /** Repository-relative path; empty or `.` for the repository root. */
  readonly relativePath: string;
  /** Status of the file, or the aggregated status of everything below a directory. */
  readonly gitStatus: GitMenuFileStatus;
  readonly hasStagedChanges: boolean;
  readonly hasUnstagedChanges: boolean;
  readonly hasUntrackedChanges: boolean;
  /** Editor surface only. */
  readonly hasSelection: boolean;
  readonly showInlineBlame: boolean;
  /** Reserved for the stash entries of the follow-up menu groups. */
  readonly stashCount?: number;
  /** Reserved for the hosting submenu of the follow-up menu groups. */
  readonly hostingProvider?: 'github' | 'gitlab' | null;
}

export type GitContextMenuCommand =
  | 'commit'
  | 'add'
  | 'addToGitignore'
  | 'removeFromGitignore'
  | 'blame'
  | 'showDiff'
  | 'compareWithRevision'
  | 'compareWithBranchOrTag'
  | 'showHistory'
  | 'showHistorySelection'
  | 'showCurrentRevision'
  | 'rollback';

export interface GitContextMenuShortcuts {
  readonly add?: string;
  readonly showDiff?: string;
  readonly rollback?: string;
}

export interface GitContextMenuOptions {
  /** Translator for the `git.menu.*` catalog keys. */
  readonly t: (key: string) => string;
  /** Receives the command of the entry the user picked. Never called for disabled entries. */
  readonly run: (command: GitContextMenuCommand) => void;
  /** Keymap shortcuts to display, already resolved for the active profile. */
  readonly shortcuts?: GitContextMenuShortcuts;
}

type GitMenuEntry =
  | 'commit'
  | 'add'
  | 'gitignore'
  | 'blame'
  | 'showDiff'
  | 'compareRevision'
  | 'compareBranch'
  | 'history'
  | 'historySelection'
  | 'currentRevision'
  | 'rollback';

const SUBMENU_IDS: Readonly<Record<GitContextMenuSurface, string>> = {
  explorer: 'explorer.git',
  tab: 'tab.git',
  editor: 'ed.git',
};

const ENTRY_IDS: Readonly<Record<GitContextMenuSurface, Readonly<Record<GitMenuEntry, string>>>> = {
  explorer: {
    commit: 'explorer.gitCommit',
    add: 'explorer.gitAdd',
    gitignore: 'explorer.gitAddToGitignore',
    blame: 'explorer.gitBlame',
    showDiff: 'explorer.gitShowDiff',
    compareRevision: 'explorer.gitCompareWithRevision',
    compareBranch: 'explorer.gitCompareWithBranch',
    history: 'explorer.gitHistory',
    historySelection: 'explorer.gitHistorySelection',
    currentRevision: 'explorer.gitShowCurrentRevision',
    rollback: 'explorer.gitRollback',
  },
  tab: {
    commit: 'tab.git.commit',
    add: 'tab.git.add',
    gitignore: 'tab.git.addToGitignore',
    blame: 'tab.git.blame',
    showDiff: 'tab.git.showDiff',
    compareRevision: 'tab.git.compareWithRevision',
    compareBranch: 'tab.git.compareWithBranch',
    history: 'tab.git.history',
    historySelection: 'tab.git.historySelection',
    currentRevision: 'tab.git.showCurrentRevision',
    rollback: 'tab.git.rollback',
  },
  editor: {
    commit: 'ed.git.commit',
    add: 'ed.git.add',
    gitignore: 'ed.git.addToGitignore',
    blame: 'ed.git.blame',
    showDiff: 'ed.git.showDiff',
    compareRevision: 'ed.git.compareWithRevision',
    compareBranch: 'ed.git.compareWithBranch',
    history: 'ed.git.showHistory',
    historySelection: 'ed.git.showHistorySelection',
    currentRevision: 'ed.git.showCurrentRevision',
    rollback: 'ed.git.rollback',
  },
};

/** Picks the shortcuts the Git menu displays out of the keymap's resolved action shortcuts. */
export function gitMenuShortcuts(resolved: ReadonlyMap<string, string>): GitContextMenuShortcuts {
  return {
    add: resolved.get('git.add'),
    showDiff: resolved.get('git.showDiff'),
    rollback: resolved.get('git.rollback'),
  };
}

/**
 * Builds the entries of the `Git >` context menu. Project Explorer, editor tabs and the editor
 * canvas all call this one function, so order, labels, icons, shortcuts, separators and disabled
 * rules cannot drift apart.
 */
export function buildGitContextMenuItems(
  target: GitContextMenuTarget,
  options: GitContextMenuOptions,
): ContextMenuItem[] {
  const ids = ENTRY_IDS[target.surface];
  const { t, shortcuts } = options;
  const status = target.gitStatus;
  const hasChanges = target.isGitRepo && status !== 'clean' && status !== 'ignored';
  const tracked = target.isGitRepo && status !== 'untracked' && status !== 'ignored';
  const canAdd =
    hasChanges &&
    (target.hasUnstagedChanges || target.hasUntrackedChanges || status === 'untracked');
  const showsBlameState = target.surface !== 'explorer';

  const entry = (
    id: string,
    label: string,
    icon: string,
    enabled: boolean,
    command: GitContextMenuCommand,
    extra: Partial<ContextMenuItem> = {},
  ): ContextMenuItem => ({
    id,
    label,
    icon,
    disabled: !enabled,
    action: () => {
      if (enabled) {
        options.run(command);
      }
    },
    ...extra,
  });

  const commitLabel = target.isRepoRoot
    ? t('git.menu.commit')
    : target.isDir
      ? t('git.menu.commitDirectory')
      : t('git.menu.commitFile');
  const ignored = status === 'ignored';

  const items: ContextMenuItem[] = [
    // Group 1: staging and commit
    entry(ids.commit, commitLabel, 'git-commit', hasChanges, 'commit'),
    entry(ids.add, t('git.menu.add'), 'plus', canAdd, 'add', { shortcut: shortcuts?.add }),
    entry(
      ids.gitignore,
      ignored ? t('git.menu.removeFromGitignore') : t('git.menu.addToGitignore'),
      'eye-off',
      !target.isRepoRoot && !target.isDotGitignore,
      ignored ? 'removeFromGitignore' : 'addToGitignore',
    ),
    // Group 2: inspection, diff, history and rollback
    entry(ids.blame, t('git.menu.blame'), 'user', tracked && !target.isDir, 'blame', {
      separatorBefore: true,
      ...(showsBlameState ? { checked: target.showInlineBlame } : {}),
    }),
    entry(ids.showDiff, t('git.menu.showDiff'), 'git-diff', hasChanges, 'showDiff', {
      shortcut: target.surface === 'explorer' ? shortcuts?.showDiff : undefined,
    }),
    entry(
      ids.compareRevision,
      t('git.menu.compareWithRevision'),
      'history',
      tracked,
      'compareWithRevision',
    ),
    entry(
      ids.compareBranch,
      t('git.menu.compareWithBranchOrTag'),
      'git-branch',
      target.isGitRepo,
      'compareWithBranchOrTag',
    ),
    entry(ids.history, t('git.menu.showHistory'), 'history', tracked, 'showHistory'),
  ];
  if (target.surface === 'editor') {
    items.push(
      entry(
        ids.historySelection,
        t('git.menu.showHistorySelection'),
        'history',
        tracked && target.hasSelection,
        'showHistorySelection',
      ),
    );
  }
  items.push(
    entry(
      ids.currentRevision,
      t('git.menu.showCurrentRevision'),
      'eye',
      tracked && !target.isDir,
      'showCurrentRevision',
    ),
    entry(ids.rollback, t('git.menu.rollback'), 'undo', hasChanges, 'rollback', {
      shortcut: shortcuts?.rollback,
    }),
  );
  return items;
}

/** The complete `Git >` submenu entry for one surface. */
export function buildGitContextSubmenu(
  target: GitContextMenuTarget,
  options: GitContextMenuOptions,
): ContextMenuItem {
  return {
    id: SUBMENU_IDS[target.surface],
    label: 'Git',
    icon: 'git-branch',
    children: buildGitContextMenuItems(target, options),
  };
}
