import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  GitStatusSummary,
  InMemoryGitBackend,
} from '@dev-commander/git-browser/backend';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * Regression: a file edited in the editor but not saved yet never showed up in the Git panel
 * ("Working tree is clean"), so it could not be staged or committed. Like WebStorm, the IDE now
 * saves unsaved editor files on user actions in the Git panel: focus moving in (e.g. into the
 * commit message), Refresh, staging and committing. Background reloads never save.
 */
describe('Git panel saves unsaved editor files first', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    TestBed.resetTestingModule();
  });

  async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    fixture.detectChanges();
  }

  /**
   * Mounts the Git panel with a save hook that stands in for the editor: an unsaved edit of `t`
   * reaches the disk (and Git's status) only when the hook saves it.
   */
  async function mount(editorDirtyAtStart: boolean) {
    const backend = new InMemoryGitBackend();
    const events: string[] = [];
    let editorDirty = editorDirtyAtStart;
    let tChangedOnDisk = false;
    const realStatus = backend.getStatus.bind(backend);
    vi.spyOn(backend, 'getStatus').mockImplementation(async (): Promise<GitStatusSummary> => {
      events.push('status');
      const status = await realStatus();
      return !tChangedOnDisk
        ? status
        : {
            ...status,
            files: [
              ...status.files,
              { path: 't', status: 'modified', staged: false, unstaged: true },
            ],
          };
    });
    const realStage = backend.stageFile.bind(backend);
    vi.spyOn(backend, 'stageFile').mockImplementation(async (repo, path) => {
      events.push(`stage:${path}`);
      await realStage(repo, path);
    });
    const realCommit = backend.commit.bind(backend);
    vi.spyOn(backend, 'commit').mockImplementation(async (...args) => {
      events.push('commit');
      return realCommit(...args);
    });
    const saveBeforeGit = vi.fn(async (): Promise<number> => {
      events.push('save');
      if (!editorDirty) return 0;
      editorDirty = false;
      tChangedOnDisk = true;
      return 1;
    });

    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitBrowserComponent);
    fixture.componentRef.setInput('saveBeforeGit', saveBeforeGit);
    const gb = fixture.componentInstance;
    return {
      fixture,
      gb,
      events,
      saveBeforeGit,
      /** The user types into `t` in the editor without saving. */
      editT: () => (editorDirty = true),
    };
  }

  const listsT = (status: GitStatusSummary) => status.files.some((f) => f.path === 't');

  it('never saves when the panel loads or reloads in the background', async () => {
    // Background reloads must not bypass the IDE's unsaved-changes guards (Pull, project switch).
    const { fixture, gb, saveBeforeGit } = await mount(true);
    await settle(fixture);
    await gb.reloadStatus();
    await gb.refreshAll();
    expect(saveBeforeGit).not.toHaveBeenCalled();
    expect(listsT(gb.status())).toBe(false);
  });

  it('saves first when the user clicks Refresh, so an edited file shows up as a change', async () => {
    const { fixture, gb, events } = await mount(true);
    await settle(fixture);
    events.length = 0;

    const refresh = (fixture.nativeElement as HTMLElement).querySelector(
      'button[aria-label="Refresh Git repository"]',
    ) as HTMLButtonElement;
    expect(refresh).toBeTruthy();
    refresh.click();
    await settle(fixture);

    expect(events[0]).toBe('save');
    expect(events.indexOf('save')).toBeLessThan(events.indexOf('status'));
    expect(listsT(gb.status())).toBe(true);
  });

  it('saves when the focus moves into the Git panel, e.g. into the commit message', async () => {
    const { fixture, gb, saveBeforeGit, editT } = await mount(false);
    await settle(fixture);
    gb.activeTab.set('commit');
    await settle(fixture);
    expect(listsT(gb.status())).toBe(false);

    // The panel is open; the user edits `t` in the editor without saving.
    editT();
    saveBeforeGit.mockClear();

    const message = (fixture.nativeElement as HTMLElement).querySelector(
      'textarea[aria-label="Commit message"]',
    ) as HTMLTextAreaElement;
    expect(message).toBeTruthy();
    message.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    await settle(fixture);

    expect(saveBeforeGit).toHaveBeenCalled();
    expect(listsT(gb.status())).toBe(true);
    const row = Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll('.dc-gb-stage-row .dc-gb-file-path'),
    ).map((el) => el.textContent?.trim());
    expect(row).toContain('t');
  });

  it('saves before staging and before committing', async () => {
    const { fixture, gb, events, editT } = await mount(false);
    await settle(fixture);
    expect(listsT(gb.status())).toBe(false);

    // Stage All right after editing: the saved file is staged too.
    editT();
    events.length = 0;
    await gb.stageAll();
    expect(events[0]).toBe('save');
    expect(events).toContain('stage:t');

    editT();
    events.length = 0;
    gb.commitMessage.set('feat: t');
    await gb.submitCommit(false);
    expect(events[0]).toBe('save');
    expect(events.indexOf('save')).toBeLessThan(events.indexOf('commit'));
  });

  it('works without a save hook (standalone Git browser)', async () => {
    const backend = new InMemoryGitBackend();
    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitBrowserComponent);
    await settle(fixture);
    expect(fixture.componentInstance.isGitRepo()).toBe(true);
    await fixture.componentInstance.refreshAll();
    expect(fixture.componentInstance.isGitRepo()).toBe(true);
  });
});

describe('Editor saves only files with a path for Git', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('skips untitled buffers, which would need a Save As dialog', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 't', path: '/repo/t', language: 'plainText', text: '' },
      { title: 'untitled-2.ts', language: 'typeScript', text: '' },
    ]);
    fixture.detectChanges();
    const ed = fixture.componentInstance;
    await ed.ready;
    const buffers = await backend.listBuffers();
    const withPath = buffers.find((b) => b.path === '/repo/t')!;
    const untitled = buffers.find((b) => !b.path)!;
    await backend.replaceAllText(withPath.id, 'test\nende\n');
    await backend.replaceAllText(untitled.id, 'draft');
    await ed.intellisenseSvc.refreshBufferList();
    const saveSpy = vi.spyOn(backend, 'saveBuffer');

    const saved = await ed.saveAllBuffers({ withPathOnly: true });

    expect(saved).toBe(1);
    expect(saveSpy.mock.calls.map((c) => c[0])).toEqual([withPath.id]);
  });
});
