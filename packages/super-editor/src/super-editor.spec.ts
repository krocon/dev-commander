import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
  computeTabDisambiguators,
} from './index';

describe('Super-Editor Package (@dev-commander/super-editor)', () => {
  describe('InMemoryEditorBackend', () => {
    it('supports multi-buffer editing, multi-caret, undo/redo, search/replace, and line ops', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'demo.ts',
        path: 'src/demo.ts',
        text: 'const b = 2;\r\nconst a = 1;\r\nconst c = 3;',
      });

      expect(buf.language).toBe('typeScript');
      expect(buf.lineEnding).toBe('crlf');
      expect(buf.lineCount).toBe(3);

      // Multi-caret prefix insertion
      await backend.setCaret(buf.id, { line: 1, column: 1 });
      await backend.addCaret(buf.id, { line: 2, column: 1 });
      const editedFrame = await backend.insertText(buf.id, '// ');
      expect(editedFrame.dirty).toBe(true);
      expect(editedFrame.carets.length).toBe(2);
      expect(await backend.getBufferText(buf.id)).toBe(
        '// const b = 2;\n// const a = 1;\nconst c = 3;',
      );

      // Undo and redo
      await backend.undo(buf.id);
      expect(await backend.getBufferText(buf.id)).toBe('const b = 2;\nconst a = 1;\nconst c = 3;');
      await backend.redo(buf.id);
      expect(await backend.getBufferText(buf.id)).toBe(
        '// const b = 2;\n// const a = 1;\nconst c = 3;',
      );
      await backend.undo(buf.id);

      // Line ops: sort ascending, duplicate, toggle line comment
      await backend.runOperation(buf.id, 'sortLinesAsc');
      expect(await backend.getBufferText(buf.id)).toBe('const a = 1;\nconst b = 2;\nconst c = 3;');

      await backend.setCaret(buf.id, { line: 1, column: 1 });
      await backend.runOperation(buf.id, 'toggleLineComment');
      expect((await backend.getBufferText(buf.id)).startsWith('// const a = 1;')).toBe(true);

      // Search & replace
      const matches = await backend.search(buf.id, 'const', {
        caseSensitive: true,
        wholeWord: true,
        regex: false,
      });
      expect(matches.length).toBe(3);

      const replaced = await backend.replaceAll(buf.id, 'const', 'let', {
        caseSensitive: true,
        wholeWord: true,
        regex: false,
      });
      expect(replaced.replaced).toBe(3);
      expect(await backend.getBufferText(buf.id)).toContain('let b = 2;');

      // Line ending & indent toggles
      const lfFrame = await backend.setLineEnding(buf.id, 'lf');
      expect(lfFrame.lineEnding).toBe('lf');
      const tabFrame = await backend.setIndentStyle(buf.id, { useTabs: true, size: 4 });
      expect(tabFrame.indentStyle).toEqual({ useTabs: true, size: 4 });

      // Save clears dirty flag
      const saved = await backend.saveBuffer(buf.id);
      expect(saved.dirty).toBe(false);
    });

    it('detects package.json runnable scripts, CSS color swatches, and bounded viewport slices', async () => {
      const backend = new InMemoryEditorBackend();
      const pkg = await backend.createBuffer({
        title: 'package.json',
        path: 'package.json',
        text: '{\n  "scripts": {\n    "dev": "vite",\n    "color": "#2563eb"\n  }\n}',
      });

      const frame = await backend.getViewportFrame(pkg.id, 3, 2, 0, 80);
      expect(frame.lines.length).toBe(2);
      expect(frame.lines[0]?.lineNumber).toBe(3);
      expect(frame.lines[0]?.runnableScript).toBe('dev');
      expect(frame.colors.length).toBe(1);
      expect(frame.colors[0]?.hex).toBe('#2563eb');
    });
  });

  describe('SuperEditorComponent (<dc-super-editor>)', () => {
    it('renders tabs, syntax spans, find bar, split view, and clickable status strip', async () => {
      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'index.ts',
          path: 'src/index.ts',
          text: 'export const accent = "#2563eb";\nexport function run() { return 1; }',
        },
        {
          title: 'notes.md',
          path: 'docs/notes.md',
          text: '# Notes\nHello world',
        },
      ]);

      fixture.detectChanges();
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      expect(comp.buffers().length).toBe(2);
      expect(comp.activeBuffer()?.title).toBe('index.ts');
      expect(comp.primaryLines().length).toBe(2);
      expect(comp.primaryLines()[0]?.colors[0]?.hex).toBe('#2563eb');

      // Toggle split view
      await comp.toggleSplitView();
      fixture.detectChanges();
      expect(comp.splitEnabled()).toBe(true);
      expect(comp.secondaryLines().length).toBe(2);

      // Toggle line ending & indent via status strip methods
      await comp.cycleLineEnding();
      expect(comp.lineEndingLabel()).toBe('CRLF');
      await comp.toggleIndentStyle();
      expect(comp.indentLabel()).toBe('Tab Size: 2');

      // Find bar search
      await comp.openFind(true);
      comp.searchQuery.set('export');
      await comp.replaceAllMatches();
      expect(comp.buffers().length).toBe(2);
    });

    it('prefills the Find input with a single-line selection on Cmd+F and selects matching active index', async () => {
      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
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
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const bufId = comp.activeBufferId();
      expect(bufId).toBeTruthy();

      // Select "meta" on line 2 (columns 2..6, 1-based)
      const selectedFrame = await backend.setSelection(
        bufId!,
        { line: 2, column: 2 },
        { line: 2, column: 6 },
      );
      comp.primaryFrame.set(selectedFrame);

      // Press Cmd+F in the editor
      comp.onEditorKeydown(
        new KeyboardEvent('keydown', { key: 'f', metaKey: true, cancelable: true }),
      );
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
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

      // Pressing Cmd+F again while focus is inside the Find bar keeps the user's edited query
      findInput!.focus();
      comp.onSearchQueryValue('viewport');
      await comp.openFind(false);
      fixture.detectChanges();
      expect(comp.searchQuery()).toBe('viewport');

      // Moving caret without a selection does not overwrite query with the whole current line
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
    });

    it('disambiguates tabs that share the same filename with their shortest unique parent path', async () => {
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

      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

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
      await fixture.whenStable();
      await new Promise((r) => setTimeout(r, 20));
      fixture.detectChanges();

      const host = fixture.nativeElement as HTMLElement;
      const disambigTexts = Array.from(host.querySelectorAll('.se-tab-path')).map((el) =>
        el.textContent?.trim(),
      );
      expect(disambigTexts).toEqual(['mein-haus', 'color-commander']);

      // Closing one of the colliding tabs removes the disambiguator from the remaining tab.
      const secondId = comp.buffers()[1]?.id;
      expect(secondId).toBeTruthy();
      await comp.closeTab(secondId!, { force: true });
      fixture.detectChanges();
      expect(host.querySelectorAll('.se-tab-path').length).toBe(0);
    });
  });
});
