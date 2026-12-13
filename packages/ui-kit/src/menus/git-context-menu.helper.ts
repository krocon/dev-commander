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
  /** Entries on the stash stack of the repository (`Unstash Changes...`). */
  readonly stashCount?: number;
  /** Configured remotes of the repository (`Push...`, `Pull...`, `Fetch`). */
  readonly remoteCount?: number;
  /** The repository has local changes anywhere, unsaved editor buffers included. */
  readonly repoHasLocalChanges?: boolean;
  /** `HEAD` points at a commit; `false` disables `Stash Changes...` (nothing to stash against). */
  readonly repoHasCommits?: boolean;
  /** Provider of the preferred remote: names the hosting submenu. */
  readonly hostingProvider?: GitMenuHostingProvider | null;
}

export type GitMenuHostingProvider = 'github' | 'gitlab';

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
  | 'rollback'
  | GitContextMenuSyncCommand;

/** Commands of the menu groups 3 to 7 (remote sync, branching, stash, hosting, remotes). */
export type GitContextMenuSyncCommand =
  | 'push'
  | 'pull'
  | 'fetch'
  | 'merge'
  | 'rebase'
  | 'branches'
  | 'newBranch'
  | 'newTag'
  | 'resetHead'
  | 'stash'
  | 'unstash'
  | 'openOnHosting'
  | 'copyHostingLink'
  | 'createPullRequest'
  | 'viewPullRequests'
  | 'createGist'
  | 'manageRemotes'
  | 'clone';

/** Every command of groups 3 to 7, in menu order. */
export const GIT_CONTEXT_MENU_SYNC_COMMANDS: readonly GitContextMenuSyncCommand[] = [
  'push',
  'pull',
  'fetch',
  'merge',
  'rebase',
  'branches',
  'newBranch',
  'newTag',
  'resetHead',
  'stash',
  'unstash',
  'openOnHosting',
  'copyHostingLink',
  'createPullRequest',
  'viewPullRequests',
  'createGist',
  'manageRemotes',
  'clone',
];

export interface GitContextMenuShortcuts {
  readonly add?: string;
  readonly showDiff?: string;
  readonly rollback?: string;
  readonly push?: string;
  readonly newBranch?: string;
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
  | 'rollback'
  | 'hosting'
  | GitContextMenuSyncCommand;

/** Entry id suffixes of groups 3 to 7 (the explorer joins them in camel case). */
const SYNC_ID_SUFFIX: Readonly<Record<GitContextMenuSyncCommand | 'hosting', string>> = {
  push: 'push',
  pull: 'pull',
  fetch: 'fetch',
  merge: 'merge',
  rebase: 'rebase',
  branches: 'branches',
  newBranch: 'newBranch',
  newTag: 'newTag',
  resetHead: 'resetHead',
  stash: 'stash',
  unstash: 'unstash',
  hosting: 'hosting',
  openOnHosting: 'hosting.open',
  copyHostingLink: 'hosting.copyLink',
  createPullRequest: 'hosting.createPullRequest',
  viewPullRequests: 'hosting.viewPullRequests',
  createGist: 'hosting.createGist',
  manageRemotes: 'manageRemotes',
  clone: 'clone',
};

function syncIds(prefix: string): Record<GitContextMenuSyncCommand | 'hosting', string> {
  const ids = {} as Record<GitContextMenuSyncCommand | 'hosting', string>;
  for (const [key, suffix] of Object.entries(SYNC_ID_SUFFIX)) {
    ids[key as GitContextMenuSyncCommand | 'hosting'] =
      prefix === 'explorer.git'
        ? `${prefix}${suffix.charAt(0).toUpperCase()}${suffix.slice(1)}`
        : `${prefix}.${suffix}`;
  }
  return ids;
}

/** Catalog keys of the hosting submenu per provider (literal, so the i18n check sees them). */
const HOSTING_LABELS: Readonly<
  Record<
    GitMenuHostingProvider,
    Readonly<Record<'submenu' | 'open' | 'copy' | 'createPr' | 'viewPrs', string>>
  >
> = {
  github: {
    submenu: 'git.menu.hosting.github',
    open: 'git.menu.open.github',
    copy: 'git.menu.copyLink.github',
    createPr: 'git.menu.createPullRequest.github',
    viewPrs: 'git.menu.viewPullRequests.github',
  },
  gitlab: {
    submenu: 'git.menu.hosting.gitlab',
    open: 'git.menu.open.gitlab',
    copy: 'git.menu.copyLink.gitlab',
    createPr: 'git.menu.createPullRequest.gitlab',
    viewPrs: 'git.menu.viewPullRequests.gitlab',
  },
};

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
    ...syncIds('explorer.git'),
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
    ...syncIds('tab.git'),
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
    ...syncIds('ed.git'),
  },
};

/** Picks the shortcuts the Git menu displays out of the keymap's resolved action shortcuts. */
export function gitMenuShortcuts(resolved: ReadonlyMap<string, string>): GitContextMenuShortcuts {
  return {
    add: resolved.get('git.add'),
    showDiff: resolved.get('git.showDiff'),
    rollback: resolved.get('git.rollback'),
    push: resolved.get('git.push'),
    newBranch: resolved.get('git.newBranch'),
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
  return [...items, ...buildSyncGroups(target, ids, entry, options)];
}

type EntryFactory = (
  id: string,
  label: string,
  icon: string,
  enabled: boolean,
  command: GitContextMenuCommand,
  extra?: Partial<ContextMenuItem>,
) => ContextMenuItem;

/** Groups 3 to 7: remote sync, merge/rebase, branches/tags/reset, stash, hosting and remotes. */
function buildSyncGroups(
  target: GitContextMenuTarget,
  ids: Readonly<Record<GitMenuEntry, string>>,
  entry: EntryFactory,
  options: GitContextMenuOptions,
): ContextMenuItem[] {
  const { t, shortcuts } = options;
  const repo = target.isGitRepo;
  const hasRemotes = repo && (target.remoteCount ?? 0) > 0;
  const provider = target.hostingProvider ?? null;
  const sep = { separatorBefore: true };
  return [
    // Group 3: remote sync
    entry(ids.push, t('git.menu.push'), 'upload', hasRemotes, 'push', {
      ...sep,
      shortcut: shortcuts?.push,
    }),
    entry(ids.pull, t('git.menu.pull'), 'download', hasRemotes, 'pull'),
    entry(ids.fetch, t('git.menu.fetch'), 'refresh', hasRemotes, 'fetch'),
    // Group 4: merge and rebase
    entry(ids.merge, t('git.menu.merge'), 'git-merge', repo, 'merge', sep),
    entry(ids.rebase, t('git.menu.rebase'), 'git-branch', repo, 'rebase'),
    // Group 5: branches, tags and reset
    entry(ids.branches, t('git.menu.branches'), 'git-branch', repo, 'branches', sep),
    entry(ids.newBranch, t('git.menu.newBranch'), 'plus', repo, 'newBranch', {
      shortcut: shortcuts?.newBranch,
    }),
    entry(ids.newTag, t('git.menu.newTag'), 'tag', repo, 'newTag'),
    entry(ids.resetHead, t('git.menu.resetHead'), 'undo', repo, 'resetHead'),
    // Group 6: stash
    entry(
      ids.stash,
      t('git.menu.stash'),
      'stash',
      repo && !!target.repoHasLocalChanges && target.repoHasCommits !== false,
      'stash',
      sep,
    ),
    entry(
      ids.unstash,
      t('git.menu.unstash'),
      'stash',
      repo && (target.stashCount ?? 0) > 0,
      'unstash',
    ),
    // Group 7: hosting, remotes and clone
    {
      id: ids.hosting,
      label: t(provider ? HOSTING_LABELS[provider].submenu : 'git.menu.hosting.none'),
      icon: provider ?? 'globe',
      separatorBefore: true,
      children: buildHostingItems(target, ids, entry, t, provider),
    },
    entry(ids.manageRemotes, t('git.menu.manageRemotes'), 'network', repo, 'manageRemotes'),
    entry(ids.clone, t('git.menu.clone'), 'download', true, 'clone'),
  ];
}

/** `GitHub >` / `GitLab >` entries, or a neutral hint when no hosted remote is configured. */
function buildHostingItems(
  target: GitContextMenuTarget,
  ids: Readonly<Record<GitMenuEntry, string>>,
  entry: EntryFactory,
  t: (key: string) => string,
  provider: GitMenuHostingProvider | null,
): ContextMenuItem[] {
  const gist = entry(
    ids.createGist,
    t('git.menu.createGist'),
    'share',
    !target.isDir,
    'createGist',
    {
      separatorBefore: true,
    },
  );
  if (!provider) {
    return [
      {
        id: `${ids.hosting}.none`,
        label: t('git.menu.hosting.noRemote'),
        icon: 'info',
        disabled: true,
      },
      gist,
    ];
  }
  const repo = target.isGitRepo;
  const labels = HOSTING_LABELS[provider];
  return [
    entry(ids.openOnHosting, t(labels.open), 'external-link', repo, 'openOnHosting'),
    entry(ids.copyHostingLink, t(labels.copy), 'copy', repo, 'copyHostingLink'),
    entry(
      ids.createPullRequest,
      t(labels.createPr),
      'git-pull-request',
      repo,
      'createPullRequest',
      { separatorBefore: true },
    ),
    entry(ids.viewPullRequests, t(labels.viewPrs), 'git-pull-request', repo, 'viewPullRequests'),
    gist,
  ];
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
