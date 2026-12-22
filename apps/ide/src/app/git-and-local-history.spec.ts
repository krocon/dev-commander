import { TestBed } from '@angular/core/testing';
import { FileCompareComponent, FileCompareSaveEvent } from '@dev-commander/file-compare';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import { GIT_BACKEND_API, InMemoryGitBackend } from '@dev-commander/git-browser/backend';
import { LocalHistoryDialogComponent } from '@dev-commander/ide-workbench/local-history';
import {
  BrowserWorkspaceBackendFake,
  LocalHistoryLabelCreatedEvent,
  LocalHistoryRevertEvent,
  WORKSPACE_BACKEND_API,
} from '@dev-commander/ide-workbench/tokens';
import {
  buildEditorContextMenu,
  buildEditorGitSubmenu,
  buildTabContextMenu,
} from '@dev-commander/super-editor';
import { ActionCatalogService, ContextMenuItem, I18nService } from '@dev-commander/ui-kit';
import { vi } from 'vitest';
import { IdeWorkbenchController } from './workbench/ide-workbench.controller';
import type { GitBrowserHandle } from './workbench/workbench.handles';

async function flushUi(fixture?: {
  detectChanges(): void;
  whenStable(): Promise<unknown>;
}): Promise<void> {
  await Promise.resolve();
  await new Promise((r) => setTimeout(r, 10));
  if (fixture) {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }
}

describe('Git Show History, Local History & Enhanced File Compare', () => {
  beforeEach(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  it('supports embedded WebStorm compare mode, collapsible equal lines, read-only locks, partial hunk apply, and binary hex preview', async () => {
    const fixture = TestBed.createComponent(FileCompareComponent);
    const cmp = fixture.componentInstance;

    const leftLines = Array.from({ length: 30 }, (_, i) => `line ${i + 1} content`);
    const rightLines = [...leftLines];
    rightLines[1] = 'line 2 MODIFIED content';
    rightLines[28] = 'line 29 MODIFIED content';

    fixture.componentRef.setInput('embedded', true);
    fixture.componentRef.setInput('leftReadOnly', true);
    fixture.componentRef.setInput('rightReadOnly', false);
    fixture.componentRef.setInput('showApplyButton', true);
    fixture.componentRef.setInput('collapseUnchanged', true);
    fixture.componentRef.setInput('leftLabel', 'Before 12/5/26, 2:37 PM');
    fixture.componentRef.setInput('rightLabel', 'Current');
    fixture.componentRef.setInput('leftContent', leftLines.join('\n'));
    fixture.componentRef.setInput('rightContent', rightLines.join('\n'));
    fixture.detectChanges();
    await flushUi(fixture);

    // Compact embedded toolbar + WebStorm difference counter + read-only lock icon
    const toolbar = fixture.nativeElement.querySelector(
      '.dc-fc-controls.embedded-controls',
    ) as HTMLElement | null;
    expect(toolbar).toBeTruthy();
    expect(toolbar?.textContent).toContain('2 differences');
    expect(
      fixture.nativeElement.querySelector('.dc-fc-pane-header dc-icon[name="lock"]'),
    ).toBeTruthy();

    // Collapsible unchanged context lines show a clickable skip gap
    const skipBtn = fixture.nativeElement.querySelector(
      '.dc-fc-skip-btn',
    ) as HTMLButtonElement | null;
    expect(skipBtn).toBeTruthy();
    expect(skipBtn?.textContent).toContain('equal lines');
    skipBtn?.click();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.dc-fc-skip-btn')).toBeNull();

    // Partial hunk revert emits rightApplyRequested when clicking Apply Changes
    const applied: string[] = [];
    cmp.rightApplyRequested.subscribe((text) => applied.push(text));
    const hunks = cmp.diffResult().hunks;
    expect(hunks.length).toBeGreaterThan(0);
    await cmp.applyHunkToRight(hunks[0]);
    fixture.detectChanges();
    expect(cmp.rightDirty()).toBe(true);
    cmp.emitRightApply();
    expect(applied.length).toBe(1);
    expect(applied[0]).toContain('line 2 content');

    // Binary NUL-byte fallback renders hex dump preview instead of mangling bytes
    fixture.componentRef.setInput('leftContent', '\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR');
    fixture.componentRef.setInput('rightContent', '\x89PNG\r\n\x1a\n\x00\x00\x00\rIEND');
    fixture.detectChanges();
    await flushUi(fixture);
    expect(cmp.isBinaryDiff()).toBe(true);
    const hexPreview = fixture.nativeElement.querySelector(
      '.dc-fc-binary-view',
    ) as HTMLElement | null;
    expect(hexPreview).toBeTruthy();
    expect(hexPreview?.textContent).toContain('Binary files differ');
  });

  it('opens closable History: <filename> tabs in GitBrowserComponent with Branch: HEAD, selection range, diff switcher, and restore', async () => {
    const gitBackend = new InMemoryGitBackend();
    TestBed.configureTestingModule({
      providers: [{ provide: GIT_BACKEND_API, useValue: gitBackend }],
    });
    const fixture = TestBed.createComponent(GitBrowserComponent);
    const git = fixture.componentInstance;
    fixture.detectChanges();
    await flushUi(fixture);

    const savedEvents: FileCompareSaveEvent[] = [];
    git.saveFileRequested.subscribe((ev) => savedEvents.push(ev));

    git.openFileHistory('package.json', { startLine: 10, endLine: 25 });
    fixture.detectChanges();
    await flushUi(fixture);

    expect(git.fileHistoryTabs().length).toBe(1);
    const tab = git.fileHistoryTabs()[0];
    expect(tab.title).toBe('History: package.json (L10-25)');
    expect(git.activeHistoryTabId()).toBe(tab.id);

    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toContain('History: package.json');
    expect(el.textContent).toContain('Branch: HEAD');
    expect(el.textContent).toContain('Lines 10-25');

    // History tab renders the embedded right-hand diff pane with <dc-file-compare>
    const diffPane = el.querySelector('.dc-gh-right dc-file-compare');
    expect(diffPane).toBeTruthy();

    // Closing the tab returns to standard Git Log tab
    git.closeFileHistoryTab(tab.id);
    fixture.detectChanges();
    expect(git.fileHistoryTabs().length).toBe(0);
    expect(git.activeHistoryTabId()).toBeNull();
  });

  it('renders WebStorm Local History dialog with search by content, Put Label, side-by-side compare, and revert', async () => {
    const workspaceFake = new BrowserWorkspaceBackendFake();
    const targetPath = '/workspace/dev-commander/package.json';
    await workspaceFake.recordHistorySnapshot(
      targetPath,
      '{\n  "name": "dev-commander",\n  "version": "0.1.0-alpha"\n}\n',
      'save',
      'Alpha baseline',
    );
    await workspaceFake.recordHistorySnapshot(
      targetPath,
      '{\n  "name": "dev-commander",\n  "version": "0.2.0-beta"\n}\n',
      'externalChange',
      'External change',
    );

    TestBed.configureTestingModule({
      providers: [{ provide: WORKSPACE_BACKEND_API, useValue: workspaceFake }],
    });
    const fixture = TestBed.createComponent(LocalHistoryDialogComponent);
    const cmp = fixture.componentInstance;
    const reverted: LocalHistoryRevertEvent[] = [];
    const labels: LocalHistoryLabelCreatedEvent[] = [];
    cmp.reverted.subscribe((ev) => reverted.push(ev));
    cmp.labelCreated.subscribe((ev) => labels.push(ev));

    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('mode', 'file');
    fixture.componentRef.setInput('filePath', targetPath);
    fixture.componentRef.setInput('projectRoot', '/workspace/dev-commander');
    fixture.componentRef.setInput(
      'currentBufferContent',
      '{\n  "name": "dev-commander",\n  "version": "0.3.0-current"\n}\n',
    );
    fixture.detectChanges();
    await flushUi(fixture);

    expect(cmp.dialogTitle()).toBe('Local History: package.json');
    expect(cmp.snapshots().length).toBeGreaterThanOrEqual(2);
    expect(cmp.leftCompareLabel()).toContain('Before ');
    expect(cmp.rightCompareLabel()).toBe('Current');

    // Search by content filters to the matching revision
    cmp.onSearchInput({ target: { value: '0.1.0-alpha' } } as unknown as Event);
    await new Promise((r) => setTimeout(r, 220));
    await flushUi(fixture);
    expect(cmp.snapshots().length).toBe(1);
    expect(cmp.snapshots()[0]?.label).toBe('Alpha baseline');

    // Put Label persists a new milestone snapshot
    cmp.onSearchInput({ target: { value: '' } } as unknown as Event);
    await new Promise((r) => setTimeout(r, 220));
    await flushUi(fixture);
    cmp.toggleLabelForm();
    cmp.labelDraft.set('Before Refactor');
    await cmp.submitQuickLabel({ preventDefault: () => undefined } as Event);
    await flushUi(fixture);
    expect(labels.length).toBe(1);
    expect(labels[0]?.label).toBe('Before Refactor');

    // Revert emits the selected snapshot content
    const alphaSnap = cmp.snapshots().find((s) => s.label === 'Alpha baseline');
    expect(alphaSnap).toBeTruthy();
    if (alphaSnap) {
      cmp.selectedSnapshot.set(alphaSnap);
      await flushUi(fixture);
      await cmp.revertSelectedRevision();
      expect(reverted.length).toBe(1);
      expect(reverted[0]?.content).toContain('0.1.0-alpha');
    }

    // Project History mode shows cross-file snapshots
    fixture.componentRef.setInput('mode', 'project');
    fixture.detectChanges();
    await flushUi(fixture);
    expect(cmp.dialogTitle()).toBe('Local History: dev-commander');
    expect(cmp.snapshots().length).toBeGreaterThanOrEqual(2);
  });

  it('exposes WebStorm Local History and Git submenus in Editor & Tab context menus and wires workbench actions', async () => {
    TestBed.configureTestingModule({
      providers: [IdeWorkbenchController],
    });
    const noop = () => undefined;
    const called: string[] = [];
    const editorItemsNoSel = buildEditorContextMenu({
      openPeekDefinition: noop,
      openInlineRename: noop,
      toggleCodeActions: noop,
      cutSelection: noop,
      copySelection: noop,
      pasteFromClipboard: noop,
      openClipboardHistory: noop,
      compareWithClipboard: () => called.push('compareWithClipboard'),
      compareWithClipboardLabel: 'Compare with Clipboard',
      foldAll: noop,
      unfoldAll: noop,
      hasSelection: false,
      onLocalHistoryShow: () => called.push('lh.show'),
      onLocalHistoryShowSelection: () => called.push('lh.sel'),
      onLocalHistoryShowProject: () => called.push('lh.proj'),
      onLocalHistoryRecentChanges: () => called.push('lh.recent'),
      onLocalHistoryPutLabel: () => called.push('lh.label'),
      gitMenu: buildEditorGitSubmenu(
        { title: 'app.ts', path: '/workspace/dev-commander/app.ts' },
        {
          surface: 'editor',
          context: {
            isGitRepo: true,
            isRepoRoot: false,
            relativePath: 'app.ts',
            gitStatus: 'modified',
            hasStagedChanges: false,
            hasUnstagedChanges: true,
            hasUntrackedChanges: false,
          },
          hasSelection: false,
          showInlineBlame: false,
          t: (key) => TestBed.inject(I18nService).t(key),
          toggleInlineBlame: () => called.push('blame.toggle'),
          emit: (action, payload) => called.push(payload ? `${action}:${payload}` : action),
        },
      ),
    });

    const lhMenu = editorItemsNoSel.find((i: ContextMenuItem) => i.id === 'ed.localHistory');
    expect(lhMenu?.children?.map((c) => c.label)).toEqual([
      'Show History...',
      'Show History for Selection...',
      'Show Project History...',
      'Recent Changes',
      'Put Label...',
    ]);
    expect(lhMenu?.children?.[1]?.disabled).toBe(true);

    const gitMenu = editorItemsNoSel.find((i: ContextMenuItem) => i.id === 'ed.git');
    expect(gitMenu?.children?.map((c) => c.label)).toEqual([
      'Commit File...',
      'Add',
      'Add to .gitignore',
      'Annotate with Git Blame',
      'Show Diff',
      'Compare with Revision...',
      'Compare with Branch or Tag...',
      'Show History',
      'Show History for Selection',
      'Show Current Revision',
      'Rollback...',
      // Prompt 033: groups 3 to 7
      'Push...',
      'Pull...',
      'Fetch',
      'Merge...',
      'Rebase...',
      'Branches...',
      'New Branch...',
      'New Tag...',
      'Reset HEAD...',
      'Stash Changes...',
      'Unstash Changes...',
      'Git Hosting',
      'Manage Remotes...',
      'Clone...',
    ]);
    // `Show History for Selection` (now index 8) stays disabled without a selection.
    expect(gitMenu?.children?.[8]?.label).toBe('Show History for Selection');
    expect(gitMenu?.children?.[8]?.disabled).toBe(true);
    for (const child of gitMenu?.children ?? []) {
      child.action?.();
    }
    expect(called).toEqual([
      'gitCommitFile',
      'gitAdd',
      'addToIgnoreFile:.gitignore',
      'blame.toggle',
      'gitAnnotateBlame',
      'gitShowDiff',
      'gitCompareWithRevision',
      'gitCompareWithBranch',
      'gitShowHistory',
      'gitShowCurrentRevision',
      'gitRollback',
      // Prompt 033: the enabled entries of groups 3 to 7 (no remote, stash or facts given)
      'gitCommand:merge',
      'gitCommand:rebase',
      'gitCommand:branches',
      'gitCommand:newBranch',
      'gitCommand:newTag',
      'gitCommand:resetHead',
      'gitCommand:manageRemotes',
      'gitCommand:clone',
    ]);
    called.length = 0;
    // Prompt 036: Compare with Clipboard follows the Git submenu and runs its callback.
    const ids = editorItemsNoSel.map((i: ContextMenuItem) => i.id);
    expect(ids.indexOf('ed.compareClip')).toBe(ids.indexOf('ed.git') + 1);
    editorItemsNoSel.find((i: ContextMenuItem) => i.id === 'ed.compareClip')?.action?.();
    expect(called).toEqual(['compareWithClipboard']);
    called.length = 0;

    const tabMenu = buildTabContextMenu(
      {
        id: 'b1',
        title: 'package.json',
        path: '/workspace/dev-commander/package.json',
        language: 'json',
        dirty: false,
        lineCount: 40,
        lineEnding: 'lf',
        encoding: 'utf8',
        indentStyle: { useTabs: false, size: 2 },
      },
      {
        orderedBuffers: [],
        hasClosedTabs: false,
        isReadOnly: false,
        isTabPinned: () => false,
        hasFileTypeOverride: () => false,
        isTabIgnoredInFile: () => false,
        closeTab: noop,
        closeOtherTabs: noop,
        closeAllTabs: noop,
        closeTabsToLeft: noop,
        closeTabsToRight: noop,
        closeSavedTabs: noop,
        closeUnmodifiedTabs: noop,
        closeIgnoredTabs: noop,
        reopenClosedTab: noop,
        openSplitForTab: noop,
        splitAndMove: noop,
        pinTab: noop,
        toggleReadOnly: noop,
        openFileTypePicker: noop,
        revertFileTypeOverride: noop,
        toggleIgnoreFileForTab: noop,
        emitTabAction: (action) => called.push(action),
      },
    );
    const tabLh = tabMenu.find((i) => i.id === 'tab.localHistory');
    expect(tabLh?.children?.length).toBe(4);

    // Verify IdeWorkbenchController wires all Local History & Git History actions
    const wb = TestBed.inject(IdeWorkbenchController);
    await wb.init();
    const openFileHistorySpy = vi.fn();
    wb.gitBrowserRef.set({
      setTab: vi.fn(),
      setWorkingPreviewMode: vi.fn().mockResolvedValue(undefined),
      openNewBranchFlow: vi.fn(),
      focusBranchesPane: vi.fn(),
      openCreateTagDialog: vi.fn(),
      openMergeDialog: vi.fn(),
      openResetHeadDialog: vi.fn(),
      filterByFilePath: vi.fn(),
      openFileHistory: openFileHistorySpy,
      openManageRemotesDialog: vi.fn().mockResolvedValue(undefined),
      openCommitForPath: vi.fn(),
      openChangesForPath: vi.fn(),
      reloadStatus: vi.fn().mockResolvedValue(undefined),
    } satisfies GitBrowserHandle);

    const catalog = TestBed.inject(ActionCatalogService);
    catalog.execute('file.localHistory');
    expect(wb.localHistoryDialogOpen()).toBe(true);
    expect(wb.localHistoryMode()).toBe('file');

    catalog.execute('file.localHistoryProject');
    expect(wb.localHistoryMode()).toBe('project');

    catalog.execute('file.recentChanges');
    expect(wb.localHistoryMode()).toBe('recentChanges');

    wb.onEditorTabAction({
      action: 'localHistoryShowSelection',
      bufferId: 'b1',
      title: 'package.json',
      path: '/workspace/dev-commander/package.json',
      selectionStartLine: 5,
      selectionEndLine: 15,
    });
    expect(wb.localHistoryMode()).toBe('selection');
    expect(wb.localHistorySelectionRange()).toEqual({ startLine: 5, endLine: 15 });

    wb.onEditorTabAction({
      action: 'gitShowHistorySelection',
      bufferId: 'b1',
      title: 'package.json',
      path: '/workspace/dev-commander/package.json',
      selectionStartLine: 12,
      selectionEndLine: 24,
    });
    // The Git context actions load on first use, so the handler finishes asynchronously.
    await wb.gitActions.idle();
    expect(openFileHistorySpy).toHaveBeenCalledWith('package.json', {
      startLine: 12,
      endLine: 24,
    });
  });

  it('pushes refreshed Git status into the open GitBrowserComponent and shows staging hint when files are unstaged', async () => {
    const { GitBrowserComponent } = await import('@dev-commander/git-browser');
    await TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [IdeWorkbenchController],
    }).compileComponents();

    const applyExternalStatusSpy = vi.fn();
    const wb = TestBed.inject(IdeWorkbenchController);
    await wb.init();
    const root = wb.computed.activeProjectRoot() || '/workspace/dev-commander';
    wb.gitBrowserRef.set({
      setTab: vi.fn(),
      setWorkingPreviewMode: vi.fn().mockResolvedValue(undefined),
      openNewBranchFlow: vi.fn(),
      focusBranchesPane: vi.fn(),
      openCreateTagDialog: vi.fn(),
      openMergeDialog: vi.fn(),
      openResetHeadDialog: vi.fn(),
      filterByFilePath: vi.fn(),
      openFileHistory: vi.fn(),
      openManageRemotesDialog: vi.fn().mockResolvedValue(undefined),
      openCommitForPath: vi.fn(),
      openChangesForPath: vi.fn(),
      reloadStatus: vi.fn().mockResolvedValue(undefined),
      applyExternalStatus: applyExternalStatusSpy,
    } satisfies GitBrowserHandle);

    await wb.git.refreshGitStatusesOnly(root);
    expect(applyExternalStatusSpy).toHaveBeenCalledWith(
      root,
      expect.objectContaining({ files: expect.any(Array) }),
    );

    const fixture = TestBed.createComponent(GitBrowserComponent);
    fixture.componentRef.setInput('repoPath', '/workspace/demo-repo');
    fixture.detectChanges();
    await fixture.whenStable();

    const gb = fixture.componentInstance;
    gb.setTab('commit');
    gb.applyExternalStatus('/workspace/demo-repo', {
      branch: 'main',
      ahead: 0,
      behind: 0,
      detached: false,
      hasConflicts: false,
      files: [{ path: 'css2/index.css', status: 'deleted', staged: false, unstaged: true }],
    });
    gb.commitMessage.set('folder deleted');
    fixture.detectChanges();

    expect(gb.dirtyCount()).toBe(1);
    expect(gb.stagedCount()).toBe(0);
    expect(gb.canCommit()).toBe(false);
    const el = fixture.nativeElement as HTMLElement;
    const hint = el.querySelector('[data-testid="git-commit-disabled-hint"]');
    expect(hint?.textContent).toContain('Stage All');
  });

  it('opens WebStorm-style Commit sidebar in left dock on git.commit and auto-stages checked files on Commit & Push', async () => {
    const { GitCommitSidebarComponent, GIT_BACKEND_API } =
      await import('@dev-commander/git-browser');
    const stagePathsSpy = vi.fn().mockResolvedValue(2);
    const unstagePathsSpy = vi.fn().mockResolvedValue(undefined);
    const commitSpy = vi.fn().mockResolvedValue('abc1234');
    const pushSpy = vi.fn().mockResolvedValue('ok');
    let currentFiles = [
      { path: 'src/a.ts', status: 'modified' as const, staged: false, unstaged: true },
      { path: 'src/b.ts', status: 'deleted' as const, staged: false, unstaged: true },
    ];
    const mockBackend = {
      getStatus: vi.fn(async () => ({
        branch: 'main',
        ahead: 0,
        behind: 0,
        detached: false,
        hasConflicts: false,
        files: currentFiles,
      })),
      stagePaths: stagePathsSpy,
      unstagePaths: unstagePathsSpy,
      stageFile: vi.fn(),
      unstageFile: vi.fn(),
      commit: vi.fn(async (repo: string, msg: string, amend?: boolean) => {
        currentFiles = [];
        return commitSpy(repo, msg, amend);
      }),
      push: pushSpy,
      suggestCommitMessage: vi.fn(async () => 'chore: update files'),
    };

    await TestBed.configureTestingModule({
      imports: [GitCommitSidebarComponent],
      providers: [IdeWorkbenchController, { provide: GIT_BACKEND_API, useValue: mockBackend }],
    }).compileComponents();

    // git.commit (Cmd+K) switches the left dock to the Commit tool window over the Project tree.
    const wb = TestBed.inject(IdeWorkbenchController);
    await wb.init();
    TestBed.inject(ActionCatalogService).execute('git.commit');
    expect(wb.layoutService.leftDock().open).toBe(true);
    expect(wb.layoutService.leftDock().primaryToolId).toBe('commit');

    const fixture = TestBed.createComponent(GitCommitSidebarComponent);
    fixture.componentRef.setInput('repoPath', '/workspace/demo');
    const diffSpy = vi.fn();
    const committedSpy = vi.fn();
    fixture.componentInstance.fileDiffRequested.subscribe(diffSpy);
    fixture.componentInstance.committed.subscribe(committedSpy);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const sidebar = fixture.componentInstance;
    const el = fixture.nativeElement as HTMLElement;
    // All changed files are checked by default (WebStorm changelist workflow).
    expect(sidebar.selectedFiles().length).toBe(2);
    expect(sidebar.allSelected()).toBe(true);

    // Clicking a file requests its diff immediately.
    el.querySelector<HTMLButtonElement>('[data-commit-file="src/a.ts"] .dc-cs-file-btn')?.click();
    expect(diffSpy).toHaveBeenCalledWith('src/a.ts');

    // Entering a commit message enables both Commit and Commit and Push immediately (no separate Stage All click needed).
    const textarea = el.querySelector<HTMLTextAreaElement>(
      '[data-testid="commit-sidebar-message"]',
    );
    textarea!.value = 'feat: webstorm commit sidebar';
    textarea!.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    const commitBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="commit-sidebar-commit-btn"]',
    );
    const commitPushBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="commit-sidebar-commit-push-btn"]',
    );
    expect(commitBtn?.disabled).toBe(false);
    expect(commitPushBtn?.disabled).toBe(false);

    // Clicking Commit and Push automatically stages checked files, commits, and pushes.
    commitPushBtn?.click();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    expect(stagePathsSpy).toHaveBeenCalledWith('/workspace/demo', ['src/a.ts', 'src/b.ts']);
    expect(commitSpy).toHaveBeenCalledWith(
      '/workspace/demo',
      'feat: webstorm commit sidebar',
      false,
    );
    expect(pushSpy).toHaveBeenCalledWith('/workspace/demo');
    expect(committedSpy).toHaveBeenCalledWith({
      message: 'feat: webstorm commit sidebar',
      pushed: true,
    });
  });
});
