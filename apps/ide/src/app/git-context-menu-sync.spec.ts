import { TestBed } from '@angular/core/testing';
import {
  ContextMenuComponent,
  ContextMenuItem,
  ContextMenuService,
  GitContextMenuCommand,
  GitContextMenuTarget,
  I18nService,
  buildGitContextMenuItems,
  buildGitContextSubmenu,
  gitMenuShortcuts,
} from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it } from 'vitest';

/** A tracked, modified file in a repository with a GitHub remote, a stash entry and changes. */
function target(overrides: Partial<GitContextMenuTarget> = {}): GitContextMenuTarget {
  return {
    surface: 'explorer',
    isGitRepo: true,
    isDir: false,
    isRepoRoot: false,
    isDotGitignore: false,
    fileName: 'index.html',
    relativePath: 'site/index.html',
    gitStatus: 'modified',
    hasStagedChanges: false,
    hasUnstagedChanges: true,
    hasUntrackedChanges: false,
    hasSelection: false,
    showInlineBlame: false,
    stashCount: 1,
    remoteCount: 1,
    repoHasLocalChanges: true,
    hostingProvider: 'github',
    ...overrides,
  };
}

const GROUP_3_TO_7 = [
  'explorer.gitPush',
  'explorer.gitPull',
  'explorer.gitFetch',
  'explorer.gitMerge',
  'explorer.gitRebase',
  'explorer.gitBranches',
  'explorer.gitNewBranch',
  'explorer.gitNewTag',
  'explorer.gitResetHead',
  'explorer.gitStash',
  'explorer.gitUnstash',
  'explorer.gitHosting',
  'explorer.gitManageRemotes',
  'explorer.gitClone',
];

describe('Prompt 033 - Git context menu groups 3 to 7', () => {
  afterEach(() => {
    localStorage.clear();
  });

  function build(
    overrides: Partial<GitContextMenuTarget> = {},
    ran: GitContextMenuCommand[] = [],
  ): ContextMenuItem[] {
    const i18n = TestBed.inject(I18nService);
    return buildGitContextMenuItems(target(overrides), {
      t: (key) => i18n.t(key),
      run: (command) => ran.push(command),
      shortcuts: gitMenuShortcuts(
        new Map([
          ['git.push', 'Shift+Cmd+K'],
          ['git.newBranch', 'Alt+Cmd+N'],
        ]),
      ),
    });
  }
  const item = (items: readonly ContextMenuItem[], id: string): ContextMenuItem => {
    const found = items.find((entry) => entry.id === id);
    if (!found) {
      throw new Error(`menu item ${id} missing`);
    }
    return found;
  };
  const groups = (items: readonly ContextMenuItem[]): string[][] => {
    const out: string[][] = [];
    for (const entry of items) {
      if (entry.separatorBefore || out.length === 0) {
        out.push([]);
      }
      out[out.length - 1].push(entry.label);
    }
    return out;
  };

  it('appends the five groups with labels, icons, shortcuts and separators', () => {
    const items = build();
    expect(items.slice(-14).map((entry) => entry.id)).toEqual(GROUP_3_TO_7);
    expect(groups(items)).toEqual([
      ['Commit File...', 'Add', 'Add to .gitignore'],
      [
        'Annotate with Git Blame',
        'Show Diff',
        'Compare with Revision...',
        'Compare with Branch or Tag...',
        'Show History',
        'Show Current Revision',
        'Rollback...',
      ],
      ['Push...', 'Pull...', 'Fetch'],
      ['Merge...', 'Rebase...'],
      ['Branches...', 'New Branch...', 'New Tag...', 'Reset HEAD...'],
      ['Stash Changes...', 'Unstash Changes...'],
      ['GitHub', 'Manage Remotes...', 'Clone...'],
    ]);
    expect(items.slice(-14).map((entry) => entry.icon)).toEqual([
      'upload',
      'download',
      'refresh',
      'git-merge',
      'git-branch',
      'git-branch',
      'plus',
      'tag',
      'undo',
      'stash',
      'stash',
      'github',
      'network',
      'download',
    ]);
    expect(item(items, 'explorer.gitPush').shortcut).toBe('Shift+Cmd+K');
    expect(item(items, 'explorer.gitNewBranch').shortcut).toBe('Alt+Cmd+N');
    expect(items.every((entry) => !entry.disabled)).toBe(true);
  });

  it('enables Unstash only with stash entries and Stash only with local changes', () => {
    expect(item(build({ stashCount: 0 }), 'explorer.gitUnstash').disabled).toBe(true);
    expect(item(build({ stashCount: undefined }), 'explorer.gitUnstash').disabled).toBe(true);
    expect(item(build({ stashCount: 1 }), 'explorer.gitUnstash').disabled).toBe(false);
    expect(item(build({ stashCount: 3 }), 'explorer.gitUnstash').disabled).toBe(false);
    expect(item(build({ repoHasLocalChanges: false }), 'explorer.gitStash').disabled).toBe(true);
    // Without a commit there is nothing to stash against.
    expect(item(build({ repoHasCommits: false }), 'explorer.gitStash').disabled).toBe(true);
    expect(item(build({ repoHasCommits: true }), 'explorer.gitStash').disabled).toBe(false);
    // A clean file in a repository with changes elsewhere can still stash them.
    expect(
      item(build({ gitStatus: 'clean', hasUnstagedChanges: false }), 'explorer.gitStash').disabled,
    ).toBe(false);
  });

  it('disables Push, Pull and Fetch without a remote and keeps Clone always enabled', () => {
    const noRemote = build({ remoteCount: 0 });
    for (const id of ['explorer.gitPush', 'explorer.gitPull', 'explorer.gitFetch']) {
      expect(item(noRemote, id).disabled, id).toBe(true);
    }
    expect(item(noRemote, 'explorer.gitMerge').disabled).toBe(false);

    const ran: GitContextMenuCommand[] = [];
    const outside = build({ isGitRepo: false }, ran);
    expect(outside.filter((entry) => !entry.disabled).map((entry) => entry.id)).toEqual([
      'explorer.gitAddToGitignore',
      'explorer.gitHosting',
      'explorer.gitClone',
    ]);
    for (const entry of outside) {
      entry.action?.();
    }
    expect(ran).toEqual(['addToGitignore', 'clone']);
  });

  it('offers a GitHub, a GitLab or a neutral hosting submenu at level 2', () => {
    const github = item(build(), 'explorer.gitHosting');
    expect(github.label).toBe('GitHub');
    expect(github.children?.map((c) => [c.id, c.label, c.icon, !!c.separatorBefore])).toEqual([
      ['explorer.gitHosting.open', 'Open on GitHub', 'external-link', false],
      ['explorer.gitHosting.copyLink', 'Copy GitHub Link', 'copy', false],
      ['explorer.gitHosting.createPullRequest', 'Create Pull Request...', 'git-pull-request', true],
      ['explorer.gitHosting.viewPullRequests', 'View Pull Requests', 'git-pull-request', false],
      ['explorer.gitHosting.createGist', 'Create Gist...', 'share', true],
    ]);

    const gitlab = item(build({ hostingProvider: 'gitlab', surface: 'tab' }), 'tab.git.hosting');
    expect(gitlab.label).toBe('GitLab');
    expect(gitlab.icon).toBe('gitlab');
    expect(gitlab.children?.map((c) => c.label)).toEqual([
      'Open on GitLab',
      'Copy GitLab Link',
      'Create Merge Request...',
      'View Merge Requests',
      'Create Gist...',
    ]);
    expect(gitlab.children?.map((c) => c.id)).toEqual([
      'tab.git.hosting.open',
      'tab.git.hosting.copyLink',
      'tab.git.hosting.createPullRequest',
      'tab.git.hosting.viewPullRequests',
      'tab.git.hosting.createGist',
    ]);

    // No hosted remote: a disabled hint and Gist, never a link that could not work.
    const neutral = item(build({ hostingProvider: null, surface: 'editor' }), 'ed.git.hosting');
    expect(neutral.label).toBe('Git Hosting');
    expect(neutral.icon).toBe('globe');
    expect(neutral.children?.map((c) => [c.label, !!c.disabled])).toEqual([
      ['No GitHub or GitLab remote', true],
      ['Create Gist...', false],
    ]);
    // Gist needs a file.
    const folder = item(build({ isDir: true }), 'explorer.gitHosting');
    expect(folder.children?.find((c) => c.id.endsWith('createGist'))?.disabled).toBe(true);
  });

  it('routes every entry of the groups 3 to 7 to its command', () => {
    const ran: GitContextMenuCommand[] = [];
    const items = build({ surface: 'editor' }, ran).slice(-14);
    for (const entry of items) {
      entry.action?.();
      for (const child of entry.children ?? []) {
        child.action?.();
      }
    }
    expect(ran).toEqual([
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
    ]);
  });

  it('translates the new entries into German with real umlauts', async () => {
    const i18n = TestBed.inject(I18nService);
    await i18n.setLocale('de');
    const items = build({ hostingProvider: 'gitlab' });
    expect(item(items, 'explorer.gitResetHead').label).toBe('HEAD zurücksetzen...');
    expect(item(items, 'explorer.gitUnstash').label).toBe(
      'Zurückgestellte Änderungen holen (Unstash)...',
    );
    expect(item(items, 'explorer.gitHosting').children?.[0]?.label).toBe('Auf GitLab öffnen');
    await i18n.setLocale('en');
  });

  describe('ContextMenuComponent with the full Git menu', () => {
    const originalHeight = window.innerHeight;
    afterEach(() => {
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: originalHeight });
    });

    async function openMenu(surface: GitContextMenuTarget['surface']) {
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 768 });
      TestBed.configureTestingModule({ imports: [ContextMenuComponent] });
      const fixture = TestBed.createComponent(ContextMenuComponent);
      fixture.detectChanges();
      const ran: GitContextMenuCommand[] = [];
      const i18n = TestBed.inject(I18nService);
      const git = buildGitContextSubmenu(target({ surface }), {
        t: (key) => i18n.t(key),
        run: (command) => ran.push(command),
      });
      TestBed.inject(ContextMenuService).openAt(40, 40, [git], 'Project');
      fixture.detectChanges();
      await fixture.whenStable();
      const settle = async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
        fixture.detectChanges();
        await fixture.whenStable();
      };
      const press = async (key: string, times = 1) => {
        for (let i = 0; i < times; i += 1) {
          window.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
          fixture.detectChanges();
        }
        await settle();
      };
      const panel = (level: number) =>
        fixture.nativeElement.querySelector(
          `.dc-context-menu[data-level="${level}"]`,
        ) as HTMLElement | null;
      const active = (level: number) =>
        panel(level)?.querySelector('.dc-menu-item.active .dc-menu-text')?.textContent?.trim();
      return { fixture, ran, press, panel, active, settle };
    }

    it('keeps the long Git submenu inside a 768 px viewport and lets it scroll', async () => {
      const { press, panel } = await openMenu('editor');
      await press('ArrowRight');
      const level1 = panel(1);
      expect(level1).not.toBeNull();
      const entries = level1?.querySelectorAll('.dc-menu-item') ?? [];
      expect(entries.length).toBe(25);
      // 25 entries and 6 separators are taller than 768 px minus the margins: the panel is
      // pinned to the top margin and scrolls (max-height of the viewport, overflow auto).
      expect(level1?.style.top).toBe('8px');
      const style = getComputedStyle(level1 as HTMLElement);
      expect(style.overflowY).toBe('auto');
      // `calc(100vh - 16px)` resolved against the 768 px viewport.
      expect(style.maxHeight).toBe('752px');
    });

    it('reaches Git > GitHub > Open on GitHub with the keyboard and back again', async () => {
      const { press, panel, active, ran } = await openMenu('explorer');
      await press('ArrowRight');
      expect(active(1)).toBe('Commit File...');
      await press('End');
      expect(active(1)).toBe('Clone...');
      await press('ArrowUp', 2);
      expect(active(1)).toBe('GitHub');
      await press('ArrowRight');
      expect(panel(2)?.getAttribute('aria-label')).toBe('GitHub');
      expect(active(2)).toBe('Open on GitHub');
      await press('ArrowDown');
      expect(active(2)).toBe('Copy GitHub Link');
      await press('ArrowLeft');
      expect(panel(2)).toBeNull();
      expect(active(1)).toBe('GitHub');
      await press('ArrowRight');
      await press('Escape');
      expect(panel(2)).toBeNull();
      expect(panel(1)).not.toBeNull();
      await press('ArrowRight');
      await press('Enter');
      expect(ran).toEqual(['openOnHosting']);
      expect(panel(0)).toBeNull();
    });
  });
});
