import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  GitStashDialogComponent,
  GitSyncCompletedEvent,
  GitUnstashDialogComponent,
  GitWorkingCopyHost,
} from '@dev-commander/git-browser';
import { GIT_BACKEND_API, StashEntry } from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
  for (let i = 0; i < 3; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  fixture.detectChanges();
}

const el = (fixture: ComponentFixture<unknown>, testId: string) => {
  const found = (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(
    `[data-testid="${testId}"]`,
  );
  if (!found) {
    throw new Error(`${testId} missing`);
  }
  return found;
};
const maybe = (fixture: ComponentFixture<unknown>, testId: string) =>
  (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(`[data-testid="${testId}"]`);

function host(log: string[], unsaved: readonly string[] = ['src/a.ts']): GitWorkingCopyHost {
  return {
    unsavedFiles: vi.fn(async () => unsaved),
    saveUnsaved: vi.fn(async () => {
      log.push('save');
    }),
    afterWorkingTreeChange: vi.fn(async () => {
      log.push('sync');
    }),
    async exclusive<T>(_repo: string, operation: () => Promise<T>): Promise<T> {
      log.push('lock');
      try {
        return await operation();
      } finally {
        log.push('unlock');
      }
    },
  };
}

const entry = (index: number, message: string): StashEntry => ({
  index,
  reference: `stash@{${index}}`,
  branch: 'main',
  message,
  timestamp: '2026-12-12T10:00:00Z',
});

describe('Prompt 033 - GitStashDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  async function open(stashPush: (...args: unknown[]) => Promise<void>) {
    const log: string[] = [];
    const backend = {
      stashPush: vi.fn(async (...args: unknown[]) => {
        log.push('stash');
        return stashPush(...args);
      }),
    };
    TestBed.configureTestingModule({
      imports: [GitStashDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitStashDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('workingCopy', host(log));
    fixture.componentRef.setInput('open', true);
    const stashed: GitSyncCompletedEvent[] = [];
    let closed = 0;
    fixture.componentInstance.stashed.subscribe((ev) => stashed.push(ev));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, backend, log, stashed, closed: () => closed };
  }

  it('stashes with message, -u and --keep-index after saving and reloads the editors', async () => {
    const { fixture, backend, log, stashed } = await open(async () => undefined);
    const message = el(fixture, 'git-stash-message') as HTMLInputElement;
    expect(document.activeElement).toBe(message);
    expect(el(fixture, 'git-sync-unsaved').textContent).toContain('src/a.ts');
    message.value = '  wip: login form  ';
    message.dispatchEvent(new Event('input'));
    for (const id of ['git-stash-untracked', 'git-stash-keep-index']) {
      const box = el(fixture, id) as HTMLInputElement;
      box.checked = true;
      box.dispatchEvent(new Event('change'));
    }
    el(fixture, 'git-stash-confirm').click();
    await settle(fixture);
    expect(backend.stashPush).toHaveBeenCalledWith('/repo', 'wip: login form', true, true);
    expect(log).toEqual(['lock', 'save', 'stash', 'unlock', 'sync']);
    expect(stashed).toEqual([{ kind: 'stash', output: '', target: 'wip: login form' }]);
  });

  it('keeps Git errors in the dialog and closes on Escape', async () => {
    const { fixture, stashed, closed } = await open(async () => {
      throw new Error('No local changes to save');
    });
    el(fixture, 'git-stash-confirm').click();
    await settle(fixture);
    expect(el(fixture, 'git-stash-error').textContent).toContain('No local changes to save');
    expect(stashed).toEqual([]);
    (fixture.nativeElement as HTMLElement)
      .querySelector('dialog')
      ?.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closed()).toBe(1);
  });
});

describe('Prompt 033 - GitUnstashDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  async function open(options: { popFails?: boolean; conflicts?: boolean } = {}) {
    const log: string[] = [];
    let entries = [entry(0, 'WIP on main: login'), entry(1, 'WIP on main: older')];
    const backend = {
      stashList: vi.fn(async () => entries),
      stashShowPatch: vi.fn(
        async (_repo: string, index: number) =>
          `diff --git a/f${index} b/f${index}\n+line ${index}`,
      ),
      stashPop: vi.fn(async (_repo: string, index: number) => {
        log.push(`pop ${index}`);
        if (options.popFails) {
          throw new Error('CONFLICT (content): Merge conflict in src/a.ts');
        }
        entries = entries.filter((e) => e.index !== index);
      }),
      stashApply: vi.fn(async (_repo: string, index: number) => {
        log.push(`apply ${index}`);
      }),
      stashDrop: vi.fn(async (_repo: string, index: number) => {
        log.push(`drop ${index}`);
        entries = entries.filter((e) => e.index !== index).map((e, idx) => entry(idx, e.message));
      }),
      getStatus: vi.fn(async () => ({
        detached: false,
        ahead: 0,
        behind: 0,
        files: [],
        hasConflicts: !!options.conflicts,
      })),
    };
    TestBed.configureTestingModule({
      imports: [GitUnstashDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitUnstashDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('workingCopy', host(log));
    fixture.componentRef.setInput('open', true);
    const unstashed: GitSyncCompletedEvent[] = [];
    let resolve = 0;
    fixture.componentInstance.unstashed.subscribe((ev) => unstashed.push(ev));
    fixture.componentInstance.resolveConflictsRequested.subscribe(() => resolve++);
    await settle(fixture);
    return { fixture, backend, log, unstashed, resolveCount: () => resolve };
  }

  const entryButtons = (fixture: ComponentFixture<unknown>) =>
    Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll<HTMLButtonElement>(
        '[data-testid="git-unstash-entry"]',
      ),
    );

  it('lists every stash entry and previews the patch of the selected one', async () => {
    const { fixture, backend } = await open();
    const rows = entryButtons(fixture);
    expect(rows.map((row) => row.getAttribute('data-index'))).toEqual(['0', '1']);
    expect(rows[0].getAttribute('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(rows[0]);
    expect(el(fixture, 'git-unstash-patch').textContent).toContain('+line 0');
    rows[1].click();
    await settle(fixture);
    expect(backend.stashShowPatch).toHaveBeenLastCalledWith('/repo', 1);
    expect(el(fixture, 'git-unstash-patch').textContent).toContain('+line 1');
  });

  it('pops and applies with save before and disk sync after', async () => {
    const pop = await open();
    el(pop.fixture, 'git-unstash-pop').click();
    await settle(pop.fixture);
    expect(pop.log).toEqual(['lock', 'save', 'pop 0', 'unlock', 'sync']);
    expect(pop.unstashed).toEqual([{ kind: 'pop', output: '', target: 'stash@{0}' }]);
    TestBed.resetTestingModule();

    const apply = await open();
    entryButtons(apply.fixture)[1].click();
    await settle(apply.fixture);
    el(apply.fixture, 'git-unstash-apply').click();
    await settle(apply.fixture);
    expect(apply.log).toEqual(['lock', 'save', 'apply 1', 'unlock', 'sync']);
    expect(apply.unstashed).toEqual([{ kind: 'apply', output: '', target: 'stash@{1}' }]);
  });

  it('drops only after the confirmation and keeps the dialog open', async () => {
    const { fixture, backend, log, unstashed } = await open();
    el(fixture, 'git-unstash-drop').click();
    await settle(fixture);
    expect(backend.stashDrop).not.toHaveBeenCalled();
    expect(el(fixture, 'git-unstash-drop-confirm').textContent).toContain('Drop stash@{0}?');
    el(fixture, 'git-unstash-drop-no').click();
    await settle(fixture);
    expect(maybe(fixture, 'git-unstash-drop-confirm')).toBeNull();
    expect(backend.stashDrop).not.toHaveBeenCalled();

    el(fixture, 'git-unstash-drop').click();
    await settle(fixture);
    el(fixture, 'git-unstash-drop-yes').click();
    await settle(fixture);
    expect(log).toEqual(['drop 0']);
    expect(unstashed).toEqual([{ kind: 'drop', output: '', target: 'stash@{0}' }]);
    expect(entryButtons(fixture).map((row) => row.textContent)).toEqual([
      expect.stringContaining('WIP on main: older'),
    ]);
  });

  it('reports a conflicting pop, keeps the entry and still reloads the editors', async () => {
    const { fixture, log, unstashed, resolveCount } = await open({
      popFails: true,
      conflicts: true,
    });
    el(fixture, 'git-unstash-pop').click();
    await settle(fixture);
    expect(log).toEqual(['lock', 'save', 'pop 0', 'unlock', 'sync']);
    expect(unstashed).toEqual([]);
    const note = el(fixture, 'git-sync-conflict');
    expect(note.textContent).toContain('The stash entry was kept.');
    expect(note.textContent).toContain('Merge conflict in src/a.ts');
    expect(entryButtons(fixture)).toHaveLength(2);
    el(fixture, 'git-sync-resolve').click();
    expect(resolveCount()).toBe(1);
  });

  it('shows an empty state without entries', async () => {
    TestBed.configureTestingModule({
      imports: [GitUnstashDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: { stashList: vi.fn(async () => []) } }],
    });
    const fixture = TestBed.createComponent(GitUnstashDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('open', true);
    await settle(fixture);
    expect(el(fixture, 'git-unstash-empty').textContent).toContain('The stash is empty.');
    expect((el(fixture, 'git-unstash-pop') as HTMLButtonElement).disabled).toBe(true);
  });
});

describe('Prompt 033 - focus trap of the stash dialogs', () => {
  const trap = (fixture: ComponentFixture<unknown>) => {
    const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog');
    const focusable = Array.from(
      dialog?.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ) ?? [],
    ).filter((node) => !node.hasAttribute('disabled'));
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    last.focus();
    last.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }),
    );
    expect(document.activeElement).toBe(first);
    first.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }),
    );
    expect(document.activeElement).toBe(last);
  };

  it('keeps the focus inside Stash Changes and Unstash Changes', async () => {
    TestBed.configureTestingModule({
      imports: [GitStashDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: { stashPush: vi.fn() } }],
    });
    const stash = TestBed.createComponent(GitStashDialogComponent);
    stash.componentRef.setInput('repoPath', '/repo');
    stash.componentRef.setInput('open', true);
    await settle(stash);
    trap(stash);
    TestBed.resetTestingModule();

    TestBed.configureTestingModule({
      imports: [GitUnstashDialogComponent],
      providers: [
        {
          provide: GIT_BACKEND_API,
          useValue: {
            stashList: vi.fn(async () => [entry(0, 'wip')]),
            stashShowPatch: vi.fn(async () => 'diff'),
          },
        },
      ],
    });
    const unstash = TestBed.createComponent(GitUnstashDialogComponent);
    unstash.componentRef.setInput('repoPath', '/repo');
    unstash.componentRef.setInput('open', true);
    await settle(unstash);
    trap(unstash);
  });
});

describe('Prompt 033 - stash dialogs while Git is stopped in another operation', () => {
  it('disables Stash, Apply and Pop and offers Abort', async () => {
    const summary = vi.fn(async () => ({
      isGitRepo: true,
      stashCount: 1,
      remoteCount: 0,
      hasLocalChanges: true,
      operationInProgress: 'rebase' as const,
    }));
    TestBed.configureTestingModule({
      imports: [GitStashDialogComponent],
      providers: [
        { provide: GIT_BACKEND_API, useValue: { stashPush: vi.fn(), repoContextSummary: summary } },
      ],
    });
    const stash = TestBed.createComponent(GitStashDialogComponent);
    stash.componentRef.setInput('repoPath', '/repo');
    stash.componentRef.setInput('open', true);
    await settle(stash);
    expect(el(stash, 'git-operation-note').textContent).toContain('A rebase is in progress');
    expect((el(stash, 'git-stash-confirm') as HTMLButtonElement).disabled).toBe(true);
    TestBed.resetTestingModule();

    TestBed.configureTestingModule({
      imports: [GitUnstashDialogComponent],
      providers: [
        {
          provide: GIT_BACKEND_API,
          useValue: {
            stashList: vi.fn(async () => [entry(0, 'wip')]),
            stashShowPatch: vi.fn(async () => 'diff'),
            repoContextSummary: summary,
          },
        },
      ],
    });
    const unstash = TestBed.createComponent(GitUnstashDialogComponent);
    unstash.componentRef.setInput('repoPath', '/repo');
    unstash.componentRef.setInput('open', true);
    await settle(unstash);
    expect(el(unstash, 'git-operation-note')).toBeTruthy();
    expect((el(unstash, 'git-unstash-pop') as HTMLButtonElement).disabled).toBe(true);
    expect((el(unstash, 'git-unstash-apply') as HTMLButtonElement).disabled).toBe(true);
  });
});
