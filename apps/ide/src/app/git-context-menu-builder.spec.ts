import { TestBed } from '@angular/core/testing';
import {
  ContextMenuItem,
  GitContextMenuCommand,
  GitContextMenuTarget,
  I18nService,
  buildGitContextMenuItems,
  buildGitContextSubmenu,
  gitMenuShortcuts,
} from '@dev-commander/ui-kit';
import {
  EDITOR_BACKEND_API,
  EditorGitContext,
  EditorTabActionEvent,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { afterEach, describe, expect, it } from 'vitest';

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
    ...overrides,
  };
}

/** Prompt 033: groups 3 to 7, appended after `Rollback...` on every surface. */
const SYNC_SUFFIXES = [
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
  'hosting',
  'manageRemotes',
  'clone',
];
const syncGroupIds = (prefix: 'tab.git' | 'ed.git'): string[] =>
  SYNC_SUFFIXES.map((suffix) => `${prefix}.${suffix}`);
/**
 * Prompt 033 entries that only need a repository: enabled for every status of a target in a
 * repository without remotes, stash entries or local changes (the default target).
 */
const REPO_WIDE = [
  'explorer.gitMerge',
  'explorer.gitRebase',
  'explorer.gitBranches',
  'explorer.gitNewBranch',
  'explorer.gitNewTag',
  'explorer.gitResetHead',
  'explorer.gitHosting',
  'explorer.gitManageRemotes',
  'explorer.gitClone',
];

describe('Prompt 031 - shared Git context menu builder', () => {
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
      shortcuts: { add: 'Alt+Cmd+A', showDiff: 'Cmd+D', rollback: 'Alt+Cmd+Z' },
    });
  }

  const enabledIds = (items: readonly ContextMenuItem[]): string[] =>
    items.filter((item) => !item.disabled).map((item) => item.id);
  const byId = (items: readonly ContextMenuItem[], id: string): ContextMenuItem => {
    const found = items.find((item) => item.id === id);
    if (!found) {
      throw new Error(`menu item ${id} missing`);
    }
    return found;
  };

  it('emits the same order, icons and separators on every surface', () => {
    const explorer = build();
    expect(explorer.map((item) => item.id)).toEqual([
      'explorer.gitCommit',
      'explorer.gitAdd',
      'explorer.gitAddToGitignore',
      'explorer.gitBlame',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithRevision',
      'explorer.gitCompareWithBranch',
      'explorer.gitHistory',
      'explorer.gitShowCurrentRevision',
      'explorer.gitRollback',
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
    ]);
    expect(explorer.map((item) => item.icon)).toEqual([
      'git-commit',
      'plus',
      'eye-off',
      'user',
      'git-diff',
      'history',
      'git-branch',
      'history',
      'eye',
      'undo',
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
      'globe',
      'network',
      'download',
    ]);
    expect(explorer.filter((item) => item.separatorBefore).map((item) => item.id)).toEqual([
      'explorer.gitBlame',
      'explorer.gitPush',
      'explorer.gitMerge',
      'explorer.gitBranches',
      'explorer.gitStash',
      'explorer.gitHosting',
    ]);

    expect(build({ surface: 'tab' }).map((item) => item.id)).toEqual([
      'tab.git.commit',
      'tab.git.add',
      'tab.git.addToGitignore',
      'tab.git.blame',
      'tab.git.showDiff',
      'tab.git.compareWithRevision',
      'tab.git.compareWithBranch',
      'tab.git.history',
      'tab.git.showCurrentRevision',
      'tab.git.rollback',
      ...syncGroupIds('tab.git'),
    ]);
    expect(build({ surface: 'editor' }).map((item) => item.id)).toEqual([
      'ed.git.commit',
      'ed.git.add',
      'ed.git.addToGitignore',
      'ed.git.blame',
      'ed.git.showDiff',
      'ed.git.compareWithRevision',
      'ed.git.compareWithBranch',
      'ed.git.showHistory',
      'ed.git.showHistorySelection',
      'ed.git.showCurrentRevision',
      'ed.git.rollback',
      ...syncGroupIds('ed.git'),
    ]);
  });

  it('labels the commit entry by target kind and flips the .gitignore entry for ignored paths', () => {
    expect(byId(build(), 'explorer.gitCommit').label).toBe('Commit File...');
    expect(byId(build({ isDir: true }), 'explorer.gitCommit').label).toBe('Commit Directory...');
    expect(byId(build({ isDir: true, isRepoRoot: true }), 'explorer.gitCommit').label).toBe(
      'Commit...',
    );
    expect(byId(build(), 'explorer.gitAddToGitignore').label).toBe('Add to .gitignore');
    expect(byId(build({ gitStatus: 'ignored' }), 'explorer.gitAddToGitignore').label).toBe(
      'Remove from .gitignore',
    );
    expect(byId(build(), 'explorer.gitRollback').label).toBe('Rollback...');
    expect(byId(build(), 'explorer.gitBlame').label).toBe('Annotate with Git Blame');
  });

  it('applies the disabled rules for every status', () => {
    const ALL = [
      'explorer.gitCommit',
      'explorer.gitAdd',
      'explorer.gitAddToGitignore',
      'explorer.gitBlame',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithRevision',
      'explorer.gitCompareWithBranch',
      'explorer.gitHistory',
      'explorer.gitShowCurrentRevision',
      'explorer.gitRollback',
    ];
    // modified with unstaged edits: everything of groups 1 and 2 is available
    expect(enabledIds(build())).toEqual([...ALL, ...REPO_WIDE]);

    // untracked file: no blame, no history, no revisions; a branch can still hold the path
    expect(
      enabledIds(
        build({ gitStatus: 'untracked', hasUnstagedChanges: true, hasUntrackedChanges: true }),
      ),
    ).toEqual([
      'explorer.gitCommit',
      'explorer.gitAdd',
      'explorer.gitAddToGitignore',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithBranch',
      'explorer.gitRollback',
      ...REPO_WIDE,
    ]);

    // staged-only new file: nothing left to add
    expect(
      enabledIds(build({ gitStatus: 'added', hasStagedChanges: true, hasUnstagedChanges: false })),
    ).toEqual([
      'explorer.gitCommit',
      'explorer.gitAddToGitignore',
      'explorer.gitBlame',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithRevision',
      'explorer.gitCompareWithBranch',
      'explorer.gitHistory',
      'explorer.gitShowCurrentRevision',
      'explorer.gitRollback',
      ...REPO_WIDE,
    ]);

    // clean tracked file: only inspection
    expect(enabledIds(build({ gitStatus: 'clean', hasUnstagedChanges: false }))).toEqual([
      'explorer.gitAddToGitignore',
      'explorer.gitBlame',
      'explorer.gitCompareWithRevision',
      'explorer.gitCompareWithBranch',
      'explorer.gitHistory',
      'explorer.gitShowCurrentRevision',
      ...REPO_WIDE,
    ]);

    // ignored file: the .gitignore toggle and the comparison with another branch
    expect(enabledIds(build({ gitStatus: 'ignored', hasUnstagedChanges: false }))).toEqual([
      'explorer.gitAddToGitignore',
      'explorer.gitCompareWithBranch',
      ...REPO_WIDE,
    ]);

    // folder with untracked children: no blame
    expect(
      enabledIds(
        build({
          isDir: true,
          gitStatus: 'untracked',
          hasUnstagedChanges: true,
          hasUntrackedChanges: true,
        }),
      ),
    ).toEqual([
      'explorer.gitCommit',
      'explorer.gitAdd',
      'explorer.gitAddToGitignore',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithBranch',
      'explorer.gitRollback',
      ...REPO_WIDE,
    ]);

    // repository root with changes: no .gitignore entry, no blame, no single-file revision
    expect(enabledIds(build({ isDir: true, isRepoRoot: true, relativePath: '' }))).toEqual([
      'explorer.gitCommit',
      'explorer.gitAdd',
      'explorer.gitShowDiff',
      'explorer.gitCompareWithRevision',
      'explorer.gitCompareWithBranch',
      'explorer.gitHistory',
      'explorer.gitRollback',
      ...REPO_WIDE,
    ]);

    // the .gitignore file itself cannot be added to .gitignore
    expect(
      byId(build({ isDotGitignore: true, fileName: '.gitignore' }), 'explorer.gitAddToGitignore')
        .disabled,
    ).toBe(true);
  });

  it('disables every repository command outside a Git repository and runs nothing', () => {
    const ran: GitContextMenuCommand[] = [];
    const items = build({ isGitRepo: false }, ran);
    // `Clone...` works without a repository; the hosting submenu only holds hints and Gist.
    expect(enabledIds(items)).toEqual([
      'explorer.gitAddToGitignore',
      'explorer.gitHosting',
      'explorer.gitClone',
    ]);
    for (const item of items.filter((entry) => entry.disabled)) {
      item.action?.();
    }
    expect(ran).toEqual([]);
  });

  it('routes each entry to its command', () => {
    const ran: GitContextMenuCommand[] = [];
    const items = build({ surface: 'editor', hasSelection: true }, ran);
    for (const item of items) {
      item.action?.();
    }
    expect(ran).toEqual([
      'commit',
      'add',
      'addToGitignore',
      'blame',
      'showDiff',
      'compareWithRevision',
      'compareWithBranchOrTag',
      'showHistory',
      'showHistorySelection',
      'showCurrentRevision',
      'rollback',
      'merge',
      'rebase',
      'branches',
      'newBranch',
      'newTag',
      'resetHead',
      'manageRemotes',
      'clone',
    ]);

    const ignoredRan: GitContextMenuCommand[] = [];
    byId(build({ gitStatus: 'ignored' }, ignoredRan), 'explorer.gitAddToGitignore').action?.();
    expect(ignoredRan).toEqual(['removeFromGitignore']);
  });

  it('shows the Show Diff shortcut only in the explorer and the blame check mark only in tab and editor', () => {
    const explorer = build({ showInlineBlame: true });
    expect(byId(explorer, 'explorer.gitAdd').shortcut).toBe('Alt+Cmd+A');
    expect(byId(explorer, 'explorer.gitShowDiff').shortcut).toBe('Cmd+D');
    expect(byId(explorer, 'explorer.gitRollback').shortcut).toBe('Alt+Cmd+Z');
    expect(byId(explorer, 'explorer.gitBlame').checked).toBeUndefined();

    const editor = build({ surface: 'editor', showInlineBlame: true });
    expect(byId(editor, 'ed.git.showDiff').shortcut).toBeUndefined();
    expect(byId(editor, 'ed.git.add').shortcut).toBe('Alt+Cmd+A');
    expect(byId(editor, 'ed.git.blame').checked).toBe(true);
    expect(byId(build({ surface: 'tab' }), 'tab.git.blame').checked).toBe(false);
  });

  it('Prompt 032: labels the revision entries and gates them by repository, kind and status', () => {
    const items = build();
    expect(byId(items, 'explorer.gitCompareWithRevision').label).toBe('Compare with Revision...');
    expect(byId(items, 'explorer.gitCompareWithBranch').label).toBe(
      'Compare with Branch or Tag...',
    );
    expect(byId(items, 'explorer.gitShowCurrentRevision').label).toBe('Show Current Revision');

    const disabled = (overrides: Partial<GitContextMenuTarget>, id: string): boolean =>
      byId(build(overrides), id).disabled === true;
    const REVISION = 'explorer.gitCompareWithRevision';
    const BRANCH = 'explorer.gitCompareWithBranch';
    const CURRENT = 'explorer.gitShowCurrentRevision';

    // Compare with Revision...: needs a repository and a tracked path
    expect(disabled({}, REVISION)).toBe(false);
    expect(disabled({ isDir: true }, REVISION)).toBe(false);
    expect(disabled({ isGitRepo: false }, REVISION)).toBe(true);
    expect(disabled({ gitStatus: 'untracked' }, REVISION)).toBe(true);
    expect(disabled({ gitStatus: 'ignored' }, REVISION)).toBe(true);

    // Compare with Branch or Tag...: only needs a repository
    expect(disabled({}, BRANCH)).toBe(false);
    expect(disabled({ isDir: true, isRepoRoot: true }, BRANCH)).toBe(false);
    expect(disabled({ gitStatus: 'untracked' }, BRANCH)).toBe(false);
    expect(disabled({ isGitRepo: false }, BRANCH)).toBe(true);

    // Show Current Revision: a tracked file, never a folder
    expect(disabled({}, CURRENT)).toBe(false);
    expect(disabled({ gitStatus: 'clean' }, CURRENT)).toBe(false);
    expect(disabled({ isDir: true }, CURRENT)).toBe(true);
    expect(disabled({ isGitRepo: false }, CURRENT)).toBe(true);
    expect(disabled({ gitStatus: 'untracked' }, CURRENT)).toBe(true);
    expect(disabled({ gitStatus: 'ignored' }, CURRENT)).toBe(true);

    // The three entries carry no shortcut on any surface.
    for (const surface of ['explorer', 'tab', 'editor'] as const) {
      const entries = build({ surface }).filter((item) =>
        /compareWith|currentRevision/i.test(item.id),
      );
      expect(entries.length).toBe(3);
      expect(entries.every((item) => item.shortcut === undefined)).toBe(true);
    }
  });

  it('reads the displayed shortcuts from the resolved keymap', () => {
    const resolved = new Map([
      ['git.add', 'Ctrl+Alt+A'],
      ['git.rollback', 'Ctrl+Alt+Z'],
      ['edit.duplicateLine', 'Ctrl+D'],
    ]);
    expect(gitMenuShortcuts(resolved)).toEqual({
      add: 'Ctrl+Alt+A',
      showDiff: undefined,
      rollback: 'Ctrl+Alt+Z',
    });
  });

  it('enables history for a selection only when text is selected in a tracked file', () => {
    const id = 'ed.git.showHistorySelection';
    expect(byId(build({ surface: 'editor' }), id).disabled).toBe(true);
    expect(byId(build({ surface: 'editor', hasSelection: true }), id).disabled).toBe(false);
    expect(
      byId(build({ surface: 'editor', hasSelection: true, gitStatus: 'untracked' }), id).disabled,
    ).toBe(true);
  });

  it('wraps the entries in one Git submenu per surface', () => {
    const i18n = TestBed.inject(I18nService);
    const submenu = buildGitContextSubmenu(target({ surface: 'tab' }), {
      t: (key) => i18n.t(key),
      run: () => undefined,
    });
    expect(submenu.id).toBe('tab.git');
    expect(submenu.label).toBe('Git');
    expect(submenu.icon).toBe('git-branch');
    expect(submenu.children?.length).toBe(24);
    expect(submenu.children?.every((child) => child.shortcut === undefined)).toBe(true);
  });

  it('translates every label into German', async () => {
    const i18n = TestBed.inject(I18nService);
    await i18n.setLocale('de');
    const items = build({ surface: 'editor', isDir: false });
    expect(items.map((item) => item.label)).toEqual([
      'Datei committen...',
      'Hinzufügen',
      'Zu .gitignore hinzufügen',
      'Mit Git Blame annotieren',
      'Diff anzeigen',
      'Mit Revision vergleichen...',
      'Mit Branch oder Tag vergleichen...',
      'Verlauf anzeigen',
      'Verlauf für Auswahl anzeigen',
      'Aktuelle Revision anzeigen',
      'Änderungen verwerfen...',
      'Push...',
      'Pull...',
      'Fetch',
      'Merge...',
      'Rebase...',
      'Branches...',
      'Neuer Branch...',
      'Neuer Tag...',
      'HEAD zurücksetzen...',
      'Änderungen zurückstellen (Stash)...',
      'Zurückgestellte Änderungen holen (Unstash)...',
      'Git-Hosting',
      'Remotes verwalten...',
      'Klonen...',
    ]);
    expect(byId(build({ isDir: true }), 'explorer.gitCommit').label).toBe(
      'Verzeichnis committen...',
    );
    await i18n.setLocale('en');
  });

  describe('Super-Editor tab and editor menus', () => {
    async function openEditor(context: EditorGitContext | null) {
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      const editor = fixture.componentInstance;
      const asked: (string | null)[] = [];
      if (context) {
        fixture.componentRef.setInput('gitContextResolver', (path: string | null) => {
          asked.push(path);
          return context;
        });
      }
      fixture.componentRef.setInput('showInlineBlame', false);
      fixture.detectChanges();
      await editor.ready;
      await editor.openFileAt('/repo/site/index.html', 1, 1, '<html></html>\n');
      fixture.detectChanges();
      const tab = editor.buffers().find((b) => b.path === '/repo/site/index.html');
      if (!tab) {
        throw new Error('tab not opened');
      }
      const events: EditorTabActionEvent[] = [];
      editor.tabActionRequested.subscribe((ev) => events.push(ev));
      const gitOf = (items: readonly ContextMenuItem[], id: string) => {
        const submenu = items.find((item) => item.id === id);
        if (!submenu?.children) {
          throw new Error(`${id} submenu missing`);
        }
        return submenu.children;
      };
      return { fixture, editor, tab, events, asked, gitOf };
    }

    const MODIFIED: EditorGitContext = {
      isGitRepo: true,
      isRepoRoot: false,
      relativePath: 'site/index.html',
      gitStatus: 'modified',
      hasStagedChanges: false,
      hasUnstagedChanges: true,
      hasUntrackedChanges: false,
      // Prompt 033: a repository with a remote, a stash entry and local changes.
      stashCount: 1,
      remoteCount: 1,
      repoHasLocalChanges: true,
      hostingProvider: 'github',
    };

    it('builds the tab Git submenu from the resolver facts and emits the tab actions', async () => {
      const { editor, tab, events, asked, gitOf } = await openEditor(MODIFIED);
      const git = gitOf(editor.menusTabsSvc.buildTabContextMenuItems(tab), 'tab.git');

      expect(asked).toContain('/repo/site/index.html');
      expect(git.map((item) => item.id)).toEqual([
        'tab.git.commit',
        'tab.git.add',
        'tab.git.addToGitignore',
        'tab.git.blame',
        'tab.git.showDiff',
        'tab.git.compareWithRevision',
        'tab.git.compareWithBranch',
        'tab.git.history',
        'tab.git.showCurrentRevision',
        'tab.git.rollback',
        ...syncGroupIds('tab.git'),
      ]);
      expect(git.every((item) => !item.disabled)).toBe(true);
      for (const id of [
        'tab.git.commit',
        'tab.git.add',
        'tab.git.showDiff',
        'tab.git.compareWithRevision',
        'tab.git.compareWithBranch',
        'tab.git.showCurrentRevision',
        'tab.git.rollback',
      ]) {
        git.find((item) => item.id === id)?.action?.();
      }
      expect(events.map((ev) => ev.action)).toEqual([
        'gitCommitFile',
        'gitAdd',
        'gitShowDiff',
        'gitCompareWithRevision',
        'gitCompareWithBranch',
        'gitShowCurrentRevision',
        'gitRollback',
      ]);
      expect(events.every((ev) => ev.path === '/repo/site/index.html')).toBe(true);
    });

    it('toggles inline blame in the editor itself when Annotate with Git Blame is picked', async () => {
      const { editor, tab, events, gitOf } = await openEditor(MODIFIED);
      const blameChanges: boolean[] = [];
      editor.showInlineBlame.subscribe((value) => blameChanges.push(value));

      const blame = gitOf(editor.menusTabsSvc.buildEditorContextMenuItems(), 'ed.git').find(
        (item) => item.id === 'ed.git.blame',
      );
      expect(blame?.checked).toBe(false);
      blame?.action?.();

      expect(editor.showInlineBlame()).toBe(true);
      expect(blameChanges).toEqual([true]);
      expect(events.map((ev) => ev.action)).toEqual(['gitAnnotateBlame']);
      const again = gitOf(editor.menusTabsSvc.buildTabContextMenuItems(tab), 'tab.git').find(
        (item) => item.id === 'tab.git.blame',
      );
      expect(again?.checked).toBe(true);
    });

    it('disables the repository commands when the host provides no Git facts', async () => {
      const { editor, tab, events, gitOf } = await openEditor(null);
      const tabGit = gitOf(editor.menusTabsSvc.buildTabContextMenuItems(tab), 'tab.git');
      const editorGit = gitOf(editor.menusTabsSvc.buildEditorContextMenuItems(), 'ed.git');

      expect(tabGit.filter((item) => !item.disabled).map((item) => item.id)).toEqual([
        'tab.git.addToGitignore',
        'tab.git.hosting',
        'tab.git.clone',
      ]);
      expect(editorGit.filter((item) => !item.disabled).map((item) => item.id)).toEqual([
        'ed.git.addToGitignore',
        'ed.git.hosting',
        'ed.git.clone',
      ]);
      for (const item of [...tabGit, ...editorGit].filter((entry) => entry.disabled)) {
        item.action?.();
      }
      expect(events).toEqual([]);
    });
  });
});
