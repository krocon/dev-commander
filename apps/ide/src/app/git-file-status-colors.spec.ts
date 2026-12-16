import { TestBed } from '@angular/core/testing';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  GitStatusSummary,
} from '@dev-commander/git-browser/backend';
import {
  ProjectExplorerComponent,
  ProjectExplorerService,
  SettingsDialogComponent,
  SettingsStoreService,
} from '@dev-commander/ide-workbench';
import {
  EDITOR_BACKEND_API,
  EditorGitFileStatus,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

describe('Git File Status Colors (Project Tree, Editor Tabs, Live Refresh & Settings)', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    document.documentElement.removeAttribute('data-dc-vcs-file-colors');
    for (const cssVar of [
      '--dc-vcs-modified',
      '--dc-vcs-added',
      '--dc-vcs-untracked',
      '--dc-vcs-conflict',
      '--dc-vcs-deleted',
      '--dc-vcs-ignored',
      '--dc-vcs-renamed',
    ]) {
      document.documentElement.style.removeProperty(cssVar);
    }
    try {
      localStorage.removeItem('dev-commander.ide-settings.v1');
    } catch {
      // Ignore storage errors in restricted environments.
    }
  });

  it('colors Editor Tabs by Git status (Modified=blue, Added=green, Untracked/Conflict=red, Ignored=grey-brown) with accessible labels', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const editor = fixture.componentInstance;

    const statuses = new Map<string, EditorGitFileStatus>([
      ['/repo/data/garten.json', 'modified'],
      ['/repo/src/new-feature.ts', 'added'],
      ['/repo/src/scratch.ts', 'untracked'],
      ['/repo/src/conflict.ts', 'conflict'],
      ['/repo/dist/out.js', 'ignored'],
      ['/repo/src/moved.ts', 'renamed'],
    ]);
    fixture.componentRef.setInput('gitFileStatuses', statuses);
    fixture.detectChanges();
    await editor.ready;

    await editor.openFileAt('/repo/data/garten.json', 1, 1, '{"schemaVersion":1}\n');
    await editor.openFileAt('/repo/src/new-feature.ts', 1, 1, 'export const n = 1;\n');
    await editor.openFileAt('/repo/src/scratch.ts', 1, 1, 'export const s = 2;\n');
    await editor.openFileAt('/repo/src/clean.ts', 1, 1, 'export const c = 3;\n');
    await editor.openFileAt('/repo/data/garten.json');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const tabs = Array.from(host.querySelectorAll<HTMLElement>('.se-tab'));
    const tabByTitle = (name: string): HTMLElement | undefined =>
      tabs.find((el) => el.querySelector('.se-tab-title')?.textContent?.trim() === name);

    const gartenTab = tabByTitle('garten.json');
    expect(gartenTab?.getAttribute('data-git-status')).toBe('modified');
    expect(gartenTab?.classList.contains('active')).toBe(true);
    const gartenSelect = gartenTab?.querySelector('.se-tab-select') as HTMLButtonElement | null;
    expect(gartenSelect?.getAttribute('data-dc-tooltip')).toContain('/repo/data/garten.json');
    expect(gartenSelect?.getAttribute('data-dc-tooltip')).toContain('Modified in Git');
    gartenSelect?.dispatchEvent(new MouseEvent('mouseenter'));
    const tip = document.body.querySelector('.dc-floating-tooltip');
    expect(tip?.textContent).toContain('/repo/data/garten.json');
    gartenSelect?.dispatchEvent(new MouseEvent('mouseleave'));
    expect(gartenTab?.querySelector('.se-sr-only')?.textContent).toContain('Modified in Git');

    expect(tabByTitle('new-feature.ts')?.getAttribute('data-git-status')).toBe('added');
    expect(tabByTitle('scratch.ts')?.getAttribute('data-git-status')).toBe('untracked');
    expect(tabByTitle('clean.ts')?.getAttribute('data-git-status')).toBeNull();

    // Verify component styles map each status onto its semantic --dc-vcs-* token.
    const editorStyles = (
      (SuperEditorComponent as unknown as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []
    ).join('\n');
    expect(editorStyles).toMatch(/data-git-status=['"]?modified['"]?/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-modified\)/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-added\)/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-untracked\)/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-conflict\)/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-ignored\)/);
    expect(editorStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-renamed\)/);

    const explorerStyles = (
      (ProjectExplorerComponent as unknown as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []
    ).join('\n');
    expect(explorerStyles).toMatch(/\.dc-git-modified[^}]*\.dc-tree-name/);
    expect(explorerStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-modified\)/);
    expect(explorerStyles).toMatch(/var\(--(?:%NS%)?dc-vcs-untracked\)/);
  });

  it('propagates Git file statuses into Project Explorer rows and Editor Tabs and refreshes on window focus and Git status changes', async () => {
    const ROOT = '/Users/dev/mein-haus';
    const editorBackend = new InMemoryEditorBackend();
    let currentStatus: GitStatusSummary = {
      branch: 'main',
      headHash: 'abc1234',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [{ path: 'data/garten.json', status: 'modified', staged: false, unstaged: true }],
    };

    const gitBackendMock: Partial<GitBackendApi> = {
      getStatus: vi.fn(async () => currentStatus),
      listRemotes: vi.fn(async () => []),
      gutterDiffHunks: vi.fn(async () => []),
      blameFile: vi.fn(async () => []),
    };

    TestBed.configureTestingModule({
      imports: [App],
      providers: [
        IdeBackendApi,
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: GIT_BACKEND_API, useValue: gitBackendMock },
      ],
    });
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    const explorer = TestBed.inject(ProjectExplorerService);
    const ideBackend = TestBed.inject(IdeBackendApi);
    vi.spyOn(ideBackend, 'watchWorkspaceFiles').mockResolvedValue();

    fixture.detectChanges();
    const editor = app.wb.editorRef();
    await editor?.ready;

    // Seed workspace and open data/garten.json in an editor tab.
    explorer.setGitStatuses(
      new Map([
        ['data/garten.json', 'modified'],
        [`${ROOT}/data/garten.json`, 'modified'],
      ]),
    );
    await editor?.openFileAt(`${ROOT}/data/garten.json`, 1, 1, '{"schemaVersion":1}\n');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const gartenTab = Array.from(host.querySelectorAll<HTMLElement>('.se-tab')).find(
      (el) => el.querySelector('.se-tab-title')?.textContent?.trim() === 'garten.json',
    );
    expect(gartenTab?.getAttribute('data-git-status')).toBe('modified');

    // Simulating a Git Browser status update (e.g. after commit -> clean) clears the tab status immediately.
    const activeRoot = app.wb.activeProjectRoot();
    app.wb.onGitBrowserStatusChanged({
      branch: 'main',
      headHash: 'def5678',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [],
    });
    fixture.detectChanges();
    expect(gartenTab?.getAttribute('data-git-status')).toBeNull();

    // Window focus refreshes Git status from backend so external edits (e.g. in WebStorm/CLI) turn blue immediately.
    currentStatus = {
      branch: 'main',
      headHash: 'def5678',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [
        { path: 'data/garten.json', status: 'modified', staged: false, unstaged: true },
        { path: 'new-folder/', status: 'untracked', staged: false, unstaged: true },
      ],
    };
    app.wb.onWorkbenchWindowFocus();
    await new Promise((resolve) => setTimeout(resolve, 20));
    fixture.detectChanges();

    expect(gitBackendMock.getStatus).toHaveBeenCalledWith(activeRoot);
    expect(explorer.gitStatuses().get('data/garten.json')).toBe('modified');
    expect(explorer.gitStatuses().get(`${activeRoot}/data/garten.json`)).toBe('modified');
    // Untracked folder prefix also propagates to nested files in tabs.
    await editor?.openFileAt(`${activeRoot}/new-folder/draft.ts`, 1, 1, 'export const d = 1;\n');
    fixture.detectChanges();
    const draftTab = Array.from(host.querySelectorAll<HTMLElement>('.se-tab')).find(
      (el) => el.querySelector('.se-tab-title')?.textContent?.trim() === 'draft.ts',
    );
    expect(draftTab?.getAttribute('data-git-status')).toBe('untracked');
  });

  it('exposes File Status Colors in Settings > Version Control with live DOM token updates and cancel rollback', () => {
    TestBed.configureTestingModule({ imports: [SettingsDialogComponent] });
    const store = TestBed.inject(SettingsStoreService);

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('initialPage', 'version-control');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.textContent).toContain('File Status Colors');
    expect(host.textContent).toContain('Modified');
    expect(host.textContent).toContain('Added / Staged');
    expect(host.textContent).toContain('Unversioned (Untracked)');
    expect(host.textContent).toContain('Conflicted');
    expect(host.textContent).toContain('Ignored');

    // Default enabled state sets data-dc-vcs-file-colors="true".
    expect(document.documentElement.getAttribute('data-dc-vcs-file-colors')).toBe('true');

    // Picking a custom Modified color updates --dc-vcs-modified live on :root.
    const modInput = host.querySelector<HTMLInputElement>('#dc-vcs-color-modified');
    expect(modInput).not.toBeNull();
    if (modInput) {
      modInput.value = '#1a66ff';
      modInput.dispatchEvent(new Event('input'));
    }
    fixture.detectChanges();
    expect(document.documentElement.style.getPropertyValue('--dc-vcs-modified')).toBe('#1a66ff');

    // Disabling File Status Colors clears the inline override and sets the attribute to false.
    const toggle = host.querySelector<HTMLInputElement>('#dc-vcs-enable-file-colors');
    expect(toggle?.checked).toBe(true);
    if (toggle) {
      toggle.checked = false;
      toggle.dispatchEvent(new Event('change'));
    }
    fixture.detectChanges();
    expect(document.documentElement.getAttribute('data-dc-vcs-file-colors')).toBe('false');
    expect(document.documentElement.style.getPropertyValue('--dc-vcs-modified')).toBe('');

    // Canceling restores the committed defaults cleanly.
    store.cancel();
    fixture.detectChanges();
    expect(document.documentElement.getAttribute('data-dc-vcs-file-colors')).toBe('true');
    expect(document.documentElement.style.getPropertyValue('--dc-vcs-modified')).toBe('');
  });
});
