import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EditorClipboardService,
  InMemoryEditorBackend,
  SuperEditorComponent,
  camelFuzzyMatch,
  computeBracketColorMap,
  computeLineSelectionRects,
  expandPostfixClient,
  findMatchingBracketInLines,
  findWordBoundsAt,
  pixelOffsetToColumn,
  transformTextCase,
} from '@dev-commander/super-editor';

describe('Super-Editor Wave 2: Mouse Selection, VS Code Editing, IntelliSense & Tabs (021-024)', () => {
  let backend: InMemoryEditorBackend;

  beforeEach(() => {
    backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
  });

  it('maps pixel offsets accurately to 1-based columns with tabs and horizontal scroll', () => {
    const col1 = pixelOffsetToColumn(0, 'const alpha = 1;', 0, 8, 2);
    expect(col1).toBe(1);
    const col7 = pixelOffsetToColumn(6 * 8, 'const alpha = 1;', 0, 8, 2);
    expect(col7).toBe(7);
    const scrolled = pixelOffsetToColumn(2 * 8, 'alpha = 1;', 6, 8, 2);
    expect(scrolled).toBe(9);
    const tabCol = pixelOffsetToColumn(2 * 8, '\tfoo', 0, 8, 2);
    expect(tabCol).toBe(2);
  });

  it('computes selection rectangles, word boundaries, bracket colors, and postfix expansions', () => {
    const rects = computeLineSelectionRects(
      1,
      'const greeting = "hello";',
      0,
      [{ anchor: { line: 1, column: 7 }, head: { line: 1, column: 15 } }],
      2,
    );
    expect(rects.length).toBe(1);
    expect(rects[0]?.startCol).toBe(6);
    expect(rects[0]?.widthCols).toBe(8);

    const bounds = findWordBoundsAt('export const greeting = 42;', 16);
    expect(bounds).toEqual({ startCol: 14, endCol: 22 });

    const bmap = computeBracketColorMap([{ lineNumber: 1, text: 'fn foo(a: [i32]) { }' }]);
    expect(bmap.get(1)?.get(6)?.depth).toBe(0);
    expect(bmap.get(1)?.get(10)?.depth).toBe(1);

    const match = findMatchingBracketInLines(['function run() {', '  return 1;', '}'], {
      line: 1,
      column: 16,
    });
    expect(match?.open).toEqual({ line: 1, column: 16 });
    expect(match?.close).toEqual({ line: 3, column: 1 });

    expect(expandPostfixClient('  items.log', 'typeScript')?.replacement).toBe(
      'console.log(items);',
    );
    expect(expandPostfixClient('  val.dbg', 'rust')?.replacement).toBe('dbg!(val)');
    expect(transformTextCase('hello_world_name', 'camel')).toBe('helloWorldName');
    expect(transformTextCase('createApplication', 'kebab')).toBe('create-application');
    expect(camelFuzzyMatch('cra', 'createApplication')).toBeGreaterThan(0);
  });

  it('supports pointer selection, double-click word select, multi-caret, block selection, and clipboard history', async () => {
    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'demo.ts',
        path: 'packages/demo/demo.ts',
        language: 'typeScript',
        text: 'const alpha = 1;\nconst beta = alpha + 2;\nconst gamma = alpha + 3;',
      },
    ]);
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 10));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const id = comp.activeBufferId();
    expect(id).toBeTruthy();

    // Exact column selection via pointer drag simulation
    const frameSel = await backend.setSelection(
      id!,
      { line: 1, column: 7 },
      { line: 1, column: 12 },
    );
    comp.primaryFrame.set(frameSel);
    fixture.detectChanges();

    expect(comp.selectionLabel()).toBe('5 selected');
    expect(fixture.nativeElement.querySelectorAll('.se-sel-rect').length).toBeGreaterThanOrEqual(1);

    // Copy & Clipboard History ring
    await comp.copySelection();
    const clipboard = TestBed.inject(EditorClipboardService);
    expect(clipboard.latest()?.text).toBe('alpha');

    // VS Code Cmd+D: addNextOccurrence selects second 'alpha', then selectAllOccurrences selects all 3
    await comp.executeOperation('addNextOccurrence');
    expect(comp.primaryFrame()?.carets.length).toBe(2);
    await comp.executeOperation('selectAllOccurrences');
    expect(comp.primaryFrame()?.carets.length).toBe(3);

    // Block selection across all 3 lines
    const blockFrame = await backend.setBlockSelection(
      id!,
      { line: 1, column: 1 },
      { line: 3, column: 6 },
    );
    expect(blockFrame.carets.length).toBe(3);

    // Auto-surround selection with quotes
    await backend.setSelection(id!, { line: 1, column: 7 }, { line: 1, column: 12 });
    const surrounded = await backend.insertWithAutoClose(id!, '"');
    expect(surrounded.lines[0]?.text).toContain('"alpha"');
  });

  it('supports folding toggle, preview tabs, pinned tabs, reopen closed tab, and inline overlays', async () => {
    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'service.ts',
        path: 'packages/demo/service.ts',
        language: 'typeScript',
        text: 'export class DemoService {\n  compute(x: number) {\n    const result = x + 1;\n    return result;\n  }\n}\n',
      },
    ]);
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 10));
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.foldRanges().length).toBeGreaterThan(0);

    // Toggle fold hides inner lines
    const foldStart = comp.foldRanges()[0]!.startLine;
    const beforeCount = comp.primaryLines().length;
    comp.toggleFold(new Event('click'), foldStart);
    fixture.detectChanges();
    expect(comp.primaryLines().length).toBeLessThan(beforeCount);
    comp.unfoldAll();
    fixture.detectChanges();
    expect(comp.primaryLines().length).toBe(beforeCount);

    // Preview tab opens italic and gets replaced on next preview open, unless promoted/pinned
    const preview1 = await comp.openPreviewFile('packages/demo/a.ts', 'export const a = 1;');
    expect(comp.previewBufferId()).toBe(preview1.id);
    comp.pinTab(preview1.id);
    expect(comp.isTabPinned(preview1.id)).toBe(true);
    expect(comp.previewBufferId()).toBeNull();

    // Close and reopen tab
    const countBefore = comp.buffers().length;
    await comp.closeTab(preview1.id);
    expect(comp.buffers().length).toBe(countBefore - 1);
    await comp.reopenClosedTab();
    expect(comp.buffers().length).toBe(countBefore);

    // IntelliSense completion & Peek definition
    await comp.triggerCompletions();
    expect(comp.completionItems().length).toBeGreaterThan(0);
    await comp.goToPosition(1, 15);
    await comp.openPeekDefinition();
    expect(comp.peekLocations().length).toBeGreaterThan(0);
  });
});
