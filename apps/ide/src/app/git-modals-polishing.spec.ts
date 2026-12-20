import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitBrowserComponent, GitWorkingCopyHost } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  GitOperationKind,
  InMemoryGitBackend,
} from '@dev-commander/git-browser/backend';
import { I18nService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';

async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
  for (let i = 0; i < 4; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  fixture.detectChanges();
}

function queryEl<T extends HTMLElement = HTMLElement>(
  fixture: ComponentFixture<unknown>,
  testId: string,
): T {
  const el = (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${testId}"]`);
  if (!el) {
    throw new Error(`Missing element [data-testid="${testId}"]`);
  }
  return el;
}

function maybeEl<T extends HTMLElement = HTMLElement>(
  fixture: ComponentFixture<unknown>,
  testId: string,
): T | null {
  return (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${testId}"]`);
}

function createWorkingCopySpy(
  log: string[],
  options?: {
    unsaved?: readonly string[];
    failSave?: Error;
  },
): GitWorkingCopyHost {
  const unsaved = options?.unsaved ?? ['src/app.ts'];
  return {
    unsavedFiles: vi.fn(async () => unsaved),
    saveUnsaved: vi.fn(async () => {
      log.push('save');
      if (options?.failSave) {
        throw options.failSave;
      }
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

describe('Paket C (033 Polishing) - Legacy Git Modals i18n, dirty-buffer save, K-1/W2 & a11y', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  async function mountBrowser(options?: {
    locale?: 'en' | 'de';
    workingCopy?: GitWorkingCopyHost | null;
    operationInProgress?: GitOperationKind | null;
  }) {
    const backend = new InMemoryGitBackend();
    if (options?.operationInProgress) {
      const origSummary = backend.repoContextSummary.bind(backend);
      vi.spyOn(backend, 'repoContextSummary').mockImplementation(async (repo) => ({
        ...(await origSummary(repo)),
        operationInProgress: options.operationInProgress,
      }));
    }
    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const i18n = TestBed.inject(I18nService);
    await i18n.setLocale(options?.locale ?? 'en');
    const fixture = TestBed.createComponent(GitBrowserComponent);
    fixture.componentRef.setInput('repoPath', '/workspace/dev-commander');
    if (options?.workingCopy !== undefined) {
      fixture.componentRef.setInput('workingCopy', options.workingCopy);
    }
    await settle(fixture);
    return { fixture, gb: fixture.componentInstance, backend, i18n };
  }

  it('localizes Merge, Reset HEAD, New Tag, Manage Remotes, and Confirm modals in EN and DE with genuine umlauts', async () => {
    const { fixture, gb, i18n } = await mountBrowser({ locale: 'en' });

    // 1. Merge modal EN -> DE
    gb.openMergeDialog();
    await settle(fixture);
    const mergeDialog = queryEl(fixture, 'git-merge-dialog');
    expect(mergeDialog.textContent).toContain('Branch to merge into');
    expect(queryEl(fixture, 'git-merge-submit').textContent?.trim()).toBe('Merge');
    expect(queryEl(fixture, 'git-merge-cancel').textContent?.trim()).toBe('Cancel');

    await i18n.setLocale('de');
    await settle(fixture);
    expect(mergeDialog.textContent).toContain('Branch zum Zusammenführen in');
    expect(queryEl(fixture, 'git-merge-submit').textContent?.trim()).toBe('Zusammenführen');
    expect(queryEl(fixture, 'git-merge-cancel').textContent?.trim()).toBe('Abbrechen');
    gb.mergeModalOpen.set(false);

    // 2. Reset HEAD modal DE (genuine umlauts: zurücksetzen, Änderungen)
    gb.openResetHeadDialog();
    await settle(fixture);
    const resetDialog = queryEl(fixture, 'git-reset-dialog');
    expect(resetDialog.textContent).toContain('Ziel-Commit / Referenz');
    expect(resetDialog.textContent).toContain('Änderungen im Arbeitsverzeichnis behalten');
    expect(queryEl(fixture, 'git-reset-submit').textContent?.trim()).toBe('Zurücksetzen (--mixed)');
    gb.resetModalOpen.set(false);

    // 3. Create Tag modal DE
    gb.openCreateTagDialog('abc1234');
    await settle(fixture);
    const tagDialog = queryEl(fixture, 'git-tag-dialog');
    expect(tagDialog.textContent).toContain('Tag-Name');
    expect(tagDialog.textContent).toContain('Kommentar (optional)');
    expect(queryEl(fixture, 'git-tag-submit').textContent?.trim()).toBe('Tag erstellen');
    gb.tagModalTarget.set(null);

    // 4. Manage Remotes modal DE (hinzufügen, Entfernen)
    await gb.openManageRemotesDialog();
    await settle(fixture);
    const remotesDialog = queryEl(fixture, 'git-remotes-dialog');
    expect(remotesDialog.textContent).toContain('Remote hinzufügen');
    expect(remotesDialog.textContent).toContain('Remote-Name');
    gb.remotesModalOpen.set(false);

    // 5. Confirm modal DE (löschen, Abbrechen)
    gb.requestDeleteBranch('feature/demo');
    await settle(fixture);
    const confirmDialog = queryEl(fixture, 'git-confirm-dialog');
    expect(confirmDialog.textContent).toContain('Lokalen Branch');
    expect(confirmDialog.textContent).toContain('löschen?');
    expect(queryEl(fixture, 'git-confirm-submit').textContent?.trim()).toBe('Branch löschen');
    expect(queryEl(fixture, 'git-confirm-cancel').textContent?.trim()).toBe('Abbrechen');
  });

  it('saves unsaved editor buffers BEFORE running Merge and syncs open editors afterwards', async () => {
    const log: string[] = [];
    const wc = createWorkingCopySpy(log, { unsaved: ['src/dirty.ts'] });
    const { fixture, gb, backend } = await mountBrowser({ workingCopy: wc });
    vi.spyOn(backend, 'mergeBranch').mockImplementation(async () => {
      log.push('merge');
      return { merged: true, output: 'Merged cleanly', hasConflicts: false, conflictingFiles: [] };
    });

    gb.openMergeDialog();
    await settle(fixture);
    expect(queryEl(fixture, 'git-sync-unsaved').textContent).toContain('src/dirty.ts');

    queryEl<HTMLButtonElement>(fixture, 'git-merge-submit').click();
    await settle(fixture);

    expect(log).toEqual(['lock', 'save', 'merge', 'unlock', 'sync']);
    expect(gb.mergeModalOpen()).toBe(false);
  });

  it('aborts Merge before Git runs when saving dirty buffers fails, keeping modal open with role="alert"', async () => {
    const log: string[] = [];
    const wc = createWorkingCopySpy(log, {
      unsaved: ['src/readonly.ts'],
      failSave: new Error('Disk full while saving readonly.ts'),
    });
    const { fixture, gb, backend } = await mountBrowser({ workingCopy: wc });
    const mergeSpy = vi.spyOn(backend, 'mergeBranch');

    gb.openMergeDialog();
    await settle(fixture);
    queryEl<HTMLButtonElement>(fixture, 'git-merge-submit').click();
    await settle(fixture);

    expect(mergeSpy).not.toHaveBeenCalled();
    expect(log).toEqual(['lock', 'save', 'unlock']);
    expect(gb.mergeModalOpen()).toBe(true);
    const errEl = queryEl(fixture, 'git-merge-error');
    expect(errEl.getAttribute('role')).toBe('alert');
    expect(errEl.textContent).toContain('Disk full while saving readonly.ts');
  });

  it('saves dirty buffers before Reset --mixed, but enforces K-1 (NO save) and shows warning on Reset --hard', async () => {
    const log: string[] = [];
    const wc = createWorkingCopySpy(log, { unsaved: ['src/unsaved.ts'] });
    const { fixture, gb, backend } = await mountBrowser({ workingCopy: wc, locale: 'de' });
    const resetSpy = vi.spyOn(backend, 'reset').mockImplementation(async (_repo, _target, mode) => {
      log.push(`reset:${mode}`);
      return `Reset (${mode})`;
    });

    // 1. Mixed mode: shows normal unsaved note and saves BEFORE reset
    gb.openResetHeadDialog();
    await settle(fixture);
    expect(maybeEl(fixture, 'git-sync-unsaved')).not.toBeNull();
    expect(maybeEl(fixture, 'git-reset-hard-unsaved')).toBeNull();

    queryEl<HTMLButtonElement>(fixture, 'git-reset-submit').click();
    await settle(fixture);
    queryEl<HTMLButtonElement>(fixture, 'git-confirm-submit').click();
    await settle(fixture);

    expect(log).toEqual(['lock', 'save', 'reset:mixed', 'unlock', 'sync']);
    expect(resetSpy).toHaveBeenCalledTimes(1);

    // 2. Hard mode: K-1 warning with genuine German umlauts, MUST NOT call saveUnsaved
    log.length = 0;
    gb.openResetHeadDialog();
    await settle(fixture);
    const modeSelect = queryEl<HTMLSelectElement>(fixture, 'git-reset-mode');
    modeSelect.value = 'hard';
    modeSelect.dispatchEvent(new Event('change'));
    await settle(fixture);

    const hardWarning = queryEl(fixture, 'git-reset-hard-unsaved');
    expect(hardWarning.textContent).toContain('NICHT vorher gespeichert');
    expect(hardWarning.textContent).toContain('src/unsaved.ts');
    expect(maybeEl(fixture, 'git-sync-unsaved')).toBeNull();

    queryEl<HTMLButtonElement>(fixture, 'git-reset-submit').click();
    await settle(fixture);
    queryEl<HTMLButtonElement>(fixture, 'git-confirm-submit').click();
    await settle(fixture);

    expect(log).toEqual(['lock', 'reset:hard', 'unlock', 'sync']);
    expect(log).not.toContain('save');
  });

  it('blocks Merge and Reset HEAD while a Git operation is stopped in progress (W2)', async () => {
    const { fixture, gb } = await mountBrowser({ operationInProgress: 'rebase' });

    gb.openMergeDialog();
    await settle(fixture);
    expect(queryEl(fixture, 'git-operation-note').getAttribute('role')).toBe('alert');
    expect(queryEl<HTMLButtonElement>(fixture, 'git-merge-submit').disabled).toBe(true);
    gb.mergeModalOpen.set(false);

    gb.openResetHeadDialog();
    await settle(fixture);
    expect(queryEl(fixture, 'git-operation-note').getAttribute('role')).toBe('alert');
    expect(queryEl<HTMLButtonElement>(fixture, 'git-reset-submit').disabled).toBe(true);
  });

  it('enforces disabled validation states, accessible labels/for-id links, and disambiguated Remove aria-labels', async () => {
    const { fixture, gb, backend } = await mountBrowser({ locale: 'en' });

    // Tag modal: disabled when empty, enabled when non-empty, linked label -> input, inline alert on error
    gb.openCreateTagDialog('abc1234');
    await settle(fixture);
    const tagInput = queryEl<HTMLInputElement>(fixture, 'git-tag-name');
    const tagLabel = (fixture.nativeElement as HTMLElement).querySelector(
      'label[for="dc-git-tag-name"]',
    );
    expect(tagLabel).not.toBeNull();
    expect(tagInput.id).toBe('dc-git-tag-name');
    expect(queryEl<HTMLButtonElement>(fixture, 'git-tag-submit').disabled).toBe(true);

    vi.spyOn(backend, 'createTag').mockRejectedValueOnce(new Error("tag 'v1.0.0' already exists"));
    tagInput.value = 'v1.0.0';
    tagInput.dispatchEvent(new Event('input'));
    await settle(fixture);
    expect(queryEl<HTMLButtonElement>(fixture, 'git-tag-submit').disabled).toBe(false);
    queryEl<HTMLButtonElement>(fixture, 'git-tag-submit').click();
    await settle(fixture);
    expect(gb.tagModalTarget()).toBe('abc1234');
    expect(queryEl(fixture, 'git-tag-error').textContent).toContain("tag 'v1.0.0' already exists");
    gb.tagModalTarget.set(null);

    // Remotes modal: disambiguated Remove aria-label per remote & disabled Add until both fields filled
    vi.spyOn(backend, 'listRemotes').mockResolvedValueOnce([
      {
        name: 'origin',
        fetchUrl: 'https://github.com/krocon/dev-commander.git',
        pushUrl: 'https://github.com/krocon/dev-commander.git',
      },
      {
        name: 'upstream',
        fetchUrl: 'https://github.com/o/r.git',
        pushUrl: 'https://github.com/o/r.git',
      },
    ]);
    await gb.openManageRemotesDialog();
    await settle(fixture);
    const removeButtons = Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll<HTMLButtonElement>(
        '[data-testid="git-remote-remove"]',
      ),
    );
    const ariaLabels = removeButtons.map((btn) => btn.getAttribute('aria-label'));
    expect(ariaLabels).toContain('Remove remote origin');
    expect(ariaLabels).toContain('Remove remote upstream');

    expect(queryEl<HTMLButtonElement>(fixture, 'git-remote-add').disabled).toBe(true);
    const nameInput = queryEl<HTMLInputElement>(fixture, 'git-remote-name');
    const urlInput = queryEl<HTMLInputElement>(fixture, 'git-remote-url');
    expect(
      (fixture.nativeElement as HTMLElement).querySelector('label[for="dc-git-remote-name"]'),
    ).not.toBeNull();
    expect(
      (fixture.nativeElement as HTMLElement).querySelector('label[for="dc-git-remote-url"]'),
    ).not.toBeNull();

    nameInput.value = 'fork';
    nameInput.dispatchEvent(new Event('input'));
    await settle(fixture);
    expect(queryEl<HTMLButtonElement>(fixture, 'git-remote-add').disabled).toBe(true);
    urlInput.value = 'https://github.com/fork/repo.git';
    urlInput.dispatchEvent(new Event('input'));
    await settle(fixture);
    expect(queryEl<HTMLButtonElement>(fixture, 'git-remote-add').disabled).toBe(false);
  });

  it('localizes the VCS Operations Popup in German and gates Merge submit while preflight is loading', async () => {
    const { fixture, backend } = await mountBrowser({ locale: 'de' });
    const gb = fixture.componentInstance;

    // 1. German VCS Operations Popup items (genuine umlauts, no leftover English)
    gb.openVcsPopup();
    await settle(fixture);
    const popupText = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(popupText).toContain('Änderungen committen...');
    expect(popupText).toContain('Änderungen stashen...');
    expect(popupText).toContain('Gefilterten Branch in HEAD zusammenführen');
    gb.closeVcsPopup();
    await settle(fixture);

    // 2. W2 preflight loading gate disables Merge submit until repoContextSummary resolves
    let resolveSummary!: (
      value: Awaited<ReturnType<InMemoryGitBackend['repoContextSummary']>>,
    ) => void;
    vi.spyOn(backend, 'repoContextSummary').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSummary = resolve;
        }),
    );
    gb.openMergeDialog();
    fixture.detectChanges();
    expect(queryEl<HTMLButtonElement>(fixture, 'git-merge-submit').disabled).toBe(true);

    resolveSummary({
      isGitRepo: true,
      branch: 'main',
      headShortHash: 'abc1234',
      stashCount: 0,
      remoteCount: 1,
      hostingProvider: 'gitHub',
      hasLocalChanges: false,
      operationInProgress: 'rebase',
    });
    await settle(fixture);
    expect(queryEl<HTMLButtonElement>(fixture, 'git-merge-submit').disabled).toBe(true);
    expect(queryEl(fixture, 'git-operation-note').textContent).toBeTruthy();
  });
});
