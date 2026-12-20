import type { I18nService } from '@dev-commander/ui-kit';
import type { GitBrowserHost, VcsOperationItem } from './git-browser.renderers';

export interface VcsOpsCallbacks {
  readonly fetchRemotes: () => Promise<void>;
  readonly pullChanges: (rebase: boolean | null) => Promise<void>;
  readonly pushChanges: (forceWithLease: boolean) => Promise<void>;
  readonly mergeSelectedBranch: (branch: string) => Promise<void>;
  readonly createWorkingTreePatch: () => Promise<void>;
}

/** Builds the localized VCS Operations Popup items (`Ctrl+V`) rendered inside `GitModalsComponent`. */
export function buildLocalizedVcsOperations(
  i18n: I18nService,
  gb: GitBrowserHost,
  ops: VcsOpsCallbacks,
): readonly VcsOperationItem[] {
  const selectedBranch = gb.selectedBranchFilter();
  const headBranch = gb.status().branch ?? 'HEAD';
  return [
    {
      id: 'fetch',
      icon: 'download',
      label: i18n.t('git.vcsOps.fetch.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.fetch.desc'),
      run: () => void ops.fetchRemotes(),
    },
    {
      id: 'pull-merge',
      icon: 'arrow-down',
      label: i18n.t('git.vcsOps.pullMerge.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.pullMerge.desc'),
      run: () => void ops.pullChanges(false),
    },
    {
      id: 'pull-rebase',
      icon: 'git-merge',
      label: i18n.t('git.vcsOps.pullRebase.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.pullRebase.desc'),
      run: () => void ops.pullChanges(true),
    },
    {
      id: 'push',
      icon: 'upload',
      label: i18n.t('git.vcsOps.push.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.push.desc'),
      run: () => void ops.pushChanges(false),
    },
    {
      id: 'push-lease',
      icon: 'upload',
      label: i18n.t('git.vcsOps.pushLease.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.pushLease.desc'),
      run: () => void ops.pushChanges(true),
    },
    {
      id: 'commit',
      icon: 'git-commit',
      label: i18n.t('git.vcsOps.commit.label'),
      shortcut: 'Cmd+K',
      description: i18n.t('git.vcsOps.commit.desc'),
      run: () => gb.setTab('commit'),
    },
    {
      id: 'new-branch',
      icon: 'git-branch',
      label: i18n.t('git.vcsOps.newBranch.label'),
      shortcut: 'Opt+Cmd+N',
      description: i18n.t('git.vcsOps.newBranch.desc'),
      run: () => {
        gb.setTab('log');
        gb.showNewBranchForm.set(true);
      },
    },
    {
      id: 'merge-selected',
      icon: 'git-merge',
      label: i18n.t('git.vcsOps.mergeSelected.label'),
      shortcut: '',
      description: selectedBranch
        ? i18n.t('git.vcsOps.mergeSelected.descBranch', {
            branch: selectedBranch,
            head: headBranch,
          })
        : i18n.t('git.vcsOps.mergeSelected.descEmpty'),
      run: () => {
        const target = gb.selectedBranchFilter();
        if (target) {
          void ops.mergeSelectedBranch(target);
        } else {
          gb.notify(i18n.t('git.modal.notify.selectMergeBranch'), true);
        }
      },
    },
    {
      id: 'stash',
      icon: 'stash',
      label: i18n.t('git.vcsOps.stash.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.stash.desc'),
      run: () => gb.setTab('stash'),
    },
    {
      id: 'worktrees',
      icon: 'layers',
      label: i18n.t('git.vcsOps.worktrees.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.worktrees.desc'),
      run: () => gb.setTab('worktrees'),
    },
    {
      id: 'patch',
      icon: 'git-diff',
      label: i18n.t('git.vcsOps.patch.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.patch.desc'),
      run: () => {
        gb.setTab('stash');
        void ops.createWorkingTreePatch();
      },
    },
    {
      id: 'refresh',
      icon: 'refresh',
      label: i18n.t('git.vcsOps.refresh.label'),
      shortcut: '',
      description: i18n.t('git.vcsOps.refresh.desc'),
      run: () => {
        void gb.refreshAll();
      },
    },
  ];
}
