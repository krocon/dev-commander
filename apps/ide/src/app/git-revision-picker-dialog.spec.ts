import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitRevisionPickerDialogComponent } from '@dev-commander/git-browser';
import { CommitGraphRow, GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

function commit(hash: string, subject: string, author: string, timestamp: string): CommitGraphRow {
  return {
    commit: {
      hash,
      shortHash: hash.slice(0, 7),
      author,
      timestamp,
      subject,
      parents: [],
      refs: [],
      lane: 0,
    },
    lane: 0,
    colorIndex: 0,
    edges: [],
    activeLanes: [],
  };
}

const COMMITS: readonly CommitGraphRow[] = [
  commit('c3c3c3c3aaaa1111', 'feat: add footer', 'Ada', '2026-12-10T09:30:00+01:00'),
  commit('b2b2b2b2bbbb2222', 'fix: header typo', 'Grace', '2026-12-09T18:05:00+01:00'),
  commit('a1a1a1a1cccc3333', 'chore: initial site', 'Ada', '2026-12-08T08:00:00+01:00'),
];

type FileHistory = (
  repoPath: string,
  filePath: string,
  limit?: number,
  options?: { readonly branch?: string },
) => Promise<readonly CommitGraphRow[]>;

describe('Prompt 032 - GitRevisionPickerDialogComponent', () => {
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

  async function open(
    fileHistory: FileHistory = async () => COMMITS,
    inputs: { relPath?: string; isDir?: boolean; targetLabel?: string } = {},
  ) {
    const history = vi.fn(fileHistory);
    TestBed.configureTestingModule({
      imports: [GitRevisionPickerDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: { fileHistory: history } }],
    });
    const fixture = TestBed.createComponent(GitRevisionPickerDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('relPath', inputs.relPath ?? 'site/index.html');
    fixture.componentRef.setInput('isDir', inputs.isDir ?? false);
    fixture.componentRef.setInput('targetLabel', inputs.targetLabel ?? 'site/index.html');
    fixture.componentRef.setInput('open', true);
    const picked: CommitGraphRow[] = [];
    let closed = 0;
    fixture.componentInstance.revisionPicked.subscribe((row) => picked.push(row));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, history, picked, closedCount: () => closed };
  }

  const host = (fixture: ComponentFixture<unknown>) => fixture.nativeElement as HTMLElement;
  const byTestId = <T extends HTMLElement>(fixture: ComponentFixture<unknown>, id: string): T => {
    const el = host(fixture).querySelector<T>(`[data-testid="${id}"]`);
    if (!el) {
      throw new Error(`element ${id} missing`);
    }
    return el;
  };
  const hasTestId = (fixture: ComponentFixture<unknown>, id: string): boolean =>
    host(fixture).querySelector(`[data-testid="${id}"]`) !== null;

  /** The cell values the GuiExpert table shows, read from the model the grid is bound to. */
  function gridRows(fixture: ComponentFixture<GitRevisionPickerDialogComponent>): string[][] {
    const body = fixture.componentInstance.tableModel().getBodyModel();
    const rows: string[][] = [];
    for (let row = 0; row < body.getRowCount(); row++) {
      rows.push([0, 1, 2, 3].map((col) => String(body.getValueAt(row, col))));
    }
    return rows;
  }

  async function type(fixture: ComponentFixture<unknown>, text: string): Promise<void> {
    const input = byTestId<HTMLInputElement>(fixture, 'git-revision-picker-search');
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await settle(fixture);
  }

  async function press(fixture: ComponentFixture<unknown>, key: string): Promise<KeyboardEvent> {
    const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
    byTestId<HTMLInputElement>(fixture, 'git-revision-picker-search').dispatchEvent(event);
    await settle(fixture);
    return event;
  }

  it('loads the history of the path and shows the commits in the GuiExpert grid', async () => {
    const { fixture, history } = await open();

    expect(history).toHaveBeenCalledTimes(1);
    expect(history).toHaveBeenCalledWith('/repo', 'site/index.html', 200, { branch: 'HEAD' });
    expect(host(fixture).querySelector('dialog')?.hasAttribute('open')).toBe(true);
    expect(host(fixture).querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Compare with Revision',
    );
    expect(byTestId(fixture, 'git-revision-picker-target').textContent).toContain(
      'site/index.html',
    );

    // A real GuiExpert table is mounted: 3 commits + 1 header row, 4 columns.
    const table = host(fixture).querySelector('dc-data-grid .ge-table');
    expect(table?.getAttribute('role')).toBe('grid');
    expect(table?.getAttribute('aria-rowcount')).toBe('4');
    expect(table?.getAttribute('aria-colcount')).toBe('4');
    expect(
      fixture.componentInstance
        .tableModel()
        .getColumnDefs()
        ?.map((def) => def.headerLabel),
    ).toEqual(['Hash', 'Subject', 'Author', 'Date']);
    expect(gridRows(fixture)).toEqual([
      ['c3c3c3c', 'feat: add footer', 'Ada', '2026-12-10 09:30'],
      ['b2b2b2b', 'fix: header typo', 'Grace', '2026-12-09 18:05'],
      ['a1a1a1a', 'chore: initial site', 'Ada', '2026-12-08 08:00'],
    ]);
    // The first cell the table rendered carries the 7 character hash.
    expect(table?.querySelector('[data-area="body"][data-row-index="0"]')?.textContent).toContain(
      'c3c3c3c',
    );
    expect(byTestId(fixture, 'git-revision-picker-count').textContent?.trim()).toBe('3 revisions');
    expect(document.activeElement).toBe(byTestId(fixture, 'git-revision-picker-search'));
  });

  it('asks for the history of the repository root with "."', async () => {
    const { history } = await open(undefined, { relPath: '', isDir: true, targetLabel: 'repo' });
    expect(history).toHaveBeenCalledWith('/repo', '.', 200, { branch: 'HEAD' });
  });

  it('shows a loading indicator until the history arrived', async () => {
    let resolve: (rows: readonly CommitGraphRow[]) => void = () => undefined;
    const { fixture } = await open(
      () => new Promise<readonly CommitGraphRow[]>((done) => (resolve = done)),
    );

    expect(byTestId(fixture, 'git-revision-picker-loading').getAttribute('role')).toBe('status');
    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId<HTMLButtonElement>(fixture, 'git-revision-picker-confirm').disabled).toBe(true);

    resolve(COMMITS);
    await settle(fixture);
    expect(hasTestId(fixture, 'git-revision-picker-loading')).toBe(false);
    expect(gridRows(fixture).length).toBe(3);
  });

  it('filters by message text, author and hash', async () => {
    const { fixture } = await open();

    await type(fixture, 'HEADER');
    expect(gridRows(fixture).map((row) => row[1])).toEqual(['fix: header typo']);
    expect(byTestId(fixture, 'git-revision-picker-count').textContent?.trim()).toBe('1 revision');

    await type(fixture, 'ada');
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['c3c3c3c', 'a1a1a1a']);

    // A hash fragment beyond the 7 displayed characters still finds the commit.
    await type(fixture, 'cccc3333');
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['a1a1a1a']);
    await type(fixture, 'B2B2');
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['b2b2b2b']);

    await type(fixture, 'no such commit');
    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId(fixture, 'git-revision-picker-no-match').textContent?.trim()).toBe(
      'No revision matches the filter.',
    );
    expect(byTestId<HTMLButtonElement>(fixture, 'git-revision-picker-confirm').disabled).toBe(true);

    await type(fixture, '');
    expect(gridRows(fixture).length).toBe(3);
  });

  it('moves the selection with the arrow keys and emits the revision on Enter', async () => {
    const { fixture, picked } = await open();
    const grid = fixture.componentInstance.grid;
    expect(grid.selectedIndex()).toBe(0);

    const down = await press(fixture, 'ArrowDown');
    expect(down.defaultPrevented).toBe(true);
    expect(grid.selectedIndex()).toBe(1);
    await press(fixture, 'ArrowDown');
    await press(fixture, 'ArrowDown');
    expect(grid.selectedIndex()).toBe(2); // stops at the last row
    await press(fixture, 'ArrowUp');
    expect(grid.selectedIndex()).toBe(1);
    expect(picked).toEqual([]);

    await press(fixture, 'Enter');
    expect(picked.map((row) => row.commit.hash)).toEqual(['b2b2b2b2bbbb2222']);

    // Home and End belong to the caret of the search field.
    const end = await press(fixture, 'End');
    expect(end.defaultPrevented).toBe(false);
    expect(grid.selectedIndex()).toBe(1);
  });

  it('selects the filtered row that is shown, not the row of the unfiltered list', async () => {
    const { fixture, picked } = await open();

    await press(fixture, 'ArrowDown');
    await type(fixture, 'initial');
    expect(fixture.componentInstance.grid.selectedIndex()).toBe(0);
    await press(fixture, 'Enter');

    expect(picked.map((row) => row.commit.subject)).toEqual(['chore: initial site']);
  });

  it('emits the revision on a double click and on the Compare button', async () => {
    const { fixture, picked } = await open();
    const grid = fixture.componentInstance.grid;

    // The events GuiExpert reports for a double click on the third row.
    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 2, clickCount: 1 });
    expect(grid.selectedIndex()).toBe(2);
    expect(picked).toEqual([]);
    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 2, clickCount: 2 });
    expect(picked.map((row) => row.commit.hash)).toEqual(['a1a1a1a1cccc3333']);

    // Clicks on the header never select or pick.
    grid.onMouseClicked({ areaIdent: 'header', rowIndex: 0, clickCount: 2 });
    expect(picked.length).toBe(1);

    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 0, clickCount: 1 });
    await settle(fixture);
    byTestId<HTMLButtonElement>(fixture, 'git-revision-picker-confirm').click();
    expect(picked.map((row) => row.commit.hash)).toEqual(['a1a1a1a1cccc3333', 'c3c3c3c3aaaa1111']);
  });

  it('closes on Escape and on Cancel without picking a revision', async () => {
    const { fixture, picked, closedCount } = await open();

    host(fixture)
      .querySelector('dialog')
      ?.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closedCount()).toBe(1);

    byTestId<HTMLButtonElement>(fixture, 'git-revision-picker-cancel').click();
    expect(closedCount()).toBe(2);
    expect(picked).toEqual([]);
  });

  it('shows an honest empty state for a path without commits', async () => {
    const { fixture, picked } = await open(async () => []);

    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId(fixture, 'git-revision-picker-empty').textContent?.trim()).toBe(
      'No commits found for site/index.html.',
    );
    expect(byTestId(fixture, 'git-revision-picker-count').textContent?.trim()).toBe('0 revisions');
    expect(byTestId<HTMLButtonElement>(fixture, 'git-revision-picker-confirm').disabled).toBe(true);

    await press(fixture, 'ArrowDown');
    await press(fixture, 'Enter');
    expect(picked).toEqual([]);
  });

  it('reports a failing history request instead of an empty list', async () => {
    const { fixture } = await open(async () => {
      throw new Error('fatal: not a git repository');
    });

    const alert = host(fixture).querySelector('[role="alert"]');
    expect(alert?.textContent?.trim()).toBe('fatal: not a git repository');
    expect(hasTestId(fixture, 'git-revision-picker-empty')).toBe(false);
    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
  });
});
