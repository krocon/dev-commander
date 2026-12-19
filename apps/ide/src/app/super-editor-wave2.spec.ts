import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EditorClipboardService,
  InMemoryEditorBackend,
  SuperEditorComponent,
  camelFuzzyMatch,
  computeBracketColorMap,
  computeLineSelectionRects,
  computeTabDisambiguators,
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

  it('preserves IME focus on mousedown/click, accepts rapid typing, umlauts, IME composition, paste, and line wrapping', async () => {
    const fixture = TestBed.createComponent(SuperEditorComponent);
    document.body.appendChild(fixture.nativeElement);
    try {
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'notes.ts',
          path: 'src/notes.ts',
          language: 'typeScript',
          text: 'const a = 1;\nconst b = 2;',
        },
      ]);
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 15));
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const viewport = fixture.nativeElement.querySelector('#se-primary-viewport') as HTMLElement;
      const codeLine = fixture.nativeElement.querySelector('.se-code-line') as HTMLElement;
      const ime = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      expect(viewport).toBeTruthy();
      expect(codeLine).toBeTruthy();
      expect(ime).toBeTruthy();
      // The capture textarea opts out of OS writing assistance (macOS inline predictions).
      expect(ime.getAttribute('writingsuggestions')).toBe('false');
      expect(ime.getAttribute('spellcheck')).toBe('false');

      // mousedown on a code line must preventDefault() so Safari/WKWebView & browsers do not blur imeInput
      const mouseDownEv = new MouseEvent('mousedown', {
        button: 0,
        bubbles: true,
        cancelable: true,
      });
      codeLine.dispatchEvent(mouseDownEv);
      expect(mouseDownEv.defaultPrevented).toBe(true);
      expect(document.activeElement).toBe(ime);
      expect(comp.editorFocused()).toBe(true);

      // Clicking a real button inside the viewport must NOT preventDefault()
      const btn = document.createElement('button');
      viewport.appendChild(btn);
      const btnMouseDown = new MouseEvent('mousedown', {
        button: 0,
        bubbles: true,
        cancelable: true,
      });
      btn.dispatchEvent(btnMouseDown);
      expect(btnMouseDown.defaultPrevented).toBe(false);
      btn.remove();

      // Rapid sequential typing (including German umlauts) is serialized without drops
      await comp.goToPosition(1, 1);
      for (const ch of ['/', '/', ' ', 'ä', 'ö', 'ü', 'ß', ' ']) {
        ime.value = ch;
        ime.dispatchEvent(new Event('input', { bubbles: true }));
      }
      await new Promise((resolve) => setTimeout(resolve, 25));
      expect(await comp.getActiveBufferText()).toBe('// äöüß const a = 1;\nconst b = 2;');

      // IME composition commits cleanly and ignores Safari out-of-order confirming Enter (keyCode 229 / <50ms)
      comp.onCompositionStart();
      expect(comp.isComposing()).toBe(true);
      const compEndEv = new CompositionEvent('compositionend', { data: 'é' });
      comp.onCompositionEnd(compEndEv);
      expect(comp.isComposing()).toBe(false);
      const safariConfirmEnter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
      Object.defineProperty(safariConfirmEnter, 'keyCode', { value: 229 });
      comp.onEditorKeydown(safariConfirmEnter);
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect((await comp.getActiveBufferText()).split('\n').length).toBe(2);
      expect(await comp.getActiveBufferText()).toContain('// äöüß éconst a = 1;');

      // Regular Enter & follow-up browser insertLineBreak input event must only insert ONE newline
      const realEnter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
      Object.defineProperty(realEnter, 'timeStamp', { value: compEndEv.timeStamp + 200 });
      comp.onEditorKeydown(realEnter);
      ime.value = '\n';
      ime.dispatchEvent(
        new InputEvent('input', { bubbles: true, inputType: 'insertLineBreak', data: null }),
      );
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect((await comp.getActiveBufferText()).split('\n').length).toBe(3);

      // Tab inserts indentation at caret and advances caret column; Shift+Tab unindents and shifts caret back
      await comp.goToPosition(3, 1);
      comp.onEditorKeydown(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }));
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect(comp.primaryFrame()?.caret.column).toBe(3);
      ime.value = 'X';
      ime.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect((await comp.getActiveBufferText()).split('\n')[2]).toBe('  Xconst b = 2;');

      comp.onEditorKeydown(
        new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, cancelable: true }),
      );
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect((await comp.getActiveBufferText()).split('\n')[2]).toBe('Xconst b = 2;');
      expect(comp.primaryFrame()?.caret.column).toBe(2);

      // Native paste event inserts clipboard text
      const pasteEv = new Event('paste', { bubbles: true, cancelable: true }) as ClipboardEvent;
      Object.defineProperty(pasteEv, 'clipboardData', {
        value: { getData: () => 'PASTED' },
      });
      comp.onImePaste(pasteEv);
      expect(pasteEv.defaultPrevented).toBe(true);
      await new Promise((resolve) => setTimeout(resolve, 15));
      expect(await comp.getActiveBufferText()).toContain('PASTED');

      // Shift+Escape is NOT swallowed by editor so global toggleBottomPanel works while editing
      const shiftEsc = new KeyboardEvent('keydown', {
        key: 'Escape',
        shiftKey: true,
        cancelable: true,
      });
      comp.onEditorKeydown(shiftEsc);
      expect(shiftEsc.defaultPrevented).toBe(false);

      // Blur resets isComposing so editor input can never get stuck
      comp.onCompositionStart();
      comp.onImeBlur();
      expect(comp.isComposing()).toBe(false);
      expect(comp.editorFocused()).toBe(false);
    } finally {
      fixture.destroy();
      fixture.nativeElement.remove();
    }
  });

  it('prefills the Find input with a single-line selection on Cmd+F and aligns activeMatchIndex', async () => {
    const fixture = TestBed.createComponent(SuperEditorComponent);
    document.body.appendChild(fixture.nativeElement);
    try {
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'index.html',
          path: 'src/index.html',
          text: [
            '<meta charset="utf-8" />',
            '<meta name="color-scheme" content="light dark" />',
            '<meta name="viewport" content="width=device-width" />',
          ].join('\n'),
        },
      ]);
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 10));
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const bufId = comp.activeBufferId();
      expect(bufId).toBeTruthy();

      // Select "meta" on line 2 (1-based columns 2..6)
      const selectedFrame = await backend.setSelection(
        bufId!,
        { line: 2, column: 2 },
        { line: 2, column: 6 },
      );
      comp.primaryFrame.set(selectedFrame);

      // Trigger Cmd+F inside the editor
      const cmdF = new KeyboardEvent('keydown', { key: 'f', metaKey: true, cancelable: true });
      comp.onEditorKeydown(cmdF);
      expect(cmdF.defaultPrevented).toBe(true);
      await new Promise((resolve) => setTimeout(resolve, 10));
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(comp.findOpen()).toBe(true);
      expect(comp.searchQuery()).toBe('meta');
      expect(comp.searchMatches().length).toBe(3);
      expect(comp.activeMatchIndex()).toBe(1);
      expect(comp.matchSummary()).toBe('2 / 3');

      const findInput = fixture.nativeElement.querySelector(
        '.se-find-input',
      ) as HTMLInputElement | null;
      expect(findInput).not.toBeNull();
      expect(findInput?.value).toBe('meta');
      expect(document.activeElement).toBe(findInput);

      // Re-invoking Find while focus is already in the Find bar preserves the user's edited query
      comp.onSearchQueryValue('viewport');
      await comp.openFind(false);
      fixture.detectChanges();
      expect(comp.searchQuery()).toBe('viewport');

      // Opening Find with a collapsed caret does not overwrite query with the whole current line
      await comp.closeFind();
      const collapsedFrame = await backend.setCaret(bufId!, { line: 1, column: 1 });
      comp.primaryFrame.set(collapsedFrame);
      await comp.openFind(false);
      fixture.detectChanges();
      expect(comp.searchQuery()).toBe('viewport');

      // Multi-line selection does not overwrite the single-line Find input
      await comp.closeFind();
      const multiLineFrame = await backend.setSelection(
        bufId!,
        { line: 1, column: 1 },
        { line: 2, column: 5 },
      );
      comp.primaryFrame.set(multiLineFrame);
      await comp.openFind(false);
      fixture.detectChanges();
      expect(comp.searchQuery()).toBe('viewport');

      // Shift+Cmd+F is NOT swallowed by inline Find so global Find in Files can handle it
      const shiftCmdF = new KeyboardEvent('keydown', {
        key: 'f',
        metaKey: true,
        shiftKey: true,
        cancelable: true,
      });
      comp.onEditorKeydown(shiftCmdF);
      expect(shiftCmdF.defaultPrevented).toBe(false);
    } finally {
      fixture.destroy();
      fixture.nativeElement.remove();
    }
  });

  it('highlights HTML tags, attributes, values, comments, and embedded script blocks', async () => {
    const backend = new InMemoryEditorBackend();
    const html = [
      '<!doctype html>',
      '<html lang="en">',
      '  <body class="app">',
      '    <!-- header comment -->',
      '    <div id="root">Hello</div>',
      '    <script>',
      '      const ok = true;',
      '    </script>',
      '  </body>',
      '</html>',
    ].join('\n');
    const summary = await backend.createBuffer({
      title: 'index.html',
      path: '/workspace/index.html',
      text: html,
      language: 'html',
    });
    const frame = await backend.getViewportFrame(summary.id, 1, 20, 0, 120);

    const tokenTexts = (lineIdx: number, kind: string): string[] => {
      const lineText = frame.lines[lineIdx]?.text ?? '';
      return (frame.spans[lineIdx] ?? [])
        .filter((s) => s.tokenKind === kind)
        .map((s) => lineText.slice(s.startCol, s.endCol));
    };

    // Line 1: <!doctype html>
    expect(tokenTexts(0, 'keyword')).toEqual(['<!doctype', 'html', '>']);
    // Line 2: <html lang="en">
    expect(tokenTexts(1, 'keyword')).toEqual(['<html', '>']);
    expect(tokenTexts(1, 'property')).toEqual(['lang']);
    expect(tokenTexts(1, 'string')).toEqual(['"en"']);
    // Line 3: <body class="app">
    expect(tokenTexts(2, 'keyword')).toEqual(['<body', '>']);
    expect(tokenTexts(2, 'property')).toEqual(['class']);
    expect(tokenTexts(2, 'string')).toEqual(['"app"']);
    // Line 4: <!-- header comment -->
    expect(tokenTexts(3, 'comment')).toEqual(['<!-- header comment -->']);
    // Line 5: <div id="root">Hello</div>
    expect(tokenTexts(4, 'keyword')).toEqual(['<div', '>', '</div', '>']);
    expect(tokenTexts(4, 'property')).toEqual(['id']);
    expect(tokenTexts(4, 'string')).toEqual(['"root"']);
    // Line 7: const ok = true; inside <script>
    expect(tokenTexts(6, 'keyword')).toEqual(['const', 'true']);
    // Line 8: </script>
    expect(tokenTexts(7, 'keyword')).toEqual(['</script', '>']);
    // Line 9: </body>
    expect(tokenTexts(8, 'keyword')).toEqual(['</body', '>']);
  });

  it('renders Markdown preview with Editor Only, Split, and Preview Only modes', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'README.md',
        path: 'dev-commander/README.md',
        language: 'markdown',
        text: '# Dev Commander\n\nBuilt with **Tauri 2** and `Angular 22`.\n\n- Item A\n- Item B\n',
      },
    ]);
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const host = fixture.nativeElement as HTMLElement;

    expect(comp.isMarkdownActiveBuffer()).toBe(true);
    expect(comp.markdownViewMode()).toBe('split');

    // Split mode: both editor viewport and rendered Markdown preview are visible
    expect(host.querySelector('.se-viewport')).toBeTruthy();
    const splitPreview = host.querySelector('.se-md-preview-pane') as HTMLElement | null;
    expect(splitPreview).toBeTruthy();
    expect(splitPreview?.querySelector('h1')?.textContent).toContain('Dev Commander');
    expect(splitPreview?.querySelector('strong')?.textContent).toBe('Tauri 2');
    expect(splitPreview?.querySelector('code')?.textContent).toBe('Angular 22');

    // Switch to Editor Only ("ohne")
    const editorOnlyBtn = host.querySelector(
      'button[aria-label="Editor Only"]',
    ) as HTMLButtonElement | null;
    expect(editorOnlyBtn).toBeTruthy();
    editorOnlyBtn?.click();
    fixture.detectChanges();
    expect(comp.markdownViewMode()).toBe('source');
    expect(host.querySelector('.se-viewport')).toBeTruthy();
    expect(host.querySelector('.se-md-preview-pane')).toBeFalsy();

    // Switch to Preview Only ("ganz")
    const previewOnlyBtn = host.querySelector(
      'button[aria-label="Preview Only"]',
    ) as HTMLButtonElement | null;
    expect(previewOnlyBtn).toBeTruthy();
    previewOnlyBtn?.click();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(comp.markdownViewMode()).toBe('preview');
    expect(host.querySelector('.se-viewport')).toBeFalsy();
    expect(host.querySelector('.se-md-preview-pane')).toBeTruthy();
  });

  it('disambiguates tabs sharing the same filename with their shortest unique parent path', async () => {
    const map = computeTabDisambiguators([
      { id: '1', title: 'package.json', path: '/Users/dev/mein-haus/package.json' },
      { id: '2', title: 'package.json', path: '/Users/dev/color-commander/package.json' },
      { id: '3', title: 'README.md', path: '/Users/dev/mein-haus/README.md' },
      { id: '4', title: 'index.ts', path: '/repo/apps/ide/src/index.ts' },
      { id: '5', title: 'index.ts', path: '/repo/packages/ui-kit/src/index.ts' },
    ]);
    expect(map.get('1')).toBe('mein-haus');
    expect(map.get('2')).toBe('color-commander');
    expect(map.has('3')).toBe(false);
    expect(map.get('4')).toBe('ide/src');
    expect(map.get('5')).toBe('ui-kit/src');

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'package.json',
        path: '/Users/dev/mein-haus/package.json',
        text: '{"name":"mein-haus"}',
      },
      {
        title: 'package.json',
        path: '/Users/dev/color-commander/package.json',
        text: '{"name":"color-commander"}',
      },
      {
        title: 'README.md',
        path: '/Users/dev/mein-haus/README.md',
        text: '# Mein Haus',
      },
    ]);
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const disambigTexts = Array.from(host.querySelectorAll('.se-tab-path')).map((el) =>
      el.textContent?.trim(),
    );
    expect(disambigTexts).toEqual(['mein-haus', 'color-commander']);

    const secondId = comp.buffers()[1]?.id;
    expect(secondId).toBeTruthy();
    await comp.closeTab(secondId!, { force: true });
    fixture.detectChanges();
    expect(host.querySelectorAll('.se-tab-path').length).toBe(0);
  });
});
