import { TestBed } from '@angular/core/testing';
import { gatherCompareWithClipboard } from '@dev-commander/super-editor/compare-clipboard';
import {
  type BufferSummary,
  CompareLimitError,
  CompareWithClipboardOutcome,
  EDITOR_SYSTEM_CLIPBOARD,
  EditorCompareSource,
  MAX_COMPARE_LINES,
  MAX_COMPARE_TEXT_BYTES,
  SystemClipboardRead,
  countCompareLines,
  detectCompareEol,
  parseCompareApplyError,
  parseCompareLimitError,
  EDITOR_BACKEND_API,
  EditorClipboardService,
  InMemoryEditorBackend,
  SuperEditorComponent,
  buildEditorContextMenu,
  readNavigatorClipboardText,
} from '@dev-commander/super-editor';

/** Prompt 036: Compare with Clipboard - editor side, honest clipboard read, entry points. */

const SOURCE: EditorCompareSource = {
  text: 'b\nc',
  wholeDocument: false,
  start: { line: 2, column: 1 },
  end: { line: 3, column: 2 },
  startLine: 2,
  lineCount: 2,
  byteLen: 3,
  eol: 'lf',
  mixedEolOnLoad: false,
  lineNumbersExact: true,
  singleRange: true,
  readOnly: false,
  readOnlyReason: null,
  revision: 4,
};

const BUFFER = {
  id: 'buf-1',
  title: 'b.ts',
  path: '/repo/src/b.ts',
  language: 'typeScript',
  dirty: false,
  lineCount: 3,
  lineEnding: 'lf',
  encoding: 'utf8',
  indentStyle: { useTabs: false, size: 2 },
} as BufferSummary;

const TEXT: SystemClipboardRead = {
  kind: 'text',
  text: 'b\nx',
  byteLen: 3,
  lineCount: 2,
  eol: 'lf',
};

function stubNavigatorClipboard(readText: () => Promise<string>): () => void {
  const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { readText, writeText: () => Promise.resolve() },
  });
  return () => {
    if (original) {
      Object.defineProperty(navigator, 'clipboard', original);
    } else {
      Reflect.deleteProperty(navigator, 'clipboard');
    }
  };
}

describe('Compare with Clipboard (Prompt 036)', () => {
  describe('gatherCompareWithClipboard', () => {
    it('combines the editor snapshot and the clipboard text into a ready outcome', async () => {
      const calls: string[] = [];
      const outcome = await gatherCompareWithClipboard({
        target: { buffer: BUFFER, viewId: 'primary' },
        backend: {
          getCompareSource: async (id, view) => {
            calls.push(`source:${id}:${view}`);
            return SOURCE;
          },
        },
        readClipboard: async () => {
          calls.push('clipboard');
          return TEXT;
        },
      });
      expect(calls).toEqual(['source:buf-1:primary', 'clipboard']);
      expect(outcome).toEqual({
        kind: 'ready',
        bufferId: 'buf-1',
        viewId: 'primary',
        fileName: 'b.ts',
        filePath: '/repo/src/b.ts',
        language: 'typeScript',
        source: SOURCE,
        clipboard: TEXT,
      });
    });

    it('reports a missing text buffer without reading anything', async () => {
      let read = false;
      const outcome = await gatherCompareWithClipboard({
        target: null,
        backend: { getCompareSource: () => Promise.reject(new Error('unexpected')) },
        readClipboard: async () => {
          read = true;
          return TEXT;
        },
      });
      expect(outcome).toEqual({ kind: 'noTextBuffer' });
      expect(read).toBe(false);
    });

    it('maps every problem to a named outcome (no throw, no silent fallback)', async () => {
      const run = (
        source: () => Promise<EditorCompareSource>,
        clipboard: () => Promise<SystemClipboardRead>,
      ): Promise<CompareWithClipboardOutcome> =>
        gatherCompareWithClipboard({
          target: { buffer: BUFFER, viewId: 'secondary' },
          backend: { getCompareSource: source },
          readClipboard: clipboard,
        });
      const ok = () => Promise.resolve(SOURCE);

      expect(await run(ok, async () => ({ kind: 'empty' }))).toEqual({ kind: 'clipboardEmpty' });
      expect(
        await run(ok, async () => ({ kind: 'unavailable', reason: 'occupied', denied: false })),
      ).toEqual({ kind: 'clipboardUnavailable', reason: 'occupied', denied: false });
      // macOS pasteboard privacy refusal is carried through to the host.
      expect(
        await run(ok, async () => ({ kind: 'unavailable', reason: 'refused', denied: true })),
      ).toEqual({ kind: 'clipboardUnavailable', reason: 'refused', denied: true });
      expect(await run(ok, () => Promise.reject(new Error('denied')))).toEqual({
        kind: 'clipboardUnavailable',
        reason: 'denied',
        denied: false,
      });
      // Rust DcError as delivered by invoke (object with messageKey/params).
      const rustTooLarge = {
        code: 'invalidInput',
        message: 'too large',
        messageKey: 'errors.compare.tooLarge',
        params: { size: '2000000', limit: String(MAX_COMPARE_TEXT_BYTES), side: 'editor' },
      };
      expect(
        await run(
          () => Promise.reject(rustTooLarge),
          async () => TEXT,
        ),
      ).toEqual({
        kind: 'tooLarge',
        side: 'editor',
        unit: 'bytes',
        size: 2_000_000,
        limit: MAX_COMPARE_TEXT_BYTES,
      });
      const clipboardTooMany = JSON.stringify({
        messageKey: 'errors.compare.tooManyLines',
        params: { lines: '30000', limit: String(MAX_COMPARE_LINES), side: 'clipboard' },
      });
      expect(await run(ok, () => Promise.reject(clipboardTooMany))).toEqual({
        kind: 'tooLarge',
        side: 'clipboard',
        unit: 'lines',
        size: 30_000,
        limit: MAX_COMPARE_LINES,
      });
      expect(
        await run(
          () => Promise.reject(new Error('Unknown buffer x')),
          async () => TEXT,
        ),
      ).toEqual({ kind: 'failed', message: 'Unknown buffer x' });
    });

    it('does not read the clipboard when the editor side already failed', async () => {
      let read = false;
      await gatherCompareWithClipboard({
        target: { buffer: BUFFER, viewId: 'primary' },
        backend: { getCompareSource: () => Promise.reject(new Error('boom')) },
        readClipboard: async () => {
          read = true;
          return TEXT;
        },
      });
      expect(read).toBe(false);
    });
  });

  describe('EditorClipboardService.readSystemText', () => {
    afterEach(() => TestBed.resetTestingModule());

    it('never falls back to the internal ring and records nothing', async () => {
      const restore = stubNavigatorClipboard(() => Promise.resolve(''));
      try {
        const svc = TestBed.inject(EditorClipboardService);
        svc.clear();
        svc.record('internal ring text');
        const before = svc.history().length;
        expect(await svc.readSystemText()).toEqual({ kind: 'empty' });
        expect(svc.history().length).toBe(before);
        // The legacy paste path keeps its ring fallback (unchanged behaviour).
        expect((await svc.readText()).text).toBe('internal ring text');
      } finally {
        restore();
      }
    });

    it('reports a rejected read as unavailable and text with metrics', async () => {
      let restore = stubNavigatorClipboard(() => Promise.reject(new Error('read failed')));
      try {
        const svc = TestBed.inject(EditorClipboardService);
        expect(await svc.readSystemText()).toEqual({
          kind: 'unavailable',
          reason: 'read failed',
          denied: false,
        });
      } finally {
        restore();
      }
      restore = stubNavigatorClipboard(() =>
        Promise.reject(new DOMException('Read permission denied.', 'NotAllowedError')),
      );
      try {
        expect(await readNavigatorClipboardText()).toEqual({
          kind: 'unavailable',
          reason: 'Read permission denied.',
          denied: true,
        });
      } finally {
        restore();
      }
      restore = stubNavigatorClipboard(() => Promise.resolve('ä\r\nb'));
      try {
        expect(await readNavigatorClipboardText()).toEqual({
          kind: 'text',
          text: 'ä\r\nb',
          byteLen: 5,
          lineCount: 2,
          eol: 'crlf',
        });
      } finally {
        restore();
      }
    });

    it('rejects clipboard text above the limit with the shared limit error', async () => {
      const restore = stubNavigatorClipboard(() =>
        Promise.resolve('l\n'.repeat(MAX_COMPARE_LINES + 1)),
      );
      try {
        const err = await readNavigatorClipboardText().catch((e: unknown) => e);
        expect(err).toBeInstanceOf(CompareLimitError);
        expect(parseCompareLimitError(err)).toEqual({
          side: 'clipboard',
          unit: 'lines',
          size: MAX_COMPARE_LINES + 1,
          limit: MAX_COMPARE_LINES,
        });
      } finally {
        restore();
      }
    });

    it('prefers the host-provided native reader', async () => {
      TestBed.configureTestingModule({
        providers: [
          {
            provide: EDITOR_SYSTEM_CLIPBOARD,
            useValue: { readSystemText: async () => TEXT },
          },
        ],
      });
      const restore = stubNavigatorClipboard(() => Promise.reject(new Error('must not be used')));
      try {
        expect(await TestBed.inject(EditorClipboardService).readSystemText()).toEqual(TEXT);
      } finally {
        restore();
      }
    });
  });

  describe('line endings and line counts (same rules as Rust)', () => {
    it('detects every kind and counts lines', () => {
      expect(detectCompareEol('')).toBe('none');
      expect(detectCompareEol('a\nb')).toBe('lf');
      expect(detectCompareEol('a\r\nb')).toBe('crlf');
      expect(detectCompareEol('a\rb')).toBe('cr');
      expect(detectCompareEol('a\r\nb\n')).toBe('mixed');
      expect(countCompareLines('')).toBe(0);
      expect(countCompareLines('a\n')).toBe(1);
      expect(countCompareLines('a\r\nb\rc')).toBe(3);
    });
  });

  describe('InMemoryEditorBackend.getCompareSource', () => {
    it('takes the exact primary selection, else the whole document, with the file line ending', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'b.ts',
        path: '/repo/b.ts',
        text: 'one\r\ntwo ä\r\nthree\r\n',
      });
      const whole = await backend.getCompareSource(buf.id);
      expect(whole).toMatchObject({
        text: 'one\r\ntwo ä\r\nthree\r\n',
        wholeDocument: true,
        startLine: 1,
        lineCount: 3,
        eol: 'crlf',
      });
      expect(whole.byteLen).toBe(new TextEncoder().encode(whole.text).length);

      // Backward selection inside lines 2-3 (head before anchor).
      await backend.setSelection(buf.id, { line: 3, column: 3 }, { line: 2, column: 2 });
      const sel = await backend.getCompareSource(buf.id);
      expect(sel).toMatchObject({
        text: 'wo ä\r\nth',
        wholeDocument: false,
        start: { line: 2, column: 2 },
        end: { line: 3, column: 3 },
        startLine: 2,
        lineCount: 2,
        eol: 'crlf',
      });
    });

    it('uses the same copy semantics as Rust for several carets', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'm.ts',
        text: 'ab\ncd\nXX\nab\ncd\nline six\n',
      });
      // Selection in line 6 plus a caret without selection in line 2 (as Cmd+C copies it).
      await backend.setSelection(buf.id, { line: 6, column: 1 }, { line: 6, column: 5 });
      await backend.addCaret(buf.id, { line: 2, column: 1 });
      const copied = await backend.getSelectedText(buf.id);
      const src = await backend.getCompareSource(buf.id);
      expect(src.text).toBe(copied.text);
      expect(src.text).toBe('\nline');
      expect(src.wholeDocument).toBe(false);
      expect(src.startLine).toBe(2);
      expect(src.lineNumbersExact).toBe(false);
    });

    it('marks a selection ending with a line break as not exactly numbered', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({ title: 'n.ts', text: 'ab\ncd\nXX\nab\ncd\n' });
      await backend.setSelection(buf.id, { line: 1, column: 1 }, { line: 3, column: 1 });
      expect((await backend.getCompareSource(buf.id)).lineNumbersExact).toBe(true);
      await backend.addCaret(buf.id, { line: 4, column: 1 });
      const src = await backend.getCompareSource(buf.id);
      expect(src.text).toBe('ab\ncd\n\n');
      expect(src.lineNumbersExact).toBe(false);
    });

    it('rejects a document above the line limit', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'big.txt',
        text: 'x\n'.repeat(MAX_COMPARE_LINES + 1),
      });
      const err = await backend.getCompareSource(buf.id).catch((e: unknown) => e);
      expect(parseCompareLimitError(err)).toMatchObject({ side: 'editor', unit: 'lines' });
    });

    it('reports singleRange=false for multiple carets and propagates readOnly state', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({ title: 'r.ts', text: 'one\ntwo\nthree\n' });
      expect((await backend.getCompareSource(buf.id)).singleRange).toBe(true);
      expect((await backend.getCompareSource(buf.id)).readOnly).toBe(false);

      await backend.setSelection(buf.id, { line: 1, column: 1 }, { line: 1, column: 4 });
      await backend.addCaret(buf.id, { line: 3, column: 1 });
      expect((await backend.getCompareSource(buf.id)).singleRange).toBe(false);

      await backend.setReadOnly(buf.id, true);
      const ro = await backend.getCompareSource(buf.id);
      expect(ro.readOnly).toBe(true);
      expect(ro.readOnlyReason).toBe('manualToggle');
    });
  });

  describe('InMemoryEditorBackend.applyCompareResult (Prompt 037)', () => {
    it('applies with matching revision, preserves EOL, supports 1-step undo and rejects conflicts/read-only', async () => {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'apply.ts',
        text: 'one\r\ntwo\r\nthree\r\nfour\r\n',
      });
      await backend.setSelection(buf.id, { line: 2, column: 1 }, { line: 4, column: 1 });
      const src = await backend.getCompareSource(buf.id);

      // Matching revision with LF input into CRLF buffer: normalized to CRLF.
      const res1 = await backend.applyCompareResult(
        buf.id,
        src.start,
        src.end,
        'two\nTHREE\nEXTRA\n',
        src.revision,
      );
      expect(res1.changed).toBe(true);
      expect(res1.revision).toBe(src.revision + 1);
      expect(res1.eol).toBe('crlf');
      expect(res1.end).toEqual({ line: 5, column: 1 });
      expect(res1.frame.dirty).toBe(true);
      expect(res1.frame.lineEnding).toBe('crlf');
      expect(await backend.getBufferText(buf.id)).toBe('one\ntwo\nTHREE\nEXTRA\nfour\n');
      expect((await backend.getCompareSource(buf.id)).text).toBe('two\r\nTHREE\r\nEXTRA\r\n');

      // Stale expectedRevision fails cleanly without mutating the document.
      const conflictErr = await backend
        .applyCompareResult(buf.id, src.start, res1.end, 'stale\n', src.revision)
        .catch((e: unknown) => e);
      expect(parseCompareApplyError(conflictErr)).toMatchObject({ kind: 'documentChanged' });
      expect(await backend.getBufferText(buf.id)).toBe('one\ntwo\nTHREE\nEXTRA\nfour\n');

      // No-op (identical after EOL normalization) leaves revision unchanged.
      const noop = await backend.applyCompareResult(
        buf.id,
        src.start,
        res1.end,
        'two\nTHREE\nEXTRA\n',
        res1.revision,
      );
      expect(noop.changed).toBe(false);
      expect(noop.revision).toBe(res1.revision);

      // Single undo restores the original buffer text.
      await backend.undo(buf.id);
      expect(await backend.getBufferText(buf.id)).toBe('one\ntwo\nthree\nfour\n');

      // Read-only buffer rejects apply without modifying text and includes canonical reasonCode (W2).
      const currentRev = (await backend.getCompareSource(buf.id)).revision;
      await backend.setReadOnly(buf.id, true);
      const roErr = await backend
        .applyCompareResult(buf.id, src.start, src.end, 'blocked\n', currentRev)
        .catch((e: unknown) => e);
      expect(parseCompareApplyError(roErr)).toMatchObject({
        kind: 'readOnly',
        reason: 'manualToggle',
        reasonCode: 'manualToggle',
      });
      expect(await backend.getBufferText(buf.id)).toBe('one\ntwo\nthree\nfour\n');

      // Reload bumps revision monotonically so open comparisons detect staleness.
      await backend.setReadOnly(buf.id, false);
      const beforeReload = (await backend.getCompareSource(buf.id)).revision;
      await backend.reloadBuffer(buf.id, 'disk\r\nupdate\r\n');
      const afterReload = (await backend.getCompareSource(buf.id)).revision;
      expect(afterReload).toBeGreaterThan(beforeReload);
    });
  });

  describe('context menu entry', () => {
    it('is omitted without a callback (host without a consumer)', () => {
      const base = {
        openPeekDefinition: () => undefined,
        openInlineRename: () => undefined,
        toggleCodeActions: () => undefined,
        cutSelection: () => undefined,
        copySelection: () => undefined,
        pasteFromClipboard: () => undefined,
        openClipboardHistory: () => undefined,
        foldAll: () => undefined,
        unfoldAll: () => undefined,
      };
      expect(buildEditorContextMenu(base).some((item) => item.id === 'ed.compareClip')).toBe(false);
      const withEntry = buildEditorContextMenu({
        ...base,
        compareWithClipboard: () => undefined,
        compareWithClipboardLabel: 'Mit Zwischenablage vergleichen',
      });
      const entry = withEntry.find((item) => item.id === 'ed.compareClip');
      expect(entry?.label).toBe('Mit Zwischenablage vergleichen');
      expect(entry?.icon).toBe('git-diff');
    });
  });

  describe('SuperEditorComponent', () => {
    afterEach(() => TestBed.resetTestingModule());

    async function openEditor(enabled: boolean, clipboard: SystemClipboardRead = TEXT) {
      const backend = new InMemoryEditorBackend();
      const reads: string[] = [];
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: backend },
          {
            provide: EDITOR_SYSTEM_CLIPBOARD,
            useValue: {
              readSystemText: async () => {
                reads.push('read');
                return clipboard;
              },
            },
          },
        ],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      const editor = fixture.componentInstance;
      fixture.componentRef.setInput('compareWithClipboardEnabled', enabled);
      fixture.detectChanges();
      await editor.ready;
      await editor.openFileAt('/repo/src/b.ts', 1, 1, 'alpha\nbeta\ngamma\ndelta\n');
      fixture.detectChanges();
      const outcomes: CompareWithClipboardOutcome[] = [];
      editor.compareWithClipboardRequested.subscribe((o) => outcomes.push(o));
      return { fixture, editor, backend, reads, outcomes };
    }

    it('hides the entry without the host input and never reads the clipboard for menus', async () => {
      const { editor, reads } = await openEditor(false);
      const items = editor.menusTabsSvc.buildEditorContextMenuItems();
      expect(items.some((item) => item.id === 'ed.compareClip')).toBe(false);
      expect(reads).toEqual([]);
    });

    it('compares only the selection (and never fetches the whole buffer text)', async () => {
      const { fixture, editor, backend, reads, outcomes } = await openEditor(true);
      const id = editor.activeBufferId() as string;
      await backend.setSelection(id, { line: 2, column: 2 }, { line: 3, column: 3 });
      await editor.buffersSvc.refreshPrimaryFrame();
      fixture.detectChanges();
      const getText = vi.spyOn(backend, 'getBufferText');

      const entry = editor.menusTabsSvc
        .buildEditorContextMenuItems()
        .find((item) => item.id === 'ed.compareClip');
      expect(reads).toEqual([]);
      entry?.action?.();
      await vi.waitFor(() => expect(outcomes.length).toBe(1));

      const outcome = outcomes[0];
      expect(outcome.kind).toBe('ready');
      if (outcome.kind === 'ready') {
        expect(outcome.source.text).toBe('eta\nga');
        expect(outcome.source.startLine).toBe(2);
        expect(outcome.fileName).toBe('b.ts');
        expect(outcome.clipboard).toEqual(TEXT);
      }
      expect(reads).toEqual(['read']);
      expect(getText).not.toHaveBeenCalled();
    });

    it('compares the whole document without a selection (action entry point)', async () => {
      const { editor, outcomes } = await openEditor(true);
      await editor.compareWithClipboard();
      const outcome = outcomes[0];
      expect(outcome.kind === 'ready' && outcome.source.wholeDocument).toBe(true);
      expect(outcome.kind === 'ready' && outcome.source.text).toBe('alpha\nbeta\ngamma\ndelta\n');
    });

    it('keeps the selection on a right click inside it', async () => {
      const { fixture, editor, backend } = await openEditor(true);
      const id = editor.activeBufferId() as string;
      await backend.setSelection(id, { line: 1, column: 1 }, { line: 2, column: 3 });
      await editor.buffersSvc.refreshPrimaryFrame();
      fixture.detectChanges();
      const viewport = (fixture.nativeElement as HTMLElement).querySelector(
        '.se-viewport, [data-pane="primary"]',
      );
      viewport?.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 2 }));
      viewport?.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 2 }));
      await new Promise((resolve) => setTimeout(resolve, 0));
      const frame = editor.primaryFrame();
      const caret = frame?.carets[0];
      expect(caret?.anchor).toEqual({ line: 1, column: 1 });
      expect(caret?.head).toEqual({ line: 2, column: 3 });
    });

    it('keeps the selection when the focus returns from a dialog (blur, refocus, select event)', async () => {
      const { fixture, editor, backend } = await openEditor(true);
      const id = editor.activeBufferId() as string;
      await backend.setSelection(id, { line: 2, column: 1 }, { line: 4, column: 1 });
      await editor.buffersSvc.refreshPrimaryFrame();
      fixture.detectChanges();
      const textarea = (fixture.nativeElement as HTMLElement).querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      editor.focusImeInput('primary');
      fixture.detectChanges();
      expect(document.activeElement).toBe(textarea);
      const mirrored = textarea.value;
      expect(mirrored.length).toBeGreaterThan(0);
      const setCaret = vi.spyOn(backend, 'setCaret');
      const setSelection = vi.spyOn(backend, 'setSelection');

      // A modal dialog takes the focus: the mirror textarea is emptied on blur.
      textarea.blur();
      textarea.dispatchEvent(new FocusEvent('blur'));
      expect(textarea.value).toBe('');
      // WebKitGTK-like: `select` with offset 0 while the mirror is still empty -> ignored.
      textarea.focus();
      textarea.setSelectionRange(0, 0);
      textarea.dispatchEvent(new Event('select'));
      // Focus returns (focus event): the mirror is refilled from the frame.
      textarea.dispatchEvent(new FocusEvent('focus'));
      expect(textarea.value).toBe(mirrored);
      textarea.dispatchEvent(new Event('select'));
      await new Promise((resolve) => setTimeout(resolve, 0));

      expect(setCaret).not.toHaveBeenCalled();
      expect(setSelection).not.toHaveBeenCalled();
      const sel = await backend.getSelectedText(id);
      expect(sel.text).toBe('beta\ngamma\n');
    });

    async function focusedTextareaWithSelection() {
      const ctx = await openEditor(true);
      const id = ctx.editor.activeBufferId() as string;
      await ctx.backend.setSelection(id, { line: 2, column: 1 }, { line: 4, column: 1 });
      await ctx.editor.buffersSvc.refreshPrimaryFrame();
      ctx.fixture.detectChanges();
      const textarea = (ctx.fixture.nativeElement as HTMLElement).querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      ctx.editor.focusImeInput('primary');
      textarea.blur();
      textarea.dispatchEvent(new FocusEvent('blur'));
      textarea.focus();
      textarea.dispatchEvent(new FocusEvent('focus'));
      return { ...ctx, id, textarea };
    }

    it('applies a genuine textarea selection right after the focus (screen reader path)', async () => {
      const { backend, id, textarea } = await focusedTextareaWithSelection();
      const setSelection = vi.spyOn(backend, 'setSelection');
      // Select "lph" of line 1 inside the mirror (line 1 is part of the mirrored window).
      const lineStart = textarea.value.indexOf('alpha');
      expect(lineStart).toBeGreaterThanOrEqual(0);
      textarea.setSelectionRange(lineStart + 1, lineStart + 4);
      textarea.dispatchEvent(new Event('select'));
      await vi.waitFor(() => expect(setSelection).toHaveBeenCalledTimes(1));
      expect((await backend.getSelectedText(id)).text).toBe('lph');
    });

    it('ignores a late focus echo (no time window) and keeps the DOM in sync', async () => {
      const { backend, id, textarea } = await focusedTextareaWithSelection();
      const mirrored = { start: textarea.selectionStart, end: textarea.selectionEnd };
      const setCaret = vi.spyOn(backend, 'setCaret');
      await new Promise((resolve) => setTimeout(resolve, 400));
      textarea.setSelectionRange(textarea.value.length, textarea.value.length);
      textarea.dispatchEvent(new Event('select'));
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(setCaret).not.toHaveBeenCalled();
      expect({ start: textarea.selectionStart, end: textarea.selectionEnd }).toEqual(mirrored);
      expect((await backend.getSelectedText(id)).text).toBe('beta\ngamma\n');
    });

    it('clears the focus echo guard on a mouse click inside the editor (G1)', async () => {
      const { fixture, backend, textarea } = await focusedTextareaWithSelection();
      const viewport = (fixture.nativeElement as HTMLElement).querySelector(
        '.se-viewport',
      ) as HTMLElement;
      expect(viewport).toBeTruthy();

      // Mouse click inside the already-focused editor ends the post-focus echo guard.
      viewport.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 }));
      viewport.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0 }));
      const setCaret = vi.spyOn(backend, 'setCaret');

      // Assistive/DOM collapsed selection at start (0) must now be applied immediately, not ignored.
      textarea.setSelectionRange(0, 0);
      textarea.dispatchEvent(new Event('select'));
      await vi.waitFor(() => expect(setCaret).toHaveBeenCalledTimes(1));
      expect(setCaret).toHaveBeenLastCalledWith(
        expect.any(String),
        { line: 1, column: 1 },
        'primary',
      );

      // Collapsed selection at the end of the mirror also applies immediately.
      textarea.setSelectionRange(textarea.value.length, textarea.value.length);
      textarea.dispatchEvent(new Event('select'));
      await vi.waitFor(() => expect(setCaret).toHaveBeenCalledTimes(2));
    });

    it('resets focusedByPointerDown on blur and pointercancel so aborted pointerdown never leaves focus echo stuck (G4)', async () => {
      const { fixture, backend, textarea } = await focusedTextareaWithSelection();
      const viewport = (fixture.nativeElement as HTMLElement).querySelector(
        '.se-viewport',
      ) as HTMLElement;

      // 1. Blur textarea, then trigger pointerdown without pointerup/click (aborted gesture) -> blur resets flag.
      textarea.blur();
      textarea.dispatchEvent(new FocusEvent('blur'));
      viewport.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
      textarea.blur();
      textarea.dispatchEvent(new FocusEvent('blur'));

      // Refocus textarea, then mousedown inside the already-focused editor must clear focus echo.
      textarea.focus();
      textarea.dispatchEvent(new FocusEvent('focus'));
      viewport.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 }));

      const setCaret = vi.spyOn(backend, 'setCaret');
      textarea.setSelectionRange(0, 0);
      textarea.dispatchEvent(new Event('select'));
      await vi.waitFor(() => expect(setCaret).toHaveBeenCalledTimes(1));

      // 2. Also verify pointercancel clears focusedByPointerDown without leaving it stuck.
      textarea.blur();
      textarea.dispatchEvent(new FocusEvent('blur'));
      viewport.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
      viewport.dispatchEvent(new MouseEvent('pointercancel', { bubbles: true, button: 0 }));
      textarea.focus();
      textarea.dispatchEvent(new FocusEvent('focus'));
      viewport.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 }));

      textarea.setSelectionRange(textarea.value.length, textarea.value.length);
      textarea.dispatchEvent(new Event('select'));
      await vi.waitFor(() => expect(setCaret).toHaveBeenCalledTimes(2));
    });

    it('discards a stale result when the action is triggered again', async () => {
      let release!: () => void;
      const gate = new Promise<void>((resolve) => (release = resolve));
      const { editor, outcomes, backend } = await openEditor(true);
      const original = backend.getCompareSource.bind(backend);
      let first = true;
      vi.spyOn(backend, 'getCompareSource').mockImplementation(async (id, view) => {
        if (first) {
          first = false;
          await gate;
        }
        return original(id, view);
      });
      const older = editor.compareWithClipboard();
      const newer = editor.compareWithClipboard();
      await newer;
      release();
      await older;
      expect(outcomes.length).toBe(1);
    });

    it('reports an empty clipboard as a named outcome', async () => {
      const { editor, outcomes } = await openEditor(true, { kind: 'empty' });
      await editor.compareWithClipboard();
      expect(outcomes).toEqual([{ kind: 'clipboardEmpty' }]);
    });
  });
});
