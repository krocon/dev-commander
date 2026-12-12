import { ComponentFixture, TestBed } from '@angular/core/testing';
import { DIFF_BACKEND_API, InMemoryDiffBackend } from '@dev-commander/file-compare/backend';
import {
  GitBadgeCellRenderer,
  GitDirectoryDiffDialogComponent,
  GitDirectoryDiffOpenEvent,
} from '@dev-commander/git-browser';
import {
  ChangedFileEntry,
  GIT_BACKEND_API,
  GitBackendApi,
  GitFileAtRevision,
  GitFileDiffPair,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

const ENTRIES: readonly ChangedFileEntry[] = [
  {
    path: 'site/css/main.css',
    oldPath: 'site/css/app.css',
    status: 'renamed',
    additions: 1,
    deletions: 1,
  },
  { path: 'site/feature.txt', status: 'deleted', additions: 0, deletions: 1 },
  { path: 'site/index.html', status: 'modified', additions: 1, deletions: 2 },
  { path: 'site/new.html', status: 'added', additions: 4, deletions: 0 },
  { path: 'site/notes.txt', status: 'untracked', additions: 0, deletions: 0 },
];

const REF = 'refs/heads/feature';

describe('Prompt 032 - GitDirectoryDiffDialogComponent', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();
  }

  function fakeBackend(entries: readonly ChangedFileEntry[] | Error) {
    return {
      diffPathAgainstRev: vi.fn(async () => {
        if (entries instanceof Error) {
          throw entries;
        }
        return entries;
      }),
      getFileRevisionsDiff: vi.fn(
        async (_repo: string, filePath: string): Promise<GitFileDiffPair> => ({
          path: filePath,
          leftLabel: 'backend left label',
          rightLabel: 'backend right label',
          leftContent: `feature version of ${filePath}\n`,
          rightContent: `local version of ${filePath}\n`,
        }),
      ),
      readFileAtRevision: vi.fn(
        async (_repo: string, revision: string, filePath: string): Promise<GitFileAtRevision> => ({
          path: filePath,
          revision,
          resolvedShortHash: 'bbbb222',
          content: `feature version of ${filePath}\n`,
          isBinary: false,
          byteLen: 1,
        }),
      ),
    };
  }

  async function open(
    entries: readonly ChangedFileEntry[] | Error = ENTRIES,
    override: Partial<GitBackendApi> = {},
  ) {
    const backend = { ...fakeBackend(entries), ...override };
    TestBed.configureTestingModule({
      imports: [GitDirectoryDiffDialogComponent],
      providers: [
        { provide: GIT_BACKEND_API, useValue: backend },
        { provide: DIFF_BACKEND_API, useFactory: () => new InMemoryDiffBackend() },
      ],
    });
    const fixture = TestBed.createComponent(GitDirectoryDiffDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('relDir', 'site');
    fixture.componentRef.setInput('dirLabel', 'site/');
    fixture.componentRef.setInput('refName', REF);
    fixture.componentRef.setInput('refLabel', 'feature');
    fixture.componentRef.setInput('open', true);
    const opened: GitDirectoryDiffOpenEvent[] = [];
    let closed = 0;
    fixture.componentInstance.openInCompareRequested.subscribe((ev) => opened.push(ev));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, backend, opened, closedCount: () => closed };
  }

  const host = (fixture: ComponentFixture<unknown>) => fixture.nativeElement as HTMLElement;
  const byTestId = <T extends HTMLElement>(fixture: ComponentFixture<unknown>, id: string): T => {
    const el = host(fixture).querySelector<T>(`[data-testid="${id}"]`);
    if (!el) {
      throw new Error(`element ${id} missing`);
    }
    return el;
  };

  /** `[status badge, path, changes]` per row, read from the model the GuiExpert grid shows. */
  function gridRows(fixture: ComponentFixture<GitDirectoryDiffDialogComponent>): string[][] {
    const body = fixture.componentInstance.tableModel().getBodyModel();
    const rows: string[][] = [];
    for (let row = 0; row < body.getRowCount(); row++) {
      rows.push([0, 1, 2].map((col) => String(body.getValueAt(row, col))));
    }
    return rows;
  }

  async function press(fixture: ComponentFixture<unknown>, key: string): Promise<void> {
    host(fixture)
      .querySelector('.dc-gpk-body')
      ?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    await settle(fixture);
  }

  async function clickRow(
    fixture: ComponentFixture<GitDirectoryDiffDialogComponent>,
    rowIndex: number,
  ): Promise<void> {
    // The event GuiExpert reports for a single click on a body row.
    fixture.componentInstance.grid.onMouseClicked({ areaIdent: 'body', rowIndex, clickCount: 1 });
    await settle(fixture);
  }

  it('lists the changed files of the folder in a GuiExpert grid with status badges', async () => {
    const { fixture, backend } = await open();

    expect(backend.diffPathAgainstRev).toHaveBeenCalledTimes(1);
    expect(backend.diffPathAgainstRev).toHaveBeenCalledWith('/repo', REF, 'site', true);
    expect(host(fixture).querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Compare Directory',
    );
    expect(byTestId(fixture, 'git-directory-diff-target').textContent?.trim()).toBe(
      'site/ compared with feature',
    );

    const table = host(fixture).querySelector('dc-data-grid .ge-table');
    expect(table?.getAttribute('role')).toBe('grid');
    expect(table?.getAttribute('aria-rowcount')).toBe('6');
    expect(
      fixture.componentInstance
        .tableModel()
        .getColumnDefs()
        ?.map((def) => def.headerLabel),
    ).toEqual(['Status', 'Path', 'Changes']);
    expect(gridRows(fixture)).toEqual([
      ['R', 'site/css/app.css -> site/css/main.css', '+1 -1'],
      ['D', 'site/feature.txt', '+0 -1'],
      ['M', 'site/index.html', '+1 -2'],
      ['A', 'site/new.html', '+4 -0'],
      ['?', 'site/notes.txt', ''],
    ]);
    expect(byTestId(fixture, 'git-directory-diff-count').textContent?.trim()).toBe(
      '5 files differ',
    );

    const badge = fixture.componentInstance.tableModel().getColumnDef(0)?.rendererMap.body;
    if (!(badge instanceof GitBadgeCellRenderer)) {
      throw new Error('status badge renderer missing');
    }
    const cell = document.createElement('div');
    badge.render(cell, 0, 0, 'body', fixture.componentInstance.tableModel().getBodyModel(), 'M');
    expect(cell.querySelector('.dc-gpk-badge')?.textContent).toBe('M');

    // The list has the keyboard right away (there is no search field to focus instead).
    expect(document.activeElement).toBe(host(fixture).querySelector('.dc-gpk-body'));

    // Nothing is loaded before a file was chosen.
    expect(backend.getFileRevisionsDiff).not.toHaveBeenCalled();
    expect(host(fixture).querySelector('dc-file-compare')).toBeNull();
    expect(byTestId<HTMLButtonElement>(fixture, 'git-directory-diff-open').disabled).toBe(true);
  });

  it('asks for the whole repository when the folder is the repository root', async () => {
    const backend = fakeBackend(ENTRIES);
    TestBed.configureTestingModule({
      imports: [GitDirectoryDiffDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitDirectoryDiffDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('relDir', '');
    fixture.componentRef.setInput('refName', 'a1b2c3d4');
    fixture.componentRef.setInput('open', true);
    await settle(fixture);

    expect(backend.diffPathAgainstRev).toHaveBeenCalledWith('/repo', 'a1b2c3d4', null, true);
  });

  it('opens the side-by-side diff of a file on click', async () => {
    const { fixture, backend } = await open();

    await clickRow(fixture, 2);

    expect(backend.getFileRevisionsDiff).toHaveBeenCalledTimes(1);
    expect(backend.getFileRevisionsDiff).toHaveBeenCalledWith('/repo', 'site/index.html', {
      commitHash: REF,
      compareWithLocal: true,
    });
    const diff = fixture.componentInstance.activeDiff();
    expect(diff).toEqual({
      path: 'site/index.html',
      leftLabel: 'feature: index.html',
      rightLabel: 'Local: index.html',
      leftContent: 'feature version of site/index.html\n',
      rightContent: 'local version of site/index.html\n',
    });
    expect(fixture.componentInstance.diffMode()).toBe('sideBySide');
    const compare = host(fixture).querySelector('dc-file-compare');
    expect(compare).not.toBeNull();
    expect(compare?.textContent).toContain('feature: index.html');
    expect(compare?.textContent).toContain('Local: index.html');
    expect(byTestId<HTMLButtonElement>(fixture, 'git-directory-diff-open').disabled).toBe(false);
  });

  it('opens the diff of the selected file with Enter after moving with the arrow keys', async () => {
    const { fixture, backend } = await open();

    await press(fixture, 'ArrowDown');
    await press(fixture, 'ArrowDown');
    await press(fixture, 'ArrowDown');
    expect(backend.getFileRevisionsDiff).not.toHaveBeenCalled();
    await press(fixture, 'Enter');

    expect(backend.getFileRevisionsDiff).toHaveBeenCalledWith('/repo', 'site/new.html', {
      commitHash: REF,
      compareWithLocal: true,
    });
    expect(fixture.componentInstance.activeDiff()?.path).toBe('site/new.html');
  });

  it('reads the left side of a renamed file under its old name', async () => {
    const { fixture, backend } = await open();

    await clickRow(fixture, 0);

    expect(backend.readFileAtRevision).toHaveBeenCalledWith('/repo', REF, 'site/css/app.css');
    expect(fixture.componentInstance.activeDiff()).toEqual({
      path: 'site/css/main.css',
      leftLabel: 'feature: app.css',
      rightLabel: 'Local: main.css',
      leftContent: 'feature version of site/css/app.css\n',
      rightContent: 'local version of site/css/main.css\n',
    });
  });

  it('refuses a binary side with a clear message instead of showing garbled text', async () => {
    // What the backend answers for a binary file (`compare_revision_with_local`).
    const binary = await open(ENTRIES, {
      getFileRevisionsDiff: vi.fn(async () => {
        throw new Error('site/index.html is a binary file and cannot be compared as text');
      }),
    });
    await clickRow(binary.fixture, 2);
    expect(byTestId(binary.fixture, 'git-directory-diff-preview').textContent).toContain(
      'site/index.html is a binary file and cannot be compared as text',
    );
    expect(host(binary.fixture).querySelector('dc-file-compare')).toBeNull();
    TestBed.resetTestingModule();

    // A renamed file whose old version is binary: the left side is not replaced by nothing.
    const renamed = await open(ENTRIES, {
      readFileAtRevision: vi.fn(
        async (_repo: string, revision: string, filePath: string): Promise<GitFileAtRevision> => ({
          path: filePath,
          revision,
          resolvedShortHash: 'bbbb222',
          content: '',
          isBinary: true,
          byteLen: 4096,
        }),
      ),
    });
    await clickRow(renamed.fixture, 0);
    expect(byTestId(renamed.fixture, 'git-directory-diff-preview').textContent).toContain(
      'app.css is a binary file and cannot be compared as text',
    );
    expect(renamed.fixture.componentInstance.activeDiff()).toBeNull();
  });

  it('says when the previewed file has unsaved edits in the host editor', async () => {
    const { fixture } = await open();
    const asked: string[] = [];
    fixture.componentRef.setInput('unsavedCheck', async (relPath: string) => {
      asked.push(relPath);
      return relPath === 'site/index.html';
    });
    const hint = () =>
      host(fixture)
        .querySelector('[data-testid="git-directory-diff-unsaved"]')
        ?.textContent?.trim() ?? null;
    expect(hint()).toBeNull();

    await clickRow(fixture, 2);
    expect(asked).toEqual(['site/index.html']);
    expect(hint()).toBe(
      'index.html has unsaved changes in the editor. The preview shows the saved file.',
    );
    // The preview itself is still shown; the hint explains what "Local" is.
    expect(host(fixture).querySelector('dc-file-compare')).not.toBeNull();

    // Another file without unsaved edits: the hint goes away.
    await clickRow(fixture, 3);
    expect(asked).toEqual(['site/index.html', 'site/new.html']);
    expect(hint()).toBeNull();
  });

  it('shows no unsaved hint without a host check', async () => {
    const { fixture } = await open();
    await clickRow(fixture, 2);
    expect(host(fixture).querySelector('[data-testid="git-directory-diff-unsaved"]')).toBeNull();
    expect(fixture.componentInstance.activeDiff()?.path).toBe('site/index.html');
  });

  it('hands the shown file to the compare panel', async () => {
    const { fixture, opened } = await open();

    await clickRow(fixture, 2);
    byTestId<HTMLButtonElement>(fixture, 'git-directory-diff-open').click();

    expect(opened).toEqual([
      {
        path: 'site/index.html',
        pair: {
          path: 'site/index.html',
          leftLabel: 'feature: index.html',
          rightLabel: 'Local: index.html',
          leftContent: 'feature version of site/index.html\n',
          rightContent: 'local version of site/index.html\n',
        },
      },
    ]);
  });

  it('keeps the list usable when one file diff fails', async () => {
    const { fixture } = await open(ENTRIES, {
      getFileRevisionsDiff: vi.fn(async () => {
        throw new Error('fatal: bad revision');
      }),
    });

    await clickRow(fixture, 1);

    expect(fixture.componentInstance.activeDiff()).toBeNull();
    expect(byTestId(fixture, 'git-directory-diff-preview').textContent).toContain(
      'fatal: bad revision',
    );
    expect(gridRows(fixture).length).toBe(5);
    expect(byTestId<HTMLButtonElement>(fixture, 'git-directory-diff-open').disabled).toBe(true);
  });

  it('shows an honest empty state when nothing differs', async () => {
    const { fixture, closedCount } = await open([]);

    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId(fixture, 'git-directory-diff-empty').textContent?.trim()).toBe(
      'No differences between site/ and feature',
    );
    expect(byTestId(fixture, 'git-directory-diff-count').textContent?.trim()).toBe(
      '0 files differ',
    );
    expect(host(fixture).querySelector('dc-file-compare')).toBeNull();
    expect(byTestId(fixture, 'git-directory-diff-preview').textContent?.trim()).toBe('');

    byTestId<HTMLButtonElement>(fixture, 'git-directory-diff-close').click();
    expect(closedCount()).toBe(1);
  });

  it('reports a failing comparison and a backend without revision support', async () => {
    const failing = await open(new Error('fatal: unknown revision'));
    expect(host(failing.fixture).querySelector('[role="alert"]')?.textContent?.trim()).toBe(
      'fatal: unknown revision',
    );
    expect(
      host(failing.fixture).querySelector('[data-testid="git-directory-diff-empty"]'),
    ).toBeNull();
    TestBed.resetTestingModule();

    // `getFileRevisionsDiff` is the one optional backend method the dialog depends on.
    const unsupported = await open(ENTRIES, { getFileRevisionsDiff: undefined });
    await clickRow(unsupported.fixture, 2);
    expect(byTestId(unsupported.fixture, 'git-directory-diff-preview').textContent).toContain(
      'This Git backend cannot compare against a revision.',
    );
    expect(unsupported.fixture.componentInstance.activeDiff()).toBeNull();
  });
});
