import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  FlatTreeRow,
  ProjectExplorerComponent,
  ProjectExplorerService,
  withoutNestedPaths,
} from '@dev-commander/ide-workbench';

describe('Project Explorer multi-selection', () => {
  let explorer: ProjectExplorerService;
  let fixture: ComponentFixture<ProjectExplorerComponent>;
  let component: ProjectExplorerComponent;

  /** The first rows below the project root, in tree order. */
  function childRows(count: number): FlatTreeRow[] {
    const rows = explorer.visibleRows().filter((row) => row.depth > 0);
    expect(rows.length).toBeGreaterThanOrEqual(count);
    return rows.slice(0, count);
  }

  function paths(rows: readonly FlatTreeRow[]): string[] {
    return rows.map((row) => row.node.path);
  }

  function selected(): string[] {
    return paths(explorer.selectedRows());
  }

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [ProjectExplorerComponent],
    }).compileComponents();
    explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();
    fixture = TestBed.createComponent(ProjectExplorerComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  });

  it('adds and removes rows with Cmd/Ctrl+click and keeps a lead row', () => {
    const [a, b, c] = childRows(3);

    component.onRowClick(a, new MouseEvent('click'));
    component.onRowClick(c, new MouseEvent('click', { metaKey: true }));
    expect(selected()).toEqual(paths([a, c]));
    expect(explorer.selectedPath()).toBe(c.node.path);

    component.onRowClick(b, new MouseEvent('click', { ctrlKey: true }));
    expect(selected()).toEqual(paths([a, b, c]));

    // Taking the lead row out hands the lead to another selected row.
    component.onRowClick(b, new MouseEvent('click', { metaKey: true }));
    expect(selected()).toEqual(paths([a, c]));
    expect(explorer.selectedPath()).not.toBe(b.node.path);
    expect(explorer.selectedPaths().has(explorer.selectedPath() ?? '')).toBe(true);

    // A plain click is a single selection again.
    component.onRowClick(b, new MouseEvent('click'));
    expect(selected()).toEqual(paths([b]));
  });

  it('does not expand a folder on Cmd/Ctrl+click or Shift+click', () => {
    const folder = explorer.visibleRows().find((row) => row.depth > 0 && row.node.isDir);
    expect(folder).toBeDefined();
    if (!folder) return;
    const toggleSpy = vi.spyOn(explorer, 'toggleDirectory');

    component.onRowClick(folder, new MouseEvent('click', { metaKey: true }));
    component.onRowClick(folder, new MouseEvent('click', { shiftKey: true }));
    expect(toggleSpy).not.toHaveBeenCalled();
  });

  it('selects a range with Shift+click and with Shift+arrow keys from the same anchor', () => {
    const [a, b, c, d] = childRows(4);

    component.onRowClick(b, new MouseEvent('click'));
    component.onRowClick(d, new MouseEvent('click', { shiftKey: true }));
    expect(selected()).toEqual(paths([b, c, d]));

    // The anchor stays on b, so a Shift+click above it flips the range.
    component.onRowClick(a, new MouseEvent('click', { shiftKey: true }));
    expect(selected()).toEqual(paths([a, b]));

    component.onRowClick(b, new MouseEvent('click'));
    const shiftDown = (): KeyboardEvent =>
      new KeyboardEvent('keydown', { key: 'ArrowDown', shiftKey: true, cancelable: true });
    component.onRowKeydown(shiftDown(), b);
    component.onRowKeydown(shiftDown(), c);
    expect(selected()).toEqual(paths([b, c, d]));
    expect(explorer.selectedPath()).toBe(d.node.path);

    // Shift+ArrowUp shrinks the range again; Escape leaves only the lead row.
    component.onRowKeydown(
      new KeyboardEvent('keydown', { key: 'ArrowUp', shiftKey: true, cancelable: true }),
      d,
    );
    expect(selected()).toEqual(paths([b, c]));
    component.onRowKeydown(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }), c);
    expect(selected()).toEqual(paths([c]));
  });

  it('marks every selected row in the DOM', () => {
    const [a, , c] = childRows(3);
    explorer.selectPath(a.node.path);
    explorer.toggleSelection(c.node.path);
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const marked = Array.from(host.querySelectorAll('.dc-tree-row.selected')).map((el) =>
      el.getAttribute('data-row-path'),
    );
    expect(marked).toEqual(paths([a, c]));
    expect(host.querySelector('[role="tree"]')?.getAttribute('aria-multiselectable')).toBe('true');
  });

  it('copies names and paths of all selected rows, one per line', async () => {
    const rows = childRows(3);
    const payloads: (string | undefined)[] = [];
    component.actionRequested.subscribe((ev) => payloads.push(ev.payload));

    const menu = component.buildMultiSelectionMenuItems(rows);
    expect(menu.map((item) => item.id)).toEqual([
      'explorer.multi.copyNames',
      'explorer.multi.copyRelativePaths',
      'explorer.multi.copyAbsolutePaths',
      'explorer.multi.deleteTrash',
      'explorer.multi.deletePermanent',
    ]);

    for (const item of menu.slice(0, 3)) {
      item.action?.();
    }
    await vi.waitFor(() => expect(payloads).toHaveLength(3));
    expect(payloads).toEqual([
      rows.map((row) => row.node.name).join('\n'),
      rows.map((row) => row.node.relativePath).join('\n'),
      rows.map((row) => row.node.path).join('\n'),
    ]);
    expect(explorer.statusMessage()).toBe('Copied 3 absolute paths');
  });

  it('opens the multi-selection menu only for a right-click inside the selection', () => {
    const [a, b, c] = childRows(3);
    explorer.selectPath(a.node.path);
    explorer.toggleSelection(b.node.path);
    const multiSpy = vi.spyOn(component, 'buildMultiSelectionMenuItems');
    const singleSpy = vi.spyOn(component, 'buildContextMenuItems');
    const rightClick = (): MouseEvent => new MouseEvent('contextmenu', { cancelable: true });

    component.onRowContextMenu(rightClick(), a);
    expect(multiSpy).toHaveBeenCalledTimes(1);
    expect(singleSpy).not.toHaveBeenCalled();
    expect(selected()).toEqual(paths([a, b]));

    component.onRowContextMenu(rightClick(), c);
    expect(singleSpy).toHaveBeenCalledTimes(1);
    expect(selected()).toEqual(paths([c]));
  });

  it('asks once before deleting all selected rows and then deletes them', async () => {
    const [a, b, c] = childRows(3);
    const deleteSpy = vi.spyOn(explorer, 'deleteEntries');
    explorer.selectPath(a.node.path);
    explorer.selectRange(b.node.path);

    component.onRowKeydown(new KeyboardEvent('keydown', { key: 'Delete', cancelable: true }), b);
    expect(deleteSpy).not.toHaveBeenCalled();
    expect(component.pendingDelete()?.permanent).toBe(false);
    expect(component.pendingDelete()?.targets?.map((t) => t.path)).toEqual(paths([a, b]));

    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(document.body.textContent).toContain('Delete 2 Items?');

    await component.confirmPendingDelete(false);
    expect(deleteSpy).toHaveBeenCalledWith(paths([a, b]), false);
    const remaining = paths(explorer.visibleRows());
    expect(remaining).not.toContain(a.node.path);
    expect(remaining).not.toContain(b.node.path);
    expect(remaining).toContain(c.node.path);
    expect(explorer.selectedPaths().size).toBe(0);
    expect(explorer.statusMessage()).toBe('Moved 2 items to trash');
  });

  it('never offers to delete a project root together with other rows', () => {
    const root = explorer.visibleRows().find((row) => row.depth === 0);
    const [a] = childRows(1);
    expect(root).toBeDefined();
    if (!root) return;

    const menu = component.buildMultiSelectionMenuItems([root, a]);
    expect(menu.find((item) => item.id === 'explorer.multi.deleteTrash')?.disabled).toBe(true);
    expect(menu.find((item) => item.id === 'explorer.multi.deletePermanent')?.disabled).toBe(true);

    component.requestDeleteOfRows([root], false);
    expect(component.pendingDelete()).toBeNull();
  });

  it('skips entries inside a folder that is deleted as well', () => {
    expect(withoutNestedPaths(['/p/src', '/p/src/app/a.ts', '/p/srcset.ts', '/p/b.ts'])).toEqual([
      '/p/src',
      '/p/srcset.ts',
      '/p/b.ts',
    ]);
  });
});
