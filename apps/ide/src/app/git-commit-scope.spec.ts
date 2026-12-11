import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  InMemoryGitBackend,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

describe('Prompt 031 - path scope of the Git commit view', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    fixture.detectChanges();
  }

  async function mount() {
    const backend = new InMemoryGitBackend();
    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitBrowserComponent);
    await settle(fixture);
    const gb = fixture.componentInstance;
    const all = gb.status().files;
    const dir = all.find((f) => f.path.includes('/'))?.path.split('/')[0] ?? '';
    const inDir = all.filter((f) => f.path.startsWith(`${dir}/`));
    const outside = all.filter((f) => !f.path.startsWith(`${dir}/`));
    if (!dir || inDir.length === 0 || outside.length === 0) {
      throw new Error('fixture needs changed files inside and outside one folder');
    }
    const listed = (): string[] =>
      Array.from(
        (fixture.nativeElement as HTMLElement).querySelectorAll(
          '.dc-gb-stage-row .dc-gb-file-path',
        ),
      ).map((el) => el.textContent?.trim() ?? '');
    const chip = () =>
      (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(
        '[data-testid="git-scope-chip"]',
      );
    return { fixture, gb, backend, dir, inDir, outside, all, listed, chip };
  }
  const pathsOf = (files: readonly WorkingTreeFile[]) => files.map((f) => f.path);

  it('filters the commit view to a folder, shows a clearable chip and focuses the message', async () => {
    const { fixture, gb, dir, inDir, all, listed, chip } = await mount();

    gb.openCommitForPath(dir, true);
    await settle(fixture);

    expect(gb.activeTab()).toBe('commit');
    expect(listed()).toEqual(pathsOf(inDir));
    expect(chip()?.textContent).toContain(`${dir}/`);
    const message = (fixture.nativeElement as HTMLElement).querySelector(
      'textarea[aria-label="Commit message"]',
    );
    expect(document.activeElement).toBe(message);

    chip()?.querySelector<HTMLButtonElement>('button')?.click();
    await settle(fixture);
    expect(chip()).toBeNull();
    expect(listed()).toEqual(pathsOf(all));
  });

  it('selects a single file in the diff preview when the scope is a file', async () => {
    const { fixture, gb, inDir, listed } = await mount();
    const file = inDir[0].path;

    gb.openCommitForPath(file, false);
    await settle(fixture);

    expect(listed()).toEqual([file]);
    expect(gb.activeWorkingDiff()?.path).toBe(file);
  });

  it('opens the changes of a folder with the first file selected and without stealing focus', async () => {
    const { fixture, gb, dir, inDir } = await mount();

    gb.openChangesForPath(dir, true);
    await settle(fixture);

    expect(gb.activeTab()).toBe('commit');
    expect(gb.activeWorkingDiff()?.path).toBe(inDir[0].path);
    expect(document.activeElement?.tagName).not.toBe('TEXTAREA');
  });

  it('shows the whole repository for the root path', async () => {
    const { fixture, gb, all, listed, chip } = await mount();

    gb.openCommitForPath('.', true);
    await settle(fixture);

    expect(chip()).toBeNull();
    expect(listed()).toEqual(pathsOf(all));
  });

  it('stages and unstages only the scope and warns about staged files outside of it', async () => {
    const { fixture, gb, backend, dir, inDir, outside } = await mount();
    const stagePaths = vi.spyOn(backend, 'stagePaths');
    const unstagePaths = vi.spyOn(backend, 'unstagePaths');
    await backend.unstagePaths('/repo', ['.']);
    await backend.stageFile('/repo', outside[0].path);

    gb.openCommitForPath(dir, true);
    await settle(fixture);
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="git-scope-outside-hint"]')?.textContent).toContain('1');

    const buttons = Array.from(
      el.querySelectorAll<HTMLButtonElement>('.dc-gb-staging-pane button'),
    );
    buttons.find((b) => b.textContent?.includes('Stage All'))?.click();
    await settle(fixture);
    expect(stagePaths).toHaveBeenLastCalledWith(gb.repoPath(), [dir]);
    const staged = gb.status().files.filter((f) => f.staged);
    expect(pathsOf(staged).sort()).toEqual([...pathsOf(inDir), outside[0].path].sort());

    buttons.find((b) => b.textContent?.includes('Unstage All'))?.click();
    await settle(fixture);
    expect(unstagePaths).toHaveBeenLastCalledWith(gb.repoPath(), [dir]);
    expect(pathsOf(gb.status().files.filter((f) => f.staged))).toEqual([outside[0].path]);
  });
});
