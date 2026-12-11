import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitRollbackCompletedEvent, GitRollbackDialogComponent } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  GitRollbackResult,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import { I18nService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';

const FILES: readonly WorkingTreeFile[] = [
  { path: 'site/index.html', status: 'modified', staged: false, unstaged: true },
  { path: 'site/new.css', status: 'added', staged: true, unstaged: false },
  { path: 'site/old.js', status: 'deleted', staged: false, unstaged: true },
  { path: 'site/notes.txt', status: 'untracked', staged: false, unstaged: true },
];

const RESULT: GitRollbackResult = {
  revertedFiles: ['site/index.html'],
  unstagedFiles: [],
  deletedUntracked: [],
};

describe('Prompt 031 - GitRollbackDialogComponent', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  async function open(
    rollbackPaths: GitBackendApi['rollbackPaths'] = vi.fn(async () => RESULT),
    files: readonly WorkingTreeFile[] = FILES,
  ) {
    TestBed.configureTestingModule({
      imports: [GitRollbackDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: { rollbackPaths } }],
    });
    const fixture = TestBed.createComponent(GitRollbackDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('scopeKind', 'directory');
    fixture.componentRef.setInput('scopeLabel', 'site');
    fixture.componentRef.setInput('files', files);
    fixture.componentRef.setInput('open', true);
    const completed: GitRollbackCompletedEvent[] = [];
    let closed = 0;
    fixture.componentInstance.rolledBack.subscribe((ev) => completed.push(ev));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, rollbackPaths, completed, closedCount: () => closed };
  }

  async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();
  }

  const host = (fixture: ComponentFixture<unknown>) => fixture.nativeElement as HTMLElement;
  const rowBox = (fixture: ComponentFixture<unknown>, path: string) => {
    const box = host(fixture).querySelector<HTMLInputElement>(
      `input[type="checkbox"][data-path="${path}"]`,
    );
    if (!box) {
      throw new Error(`row checkbox for ${path} missing`);
    }
    return box;
  };
  const button = (fixture: ComponentFixture<unknown>, testId: string) => {
    const btn = host(fixture).querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
    if (!btn) {
      throw new Error(`button ${testId} missing`);
    }
    return btn;
  };
  const deleteBox = (fixture: ComponentFixture<unknown>) => {
    const box = host(fixture).querySelector<HTMLInputElement>(
      '[data-testid="git-rollback-delete-untracked"]',
    );
    if (!box) {
      throw new Error('delete-untracked checkbox missing');
    }
    return box;
  };

  it('lists the affected files with status badges and preselects only tracked changes', async () => {
    const { fixture } = await open();

    expect(host(fixture).querySelector('dialog')?.hasAttribute('open')).toBe(true);
    expect(host(fixture).querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Rollback Changes',
    );
    expect(
      host(fixture).querySelector('[data-testid="git-rollback-scope"]')?.textContent,
    ).toContain('site');
    const badges = Array.from(host(fixture).querySelectorAll('.dc-grb-badge')).map((el) =>
      el.textContent?.trim(),
    );
    expect(badges).toEqual(['M', 'A', 'D', '?']);

    expect(rowBox(fixture, 'site/index.html').checked).toBe(true);
    expect(rowBox(fixture, 'site/new.css').checked).toBe(true);
    expect(rowBox(fixture, 'site/old.js').checked).toBe(true);
    const untracked = rowBox(fixture, 'site/notes.txt');
    expect(untracked.checked).toBe(false);
    expect(untracked.disabled).toBe(true);

    expect(deleteBox(fixture).checked).toBe(false);
    expect(fixture.componentInstance.deleteUntracked()).toBe(false);
    expect(host(fixture).querySelector('[role="alert"]')).toBeNull();
    expect(button(fixture, 'git-rollback-confirm').disabled).toBe(false);
  });

  it('puts the initial focus on Cancel and closes on Escape', async () => {
    const { fixture, closedCount, rollbackPaths } = await open();

    const cancel = button(fixture, 'git-rollback-cancel');
    expect(cancel.hasAttribute('data-autofocus')).toBe(true);
    expect(document.activeElement).toBe(cancel);

    const dialog = host(fixture).querySelector('dialog');
    dialog?.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);

    expect(closedCount()).toBe(1);
    expect(rollbackPaths).not.toHaveBeenCalled();
  });

  it('rolls back exactly the checked files and never deletes untracked files by default', async () => {
    const { fixture, rollbackPaths, completed } = await open();

    rowBox(fixture, 'site/old.js').click();
    await settle(fixture);
    button(fixture, 'git-rollback-confirm').click();
    await settle(fixture);

    expect(rollbackPaths).toHaveBeenCalledTimes(1);
    expect(rollbackPaths).toHaveBeenCalledWith('/repo', ['site/index.html', 'site/new.css'], false);
    expect(completed).toEqual([
      { result: RESULT, paths: ['site/index.html', 'site/new.css'], deleteUntracked: false },
    ]);
  });

  it('includes untracked files only after the delete option was switched on, with a warning', async () => {
    const { fixture, rollbackPaths } = await open();

    deleteBox(fixture).click();
    await settle(fixture);

    expect(host(fixture).querySelector('[role="alert"]')?.textContent).toContain('deleted');
    const untracked = rowBox(fixture, 'site/notes.txt');
    expect(untracked.disabled).toBe(false);
    expect(untracked.checked).toBe(true);

    button(fixture, 'git-rollback-confirm').click();
    await settle(fixture);
    expect(rollbackPaths).toHaveBeenCalledWith(
      '/repo',
      ['site/index.html', 'site/new.css', 'site/old.js', 'site/notes.txt'],
      true,
    );
  });

  it('disables Rollback when nothing is selected and restores the selection with Select All', async () => {
    const { fixture, rollbackPaths } = await open();

    button(fixture, 'git-rollback-select-none').click();
    await settle(fixture);
    expect(rowBox(fixture, 'site/index.html').checked).toBe(false);
    expect(button(fixture, 'git-rollback-confirm').disabled).toBe(true);
    button(fixture, 'git-rollback-confirm').click();
    await settle(fixture);
    expect(rollbackPaths).not.toHaveBeenCalled();

    button(fixture, 'git-rollback-select-all').click();
    await settle(fixture);
    expect(rowBox(fixture, 'site/index.html').checked).toBe(true);
    expect(rowBox(fixture, 'site/notes.txt').checked).toBe(false);
    expect(button(fixture, 'git-rollback-confirm').disabled).toBe(false);
  });

  it('keeps the dialog open and shows the backend error when the rollback fails', async () => {
    const failing = vi.fn(async () => {
      throw new Error('fatal: unable to write index');
    });
    const { fixture, completed, closedCount } = await open(failing);

    button(fixture, 'git-rollback-confirm').click();
    await settle(fixture);

    expect(completed).toEqual([]);
    expect(closedCount()).toBe(0);
    expect(
      host(fixture).querySelector('[data-testid="git-rollback-error"]')?.textContent,
    ).toContain('unable to write index');
    expect(button(fixture, 'git-rollback-confirm').disabled).toBe(false);
  });

  it('offers nothing to roll back for an empty scope', async () => {
    const { fixture } = await open(undefined, []);
    expect(host(fixture).querySelector('[data-testid="git-rollback-empty"]')).not.toBeNull();
    expect(button(fixture, 'git-rollback-confirm').disabled).toBe(true);
  });

  it('resets its selection every time it is opened again', async () => {
    const { fixture } = await open();
    deleteBox(fixture).click();
    button(fixture, 'git-rollback-select-none').click();
    await settle(fixture);

    fixture.componentRef.setInput('open', false);
    await settle(fixture);
    fixture.componentRef.setInput('open', true);
    await settle(fixture);

    expect(deleteBox(fixture).checked).toBe(false);
    expect(rowBox(fixture, 'site/index.html').checked).toBe(true);
    expect(rowBox(fixture, 'site/notes.txt').disabled).toBe(true);
  });

  it('is fully translated into German', async () => {
    const { fixture } = await open();
    await TestBed.inject(I18nService).setLocale('de');
    await settle(fixture);

    expect(host(fixture).querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Änderungen verwerfen',
    );
    expect(button(fixture, 'git-rollback-cancel').textContent?.trim()).toBe('Abbrechen');
    expect(button(fixture, 'git-rollback-confirm').textContent?.trim()).toBe('Verwerfen');
    expect(deleteBox(fixture).closest('label')?.textContent).toContain(
      'Lokale Kopien nicht versionierter Dateien löschen',
    );
    await TestBed.inject(I18nService).setLocale('en');
  });
});
