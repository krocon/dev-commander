import { TestBed } from '@angular/core/testing';
import { SearchReplaceService } from '@dev-commander/ide-workbench';
import { MAX_SEARCH_PREFILL_LENGTH } from '@dev-commander/super-editor';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { appConfig } from './app.config';
import { IdeWorkbenchController } from './workbench/ide-workbench.controller';

async function flushUi(fixture: {
  detectChanges: () => void;
  whenStable: () => Promise<unknown>;
}): Promise<void> {
  fixture.detectChanges();
  await fixture.whenStable();
  await new Promise((r) => setTimeout(r, 30));
  fixture.detectChanges();
  await fixture.whenStable();
  fixture.detectChanges();
}

describe('IntelliJ/WebStorm Search Selection Prefill', () => {
  beforeEach(() => {
    localStorage.clear();
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
  });

  async function bootWorkbenchWithDocument(text: string) {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    await flushUi(fixture);

    const wb = fixture.debugElement.injector.get(IdeWorkbenchController);
    const catalog = TestBed.inject(ActionCatalogService);
    const searchService = TestBed.inject(SearchReplaceService);
    const editor = wb.editorRef()!;
    expect(editor).toBeTruthy();

    await editor.openFileAt('/workspace/dev-commander/src/sample.ts', 1, 1, text);
    await flushUi(fixture);

    const bufferId = editor.activeBufferId()!;
    expect(bufferId).toBeTruthy();
    return { fixture, wb, catalog, searchService, editor, bufferId };
  }

  it('prefills Find in Files and Replace in Files from active selection, focuses and selects the input, and runs search', async () => {
    const longToken = 'x'.repeat(MAX_SEARCH_PREFILL_LENGTH + 25);
    const { fixture, wb, catalog, searchService, editor, bufferId } =
      await bootWorkbenchWithDocument(
        [
          'export const ref = document.querySelector("#app");',
          'export const secondLine = "keep me untouched";',
          `export const huge = "${longToken}";`,
        ].join('\n'),
      );

    const searchSpy = vi.spyOn(searchService, 'search');

    // 1. Select "document" on line 1 (1-based columns 20..28) and trigger edit.findInFiles
    const selFrame = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 20 },
      { line: 1, column: 28 },
    );
    editor.primaryFrame.set(selFrame);
    wb.onActiveEditorFrameChange(selFrame);
    await flushUi(fixture);

    catalog.execute('edit.findInFiles');
    await flushUi(fixture);

    expect(wb.findInFilesReplaceMode()).toBe(false);
    expect(wb.layoutService.bottomDock().open).toBe(true);
    expect(wb.layoutService.bottomDock().activeToolId).toBe('find');
    expect(searchService.query()).toBe('document');
    expect(searchSpy).toHaveBeenCalled();

    const findInput = (fixture.nativeElement as HTMLElement).querySelector(
      'dc-find-in-files input[aria-label="Search query"]',
    ) as HTMLInputElement | null;
    expect(findInput).toBeTruthy();
    expect(findInput?.value).toBe('document');
    expect(document.activeElement).toBe(findInput);
    expect(findInput?.selectionStart).toBe(0);
    expect(findInput?.selectionEnd).toBe('document'.length);

    // 2. While focus is inside <dc-find-in-files>, manually editing query and triggering edit.replaceInFiles
    // switches to Replace mode WITHOUT clobbering the user's typed query.
    searchService.setQueryFromUserInput('customManualTerm');
    findInput!.focus();
    catalog.execute('edit.replaceInFiles');
    await flushUi(fixture);

    expect(wb.findInFilesReplaceMode()).toBe(true);
    expect(searchService.query()).toBe('customManualTerm');

    // 3. Move focus back to editor, select "querySelector" (cols 29..42), trigger edit.replaceInFiles -> prefills + replace mode
    (document.activeElement as HTMLElement | null)?.blur();
    const selFrame2 = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 29 },
      { line: 1, column: 42 },
    );
    editor.primaryFrame.set(selFrame2);
    wb.onActiveEditorFrameChange(selFrame2);

    catalog.execute('edit.replaceInFiles');
    await flushUi(fixture);

    expect(wb.findInFilesReplaceMode()).toBe(true);
    expect(searchService.query()).toBe('querySelector');

    // 4. Collapsed caret (no selection) + edit.findInFiles must NOT overwrite query with whole line
    (document.activeElement as HTMLElement | null)?.blur();
    const caretOnlyFrame = await editor.backend.setCaret(bufferId, { line: 2, column: 5 });
    editor.primaryFrame.set(caretOnlyFrame);
    wb.onActiveEditorFrameChange(caretOnlyFrame);

    catalog.execute('edit.findInFiles');
    await flushUi(fixture);
    expect(searchService.query()).toBe('querySelector');

    // 5. Multi-line selection must NOT overwrite query
    (document.activeElement as HTMLElement | null)?.blur();
    const multiLineFrame = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 1 },
      { line: 2, column: 12 },
    );
    editor.primaryFrame.set(multiLineFrame);
    wb.onActiveEditorFrameChange(multiLineFrame);

    catalog.execute('edit.findInFiles');
    await flushUi(fixture);
    expect(searchService.query()).toBe('querySelector');

    // 6. Oversized single-line selection (> MAX_SEARCH_PREFILL_LENGTH) must NOT overwrite query
    (document.activeElement as HTMLElement | null)?.blur();
    const hugeFrame = await editor.backend.setSelection(
      bufferId,
      { line: 3, column: 22 },
      { line: 3, column: 22 + longToken.length },
    );
    editor.primaryFrame.set(hugeFrame);
    wb.onActiveEditorFrameChange(hugeFrame);

    catalog.execute('edit.findInFiles');
    await flushUi(fixture);
    expect(searchService.query()).toBe('querySelector');

    // 7. Whitespace-only selection must NOT overwrite query
    (document.activeElement as HTMLElement | null)?.blur();
    const wsFrame = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 7 },
      { line: 1, column: 8 },
    );
    editor.primaryFrame.set(wsFrame);
    wb.onActiveEditorFrameChange(wsFrame);

    catalog.execute('edit.findInFiles');
    await flushUi(fixture);
    expect(searchService.query()).toBe('querySelector');
  });

  it('prefills when switching to the Find bottom tab or using Explorer Find in Files without clobbering active manual queries', async () => {
    const { fixture, wb, searchService, editor, bufferId } = await bootWorkbenchWithDocument(
      'export const alphaWidget = betaWidget + gammaWidget;\n',
    );

    // Select "alphaWidget" (cols 14..25) and click the Find tab in Bottom Dock while query is empty
    const selAlpha = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 14 },
      { line: 1, column: 25 },
    );
    editor.primaryFrame.set(selAlpha);
    wb.onActiveEditorFrameChange(selAlpha);

    wb.activateBottomTool('find');
    await flushUi(fixture);
    expect(searchService.query()).toBe('alphaWidget');

    // User manually types a query in Find, switches to Terminal, and switches back to Find without changing selection
    searchService.setQueryFromUserInput('myTypedSearch');
    wb.activateBottomTool('terminal');
    await flushUi(fixture);
    wb.activateBottomTool('find');
    await flushUi(fixture);
    expect(searchService.query()).toBe('myTypedSearch');

    // User now focuses the editor, creates a NEW selection ("betaWidget", cols 28..38), and clicks the Find tab
    editor.focusImeInput();
    const selBeta = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 28 },
      { line: 1, column: 38 },
    );
    editor.primaryFrame.set(selBeta);
    wb.onActiveEditorFrameChange(selBeta);

    wb.activateBottomTool('find');
    await flushUi(fixture);
    expect(searchService.query()).toBe('betaWidget');

    // Explorer "Find in Files" context action sets directory scope AND prefills selection ("gammaWidget", cols 41..52)
    (document.activeElement as HTMLElement | null)?.blur();
    const selGamma = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 41 },
      { line: 1, column: 52 },
    );
    editor.primaryFrame.set(selGamma);
    wb.onActiveEditorFrameChange(selGamma);

    wb.onExplorerAction({
      kind: 'findInFiles',
      projectId: 'p1',
      node: {
        path: '/workspace/dev-commander/src',
        relativePath: 'src',
        name: 'src',
        isDir: true,
        isSymlink: false,
        size: 0,
        fileKind: 'directory',
        extension: null,
        isHidden: false,
        hasChildren: true,
        isExcluded: false,
        isIgnored: false,
        directoryMark: null,
      },
    });
    await flushUi(fixture);

    expect(searchService.scopeKind()).toBe('directory');
    expect(searchService.scopeDirectory()).toBe('/workspace/dev-commander/src');
    expect(searchService.query()).toBe('gammaWidget');
  });

  it('prefills In-File Find reliably including split secondary pane, ignores oversized selections, and preserves query for edit.searchInSelection', async () => {
    const { fixture, wb, catalog, editor, bufferId } = await bootWorkbenchWithDocument(
      [
        'const first = document.body;',
        'const second = document.head;',
        `const huge = "${'z'.repeat(MAX_SEARCH_PREFILL_LENGTH + 10)}";`,
      ].join('\n'),
    );

    // 1. Primary selection "document" (cols 15..23) + edit.find
    const selPrimary = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 15 },
      { line: 1, column: 23 },
    );
    editor.primaryFrame.set(selPrimary);

    catalog.execute('edit.find');
    await flushUi(fixture);

    expect(editor.findOpen()).toBe(true);
    expect(editor.searchQuery()).toBe('document');
    expect(editor.searchMatches().length).toBe(2);

    const inFileInput = (fixture.nativeElement as HTMLElement).querySelector(
      '.se-find-input',
    ) as HTMLInputElement | null;
    expect(inFileInput?.value).toBe('document');
    expect(document.activeElement).toBe(inFileInput);
    expect(inFileInput?.selectionStart).toBe(0);
    expect(inFileInput?.selectionEnd).toBe('document'.length);

    // 2. Oversized selection does NOT overwrite In-File Find query
    await editor.closeFind();
    const hugeSel = await editor.backend.setSelection(
      bufferId,
      { line: 3, column: 15 },
      { line: 3, column: 15 + MAX_SEARCH_PREFILL_LENGTH + 10 },
    );
    editor.primaryFrame.set(hugeSel);
    await editor.openFind(false);
    await flushUi(fixture);
    expect(editor.searchQuery()).toBe('document');

    // 3. edit.searchInSelection enables inSelection without overwriting query with selected text
    await editor.closeFind();
    const lineSel = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 1 },
      { line: 1, column: 28 },
    );
    editor.primaryFrame.set(lineSel);
    catalog.execute('edit.searchInSelection');
    await flushUi(fixture);
    expect(editor.searchOptions().inSelection).toBe(true);
    expect(editor.searchQuery()).toBe('document');

    // 3b. Multi-cursor selection extracts first non-empty single-line segment cleanly
    await editor.closeFind();
    editor.searchOptions.update((prev) => ({ ...prev, inSelection: false }));
    await editor.backend.setSelection(bufferId, { line: 1, column: 7 }, { line: 1, column: 12 });
    const multiCaretFrame = await editor.backend.addCaret(bufferId, { line: 2, column: 1 });
    editor.primaryFrame.set(multiCaretFrame);
    await editor.openFind(false);
    await flushUi(fixture);
    expect(editor.searchQuery()).toBe('first');

    // 4. Split view secondary pane selection is respected when activePane === 'secondary'
    await editor.closeFind();
    await editor.openSplit('horizontal');
    await flushUi(fixture);
    editor.secondaryBufferId.set(bufferId);
    const secViewId = editor.pointerSvc.viewIdForPane('secondary');
    const secFrame = await editor.backend.setSelection(
      bufferId,
      { line: 2, column: 7 },
      { line: 2, column: 13 },
      secViewId,
    );
    editor.secondaryFrame.set(secFrame);
    editor.activePane.set('secondary');

    expect(await editor.readSearchSelection()).toBe('second');
    void wb;
  });
});
