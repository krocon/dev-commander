import { TestBed } from '@angular/core/testing';
import { EDITOR_BACKEND_API, InMemoryEditorBackend, SuperEditorComponent } from './index';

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
      expect(comp.indentLabel()).toBe('Tabs: 2');

      // Find bar search
      comp.openFind(true);
      comp.searchQuery.set('export');
      await comp.replaceAllMatches();
      expect(comp.buffers().length).toBe(2);
    });
  });
});
