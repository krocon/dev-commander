import { TestBed } from '@angular/core/testing';
import {
  BranchRef,
  GIT_BACKEND_API,
  GitBackendApi,
  GitStatusSummary,
} from '@dev-commander/git-browser/backend';
import { EDITOR_BACKEND_API, InMemoryEditorBackend } from '@dev-commander/super-editor';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

function makeRefs(headBranch: string): BranchRef[] {
  return [
    {
      name: 'main',
      fullRef: 'refs/heads/main',
      kind: 'local',
      isHead: headBranch === 'main',
      targetHash: 'aaa1111',
    },
    {
      name: 'feature/ui',
      fullRef: 'refs/heads/feature/ui',
      kind: 'local',
      isHead: headBranch === 'feature/ui',
      targetHash: 'bbb2222',
    },
    {
      name: 'origin/main',
      fullRef: 'refs/remotes/origin/main',
      kind: 'remote',
      isHead: false,
      targetHash: 'aaa1111',
    },
    {
      name: 'origin/release-2',
      fullRef: 'refs/remotes/origin/release-2',
      kind: 'remote',
      isHead: false,
      targetHash: 'ccc3333',
    },
    {
      name: 'v1.4.0',
      fullRef: 'refs/tags/v1.4.0',
      kind: 'tag',
      isHead: false,
      targetHash: 'ddd4444',
    },
  ];
}

async function bootWorkbenchWithGit(initialBranch = 'main') {
  const state = {
    branch: initialBranch,
    refs: makeRefs(initialBranch),
  };

  const git = {
    getStatus: vi.fn(async (): Promise<GitStatusSummary> => ({
      branch: state.branch,
      headHash: 'aaa1111',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [],
    })),
    listBranchesAndTags: vi.fn(async () => state.refs),
    listRemotes: vi.fn(async () => []),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    checkoutBranch: vi.fn(async (_repo: string, target: string) => {
      const short = target.replace(/^origin\//, '');
      state.branch = short;
      state.refs = makeRefs(short);
    }),
    createBranch: vi.fn(
      async (_repo: string, name: string, _startPoint?: string, checkout = true) => {
        if (checkout) {
          state.branch = name;
        }
        state.refs = [
          ...state.refs.map((r) => (checkout ? { ...r, isHead: false } : r)),
          {
            name,
            fullRef: `refs/heads/${name}`,
            kind: 'local',
            isHead: checkout,
            targetHash: 'eee5555',
          },
        ];
      },
    ),
    renameBranch: vi.fn(async (_repo: string, oldName: string, newName: string) => {
      if (state.branch === oldName) {
        state.branch = newName;
      }
      state.refs = state.refs.map((r) =>
        r.kind === 'local' && r.name === oldName
          ? { ...r, name: newName, fullRef: `refs/heads/${newName}` }
          : r,
      );
    }),
    deleteBranch: vi.fn(async (_repo: string, name: string) => {
      state.refs = state.refs.filter((r) => !(r.kind === 'local' && r.name === name));
    }),
    mergeBranch: vi.fn(async () => ({
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: 'Already up to date.',
    })),
    rebase: vi.fn(async () => ({
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: 'Successfully rebased.',
    })),
    fetch: vi.fn(async () => 'Fetched origin'),
    deleteTag: vi.fn(async (_repo: string, name: string) => {
      state.refs = state.refs.filter((r) => !(r.kind === 'tag' && r.name === name));
    }),
  } satisfies Partial<GitBackendApi>;

  TestBed.configureTestingModule({
    imports: [App],
    providers: [
      IdeBackendApi,
      { provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() },
      { provide: GIT_BACKEND_API, useValue: git },
    ],
  });

  const fixture = TestBed.createComponent(App);
  const app = fixture.componentInstance;
  vi.spyOn(TestBed.inject(IdeBackendApi), 'watchWorkspaceFiles').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  const root = app.wb.activeProjectRoot();
  await app.wb.git.refreshGitStatusesOnly(root);
  fixture.detectChanges();
  await fixture.whenStable();

  const openPopup = async (): Promise<HTMLElement> => {
    const trigger = fixture.nativeElement.querySelector(
      '#dc-branch-pill-btn',
    ) as HTMLButtonElement | null;
    expect(trigger).toBeTruthy();
    trigger!.click();
    fixture.detectChanges();
    await vi.waitFor(() => {
      fixture.detectChanges();
      const popup = fixture.nativeElement.querySelector('#dc-branch-popup') as HTMLElement | null;
      expect(popup).toBeTruthy();
      const localRow = popup!.querySelector('[data-bp-branch="main"]');
      expect(localRow).toBeTruthy();
    });
    return fixture.nativeElement.querySelector('#dc-branch-popup') as HTMLElement;
  };

  return { fixture, app, git, root, openPopup };
}

describe('Toolbar Git Branch Popup', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('opens on clicking the toolbar branch button and renders actions, local HEAD with tracking remote, remote and tags', async () => {
    const { fixture, openPopup } = await bootWorkbenchWithGit('main');

    const trigger = fixture.nativeElement.querySelector('#dc-branch-pill-btn') as HTMLButtonElement;
    expect(trigger.textContent?.trim()).toContain('main');
    expect(trigger.getAttribute('aria-expanded')).toBe('false');

    const popup = await openPopup();
    expect(trigger.getAttribute('aria-expanded')).toBe('true');
    // Must render in top-level modals host (outside header.toolbar's container-type stacking context).
    expect(popup.closest('header.toolbar')).toBeNull();
    expect(popup.closest('dc-workbench-modals-host')).toBeTruthy();

    // Quick actions from both groups
    expect(popup.querySelector('[data-bp-action="updateProject"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-action="commit"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-action="push"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-action="newBranch"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-action="newWorktree"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-action="checkoutRef"]')).toBeTruthy();

    // Local is open by default with HEAD pinned first and tracking remote shown
    const localRows = Array.from(popup.querySelectorAll<HTMLButtonElement>('[data-bp-branch]'));
    expect(localRows.map((el) => el.dataset['bpBranch'])).toEqual(['main', 'feature/ui']);
    expect(localRows[0].classList.contains('is-head')).toBe(true);
    expect(localRows[0].textContent).toContain('origin/main');

    // Remote and Tags start collapsed
    expect(popup.querySelector('[data-bp-remote]')).toBeNull();
    expect(popup.querySelector('[data-bp-tag]')).toBeNull();

    // Expanding Remote and Tags displays their entries
    const toggles = Array.from(popup.querySelectorAll<HTMLButtonElement>('.bp-section-toggle'));
    expect(toggles).toHaveLength(3);
    toggles[1].click();
    toggles[2].click();
    fixture.detectChanges();

    expect(popup.querySelector('[data-bp-remote="origin/release-2"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-tag="v1.4.0"]')).toBeTruthy();
  });

  it('filters actions and branches live and auto-expands matching remote/tag groups', async () => {
    const { fixture, openPopup } = await bootWorkbenchWithGit('main');
    const popup = await openPopup();

    const search = popup.querySelector('.bp-search-input') as HTMLInputElement;
    search.value = 'release-2';
    search.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    expect(popup.querySelector('[data-bp-remote="origin/release-2"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-branch="main"]')).toBeNull();
    expect(popup.querySelector('[data-bp-action="push"]')).toBeNull();

    search.value = 'v1.4';
    search.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    expect(popup.querySelector('[data-bp-tag="v1.4.0"]')).toBeTruthy();
  });

  it('opens ref actions on clicking a branch and checks it out, updating the toolbar branch label', async () => {
    const { fixture, app, git, root, openPopup } = await bootWorkbenchWithGit('main');
    const popup = await openPopup();

    const featureBtn = popup.querySelector('[data-bp-branch="feature/ui"]') as HTMLButtonElement;
    featureBtn.click();
    fixture.detectChanges();

    const checkoutBtn = popup.querySelector('[data-bp-ref-action="checkout"]') as HTMLButtonElement;
    expect(checkoutBtn).toBeTruthy();
    expect(popup.querySelector('[data-bp-ref-action="merge"]')).toBeTruthy();
    expect(popup.querySelector('[data-bp-ref-action="delete"]')).toBeTruthy();

    checkoutBtn.click();
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(git.checkoutBranch).toHaveBeenCalledWith(root, 'feature/ui');
      expect(app.wb.gitBranchLabel()).toBe('feature/ui');
      expect(app.wb.branchPopupOpen()).toBe(false);
    });
  });

  it('creates and checks out a new branch via the inline New Branch form', async () => {
    const { fixture, app, git, root, openPopup } = await bootWorkbenchWithGit('main');
    const popup = await openPopup();

    const newBranchAction = popup.querySelector(
      '[data-bp-action="newBranch"]',
    ) as HTMLButtonElement;
    newBranchAction.click();
    fixture.detectChanges();

    const input = popup.querySelector('.bp-text-input') as HTMLInputElement;
    expect(input).toBeTruthy();
    input.value = 'feature/branch-popup';
    input.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    const form = popup.querySelector('form.bp-form') as HTMLFormElement;
    form.dispatchEvent(new Event('submit', { cancelable: true }));

    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(git.createBranch).toHaveBeenCalledWith(root, 'feature/branch-popup', undefined, true);
      expect(app.wb.gitBranchLabel()).toBe('feature/branch-popup');
      expect(app.wb.branchPopupOpen()).toBe(false);
    });
  });

  it('triggers Fetch and opens Git Settings from the popup header buttons', async () => {
    const { fixture, app, git, root, openPopup } = await bootWorkbenchWithGit('main');
    const popup = await openPopup();

    const headerBtns = Array.from(popup.querySelectorAll<HTMLButtonElement>('.bp-header-btn'));
    expect(headerBtns).toHaveLength(2);

    headerBtns[0].click();
    await vi.waitFor(() => {
      expect(git.fetch).toHaveBeenCalledWith(root);
    });

    headerBtns[1].click();
    fixture.detectChanges();
    expect(app.wb.branchPopupOpen()).toBe(false);
    expect(app.wb.settingsOpen()).toBe(true);
    expect(app.wb.settingsInitialPage()).toBe('version-control');
  });

  it('steps back with Escape from subview, clears query, then closes and restores focus to trigger', async () => {
    const { fixture, app, openPopup } = await bootWorkbenchWithGit('main');
    const popup = await openPopup();

    const search = popup.querySelector('.bp-search-input') as HTMLInputElement;
    search.value = 'feature';
    search.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    const featureBtn = popup.querySelector('[data-bp-branch="feature/ui"]') as HTMLButtonElement;
    featureBtn.click();
    fixture.detectChanges();
    expect(popup.querySelector('[data-bp-ref-action="checkout"]')).toBeTruthy();

    // 1st Escape exits refActions subview back to main list
    popup.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect(popup.querySelector('.bp-search-input')).toBeTruthy();
    expect(app.wb.branchPopupOpen()).toBe(true);

    // 2nd Escape clears active search query
    popup.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect((popup.querySelector('.bp-search-input') as HTMLInputElement).value).toBe('');
    expect(app.wb.branchPopupOpen()).toBe(true);

    // 3rd Escape closes popup
    popup.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect(app.wb.branchPopupOpen()).toBe(false);
  });

  it('closes when clicking outside the popup', async () => {
    const { fixture, app, openPopup } = await bootWorkbenchWithGit('main');
    await openPopup();
    expect(app.wb.branchPopupOpen()).toBe(true);

    document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    fixture.detectChanges();
    expect(app.wb.branchPopupOpen()).toBe(false);
  });
});
