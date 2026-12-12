import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  GitBadgeCellRenderer,
  GitBranchTagPickerDialogComponent,
  gitRefArgument,
  gitRefDisplayName,
} from '@dev-commander/git-browser';
import { BranchRef, GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * The refs exactly as the desktop backend reports them for a clone that has a branch and a tag
 * named `feature` (Git 2.51): Git abbreviates the two ambiguous refs to `heads/feature` and
 * `tags/feature`, everything else to the plain name.
 */
const REFS: readonly BranchRef[] = [
  {
    name: 'v1.0',
    fullRef: 'refs/tags/v1.0',
    kind: 'tag',
    isHead: false,
    targetHash: 'eeee5555aaaa0000',
  },
  {
    name: 'origin/main',
    fullRef: 'refs/remotes/origin/main',
    kind: 'remote',
    isHead: false,
    targetHash: 'aaaa1111bbbb0000',
  },
  {
    name: 'main',
    fullRef: 'refs/heads/main',
    kind: 'local',
    isHead: true,
    targetHash: 'aaaa1111bbbb0000',
  },
  {
    name: 'heads/feature',
    fullRef: 'refs/heads/feature',
    kind: 'local',
    isHead: false,
    targetHash: 'bbbb2222cccc0000',
  },
  {
    name: 'origin/feature',
    fullRef: 'refs/remotes/origin/feature',
    kind: 'remote',
    isHead: false,
    targetHash: 'bbbb2222cccc0000',
  },
  {
    name: 'tags/feature',
    fullRef: 'refs/tags/feature',
    kind: 'tag',
    isHead: false,
    targetHash: 'dddd4444eeee0000',
  },
];

type ListRefs = (repoPath: string) => Promise<readonly BranchRef[]>;

describe('Prompt 032 - GitBranchTagPickerDialogComponent', () => {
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

  async function open(listBranchesAndTags: ListRefs = async () => REFS) {
    const list = vi.fn(listBranchesAndTags);
    TestBed.configureTestingModule({
      imports: [GitBranchTagPickerDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: { listBranchesAndTags: list } }],
    });
    const fixture = TestBed.createComponent(GitBranchTagPickerDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('isDir', true);
    fixture.componentRef.setInput('targetLabel', 'site/');
    fixture.componentRef.setInput('open', true);
    const picked: BranchRef[] = [];
    let closed = 0;
    fixture.componentInstance.refPicked.subscribe((ref) => picked.push(ref));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, list, picked, closedCount: () => closed };
  }

  const host = (fixture: ComponentFixture<unknown>) => fixture.nativeElement as HTMLElement;
  const byTestId = <T extends HTMLElement>(fixture: ComponentFixture<unknown>, id: string): T => {
    const el = host(fixture).querySelector<T>(`[data-testid="${id}"]`);
    if (!el) {
      throw new Error(`element ${id} missing`);
    }
    return el;
  };
  const tab = (fixture: ComponentFixture<unknown>, filter: string): HTMLButtonElement => {
    const el = host(fixture).querySelector<HTMLButtonElement>(
      `[role="tab"][data-filter="${filter}"]`,
    );
    if (!el) {
      throw new Error(`tab ${filter} missing`);
    }
    return el;
  };
  const tabLabels = (fixture: ComponentFixture<unknown>): string[] =>
    Array.from(host(fixture).querySelectorAll('[role="tab"]')).map((el) =>
      (el.textContent ?? '').replace(/\s+/g, ' ').trim(),
    );

  /** `[name, current, type, hash]` per row, read from the model the GuiExpert grid is bound to. */
  function gridRows(fixture: ComponentFixture<GitBranchTagPickerDialogComponent>): string[][] {
    const body = fixture.componentInstance.tableModel().getBodyModel();
    const rows: string[][] = [];
    for (let row = 0; row < body.getRowCount(); row++) {
      rows.push([0, 1, 2, 3].map((col) => String(body.getValueAt(row, col))));
    }
    return rows;
  }

  async function type(fixture: ComponentFixture<unknown>, text: string): Promise<void> {
    const input = byTestId<HTMLInputElement>(fixture, 'git-ref-picker-search');
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await settle(fixture);
  }

  async function press(
    fixture: ComponentFixture<unknown>,
    key: string,
    target?: HTMLElement,
  ): Promise<void> {
    (target ?? byTestId<HTMLInputElement>(fixture, 'git-ref-picker-search')).dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
    );
    await settle(fixture);
  }

  it('groups the refs as Local, Remote and Tags in a GuiExpert grid and marks HEAD', async () => {
    const { fixture, list } = await open();

    expect(list).toHaveBeenCalledWith('/repo');
    expect(host(fixture).querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Compare with Branch or Tag',
    );
    expect(byTestId(fixture, 'git-ref-picker-target').textContent).toContain('site/');

    const table = host(fixture).querySelector('dc-data-grid .ge-table');
    expect(table?.getAttribute('role')).toBe('grid');
    expect(table?.getAttribute('aria-rowcount')).toBe('7');
    expect(
      fixture.componentInstance
        .tableModel()
        .getColumnDefs()
        ?.map((def) => def.headerLabel),
    ).toEqual(['Name', 'Current', 'Type', 'Hash']);
    // Local branches first, then remote branches, then tags; sorted by name inside a group.
    expect(gridRows(fixture)).toEqual([
      ['feature', '', 'Local branch', 'bbbb222'],
      ['main', 'HEAD', 'Local branch', 'aaaa111'],
      ['origin/feature', '', 'Remote branch', 'bbbb222'],
      ['origin/main', '', 'Remote branch', 'aaaa111'],
      ['feature', '', 'Tag', 'dddd444'],
      ['v1.0', '', 'Tag', 'eeee555'],
    ]);
    expect(byTestId(fixture, 'git-ref-picker-head').textContent?.trim()).toBe(
      'Current branch: main',
    );
    expect(tabLabels(fixture)).toEqual(['All 6', 'Local 2', 'Remote 2', 'Tags 2']);
    expect(tab(fixture, 'all').getAttribute('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(byTestId(fixture, 'git-ref-picker-search'));
  });

  it('renders the HEAD marker as a badge and leaves other rows empty', async () => {
    const { fixture } = await open();
    const renderer = fixture.componentInstance.tableModel().getColumnDef(1)?.rendererMap.body;
    if (!(renderer instanceof GitBadgeCellRenderer)) {
      throw new Error('badge renderer missing on the Current column');
    }
    const body = fixture.componentInstance.tableModel().getBodyModel();

    const headCell = document.createElement('div');
    renderer.render(headCell, 1, 1, 'body', body, 'HEAD');
    expect(headCell.querySelector('.dc-gpk-badge')?.textContent).toBe('HEAD');

    const otherCell = document.createElement('div');
    otherCell.textContent = 'stale';
    renderer.render(otherCell, 0, 1, 'body', body, '');
    expect(otherCell.textContent).toBe('');
    expect(otherCell.querySelector('.dc-gpk-badge')).toBeNull();
  });

  it('filters by the Local, Remote and Tags tabs', async () => {
    const { fixture } = await open();

    tab(fixture, 'local').click();
    await settle(fixture);
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['feature', 'main']);
    expect(tab(fixture, 'local').getAttribute('aria-selected')).toBe('true');
    expect(tab(fixture, 'all').getAttribute('aria-selected')).toBe('false');

    tab(fixture, 'remote').click();
    await settle(fixture);
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['origin/feature', 'origin/main']);

    tab(fixture, 'tag').click();
    await settle(fixture);
    expect(gridRows(fixture).map((row) => [row[0], row[2]])).toEqual([
      ['feature', 'Tag'],
      ['v1.0', 'Tag'],
    ]);

    // Arrow keys on the tab list switch the filter (roving tabindex).
    await press(fixture, 'ArrowRight', tab(fixture, 'tag'));
    expect(fixture.componentInstance.filter()).toBe('all');
    await press(fixture, 'ArrowLeft', tab(fixture, 'all'));
    expect(fixture.componentInstance.filter()).toBe('tag');
    expect(tab(fixture, 'tag').getAttribute('tabindex')).toBe('0');
    expect(tab(fixture, 'all').getAttribute('tabindex')).toBe('-1');
  });

  it('combines the search field with the tabs and updates the tab counts', async () => {
    const { fixture } = await open();

    await type(fixture, 'FEAT');
    expect(gridRows(fixture).map((row) => [row[0], row[2]])).toEqual([
      ['feature', 'Local branch'],
      ['origin/feature', 'Remote branch'],
      ['feature', 'Tag'],
    ]);
    expect(tabLabels(fixture)).toEqual(['All 3', 'Local 1', 'Remote 1', 'Tags 1']);

    tab(fixture, 'remote').click();
    await settle(fixture);
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['origin/feature']);

    // A hash prefix finds the refs that point at the commit.
    tab(fixture, 'all').click();
    await type(fixture, 'aaaa1');
    expect(gridRows(fixture).map((row) => row[0])).toEqual(['main', 'origin/main']);

    await type(fixture, 'nothing-like-this');
    expect(host(fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId(fixture, 'git-ref-picker-no-match').textContent?.trim()).toBe(
      'No branch or tag matches the filter.',
    );
    expect(byTestId<HTMLButtonElement>(fixture, 'git-ref-picker-confirm').disabled).toBe(true);
  });

  it('picks a ref with the keyboard: arrows move the selection, Enter confirms', async () => {
    const { fixture, picked } = await open();
    const grid = fixture.componentInstance.grid;

    await press(fixture, 'ArrowDown');
    await press(fixture, 'ArrowDown');
    expect(grid.selectedIndex()).toBe(2);
    await press(fixture, 'ArrowUp');
    expect(grid.selectedIndex()).toBe(1);
    await press(fixture, 'Enter');
    expect(picked).toEqual([REFS[2]]); // main

    // After switching the filter the selection starts at the first shown row again.
    tab(fixture, 'tag').click();
    await settle(fixture);
    expect(grid.selectedIndex()).toBe(0);
    await press(fixture, 'PageDown');
    expect(grid.selectedIndex()).toBe(1);
    await press(fixture, 'Enter');
    expect(picked[1]).toEqual(REFS[0]); // v1.0

    // Enter on a focused button activates the button instead of picking a ref.
    await press(fixture, 'Enter', byTestId(fixture, 'git-ref-picker-cancel'));
    expect(picked.length).toBe(2);
  });

  it('picks a ref with a double click or the Compare button and closes on Escape', async () => {
    const { fixture, picked, closedCount } = await open();
    const grid = fixture.componentInstance.grid;

    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 0, clickCount: 1 });
    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 0, clickCount: 2 });
    expect(picked.map((ref) => ref.fullRef)).toEqual(['refs/heads/feature']);

    grid.onMouseClicked({ areaIdent: 'body', rowIndex: 4, clickCount: 1 });
    await settle(fixture);
    byTestId<HTMLButtonElement>(fixture, 'git-ref-picker-confirm').click();
    // The emitted ref carries the full name Git needs, for the branch and for the tag.
    expect(picked.map((ref) => ref.fullRef)).toEqual(['refs/heads/feature', 'refs/tags/feature']);

    host(fixture)
      .querySelector('dialog')
      ?.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closedCount()).toBe(1);
  });

  it('shows a branch and a tag of the same name by their plain name and keeps their full refs apart', async () => {
    const { fixture, picked } = await open();

    // Git's `heads/feature` and `tags/feature` are shown as `feature`; the type column differs.
    const featureRows = gridRows(fixture).filter((row) => row[0] === 'feature');
    expect(featureRows).toEqual([
      ['feature', '', 'Local branch', 'bbbb222'],
      ['feature', '', 'Tag', 'dddd444'],
    ]);
    expect(
      gridRows(fixture).some((row) => row[0].includes('heads/') || row[0].includes('tags/')),
    ).toBe(false);

    // Searching for the plain name finds the branch, the remote branch and the tag.
    await type(fixture, 'feature');
    expect(gridRows(fixture).map((row) => `${row[2]}:${row[0]}`)).toEqual([
      'Local branch:feature',
      'Remote branch:origin/feature',
      'Tag:feature',
    ]);
    tab(fixture, 'tag').click();
    await settle(fixture);
    await press(fixture, 'Enter');
    expect(picked.map((ref) => ref.fullRef)).toEqual(['refs/tags/feature']);

    expect(gitRefDisplayName(REFS[3])).toBe('feature');
    expect(gitRefDisplayName(REFS[5])).toBe('feature');
    expect(gitRefDisplayName(REFS[1])).toBe('origin/main');
    expect(gitRefDisplayName(REFS[0])).toBe('v1.0');
    expect(gitRefArgument(REFS[3])).toBe('refs/heads/feature');
    expect(gitRefArgument(REFS[5])).toBe('refs/tags/feature');
  });

  it('falls back to the short name for a list without full refs (older remote server)', () => {
    const legacy = { name: 'main', fullRef: '', kind: 'local' } as const;
    expect(gitRefDisplayName(legacy)).toBe('main');
    expect(gitRefArgument(legacy)).toBe('main');
  });

  it('shows honest empty and error states', async () => {
    const empty = await open(async () => []);
    expect(host(empty.fixture).querySelector('dc-data-grid')).toBeNull();
    expect(byTestId(empty.fixture, 'git-ref-picker-empty').textContent?.trim()).toBe(
      'This repository has no branches or tags yet.',
    );
    expect(host(empty.fixture).querySelector('[data-testid="git-ref-picker-head"]')).toBeNull();
    TestBed.resetTestingModule();

    const failing = await open(async () => {
      throw new Error('fatal: bad object');
    });
    expect(host(failing.fixture).querySelector('[role="alert"]')?.textContent?.trim()).toBe(
      'fatal: bad object',
    );
  });
});
